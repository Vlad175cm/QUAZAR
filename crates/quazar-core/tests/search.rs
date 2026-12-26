mod common;

use chrono::{DateTime, TimeZone, Utc};
use common::{new_universe, reopen};
use quazar_core::{DocType, Document, Universe};
use std::collections::HashSet;
use std::fs;
use uuid::Uuid;

fn add_doc(
    u: &mut Universe,
    doc_type: DocType,
    title: &str,
    body: &str,
    tags: &[&str],
    updated_at: DateTime<Utc>,
) -> Uuid {
    let mut doc = Document::new(doc_type, title);
    doc.body = body.to_string();
    doc.tags = tags.iter().map(|s| (*s).to_string()).collect();
    doc.updated_at = updated_at;
    let id = doc.id;
    u.upsert_doc(doc).unwrap();
    id
}

fn dt(y: i32, m: u32, d: u32) -> DateTime<Utc> {
    Utc.with_ymd_and_hms(y, m, d, 12, 0, 0).unwrap()
}

fn seed_search_universe(u: &mut Universe) -> (Uuid, Uuid, Uuid, Uuid) {
    let memory = add_doc(
        u,
        DocType::Note,
        "Memory Safety",
        "Ownership and borrowing in systems programming. Rust avoids data races.",
        &["programming"],
        dt(2026, 1, 1),
    );
    let guide = add_doc(
        u,
        DocType::Note,
        "Rust Guide",
        "A practical handbook for the language.",
        &["rust", "books"],
        dt(2026, 1, 2),
    );
    let task = add_doc(
        u,
        DocType::Task,
        "Rust Task",
        "Write **rust** examples and tests.",
        &["work"],
        dt(2026, 1, 3),
    );
    let garden = add_doc(
        u,
        DocType::Knowledge,
        "Garden",
        "Tomatoes and basil grow in summer.",
        &["home"],
        dt(2026, 1, 4),
    );
    (memory, guide, task, garden)
}

#[test]
fn fts_search_ranking_prefix_and_type_filter() {
    let (_tmp, mut u) = new_universe();
    let (memory, guide, task, garden) = seed_search_universe(&mut u);

    // Before seeding the index? search works right after upserts.
    let hits = u.search("rust", None).unwrap();
    assert_eq!(hits.len(), 3);
    assert!(hits.iter().all(|h| h.id != garden));
    // Title matches rank above the body-only match.
    assert_eq!(hits.last().unwrap().id, memory);
    assert!(hits[..2].iter().any(|h| h.id == guide));
    assert!(hits[..2].iter().any(|h| h.id == task));
    assert_eq!(hits[0].id, guide, "title + tag match ranks first");
    for hit in &hits {
        assert!(hit.title.to_lowercase().contains("rust") || hit.id == memory);
        assert!(!hit.snippet.is_empty());
        assert!(hit.score > 0.0);
    }
    let guide_hit = hits.iter().find(|h| h.id == guide).unwrap();
    assert_eq!(guide_hit.doc_type, DocType::Note);
    assert_eq!(guide_hit.title, "Rust Guide");

    // Type filter.
    let tasks = u.search("rust", Some(DocType::Task)).unwrap();
    assert_eq!(tasks.len(), 1);
    assert_eq!(tasks[0].id, task);
    assert_eq!(tasks[0].doc_type, DocType::Task);
    assert!(u
        .search("tomatoes", Some(DocType::Task))
        .unwrap()
        .is_empty());

    // Prefix matching and case-insensitivity.
    let prefix = u.search("own", None).unwrap();
    assert_eq!(prefix.len(), 1);
    assert_eq!(prefix[0].id, memory);
    let upper = u.search("RUST", None).unwrap();
    assert_eq!(upper.len(), 3);
    // Tag search.
    let by_tag = u.search("books", None).unwrap();
    assert_eq!(by_tag.len(), 1);
    assert_eq!(by_tag[0].id, guide);
    // Markdown formatting does not prevent matching body words.
    let formatted = u.search("examples", None).unwrap();
    assert_eq!(formatted.len(), 1);
    assert_eq!(formatted[0].id, task);
    // Multi-word query requires all terms (prefixes allowed).
    let multi = u.search("rust examples", None).unwrap();
    assert_eq!(multi.len(), 1);
    assert_eq!(multi[0].id, task);

    assert!(u.search("nonexistentxyz", None).unwrap().is_empty());
    // FTS operators / punctuation in user input are neutralized, never an error.
    assert!(u.search("\"rust OR (bad* NEAR/2 -tag", None).is_ok());
    assert!(u.search("!!!", None).is_ok());
}

#[test]
fn empty_query_lists_recent_documents() {
    let (_tmp, mut u) = new_universe();
    let (memory, guide, task, garden) = seed_search_universe(&mut u);
    let recent = u.search("", None).unwrap();
    assert_eq!(recent.len(), 4);
    let ids: Vec<Uuid> = recent.iter().map(|h| h.id).collect();
    assert_eq!(ids, vec![garden, task, guide, memory]);
    let filtered = u.search("   ", Some(DocType::Knowledge)).unwrap();
    assert_eq!(filtered.len(), 1);
    assert_eq!(filtered[0].id, garden);
}

#[test]
fn deleting_index_and_corrupt_index_are_rebuilt_from_markdown() {
    let tmp = tempfile::tempdir().unwrap();
    let mut u = Universe::create(&tmp.path().join("u"), "Rebuild", "gargantua").unwrap();
    let (_memory, guide, task, _garden) = seed_search_universe(&mut u);
    let index_path = u.index_path();
    assert!(index_path.is_file());
    assert_eq!(u.search("handbook", None).unwrap().len(), 1);
    let expected_ids = u.docs.iter().map(|d| d.id).collect::<Vec<_>>();
    drop(u);

    // Case 1: index.sqlite deleted -> reopened universe restores search.
    fs::remove_file(&index_path).unwrap();
    for suffix in ["-wal", "-shm"] {
        let _ = fs::remove_file(format!("{}{suffix}", index_path.display()));
    }
    assert!(!index_path.exists());
    let u = Universe::open(&tmp.path().join("u")).unwrap();
    assert!(index_path.is_file());
    let hits = u.search("rust", None).unwrap();
    assert_eq!(hits.len(), 3);
    assert!(hits.iter().any(|h| h.id == guide));
    assert!(hits.iter().any(|h| h.id == task));
    let loaded_ids: HashSet<Uuid> = u.docs.iter().map(|d| d.id).collect();
    let expected_set: HashSet<Uuid> = expected_ids.iter().copied().collect();
    assert_eq!(loaded_ids, expected_set);

    // Case 2: corrupt index.sqlite -> open deletes and recreates it.
    drop(u);
    for suffix in ["-wal", "-shm"] {
        let _ = fs::remove_file(format!("{}{suffix}", index_path.display()));
    }
    fs::write(&index_path, b"this is definitely not a sqlite database").unwrap();
    let mut u = Universe::open(&tmp.path().join("u")).unwrap();
    assert_eq!(u.search("handbook", None).unwrap()[0].id, guide);
    assert_eq!(u.search("tomatoes", None).unwrap()[0].id, _garden);

    // Incremental index maintenance: deleting a doc removes it from search.
    let zebra = u.create_doc(DocType::Note, "Ephemeral Zebra").unwrap();
    assert_eq!(u.search("zebra", None).unwrap().len(), 1);
    u.delete_doc(zebra).unwrap();
    assert!(u.search("zebra", None).unwrap().is_empty());

    // Manual sync/rebuild keep working.
    u.sync_index().unwrap();
    assert_eq!(u.search("rust", None).unwrap().len(), 3);
    u.rebuild_index().unwrap();
    assert_eq!(u.search("rust", None).unwrap().len(), 3);

    // Reopening again matches the same documents.
    let reopened = reopen(&u);
    assert_eq!(reopened.docs.len(), u.docs.len());
    assert_eq!(reopened.search("rust", None).unwrap().len(), 3);
}
