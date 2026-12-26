//! Universe backups: zip snapshots and safe restore.

use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::{Component, Path, PathBuf};

use chrono::{DateTime, NaiveDateTime, Utc};
use walkdir::WalkDir;
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipArchive, ZipWriter};

use crate::error::{QuazarError, Result};
use crate::model::{BackupInfo, UniverseMeta};
use crate::universe::{atomic_write, Universe};

const BACKUP_PREFIX: &str = "quazar-backup-";
const BACKUP_TIME_FORMAT: &str = "%Y%m%d-%H%M%S";

/// Hard cap on the total uncompressed size extracted from one backup.
const MAX_RESTORE_BYTES: u64 = 4 * 1024 * 1024 * 1024;
/// Hard cap on the number of entries in one backup archive.
const MAX_RESTORE_ENTRIES: usize = 200_000;

fn collect_backup_files(root: &Path, dir: &Path, out: &mut Vec<(String, PathBuf)>) {
    if !dir.is_dir() {
        return;
    }
    let walker = WalkDir::new(dir)
        .follow_links(false)
        .sort_by_file_name()
        .into_iter()
        .filter_entry(|entry| {
            entry.depth() == 0 || !entry.file_name().to_string_lossy().starts_with('.')
        });
    for entry in walker {
        let Ok(entry) = entry else {
            continue;
        };
        if !entry.file_type().is_file() {
            continue;
        }
        let path = entry.path();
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

/// Collect quarantined duplicate documents from `docs/.duplicates/` and map
/// them to a clearly separated `quarantine/**` path inside the backup zip.
fn collect_quarantine_files(root: &Path, out: &mut Vec<(String, PathBuf)>) {
    let quarantine_dir = root.join("docs").join(".duplicates");
    if !quarantine_dir.is_dir() {
        return;
    }
    for entry in WalkDir::new(&quarantine_dir)
        .follow_links(false)
        .sort_by_file_name()
    {
        let Ok(entry) = entry else {
            continue;
        };
        if !entry.file_type().is_file() {
            continue;
        }
        let path = entry.path();
        let Ok(rel) = path.strip_prefix(&quarantine_dir) else {
            continue;
        };
        let mut name = String::from("quarantine");
        for component in rel.components() {
            name.push('/');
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
    /// containing `universe.toml`, `docs/**`, `attachments/**` and (when
    /// present) quarantined duplicate documents under `quarantine/**`. The
    /// index, trash and backups directory are not included. Written atomically
    /// via a temporary file + rename.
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
            collect_quarantine_files(&self.dir, &mut files);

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

#[derive(Debug, Default)]
struct RestoreBudget {
    entries: usize,
    declared_bytes: u64,
}

impl RestoreBudget {
    fn add_entry(&mut self) -> Result<()> {
        let next = self
            .entries
            .checked_add(1)
            .ok_or_else(|| QuazarError::Backup("backup entry count overflow".to_string()))?;
        if next > MAX_RESTORE_ENTRIES {
            return Err(QuazarError::Backup(format!(
                "backup exceeds the maximum of {MAX_RESTORE_ENTRIES} entries"
            )));
        }
        self.entries = next;
        Ok(())
    }

    fn add_declared_bytes(&mut self, bytes: u64) -> Result<()> {
        let next = self
            .declared_bytes
            .checked_add(bytes)
            .ok_or_else(|| QuazarError::Backup("backup uncompressed size overflow".to_string()))?;
        if next > MAX_RESTORE_BYTES {
            return Err(QuazarError::Backup(format!(
                "backup exceeds the maximum uncompressed size of {} GiB",
                MAX_RESTORE_BYTES / (1024 * 1024 * 1024)
            )));
        }
        self.declared_bytes = next;
        Ok(())
    }
}

#[derive(Debug)]
struct PlannedEntry {
    index: usize,
    rel: PathBuf,
    is_dir: bool,
}

/// First pass: validate every archive entry (zip-slip, symlinks, limits) and
/// build the extraction plan without writing anything to disk.
fn plan_restore(archive: &mut ZipArchive<File>) -> Result<Vec<PlannedEntry>> {
    if archive.len() > MAX_RESTORE_ENTRIES {
        return Err(QuazarError::Backup(format!(
            "backup exceeds the maximum of {MAX_RESTORE_ENTRIES} entries"
        )));
    }
    let mut budget = RestoreBudget::default();
    let mut plan = Vec::new();
    let mut has_universe_toml = false;

    for i in 0..archive.len() {
        let entry = archive
            .by_index(i)
            .map_err(|err| QuazarError::Backup(format!("cannot read backup entry: {err}")))?;
        budget.add_entry()?;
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
            || rel.starts_with("attachments")
            || rel.starts_with("quarantine");
        if !allowed {
            continue;
        }
        let is_dir = entry.is_dir();
        if is_dir {
            if rel == Path::new("universe.toml") {
                return Err(QuazarError::Backup(
                    "universe.toml must be a regular file".to_string(),
                ));
            }
        } else {
            budget.add_declared_bytes(entry.size())?;
            if rel == Path::new("universe.toml") {
                has_universe_toml = true;
            }
        }
        plan.push(PlannedEntry {
            index: i,
            rel,
            is_dir,
        });
    }

    if !has_universe_toml {
        return Err(QuazarError::Backup(
            "backup does not contain universe.toml".to_string(),
        ));
    }
    Ok(plan)
}

/// Restore a backup zip into `dest_dir` and open the resulting [`Universe`].
///
/// `dest_dir` must not already contain a universe; it may be absent or an
/// empty directory. The archive is fully validated before anything is written
/// (all entries checked for zip-slip paths, `..` components, backslashes, NUL
/// bytes and symlink mode; total entries capped at 200 000 and total
/// uncompressed size capped at 4 GiB). Extraction happens in a temporary
/// sibling directory which is renamed into place only after everything
/// succeeded, so a rejected/failed restore leaves `dest_dir` absent or empty.
/// Only `universe.toml`, `docs/**`, `attachments/**` and `quarantine/**`
/// (quarantined duplicate documents) are extracted; other entries are ignored.
/// `universe.toml` is parsed as [`UniverseMeta`] in the staging directory
/// before the swap, so a backup with invalid TOML / missing required fields
/// fails without touching `dest_dir`.
pub fn restore_backup(zip_path: &Path, dest_dir: &Path) -> Result<Universe> {
    if dest_dir.join("universe.toml").exists() {
        return Err(QuazarError::AlreadyExists(format!(
            "destination already contains a universe: {}",
            dest_dir.display()
        )));
    }
    let dest_existed_empty = if dest_dir.exists() {
        if !dest_dir.is_dir() {
            return Err(QuazarError::InvalidInput(format!(
                "destination is not a directory: {}",
                dest_dir.display()
            )));
        }
        if fs::read_dir(dest_dir)?.next().is_some() {
            return Err(QuazarError::AlreadyExists(format!(
                "destination directory is not empty: {}",
                dest_dir.display()
            )));
        }
        true
    } else {
        false
    };

    let file = File::open(zip_path)?;
    let mut archive = ZipArchive::new(file)
        .map_err(|err| QuazarError::Backup(format!("cannot open backup archive: {err}")))?;
    let plan = plan_restore(&mut archive)?;

    let parent = dest_dir
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let dest_name = dest_dir
        .file_name()
        .and_then(|n| n.to_str())
        .ok_or_else(|| {
            QuazarError::InvalidInput(format!("invalid destination path: {}", dest_dir.display()))
        })?;
    fs::create_dir_all(parent)?;
    let staging = parent.join(format!(
        ".{dest_name}.restore-tmp-{}",
        uuid::Uuid::new_v4().simple()
    ));

    let result = (|| -> Result<()> {
        fs::create_dir_all(&staging)?;
        let mut actual_bytes = 0u64;
        for planned in &plan {
            let mut entry = archive
                .by_index(planned.index)
                .map_err(|err| QuazarError::Backup(format!("cannot read backup entry: {err}")))?;
            let out_path = staging.join(&planned.rel);
            if planned.is_dir {
                fs::create_dir_all(&out_path)?;
                continue;
            }
            let remaining = MAX_RESTORE_BYTES.saturating_sub(actual_bytes);
            let mut bytes = Vec::new();
            {
                let mut limited = (&mut entry).take(remaining.saturating_add(1));
                limited.read_to_end(&mut bytes).map_err(|err| {
                    QuazarError::Backup(format!("cannot read backup entry: {err}"))
                })?;
            }
            if bytes.len() as u64 > remaining {
                return Err(QuazarError::Backup(format!(
                    "backup exceeds the maximum uncompressed size of {} GiB",
                    MAX_RESTORE_BYTES / (1024 * 1024 * 1024)
                )));
            }
            actual_bytes += bytes.len() as u64;
            atomic_write(&out_path, &bytes)?;
        }
        if !staging.join("universe.toml").is_file() {
            return Err(QuazarError::Backup(
                "backup does not contain universe.toml".to_string(),
            ));
        }
        // Validate universe.toml (syntax + required UniverseMeta fields) in
        // staging before swapping it into dest_dir.
        let meta_text = fs::read_to_string(staging.join("universe.toml")).map_err(|err| {
            QuazarError::Backup(format!("cannot read universe.toml in backup: {err}"))
        })?;
        let _meta: UniverseMeta = toml::from_str(&meta_text).map_err(|err| {
            QuazarError::Backup(format!("invalid universe.toml in backup: {err}"))
        })?;
        if dest_existed_empty {
            // Still empty: nothing was written to `dest_dir` before this point.
            fs::remove_dir(dest_dir)?;
        }
        fs::rename(&staging, dest_dir)?;
        Ok(())
    })();
    if let Err(err) = result {
        let _ = fs::remove_dir_all(&staging);
        return Err(err);
    }
    Universe::open(dest_dir)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn restore_budget_caps_entries_and_uncompressed_bytes() {
        let mut budget = RestoreBudget::default();
        assert!(budget.add_entry().is_ok());
        assert_eq!(budget.entries, 1);
        assert!(budget.add_declared_bytes(MAX_RESTORE_BYTES - 1).is_ok());
        assert!(budget.add_declared_bytes(2).is_err());
        assert!(budget.add_declared_bytes(0).is_ok());

        let mut entries = RestoreBudget {
            entries: MAX_RESTORE_ENTRIES,
            declared_bytes: 0,
        };
        assert!(entries.add_entry().is_err());

        let mut bytes = RestoreBudget {
            entries: 0,
            declared_bytes: MAX_RESTORE_BYTES,
        };
        assert!(bytes.add_declared_bytes(0).is_ok());
        assert!(bytes.add_declared_bytes(1).is_err());
    }
}
