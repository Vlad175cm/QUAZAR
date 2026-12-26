mod common;

use common::{new_universe, reopen};
use quazar_core::DocType;
use std::fs;
use uuid::Uuid;

#[test]
fn delete_moves_to_trash_and_restore_brings_document_back() {
    let (_tmp, mut u) = new_universe();
    let keep = u.create_doc(DocType::Note, "Keep").unwrap();
    let trash_me = u.create_doc(DocType::Note, "Trash Me").unwrap();
    let mut doc = u.get(trash_me).unwrap().clone();
    doc.body = "Body that references [[Keep]].".into();
    doc.tags = vec!["temp".into()];
    u.upsert_doc(doc).unwrap();
    let attachment = u
        .add_attachment_bytes(trash_me, "note.txt", b"hello attachment")
        .unwrap();
    let original = u.get(trash_me).unwrap().clone();
    let original_file = u.doc_file(trash_me).unwrap();
    let attachment_file = u.attachment_path(trash_me, &attachment).unwrap();
    assert!(original_file.is_file());
    assert!(attachment_file.is_file());
    assert_eq!(u.search("Trash", None).unwrap().len(), 1);

    let result = u.delete_doc(trash_me);
    assert!(result.is_ok());
    assert!(u.get(trash_me).is_none());
    assert!(!u.docs.iter().any(|d| d.id == trash_me));
    assert!(!original_file.exists(), "doc file moved out of docs/");
    assert!(u.search("Trash", None).unwrap().is_empty());
    assert!(u.search("trash", None).unwrap().is_empty());
    // Attachments survive soft delete.
    assert!(attachment_file.is_file());

    let trash = u.list_trash().unwrap();
    assert_eq!(trash.len(), 1);
    let item = &trash[0];
    assert_eq!(item.doc_id, trash_me);
    assert_eq!(item.title, "Trash Me");
    assert_eq!(item.doc_type, DocType::Note);
    assert!(!item.trash_id.is_empty());
    let trash_entry_dir = u.trash_dir().join(&item.trash_id);
    assert!(trash_entry_dir.join("trash.toml").is_file());
    let md_files: Vec<_> = fs::read_dir(&trash_entry_dir)
        .unwrap()
        .flatten()
        .filter(|e| e.path().extension().and_then(|x| x.to_str()) == Some("md"))
        .collect();
    assert_eq!(md_files.len(), 1);

    // Trash survives reload.
    let mut reloaded = reopen(&u);
    assert_eq!(reloaded.list_trash().unwrap().len(), 1);
    assert!(reloaded.get(trash_me).is_none());

    // Restore.
    let restored_id = reloaded.restore_trash(&item.trash_id).unwrap();
    assert_eq!(restored_id, trash_me);
    assert!(reloaded.list_trash().unwrap().is_empty());
    assert!(!trash_entry_dir.exists());
    let restored = reloaded.get(trash_me).expect("restored doc").clone();
    assert_eq!(restored.title, original.title);
    assert_eq!(restored.body, original.body);
    assert_eq!(restored.tags, original.tags);
    assert_eq!(restored.attachments, original.attachments);
    assert_eq!(restored.task, original.task);
    let restored_file = reloaded.doc_file(trash_me).unwrap();
    assert!(restored_file.is_file());
    assert_eq!(reloaded.search("Trash", None).unwrap().len(), 1);
    assert_eq!(reloaded.backlinks(keep), vec![trash_me]);
    assert_eq!(reloaded.outgoing_links(trash_me), vec![keep]);
    assert!(reloaded
        .attachment_path(trash_me, &attachment)
        .unwrap()
        .is_file());

    // Restoring again fails: the trash entry is gone.
    assert!(reloaded.restore_trash(&item.trash_id).is_err());

    // Reopen after restore still sees the document.
    let again = reopen(&reloaded);
    assert_eq!(again.get(trash_me).unwrap().body, original.body);
}

#[test]
fn trash_input_validation_and_missing_ids() {
    let (_tmp, mut u) = new_universe();
    let id = u.create_doc(DocType::Note, "Valid").unwrap();
    let missing = Uuid::new_v4();
    assert!(u.delete_doc(missing).is_err());
    assert!(u.restore_trash("no-such-entry").is_err());
    for bad in ["../escape", "a/b", "a\\b", "..", ".", "", "x..y", "bad\0id"] {
        assert!(
            u.restore_trash(bad).is_err(),
            "accepted bad trash id {bad:?}"
        );
    }
    // The invalid attempts did not touch the document or the vault.
    assert!(u.get(id).is_some());
    assert!(u.list_trash().unwrap().is_empty());
}

#[test]
fn empty_trash_removes_entries_and_unreferenced_attachments() {
    let (_tmp, mut u) = new_universe();
    let trashed = u.create_doc(DocType::Note, "Throw away").unwrap();
    let kept = u.create_doc(DocType::Note, "Keep me").unwrap();
    let trashed_att = u
        .add_attachment_bytes(trashed, "old.txt", b"old content")
        .unwrap();
    let kept_att = u
        .add_attachment_bytes(kept, "keep.txt", b"keep content")
        .unwrap();
    let trashed_att_file = u.attachment_path(trashed, &trashed_att).unwrap();
    let kept_att_file = u.attachment_path(kept, &kept_att).unwrap();
    let trashed_dir = u.attachments_dir().join(trashed.to_string());

    u.delete_doc(trashed).unwrap();
    assert!(trashed_att_file.is_file());
    assert!(trashed_dir.is_dir());

    let removed = u.empty_trash().unwrap();
    assert_eq!(removed, 1);
    assert!(u.list_trash().unwrap().is_empty());
    assert!(!trashed_dir.exists(), "unreferenced attachment dir removed");
    assert!(!trashed_att_file.exists());
    // Attachments of remaining documents are untouched.
    assert!(kept_att_file.is_file());
    assert_eq!(
        u.attachment_path(kept, &kept_att),
        Some(kept_att_file.clone())
    );
    assert!(u.get(kept).is_some());
    // Emptying again is a no-op.
    assert_eq!(u.empty_trash().unwrap(), 0);
    // No dangling trash directories remain.
    let leftovers: Vec<_> = fs::read_dir(u.trash_dir())
        .map(|rd| rd.flatten().collect())
        .unwrap_or_default();
    assert!(leftovers.is_empty());

    let reloaded = reopen(&u);
    assert!(reloaded.get(kept).is_some());
    assert!(!reloaded
        .attachments_dir()
        .join(trashed.to_string())
        .exists());
}

#[test]
fn empty_trash_attachment_cleanup_is_doc_scoped() {
    let (_tmp, mut u) = new_universe();
    let trashed = u.create_doc(DocType::Note, "Trash with twin").unwrap();
    let kept = u.create_doc(DocType::Note, "Keep with twin").unwrap();
    // Same filename and bytes -> identical stored_name in separate doc dirs.
    let trashed_att = u
        .add_attachment_bytes(trashed, "twin.txt", b"same bytes")
        .unwrap();
    let kept_att = u
        .add_attachment_bytes(kept, "twin.txt", b"same bytes")
        .unwrap();
    assert_eq!(trashed_att.stored_name, kept_att.stored_name);
    let trashed_path = u.attachment_path(trashed, &trashed_att).unwrap();
    let kept_path = u.attachment_path(kept, &kept_att).unwrap();
    assert_ne!(trashed_path, kept_path);

    u.delete_doc(trashed).unwrap();
    assert_eq!(u.empty_trash().unwrap(), 1);

    // The trashed doc's attachment directory is removed even though a live
    // document has a reference with the same stored_name...
    assert!(!trashed_path.exists());
    assert!(!u.attachments_dir().join(trashed.to_string()).exists());
    // ...and the live document's own file is untouched.
    assert!(kept_path.is_file());
    assert_eq!(u.attachment_path(kept, &kept_att), Some(kept_path));
    assert_eq!(u.get(kept).unwrap().attachments.len(), 1);
}
