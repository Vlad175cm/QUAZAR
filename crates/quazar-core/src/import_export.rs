//! Import from and export to plain Markdown directories.

use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

use walkdir::WalkDir;

use crate::attachments::ALLOWED_ATTACHMENT_EXTENSIONS;
use crate::error::{QuazarError, Result};
use crate::markdown::{
    extract_embeds, extract_image_targets, from_markdown_with_fallback, to_markdown,
};
use crate::model::ImportReport;
use crate::universe::{atomic_write, doc_file_name, Universe};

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

impl Universe {
    /// Import all Markdown files from `src` recursively.
    ///
    /// Files with frontmatter use it (unknown fields ignored); files without
    /// frontmatter become Notes titled after their first H1 or file stem.
    /// Files whose document id already exists or that cannot be parsed are
    /// skipped and reported in `warnings`. Local images referenced from the
    /// Markdown (`![](path)` or `![[file.png]]`) are copied into attachments
    /// when they resolve to a regular file inside `src`.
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
            let doc = match from_markdown_with_fallback(&text, fallback_title.as_deref()) {
                Ok(doc) => doc,
                Err(err) => {
                    report.skipped += 1;
                    report.warnings.push(format!("{rel}: {err}"));
                    continue;
                }
            };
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
            if let Err(err) = self.upsert_doc(doc) {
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
    pub fn export_markdown_dir(&self, dest: &Path) -> Result<()> {
        let docs_dir = dest.join("docs");
        let attachments_dir = dest.join("attachments");
        fs::create_dir_all(&docs_dir)?;
        fs::create_dir_all(&attachments_dir)?;

        let meta_text = toml::to_string_pretty(&self.meta)?;
        atomic_write(&dest.join("universe.toml"), meta_text.as_bytes())?;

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
        Ok(())
    }
}
