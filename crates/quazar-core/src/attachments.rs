//! Attachment storage with an extension allowlist, size/count limits, hash
//! naming, dedupe and path-containment checks.

use std::fs;
use std::path::{Path, PathBuf};

use sha2::{Digest, Sha256};
use uuid::Uuid;

use crate::error::{QuazarError, Result};
use crate::model::AttachmentRef;
use crate::universe::{atomic_write, Universe};

/// File extensions permitted for attachments (lower-case, without dot).
pub const ALLOWED_ATTACHMENT_EXTENSIONS: &[&str] = &[
    "png", "jpg", "jpeg", "webp", "gif", "pdf", "txt", "md", "csv", "json",
];

/// Maximum size of a single attachment: 25 MB.
pub const MAX_ATTACHMENT_SIZE: u64 = 25 * 1024 * 1024;

/// Maximum number of attachments per document.
pub const MAX_ATTACHMENTS_PER_DOC: usize = 20;

/// Total attachment size budget per document when importing Markdown
/// directories (attachments beyond this budget are dropped with a warning).
pub const MAX_ATTACHMENT_TOTAL_PER_DOC: u64 = 64 * 1024 * 1024;

fn extension_of(filename: &str) -> Option<String> {
    let (_, ext) = filename.rsplit_once('.')?;
    if ext.is_empty() {
        return None;
    }
    Some(ext.to_ascii_lowercase())
}

pub(crate) fn is_extension_allowed(filename: &str) -> bool {
    extension_of(filename).is_some_and(|ext| ALLOWED_ATTACHMENT_EXTENSIONS.contains(&ext.as_str()))
}

fn mime_for(filename: &str) -> Option<&'static str> {
    match extension_of(filename)?.as_str() {
        "png" => Some("image/png"),
        "jpg" | "jpeg" => Some("image/jpeg"),
        "webp" => Some("image/webp"),
        "gif" => Some("image/gif"),
        "pdf" => Some("application/pdf"),
        "txt" => Some("text/plain"),
        "md" => Some("text/markdown"),
        "csv" => Some("text/csv"),
        "json" => Some("application/json"),
        _ => None,
    }
}

/// Validate a user-supplied attachment file name: no path separators, no
/// `..`, no NUL/control characters, and an allow-listed extension.
pub(crate) fn validate_filename(filename: &str) -> Result<()> {
    if filename.is_empty() {
        return Err(QuazarError::Attachment("file name is empty".to_string()));
    }
    if filename.len() > 255 {
        return Err(QuazarError::Attachment("file name is too long".to_string()));
    }
    if filename == "." || filename == ".." || filename.contains("..") {
        return Err(QuazarError::Attachment(format!(
            "file name is not allowed: {filename:?}"
        )));
    }
    if filename.contains('/') || filename.contains('\\') {
        return Err(QuazarError::Attachment(format!(
            "file name must not contain path separators: {filename:?}"
        )));
    }
    if filename.chars().any(|c| c == '\0' || c.is_control()) {
        return Err(QuazarError::Attachment(format!(
            "file name contains control characters: {filename:?}"
        )));
    }
    if filename.trim().is_empty() {
        return Err(QuazarError::Attachment("file name is empty".to_string()));
    }
    if !is_extension_allowed(filename) {
        return Err(QuazarError::Attachment(format!(
            "file type is not allowed: {filename:?}"
        )));
    }
    Ok(())
}

/// Sanitize the original file name for storage: ASCII alphanumerics, `-`, `_`
/// and `.` are kept; everything else becomes `_`; leading dots are removed and
/// the stem is truncated so the result fits comfortably in a file name.
fn sanitize_stored_filename(original: &str) -> String {
    let mut cleaned: String = original
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.') {
                c
            } else {
                '_'
            }
        })
        .collect();
    while cleaned.starts_with('.') {
        cleaned.remove(0);
    }
    if cleaned.is_empty() {
        return "file".to_string();
    }
    const MAX_LEN: usize = 80;
    if cleaned.len() > MAX_LEN {
        // `cleaned` is pure ASCII, so byte slicing is safe.
        let ext_len = extension_of(&cleaned).map(|ext| ext.len() + 1).unwrap_or(0);
        if ext_len > 0 && ext_len < MAX_LEN {
            let stem_len = MAX_LEN - ext_len;
            let mut truncated: String = cleaned[..cleaned.len() - ext_len]
                .chars()
                .take(stem_len)
                .collect();
            truncated.push_str(&cleaned[cleaned.len() - ext_len..]);
            cleaned = truncated;
        } else {
            cleaned.truncate(MAX_LEN);
        }
    }
    if cleaned.is_empty() || cleaned == "." || cleaned == ".." {
        "file".to_string()
    } else {
        cleaned
    }
}

fn sha256_hex(bytes: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    hex::encode(hasher.finalize())
}

pub(crate) fn is_safe_component(name: &str) -> bool {
    !name.is_empty()
        && name != "."
        && name != ".."
        && !name.contains('/')
        && !name.contains('\\')
        && !name.contains("..")
        && !name.contains('\0')
}

/// Content checks shared by `add_attachment_bytes` and Markdown import:
/// enforces the 25 MB per-file limit and rejects executable magic bytes.
pub(crate) fn validate_attachment_content(bytes: &[u8]) -> Result<()> {
    if bytes.len() as u64 > MAX_ATTACHMENT_SIZE {
        return Err(QuazarError::Attachment(format!(
            "file exceeds the {} MB limit",
            MAX_ATTACHMENT_SIZE / (1024 * 1024)
        )));
    }
    if bytes.starts_with(b"\x7fELF") {
        return Err(QuazarError::Attachment(
            "executable files are not allowed".to_string(),
        ));
    }
    Ok(())
}

impl Universe {
    /// Copy a file from disk into `attachments/<doc-uuid>/`.
    ///
    /// Rejects symlinks, directories, files larger than 25 MB, disallowed
    /// extensions, and documents that already have 20 attachments.
    pub fn add_attachment(&mut self, doc_id: Uuid, src: &Path) -> Result<AttachmentRef> {
        let meta = fs::symlink_metadata(src).map_err(|err| {
            if err.kind() == std::io::ErrorKind::NotFound {
                QuazarError::NotFound(format!("attachment source {}", src.display()))
            } else {
                QuazarError::Io(err)
            }
        })?;
        if meta.file_type().is_symlink() {
            return Err(QuazarError::Attachment(
                "symbolic links are not allowed".to_string(),
            ));
        }
        if !meta.is_file() {
            return Err(QuazarError::Attachment(
                "source is not a regular file".to_string(),
            ));
        }
        if meta.len() > MAX_ATTACHMENT_SIZE {
            return Err(QuazarError::Attachment(format!(
                "file exceeds the {} MB limit",
                MAX_ATTACHMENT_SIZE / (1024 * 1024)
            )));
        }
        let filename = src
            .file_name()
            .and_then(|n| n.to_str())
            .ok_or_else(|| QuazarError::Attachment("file name is not valid UTF-8".to_string()))?
            .to_string();
        validate_filename(&filename)?;
        let bytes = fs::read(src)?;
        if bytes.len() as u64 > MAX_ATTACHMENT_SIZE {
            return Err(QuazarError::Attachment(format!(
                "file exceeds the {} MB limit",
                MAX_ATTACHMENT_SIZE / (1024 * 1024)
            )));
        }
        self.add_attachment_bytes(doc_id, &filename, &bytes)
    }

    /// Store attachment bytes under `attachments/<doc-uuid>/` and append a
    /// reference to the document.
    ///
    /// The stored name is `<sha256[..12]>-<sanitized-filename>`. Re-adding the
    /// same content with the same original filename to the same document
    /// returns the existing reference (dedupe); if the stored file is missing
    /// from disk it is restored from `bytes`.
    pub fn add_attachment_bytes(
        &mut self,
        doc_id: Uuid,
        filename: &str,
        bytes: &[u8],
    ) -> Result<AttachmentRef> {
        if self.get(doc_id).is_none() {
            return Err(QuazarError::NotFound(format!("document {doc_id}")));
        }
        validate_filename(filename)?;
        validate_attachment_content(bytes)?;
        let sha256 = sha256_hex(bytes);
        if let Some(existing) = self.get(doc_id).and_then(|doc| {
            doc.attachments
                .iter()
                .find(|a| {
                    a.sha256 == sha256
                        && a.filename == filename
                        && is_safe_component(&a.stored_name)
                })
                .cloned()
        }) {
            // Dedupe: make sure the stored file actually exists (it may have
            // been deleted manually or lost during a partial import).
            let dir = self.attachments_dir().join(doc_id.to_string());
            let path = dir.join(&existing.stored_name);
            if !path.exists() {
                fs::create_dir_all(&dir)?;
                atomic_write(&path, bytes)?;
            }
            return Ok(existing);
        }
        let current_count = self
            .get(doc_id)
            .map(|doc| doc.attachments.len())
            .unwrap_or(0);
        if current_count >= MAX_ATTACHMENTS_PER_DOC {
            return Err(QuazarError::Attachment(format!(
                "document already has the maximum of {MAX_ATTACHMENTS_PER_DOC} attachments"
            )));
        }

        let sanitized = sanitize_stored_filename(filename);
        let stored_name = format!("{}-{}", &sha256[..12], sanitized);
        let dir = self.attachments_dir().join(doc_id.to_string());
        fs::create_dir_all(&dir)?;
        let path = dir.join(&stored_name);
        if !path.exists() {
            atomic_write(&path, bytes)?;
        }
        let reference = AttachmentRef {
            filename: filename.to_string(),
            stored_name,
            sha256,
            size: bytes.len() as u64,
            mime: mime_for(filename).map(str::to_string),
        };

        let mut doc = self
            .get(doc_id)
            .cloned()
            .ok_or_else(|| QuazarError::NotFound(format!("document {doc_id}")))?;
        doc.attachments.push(reference.clone());
        self.upsert_doc(doc)?;
        Ok(reference)
    }

    /// Resolve the on-disk path of an attachment, verifying that the
    /// canonical path stays inside this universe's `attachments/` directory.
    /// Returns `None` when the file is missing, the stored name is unsafe, or
    /// a symlink escapes the attachments directory.
    pub fn attachment_path(&self, doc_id: Uuid, att: &AttachmentRef) -> Option<PathBuf> {
        if !is_safe_component(&att.stored_name) {
            return None;
        }
        let root = self.attachments_dir();
        let candidate = root.join(doc_id.to_string()).join(&att.stored_name);
        let root_canon = fs::canonicalize(&root).ok()?;
        let candidate_canon = fs::canonicalize(&candidate).ok()?;
        if !candidate_canon.starts_with(&root_canon) {
            return None;
        }
        if !candidate_canon.is_file() {
            return None;
        }
        Some(candidate)
    }

    /// Remove an attachment reference from a document. Attachments are
    /// document-scoped (`attachments/<doc-uuid>/<stored_name>`), so the stored
    /// file is deleted when the same document has no remaining reference to
    /// that `stored_name` (references in other documents live in their own
    /// directories and never keep this file alive).
    pub fn remove_attachment(&mut self, doc_id: Uuid, stored_name: &str) -> Result<()> {
        if !is_safe_component(stored_name) {
            return Err(QuazarError::InvalidInput(format!(
                "invalid stored attachment name: {stored_name:?}"
            )));
        }
        let mut doc = self
            .get(doc_id)
            .cloned()
            .ok_or_else(|| QuazarError::NotFound(format!("document {doc_id}")))?;
        let pos = doc
            .attachments
            .iter()
            .position(|a| a.stored_name == stored_name)
            .ok_or_else(|| {
                QuazarError::NotFound(format!("attachment {stored_name} on document {doc_id}"))
            })?;
        doc.attachments.remove(pos);

        let still_referenced_in_doc = doc.attachments.iter().any(|a| a.stored_name == stored_name);
        self.upsert_doc(doc)?;

        if !still_referenced_in_doc {
            let dir = self.attachments_dir().join(doc_id.to_string());
            let path = dir.join(stored_name);
            if path.is_file() {
                fs::remove_file(&path)?;
            }
            let _ = fs::remove_dir(&dir);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn filename_validation_and_sanitization() {
        assert!(validate_filename("photo.png").is_ok());
        assert!(validate_filename("report.PDF").is_ok());
        assert!(validate_filename("script.sh").is_err());
        assert!(validate_filename("vector.svg").is_err());
        assert!(validate_filename("page.html").is_err());
        assert!(validate_filename("app.js").is_err());
        assert!(validate_filename("program.exe").is_err());
        assert!(validate_filename("../secret.txt").is_err());
        assert!(validate_filename("a/b.txt").is_err());
        assert!(validate_filename("a\\b.txt").is_err());
        assert!(validate_filename("bad\0name.txt").is_err());
        assert!(validate_filename("").is_err());
        assert!(validate_filename("noext").is_err());
        assert_eq!(
            sanitize_stored_filename("My Photo (1).png"),
            "My_Photo__1_.png"
        );
        assert_eq!(sanitize_stored_filename("...png"), "png");
        assert_eq!(sanitize_stored_filename("файл.txt"), "____.txt");
        assert!(!is_safe_component("../x"));
        assert!(!is_safe_component("a/b"));
        assert!(is_safe_component("abc123-photo.png"));
    }
}
