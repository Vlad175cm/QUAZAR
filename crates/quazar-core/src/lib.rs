//! # quazar-core
//!
//! Headless, offline core for the QUAZAR desktop app: a file-first personal
//! knowledge base where every document is a Markdown file with YAML
//! frontmatter and SQLite (FTS5) is only a rebuildable index.
//!
//! Main entry points:
//!
//! * [`Universe`] — one independent vault (`create`, `open`, `list`, CRUD,
//!   links, search, tasks, calendar, trash, attachments, backups, import/export).
//! * [`AppConfig`] / [`Paths`] — global settings, XDG paths and Argon2 password.
//! * [`Document`] and the model types in [`model`].
//! * [`markdown`] — frontmatter, wikilinks, plain text, excerpts and sanitized
//!   HTML preview.
//! * [`restore_backup`] and [`seed_demo_universe`] free functions.

pub mod attachments;
pub mod backup;
pub mod calendar;
pub mod config;
pub mod constellations;
pub mod demo;
pub mod error;
pub mod import_export;
pub mod index;
pub mod links;
pub mod markdown;
pub mod model;
mod recurrence;
pub mod search;
pub mod tasks;
pub mod universe;

pub use attachments::{
    ALLOWED_ATTACHMENT_EXTENSIONS, MAX_ATTACHMENTS_PER_DOC, MAX_ATTACHMENT_SIZE,
    MAX_ATTACHMENT_TOTAL_PER_DOC,
};
pub use backup::restore_backup;
pub use config::{AppConfig, Paths, QualityPreset};
pub use demo::seed_demo_universe;
pub use error::{QuazarError, Result};
pub use markdown::{
    excerpt, extract_wikilinks, from_markdown, from_markdown_with_fallback, plain_text,
    render_markdown_preview, rewrite_wikilinks, to_markdown,
};
pub use model::*;
pub use tasks::checklist_progress;
pub use universe::{slugify, Universe};
