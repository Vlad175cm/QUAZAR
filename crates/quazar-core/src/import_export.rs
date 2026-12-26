//! Import from and export to plain Markdown directories.

use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

use sha2::{Digest, Sha256};
use uuid::Uuid;
use walkdir::WalkDir;

use crate::attachments::{
    is_safe_component, validate_attachment_content, validate_filename,
    ALLOWED_ATTACHMENT_EXTENSIONS, MAX_ATTACHMENTS_PER_DOC, MAX_ATTACHMENT_SIZE,
    MAX_ATTACHMENT_TOTAL_PER_DOC,
};
use crate::error::{QuazarError, Result};
use crate::markdown::{
    extract_embeds, extract_image_targets, from_markdown_with_fallback, to_markdown,
};
use crate::model::{AttachmentRef, ImportReport};
use crate::universe::{atomic_write, doc_file_name, Universe};

/// Normalize a path lexically (without touching the filesystem): relative
/// paths are joined to the current directory, `.` is dropped and `..` pops.
fn absolute_normalized(path: &Path) -> PathBuf {
    let joined = if path.is_absolute() {
        path.to_path_buf()
    } else {
        std::env::current_dir()
            .unwrap_or_else(|_| PathBuf::from("."))
            .join(path)
    };
    let mut out = PathBuf::new();
    for component in joined.components() {
        match component {
            std::path::Component::CurDir => {}
            std::path::Component::ParentDir => {
                out.pop();
            }
            other => out.push(other.as_os_str()),
        }
    }
    out
}

/// Best-effort canonical path for a path that may not exist yet: the nearest
/// existing ancestor is canonicalized (resolving symlinks) and the remaining
/// components are appended.
fn canonicalize_lenient(path: &Path) -> PathBuf {
    let normalized = absolute_normalized(path);
    if let Ok(canon) = fs::canonicalize(&normalized) {
        return canon;
    }
    let mut existing = normalized.clone();
    let mut tail: Vec<std::ffi::OsString> = Vec::new();
    while let Some(name) = existing.file_name().map(|n| n.to_os_string()) {
        tail.push(name);
        if !existing.pop() {
            break;
        }
        if let Ok(canon) = fs::canonicalize(&existing) {
            let mut out = canon;
            for part in tail.iter().rev() {
                out.push(part);
            }
            return out;
        }
    }
    normalized
}

fn relative_display(src_root: &Path, path: &Path) -> String {
    path.strip_prefix(src_root)
        .unwrap_or(path)
        .to_string_lossy()
        .into_owned()
}

fn looks_like_attachment_ref(reference: &str) -> bool {
    let trimmed = reference.trim();
    if trimmed.is_empty() || trimmed.starts_with('#') {
        return false;
    }
    if trimmed.starts_with('/') || trimmed.starts_with('\\') || trimmed.contains(':') {
        return false;
    }
    let path_part = trimmed.split(['#', '?']).next().unwrap_or(trimmed);
    let lower = path_part.to_lowercase();
    ALLOWED_ATTACHMENT_EXTENSIONS
        .iter()
        .any(|ext| lower.ends_with(&format!(".{ext}")))
}

fn resolve_local_ref(md_dir: &Path, reference: &str) -> Option<PathBuf> {
    let path_part = reference.split(['#', '?']).next().unwrap_or(reference);
    let decoded = path_part.replace("%20", " ");
    let candidate = md_dir.join(decoded);
    let meta = fs::symlink_metadata(&candidate).ok()?;
    if meta.file_type().is_symlink() || !meta.is_file() {
        return None;
    }
    Some(candidate)
}

fn sha256_hex(bytes: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    hex::encode(hasher.finalize())
}

/// Validate that `dest` is a safe export destination before anything is built
/// or swapped:
///
/// * never the universe directory itself, inside it, or one of its parents
///   (compared canonically and lexically);
/// * if it exists it must be a real directory (not a symlink), and either
///   empty or a recognized previous QUAZAR export whose top-level entries are
///   only `universe.toml` (regular file, required), `docs/` (dir) and
///   `attachments/` (dir). Anything else is rejected unchanged.
fn validate_export_destination(universe_dir: &Path, dest: &Path) -> Result<()> {
    let self_canon =
        fs::canonicalize(universe_dir).unwrap_or_else(|_| absolute_normalized(universe_dir));
    let dest_canon = canonicalize_lenient(dest);
    if dest_canon == self_canon
        || dest_canon.starts_with(&self_canon)
        || self_canon.starts_with(&dest_canon)
    {
        return Err(QuazarError::InvalidInput(format!(
            "export destination must not be the universe directory, inside it, or one of its parents: {}",
            dest.display()
        )));
    }

    let meta = match fs::symlink_metadata(dest) {
        Ok(meta) => meta,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(err) => return Err(err.into()),
    };
    if meta.file_type().is_symlink() {
        return Err(QuazarError::InvalidInput(format!(
            "export destination must not be a symlink: {}",
            dest.display()
        )));
    }
    if !meta.is_dir() {
        return Err(QuazarError::InvalidInput(format!(
            "export destination is not a directory: {}",
            dest.display()
        )));
    }

    let mut any_entry = false;
    let mut has_universe_toml = false;
    for entry in fs::read_dir(dest)? {
        let entry = entry?;
        any_entry = true;
        let path = entry.path();
        let entry_meta = fs::symlink_metadata(&path)?;
        let is_symlink = entry_meta.file_type().is_symlink();
        let name = entry.file_name();
        match name.to_str() {
            Some("universe.toml") => {
                if is_symlink || !entry_meta.is_file() {
                    return Err(QuazarError::InvalidInput(format!(
                        "export destination is not a valid previous QUAZAR export (universe.toml must be a regular file): {}",
                        dest.display()
                    )));
                }
                has_universe_toml = true;
            }
            Some("docs") | Some("attachments") => {
                if is_symlink || !entry_meta.is_dir() {
                    return Err(QuazarError::InvalidInput(format!(
                        "export destination is not a valid previous QUAZAR export ({} must be a directory): {}",
                        name.to_string_lossy(),
                        dest.display()
                    )));
                }
            }
            _ => {
                return Err(QuazarError::InvalidInput(format!(
                    "export destination is not empty and is not a previous QUAZAR export (unexpected entry {:?}): {}",
                    name.to_string_lossy(),
                    dest.display()
                )));
            }
        }
    }
    if any_entry && !has_universe_toml {
        return Err(QuazarError::InvalidInput(format!(
            "export destination is not empty and is not a previous QUAZAR export (missing universe.toml): {}",
            dest.display()
        )));
    }
    Ok(())
}

/// Validate one frontmatter attachment reference with the same store-side
/// rules as `add_attachment_bytes` (safe names, extension allowlist, size,
/// executable magic) plus source containment and checksum, and read its
/// source binary from `src/attachments/<doc-id>/<stored-name>`.
///
/// Returns `None` with a warning when the reference or file is invalid; the
/// caller drops such references from the imported document.
fn prepare_import_attachment(
    src_root: &Path,
    rel_doc: &str,
    doc_id: Uuid,
    att: &AttachmentRef,
    remaining_budget: u64,
    report: &mut ImportReport,
) -> Option<(AttachmentRef, Vec<u8>)> {
    if !is_safe_component(&att.stored_name) {
        report.warnings.push(format!(
            "{rel_doc}: dropped attachment reference with unsafe stored name: {:?}",
            att.stored_name
        ));
        return None;
    }
    if let Err(err) = validate_filename(&att.filename) {
        report.warnings.push(format!(
            "{rel_doc}: dropped invalid attachment reference ({}): {err}",
            att.filename
        ));
        return None;
    }
    if let Err(err) = validate_filename(&att.stored_name) {
        report.warnings.push(format!(
            "{rel_doc}: dropped invalid attachment reference ({}): {err}",
            att.stored_name
        ));
        return None;
    }
    let source = src_root
        .join("attachments")
        .join(doc_id.to_string())
        .join(&att.stored_name);
    let meta = match fs::symlink_metadata(&source) {
        Ok(meta) => meta,
        Err(_) => {
            report.warnings.push(format!(
                "{rel_doc}: missing attachment file attachments/{doc_id}/{}",
                att.stored_name
            ));
            return None;
        }
    };
    if meta.file_type().is_symlink() || !meta.is_file() {
        report.warnings.push(format!(
            "{rel_doc}: attachment is not a regular file: {}",
            att.stored_name
        ));
        return None;
    }
    let Ok(canonical) = fs::canonicalize(&source) else {
        report.warnings.push(format!(
            "{rel_doc}: could not resolve attachment file {}",
            att.stored_name
        ));
        return None;
    };
    if !canonical.starts_with(src_root) {
        report.warnings.push(format!(
            "{rel_doc}: skipped attachment outside import directory: {}",
            att.stored_name
        ));
        return None;
    }
    if meta.len() > MAX_ATTACHMENT_SIZE {
        report.warnings.push(format!(
            "{rel_doc}: attachment exceeds the 25 MB limit: {}",
            att.stored_name
        ));
        return None;
    }
    if meta.len() > remaining_budget {
        report.warnings.push(format!(
            "{rel_doc}: dropped attachment over the per-document size budget ({} MB): {}",
            MAX_ATTACHMENT_TOTAL_PER_DOC / (1024 * 1024),
            att.stored_name
        ));
        return None;
    }
    let bytes = match fs::read(&canonical) {
        Ok(bytes) => bytes,
        Err(err) => {
            report.warnings.push(format!(
                "{rel_doc}: could not read attachment {}: {err}",
                att.stored_name
            ));
            return None;
        }
    };
    if bytes.len() as u64 > remaining_budget {
        report.warnings.push(format!(
            "{rel_doc}: dropped attachment over the per-document size budget ({} MB): {}",
            MAX_ATTACHMENT_TOTAL_PER_DOC / (1024 * 1024),
            att.stored_name
        ));
        return None;
    }
    if let Err(err) = validate_attachment_content(&bytes) {
        report.warnings.push(format!(
            "{rel_doc}: dropped invalid attachment {}: {err}",
            att.stored_name
        ));
        return None;
    }
    if !att.sha256.is_empty() && !att.sha256.eq_ignore_ascii_case(&sha256_hex(&bytes)) {
        report.warnings.push(format!(
            "{rel_doc}: attachment checksum mismatch, dropped: {}",
            att.stored_name
        ));
        return None;
    }
    let mut reference = att.clone();
    reference.size = bytes.len() as u64;
    Some((reference, bytes))
}

impl Universe {
    /// Import all Markdown files from `src` recursively.
    ///
    /// Files with frontmatter use it (unknown fields ignored); files without
    /// frontmatter become Notes titled after their first H1 or file stem.
    /// Files whose document id already exists or that cannot be parsed are
    /// skipped and reported in `warnings`.
    ///
    /// Attachment binaries referenced by imported frontmatter are copied from
    /// `src/attachments/<doc-id>/<stored-name>` (validated as regular files
    /// canonically contained in `src`, checksum checked, max 25 MB); missing
    /// files produce warnings. Local images referenced from the Markdown body
    /// (`![](path)` or `![[file.png]]`) are also copied into attachments when
    /// they resolve to a regular file inside `src`.
    pub fn import_markdown_dir(&mut self, src: &Path) -> Result<ImportReport> {
        if !src.is_dir() {
            return Err(QuazarError::InvalidInput(format!(
                "import source is not a directory: {}",
                src.display()
            )));
        }
        let src_root = fs::canonicalize(src)?;
        let mut report = ImportReport::default();
        let mut files: Vec<PathBuf> = Vec::new();

        let walker = WalkDir::new(src)
            .follow_links(false)
            .into_iter()
            .filter_entry(|entry| {
                if entry.depth() == 0 {
                    return true;
                }
                let name = entry.file_name().to_string_lossy();
                if name.starts_with('.') {
                    return false;
                }
                !(entry.file_type().is_dir() && name == "node_modules")
            });
        for entry in walker {
            let Ok(entry) = entry else {
                continue;
            };
            if !entry.file_type().is_file() {
                continue;
            }
            let path = entry.into_path();
            let is_md = path
                .extension()
                .and_then(|e| e.to_str())
                .is_some_and(|e| e.eq_ignore_ascii_case("md"));
            if is_md {
                files.push(path);
            }
        }
        files.sort();

        for path in files {
            let rel = relative_display(src, &path);
            let text = match fs::read_to_string(&path) {
                Ok(text) => text,
                Err(_) => {
                    report.skipped += 1;
                    report
                        .warnings
                        .push(format!("{rel}: could not read file as UTF-8 text"));
                    continue;
                }
            };
            let fallback_title = path
                .file_stem()
                .and_then(|s| s.to_str())
                .map(str::to_string);
            let mut doc = match from_markdown_with_fallback(&text, fallback_title.as_deref()) {
                Ok(doc) => doc,
                Err(err) => {
                    report.skipped += 1;
                    report.warnings.push(format!("{rel}: {err}"));
                    continue;
                }
            };
            // Validate frontmatter attachment refs with the same store-side
            // rules as `add_attachment_bytes` and enforce per-document count
            // and size budgets; invalid refs/files are dropped with warnings.
            let mut kept_attachments: Vec<(AttachmentRef, Vec<u8>)> = Vec::new();
            let mut total_attachment_bytes: u64 = 0;
            let mut dropped_over_count = 0usize;
            for att in &doc.attachments {
                if kept_attachments.len() >= MAX_ATTACHMENTS_PER_DOC {
                    dropped_over_count += 1;
                    continue;
                }
                let remaining_budget =
                    MAX_ATTACHMENT_TOTAL_PER_DOC.saturating_sub(total_attachment_bytes);
                let Some((reference, bytes)) = prepare_import_attachment(
                    &src_root,
                    &rel,
                    doc.id,
                    att,
                    remaining_budget,
                    &mut report,
                ) else {
                    continue;
                };
                total_attachment_bytes += bytes.len() as u64;
                kept_attachments.push((reference, bytes));
            }
            if dropped_over_count > 0 {
                report.warnings.push(format!(
                    "{rel}: dropped {dropped_over_count} attachment reference(s) over the {MAX_ATTACHMENTS_PER_DOC}-per-document limit"
                ));
            }
            if self.docs.iter().any(|d| d.id == doc.id) {
                report.skipped += 1;
                report.warnings.push(format!(
                    "{rel}: document {} already exists in this universe",
                    doc.id
                ));
                continue;
            }
            let doc_id = doc.id;
            let body = doc.body.clone();
            // Write validated binaries into the doc-scoped attachments dir
            // before storing the document; drop refs whose write fails.
            let dest_dir = self.attachments_dir().join(doc_id.to_string());
            let mut written_refs: Vec<AttachmentRef> = Vec::new();
            for (reference, bytes) in kept_attachments {
                let dest_path = dest_dir.join(&reference.stored_name);
                let write_result = (|| -> Result<()> {
                    if dest_path.exists() {
                        return Ok(());
                    }
                    fs::create_dir_all(&dest_dir)?;
                    atomic_write(&dest_path, &bytes)
                })();
                match write_result {
                    Ok(()) => written_refs.push(reference),
                    Err(err) => report.warnings.push(format!(
                        "{rel}: could not store attachment {}: {err}",
                        reference.stored_name
                    )),
                }
            }
            doc.attachments = written_refs.clone();
            if let Err(err) = self.upsert_doc(doc) {
                for reference in &written_refs {
                    let _ = fs::remove_file(dest_dir.join(&reference.stored_name));
                }
                let _ = fs::remove_dir(&dest_dir);
                report.skipped += 1;
                report.warnings.push(format!("{rel}: {err}"));
                continue;
            }
            report.imported += 1;

            // Copy resolvable local images / attachment embeds.
            let md_dir = path.parent().unwrap_or(src);
            let mut refs: Vec<String> = extract_image_targets(&body);
            refs.extend(extract_embeds(&body));
            let mut seen = HashSet::new();
            for reference in refs {
                if !seen.insert(reference.to_lowercase()) {
                    continue;
                }
                if !looks_like_attachment_ref(&reference) {
                    continue;
                }
                let Some(candidate) = resolve_local_ref(md_dir, &reference) else {
                    continue;
                };
                let Ok(canonical) = fs::canonicalize(&candidate) else {
                    continue;
                };
                if !canonical.starts_with(&src_root) {
                    report.warnings.push(format!(
                        "{rel}: skipped image outside import directory: {reference}"
                    ));
                    continue;
                }
                let Some(filename) = candidate
                    .file_name()
                    .and_then(|n| n.to_str())
                    .map(str::to_string)
                else {
                    continue;
                };
                let bytes = match fs::read(&candidate) {
                    Ok(bytes) => bytes,
                    Err(err) => {
                        report
                            .warnings
                            .push(format!("{rel}: could not read image {reference}: {err}"));
                        continue;
                    }
                };
                let current_total: u64 = self
                    .get(doc_id)
                    .map(|d| d.attachments.iter().map(|a| a.size).sum())
                    .unwrap_or(0);
                if current_total.saturating_add(bytes.len() as u64) > MAX_ATTACHMENT_TOTAL_PER_DOC {
                    report.warnings.push(format!(
                        "{rel}: skipped image over the per-document attachment size budget: {reference}"
                    ));
                    continue;
                }
                if let Err(err) = self.add_attachment_bytes(doc_id, &filename, &bytes) {
                    report
                        .warnings
                        .push(format!("{rel}: could not attach {reference}: {err}"));
                }
            }
        }
        Ok(report)
    }

    /// Export the universe to `dest` as a plain Markdown directory:
    /// `universe.toml`, `docs/*.md` (wikilinks preserved) and
    /// `attachments/<doc-uuid>/...`.
    ///
    /// The export is built in a temporary sibling directory and swapped into
    /// `dest` only after it is complete, so re-exporting to the same
    /// destination never leaves stale documents or attachment files from a
    /// previous export (renamed slugs vanish, deleted docs stay deleted).
    ///
    /// `dest` must not overlap the universe directory (the universe itself,
    /// anything inside it, or any parent such as the vault root / home
    /// directory). An existing destination is only accepted when it is empty
    /// or a recognized previous QUAZAR export (`universe.toml` regular file,
    /// optional `docs/` and `attachments/` directories and nothing else); any
    /// other directory with user files is rejected without modification.
    pub fn export_markdown_dir(&self, dest: &Path) -> Result<()> {
        validate_export_destination(&self.dir, dest)?;
        let dest_name = dest.file_name().and_then(|n| n.to_str()).ok_or_else(|| {
            QuazarError::InvalidInput(format!("invalid export destination: {}", dest.display()))
        })?;
        let parent = dest
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or_else(|| Path::new("."));
        fs::create_dir_all(parent)?;
        let suffix = Uuid::new_v4().simple();
        let staging = parent.join(format!(".{dest_name}.export-tmp-{suffix}"));
        let old = parent.join(format!(".{dest_name}.export-old-{suffix}"));

        let result = (|| -> Result<()> {
            let docs_dir = staging.join("docs");
            let attachments_dir = staging.join("attachments");
            fs::create_dir_all(&docs_dir)?;
            fs::create_dir_all(&attachments_dir)?;

            let meta_text = toml::to_string_pretty(&self.meta)?;
            atomic_write(&staging.join("universe.toml"), meta_text.as_bytes())?;

            let mut used_names: HashSet<String> = HashSet::new();
            for doc in &self.docs {
                let base = doc_file_name(&doc.title, doc.id);
                let stem = base.trim_end_matches(".md").to_string();
                let mut name = base.clone();
                let mut n = 2u32;
                while !used_names.insert(name.clone()) {
                    name = format!("{stem}-{n}.md");
                    n += 1;
                }
                let markdown = to_markdown(doc)?;
                atomic_write(&docs_dir.join(&name), markdown.as_bytes())?;

                for att in &doc.attachments {
                    let Some(source) = self.attachment_path(doc.id, att) else {
                        continue;
                    };
                    let bytes = fs::read(&source)?;
                    let target_dir = attachments_dir.join(doc.id.to_string());
                    fs::create_dir_all(&target_dir)?;
                    atomic_write(&target_dir.join(&att.stored_name), &bytes)?;
                }
            }

            // Swap the fully built staging directory into `dest`.
            if dest.exists() {
                fs::rename(dest, &old)?;
                if let Err(err) = fs::rename(&staging, dest) {
                    let _ = fs::rename(&old, dest);
                    return Err(err.into());
                }
                let _ = fs::remove_dir_all(&old);
            } else {
                fs::rename(&staging, dest)?;
            }
            Ok(())
        })();
        if result.is_err() {
            let _ = fs::remove_dir_all(&staging);
        }
        result
    }
}
