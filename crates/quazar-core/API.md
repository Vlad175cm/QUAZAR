# quazar-core API

Headless, offline core for QUAZAR. File-first: every document is a Markdown
file with YAML frontmatter (the source of truth); SQLite + FTS5
(`index.sqlite`) is a rebuildable cache. No network code, no HTTP client, no
listening sockets.

Add the crate to the app:

```toml
[dependencies]
quazar-core = { path = "../quazar-core" }
```

Everything commonly needed is re-exported at the crate root
(`quazar_core::Universe`, `quazar_core::DocType`, ...). Modules are public too
(`quazar_core::model`, `quazar_core::markdown`, `quazar_core::config`, ...).

## Quick start

```rust
use quazar_core::{AppConfig, DocType, Document, Paths, Universe};

let paths = Paths::discover();                 // XDG paths
let mut cfg = AppConfig::load(&paths);         // defaults if missing
let vault_root = cfg.vault_root.clone();       // default <data>/vaults

std::fs::create_dir_all(&vault_root)?;
let dir = vault_root.join("my-universe");
let mut u = Universe::create(&dir, "My Universe", "gargantua")?; // or Universe::open(&dir)?

// Clone-modify-upsert (the supported way to edit):
let id = u.create_doc(DocType::Note, "My first note")?;
let mut doc = u.get(id).unwrap().clone();
doc.body = "Hello [[Rust]]!".into();
u.upsert_doc(doc)?;

let hits = u.search("hello", None)?;
```

`Universe` owns a SQLite connection and loaded documents; use it from one
thread (or behind a mutex). Every mutating method persists to disk atomically
(temp file + `sync_all` + rename) and updates the index.

## Data layout

```text
<universe_dir>/
  universe.toml                         # UniverseMeta
  docs/<slug>-<shortid>.md              # YAML frontmatter + Markdown body
  attachments/<doc-uuid>/<sha12>-<sanitized-filename>
  .trash/<trash-id>/<doc-file> + trash.toml
  backups/quazar-backup-YYYYMMDD-HHMMSS.zip
  index.sqlite                          # rebuildable SQLite + FTS5
```

Global config: `<config_dir>/config.toml` (`AppConfig`).

### Document file format

`to_markdown` / `from_markdown` use:

```markdown
---
id: 550e8400-e29b-41d4-a716-446655440000
doc_type: task
title: My task
tags:
- work
created_at: 2026-12-26T10:00:00Z
updated_at: 2026-12-26T10:00:00Z
task:
  status: todo
  priority: high
  due: 2026-12-28T09:00:00Z
  ...
---
Body starts here (Markdown, no frontmatter).
```

* `doc_type` is the snake_case type name. On read, `type` is accepted as an
  alias, missing fields get defaults, unknown fields are ignored, and `tags`
  may be a YAML list or a comma/space-separated string.
* `id` is serialized as a UUID string. Dates/times are RFC3339 UTC
  (`DateTime<Utc>`); calendar dates are `YYYY-MM-DD` (`NaiveDate`).
* Optional fields (`last_opened_at`, `project_id`, `mission_id`,
  `constellation_id`, `daily_date`, `task`, `event`, `project`, `mission`,
  `color`) are omitted when `None`; empty vectors are omitted (except `tags`,
  which is always written).
* Files without frontmatter parse as `DocType::Note`: generated UUID, title
  from the first `# H1` (or fallback / `"Untitled note"`), whole text as body.
  Malformed YAML or an unknown `doc_type` is an error.

## Model (`quazar_core::model`)

All types are `serde` `snake_case`, `Debug`, `Clone`, `PartialEq`.

### Enums

| Type | Variants (snake_case strings) |
| --- | --- |
| `DocType` | `Note`, `Journal`, `Diary`, `Event`, `Task`, `Plan`, `Project`, `Mission`, `Knowledge`, `List`, `AttachmentDoc` (`"attachment_doc"`) |
| `TaskStatus` | `Todo`, `InProgress`, `Done`, `Cancelled` |
| `Priority` | `None`, `Low`, `Medium`, `High`, `Urgent` — ordered low → high |
| `ProjectStatus` | `Active`, `Completed` |
| `RecurrenceFreq` | `Daily`, `Weekly`, `Monthly`, `Yearly` |
| `DailyKind` | `Journal`, `Plan` |

* `DocType::ALL: [DocType; 11]`
* `DocType::{as_str, label, default_title}`, `Display`, `FromStr` (`snake_case`)
* `DocType::label()` → `"Note"`, `"Journal"`, `"Diary"`, `"Event"`, `"Task"`,
  `"Plan"`, `"Project"`, `"Mission"`, `"Knowledge"`, `"List"`, `"Attachment"`
* `DocType::default_title()` → `"Untitled note"`, `"Untitled task"`, ...
* `TaskStatus::{as_str, is_open}`, `Display`, `FromStr`
* `Priority::{as_str, label}`, `Display`, `FromStr`
* `RecurrenceFreq::as_str`, `ProjectStatus::as_str`
* `DailyKind::doc_type()` and `label()`

### Structs

```rust
pub struct Recurrence { pub freq: RecurrenceFreq, pub interval: u32, pub until: Option<NaiveDate> }
impl Recurrence { pub fn new(freq, interval, until) -> Self; pub fn step(&self) -> u32 /* >= 1 */ }

pub struct Reminder { pub at: DateTime<Utc>, pub message: Option<String>, pub fired: bool }

pub struct TaskData {
    pub status: TaskStatus, pub priority: Priority,
    pub due: Option<DateTime<Utc>>, pub scheduled_date: Option<NaiveDate>,
    pub parent_id: Option<Uuid>, pub recurrence: Option<Recurrence>,
    pub reminders: Vec<Reminder>, pub completed_at: Option<DateTime<Utc>>,
}

pub struct EventData {
    pub start: DateTime<Utc>, pub end: DateTime<Utc>, pub all_day: bool,
    pub location: Option<String>, pub reminders: Vec<Reminder>,
    pub recurrence: Option<Recurrence>,
} // Default: next full UTC hour, +1h

pub struct ProjectData { pub status: ProjectStatus, pub completed_at: Option<DateTime<Utc>> }
pub struct MissionStage { pub title: String, pub done: bool }
pub struct MissionData { pub stages: Vec<MissionStage>, pub completed_at: Option<DateTime<Utc>> }
impl MissionData { pub fn progress(&self) -> f32; pub fn progress_counts(&self) -> (u32, u32) }
// progress = done / total, 0.0 when there are no stages

pub struct AttachmentRef {
    pub filename: String,    // original user file name
    pub stored_name: String, // "<sha256[..12]>-<sanitized-original>"
    pub sha256: String,      // lowercase hex
    pub size: u64,
    pub mime: Option<String>,
}
pub struct Constellation { pub id: Uuid, pub name: String, pub color: String }
pub struct UniverseMeta {
    pub id: Uuid, pub name: String, pub created_at: DateTime<Utc>,
    pub format_version: u32 /* 1 */, pub palette: String /* "gargantua" */,
    pub temporal_visible: bool /* false */, pub constellations: Vec<Constellation>,
}
```

`Document`:

```rust
pub struct Document {
    pub id: Uuid, pub doc_type: DocType, pub title: String, pub body: String,
    pub tags: Vec<String>,
    pub created_at: DateTime<Utc>, pub updated_at: DateTime<Utc>,
    pub last_opened_at: Option<DateTime<Utc>>,
    pub project_id: Option<Uuid>, pub mission_id: Option<Uuid>,
    pub constellation_id: Option<Uuid>, pub daily_date: Option<NaiveDate>,
    pub task: Option<TaskData>, pub event: Option<EventData>,
    pub project: Option<ProjectData>, pub mission: Option<MissionData>,
    pub attachments: Vec<AttachmentRef>,
    pub pinned: bool, pub color: Option<String>,
}
impl Document {
    pub fn new(doc_type: DocType, title: &str) -> Self;
    pub fn is_task(&self) -> bool;
}
```

`Document::new` trims the title (empty → `doc_type.default_title()`), sets
`created_at`/`updated_at` to now, empty body/tags, and initializes `task`,
`event`, `project` or `mission` with defaults for those document types.

Result/report types:

```rust
pub struct UniverseSummary { pub id: Uuid, pub name: String, pub dir: PathBuf, pub doc_count: usize, pub palette: String }
pub struct TrashItem { pub trash_id: String, pub doc_id: Uuid, pub title: String, pub doc_type: DocType, pub deleted_at: DateTime<Utc> }
pub struct EventOccurrence { pub doc_id: Uuid, pub title: String, pub start: DateTime<Utc>, pub end: DateTime<Utc>, pub all_day: bool, pub location: Option<String> }
pub struct SearchHit { pub id: Uuid, pub title: String, pub doc_type: DocType, pub snippet: String, pub score: f32 }
pub enum TaskCompletion {
    Done,
    Recurred { next_due: Option<DateTime<Utc>>, next_scheduled: Option<NaiveDate> },
}
pub struct ImportReport { pub imported: usize, pub skipped: usize, pub warnings: Vec<String> }
pub struct BackupInfo { pub path: PathBuf, pub created_at: DateTime<Utc>, pub size: u64 }
```

## Markdown functions (`quazar_core::markdown`, re-exported at root)

```rust
pub fn to_markdown(doc: &Document) -> Result<String>;
pub fn from_markdown(text: &str) -> Result<Document>;
pub fn from_markdown_with_fallback(text: &str, fallback_title: Option<&str>) -> Result<Document>;
pub fn extract_wikilinks(body: &str) -> Vec<String>;
pub fn rewrite_wikilinks(body: &str, old_title: &str, new_title: &str) -> String;
pub fn plain_text(markdown: &str) -> String;
pub fn excerpt(markdown: &str, max_chars: usize) -> String;
pub fn render_markdown_preview(markdown: &str) -> String;
```

* `extract_wikilinks`: `[[Title]]` and `[[Title|alias]]`, trimmed,
  de-duplicated in first-seen order. Fenced code blocks (``` and ~~~), inline
  code spans and embeds (`![[...]]`) are ignored.
* `rewrite_wikilinks`: replaces link targets equal (case-insensitive, trimmed)
  to `old_title` with `new_title`; aliases, code blocks, inline code, embeds
  and partial matches (`[[Alphabet]]` vs `Alpha`) are preserved.
* `plain_text`: Markdown → readable plain text; raw HTML and HTML blocks are
  omitted, whitespace collapsed to single spaces, task markers become
  `[x] `/`[ ] `.
* `excerpt`: plain-text preview of at most `max_chars` characters; truncation
  appends `…` (the ellipsis counts toward the limit).
* `render_markdown_preview`: sanitized HTML for previews.
  * Raw HTML (`Html`/`InlineHtml`) is HTML-escaped, never emitted as markup.
  * Links allowed only for `http`, `https`, `mailto`, `quazar` schemes,
    `#fragments` and relative paths without `..`. Anything else renders as
    `<span class="link-disabled">text</span>`.
  * `[[Title|alias]]` → `<a href="quazar://doc/Title">alias</a>` (title
    percent-encoded); `![[file.png|alias]]` →
    `<a href="quazar://attachment/file.png">alias</a>`.
  * External/data/absolute images are replaced with their alt text inside
    `<span class="image-alt">…</span>`; only safe relative image paths produce
    `<img src="…" alt="…" loading="lazy">`.
  * Rendering covers paragraphs, headings, emphasis, strikethrough, lists,
    task checkboxes, tables, blockquotes, code blocks (language class,
    escaped), thematic rules and hard breaks.

## Universe (`quazar_core::Universe`)

Public fields: `dir: PathBuf`, `meta: UniverseMeta`, `docs: Vec<Document>`.
The SQLite connection and id→file map are private.

### Lifecycle and metadata

```rust
Universe::create(dir: &Path, name: &str, palette: &str) -> Result<Universe>
Universe::open(dir: &Path) -> Result<Universe>
Universe::list(vault_root: &Path) -> Result<Vec<UniverseSummary>>
u.save_meta(&self) -> Result<()>
```

* `create`: fails if `dir/universe.toml` exists; creates `docs/`,
  `attachments/`, `.trash/`, `backups/`, `universe.toml` and the index.
* `open`: reads `universe.toml`, loads every `docs/*.md`, rebuilds the index
  from the files. Corrupt or unopenable `index.sqlite` is deleted and
  recreated automatically. Unparsable Markdown files are skipped (not deleted);
  duplicate ids keep the first file (sorted by name).
* `list`: returns summaries for direct child directories of `vault_root` that
  contain a valid `universe.toml`, sorted by name; a missing root returns an
  empty list.
* Path helpers: `docs_dir()`, `attachments_dir()`, `trash_dir()`,
  `backups_dir()`, `index_path()`, `doc_file(id) -> Option<PathBuf>`.
* `save_meta` writes `universe.toml` atomically (call after editing `meta`
  directly).

### Document CRUD

```rust
u.create_doc(doc_type: DocType, title: &str) -> Result<Uuid>
u.upsert_doc(doc: Document) -> Result<()>
u.get(id: Uuid) -> Option<&Document>
u.get_mut(id: Uuid) -> Option<&mut Document>   // in-memory only, bypasses disk!
u.rename_doc(id: Uuid, new_title: &str) -> Result<()>
u.touch_opened(id: Uuid) -> Result<()>
```

* `create_doc`: new `Document::new` written to
  `docs/<slug>-<shortid>.md` (shortid = first 8 hex chars of the UUID).
* `upsert_doc`: if the id exists, sets `updated_at = now`; if the title
  changed, rewrites wikilinks targeting the old title in **all** documents
  (case-insensitive, aliases/code preserved, self-links included), renames the
  file to match the new slug, updates the index. If the id is new, inserts the
  document with the timestamps supplied. Normalizes empty titles to the type
  default and fills missing structured data for Task/Event/Project/Mission.
* `rename_doc` is `upsert_doc` with a new title.
* `touch_opened`: sets `last_opened_at = now`, persists the file and updates
  the index; does **not** change `updated_at`.
* `get_mut` does not persist; use clone → modify → `upsert_doc`.
* Atomic writes use a hidden temp file in the same directory, `write_all`,
  `sync_all`, then `rename`.

### Links

```rust
u.resolve_by_title(title: &str) -> Option<Uuid>   // exact match first, then case-insensitive
u.outgoing_links(id: Uuid) -> Vec<Uuid>
u.backlinks(id: Uuid) -> Vec<Uuid>
u.linked_docs(id: Uuid) -> Vec<Uuid>             // union, de-duplicated
u.unresolved_links(id: Uuid) -> Vec<String>
u.create_ghost_doc(title: &str) -> Result<Uuid>  // new Note, or existing doc id
u.link_edges(&self) -> Vec<(Uuid, Uuid)>         // (source, target) for the graph
```

* Embeds (`![[...]]`) and targets matching one of the document's own
  attachment `filename`/`stored_name` values are ignored for doc links.
* Self-links are excluded from `outgoing_links`, `backlinks` and `link_edges`.
* `backlinks` is derived by resolving each document's wikilinks to ids.
* `create_ghost_doc` returns the existing id if a document with that title
  already resolves; empty title is an error.

### Search

```rust
u.search(query: &str, filter: Option<DocType>) -> Result<Vec<SearchHit>>
```

* Empty/whitespace query: up to 50 documents (newest `updated_at` first),
  honoring `filter`, `score = 0.0`.
* Non-empty query: FTS5 (`unicode61 remove_diacritics 2`) prefix search over
  title, plain-text body and tags; terms are implicitly ANDed; FTS operators
  and punctuation in user input are neutralized. Results are re-scored so title
  matches rank above tag/body matches, then sorted by score, `updated_at`
  desc, title. Limit 100. `snippet = excerpt(body, 160)`.
* If FTS fails or the index is unavailable, falls back to a case-insensitive
  substring scan over the in-memory documents (all tokens present).
* `rebuild_index(&mut self) -> Result<()>` drops/recreates tables and inserts
  all docs in a transaction; `sync_index(&mut self) -> Result<()>` replaces all
  rows inside a transaction. Both delete and recreate a corrupt DB file.

### Trash

```rust
u.delete_doc(id: Uuid) -> Result<()>
u.list_trash() -> Result<Vec<TrashItem>>          // newest first
u.restore_trash(trash_id: &str) -> Result<Uuid>
u.empty_trash() -> Result<usize>                  // number of entries removed
```

* `delete_doc` moves the Markdown file to `.trash/<unix_ms>-<shortid>/` and
  writes `trash.toml` (`TrashItem`); removes the doc from memory/index.
  Attachments stay in `attachments/<doc-uuid>/` while trashed.
* `restore_trash` validates the trash id (single path component), parses the
  trashed Markdown, writes it back under a fresh unique `docs/` path and
  removes the trash entry. Errors if the id already exists / entry is missing.
* `empty_trash` deletes all trash directories and removes attachments of
  trashed documents that are not referenced by any remaining document.

### Tasks and reminders

```rust
u.complete_task(id: Uuid) -> Result<TaskCompletion>
u.roll_over_recurring(now: DateTime<Utc>) -> Result<usize>
u.tasks_for_date(date: NaiveDate) -> Vec<Uuid>
u.overdue_tasks(now: DateTime<Utc>) -> Vec<Uuid>
u.tasks_for_project(project_id: Uuid) -> Vec<Uuid>
u.project_progress(project_id: Uuid) -> (u32, u32)   // (done, total)
u.complete_project(id: Uuid) -> Result<()>
u.due_reminders(now: DateTime<Utc>) -> Vec<(Uuid, usize, String)>
u.mark_reminder_fired(doc_id: Uuid, idx: usize) -> Result<()>
checklist_progress(body: &str) -> (u32, u32)         // free function, [x]/[ ] items
```

* `complete_task`:
  * Non-task / missing id → error.
  * Already `Done` or `Cancelled` → status `Done`, `completed_at = now`,
    returns `Done` (no recurrence).
  * Open task without recurrence → `Done`, `completed_at = now`, returns
    `Done`.
  * Open task with recurrence: advances `due` (time-of-day preserved) and/or
    `scheduled_date` to the first occurrence strictly after `max(now, anchor)`
    (if the anchor is in the future, one step past it; if in the past, skips
    missed occurrences). Monthly/yearly use `chrono::Months` calendar addition
    with day clamping (`Jan 31 → Feb 28`). If there is no anchor, the next
    `scheduled_date` is scheduled from today. If the next date is after
    `until`, the task is marked `Done` instead. Otherwise: dates updated,
    status `Todo`, `completed_at = Some(now)`, all reminders shifted by the
    due-date delta (or scheduled-day delta) and `fired` reset to `false`;
    returns `Recurred { next_due, next_scheduled }`.
* `roll_over_recurring(now)`: advances open recurring tasks whose due/scheduled
  anchor is at or before `now` to the first occurrence after `now` (shifting
  reminders, resetting `fired`), or marks them done if the series passed
  `until`. Tasks with future anchors are untouched. Returns the count updated.
  Call at startup to catch up missed recurrences.
* `tasks_for_date`: open (`Todo`/`InProgress`) tasks with
  `scheduled_date == date` or local calendar date of `due` == `date`, sorted by
  priority desc, deadline asc (no deadline last), title.
* `overdue_tasks`: open tasks with `due < now`, earliest due first (tie:
  priority desc).
* `tasks_for_project`: all task documents whose `project_id` matches; open
  first, then priority desc, due asc, title.
* `project_progress`: `done` counts `TaskStatus::Done`; `total` counts all
  linked tasks (including open/cancelled).
* `complete_project`: sets `ProjectData { status: Completed, completed_at: Some(now) }`.
* `due_reminders`: unfired task/event reminders with `at <= now`, sorted by
  time; message falls back to the document title; returns
  `(doc_id, reminder_index, message)`.
* `mark_reminder_fired`: sets `fired = true` at `reminder_index` and persists.

### Calendar and daily documents

```rust
u.events_between(from: NaiveDate, to: NaiveDate) -> Vec<EventOccurrence>  // inclusive
u.events_on(date: NaiveDate) -> Vec<EventOccurrence>
u.ensure_daily_doc(date: NaiveDate, kind: DailyKind) -> Result<Uuid>
u.docs_on_date(date: NaiveDate) -> Vec<Uuid>
```

* `events_between` returns occurrences overlapping `from..=to`, sorted by
  start (then end, title, id). Timed events are placed by the **local**
  calendar date of start/end; all-day events use the UTC date part of their
  stored timestamps (store all-day start/end at UTC midnight of the calendar
  dates). Multi-day events appear once if they overlap the range.
* Recurrence expansion supports Daily/Weekly/Monthly/Yearly with interval and
  inclusive `until`; monthly/yearly keep the anchor day where possible
  (`Jan 31 → Feb 28 → Mar 31 → Apr 30`; leap day stays Feb 29 in leap years).
  Duration is preserved per occurrence. Expansion is capped at 400 occurrences
  per event with loop guards.
* `ensure_daily_doc`: finds an existing doc with that `doc_type` and
  `daily_date == date`, otherwise lazily creates it titled
  `"Journal — 26 Dec 2026"` / `"Plan — 26 Dec 2026"` (`%d %b %Y`, em dash) with
  `daily_date = Some(date)`. Idempotent.
* `docs_on_date`: documents with `daily_date == date`; journal/diary/plan
  documents created on that local date; tasks scheduled/due on that local date
  (any status); events occurring on that date (including recurrences).

### Constellations

```rust
u.create_constellation(name: &str, color: &str) -> Result<Uuid>
u.rename_constellation(id: Uuid, new_name: &str) -> Result<()>
u.assign_constellation(doc_id: Uuid, constellation_id: Option<Uuid>) -> Result<()>
u.delete_constellation(id: Uuid) -> Result<()>
u.docs_in_constellation(id: Uuid) -> Vec<Uuid>
```

* Names must be non-empty; empty color defaults to `#9ecbff`.
* Assign/delete persist document files and index rows without changing
  `updated_at`. `delete_constellation` removes the constellation from
  `meta.constellations`, unassigns affected documents and keeps the documents.
* Meta changes are saved to `universe.toml` immediately.

### Attachments

```rust
pub const ALLOWED_ATTACHMENT_EXTENSIONS: &[&str] =
    &["png", "jpg", "jpeg", "webp", "gif", "pdf", "txt", "md", "csv", "json"];
pub const MAX_ATTACHMENT_SIZE: u64 = 25 * 1024 * 1024;
pub const MAX_ATTACHMENTS_PER_DOC: usize = 20;

u.add_attachment(doc_id: Uuid, src: &Path) -> Result<AttachmentRef>
u.add_attachment_bytes(doc_id: Uuid, filename: &str, bytes: &[u8]) -> Result<AttachmentRef>
u.attachment_path(doc_id: Uuid, att: &AttachmentRef) -> Option<PathBuf>
u.remove_attachment(doc_id: Uuid, stored_name: &str) -> Result<()>
```

* Extension allowlist (case-insensitive). Rejects SVG/HTML/JS/executables and
  everything else outside the list, ELF magic bytes, symlink sources (for
  `add_attachment`), non-regular files, file names with `/`, `\`, `..`, NUL or
  control characters, files > 25 MB and documents already holding 20
  attachments.
* Stored at `attachments/<doc-uuid>/<sha256[..12]>-<sanitized-name>` via atomic
  write. `AttachmentRef.mime` is inferred for known extensions. Adding the
  same content with the same original filename to the same document returns
  the existing reference (dedupe).
* `attachment_path` verifies the canonical path stays inside
  `attachments/` (rejecting traversal and symlink escapes) and the file
  exists; returns the non-canonical path under the universe.
* `remove_attachment` removes the reference and deletes the stored file only
  when no document references that `stored_name` anymore; removes the empty
  per-doc attachment directory.

### Backups

```rust
u.backup_now(&self) -> Result<PathBuf>
u.list_backups(&self) -> Vec<BackupInfo>          // newest first
restore_backup(zip_path: &Path, dest_dir: &Path) -> Result<Universe>  // free fn
```

* `backup_now` writes `<dir>/backups/quazar-backup-YYYYMMDD-HHMMSS.zip`
  (UTC timestamp, temp + rename) containing `universe.toml`, `docs/**` and
  `attachments/**` only (no index, trash or backups).
* `list_backups` parses timestamps from file names (fallback: mtime), ignores
  non-matching files.
* `restore_backup` extracts into `dest_dir` (must not already contain
  `universe.toml`; errors if it does), rejecting absolute paths, `..`
  components, backslashes, NUL bytes and symlink entries; only
  `universe.toml`, `docs/**`, `attachments/**` are extracted, other entries are
  ignored. Returns `Universe::open(dest_dir)`.

### Import / export

```rust
u.import_markdown_dir(&mut self, src: &Path) -> Result<ImportReport>
u.export_markdown_dir(&self, dest: &Path) -> Result<()>
```

* Import walks `src` recursively (hidden files/dirs and symlinks skipped),
  imports `.md` files: frontmatter document or plain Note titled from frontmatter
  → first H1 → file stem. Files with an id already present or unparsable YAML
  are skipped and counted; `warnings` explains each skip. Local images/embeds
  with allow-listed extensions that resolve to regular files inside `src` are
  copied via `add_attachment_bytes`; references escaping `src` are skipped
  with a warning.
* Export writes `universe.toml`, `docs/<slug>-<shortid>.md` (wikilinks kept
  verbatim, flat safe file names) and `attachments/<doc-uuid>/...`.

### Demo data

```rust
seed_demo_universe(u: &mut Universe) -> Result<usize>
```

Seeds an **empty** universe with 36 showcase documents (all 11 `DocType`s,
constellations Programming/Personal/Ideas, projects VLSWM + QUAZAR with linked
tasks, a "Learn Rust" mission with stages, recurring tasks of all four
frequencies, reminders, events around local today, journal/plan for today,
yesterday's diary, Markdown table/checklist lists, and an attachment doc with
a generated 64×40 PNG). Dates are relative to local today. Returns the number
of documents created; returns `0` and does nothing when the universe already
contains documents.

## Config and password (`quazar_core::config`)

```rust
pub struct Paths { pub config_dir: PathBuf, pub data_dir: PathBuf, pub state_dir: PathBuf, pub cache_dir: PathBuf }
impl Paths {
    pub fn discover() -> Self;              // XDG (honours XDG_* env vars)
    pub fn from_root(root: &Path) -> Self;  // root/{config,data,state,cache}
    pub fn config_file(&self) -> PathBuf;   // config_dir/config.toml
    pub fn vault_root_default(&self) -> PathBuf; // data_dir/vaults
    pub fn ensure_dirs(&self) -> Result<()>;
}
```

`Paths::discover()` yields `~/.config/quazar`, `~/.local/share/quazar`,
`~/.local/state/quazar`, `~/.cache/quazar`. In tests use `Paths::from_root` or
`tempfile` so the real user config/vault is never touched.

```rust
pub enum QualityPreset { Auto, Low, Medium, High }   // Default: Auto, snake_case

pub struct AppConfig {
    pub vault_root: PathBuf,
    pub current_universe: Option<Uuid>,
    pub quality: QualityPreset,           // Auto
    pub master_volume: f32,               // 0.35
    pub music_volume: f32,                // 0.8
    pub sfx_volume: f32,                  // 0.8
    pub muted: bool,                      // false
    pub password_hash: Option<String>,
    pub idle_lock_minutes: u32,           // 15 (0 = off)
    pub star_dimming_enabled: bool,       // true
    pub star_dimming_days: u32,           // 30
    pub reduce_motion: bool,              // false
    pub show_fps: bool,                   // false
    pub camera_speed: f32,                // 1.0
    pub camera_fov: f32,                  // 50.0
    pub ui_scale: f32,                    // 1.0
    pub backup_enabled: bool,             // true
    pub lock_on_startup: bool,            // true
}
impl AppConfig {
    pub fn default_for(paths: &Paths) -> Self;   // vault_root = paths.vault_root_default()
    pub fn load(paths: &Paths) -> Self;          // missing/invalid file -> defaults; does not write
    pub fn save(&self, paths: &Paths) -> Result<()>;
    pub fn set_password(&mut self, pw: &str) -> Result<()>; // Argon2id PHC; rejects empty/whitespace
    pub fn verify_password(&self, pw: &str) -> bool;        // false if unset or malformed
    pub fn clear_password(&mut self);
    pub fn has_password(&self) -> bool;
}
```

* TOML with `#[serde(default)]`: missing fields use defaults, unknown fields
  are ignored. `load` falls back to defaults on parse errors and fills an
  empty `vault_root` with the default vault root.
* Passwords are stored only as an Argon2id PHC string (`$argon2id$...`, random
  salt, default params). Plaintext passwords and hashes are never logged.
  Empty or whitespace-only passwords are rejected by `set_password`.
* `idle_lock_minutes == 0` means idle locking is off (UI concern).

## Errors and misc

```rust
pub type Result<T> = std::result::Result<T, QuazarError>;
pub enum QuazarError {
    Io, Yaml, TomlSer, TomlDe, Json, Sqlite, Zip,
    NotFound(String), AlreadyExists(String), InvalidInput(String),
    Attachment(String), Password(String), Backup(String), InvalidPath(PathBuf), Corrupt(String),
}
pub fn slugify(title: &str) -> String; // ASCII lowercase, Cyrillic transliteration, <= 60 chars, fallback "doc"
```

All user-facing error strings are English. `QuazarError` implements
`std::error::Error` via `thiserror`.

## Semantics worth knowing for the UI

* **Source of truth** is always `docs/*.md`. The SQLite DB can be deleted at
  any time; `Universe::open` rebuilds it and logs nothing.
* **Local vs UTC**: timestamps are stored UTC. Date-grid functions
  (`tasks_for_date`, `events_on`/`events_between` for timed events,
  `docs_on_date`, daily docs, demo) use the system local timezone via
  `chrono::Local`. All-day events use the UTC date part of their UTC-midnight
  timestamps. Compute calendar dates with `chrono::Local::now().date_naive()`.
* **Recurring tasks** store `completed_at = Some(now)` even when reopened as
  `Todo` on recurrence, per the core spec; `status` decides whether a task is
  open.
* **Wikilink rewrites** on rename also update links in the renamed document
  itself and mark rewritten documents with a new `updated_at`.
* **Attachments** are per-document (`attachments/<doc-uuid>/`); reuse
  `attachment_path` to open them in the preview. Relative Markdown image paths
  in `render_markdown_preview` emit `<img>` tags; the UI is responsible for
  resolving them to attachment paths or blocking them as appropriate.
* `Universe::open` orders documents by file name; creation order is preserved
  only within a session. Sort by `updated_at`/title in UI lists as needed.
