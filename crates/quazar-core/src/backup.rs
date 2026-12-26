//! Universe backups: zip snapshots and safe restore.

use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::{Component, Path, PathBuf};

use chrono::{DateTime, NaiveDateTime, Utc};
use walkdir::WalkDir;
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipArchive, ZipWriter};

use crate::error::{QuazarError, Result};
use crate::model::BackupInfo;
use crate::universe::{atomic_write, Universe};

const BACKUP_PREFIX: &str = "quazar-backup-";
const BACKUP_TIME_FORMAT: &str = "%Y%m%d-%H%M%S";

fn collect_backup_files(root: &Path, dir: &Path, out: &mut Vec<(String, PathBuf)>) {
    if !dir.is_dir() {
        return;
    }
    for entry in WalkDir::new(dir).follow_links(false).sort_by_file_name() {
        let Ok(entry) = entry else {
            continue;
        };
        if !entry.file_type().is_file() {
            continue;
        }
        let path = entry.path();
        if path
            .file_name()
            .and_then(|n| n.to_str())
            .is_some_and(|n| n.starts_with('.'))
        {
            continue;
        }
        let Ok(rel) = path.strip_prefix(root) else {
            continue;
        };
        let mut name = String::new();
        for (i, component) in rel.components().enumerate() {
            if i > 0 {
                name.push('/');
            }
            name.push_str(&component.as_os_str().to_string_lossy());
        }
        out.push((name, path.to_path_buf()));
    }
}

fn parse_backup_time(name: &str) -> Option<DateTime<Utc>> {
    let rest = name.strip_prefix(BACKUP_PREFIX)?;
    let stamp = rest.strip_suffix(".zip")?;
    let naive = NaiveDateTime::parse_from_str(stamp, BACKUP_TIME_FORMAT).ok()?;
    Some(naive.and_utc())
}

impl Universe {
    /// Write a zip snapshot to `<dir>/backups/quazar-backup-YYYYMMDD-HHMMSS.zip`
    /// containing `universe.toml`, `docs/**` and `attachments/**`. The index,
    /// trash and backups directory are not included. Written atomically via a
    /// temporary file + rename.
    pub fn backup_now(&self) -> Result<PathBuf> {
        let backups_dir = self.backups_dir();
        fs::create_dir_all(&backups_dir)?;
        let stamp = Utc::now().format(BACKUP_TIME_FORMAT);
        let final_path = backups_dir.join(format!("{BACKUP_PREFIX}{stamp}.zip"));
        let tmp_path =
            backups_dir.join(format!(".backup-tmp-{}.zip", uuid::Uuid::new_v4().simple()));

        let result = (|| -> Result<()> {
            let file = File::create(&tmp_path)?;
            let mut writer = ZipWriter::new(file);
            let options =
                SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);

            let mut files: Vec<(String, PathBuf)> = Vec::new();
            let meta_path = self.dir.join("universe.toml");
            if meta_path.is_file() {
                files.push(("universe.toml".to_string(), meta_path));
            }
            collect_backup_files(&self.dir, &self.docs_dir(), &mut files);
            collect_backup_files(&self.dir, &self.attachments_dir(), &mut files);

            for (name, path) in files {
                let bytes = fs::read(&path)?;
                writer.start_file(name, options)?;
                writer.write_all(&bytes)?;
            }
            let file = writer.finish()?;
            file.sync_all()?;
            drop(file);
            fs::rename(&tmp_path, &final_path)?;
            if let Ok(dir) = File::open(&backups_dir) {
                let _ = dir.sync_all();
            }
            Ok(())
        })();
        if result.is_err() {
            let _ = fs::remove_file(&tmp_path);
        }
        result?;
        Ok(final_path)
    }

    /// List backups in `<dir>/backups`, newest first.
    pub fn list_backups(&self) -> Vec<BackupInfo> {
        let backups_dir = self.backups_dir();
        let Ok(entries) = fs::read_dir(&backups_dir) else {
            return Vec::new();
        };
        let mut out = Vec::new();
        for entry in entries.flatten() {
            let path = entry.path();
            if !path.is_file() {
                continue;
            }
            let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
                continue;
            };
            if !name.starts_with(BACKUP_PREFIX) || !name.ends_with(".zip") {
                continue;
            }
            let Ok(meta) = entry.metadata() else {
                continue;
            };
            let created_at = parse_backup_time(name)
                .or_else(|| meta.modified().ok().map(DateTime::<Utc>::from))
                .unwrap_or_else(Utc::now);
            out.push(BackupInfo {
                path,
                created_at,
                size: meta.len(),
            });
        }
        out.sort_by(|a, b| {
            b.created_at
                .cmp(&a.created_at)
                .then_with(|| a.path.cmp(&b.path))
        });
        out
    }
}

fn is_symlink_mode(mode: Option<u32>) -> bool {
    mode.is_some_and(|m| (m & 0o170000) == 0o120000)
}

/// Restore a backup zip into `dest_dir` (which must not already contain a
/// universe) and open the resulting [`Universe`].
///
/// Rejects zip-slip entries (absolute paths, `..` components, backslashes,
/// NUL bytes) and symlink entries. Only `universe.toml`, `docs/**` and
/// `attachments/**` are extracted; other entries are ignored.
pub fn restore_backup(zip_path: &Path, dest_dir: &Path) -> Result<Universe> {
    if dest_dir.join("universe.toml").exists() {
        return Err(QuazarError::AlreadyExists(format!(
            "destination already contains a universe: {}",
            dest_dir.display()
        )));
    }
    let file = File::open(zip_path)?;
    let mut archive = ZipArchive::new(file)
        .map_err(|err| QuazarError::Backup(format!("cannot open backup archive: {err}")))?;
    fs::create_dir_all(dest_dir)?;

    for i in 0..archive.len() {
        let mut entry = archive
            .by_index(i)
            .map_err(|err| QuazarError::Backup(format!("cannot read backup entry: {err}")))?;
        let raw_name = entry.name().to_string();
        if raw_name.contains('\\')
            || raw_name.contains('\0')
            || raw_name.split('/').any(|segment| segment == "..")
        {
            return Err(QuazarError::Backup(format!(
                "unsafe entry path in backup: {raw_name:?}"
            )));
        }
        let Some(rel) = entry.enclosed_name() else {
            return Err(QuazarError::Backup(format!(
                "unsafe entry path in backup: {raw_name:?}"
            )));
        };
        if rel.components().any(|c| !matches!(c, Component::Normal(_))) {
            return Err(QuazarError::Backup(format!(
                "unsafe entry path in backup: {raw_name:?}"
            )));
        }
        if is_symlink_mode(entry.unix_mode()) {
            return Err(QuazarError::Backup(format!(
                "symlink entry not allowed in backup: {raw_name:?}"
            )));
        }
        let allowed = rel == Path::new("universe.toml")
            || rel.starts_with("docs")
            || rel.starts_with("attachments");
        if !allowed {
            continue;
        }
        let out_path = dest_dir.join(&rel);
        if entry.is_dir() {
            fs::create_dir_all(&out_path)?;
            continue;
        }
        let mut bytes = Vec::new();
        entry
            .read_to_end(&mut bytes)
            .map_err(|err| QuazarError::Backup(format!("cannot read backup entry: {err}")))?;
        atomic_write(&out_path, &bytes)?;
    }

    if !dest_dir.join("universe.toml").is_file() {
        return Err(QuazarError::Backup(
            "backup does not contain universe.toml".to_string(),
        ));
    }
    Universe::open(dest_dir)
}
