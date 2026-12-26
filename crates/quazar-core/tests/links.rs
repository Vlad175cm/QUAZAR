mod common;

use common::{new_universe, reopen};
use quazar_core::DocType;

#[test]
fn wikilinks_resolve_outgoing_backlinks_and_unresolved() {
    let (_tmp, mut u) = new_universe();
    let alpha = u.create_doc(DocType::Note, "Alpha").unwrap();
    let beta = u.create_doc(DocType::Note, "Beta").unwrap();
    let gamma = u.create_doc(DocType::Note, "Gamma").unwrap();

    let mut beta_doc = u.get(beta).unwrap().clone();
    beta_doc.body =
        "Links to [[Alpha]], [[alpha|lower alias]], [[Missing Note]], [[Missing Note|alias]] and [[Missing Note]]."
            .into();
    u.upsert_doc(beta_doc).unwrap();

    assert_eq!(u.outgoing_links(beta), vec![alpha]);
    assert!(u.outgoing_links(alpha).is_empty());
    assert_eq!(u.backlinks(alpha), vec![beta]);
    assert!(u.backlinks(beta).is_empty());
    assert!(u.backlinks(gamma).is_empty());
    assert_eq!(u.linked_docs(alpha), vec![beta]);
    assert_eq!(u.linked_docs(beta), vec![alpha]);
    assert_eq!(u.unresolved_links(beta), vec!["Missing Note"]);
    assert!(u.unresolved_links(alpha).is_empty());
    assert_eq!(u.resolve_by_title("Alpha"), Some(alpha));
    assert_eq!(u.resolve_by_title("alpha"), Some(alpha));
    assert_eq!(u.resolve_by_title("  ALPHA "), Some(alpha));
    assert_eq!(u.resolve_by_title("Nope"), None);
    assert_eq!(u.resolve_by_title("   "), None);
    assert_eq!(u.link_edges(), vec![(beta, alpha)]);

    // Links survive a reload because they are derived from Markdown bodies.
    let reopened = reopen(&u);
    assert_eq!(reopened.outgoing_links(beta), vec![alpha]);
    assert_eq!(reopened.backlinks(alpha), vec![beta]);
}

#[test]
fn rename_rewrites_links_and_renames_file() {
    let (_tmp, mut u) = new_universe();
    let alpha = u.create_doc(DocType::Note, "Alpha").unwrap();
    let beta = u.create_doc(DocType::Note, "Beta").unwrap();
    let gamma = u.create_doc(DocType::Note, "Gamma").unwrap();
    let delta = u.create_doc(DocType::Note, "Delta").unwrap();

    let mut alpha_doc = u.get(alpha).unwrap().clone();
    alpha_doc.body = "Self reference: [[Alpha]].".into();
    u.upsert_doc(alpha_doc).unwrap();
    let old_file = u.doc_file(alpha).unwrap();
    assert!(old_file.is_file());

    let mut beta_doc = u.get(beta).unwrap().clone();
    beta_doc.body = "\
See [[Alpha]] and [[alpha|the first]].
Inline `[[Alpha]]` stays.

```md
[[Alpha]]
```

![[Alpha]]
"
    .into();
    u.upsert_doc(beta_doc).unwrap();
    let mut gamma_doc = u.get(gamma).unwrap().clone();
    gamma_doc.body = "Also [[Alpha]].".into();
    u.upsert_doc(gamma_doc).unwrap();
    let mut delta_doc = u.get(delta).unwrap().clone();
    delta_doc.body = "About [[Beta]].".into();
    u.upsert_doc(delta_doc).unwrap();

    u.rename_doc(alpha, "Omega & Beyond").unwrap();

    let new_file = u.doc_file(alpha).unwrap();
    assert_ne!(new_file, old_file);
    assert!(!old_file.exists(), "old file should be renamed away");
    assert!(new_file.is_file());
    let short: String = alpha.simple().to_string().chars().take(8).collect();
    assert_eq!(
        new_file.file_name().unwrap().to_str().unwrap(),
        format!("omega-beyond-{short}.md")
    );

    let beta_after = u.get(beta).unwrap();
    assert_eq!(
        beta_after.body,
        "\
See [[Omega & Beyond]] and [[Omega & Beyond|the first]].
Inline `[[Alpha]]` stays.

```md
[[Alpha]]
```

![[Alpha]]
"
    );
    assert_eq!(u.get(gamma).unwrap().body, "Also [[Omega & Beyond]].");
    assert_eq!(
        u.get(alpha).unwrap().body,
        "Self reference: [[Omega & Beyond]]."
    );

    assert_eq!(u.outgoing_links(beta), vec![alpha]);
    assert_eq!(u.outgoing_links(gamma), vec![alpha]);
    assert!(
        u.outgoing_links(alpha).is_empty(),
        "self-links are excluded"
    );
    assert_eq!(u.backlinks(alpha), vec![beta, gamma]);

    // Index updated: the new title is searchable, the old title is gone.
    let hits = u.search("Omega", None).unwrap();
    assert!(hits.iter().any(|h| h.id == alpha));
    let old_hits = u.search("Alpha", None).unwrap();
    assert!(!old_hits.iter().any(|h| h.id == alpha));

    // Reload sees the renamed file and rewritten bodies.
    let reopened = reopen(&u);
    assert_eq!(reopened.get(alpha).unwrap().title, "Omega & Beyond");
    assert_eq!(reopened.get(beta).unwrap().body, beta_after.body);
    assert_eq!(reopened.backlinks(alpha), vec![beta, gamma]);
    assert_eq!(reopened.doc_file(alpha).unwrap(), new_file);

    // Title change through upsert_doc also rewrites links.
    let mut beta_edit = reopened.get(beta).unwrap().clone();
    beta_edit.title = "Beta Two".into();
    let mut u = reopened;
    u.upsert_doc(beta_edit).unwrap();
    assert_eq!(u.get(delta).unwrap().body, "About [[Beta Two]].");
    assert_eq!(u.outgoing_links(delta), vec![beta]);
    assert!(u
        .doc_file(beta)
        .unwrap()
        .to_string_lossy()
        .contains("beta-two-"));
}

#[test]
fn embeds_and_attachment_links_are_ignored_for_doc_links() {
    let (_tmp, mut u) = new_universe();
    let doc = u.create_doc(DocType::Note, "With Files").unwrap();
    let other = u.create_doc(DocType::Note, "Other").unwrap();
    u.add_attachment_bytes(doc, "pic.png", b"pretend-png-bytes")
        .unwrap();
    let mut edited = u.get(doc).unwrap().clone();
    edited.body = "![[pic.png]] ![[missing.png]] [[pic.png]] [[Other]] [[Missing Page]]".into();
    u.upsert_doc(edited).unwrap();

    assert_eq!(u.outgoing_links(doc), vec![other]);
    assert_eq!(u.unresolved_links(doc), vec!["Missing Page"]);
    assert_eq!(u.backlinks(other), vec![doc]);
}

#[test]
fn ghost_docs_are_created_once_and_resolve_links() {
    let (_tmp, mut u) = new_universe();
    let doc = u.create_doc(DocType::Note, "Mention").unwrap();
    let mut edited = u.get(doc).unwrap().clone();
    edited.body = "Future page: [[Future Note]]".into();
    u.upsert_doc(edited).unwrap();
    assert_eq!(u.unresolved_links(doc), vec!["Future Note"]);

    let ghost = u.create_ghost_doc("Future Note").unwrap();
    let ghost_doc = u.get(ghost).unwrap();
    assert_eq!(ghost_doc.doc_type, DocType::Note);
    assert_eq!(ghost_doc.title, "Future Note");
    assert!(u.unresolved_links(doc).is_empty());
    assert_eq!(u.outgoing_links(doc), vec![ghost]);
    assert_eq!(u.backlinks(ghost), vec![doc]);

    // Calling again returns the existing document instead of duplicating it.
    assert_eq!(u.create_ghost_doc("Future Note").unwrap(), ghost);
    assert_eq!(u.docs.len(), 2);
    assert!(u.create_ghost_doc("   ").is_err());
}
