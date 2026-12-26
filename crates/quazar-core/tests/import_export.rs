mod common;

use common::{new_universe, reopen};
use quazar_core::{
    from_markdown, to_markdown, AttachmentRef, DocType, Document, Priority, Universe,
    MAX_ATTACHMENTS_PER_DOC, MAX_ATTACHMENT_SIZE, MAX_ATTACHMENT_TOTAL_PER_DOC,
};
use std::collections::HashMap;
use std::fs;
use uuid::Uuid;

const PNG_BYTES: &[u8] = b"\x89PNG\r\n\x1a\nfake-image-content";

#[test]
fn import_markdown_dir_imports_titles_images_and_reports_problems() {
    let tmp = tempfile::tempdir().unwrap();
    let src = tmp.path().join("src");
    fs::create_dir_all(src.join("sub")).unwrap();
    fs::create_dir_all(src.join(".obsidian")).unwrap();

    // 1. Plain Markdown note with an H1 and a local image.
    fs::write(
        src.join("plain.md"),
        "# Plain Title\n\nBody of plain note with [[Link Target]].\n\n![pic](pic.png)\n",
    )
    .unwrap();
    fs::write(src.join("pic.png"), PNG_BYTES).unwrap();
    // Hidden directories are ignored.
    fs::write(src.join(".obsidian/secret.md"), "# Secret\n").unwrap();
    // Non-markdown files are ignored.
    fs::write(src.join("notes.txt"), "not markdown").unwrap();
    // 2. Our own frontmatter task in a subdirectory, referencing two images.
    let mut task = Document::new(DocType::Task, "Imported Task");
    task.tags = vec!["imported".into()];
    task.body = "Task body with ![shared](../pic.png) and ![outside](../../outside.png).\n".into();
    task.task.as_mut().unwrap().priority = Priority::High;
    let task_id = task.id;
    let task_md = to_markdown(&task).unwrap();
    fs::write(src.join("sub/note.md"), &task_md).unwrap();
    fs::write(tmp.path().join("outside.png"), PNG_BYTES).unwrap();
    // 3. Duplicate document id -> skipped (sorts after sub/note.md).
    fs::write(src.join("sub/zz-dup.md"), &task_md).unwrap();
    // 4. Malformed frontmatter -> skipped with warning.
    fs::write(src.join("broken.md"), "---\nid: [unclosed\n---\nBody\n").unwrap();
    // 5. Plain Markdown without a heading -> title from the file stem.
    fs::write(src.join("sub/no-title.md"), "Text without heading.\n").unwrap();
    // 6. Symlinked Markdown is not followed.
    #[cfg(unix)]
    std::os::unix::fs::symlink(src.join("plain.md"), src.join("linked.md")).unwrap();

    let (_tmp2, mut u) = new_universe();
    let report = u.import_markdown_dir(&src).unwrap();
    assert_eq!(report.imported, 3, "warnings: {:?}", report.warnings);
    assert_eq!(report.skipped, 2, "warnings: {:?}", report.warnings);
    assert!(report.warnings.iter().any(|w| w.contains("already exists")));
    assert!(report.warnings.iter().any(|w| w.contains("broken.md")));
    assert!(report.warnings.iter().any(|w| w.contains("outside")));
    assert_eq!(u.docs.len(), 3);
    assert!(u.docs.iter().all(|d| d.title != "Secret"));
    assert!(u
        .docs
        .iter()
        .all(|d| d.title != "Plain Title" || d.id != task_id));

    // Plain note: title from H1, body kept, attachment copied.
    let plain = u
        .docs
        .iter()
        .find(|d| d.title == "Plain Title")
        .expect("plain note imported");
    assert_eq!(plain.doc_type, DocType::Note);
    assert!(plain.body.starts_with("# Plain Title"));
    assert_eq!(u.unresolved_links(plain.id), vec!["Link Target"]);
    assert_eq!(plain.attachments.len(), 1);
    assert_eq!(plain.attachments[0].filename, "pic.png");
    let pic_path = u
        .attachment_path(plain.id, &plain.attachments[0])
        .expect("copied image exists");
    assert_eq!(fs::read(&pic_path).unwrap(), PNG_BYTES);
    assert!(u.doc_file(plain.id).unwrap().is_file());

    // Task with frontmatter: id, type, tags and priority preserved.
    let imported_task = u.get(task_id).expect("task id preserved");
    assert_eq!(imported_task.doc_type, DocType::Task);
    assert_eq!(imported_task.tags, vec!["imported".to_string()]);
    assert_eq!(
        imported_task.task.as_ref().unwrap().priority,
        Priority::High
    );
    assert_eq!(imported_task.body, task.body);
    // ../pic.png resolved inside the import root; ../../outside.png skipped.
    assert_eq!(imported_task.attachments.len(), 1);
    assert_eq!(imported_task.attachments[0].filename, "pic.png");
    let shared_path = u
        .attachment_path(task_id, &imported_task.attachments[0])
        .unwrap();
    assert_eq!(fs::read(&shared_path).unwrap(), PNG_BYTES);
    assert!(imported_task
        .attachments
        .iter()
        .all(|a| a.filename != "outside.png"));

    // File-stem fallback title.
    let stem_doc = u
        .docs
        .iter()
        .find(|d| d.title == "no-title")
        .expect("stem-titled note imported");
    assert_eq!(stem_doc.doc_type, DocType::Note);
    assert_eq!(stem_doc.body, "Text without heading.\n");

    // Second import: files with stable ids are skipped, plain notes re-import.
    let report2 = u.import_markdown_dir(&src).unwrap();
    assert_eq!(report2.imported, 2);
    assert_eq!(report2.skipped, 3);
    assert_eq!(u.docs.len(), 5);
    // Reload keeps everything.
    let reloaded = reopen(&u);
    assert_eq!(reloaded.docs.len(), 5);
    assert_eq!(reloaded.search("Imported Task", None).unwrap().len(), 1);

    // Importing a non-directory fails.
    assert!(u.import_markdown_dir(&src.join("plain.md")).is_err());
    assert!(u.import_markdown_dir(&tmp.path().join("missing")).is_err());
}

#[test]
fn export_markdown_dir_writes_docs_meta_and_attachments() {
    let tmp = tempfile::tempdir().unwrap();
    let (_tmp2, mut u) = new_universe();
    let alpha = u.create_doc(DocType::Note, "Alpha").unwrap();
    let beta = u.create_doc(DocType::Note, "Beta").unwrap();
    let mut alpha_doc = u.get(alpha).unwrap().clone();
    alpha_doc.body = "See [[Beta]] and ![[pic.png]] and ![[pic.png|pic alias]].\n".into();
    alpha_doc.tags = vec!["links".into()];
    u.upsert_doc(alpha_doc).unwrap();
    let att = u.add_attachment_bytes(alpha, "pic.png", PNG_BYTES).unwrap();
    // A hostile-looking title must still export to a flat safe filename.
    let evil = u.create_doc(DocType::Note, "../../Evil / Name").unwrap();
    let mut beta_doc = u.get(beta).unwrap().clone();
    beta_doc.body = "Back to [[Alpha]].\n".into();
    beta_doc.tags = vec!["b".into()];
    u.upsert_doc(beta_doc).unwrap();
    let _ = evil;

    let dest = tmp.path().join("export");
    u.export_markdown_dir(&dest).unwrap();

    // Meta file.
    let meta_text = fs::read_to_string(dest.join("universe.toml")).unwrap();
    assert!(meta_text.contains("Test Universe"));
    // Every document exported as a Markdown file in docs/.
    let exported_files: Vec<_> = fs::read_dir(dest.join("docs"))
        .unwrap()
        .flatten()
        .map(|e| e.path())
        .collect();
    assert_eq!(exported_files.len(), u.docs.len());
    let mut parsed: HashMap<Uuid, Document> = HashMap::new();
    for path in &exported_files {
        assert_eq!(path.parent().unwrap(), dest.join("docs"));
        let name = path.file_name().unwrap().to_str().unwrap();
        assert!(name.ends_with(".md"));
        assert!(!name.contains(".."));
        assert!(!name.contains('/') && !name.contains('\\'));
        let doc = from_markdown(&fs::read_to_string(path).unwrap()).unwrap();
        parsed.insert(doc.id, doc);
    }
    for doc in &u.docs {
        let exported = parsed.get(&doc.id).expect("doc exported");
        assert_eq!(exported, doc, "export changed document {}", doc.title);
    }
    // Wikilinks and embeds are preserved verbatim in the Markdown.
    let alpha_export = &parsed[&alpha];
    assert!(alpha_export.body.contains("[[Beta]]"));
    assert!(alpha_export.body.contains("![[pic.png]]"));
    assert!(alpha_export.body.contains("![[pic.png|pic alias]]"));
    // Attachment bytes copied under attachments/<doc-uuid>/.
    let exported_att = dest
        .join("attachments")
        .join(alpha.to_string())
        .join(&att.stored_name);
    assert_eq!(fs::read(&exported_att).unwrap(), PNG_BYTES);

    // Re-exporting over the same destination succeeds.
    u.export_markdown_dir(&dest).unwrap();

    // Importing the exported docs into a fresh universe preserves content.
    let (_tmp3, mut fresh) = new_universe();
    let report = fresh.import_markdown_dir(&dest).unwrap();
    assert_eq!(report.imported, u.docs.len());
    assert_eq!(report.skipped, 0, "warnings: {:?}", report.warnings);
    for doc in &u.docs {
        let imported = fresh.get(doc.id).expect("imported exported doc");
        assert_eq!(imported.title, doc.title);
        assert_eq!(imported.body, doc.body);
        assert_eq!(imported.doc_type, doc.doc_type);
        assert_eq!(imported.tags, doc.tags);
        assert_eq!(imported.attachments, doc.attachments);
    }
    // Attachment binaries round-trip through export -> import.
    let imported_alpha = fresh.get(alpha).expect("alpha imported");
    let imported_att = imported_alpha
        .attachments
        .iter()
        .find(|a| a.stored_name == att.stored_name)
        .expect("attachment ref present");
    let restored_path = fresh
        .attachment_path(alpha, imported_att)
        .expect("attachment binary restored on import");
    assert_eq!(fs::read(restored_path).unwrap(), PNG_BYTES);
}

#[test]
fn export_into_nonexistent_nested_directory_creates_it() {
    let tmp = tempfile::tempdir().unwrap();
    let (_tmp2, mut u) = new_universe();
    u.create_doc(DocType::Note, "One").unwrap();
    let dest = tmp.path().join("a/b/c");
    u.export_markdown_dir(&dest).unwrap();
    assert!(dest.join("universe.toml").is_file());
    assert!(dest.join("docs").is_dir());
    assert!(dest.join("attachments").is_dir());
}

#[test]
fn re_export_replaces_stale_docs_and_attachments() {
    let tmp = tempfile::tempdir().unwrap();
    let (_tmp2, mut u) = new_universe();
    let alpha = u.create_doc(DocType::Note, "Alpha").unwrap();
    let beta = u.create_doc(DocType::Note, "Beta").unwrap();
    let att_alpha = u
        .add_attachment_bytes(alpha, "a.txt", b"alpha bytes")
        .unwrap();
    let att_beta = u
        .add_attachment_bytes(beta, "b.txt", b"beta bytes")
        .unwrap();
    let dest = tmp.path().join("export");
    u.export_markdown_dir(&dest).unwrap();
    let first_docs: Vec<String> = fs::read_dir(dest.join("docs"))
        .unwrap()
        .flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();
    assert_eq!(first_docs.len(), 2);
    assert!(dest
        .join("attachments")
        .join(beta.to_string())
        .join(&att_beta.stored_name)
        .is_file());

    // Rename one document and delete the other, then re-export to same dest.
    u.rename_doc(alpha, "Gamma").unwrap();
    u.delete_doc(beta).unwrap();
    u.export_markdown_dir(&dest).unwrap();

    let names: Vec<String> = fs::read_dir(dest.join("docs"))
        .unwrap()
        .flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();
    assert_eq!(names.len(), 1, "stale docs left behind: {names:?}");
    assert!(names[0].contains("gamma"), "unexpected file: {names:?}");
    assert!(!names[0].contains("alpha"));
    for old in &first_docs {
        assert!(
            !dest.join("docs").join(old).exists(),
            "old export file still present: {old}"
        );
    }
    // Only current attachments remain.
    assert!(dest
        .join("attachments")
        .join(alpha.to_string())
        .join(&att_alpha.stored_name)
        .is_file());
    assert!(!dest.join("attachments").join(beta.to_string()).exists());
    let att_dirs: Vec<String> = fs::read_dir(dest.join("attachments"))
        .unwrap()
        .flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();
    assert_eq!(att_dirs, vec![alpha.to_string()]);

    // Importing the re-exported directory yields only current docs/content.
    let (_tmp3, mut fresh) = new_universe();
    let report = fresh.import_markdown_dir(&dest).unwrap();
    assert_eq!(report.imported, 1);
    assert_eq!(report.skipped, 0, "warnings: {:?}", report.warnings);
    assert_eq!(fresh.docs.len(), 1);
    let imported = fresh.get(alpha).expect("renamed doc imported");
    assert_eq!(imported.title, "Gamma");
    assert!(fresh.get(beta).is_none());
    assert_eq!(imported.attachments, vec![att_alpha.clone()]);
    let restored_path = fresh
        .attachment_path(alpha, &att_alpha)
        .expect("attachment binary restored");
    assert_eq!(fs::read(restored_path).unwrap(), b"alpha bytes");
}

#[test]
fn import_copies_frontmatter_attachment_binaries_and_warns() {
    let tmp = tempfile::tempdir().unwrap();
    let src = tmp.path().join("src");
    fs::create_dir_all(src.join("docs")).unwrap();
    let doc_id = Uuid::new_v4();
    let good_sha = "2cf24dba5fb0a30e26e83b2ac5b9e29e1b161e5c1fa7425e73043362938b9824"; // "hello"
    let good_stored = "2cf24dba5fb0-hello.txt";
    let mut doc = Document::new(DocType::Note, "With binaries");
    doc.id = doc_id;
    doc.attachments = vec![
        AttachmentRef {
            filename: "hello.txt".into(),
            stored_name: good_stored.into(),
            sha256: good_sha.into(),
            size: 5,
            mime: Some("text/plain".into()),
        },
        AttachmentRef {
            filename: "missing.txt".into(),
            stored_name: "000000000000-missing.txt".into(),
            sha256: "0".repeat(64),
            size: 1,
            mime: None,
        },
        AttachmentRef {
            filename: "wrong.txt".into(),
            stored_name: "000000000000-wrong.txt".into(),
            sha256: "f".repeat(64),
            size: 5,
            mime: None,
        },
        AttachmentRef {
            filename: "evil.txt".into(),
            stored_name: "../evil.txt".into(),
            sha256: "0".repeat(64),
            size: 1,
            mime: None,
        },
    ];
    fs::write(src.join("docs/note.md"), to_markdown(&doc).unwrap()).unwrap();
    let src_att_dir = src.join("attachments").join(doc_id.to_string());
    fs::create_dir_all(&src_att_dir).unwrap();
    fs::write(src_att_dir.join(good_stored), b"hello").unwrap();
    fs::write(src_att_dir.join("000000000000-wrong.txt"), b"wrong").unwrap();

    let (_tmp2, mut u) = new_universe();
    let report = u.import_markdown_dir(&src).unwrap();
    assert_eq!(report.imported, 1);
    assert_eq!(report.skipped, 0);
    let warnings = report.warnings.join("\n");
    assert!(warnings.contains("unsafe stored name"), "{warnings}");
    assert!(warnings.contains("missing attachment file"), "{warnings}");
    assert!(warnings.contains("checksum mismatch"), "{warnings}");

    let imported = u.get(doc_id).expect("doc imported");
    // Only the valid, copied attachment reference remains in the document.
    assert_eq!(imported.attachments.len(), 1);
    assert_eq!(imported.attachments[0].stored_name, good_stored);
    let hello = &imported.attachments[0];
    let hello_path = u
        .attachment_path(doc_id, hello)
        .expect("valid binary copied");
    assert_eq!(fs::read(hello_path).unwrap(), b"hello");
    let att_dir = u.attachments_dir().join(doc_id.to_string());
    for bad in ["000000000000-missing.txt", "000000000000-wrong.txt"] {
        let bad_ref = AttachmentRef {
            filename: "bad.txt".into(),
            stored_name: bad.into(),
            sha256: String::new(),
            size: 0,
            mime: None,
        };
        assert!(u.attachment_path(doc_id, &bad_ref).is_none());
        assert!(!att_dir.join(bad).exists());
    }
    assert!(!u.dir.join("evil.txt").exists());
    assert!(!u.attachments_dir().join("evil.txt").exists());
}

#[test]
fn export_refuses_universe_overlap_and_unrelated_directories() {
    let tmp = tempfile::tempdir().unwrap();
    let (_keep, mut u) = new_universe();
    let doc_id = u.create_doc(DocType::Note, "Keep me").unwrap();
    // Marker files in the universe that must survive every rejected export.
    fs::create_dir_all(u.trash_dir()).unwrap();
    fs::write(u.trash_dir().join("marker.txt"), b"trash").unwrap();
    fs::create_dir_all(u.backups_dir()).unwrap();
    fs::write(u.backups_dir().join("marker.zip"), b"backup").unwrap();

    // 1. Unrelated directory with user files: rejected, nothing changed.
    let unrelated = tmp.path().join("Documents");
    fs::create_dir_all(&unrelated).unwrap();
    fs::write(unrelated.join("keep.txt"), b"precious").unwrap();
    assert!(u.export_markdown_dir(&unrelated).is_err());
    assert_eq!(fs::read(unrelated.join("keep.txt")).unwrap(), b"precious");
    assert!(!unrelated.join("universe.toml").exists());
    assert!(!unrelated.join("docs").exists());
    assert_eq!(fs::read_dir(&unrelated).unwrap().count(), 1);

    // 2. Export to the universe directory itself.
    let docs_before: Vec<_> = fs::read_dir(u.docs_dir())
        .unwrap()
        .flatten()
        .map(|e| e.file_name())
        .collect();
    assert!(u.export_markdown_dir(&u.dir).is_err());
    assert!(u.dir.join("universe.toml").is_file());
    assert_eq!(
        fs::read(u.trash_dir().join("marker.txt")).unwrap(),
        b"trash"
    );
    assert_eq!(
        fs::read(u.backups_dir().join("marker.zip")).unwrap(),
        b"backup"
    );
    assert!(u.index_path().is_file());
    assert!(u.get(doc_id).is_some());
    let docs_after: Vec<_> = fs::read_dir(u.docs_dir())
        .unwrap()
        .flatten()
        .map(|e| e.file_name())
        .collect();
    assert_eq!(docs_before, docs_after);

    // 3. Export inside the universe (nonexistent nested path) is rejected
    // before creating anything.
    let nested = u.dir.join("nested").join("export");
    assert!(u.export_markdown_dir(&nested).is_err());
    assert!(!u.dir.join("nested").exists());

    // 4. Vault root containing this and another universe.
    let root = tmp.path().join("vaults");
    let mut u1 = Universe::create(&root.join("u1"), "U1", "gargantua").unwrap();
    let mut u2 = Universe::create(&root.join("u2"), "U2", "gargantua").unwrap();
    let id1 = u1.create_doc(DocType::Note, "One").unwrap();
    let id2 = u2.create_doc(DocType::Note, "Two").unwrap();
    assert!(u1.export_markdown_dir(&root).is_err());
    assert!(!root.join("universe.toml").exists());
    assert!(!root.join("docs").exists());
    assert!(u1.get(id1).is_some());
    assert!(u2.get(id2).is_some());
    assert!(root.join("u1/universe.toml").is_file());
    assert!(root.join("u2/universe.toml").is_file());
    // Exporting over a sibling universe directory is rejected too (it has
    // .trash/, backups/, index.sqlite, so it is not a plain previous export).
    assert!(u1.export_markdown_dir(&root.join("u2")).is_err());
    assert!(u2.get(id2).is_some());
    assert!(root.join("u2/.trash").is_dir());
    assert!(root.join("u2/backups").is_dir());
    assert!(root.join("u2/index.sqlite").is_file());

    // 5. Symlinked parent pointing inside the universe is rejected.
    #[cfg(unix)]
    {
        let link = tmp.path().join("link-to-docs");
        std::os::unix::fs::symlink(u.docs_dir(), &link).unwrap();
        let via_link = link.join("export-out");
        assert!(u.export_markdown_dir(&via_link).is_err());
        assert!(!u.docs_dir().join("export-out").exists());
        assert!(!u.dir.join("export-out").exists());
    }

    // 6. An empty existing directory is allowed and a previous recognized
    // export can be replaced cleanly (re-export replaces stale content).
    let empty = tmp.path().join("empty-export");
    fs::create_dir(&empty).unwrap();
    u.export_markdown_dir(&empty).unwrap();
    assert!(empty.join("universe.toml").is_file());
    assert!(empty.join("docs").is_dir());
    assert!(empty.join("attachments").is_dir());
    assert!(u.export_markdown_dir(&empty).is_ok());

    // 7. A plain directory containing only a stray file plus universe.toml is
    // still rejected (unexpected entry), keeping the stray file intact.
    let fake_export = tmp.path().join("fake-export");
    fs::create_dir(&fake_export).unwrap();
    fs::write(fake_export.join("universe.toml"), b"old").unwrap();
    fs::write(fake_export.join("keep.txt"), b"mine").unwrap();
    assert!(u.export_markdown_dir(&fake_export).is_err());
    assert_eq!(fs::read(fake_export.join("keep.txt")).unwrap(), b"mine");
    assert_eq!(fs::read(fake_export.join("universe.toml")).unwrap(), b"old");
}

fn write_import_attachment_fixture(
    tmp: &std::path::Path,
    doc: &Document,
    files: &[(String, Vec<u8>)],
) -> std::path::PathBuf {
    let src = tmp.join("src");
    fs::create_dir_all(src.join("docs")).unwrap();
    fs::create_dir_all(src.join("attachments").join(doc.id.to_string())).unwrap();
    fs::write(src.join("docs/note.md"), to_markdown(doc).unwrap()).unwrap();
    for (stored, bytes) in files {
        fs::write(
            src.join("attachments")
                .join(doc.id.to_string())
                .join(stored),
            bytes,
        )
        .unwrap();
    }
    src
}

#[test]
fn import_rejects_invalid_attachment_refs_with_store_validation() {
    let tmp = tempfile::tempdir().unwrap();
    let doc_id = Uuid::new_v4();
    let mk = |filename: &str, stored: &str| AttachmentRef {
        filename: filename.into(),
        stored_name: stored.into(),
        sha256: String::new(),
        size: 1,
        mime: None,
    };
    let mut doc = Document::new(DocType::Note, "Crafted attachments");
    doc.id = doc_id;
    doc.attachments = vec![
        mk("evil.svg", "aaaa00000000-evil.svg"),
        mk("script.sh", "bbbb00000000-script.sh"),
        mk("innocent.txt", "cccc00000000-innocent.txt"),
        mk("ok.txt", "dddd00000000-ok.txt"),
        mk("name.txt", "eeee00000000-mismatch.svg"),
    ];
    let src = write_import_attachment_fixture(
        tmp.path(),
        &doc,
        &[
            ("aaaa00000000-evil.svg".into(), b"<svg/>".to_vec()),
            ("bbbb00000000-script.sh".into(), b"#!/bin/sh".to_vec()),
            (
                "cccc00000000-innocent.txt".into(),
                b"\x7fELF\x02\x01\x01\x00".to_vec(),
            ),
            ("dddd00000000-ok.txt".into(), b"fine".to_vec()),
            ("eeee00000000-mismatch.svg".into(), b"<svg/>".to_vec()),
        ],
    );

    let (_tmp2, mut u) = new_universe();
    let report = u.import_markdown_dir(&src).unwrap();
    assert_eq!(report.imported, 1);
    assert_eq!(report.skipped, 0);
    let warnings = report.warnings.join("\n");
    assert!(warnings.contains("evil.svg"), "{warnings}");
    assert!(warnings.contains("script.sh"), "{warnings}");
    assert!(warnings.contains("innocent.txt"), "{warnings}");
    assert!(
        warnings.contains("executable files are not allowed"),
        "{warnings}"
    );
    assert!(warnings.contains("mismatch.svg"), "{warnings}");

    let imported = u.get(doc_id).expect("doc imported");
    assert_eq!(imported.attachments.len(), 1);
    assert_eq!(imported.attachments[0].stored_name, "dddd00000000-ok.txt");
    let att_dir = u.attachments_dir().join(doc_id.to_string());
    let copied: Vec<String> = fs::read_dir(&att_dir)
        .unwrap()
        .flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();
    assert_eq!(copied, vec!["dddd00000000-ok.txt".to_string()]);
    let ok_path = u
        .attachment_path(doc_id, &imported.attachments[0])
        .expect("valid attachment copied");
    assert_eq!(fs::read(ok_path).unwrap(), b"fine");

    // Invalid refs/files were dropped: no file, no resolvable path.
    for (filename, stored) in [
        ("evil.svg", "aaaa00000000-evil.svg"),
        ("script.sh", "bbbb00000000-script.sh"),
        ("innocent.txt", "cccc00000000-innocent.txt"),
        ("name.txt", "eeee00000000-mismatch.svg"),
    ] {
        let bad = mk(filename, stored);
        assert!(!att_dir.join(stored).exists(), "{stored} copied");
        assert!(u.attachment_path(doc_id, &bad).is_none());
        assert!(imported.attachments.iter().all(|a| a.stored_name != stored));
    }
}

#[test]
fn import_truncates_attachment_refs_at_twenty_per_document() {
    let tmp = tempfile::tempdir().unwrap();
    let doc_id = Uuid::new_v4();
    let mut doc = Document::new(DocType::Note, "Too many attachments");
    doc.id = doc_id;
    let mut files = Vec::new();
    for i in 0..25 {
        let filename = format!("file{i}.txt");
        let stored = format!("stored{i:02}-file{i}.txt");
        doc.attachments.push(AttachmentRef {
            filename,
            stored_name: stored.clone(),
            sha256: String::new(),
            size: 0,
            mime: None,
        });
        files.push((stored, format!("data-{i}").into_bytes()));
    }
    let src = write_import_attachment_fixture(tmp.path(), &doc, &files);

    let (_tmp2, mut u) = new_universe();
    let report = u.import_markdown_dir(&src).unwrap();
    assert_eq!(report.imported, 1);
    assert_eq!(report.skipped, 0);
    let warnings = report.warnings.join("\n");
    assert!(
        warnings.contains(&format!("{MAX_ATTACHMENTS_PER_DOC}-per-document limit")),
        "{warnings}"
    );
    assert!(
        warnings.contains("dropped 5 attachment reference"),
        "{warnings}"
    );

    let imported = u.get(doc_id).expect("doc imported");
    assert_eq!(imported.attachments.len(), MAX_ATTACHMENTS_PER_DOC);
    let att_dir = u.attachments_dir().join(doc_id.to_string());
    assert_eq!(
        fs::read_dir(&att_dir).unwrap().count(),
        MAX_ATTACHMENTS_PER_DOC
    );
    for i in 0..25 {
        let stored = format!("stored{i:02}-file{i}.txt");
        let exists = att_dir.join(&stored).exists();
        assert_eq!(exists, i < MAX_ATTACHMENTS_PER_DOC, "index {i}");
        if i >= MAX_ATTACHMENTS_PER_DOC {
            let bad = AttachmentRef {
                filename: format!("file{i}.txt"),
                stored_name: stored,
                sha256: String::new(),
                size: 0,
                mime: None,
            };
            assert!(u.attachment_path(doc_id, &bad).is_none());
        }
    }
}

#[test]
fn import_enforces_per_document_total_attachment_budget() {
    // 64 MiB budget; three 25 MiB files: first two fit (50 MiB), third is
    // dropped before being read into memory (sparse source files keep the
    // test fast).
    assert_eq!(MAX_ATTACHMENT_TOTAL_PER_DOC, 64 * 1024 * 1024);
    let tmp = tempfile::tempdir().unwrap();
    let doc_id = Uuid::new_v4();
    let mut doc = Document::new(DocType::Note, "Budget limit");
    doc.id = doc_id;
    let stored_names: Vec<String> = (0..3).map(|i| format!("big{i}-blob.txt")).collect();
    for (i, stored) in stored_names.iter().enumerate() {
        doc.attachments.push(AttachmentRef {
            filename: format!("blob{i}.txt"),
            stored_name: stored.clone(),
            sha256: String::new(),
            size: MAX_ATTACHMENT_SIZE,
            mime: None,
        });
    }
    let src = tmp.path().join("src");
    fs::create_dir_all(src.join("docs")).unwrap();
    let src_att = src.join("attachments").join(doc_id.to_string());
    fs::create_dir_all(&src_att).unwrap();
    fs::write(src.join("docs/note.md"), to_markdown(&doc).unwrap()).unwrap();
    for stored in &stored_names {
        let file = fs::File::create(src_att.join(stored)).unwrap();
        file.set_len(MAX_ATTACHMENT_SIZE).unwrap();
    }

    let (_tmp2, mut u) = new_universe();
    let report = u.import_markdown_dir(&src).unwrap();
    assert_eq!(report.imported, 1);
    let warnings = report.warnings.join("\n");
    assert!(warnings.contains("size budget"), "{warnings}");
    assert!(warnings.contains(&stored_names[2]), "{warnings}");

    let imported = u.get(doc_id).expect("doc imported");
    assert_eq!(imported.attachments.len(), 2);
    assert_eq!(imported.attachments[0].stored_name, stored_names[0]);
    assert_eq!(imported.attachments[1].stored_name, stored_names[1]);
    let att_dir = u.attachments_dir().join(doc_id.to_string());
    assert!(att_dir.join(&stored_names[0]).is_file());
    assert!(att_dir.join(&stored_names[1]).is_file());
    assert!(!att_dir.join(&stored_names[2]).exists());
    let total: u64 = imported.attachments.iter().map(|a| a.size).sum();
    assert_eq!(total, 2 * MAX_ATTACHMENT_SIZE);
    assert!(total <= MAX_ATTACHMENT_TOTAL_PER_DOC);
}
