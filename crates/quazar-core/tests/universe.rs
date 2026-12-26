mod common;

use chrono::{TimeZone, Utc};
use common::{new_universe, reopen};
use quazar_core::{slugify, DocType, Document, Priority, Universe};
use std::fs;

#[test]
fn create_open_layout_and_atomic_files() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().join("vault");
    let mut u = Universe::create(&dir, "My Universe", "quazar_blue").unwrap();
    assert!(dir.join("universe.toml").is_file());
    assert!(dir.join("docs").is_dir());
    assert!(dir.join("attachments").is_dir());
    assert!(dir.join(".trash").is_dir());
    assert!(dir.join("backups").is_dir());
    assert!(dir.join("index.sqlite").is_file());
    assert_eq!(u.meta.name, "My Universe");
    assert_eq!(u.meta.palette, "quazar_blue");
    assert_eq!(u.meta.format_version, 1);
    assert!(!u.meta.temporal_visible);

    let id = u.create_doc(DocType::Note, "Hello World!").unwrap();
    let doc = u.get(id).unwrap().clone();
    assert_eq!(doc.title, "Hello World!");
    assert_eq!(doc.doc_type, DocType::Note);
    assert!(doc.body.is_empty());
    let short: String = doc.id.simple().to_string().chars().take(8).collect();
    let expected_path = dir.join("docs").join(format!("hello-world-{short}.md"));
    assert_eq!(u.doc_file(id).unwrap(), expected_path);
    assert!(expected_path.is_file());
    let raw = fs::read_to_string(&expected_path).unwrap();
    assert!(raw.starts_with("---\n"));
    assert!(raw.contains("title: Hello World!"));
    assert!(raw.contains(&format!("id: {}", doc.id)));

    // No leftover temp files after atomic writes.
    let leftovers: Vec<String> = fs::read_dir(dir.join("docs"))
        .unwrap()
        .flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|n| n.starts_with('.') || n.contains(".tmp"))
        .collect();
    assert!(leftovers.is_empty(), "temp files left: {leftovers:?}");

    // Empty title gets the type default title.
    let id2 = u.create_doc(DocType::Task, "   ").unwrap();
    assert_eq!(u.get(id2).unwrap().title, "Untitled task");
    assert!(u.get(id2).unwrap().task.is_some());

    // Creating over an existing universe is refused; opening a missing one fails.
    assert!(Universe::create(&dir, "Again", "gargantua").is_err());
    assert!(Universe::open(&tmp.path().join("missing")).is_err());

    let before = u.docs.clone();
    let reopened = reopen(&u);
    assert_eq!(reopened.docs, before);
    assert_eq!(reopened.meta, u.meta);
}

#[test]
fn upsert_updates_existing_and_keeps_new_timestamps() {
    let (_tmp, mut u) = new_universe();
    let old_time = Utc.with_ymd_and_hms(2020, 1, 1, 0, 0, 0).unwrap();
    let mut doc = Document::new(DocType::Task, "Custom");
    doc.id = uuid::Uuid::new_v4();
    doc.created_at = old_time;
    doc.updated_at = old_time;
    doc.task.as_mut().unwrap().priority = Priority::High;
    let id = doc.id;
    u.upsert_doc(doc.clone()).unwrap();
    assert_eq!(u.get(id).unwrap(), &doc);
    assert_eq!(reopen(&u).get(id).unwrap(), &doc);

    // Upserting an existing document bumps updated_at and sets the title change.
    let mut edited = doc.clone();
    edited.body = "Updated body".into();
    u.upsert_doc(edited).unwrap();
    let after = u.get(id).unwrap();
    assert!(after.updated_at > old_time);
    assert_eq!(after.created_at, old_time);
    assert_eq!(after.body, "Updated body");
    assert_eq!(after.task.as_ref().unwrap().priority, Priority::High);
    assert_eq!(reopen(&u).get(id).unwrap(), after);
}

#[test]
fn touch_opened_updates_only_last_opened_at() {
    let (_tmp, mut u) = new_universe();
    let id = u.create_doc(DocType::Note, "Touch me").unwrap();
    let before = u.get(id).unwrap().clone();
    assert!(before.last_opened_at.is_none());
    std::thread::sleep(std::time::Duration::from_millis(5));
    u.touch_opened(id).unwrap();
    let after = u.get(id).unwrap().clone();
    assert!(after.last_opened_at.is_some());
    assert_eq!(after.updated_at, before.updated_at);
    assert_eq!(
        reopen(&u).get(id).unwrap().last_opened_at,
        after.last_opened_at
    );
    assert!(u.touch_opened(uuid::Uuid::new_v4()).is_err());
}

#[test]
fn list_universes_finds_only_valid_directories() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().join("vaults");
    fs::create_dir_all(&root).unwrap();
    let mut beta = Universe::create(&root.join("b"), "Beta", "gargantua").unwrap();
    beta.create_doc(DocType::Note, "One").unwrap();
    beta.create_doc(DocType::Note, "Two").unwrap();
    let alpha = Universe::create(&root.join("a"), "Alpha", "crimson").unwrap();
    let _ = alpha;

    fs::create_dir_all(root.join("not-a-universe")).unwrap();
    fs::write(root.join("not-a-universe/readme.txt"), "hi").unwrap();
    fs::create_dir_all(root.join("broken")).unwrap();
    fs::write(root.join("broken/universe.toml"), "this is not toml = [").unwrap();
    fs::write(root.join("stray-file"), "ignored").unwrap();

    let list = Universe::list(&root).unwrap();
    assert_eq!(list.len(), 2);
    assert_eq!(list[0].name, "Alpha");
    assert_eq!(list[0].palette, "crimson");
    assert_eq!(list[0].doc_count, 0);
    assert_eq!(list[1].name, "Beta");
    assert_eq!(list[1].palette, "gargantua");
    assert_eq!(list[1].doc_count, 2);
    assert_eq!(list[1].dir, root.join("b"));

    // Missing vault root yields an empty list rather than an error.
    assert!(Universe::list(&tmp.path().join("nope")).unwrap().is_empty());
}

#[test]
fn save_meta_persists_changes() {
    let (_tmp, mut u) = new_universe();
    let cid = u.create_constellation("Ideas", "#ff00ff").unwrap();
    u.meta.name = "Renamed".into();
    u.meta.palette = "monochrome".into();
    u.meta.temporal_visible = true;
    u.save_meta().unwrap();
    let reopened = reopen(&u);
    assert_eq!(reopened.meta.name, "Renamed");
    assert_eq!(reopened.meta.palette, "monochrome");
    assert!(reopened.meta.temporal_visible);
    assert_eq!(reopened.meta.constellations.len(), 1);
    assert_eq!(reopened.meta.constellations[0].id, cid);
    assert_eq!(reopened.meta.constellations[0].name, "Ideas");
    assert_eq!(reopened.meta.constellations[0].color, "#ff00ff");
}

#[test]
fn slugify_rules() {
    assert_eq!(slugify("Hello, World!"), "hello-world");
    assert_eq!(slugify("Привет мир"), "privet-mir");
    assert_eq!(slugify("Ёлка и щука"), "elka-i-shchuka");
    assert_eq!(slugify("C++ & Rust"), "c-rust");
    assert_eq!(slugify("  ---  "), "doc");
    assert_eq!(slugify(""), "doc");
    assert_eq!(slugify("🌌✨"), "doc");
    assert_eq!(
        slugify("Multi   space___underscore"),
        "multi-space-underscore"
    );
    let long = format!("{} end", "word ".repeat(40));
    let slug = slugify(&long);
    assert!(slug.len() <= 60);
    assert!(!slug.ends_with('-'));
    assert!(!slug.is_empty());
    let cyr_long = "привет ".repeat(30);
    assert!(slugify(&cyr_long).len() <= 60);
}

#[test]
fn get_mut_is_in_memory_only() {
    let (_tmp, mut u) = new_universe();
    let id = u.create_doc(DocType::Note, "Memory").unwrap();
    u.get_mut(id).unwrap().body = "unsaved".into();
    assert_eq!(u.get(id).unwrap().body, "unsaved");
    // Files on disk are not changed by get_mut.
    let reopened = reopen(&u);
    assert_eq!(reopened.get(id).unwrap().body, "");
}

#[test]
fn duplicate_id_files_are_quarantined_and_cannot_resurrect() {
    let (_tmp, mut u) = new_universe();
    let id = u.create_doc(DocType::Note, "Alpha").unwrap();
    let kept_file = u.doc_file(id).unwrap();
    let original = fs::read_to_string(&kept_file).unwrap();
    // Simulate an external duplicate file with the same id and stale content.
    // Its name sorts after the kept file (`alpha-<hex>.md`).
    let duplicate = kept_file.parent().unwrap().join("alpha-zz-duplicate.md");
    fs::write(&duplicate, &original).unwrap();
    assert!(duplicate.is_file());

    // Opening keeps the first file and quarantines the later duplicate.
    let mut reopened = reopen(&u);
    assert_eq!(reopened.docs.len(), 1);
    assert_eq!(reopened.get(id).unwrap().title, "Alpha");
    assert!(!duplicate.exists(), "duplicate left in docs root");
    let quarantine = reopened.docs_dir().join(".duplicates");
    let quarantined: Vec<_> = fs::read_dir(&quarantine)
        .unwrap()
        .flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();
    assert_eq!(quarantined.len(), 1);
    assert!(quarantined[0].starts_with(".duplicate-"));
    assert!(quarantined[0].contains("alpha-zz-duplicate.md"));

    // Edit and rename the kept document: the file gets a new slug that sorts
    // after the old duplicate name.
    let mut doc = reopened.get(id).unwrap().clone();
    doc.body = "Edited kept content".into();
    reopened.upsert_doc(doc).unwrap();
    reopened.rename_doc(id, "Zeta").unwrap();
    assert!(!kept_file.exists());

    // Reopening loads the edited, renamed kept document -- the stale
    // duplicate does not come back.
    let again = Universe::open(&reopened.dir).unwrap();
    assert_eq!(again.docs.len(), 1);
    let loaded = again.get(id).unwrap();
    assert_eq!(loaded.title, "Zeta");
    assert_eq!(loaded.body, "Edited kept content");
    // Quarantine file is still there but ignored.
    assert!(again.docs_dir().join(".duplicates").is_dir());
    // Third open is stable as well.
    let third = Universe::open(&again.dir).unwrap();
    assert_eq!(third.docs.len(), 1);
    assert_eq!(third.get(id).unwrap().title, "Zeta");
}
