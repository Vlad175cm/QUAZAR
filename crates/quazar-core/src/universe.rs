//! Universe (vault) lifecycle, document persistence, trash and file helpers.

use std::collections::HashMap;
use std::fmt;
use std::fs::{self, File, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};

use chrono::Utc;
use uuid::Uuid;

use crate::error::{QuazarError, Result};
use crate::index::Index;
use crate::markdown::{from_markdown, rewrite_wikilinks, to_markdown};
use crate::model::{
    DocType, Document, EventData, MissionData, ProjectData, TaskData, TrashItem, UniverseMeta,
    UniverseSummary,
};
use crate::recurrence::local_naive;

/// One independent QUAZAR universe (vault directory).
///
/// Layout:
///
/// ```text
/// <dir>/universe.toml
/// <dir>/docs/<slug>-<shortid>.md
/// <dir>/attachments/<doc-uuid>/<sha-prefix>-<filename>
/// <dir>/.trash/<trash-id>/<doc-file> + trash.toml
/// <dir>/backups/
/// <dir>/index.sqlite
/// ```
pub struct Universe {
    /// Root directory of this universe.
    pub dir: PathBuf,
    /// Metadata stored in `universe.toml`.
    pub meta: UniverseMeta,
    /// All live documents, in load/creation order.
    pub docs: Vec<Document>,
    /// Actual on-disk file for each document id.
    pub(crate) files: HashMap<Uuid, PathBuf>,
    /// Rebuildable SQLite + FTS5 index (private; may be `None` if SQLite is
    /// unavailable, in which case search falls back to an in-memory scan).
    pub(crate) index: Option<Index>,
}

impl fmt::Debug for Universe {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Universe")
            .field("dir", &self.dir)
            .field("meta", &self.meta)
            .field("docs", &self.docs.len())
            .field("index", &self.index.is_some())
            .finish()
    }
}

/// Write `bytes` to `path` atomically: temp file in the same directory,
/// `write_all`, `sync_all`, then `rename` over the target.
pub(crate) fn atomic_write(path: &Path, bytes: &[u8]) -> Result<()> {
    let parent = path
        .parent()
        .ok_or_else(|| QuazarError::InvalidPath(path.to_path_buf()))?;
    fs::create_dir_all(parent)?;
    let file_name = path.file_name().and_then(|n| n.to_str()).unwrap_or("file");
    let tmp = parent.join(format!(".{file_name}.tmp-{}", Uuid::new_v4().simple()));
    let result = (|| -> Result<()> {
        let mut file = OpenOptions::new().write(true).create_new(true).open(&tmp)?;
        file.write_all(bytes)?;
        file.sync_all()?;
        drop(file);
        fs::rename(&tmp, path)?;
        if let Ok(dir) = File::open(parent) {
            let _ = dir.sync_all();
        }
        Ok(())
    })();
    if result.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    result
}

/// Turn a title into an ASCII, lowercase, hyphen-separated file-name slug.
///
/// Basic Cyrillic is transliterated; other non-ASCII characters become
/// separators. The result is at most 60 characters and falls back to `"doc"`.
pub fn slugify(title: &str) -> String {
    let mut out = String::new();
    let mut pending_sep = false;
    let push_char = |out: &mut String, pending_sep: &mut bool, c: char| {
        if !c.is_ascii_alphanumeric() {
            if !out.is_empty() {
                *pending_sep = true;
            }
            return;
        }
        if *pending_sep && !out.is_empty() {
            out.push('-');
        }
        *pending_sep = false;
        out.push(c.to_ascii_lowercase());
    };
    for ch in title.chars() {
        if let Some(mapped) = cyrillic_to_latin(ch) {
            for c in mapped.chars() {
                push_char(&mut out, &mut pending_sep, c);
            }
        } else {
            push_char(&mut out, &mut pending_sep, ch);
        }
    }
    if out.len() > 60 {
        out.truncate(60);
        while out.ends_with('-') {
            out.pop();
        }
    }
    if out.is_empty() {
        "doc".to_string()
    } else {
        out
    }
}

fn cyrillic_to_latin(ch: char) -> Option<&'static str> {
    let lower = ch.to_lowercase().next()?;
    Some(match lower {
        'а' => "a",
        'б' => "b",
        'в' => "v",
        'г' => "g",
        'д' => "d",
        'е' => "e",
        'ё' => "e",
        'ж' => "zh",
        'з' => "z",
        'и' => "i",
        'й' => "y",
        'к' => "k",
        'л' => "l",
        'м' => "m",
        'н' => "n",
        'о' => "o",
        'п' => "p",
        'р' => "r",
        'с' => "s",
        'т' => "t",
        'у' => "u",
        'ф' => "f",
        'х' => "kh",
        'ц' => "ts",
        'ч' => "ch",
        'ш' => "sh",
        'щ' => "shch",
        'ъ' => "",
        'ы' => "y",
        'ь' => "",
        'э' => "e",
        'ю' => "yu",
        'я' => "ya",
        'і' => "i",
        'ї' => "yi",
        'є' => "ye",
        'ґ' => "g",
        _ => return None,
    })
}

/// First 8 hex characters of a UUID (used in document file names).
pub(crate) fn short_id(id: Uuid) -> String {
    id.simple().to_string()[..8].to_string()
}

/// Canonical document file name: `<slug>-<shortid>.md`.
pub(crate) fn doc_file_name(title: &str, id: Uuid) -> String {
    format!("{}-{}.md", slugify(title), short_id(id))
}

/// Move a duplicate-id Markdown file into `docs/.duplicates/` under a hidden
/// name so subsequent opens (and backups) ignore it. Best-effort: returns the
/// new path when the rename succeeded.
fn quarantine_duplicate_doc(docs_dir: &Path, path: &Path) -> Option<PathBuf> {
    let duplicates_dir = docs_dir.join(".duplicates");
    fs::create_dir_all(&duplicates_dir).ok()?;
    let name = path.file_name()?.to_str()?;
    let mut target = duplicates_dir.join(format!(".duplicate-{name}"));
    let mut suffix = 2u32;
    while target.exists() {
        target = duplicates_dir.join(format!(".duplicate-{suffix}-{name}"));
        suffix += 1;
    }
    fs::rename(path, &target).ok()?;
    Some(target)
}

fn normalize_new_document(mut doc: Document) -> Document {
    let trimmed = doc.title.trim();
    if trimmed.is_empty() {
        doc.title = doc.doc_type.default_title().to_string();
    } else if trimmed.len() != doc.title.len() {
        doc.title = trimmed.to_string();
    }
    match doc.doc_type {
        DocType::Task if doc.task.is_none() => doc.task = Some(TaskData::default()),
        DocType::Event if doc.event.is_none() => doc.event = Some(EventData::default()),
        DocType::Project if doc.project.is_none() => doc.project = Some(ProjectData::default()),
        DocType::Mission if doc.mission.is_none() => doc.mission = Some(MissionData::default()),
        _ => {}
    }
    doc
}

/// Initialize anchors for a brand-new task (or imported task). Existing
/// caller-supplied anchors are preserved (e.g. an exported series whose
/// current due is already clamped); missing anchors are derived from the
/// current due/scheduled values. Non-recurring tasks have no anchors.
fn initialize_new_task_anchors(task: &mut TaskData) {
    if task.recurrence.is_none() {
        task.due_anchor = None;
        task.scheduled_anchor = None;
        return;
    }
    if task.due_anchor.is_none() {
        task.due_anchor = task.due.map(local_naive);
    }
    if task.scheduled_anchor.is_none() {
        task.scheduled_anchor = task.scheduled_date;
    }
}

/// Reconcile core-managed recurrence anchors when a caller edits an existing
/// task through [`Universe::upsert_doc`].
///
/// * due changed/cleared -> `due_anchor` becomes the new due's local naive
///   value (or `None`);
/// * scheduled_date changed/cleared -> `scheduled_anchor` becomes the new
///   value (or `None`);
/// * recurrence added, or task data newly created -> both anchors are
///   initialized from the current due/scheduled values;
/// * recurrence removed -> both anchors are cleared;
/// * freq or interval changed -> both anchors reset to current values;
/// * only `until` changed (or nothing recurrence-related changed) -> existing
///   core-managed anchors are kept.
///
/// Internal recurrence writes (`upsert_doc_internal`) bypass this so that
/// `complete_task` / `roll_over_recurring` can advance dates while keeping the
/// original anchors.
fn reconcile_task_anchors_for_edit(old_task: Option<&TaskData>, new_task: &mut TaskData) {
    let Some(new_rec) = new_task.recurrence.as_ref() else {
        new_task.due_anchor = None;
        new_task.scheduled_anchor = None;
        return;
    };
    let Some(old_task) = old_task else {
        new_task.due_anchor = new_task.due.map(local_naive);
        new_task.scheduled_anchor = new_task.scheduled_date;
        return;
    };
    let reset_both = match old_task.recurrence.as_ref() {
        None => true, // recurrence added
        Some(old_rec) => old_rec.freq != new_rec.freq || old_rec.step() != new_rec.step(),
    };
    if reset_both {
        new_task.due_anchor = new_task.due.map(local_naive);
        new_task.scheduled_anchor = new_task.scheduled_date;
        return;
    }
    // Same recurrence cadence (possibly only `until` changed): keep the
    // core-managed anchors unless the corresponding date was edited.
    let mut due_anchor = old_task.due_anchor;
    let mut scheduled_anchor = old_task.scheduled_anchor;
    if old_task.due != new_task.due {
        due_anchor = new_task.due.map(local_naive);
    }
    if old_task.scheduled_date != new_task.scheduled_date {
        scheduled_anchor = new_task.scheduled_date;
    }
    if due_anchor.is_none() {
        due_anchor = new_task.due.map(local_naive);
    }
    if scheduled_anchor.is_none() {
        scheduled_anchor = new_task.scheduled_date;
    }
    new_task.due_anchor = due_anchor;
    new_task.scheduled_anchor = scheduled_anchor;
}

impl Universe {
    /// Create a new, empty universe at `dir`.
    pub fn create(dir: &Path, name: &str, palette: &str) -> Result<Self> {
        let meta_path = dir.join("universe.toml");
        if meta_path.exists() {
            return Err(QuazarError::AlreadyExists(format!(
                "universe already exists at {}",
                dir.display()
            )));
        }
        for sub in ["docs", "attachments", ".trash", "backups"] {
            fs::create_dir_all(dir.join(sub))?;
        }
        let meta = UniverseMeta::new(name, palette);
        let mut universe = Self {
            dir: dir.to_path_buf(),
            meta,
            docs: Vec::new(),
            files: HashMap::new(),
            index: None,
        };
        universe.save_meta()?;
        let _ = universe.rebuild_index();
        Ok(universe)
    }

    /// Open an existing universe, load all Markdown documents and rebuild the
    /// SQLite/FTS5 index from them. A corrupt index is deleted and recreated.
    pub fn open(dir: &Path) -> Result<Self> {
        let meta_path = dir.join("universe.toml");
        let text = match fs::read_to_string(&meta_path) {
            Ok(text) => text,
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
                return Err(QuazarError::NotFound(format!(
                    "universe.toml not found in {}",
                    dir.display()
                )));
            }
            Err(err) => return Err(err.into()),
        };
        let meta: UniverseMeta = toml::from_str(&text)?;
        for sub in ["docs", "attachments", ".trash", "backups"] {
            fs::create_dir_all(dir.join(sub))?;
        }

        let docs_dir = dir.join("docs");
        let mut paths: Vec<PathBuf> = fs::read_dir(&docs_dir)?
            .filter_map(|entry| entry.ok())
            .map(|entry| entry.path())
            .filter(|p| {
                p.is_file()
                    && p.extension().and_then(|e| e.to_str()) == Some("md")
                    && !p
                        .file_name()
                        .and_then(|n| n.to_str())
                        .is_some_and(|n| n.starts_with('.'))
            })
            .collect();
        paths.sort();

        let mut docs = Vec::new();
        let mut files = HashMap::new();
        for path in paths {
            let Ok(content) = fs::read_to_string(&path) else {
                continue;
            };
            let Ok(doc) = from_markdown(&content) else {
                continue;
            };
            if files.contains_key(&doc.id) {
                // Duplicate id on disk: keep the first file and move the later
                // duplicate into `docs/.duplicates/` so it cannot resurface
                // (e.g. after the kept file is renamed to another slug).
                quarantine_duplicate_doc(&docs_dir, &path);
                continue;
            }
            files.insert(doc.id, path);
            docs.push(doc);
        }

        let mut universe = Self {
            dir: dir.to_path_buf(),
            meta,
            docs,
            files,
            index: None,
        };
        let _ = universe.rebuild_index();
        Ok(universe)
    }

    /// List all valid universes directly under `vault_root` (directories that
    /// contain a parseable `universe.toml`). Missing vault root yields an
    /// empty list.
    pub fn list(vault_root: &Path) -> Result<Vec<UniverseSummary>> {
        let entries = match fs::read_dir(vault_root) {
            Ok(entries) => entries,
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(err) => return Err(err.into()),
        };
        let mut out = Vec::new();
        for entry in entries.flatten() {
            let path = entry.path();
            if !path.is_dir() {
                continue;
            }
            let Ok(text) = fs::read_to_string(path.join("universe.toml")) else {
                continue;
            };
            let Ok(meta) = toml::from_str::<UniverseMeta>(&text) else {
                continue;
            };
            let doc_count = fs::read_dir(path.join("docs"))
                .map(|rd| {
                    rd.flatten()
                        .filter(|e| {
                            let p = e.path();
                            p.is_file() && p.extension().and_then(|x| x.to_str()) == Some("md")
                        })
                        .count()
                })
                .unwrap_or(0);
            out.push(UniverseSummary {
                id: meta.id,
                name: meta.name,
                dir: path,
                doc_count,
                palette: meta.palette,
            });
        }
        out.sort_by(|a, b| {
            a.name
                .to_lowercase()
                .cmp(&b.name.to_lowercase())
                .then_with(|| a.dir.cmp(&b.dir))
        });
        Ok(out)
    }

    /// Root directory of this universe.
    pub fn docs_dir(&self) -> PathBuf {
        self.dir.join("docs")
    }

    /// Attachments root directory (`<dir>/attachments`).
    pub fn attachments_dir(&self) -> PathBuf {
        self.dir.join("attachments")
    }

    /// Trash root directory (`<dir>/.trash`).
    pub fn trash_dir(&self) -> PathBuf {
        self.dir.join(".trash")
    }

    /// Backups directory (`<dir>/backups`).
    pub fn backups_dir(&self) -> PathBuf {
        self.dir.join("backups")
    }

    /// Path of the SQLite index file (`<dir>/index.sqlite`).
    pub fn index_path(&self) -> PathBuf {
        self.dir.join("index.sqlite")
    }

    /// Current file on disk for a document, if known.
    pub fn doc_file(&self, id: Uuid) -> Option<PathBuf> {
        if let Some(path) = self.files.get(&id) {
            return Some(path.clone());
        }
        self.get(id)
            .map(|doc| self.docs_dir().join(doc_file_name(&doc.title, doc.id)))
    }

    /// Persist `universe.toml` atomically.
    pub fn save_meta(&self) -> Result<()> {
        let text = toml::to_string_pretty(&self.meta)?;
        atomic_write(&self.dir.join("universe.toml"), text.as_bytes())
    }

    /// Create a document with defaults for `doc_type` and persist it.
    pub fn create_doc(&mut self, doc_type: DocType, title: &str) -> Result<Uuid> {
        let doc = Document::new(doc_type, title);
        let id = doc.id;
        self.insert_new_doc(doc)?;
        Ok(id)
    }

    fn insert_new_doc(&mut self, doc: Document) -> Result<()> {
        let mut doc = normalize_new_document(doc);
        if let Some(task) = doc.task.as_mut() {
            initialize_new_task_anchors(task);
        }
        if self.files.contains_key(&doc.id) || self.docs.iter().any(|d| d.id == doc.id) {
            return Err(QuazarError::AlreadyExists(format!(
                "document {} already exists",
                doc.id
            )));
        }
        let path = self.unique_doc_path(&doc.title, doc.id, None);
        let markdown = to_markdown(&doc)?;
        atomic_write(&path, markdown.as_bytes())?;
        self.files.insert(doc.id, path);
        self.docs.push(doc.clone());
        self.index_upsert_doc(&doc);
        Ok(())
    }

    fn unique_doc_path(&self, title: &str, id: Uuid, ignore: Option<&Path>) -> PathBuf {
        let docs_dir = self.docs_dir();
        let base = doc_file_name(title, id);
        let stem = base.trim_end_matches(".md");
        let mut candidate = docs_dir.join(&base);
        let mut n = 2u32;
        while candidate.exists() && ignore != Some(candidate.as_path()) {
            candidate = docs_dir.join(format!("{stem}-{n}.md"));
            n += 1;
        }
        candidate
    }

    /// Insert a new document or update an existing one by `id`.
    ///
    /// Updating an existing document sets `updated_at` to now. If the title
    /// changed, every wikilink in all documents that targeted the old title is
    /// rewritten to the new title (aliases and code blocks preserved), and the
    /// document file is renamed to match the new slug. All writes are atomic.
    ///
    /// For task documents this also reconciles the core-managed recurrence
    /// anchors (`due_anchor`, `scheduled_anchor`) against the previously
    /// stored task: editing due/scheduled resets the corresponding anchor,
    /// adding/removing/changing the recurrence cadence resets or clears both,
    /// and changing only `until` keeps them. Internal recurrence writes
    /// (`complete_task`, `roll_over_recurring`, reminder firing) use the
    /// private non-reconciling path instead.
    pub fn upsert_doc(&mut self, doc: Document) -> Result<()> {
        self.upsert_doc_impl(doc, true)
    }

    /// Persist a document without caller-edit anchor reconciliation (used by
    /// the core's own recurrence and reminder machinery).
    pub(crate) fn upsert_doc_internal(&mut self, doc: Document) -> Result<()> {
        self.upsert_doc_impl(doc, false)
    }

    fn upsert_doc_impl(&mut self, doc: Document, reconcile_anchors: bool) -> Result<()> {
        let mut doc = normalize_new_document(doc);
        let Some(pos) = self.docs.iter().position(|d| d.id == doc.id) else {
            return self.insert_new_doc(doc);
        };

        let old = self.docs[pos].clone();
        if reconcile_anchors {
            if let Some(task) = doc.task.as_mut() {
                reconcile_task_anchors_for_edit(old.task.as_ref(), task);
            }
        }
        let now = Utc::now();
        doc.updated_at = now;
        let title_changed = old.title.trim() != doc.title.trim();
        if title_changed {
            doc.body = rewrite_wikilinks(&doc.body, &old.title, &doc.title);
        }

        // Collect other documents whose body needs wikilink rewriting.
        let mut changed_others: Vec<(usize, Document)> = Vec::new();
        if title_changed {
            for (idx, other) in self.docs.iter().enumerate() {
                if idx == pos {
                    continue;
                }
                let new_body = rewrite_wikilinks(&other.body, &old.title, &doc.title);
                if new_body != other.body {
                    let mut updated = other.clone();
                    updated.body = new_body;
                    updated.updated_at = now;
                    changed_others.push((idx, updated));
                }
            }
        }

        let old_path = self
            .files
            .get(&doc.id)
            .cloned()
            .unwrap_or_else(|| self.docs_dir().join(doc_file_name(&old.title, old.id)));
        let new_path = if title_changed {
            self.unique_doc_path(&doc.title, doc.id, Some(&old_path))
        } else {
            old_path.clone()
        };

        // 1. Write other modified documents.
        for (_, other) in &changed_others {
            let md = to_markdown(other)?;
            atomic_write(&self.files[&other.id], md.as_bytes())?;
        }
        // 2. Rename this document's file if the slug changed.
        if new_path != old_path && old_path.exists() {
            if let Some(parent) = new_path.parent() {
                fs::create_dir_all(parent)?;
            }
            fs::rename(&old_path, &new_path)?;
        }
        // 3. Write this document.
        let md = to_markdown(&doc)?;
        atomic_write(&new_path, md.as_bytes())?;

        // 4. Commit to memory + index.
        for (idx, other) in changed_others {
            let id = other.id;
            self.docs[idx] = other;
            self.index_upsert_doc_by_id(id);
        }
        self.docs[pos] = doc.clone();
        self.files.insert(doc.id, new_path);
        self.index_upsert_doc(&doc);
        Ok(())
    }

    /// Persist a document without changing `updated_at` (used for metadata
    /// changes such as constellation assignment). Title changes fall back to
    /// [`Universe::upsert_doc`] so files are renamed and links rewritten.
    pub(crate) fn persist_doc_unchanged(&mut self, doc: Document) -> Result<()> {
        let Some(pos) = self.docs.iter().position(|d| d.id == doc.id) else {
            return Err(QuazarError::NotFound(format!("document {}", doc.id)));
        };
        if self.docs[pos].title != doc.title {
            return self.upsert_doc(doc);
        }
        let path = self
            .files
            .get(&doc.id)
            .cloned()
            .unwrap_or_else(|| self.docs_dir().join(doc_file_name(&doc.title, doc.id)));
        let md = to_markdown(&doc)?;
        atomic_write(&path, md.as_bytes())?;
        self.files.insert(doc.id, path);
        self.docs[pos] = doc.clone();
        self.index_upsert_doc(&doc);
        Ok(())
    }

    fn index_upsert_doc_by_id(&mut self, id: Uuid) {
        if let Some(doc) = self.docs.iter().find(|d| d.id == id).cloned() {
            self.index_upsert_doc(&doc);
        }
    }

    /// Borrow a document by id.
    pub fn get(&self, id: Uuid) -> Option<&Document> {
        self.docs.iter().find(|d| d.id == id)
    }

    /// Mutably borrow a document by id.
    ///
    /// **Note:** changes made through this reference live only in memory and
    /// bypass disk/index writes. The UI should clone the document, modify the
    /// clone and call [`Universe::upsert_doc`].
    pub fn get_mut(&mut self, id: Uuid) -> Option<&mut Document> {
        self.docs.iter_mut().find(|d| d.id == id)
    }

    /// Rename a document, rewriting all backlinks and renaming its file.
    pub fn rename_doc(&mut self, id: Uuid, new_title: &str) -> Result<()> {
        let mut doc = self
            .get(id)
            .cloned()
            .ok_or_else(|| QuazarError::NotFound(format!("document {id}")))?;
        let trimmed = new_title.trim();
        doc.title = if trimmed.is_empty() {
            doc.doc_type.default_title().to_string()
        } else {
            trimmed.to_string()
        };
        self.upsert_doc(doc)
    }

    /// Update `last_opened_at` to now (does not change `updated_at`), write the
    /// document and update the index.
    pub fn touch_opened(&mut self, id: Uuid) -> Result<()> {
        let pos = self
            .docs
            .iter()
            .position(|d| d.id == id)
            .ok_or_else(|| QuazarError::NotFound(format!("document {id}")))?;
        let mut doc = self.docs[pos].clone();
        doc.last_opened_at = Some(Utc::now());
        let path = self
            .files
            .get(&doc.id)
            .cloned()
            .unwrap_or_else(|| self.docs_dir().join(doc_file_name(&doc.title, doc.id)));
        let md = to_markdown(&doc)?;
        atomic_write(&path, md.as_bytes())?;
        self.files.insert(doc.id, path);
        self.docs[pos] = doc.clone();
        self.index_upsert_doc(&doc);
        Ok(())
    }

    /// Move a document to the trash. Attachments stay in `attachments/` until
    /// the trash is emptied or the document is restored.
    pub fn delete_doc(&mut self, id: Uuid) -> Result<()> {
        let pos = self
            .docs
            .iter()
            .position(|d| d.id == id)
            .ok_or_else(|| QuazarError::NotFound(format!("document {id}")))?;
        let doc = self.docs[pos].clone();
        let now = Utc::now();
        let trash_dir = self.trash_dir();
        fs::create_dir_all(&trash_dir)?;

        let base_id = format!("{}-{}", now.timestamp_millis(), short_id(doc.id));
        let mut trash_id = base_id.clone();
        let mut suffix = 1u32;
        while trash_dir.join(&trash_id).exists() {
            trash_id = format!("{base_id}-{suffix}");
            suffix += 1;
        }
        let entry_dir = trash_dir.join(&trash_id);
        fs::create_dir_all(&entry_dir)?;

        let source = self
            .files
            .get(&doc.id)
            .cloned()
            .unwrap_or_else(|| self.docs_dir().join(doc_file_name(&doc.title, doc.id)));
        let file_name = source
            .file_name()
            .map(|n| n.to_os_string())
            .unwrap_or_else(|| std::ffi::OsString::from(doc_file_name(&doc.title, doc.id)));
        let dest = entry_dir.join(file_name);
        let moved = if source.exists() {
            fs::rename(&source, &dest)?;
            true
        } else {
            let md = to_markdown(&doc)?;
            atomic_write(&dest, md.as_bytes())?;
            false
        };

        let item = TrashItem {
            trash_id: trash_id.clone(),
            doc_id: doc.id,
            title: doc.title.clone(),
            doc_type: doc.doc_type,
            deleted_at: now,
        };
        let toml_text = match toml::to_string_pretty(&item) {
            Ok(text) => text,
            Err(err) => {
                if moved {
                    let _ = fs::rename(&dest, &source);
                }
                let _ = fs::remove_dir_all(&entry_dir);
                return Err(err.into());
            }
        };
        if let Err(err) = atomic_write(&entry_dir.join("trash.toml"), toml_text.as_bytes()) {
            if moved {
                let _ = fs::rename(&dest, &source);
            }
            let _ = fs::remove_dir_all(&entry_dir);
            return Err(err);
        }

        self.docs.remove(pos);
        self.files.remove(&doc.id);
        self.index_delete_doc(doc.id);
        Ok(())
    }

    fn validate_trash_id(trash_id: &str) -> Result<()> {
        let valid = !trash_id.is_empty()
            && trash_id != "."
            && trash_id != ".."
            && !trash_id.contains('/')
            && !trash_id.contains('\\')
            && !trash_id.contains("..")
            && !trash_id.contains('\0');
        if !valid {
            return Err(QuazarError::InvalidInput(format!(
                "invalid trash id: {trash_id:?}"
            )));
        }
        Ok(())
    }

    /// List trash entries, newest deletion first.
    pub fn list_trash(&self) -> Result<Vec<TrashItem>> {
        let trash_dir = self.trash_dir();
        let entries = match fs::read_dir(&trash_dir) {
            Ok(entries) => entries,
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(err) => return Err(err.into()),
        };
        let mut items = Vec::new();
        for entry in entries.flatten() {
            let dir = entry.path();
            if !dir.is_dir() {
                continue;
            }
            let Ok(text) = fs::read_to_string(dir.join("trash.toml")) else {
                continue;
            };
            let Ok(item) = toml::from_str::<TrashItem>(&text) else {
                continue;
            };
            items.push(item);
        }
        items.sort_by(|a, b| {
            b.deleted_at
                .cmp(&a.deleted_at)
                .then_with(|| a.trash_id.cmp(&b.trash_id))
        });
        Ok(items)
    }

    /// Restore a trashed document back into `docs/`. Returns its id.
    pub fn restore_trash(&mut self, trash_id: &str) -> Result<Uuid> {
        Self::validate_trash_id(trash_id)?;
        let entry_dir = self.trash_dir().join(trash_id);
        if !entry_dir.is_dir() {
            return Err(QuazarError::NotFound(format!("trash item {trash_id}")));
        }
        let item_text = fs::read_to_string(entry_dir.join("trash.toml")).map_err(|_| {
            QuazarError::Corrupt(format!("trash item {trash_id} has no trash.toml"))
        })?;
        let item: TrashItem = toml::from_str(&item_text)?;

        let mut doc_path: Option<PathBuf> = None;
        for entry in fs::read_dir(&entry_dir)?.flatten() {
            let path = entry.path();
            if path.is_file() && path.extension().and_then(|e| e.to_str()) == Some("md") {
                doc_path = Some(path);
                break;
            }
        }
        let doc_path = doc_path.ok_or_else(|| {
            QuazarError::Corrupt(format!("trash item {trash_id} has no markdown file"))
        })?;
        let content = fs::read_to_string(&doc_path)?;
        let mut doc = from_markdown(&content)?;
        if doc.title.trim().is_empty() {
            doc.title = item.title.clone();
        }
        if self.files.contains_key(&doc.id) || self.docs.iter().any(|d| d.id == doc.id) {
            return Err(QuazarError::AlreadyExists(format!(
                "document {} already exists",
                doc.id
            )));
        }
        let dest = self.unique_doc_path(&doc.title, doc.id, None);
        let md = to_markdown(&doc)?;
        atomic_write(&dest, md.as_bytes())?;
        self.files.insert(doc.id, dest);
        self.docs.push(doc.clone());
        self.index_upsert_doc(&doc);
        let _ = fs::remove_dir_all(&entry_dir);
        Ok(doc.id)
    }

    /// Permanently delete everything in the trash and remove attachments of
    /// trashed documents. Attachments are document-scoped
    /// (`attachments/<doc-uuid>/`), so a trashed document's attachment
    /// directory is removed entirely once the document is no longer live;
    /// same-named files belonging to other documents are untouched. Returns
    /// the number of trash entries removed.
    pub fn empty_trash(&mut self) -> Result<usize> {
        let trash_dir = self.trash_dir();
        let entries = match fs::read_dir(&trash_dir) {
            Ok(entries) => entries,
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(0),
            Err(err) => return Err(err.into()),
        };
        let mut removed = 0usize;
        let mut trashed_doc_ids = Vec::new();
        for entry in entries.flatten() {
            let dir = entry.path();
            if !dir.is_dir() {
                // Remove stray files too.
                if fs::remove_file(&dir).is_ok() {
                    removed += 1;
                }
                continue;
            }
            if let Ok(text) = fs::read_to_string(dir.join("trash.toml")) {
                if let Ok(item) = toml::from_str::<TrashItem>(&text) {
                    trashed_doc_ids.push(item.doc_id);
                }
            }
            fs::remove_dir_all(&dir)?;
            removed += 1;
        }

        for doc_id in trashed_doc_ids {
            if self.docs.iter().any(|d| d.id == doc_id) {
                continue;
            }
            let att_dir = self.attachments_dir().join(doc_id.to_string());
            if att_dir.is_dir() {
                let _ = fs::remove_dir_all(&att_dir);
            }
        }
        Ok(removed)
    }
}
