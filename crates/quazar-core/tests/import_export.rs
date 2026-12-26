mod common;

use common::{new_universe, reopen};
use quazar_core::{from_markdown, to_markdown, DocType, Document, Priority};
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
    }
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
