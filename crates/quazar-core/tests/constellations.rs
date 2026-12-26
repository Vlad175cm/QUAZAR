mod common;

use common::{new_universe, reopen};
use quazar_core::DocType;
use uuid::Uuid;

#[test]
fn constellation_lifecycle_keeps_documents() {
    let (_tmp, mut u) = new_universe();
    let doc_a = u.create_doc(DocType::Note, "Star A").unwrap();
    let doc_b = u.create_doc(DocType::Note, "Star B").unwrap();
    let doc_c = u.create_doc(DocType::Note, "Star C").unwrap();
    let before_a = u.get(doc_a).unwrap().clone();

    // Empty names are rejected.
    assert!(u.create_constellation("   ", "#fff").is_err());

    let programming = u.create_constellation("Programming", "#6ea8fe").unwrap();
    let ideas = u.create_constellation("Ideas", "").unwrap();
    assert_eq!(u.meta.constellations.len(), 2);
    let ideas_entry = u
        .meta
        .constellations
        .iter()
        .find(|c| c.id == ideas)
        .unwrap();
    assert_eq!(ideas_entry.color, "#9ecbff", "empty color gets a default");
    assert_eq!(ideas_entry.name, "Ideas");

    // Assign documents.
    u.assign_constellation(doc_a, Some(programming)).unwrap();
    u.assign_constellation(doc_b, Some(programming)).unwrap();
    u.assign_constellation(doc_c, Some(ideas)).unwrap();
    assert_eq!(u.get(doc_a).unwrap().constellation_id, Some(programming));
    assert_eq!(u.docs_in_constellation(programming).len(), 2);
    assert!(u.docs_in_constellation(programming).contains(&doc_a));
    assert!(u.docs_in_constellation(programming).contains(&doc_b));
    // Metadata assignment does not bump updated_at.
    assert_eq!(u.get(doc_a).unwrap().updated_at, before_a.updated_at);

    // Invalid ids are rejected.
    assert!(u
        .assign_constellation(Uuid::new_v4(), Some(programming))
        .is_err());
    assert!(u.assign_constellation(doc_a, Some(Uuid::new_v4())).is_err());

    // Persisted across reload (universe.toml + document frontmatter).
    let mut reloaded = reopen(&u);
    assert_eq!(reloaded.meta.constellations.len(), 2);
    assert_eq!(
        reloaded.get(doc_a).unwrap().constellation_id,
        Some(programming)
    );
    assert_eq!(reloaded.docs_in_constellation(ideas), vec![doc_c]);

    // Rename.
    reloaded.rename_constellation(programming, "Code").unwrap();
    assert_eq!(
        reloaded
            .meta
            .constellations
            .iter()
            .find(|c| c.id == programming)
            .unwrap()
            .name,
        "Code"
    );
    assert!(reloaded.rename_constellation(programming, "  ").is_err());
    assert!(reloaded.rename_constellation(Uuid::new_v4(), "X").is_err());
    let reopened = reopen(&reloaded);
    assert_eq!(
        reopened
            .meta
            .constellations
            .iter()
            .find(|c| c.id == programming)
            .unwrap()
            .name,
        "Code"
    );

    // Unassign one document, then delete the constellation.
    let mut u = reopened;
    u.assign_constellation(doc_b, None).unwrap();
    assert_eq!(u.get(doc_b).unwrap().constellation_id, None);
    assert_eq!(u.docs_in_constellation(programming), vec![doc_a]);

    u.delete_constellation(programming).unwrap();
    assert!(u.meta.constellations.iter().all(|c| c.id != programming));
    assert_eq!(u.get(doc_a).unwrap().constellation_id, None);
    assert!(u.get(doc_a).is_some(), "documents are never deleted");
    assert!(u.get(doc_b).is_some());
    assert!(u.get(doc_c).unwrap().constellation_id == Some(ideas));
    assert!(u.delete_constellation(programming).is_err());

    // Deletion of constellation and unassignment persist on disk.
    let final_u = reopen(&u);
    assert_eq!(final_u.meta.constellations.len(), 1);
    assert_eq!(final_u.get(doc_a).unwrap().constellation_id, None);
    assert_eq!(final_u.get(doc_a).unwrap().title, "Star A");
    assert_eq!(final_u.get(doc_a).unwrap().body, before_a.body);
    assert_eq!(final_u.docs.len(), 3);
    assert_eq!(final_u.get(doc_c).unwrap().constellation_id, Some(ideas));
    // Index was updated too: constellation filter via stale rows is not
    // exposed directly, so verify index integrity through search.
    assert_eq!(final_u.search("Star", None).unwrap().len(), 3);
}
