# Changelog

All notable changes to QUAZAR are documented here. The format follows [Keep a Changelog](https://keepachangelog.com/) and the project uses [Semantic Versioning](https://semver.org/).

## [0.1.0] — 2026-12-27

First complete local release: an immersive 3D personal knowledge universe for Linux, written in Rust, fully offline.

### Added — core (`quazar-core`)

- File-first Markdown vault format: `.md` + YAML frontmatter, atomic writes (temp + `fsync` + rename), rebuildable SQLite + FTS5 index.
- Document model with 11 types (note, journal, diary, event, task, plan, project, mission, knowledge, list, attachment document) and structured metadata for tasks, events, projects and missions.
- `[[Wikilinks]]` with aliases, code-block awareness, backlinks, unresolved links, ghost-document creation, and automatic link rewriting when titles change.
- Full-text search (FTS5 prefix matching, Unicode normalization, filter by type, title boost, fallback scan) over the current universe.
- Tasks: statuses, priorities, deadlines, scheduled dates, Markdown checklist subtasks, daily/weekly/monthly/yearly recurrence with interval and `until`, catch-up rollover, reminders, project progress, completion with recurrence.
- Calendar: event occurrences between dates, recurring event expansion, all-day events, lazy daily journal/plan documents, documents/tasks/events for a date.
- Constellations, per-document attachments with strict allowlist + size limits + symlink/traversal rejection, trash/restore/empty, zip backup and safe restore, Markdown import/export, 36-document demo generator.
- XDG paths, TOML configuration, Argon2id interface-lock password hashing and verification, no network code.
- 116 automated tests (unit + integration), each verified under `TZ=UTC`, `Europe/Berlin`, `America/New_York`, `Asia/Tokyo` and `Pacific/Honolulu`; Clippy clean.
- Hardened after independent review: anchored month-end/leap-day task recurrence, local wall-clock DST-aware recurrence for timed tasks/events, recurring-event reminders per occurrence, punctuation-safe FTS queries, type filters before SQL limits, control-character rejection in Markdown link/image sanitization, attachment-preserving export/import with replacement export, doc-scoped attachment cleanup, duplicate-ID quarantine, and pre-validated/transactional restore with 200k-entry / 4 GiB caps.

### Added — app (`quazar`)

- Custom `wgpu` 24 renderer inside `eframe` 0.31 / egui 0.31: HDR offscreen scene, depth-tested Sculta meshes, additive stars and link lines, 4-level bloom pyramid, ACES tone mapping, vignette, grain, dynamic internal resolution (0.67–1.0) with 60 FPS target at 1440×900 on Intel HD 6000.
- Gargantua-style black hole shader: analytic gravitational lensing, pure-black shadow, photon ring, turbulent Doppler-beamed accretion disk, lensed arcs, four palettes and procedural background sky whose density grows with the knowledge base.
- Free-flight orbit camera with inertia, orbit/pan/zoom/WASD/QE, Shift boost, smooth flights, exact return-to-previous-pose when closing documents, and picking helpers.
- Scene from real core data: deterministic clusters by document type, constellation groups with Sculta beacons and labels, project planets with member systems, Temporal Space date band hidden until Calendar is first opened, event comets, and gravitational link lines with selection highlighting.
- Living effects: new-star birth rings, supernovae on project completion, deadline pulses, optional idle dimming (30 days default), new-year event, portal flash on universe switch, and a Reduce motion mode.
- On-demand egui interface (no permanent panels): 11-item radial menu around the black hole, floating translucent document editor with Markdown source + rendered preview (wikilinks, interactive checklists, tables, code, attachment images), metadata panels for every document type, attachments via button or drag-and-drop, backlinks.
- Search palette with camera fly-to and link highlighting; Calendar + Day windows; Missions, Planetary Systems, Universes and Settings overlays; Trash, backup, import/export, rebuild index; constellation management.
- Cinematic lock screen with Argon2 password, slow lock orbit, “Access denied” shake/red pulse, unlock camera return; triggers on launch, `Ctrl+L`, and configurable idle timeout.
- Original offline audio: two 60-second seamless ambient loops (Gargantua, Event Horizon) and ten sound effects embedded in the binary, volume/mute settings, graceful fallback without an audio device.
- Sculta 0.4.7 models (terran planet, ringed planet, comet, beacon, portal station, emblem) with `.sculta` sources, GLB exports and previews; original black-hole icon in 512/256/128 PNG + SVG; reproducible generation scripts; `--demo`, `--scenario`, `--screenshot` development flags.
- Automatic daily backups at startup when the newest snapshot is older than 24 hours, with 7 newest daily + up to 4 older weekly keepers and safe pruning; manual backups in Settings and Universes; Toggle “Daily automatic backups”.
- 76 app tests (pure layout/date/backup-rotation/format/editor/calendar/settings helpers, image decoding, failure paths), Clippy `-D warnings` clean; 192 workspace tests total; release binary at 60 FPS / scale 1.00 at 1440×900 on the target Intel HD 6000.
- Hardened after independent UI review: UTF-8-safe hex colors, inclusive all-day event semantics (single-day allowed), stale metadata clearing on document type change, AST-offset checklist toggling, lock/Day/type-change/deletion flows aborting on save failures instead of losing drafts, atomic password-setting rollback on save error, persisted idle-lock timeout, JPEG/GIF/WebP previews, sensitive UI field cleanup, and F3 persistence.
- 16 release screenshots in `docs/screenshots/` (first launch, home, radial menu, editor source/preview/task metadata, search, calendar, day, missions, projects, universes, settings, security, shortcuts, lock screen).
- Local documentation (English): README, architecture, data format, shortcuts, plan/questionnaire, API reference, third-party notices, changelog.

### Security

- Offline by construction: no HTTP client, no listening sockets, no telemetry, no auto-update.
- Markdown raw HTML escaped, remote resources never loaded, link scheme allowlist; attachments restricted by extension allowlist and magic-byte checks.
- Password stored only as Argon2id PHC hash; logs omit document content and titles. The app lock does not encrypt vault files on disk (documented).
