//! Full-text search over the universe (FTS5 with in-memory fallback).

use std::cmp::Ordering;
use std::collections::HashSet;

use uuid::Uuid;

use crate::error::Result;
use crate::markdown::{excerpt, plain_text};
use crate::model::{DocType, Document, SearchHit};
use crate::universe::Universe;

const SNIPPET_CHARS: usize = 160;
const MAX_RESULTS: usize = 100;
const EMPTY_QUERY_LIMIT: usize = 50;

fn score_text(
    title_lower: &str,
    plain_lower: &str,
    tags_lower: &str,
    q_lower: &str,
    tokens: &[String],
) -> f32 {
    let mut score = 0.0f32;
    if title_lower == q_lower {
        score += 12.0;
    } else if title_lower.contains(q_lower) {
        score += 8.0;
    }
    for token in tokens {
        if title_lower.contains(token.as_str()) {
            score += 4.0;
        }
        if tags_lower.contains(token.as_str()) {
            score += 2.0;
        }
        if plain_lower.contains(token.as_str()) {
            score += 1.0;
        }
    }
    score
}

fn make_hit(doc: &Document, q_lower: &str, tokens: &[String]) -> SearchHit {
    let title_lower = doc.title.to_lowercase();
    let plain = plain_text(&doc.body);
    let plain_lower = plain.to_lowercase();
    let tags_lower = doc.tags.join(" ").to_lowercase();
    let score = score_text(&title_lower, &plain_lower, &tags_lower, q_lower, tokens);
    SearchHit {
        id: doc.id,
        title: doc.title.clone(),
        doc_type: doc.doc_type,
        snippet: excerpt(&doc.body, SNIPPET_CHARS),
        score,
    }
}

impl Universe {
    /// Search documents in this universe.
    ///
    /// Uses the SQLite FTS5 index with prefix matching over title, plain-text
    /// body and tags. Results whose title matches rank higher. If the FTS
    /// query fails or the index is unavailable, falls back to a
    /// case-insensitive substring scan over the in-memory documents.
    ///
    /// An empty query returns up to 50 documents sorted by `updated_at`
    /// (newest first), honoring `filter`. Non-empty queries return at most 100
    /// results.
    pub fn search(&self, query: &str, filter: Option<DocType>) -> Result<Vec<SearchHit>> {
        let q = query.trim();
        if q.is_empty() {
            let mut docs: Vec<&Document> = self
                .docs
                .iter()
                .filter(|d| filter.is_none_or(|t| d.doc_type == t))
                .collect();
            docs.sort_by(|a, b| {
                b.updated_at
                    .cmp(&a.updated_at)
                    .then_with(|| a.title.cmp(&b.title))
            });
            docs.truncate(EMPTY_QUERY_LIMIT);
            return Ok(docs
                .into_iter()
                .map(|d| SearchHit {
                    id: d.id,
                    title: d.title.clone(),
                    doc_type: d.doc_type,
                    snippet: excerpt(&d.body, SNIPPET_CHARS),
                    score: 0.0,
                })
                .collect());
        }

        let q_lower = q.to_lowercase();
        let tokens: Vec<String> = q
            .split_whitespace()
            .map(|t| t.to_lowercase())
            .filter(|t| !t.is_empty())
            .collect();

        let mut used_fts = false;
        let mut fts_ids: Vec<Uuid> = Vec::new();
        if let Some(index) = &self.index {
            if let Ok(ids) = index.search_ids(q, filter) {
                used_fts = true;
                fts_ids = ids;
            }
        }

        let mut hits: Vec<SearchHit> = Vec::new();
        if used_fts {
            let mut seen = HashSet::new();
            for id in fts_ids {
                if !seen.insert(id) {
                    continue;
                }
                let Some(doc) = self.get(id) else {
                    continue;
                };
                if let Some(t) = filter {
                    if doc.doc_type != t {
                        continue;
                    }
                }
                hits.push(make_hit(doc, &q_lower, &tokens));
            }
        } else {
            for doc in &self.docs {
                if let Some(t) = filter {
                    if doc.doc_type != t {
                        continue;
                    }
                }
                let title_lower = doc.title.to_lowercase();
                let plain_lower = plain_text(&doc.body).to_lowercase();
                let tags_lower = doc.tags.join(" ").to_lowercase();
                let haystack = format!("{title_lower} {plain_lower} {tags_lower}");
                let matches = if tokens.is_empty() {
                    haystack.contains(&q_lower)
                } else {
                    tokens.iter().all(|t| haystack.contains(t.as_str()))
                };
                if matches {
                    hits.push(make_hit(doc, &q_lower, &tokens));
                }
            }
        }

        hits.sort_by(|a, b| {
            b.score
                .partial_cmp(&a.score)
                .unwrap_or(Ordering::Equal)
                .then_with(|| {
                    let ua = self.get(a.id).map(|d| d.updated_at);
                    let ub = self.get(b.id).map(|d| d.updated_at);
                    ub.cmp(&ua)
                })
                .then_with(|| a.title.cmp(&b.title))
        });
        hits.truncate(MAX_RESULTS);
        Ok(hits)
    }
}
