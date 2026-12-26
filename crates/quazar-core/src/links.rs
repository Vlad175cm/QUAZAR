//! Wikilink resolution: outgoing links, backlinks and unresolved links.

use std::collections::HashSet;

use uuid::Uuid;

use crate::error::{QuazarError, Result};
use crate::markdown::extract_wikilinks;
use crate::model::{DocType, Document};
use crate::universe::Universe;

fn is_attachment_target(doc: &Document, target: &str) -> bool {
    let t = target.trim().to_lowercase();
    doc.attachments
        .iter()
        .any(|a| a.filename.to_lowercase() == t || a.stored_name.to_lowercase() == t)
}

impl Universe {
    /// Resolve a wikilink target to a document id by title. Exact match wins;
    /// otherwise a case-insensitive comparison is used.
    pub fn resolve_by_title(&self, title: &str) -> Option<Uuid> {
        let t = title.trim();
        if t.is_empty() {
            return None;
        }
        if let Some(doc) = self.docs.iter().find(|d| d.title.trim() == t) {
            return Some(doc.id);
        }
        let lower = t.to_lowercase();
        self.docs
            .iter()
            .find(|d| d.title.trim().to_lowercase() == lower)
            .map(|d| d.id)
    }

    /// Documents this document links to via `[[wikilinks]]` (resolved,
    /// de-duplicated, in first-seen order). Embeds (`![[...]]`) and links that
    /// name one of the document's own attachments are ignored; self-links are
    /// excluded.
    pub fn outgoing_links(&self, id: Uuid) -> Vec<Uuid> {
        let Some(doc) = self.get(id) else {
            return Vec::new();
        };
        let mut seen = HashSet::new();
        let mut out = Vec::new();
        for target in extract_wikilinks(&doc.body) {
            if is_attachment_target(doc, &target) {
                continue;
            }
            if let Some(target_id) = self.resolve_by_title(&target) {
                if target_id != id && seen.insert(target_id) {
                    out.push(target_id);
                }
            }
        }
        out
    }

    /// Documents that link to `id` via `[[wikilinks]]`.
    pub fn backlinks(&self, id: Uuid) -> Vec<Uuid> {
        if self.get(id).is_none() {
            return Vec::new();
        }
        let mut out = Vec::new();
        for doc in &self.docs {
            if doc.id == id {
                continue;
            }
            let linked = extract_wikilinks(&doc.body).into_iter().any(|target| {
                !is_attachment_target(doc, &target) && self.resolve_by_title(&target) == Some(id)
            });
            if linked {
                out.push(doc.id);
            }
        }
        out
    }

    /// Union of outgoing links and backlinks, de-duplicated preserving order.
    pub fn linked_docs(&self, id: Uuid) -> Vec<Uuid> {
        let mut seen = HashSet::new();
        let mut out = Vec::new();
        for target in self
            .outgoing_links(id)
            .into_iter()
            .chain(self.backlinks(id))
        {
            if seen.insert(target) {
                out.push(target);
            }
        }
        out
    }

    /// Wikilink targets in this document that do not resolve to any document
    /// (de-duplicated, in first-seen order).
    pub fn unresolved_links(&self, id: Uuid) -> Vec<String> {
        let Some(doc) = self.get(id) else {
            return Vec::new();
        };
        let mut seen = HashSet::new();
        let mut out = Vec::new();
        for target in extract_wikilinks(&doc.body) {
            if is_attachment_target(doc, &target) {
                continue;
            }
            if self.resolve_by_title(&target).is_none() && seen.insert(target.to_lowercase()) {
                out.push(target);
            }
        }
        out
    }

    /// Create a new Note titled `title` for a ghost link. If a document with
    /// that title already exists, its id is returned instead.
    pub fn create_ghost_doc(&mut self, title: &str) -> Result<Uuid> {
        let trimmed = title.trim();
        if trimmed.is_empty() {
            return Err(QuazarError::InvalidInput(
                "ghost document title must not be empty".to_string(),
            ));
        }
        if let Some(existing) = self.resolve_by_title(trimmed) {
            return Ok(existing);
        }
        self.create_doc(DocType::Note, trimmed)
    }

    /// All resolved wikilink edges as `(source_id, target_id)` pairs, in
    /// document order. Useful for rendering the link graph.
    pub fn link_edges(&self) -> Vec<(Uuid, Uuid)> {
        let mut edges = Vec::new();
        for doc in &self.docs {
            for target in self.outgoing_links(doc.id) {
                edges.push((doc.id, target));
            }
        }
        edges
    }
}
