# QUAZAR — Data Format

QUAZAR is **file-first**: every document is a Markdown file with YAML frontmatter. SQLite is only a rebuildable search/metadata index. If `index.sqlite` is deleted, QUAZAR rebuilds it from `docs/*.md` on the next open.

## Locations (XDG)

| Path | Contents |
|---|---|
| `~/.config/quazar/config.toml` | Global application settings and optional Argon2 password hash |
| `~/.local/share/quazar/vaults/<universe-dir>/` | One independent universe (vault) |
| `~/.local/state/quazar/quazar.log` | Rolling technical log (no document titles, bodies or URLs) |
| `~/.local/state/quazar/ui_state.json` | Small UI-only state: 2D camera `[center.x, center.y, zoom]`, first-use hint flag, last seen year |
| `~/.cache/quazar/` | Reserved for caches |

The default vault root can be changed with `vault_root` in `config.toml`. The project source in `~/QUAZAR` is never mixed with personal data.

## Universe layout

```text
<universe-dir>/
  universe.toml                 # id, name, created_at, format_version, palette, temporal_visible, constellations
  docs/<slug>-<shortid>.md      # one Markdown document per file
  attachments/<doc-uuid>/<sha256-prefix-12>-<sanitized-name>
  .trash/<trash-id>/<doc-file> + trash.toml
  backups/quazar-backup-YYYYMMDD-HHMMSS.zip
  index.sqlite                  # rebuildable SQLite + FTS5 index
```

Every universe has its own documents, attachments, search index, trash, backups and palette. Switching universes in the app closes the current index and opens the other vault folder without restarting.

## Markdown document format

```markdown
---
id: 550e8400-e29b-41d4-a716-446655440000
doc_type: task
title: Ship the first release
tags:
- quazar
- release
created_at: 2026-12-26T10:00:00Z
updated_at: 2026-12-26T10:05:00Z
last_opened_at: 2026-12-26T10:06:00Z
project_id: 0b0e7a1c-2d3f-4a5b-8c9d-1234567890ab
constellation_id: null
daily_date: null
task:
  status: in_progress
  priority: high
  due: 2026-12-28T17:00:00Z
  scheduled_date: 2026-12-27
  recurrence:
    freq: weekly
    interval: 1
    until: null
  reminders:
  - at: 2026-12-28T16:30:00Z
    message: Deadline soon
    fired: false
  completed_at: null
attachments: []
pinned: false
---

## Notes

Body text in Markdown. Links to other documents use [[Wikilinks]].
```

* `doc_type` is one of: `note`, `journal`, `diary`, `event`, `task`, `plan`, `project`, `mission`, `knowledge`, `list`, `attachment_doc`. On read, `type` is accepted as an alias and missing fields receive defaults; unknown fields are ignored.
* `id` is a UUID; timestamps are RFC3339 UTC; calendar dates are `YYYY-MM-DD`. The app displays local time in International English (`26 Dec 2026`, 24-hour).
* Optional sections are omitted when empty. A plain `.md` file without frontmatter is imported as a `note` titled by its first H1 or filename.
* Editing a title from the app rewrites matching `[[Old title]]` targets in all documents (aliases, inline code and fenced code blocks are preserved) and renames the file.
* Structured data lives in frontmatter: `task`, `event`, `project`, `mission`. The Markdown body stays human-readable. Mission stages are stored as `mission.stages` (title + done). Subtasks are Markdown checklist items (`- [ ]` / `- [x]`) inside the task body.
* All-day events store `all_day: true` and UTC-midnight timestamps for the calendar dates; the end date is inclusive (start date == end date is a single-day event). Timed event recurrences and task recurrences support daily/weekly/monthly/yearly with interval and inclusive `until`, computed in local wall-clock time so occurrences keep their local time across DST changes.
* Recurring tasks persist optional anchors in frontmatter (`due_anchor`, `scheduled_anchor`) so month-end and leap-day series do not drift (Jan 31 → Feb 28 → Mar 31 → Apr 30; Feb 29 returns in the next leap year). Recurring events keep per-occurrence reminder offsets (`reminder_offsets`); these fields are optional and omitted when unused.

## Links and attachments

* Document links: `[[Title]]` or `[[Title|alias]]`. They resolve to a document by exact title, then case-insensitive title. Unresolved links can create a new note ("ghost document") from the UI. Embeds (`![[file.png]]`) and targets matching the document's own attachment file names are not treated as document links.
* Attachments are copied into `attachments/<doc-uuid>/<first 12 hex of sha256>-<sanitized original name>`. The original filename, SHA-256, size and MIME type are stored in the document's `attachments` list.
* Attachments are restricted by an allowlist: `png`, `jpg`, `jpeg`, `webp`, `gif`, `pdf`, `txt`, `md`, `csv`, `json`. SVG, HTML, scripts, executables (including ELF magic bytes), symlinks, path traversal and files larger than 25 MB are rejected. At most 20 attachments per document.
* Markdown preview sanitizes rendering: raw HTML is never executed, external images are not fetched, and link schemes are limited to `http`, `https`, `mailto`, `quazar` (internal), fragments and safe relative paths.

## Backups & recovery

* `backups/quazar-backup-YYYYMMDD-HHMMSS.zip` contains `universe.toml`, `docs/**` and `attachments/**` (not the index, trash or backups). Archives are written to a temporary file and renamed. On startup QUAZAR creates one automatically if the newest backup is older than 24 hours, and keeps the newest 7 daily snapshots plus the newest snapshot of each of up to 4 older ISO weeks (older files are pruned). “Daily automatic backups” can be disabled in Settings → Data.
* Restore extracts into a new empty directory, rejecting absolute paths, `..`, backslashes, NUL bytes and symlink entries; only `universe.toml`, `docs/**` and `attachments/**` are extracted.
* On open, QUAZAR rebuilds the SQLite index from Markdown files; a corrupt index file is deleted and recreated automatically. Unparsable Markdown files are skipped (never deleted).
* Writes are atomic: temp file in the same directory → write → `sync_all` → rename.

## Trash

Deleting a document moves its Markdown file into `.trash/<timestamp>-<shortid>/` with a `trash.toml` entry. Attachments remain in place and are removed when the trash is emptied, unless another document in the same folder still references the stored file. Trash can be restored per item or emptied manually in Settings → Data; v1 does not auto-purge trash by age, so deleted items stay restorable until you empty the trash.

## Global config (`config.toml`)

```toml
vault_root = "/home/user/.local/share/quazar/vaults"
current_universe = "550e8400-e29b-41d4-a716-446655440000"
quality = "auto"            # auto | low | medium | high
master_volume = 0.35
music_volume = 0.8
sfx_volume = 0.8
muted = false
password_hash = ""           # optional Argon2id PHC string; empty = no lock
idle_lock_minutes = 15       # 0 = off
lock_on_startup = true
star_dimming_enabled = true
star_dimming_days = 30
reduce_motion = false
show_fps = false
camera_speed = 1.0
camera_fov = 50.0
ui_scale = 1.0
backup_enabled = true
```

Passwords are stored only as an Argon2id PHC hash (`$argon2id$...`, random salt). The password locks the QUAZAR interface only; the vault files remain plain Markdown on disk. Use OS file permissions and disk encryption for at-rest protection.

## Import / export

* **Import Markdown folder**: recursively imports `.md` files, frontmatter documents or plain notes; allow-listed local images referenced inside the source folder are copied into attachments. Files whose UUID already exists are skipped with warnings.
* **Export Markdown folder**: writes `universe.toml`, `docs/*.md` and `attachments/**` in the same layout.
* **Backup archive**: automatic daily zip on startup + manual “Backup now” from Settings/Universes (or API `backup_now`). `quazar_core::restore_backup` restores an archive into a new empty directory with path-traversal/zip-bomb protection; there is no one-click restore control in the v1 UI. The Markdown folder export/import in Settings is the in-UI migration path.
