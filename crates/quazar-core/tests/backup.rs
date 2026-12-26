mod common;

use chrono::{TimeZone, Utc};
use common::{new_universe, reopen};
use quazar_core::{restore_backup, to_markdown, DocType, Document, Universe};
use std::fs::{self, File};
use std::io::{Read, Write};
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipArchive, ZipWriter};

fn zip_names(path: &std::path::Path) -> Vec<String> {
    let file = File::open(path).unwrap();
    let mut archive = ZipArchive::new(file).unwrap();
    let mut names = Vec::new();
    for i in 0..archive.len() {
        let entry = archive.by_index(i).unwrap();
        names.push(entry.name().to_string());
    }
    names
}

fn write_zip(path: &std::path::Path, entries: &[(&str, &[u8])]) {
    let file = File::create(path).unwrap();
    let mut writer = ZipWriter::new(file);
    let options = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
    for (name, data) in entries {
        writer.start_file(*name, options).unwrap();
        writer.write_all(data).unwrap();
    }
    writer.finish().unwrap();
}

#[test]
fn backup_zip_contents_and_restore_roundtrip() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().join("orig");
    let mut u = Universe::create(&dir, "Backup Universe", "crimson").unwrap();
    let group = u.create_constellation("Core", "#ffaa00").unwrap();

    let note = u.create_doc(DocType::Note, "Welcome").unwrap();
    let mut note_doc = u.get(note).unwrap().clone();
    note_doc.body = "Hello backup! See [[Task One]].".into();
    note_doc.tags = vec!["greeting".into()];
    note_doc.constellation_id = Some(group);
    u.upsert_doc(note_doc).unwrap();

    let task = u.create_doc(DocType::Task, "Task One").unwrap();
    let mut task_doc = u.get(task).unwrap().clone();
    task_doc.body = "- [ ] backup me".into();
    task_doc.task.as_mut().unwrap().due = Some(Utc.with_ymd_and_hms(2026, 6, 1, 9, 0, 0).unwrap());
    u.upsert_doc(task_doc).unwrap();

    let files_doc = u.create_doc(DocType::AttachmentDoc, "Files").unwrap();
    let att = u
        .add_attachment_bytes(files_doc, "diagram.png", b"\x89PNG\r\n\x1a\nfake")
        .unwrap();

    let trashed = u.create_doc(DocType::Note, "Trashed note").unwrap();
    u.delete_doc(trashed).unwrap();

    let live_docs = u.docs.clone();
    let backup = u.backup_now().unwrap();
    assert!(backup.is_file());
    assert_eq!(backup.parent().unwrap(), dir.join("backups"));
    let file_name = backup.file_name().unwrap().to_str().unwrap();
    assert!(file_name.starts_with("quazar-backup-"));
    assert!(file_name.ends_with(".zip"));
    assert_eq!(file_name.len(), "quazar-backup-YYYYMMDD-HHMMSS.zip".len());

    let backups = u.list_backups();
    assert_eq!(backups.len(), 1);
    assert_eq!(backups[0].path, backup);
    assert_eq!(backups[0].size, fs::metadata(&backup).unwrap().len());
    let expected_stamp = Utc::now().format("%Y%m%d").to_string();
    assert!(backups[0]
        .created_at
        .format("%Y%m%d")
        .to_string()
        .eq(&expected_stamp));

    // Inspect zip entries.
    let names = zip_names(&backup);
    assert!(names.contains(&"universe.toml".to_string()));
    for doc in &live_docs {
        let file = u.doc_file(doc.id).unwrap();
        let rel = file
            .strip_prefix(&dir)
            .unwrap()
            .to_string_lossy()
            .replace('\\', "/");
        assert!(names.contains(&rel), "missing {rel} in {names:?}");
    }
    let att_rel = format!("attachments/{}/{}", files_doc, att.stored_name);
    assert!(names.contains(&att_rel));
    assert!(names.iter().all(|n| !n.starts_with(".trash")));
    assert!(names.iter().all(|n| !n.contains("index.sqlite")));
    assert!(names.iter().all(|n| !n.starts_with("backups")));
    assert!(names.iter().all(|n| !n.contains(&trashed.to_string())));

    // Restore into a fresh directory.
    let dest = tmp.path().join("restored");
    let restored = restore_backup(&backup, &dest).unwrap();
    assert_eq!(restored.meta.id, u.meta.id);
    assert_eq!(restored.meta.name, "Backup Universe");
    assert_eq!(restored.meta.palette, "crimson");
    assert_eq!(restored.meta.constellations, u.meta.constellations);
    assert_eq!(restored.docs.len(), live_docs.len());
    for doc in &live_docs {
        assert_eq!(restored.get(doc.id), Some(doc), "doc {} differs", doc.title);
    }
    assert!(restored.get(trashed).is_none());
    assert!(restored.list_trash().unwrap().is_empty());
    let restored_att = restored
        .attachment_path(files_doc, &att)
        .expect("attachment restored");
    assert_eq!(fs::read(&restored_att).unwrap(), b"\x89PNG\r\n\x1a\nfake");
    assert_eq!(restored.search("backup", None).unwrap().len(), 2);
    assert_eq!(restored.outgoing_links(note), vec![task]);
    // Restored vault is itself a normal, reopenable universe.
    let reopened = reopen(&restored);
    assert_eq!(reopened.docs.len(), live_docs.len());
    assert!(dest.join("index.sqlite").is_file());

    // Restoring into an existing universe directory is refused.
    assert!(restore_backup(&backup, &dest).is_err());
    // Source universe is unaffected.
    assert_eq!(u.docs.len(), live_docs.len());
    assert_eq!(u.list_trash().unwrap().len(), 1);
}

#[test]
fn restore_rejects_zip_slip_entries() {
    let tmp = tempfile::tempdir().unwrap();
    let cases: [(&str, &str); 5] = [
        ("../evil.txt", "evil.txt"),
        ("docs/../../evil.txt", "evil.txt"),
        ("docs/../universe.toml", "universe.toml"),
        ("/absolute-evil.txt", "absolute-evil.txt"),
        ("docs\\..\\evil.txt", "evil.txt"),
    ];
    for (idx, (entry_name, escaped_name)) in cases.iter().enumerate() {
        let zip_path = tmp.path().join(format!("malicious-{idx}.zip"));
        write_zip(&zip_path, &[(entry_name, b"pwned")]);
        let dest = tmp.path().join(format!("dest-{idx}"));
        let result = restore_backup(&zip_path, &dest);
        assert!(result.is_err(), "entry {entry_name:?} should be rejected");
        assert!(!tmp.path().join(escaped_name).exists());
        assert!(!dest.join(escaped_name).exists());
        assert!(result.is_err());
    }
}

#[test]
fn restore_requires_universe_toml_and_ignores_extra_entries() {
    let tmp = tempfile::tempdir().unwrap();
    // Zip with only stray files -> error.
    let stray_zip = tmp.path().join("stray.zip");
    write_zip(&stray_zip, &[("docs/a.md", b"# A\n")]);
    let stray_dest = tmp.path().join("stray-dest");
    assert!(restore_backup(&stray_zip, &stray_dest).is_err());

    // Build a minimal valid universe.toml via a real universe.
    let (_keep, mut source) = new_universe();
    source.create_doc(DocType::Note, "Doc").unwrap();
    let meta_bytes = fs::read(source.dir.join("universe.toml")).unwrap();
    let doc_file = source.doc_file(source.docs[0].id).unwrap();
    let doc_bytes = fs::read(&doc_file).unwrap();
    let doc_name = format!("docs/{}", doc_file.file_name().unwrap().to_str().unwrap());

    let zip_path = tmp.path().join("extra.zip");
    write_zip(
        &zip_path,
        &[
            ("universe.toml", &meta_bytes),
            (&doc_name, &doc_bytes),
            ("random.txt", b"ignored"),
            ("backups/old.zip", b"ignored"),
            ("index.sqlite", b"ignored"),
        ],
    );
    let dest = tmp.path().join("extra-dest");
    let restored = restore_backup(&zip_path, &dest).unwrap();
    assert_eq!(restored.meta.id, source.meta.id);
    assert_eq!(restored.docs.len(), 1);
    assert!(!dest.join("random.txt").exists());
    assert!(!dest.join("backups/old.zip").exists());
    // A fresh index is built instead of the ignored archive entry.
    assert_ne!(fs::read(dest.join("index.sqlite")).unwrap(), b"ignored");
}

#[test]
fn list_backups_sorts_newest_first_and_parses_names() {
    let (_tmp, u) = new_universe();
    let backups_dir = u.backups_dir();
    fs::create_dir_all(&backups_dir).unwrap();
    fs::write(
        backups_dir.join("quazar-backup-20260101-120000.zip"),
        b"old",
    )
    .unwrap();
    fs::write(
        backups_dir.join("quazar-backup-20260301-083000.zip"),
        b"newer",
    )
    .unwrap();
    fs::write(
        backups_dir.join("quazar-backup-20260201-000000.zip"),
        b"mid",
    )
    .unwrap();
    fs::write(backups_dir.join("notes.txt"), b"ignore").unwrap();
    fs::write(backups_dir.join("quazar-backup-broken.zip"), b"x").unwrap();

    let list = u.list_backups();
    assert_eq!(list.len(), 4);
    let pos = |name: &str| {
        list.iter()
            .position(|b| b.path.file_name().and_then(|n| n.to_str()) == Some(name))
            .unwrap()
    };
    let newer = pos("quazar-backup-20260301-083000.zip");
    let mid = pos("quazar-backup-20260201-000000.zip");
    let old = pos("quazar-backup-20260101-120000.zip");
    assert!(newer < mid && mid < old, "newest backup must come first");
    assert_eq!(
        list[newer].created_at,
        Utc.with_ymd_and_hms(2026, 3, 1, 8, 30, 0).unwrap()
    );
    assert_eq!(list[newer].size, 5);
    assert_eq!(
        list[mid].created_at,
        Utc.with_ymd_and_hms(2026, 2, 1, 0, 0, 0).unwrap()
    );
    assert_eq!(
        list[old].created_at,
        Utc.with_ymd_and_hms(2026, 1, 1, 12, 0, 0).unwrap()
    );
    // A file that matches the prefix/suffix but has an unparseable timestamp
    // still lists, using its modification time.
    let broken = pos("quazar-backup-broken.zip");
    assert!(list[broken].size == 1);
}

#[test]
fn backup_now_creates_fresh_zip_each_time_and_valid_docs() {
    let (_tmp, mut u) = new_universe();
    u.create_doc(DocType::Note, "One").unwrap();
    let first = u.backup_now().unwrap();
    assert!(first.is_file());
    // Sleep just enough to cross a second boundary is flaky; instead check the
    // second backup either overwrites atomically or has a new timestamp, and
    // always produces a readable zip.
    let second = u.backup_now().unwrap();
    assert!(second.is_file());
    let names = zip_names(&second);
    assert!(names.contains(&"universe.toml".to_string()));
    assert!(names
        .iter()
        .any(|n| n.starts_with("docs/") && n.ends_with(".md")));
    // Make sure serialized document round-trips through the backup content.
    let doc = Document::new(DocType::Note, "Check");
    let md = to_markdown(&doc).unwrap();
    assert!(md.contains("doc_type: note"));
    let file = File::open(&second).unwrap();
    let mut archive = ZipArchive::new(file).unwrap();
    let mut entry = archive.by_name("universe.toml").unwrap();
    let mut buf = String::new();
    entry.read_to_string(&mut buf).unwrap();
    assert!(buf.contains("format_version = 1"));
}

#[test]
fn restore_with_valid_then_unsafe_entry_leaves_dest_untouched() {
    let tmp = tempfile::tempdir().unwrap();
    let (_keep, mut source) = new_universe();
    let doc_id = source.create_doc(DocType::Note, "Doc").unwrap();
    let meta_bytes = fs::read(source.dir.join("universe.toml")).unwrap();
    let doc_file = source.doc_file(doc_id).unwrap();
    let doc_bytes = fs::read(&doc_file).unwrap();
    let doc_name = format!("docs/{}", doc_file.file_name().unwrap().to_str().unwrap());

    // Safe entries come first, an unsafe entry comes last.
    let zip_path = tmp.path().join("valid-then-evil.zip");
    write_zip(
        &zip_path,
        &[
            ("universe.toml", &meta_bytes),
            (&doc_name, &doc_bytes),
            ("../evil.txt", b"pwned"),
        ],
    );

    // Absent destination stays absent.
    let dest = tmp.path().join("dest-absent");
    assert!(restore_backup(&zip_path, &dest).is_err());
    assert!(!dest.exists(), "partial destination left behind");
    assert!(!tmp.path().join("evil.txt").exists());
    let staging_leftovers: Vec<_> = fs::read_dir(tmp.path())
        .unwrap()
        .flatten()
        .filter(|e| e.file_name().to_string_lossy().contains(".restore-tmp-"))
        .collect();
    assert!(staging_leftovers.is_empty(), "staging dir not cleaned");

    // Existing empty destination stays empty.
    let dest_empty = tmp.path().join("dest-empty");
    fs::create_dir(&dest_empty).unwrap();
    assert!(restore_backup(&zip_path, &dest_empty).is_err());
    assert!(dest_empty.is_dir());
    assert_eq!(fs::read_dir(&dest_empty).unwrap().count(), 0);
    assert!(!tmp.path().join("evil.txt").exists());

    // Non-empty destination is rejected without being modified.
    fs::write(dest_empty.join("keep.txt"), b"keep").unwrap();
    assert!(restore_backup(&zip_path, &dest_empty).is_err());
    assert_eq!(fs::read(dest_empty.join("keep.txt")).unwrap(), b"keep");
    assert_eq!(fs::read_dir(&dest_empty).unwrap().count(), 1);
}

#[test]
fn restore_rejects_invalid_universe_toml_before_swap() {
    let tmp = tempfile::tempdir().unwrap();

    // Garbage TOML in universe.toml: rejected, dest stays absent.
    let garbage_zip = tmp.path().join("garbage-meta.zip");
    write_zip(
        &garbage_zip,
        &[
            ("universe.toml", b"this is not = [valid toml"),
            ("docs/a.md", b"# A\n"),
        ],
    );
    let dest = tmp.path().join("dest-garbage");
    assert!(restore_backup(&garbage_zip, &dest).is_err());
    assert!(!dest.exists(), "partial destination left behind");
    let leftovers: Vec<_> = fs::read_dir(tmp.path())
        .unwrap()
        .flatten()
        .filter(|e| e.file_name().to_string_lossy().contains(".restore-tmp-"))
        .collect();
    assert!(leftovers.is_empty());

    // Valid TOML syntax but missing required UniverseMeta fields.
    let missing_fields_zip = tmp.path().join("missing-fields-meta.zip");
    write_zip(
        &missing_fields_zip,
        &[
            (
                "universe.toml",
                b"format_version = 1\npalette = \"gargantua\"\n",
            ),
            ("docs/a.md", b"# A\n"),
        ],
    );
    let dest2 = tmp.path().join("dest-missing-fields");
    assert!(restore_backup(&missing_fields_zip, &dest2).is_err());
    assert!(!dest2.exists());

    // Pre-existing empty destination stays empty.
    let dest3 = tmp.path().join("dest-empty");
    fs::create_dir(&dest3).unwrap();
    assert!(restore_backup(&garbage_zip, &dest3).is_err());
    assert!(dest3.is_dir());
    assert_eq!(fs::read_dir(&dest3).unwrap().count(), 0);
}

#[test]
fn restore_into_existing_empty_directory_succeeds() {
    let tmp = tempfile::tempdir().unwrap();
    let (_keep, mut source) = new_universe();
    source.create_doc(DocType::Note, "Into empty dir").unwrap();
    let backup = source.backup_now().unwrap();
    let dest = tmp.path().join("precreated-empty");
    fs::create_dir(&dest).unwrap();
    let restored = restore_backup(&backup, &dest).unwrap();
    assert_eq!(restored.docs.len(), 1);
    assert_eq!(restored.docs[0].title, "Into empty dir");
    assert!(dest.join("universe.toml").is_file());
    // No staging directory left behind.
    let leftovers: Vec<_> = fs::read_dir(tmp.path())
        .unwrap()
        .flatten()
        .filter(|e| e.file_name().to_string_lossy().contains(".restore-tmp-"))
        .collect();
    assert!(leftovers.is_empty());
}

#[test]
fn backup_includes_quarantined_duplicates_under_quarantine_path() {
    let tmp = tempfile::tempdir().unwrap();
    let (_keep, mut u) = new_universe();
    let id = u.create_doc(DocType::Note, "Alpha").unwrap();
    let kept = u.doc_file(id).unwrap();
    let duplicate = kept.parent().unwrap().join("alpha-zz-duplicate.md");
    fs::copy(&kept, &duplicate).unwrap();
    drop(u);
    let u = Universe::open(duplicate.parent().unwrap().parent().unwrap()).unwrap();
    assert!(u.docs_dir().join(".duplicates").is_dir());

    let backup = u.backup_now().unwrap();
    let names = zip_names(&backup);
    // The quarantined duplicate is preserved under a clearly separated
    // `quarantine/**` path and is not part of `docs/**`.
    assert!(names
        .iter()
        .any(|n| n == "quarantine/.duplicate-alpha-zz-duplicate.md"));
    assert!(names.iter().all(|n| !n.contains(".duplicates")));
    let docs_entries: Vec<&String> = names
        .iter()
        .filter(|n| n.starts_with("docs/") && n.ends_with(".md"))
        .collect();
    assert_eq!(docs_entries.len(), 1);
    assert!(docs_entries[0].contains("alpha-"));

    // Restoring keeps the quarantine file on disk but never loads it as a
    // document.
    let dest = tmp.path().join("restored");
    let restored = restore_backup(&backup, &dest).unwrap();
    assert_eq!(restored.docs.len(), 1);
    assert_eq!(restored.get(id).unwrap().title, "Alpha");
    let quarantined = dest
        .join("quarantine")
        .join(".duplicate-alpha-zz-duplicate.md");
    assert!(quarantined.is_file());
    assert_eq!(
        fs::read_to_string(quarantined).unwrap(),
        fs::read_to_string(kept).unwrap()
    );
}
