mod common;

use common::{new_universe, reopen};
use quazar_core::{AttachmentRef, DocType, MAX_ATTACHMENTS_PER_DOC, MAX_ATTACHMENT_SIZE};
use std::fs;
use std::io::Write;
use uuid::Uuid;

#[test]
fn add_attachment_bytes_fields_allowlist_and_dedupe() {
    let (_tmp, mut u) = new_universe();
    let doc = u.create_doc(DocType::Note, "Attachments").unwrap();
    let bytes = b"hello";

    let first = u
        .add_attachment_bytes(doc, "My Photo (1).png", bytes)
        .unwrap();
    assert_eq!(first.filename, "My Photo (1).png");
    assert_eq!(
        first.sha256,
        "2cf24dba5fb0a30e26e83b2ac5b9e29e1b161e5c1fa7425e73043362938b9824"
    );
    assert_eq!(first.size, 5);
    assert_eq!(first.mime.as_deref(), Some("image/png"));
    assert_eq!(first.stored_name, "2cf24dba5fb0-My_Photo__1_.png");
    let path = u.attachment_path(doc, &first).expect("path resolves");
    assert_eq!(
        path,
        u.attachments_dir()
            .join(doc.to_string())
            .join(&first.stored_name)
    );
    assert_eq!(fs::read(&path).unwrap(), bytes);
    assert_eq!(u.get(doc).unwrap().attachments, vec![first.clone()]);

    // Same content + same name dedupes: same ref, no extra entry or file.
    let again = u
        .add_attachment_bytes(doc, "My Photo (1).png", bytes)
        .unwrap();
    assert_eq!(again, first);
    assert_eq!(u.get(doc).unwrap().attachments.len(), 1);

    // Same content with a different name is stored as a new reference.
    let second = u.add_attachment_bytes(doc, "copy.png", bytes).unwrap();
    assert_eq!(second.sha256, first.sha256);
    assert_ne!(second.stored_name, first.stored_name);
    assert_eq!(second.stored_name, "2cf24dba5fb0-copy.png");
    assert_eq!(u.get(doc).unwrap().attachments.len(), 2);
    assert!(u.attachment_path(doc, &second).unwrap().is_file());

    // Persisted across reload.
    let reloaded = reopen(&u);
    assert_eq!(reloaded.get(doc).unwrap().attachments.len(), 2);
    assert!(reloaded.attachment_path(doc, &first).unwrap().is_file());

    // Extension allowlist and MIME detection.
    let doc2 = u.create_doc(DocType::AttachmentDoc, "Types").unwrap();
    let cases = [
        ("a.png", "image/png"),
        ("b.jpg", "image/jpeg"),
        ("c.jpeg", "image/jpeg"),
        ("d.webp", "image/webp"),
        ("e.gif", "image/gif"),
        ("f.pdf", "application/pdf"),
        ("g.txt", "text/plain"),
        ("h.md", "text/markdown"),
        ("i.csv", "text/csv"),
        ("j.json", "application/json"),
        ("UPPER.PNG", "image/png"),
    ];
    for (idx, (name, mime)) in cases.iter().enumerate() {
        let data = format!("content-{idx}");
        let att = u.add_attachment_bytes(doc2, name, data.as_bytes()).unwrap();
        assert_eq!(att.mime.as_deref(), Some(*mime), "mime for {name}");
        assert_eq!(att.size, data.len() as u64);
        assert!(att.stored_name.ends_with(name));
    }
    assert_eq!(u.get(doc2).unwrap().attachments.len(), cases.len());
}

#[test]
fn reject_disallowed_extensions_executables_and_bad_names() {
    let (_tmp, mut u) = new_universe();
    let doc = u.create_doc(DocType::Note, "Reject").unwrap();
    let bad_names = [
        "vector.svg",
        "page.html",
        "page.htm",
        "app.js",
        "program.exe",
        "script.sh",
        "library.so",
        "diagram.svgz",
        "noextension",
        "trailing.",
        "",
        "../evil.txt",
        "dir/file.txt",
        "dir\\file.txt",
        "bad\0name.txt",
        "..",
        ".",
        "double..dot.txt",
        "line\nbreak.txt",
    ];
    for name in bad_names {
        let err = u.add_attachment_bytes(doc, name, b"data");
        assert!(err.is_err(), "name {name:?} should be rejected");
    }
    // Executable content is rejected even with an allow-listed extension.
    assert!(u
        .add_attachment_bytes(doc, "innocent.txt", b"\x7fELF\x02\x01\x01\x00")
        .is_err());
    assert!(u.get(doc).unwrap().attachments.is_empty());
    let att_dir = u.attachments_dir().join(doc.to_string());
    assert!(!att_dir.exists());

    // Spaces inside the name are fine.
    let ok = u
        .add_attachment_bytes(doc, "my notes (final).txt", b"ok")
        .unwrap();
    assert_eq!(ok.filename, "my notes (final).txt");
    assert!(u.get(doc).unwrap().attachments.len() == 1);
}

#[test]
fn size_and_count_limits() {
    let (_tmp, mut u) = new_universe();
    let doc = u.create_doc(DocType::Note, "Limits").unwrap();

    // One byte over the 25 MB limit is rejected.
    let too_big = vec![0u8; MAX_ATTACHMENT_SIZE as usize + 1];
    let err = u.add_attachment_bytes(doc, "big.txt", &too_big);
    assert!(err.is_err());
    assert!(u.get(doc).unwrap().attachments.is_empty());
    drop(too_big);

    // The same limit applies when copying from a file (checked via metadata).
    let src_dir = tempfile::tempdir().unwrap();
    let big_file = src_dir.path().join("big.txt");
    {
        let mut f = fs::File::create(&big_file).unwrap();
        f.set_len(MAX_ATTACHMENT_SIZE + 1).unwrap();
        f.flush().unwrap();
    }
    assert!(u.add_attachment(doc, &big_file).is_err());
    assert!(u.get(doc).unwrap().attachments.is_empty());

    // Maximum of 20 attachments per document.
    for i in 0..MAX_ATTACHMENTS_PER_DOC {
        let name = format!("file{i}.txt");
        let data = format!("unique-content-{i}");
        u.add_attachment_bytes(doc, &name, data.as_bytes()).unwrap();
    }
    assert_eq!(
        u.get(doc).unwrap().attachments.len(),
        MAX_ATTACHMENTS_PER_DOC
    );
    let over = u.add_attachment_bytes(doc, "file20.txt", b"one too many");
    assert!(over.is_err());
    assert_eq!(
        u.get(doc).unwrap().attachments.len(),
        MAX_ATTACHMENTS_PER_DOC
    );

    // Re-adding an identical existing attachment still dedupes at the limit.
    let existing = u
        .add_attachment_bytes(doc, "file0.txt", b"unique-content-0")
        .unwrap();
    assert_eq!(existing.filename, "file0.txt");
    assert_eq!(
        u.get(doc).unwrap().attachments.len(),
        MAX_ATTACHMENTS_PER_DOC
    );

    let reloaded = reopen(&u);
    assert_eq!(
        reloaded.get(doc).unwrap().attachments.len(),
        MAX_ATTACHMENTS_PER_DOC
    );
}

#[test]
fn add_attachment_from_file_and_reject_symlinks() {
    let (_tmp, mut u) = new_universe();
    let doc = u.create_doc(DocType::Note, "Files").unwrap();
    let src_dir = tempfile::tempdir().unwrap();
    let real = src_dir.path().join("report.txt");
    fs::write(&real, b"quarterly report").unwrap();

    let att = u.add_attachment(doc, &real).unwrap();
    assert_eq!(att.filename, "report.txt");
    assert_eq!(att.size, 16);
    assert_eq!(att.mime.as_deref(), Some("text/plain"));
    let stored_path = u.attachment_path(doc, &att).unwrap();
    assert!(stored_path.is_file());
    assert_eq!(fs::read(&stored_path).unwrap(), b"quarterly report");
    // Source file is left in place.
    assert!(real.is_file());
    assert_eq!(u.get(doc).unwrap().attachments.len(), 1);

    // Missing file and directories are rejected.
    assert!(u
        .add_attachment(doc, &src_dir.path().join("missing.txt"))
        .is_err());
    assert!(u.add_attachment(doc, src_dir.path()).is_err());

    // Symlink sources are rejected, even with an allow-listed looking name.
    #[cfg(unix)]
    {
        let link = src_dir.path().join("link.txt");
        std::os::unix::fs::symlink(&real, &link).unwrap();
        assert!(u.add_attachment(doc, &link).is_err());
        assert!(u.add_attachment(doc, &real).is_ok());
    }

    // Disallowed extension from a real file is rejected.
    let evil = src_dir.path().join("evil.sh");
    fs::write(&evil, b"#!/bin/sh\necho hi").unwrap();
    assert!(u.add_attachment(doc, &evil).is_err());
    // Re-adding the same real file deduped instead of creating a second entry.
    assert_eq!(u.get(doc).unwrap().attachments.len(), 1);
}

#[test]
fn remove_attachment_respects_other_references() {
    let (_tmp, mut u) = new_universe();
    let doc = u.create_doc(DocType::Note, "Remove").unwrap();
    let att = u.add_attachment_bytes(doc, "a.txt", b"content").unwrap();
    let stored_path = u.attachment_path(doc, &att).unwrap();

    // Duplicate the reference inside the same document.
    let mut edited = u.get(doc).unwrap().clone();
    edited.attachments.push(att.clone());
    u.upsert_doc(edited).unwrap();
    assert_eq!(u.get(doc).unwrap().attachments.len(), 2);

    u.remove_attachment(doc, &att.stored_name).unwrap();
    assert_eq!(u.get(doc).unwrap().attachments.len(), 1);
    assert!(stored_path.is_file(), "still referenced by the document");

    u.remove_attachment(doc, &att.stored_name).unwrap();
    assert!(u.get(doc).unwrap().attachments.is_empty());
    assert!(!stored_path.exists(), "last reference removes the file");
    assert!(!u.attachments_dir().join(doc.to_string()).exists());

    // Missing refs and unsafe stored names are errors.
    assert!(u.remove_attachment(doc, &att.stored_name).is_err());
    assert!(u.remove_attachment(doc, "../escape.txt").is_err());
    assert!(u.remove_attachment(doc, "a/b.txt").is_err());
    assert!(u.remove_attachment(Uuid::new_v4(), "x.txt").is_err());

    // Re-adding after removal recreates the stored file.
    let again = u.add_attachment_bytes(doc, "a.txt", b"content").unwrap();
    assert!(u.attachment_path(doc, &again).unwrap().is_file());
    let reloaded = reopen(&u);
    assert_eq!(reloaded.get(doc).unwrap().attachments.len(), 1);
}

#[test]
fn attachment_path_checks_containment_and_symlink_escapes() {
    let (_tmp, mut u) = new_universe();
    let doc = u.create_doc(DocType::Note, "Paths").unwrap();
    let att = u.add_attachment_bytes(doc, "safe.txt", b"safe").unwrap();
    assert!(u.attachment_path(doc, &att).is_some());

    let make_ref = |stored: &str| AttachmentRef {
        filename: stored.to_string(),
        stored_name: stored.to_string(),
        sha256: "0".repeat(64),
        size: 1,
        mime: None,
    };

    // Traversal / absolute / separator stored names never resolve.
    let outside = u.dir.join("outside.txt");
    fs::write(&outside, b"outside").unwrap();
    for bad in [
        "../outside.txt",
        "../../etc/passwd",
        "/etc/passwd",
        "sub/file.txt",
        "sub\\file.txt",
        "..",
        "",
        "bad\0name",
    ] {
        assert!(
            u.attachment_path(doc, &make_ref(bad)).is_none(),
            "unsafe stored name resolved: {bad:?}"
        );
    }

    // A symlink inside attachments pointing outside is rejected.
    #[cfg(unix)]
    {
        let link = u.attachments_dir().join(doc.to_string()).join("escape.txt");
        std::os::unix::fs::symlink(&outside, &link).unwrap();
        assert!(u.attachment_path(doc, &make_ref("escape.txt")).is_none());

        // A symlink that stays inside the attachments directory is fine.
        let inside_link = u.attachments_dir().join(doc.to_string()).join("alias.txt");
        std::os::unix::fs::symlink(
            u.attachments_dir()
                .join(doc.to_string())
                .join(&att.stored_name),
            &inside_link,
        )
        .unwrap();
        assert!(u.attachment_path(doc, &make_ref("alias.txt")).is_some());
    }

    // Removing the attachment makes the path disappear.
    u.remove_attachment(doc, &att.stored_name).unwrap();
    assert!(u.attachment_path(doc, &att).is_none());
    // The file outside the vault was never touched.
    assert!(outside.is_file());
}

#[test]
fn dedupe_restores_missing_stored_file() {
    let (_tmp, mut u) = new_universe();
    let doc = u.create_doc(DocType::Note, "Dedupe restore").unwrap();
    let bytes = b"attachment bytes to restore";
    let first = u.add_attachment_bytes(doc, "restore.txt", bytes).unwrap();
    let path = u.attachment_path(doc, &first).unwrap();
    assert!(path.is_file());

    // Simulate a manually deleted / lost stored file.
    fs::remove_file(&path).unwrap();
    assert!(!path.exists());
    assert!(u.attachment_path(doc, &first).is_none());

    // Re-adding the same content + filename returns the same reference and
    // restores the missing stored file instead of leaving it dangling.
    let again = u.add_attachment_bytes(doc, "restore.txt", bytes).unwrap();
    assert_eq!(again, first);
    assert_eq!(u.get(doc).unwrap().attachments.len(), 1);
    assert_eq!(fs::read(&path).unwrap(), bytes);
    assert_eq!(u.attachment_path(doc, &first), Some(path));

    // Same behaviour through add_attachment (file source).
    let src_dir = tempfile::tempdir().unwrap();
    let src = src_dir.path().join("restore.txt");
    fs::write(&src, bytes).unwrap();
    fs::remove_file(
        u.attachments_dir()
            .join(doc.to_string())
            .join(&first.stored_name),
    )
    .unwrap();
    let from_file = u.add_attachment(doc, &src).unwrap();
    assert_eq!(from_file, first);
    assert!(u
        .attachment_path(doc, &first)
        .map(|p| p.is_file())
        .unwrap_or(false));
    assert_eq!(u.get(doc).unwrap().attachments.len(), 1);
}

#[test]
fn attachments_are_doc_scoped_for_reference_counting() {
    let (_tmp, mut u) = new_universe();
    let doc_a = u.create_doc(DocType::Note, "Doc A").unwrap();
    let doc_b = u.create_doc(DocType::Note, "Doc B").unwrap();
    let bytes = b"identical content";

    // Same filename + same bytes in two documents -> identical stored_name,
    // but physically separate doc-scoped directories.
    let att_a = u.add_attachment_bytes(doc_a, "same.txt", bytes).unwrap();
    let att_b = u.add_attachment_bytes(doc_b, "same.txt", bytes).unwrap();
    assert_eq!(att_a.stored_name, att_b.stored_name);
    let path_a = u.attachment_path(doc_a, &att_a).unwrap();
    let path_b = u.attachment_path(doc_b, &att_b).unwrap();
    assert_ne!(path_a, path_b);
    assert!(path_a.is_file() && path_b.is_file());

    // Removing from doc A deletes doc A's file even though doc B has a ref
    // with the same stored_name; doc B's file is untouched.
    u.remove_attachment(doc_a, &att_a.stored_name).unwrap();
    assert!(!path_a.exists(), "doc A orphan kept alive by doc B");
    assert!(!u.attachments_dir().join(doc_a.to_string()).exists());
    assert!(u.get(doc_a).unwrap().attachments.is_empty());
    assert!(path_b.is_file());
    assert_eq!(u.attachment_path(doc_b, &att_b), Some(path_b.clone()));
    assert_eq!(u.get(doc_b).unwrap().attachments.len(), 1);

    // Removing doc B's reference deletes its own file.
    u.remove_attachment(doc_b, &att_b.stored_name).unwrap();
    assert!(!path_b.exists());
    assert!(!u.attachments_dir().join(doc_b.to_string()).exists());
}
