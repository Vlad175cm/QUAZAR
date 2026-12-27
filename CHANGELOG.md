# Changelog

All notable changes to QUAZAR are documented here. The format follows [Keep a Changelog](https://keepachangelog.com/) and the project uses [Semantic Versioning](https://semver.org/).

## [0.3.0] — 2026-12-27 — Crisp fonts, title fix, HUD & hotkeys

### Fixed

- **New-project title no longer snaps back to “Untitled project”.** Root cause: after autosave, the editor wrote the core-normalized default title back into the still-focused, emptied title field 0.5 s after the last Backspace. Now an empty title stays empty while the field is focused (the vault still stores the default title in the meantime); leaving the field or closing with it empty settles the field/draft to `DocType::default_title()` and saves it. Typing after an empty autosave starts from an empty field and saves the custom title normally.
- **New documents auto-focus and select the title.** Newly created documents open with the title field focused and its default title fully selected, so the first typed character replaces “Untitled project”: New Note submenu (Note/Journal/Plan/Task/Event/Diary/Knowledge/List), Projects → New Project, Missions → New Mission, Day → + Event, Open journal/plan for a newly created daily doc, and a wikilink that creates a new ghost doc. Existing documents — including wikilink targets that already exist — open normally without title autofocus.
- **Real text selection in every field.** `TextEdit` now supports `Ctrl+A` select-all, `Shift`+arrows/Home/End selection extension, typing/Backspace/Delete replacing the selection, click-to-place-caret clearing the selection, Unicode-safe ranges, and a pixel selection highlight (masked fields included).
- **Radial “New Note” caption overflow.** The two-line label no longer spills below the octagon border; icon + 1–2 line label are centered and padded inside every radial button, with auto-fitting labels.
- **Markdown preview wrapping** after the font change (list items, tables, headings and inline runs wrap cleanly without stray gaps).
- **Inline markup inside tight list items** (wikilinks, emphasis, strikethrough, images) is now parsed as inline runs instead of being split into plain paragraphs, so links in lists stay on one line and keep their gold styling.

### Changed

- **All UI text now uses JetBrainsMono Nerd Font Mono Regular/Bold** (embedded, SIL OFL 1.1; Press Start 2P, Silkscreen and Pixelify Sans removed) rendered by a new **1-bit pixel text renderer**: `fontdue` rasterizes glyphs at integer pixel sizes, coverage is thresholded to strictly on/off pixels and packed into nearest-filtered atlases. Text is dramatically crisper than the previous anti-aliased TTF rendering at 720×450.
- **`Alt+H` toggles the whole HUD** (logo, QUAZAR title/subtitle, clock/date, key hints, planet emblem) for distraction-free space views; windows, radial menu, tooltips, toasts and F3 diagnostics remain. The state is runtime-only and not persisted.
- **`Ctrl+H` is now an alias of `F1`**: both toggle the Hotkeys/Controls panel from anywhere except the lock screen (the panel lists the new `Alt+H` / `Ctrl+H` keys and updated editor behavior).
- **Settings → About** reduced to four minimal lines: name, `Version 0.3.0 — Pixel Edition`, `Rust + macroquad · 2D pixel renderer`, `Fully offline · local data only` — no paragraphs, paths, credits or shortcut lists.
- Workspace version bumped to **0.3.0**; final screenshots refreshed in `docs/screenshots/` (including a new About tab screenshot).

### Verified

- Unit tests for TextEdit selection and title settling/autosave/typing/blur/close (including regression tests that fail on 0.2.0), key handling for `Alt+H` / `Ctrl+H`, font atlas rendering and 1-bit glyph output, radial button layout fit, minimal About content, tight-list inline Markdown; **221 workspace tests** (116 core + 105 pixel client), `cargo fmt --check` and Clippy `-D warnings` clean, release build 0.3.0.
- Real-input e2e (ydotool uinput + XWarpPointer + screenshots): new project title focused with full selection → typing replaces it; clearing the title and waiting 1.3 s keeps the field empty while autosave writes the default; Esc with an empty title saves “Untitled project”; `Alt+H` hides/restores the HUD (hints and planet emblem included), `Ctrl+H` opens/closes the Hotkeys panel, and neither chord inserts `h` in a focused title; Settings → About verified by real click; 19 gallery screenshots recaptured from the release build.

## [0.2.0] — 2026-12-27 — Pixel Edition

Complete visual and rendering redesign: the 3D/eframe/egui/wgpu client and all Sculta models were removed; the reviewed `quazar-core` vault engine is kept unchanged and a new 2D pixel client is built on macroquad 0.4.16 with a custom pixel UI toolkit.

### Added — Pixel Edition (`quazar-app`)

- **Logical 720×450 pixel canvas**, integer nearest-neighbour ×2 scaling to 1440×900 (letterboxed integer scale at other sizes), pixel-perfect window→logical mouse mapping.
- **Pixel art direction** inspired by concept art supplied by the author and the pixel-UI traditions of Stardew Valley and Dead Cells: deep-indigo/violet/orange palette, ornate pixel window frames with corner ornaments, octagonal radial buttons, pixel key-cap hints, original pixel black hole, planets, comets, asteroids, nebula clouds, 43 pixel icons and a new pixel QUAZAR app icon (512/256/128).
- **New pixel fonts**: Press Start 2P, Silkscreen and Pixelify Sans (all SIL OFL 1.1, bundled with license texts).
- **Living 2D cosmos**: deterministic parallax layers (twinkling stars, nebulae, asteroids), pan with WASD/arrows/drag, quantized wheel zoom anchored at cursor, Home fly-back, smooth flights to stars/planets/dates and return-to-previous-pose on close.
- **First launch = only the pixel singularity** with the “Click the singularity” hint; light HUD (logo + QUAZAR + tagline, clock/date, pixel key hints, planet emblem) appears after the first interaction.
- **8-button radial menu around the black hole** (New Note, Calendar, Tasks, Search, Universes, Missions, Projects, Settings) with octagonal pixel buttons, hover feedback and a New Note submenu (Note, Journal, Plan, Task, Event, Diary, Knowledge, List).
- **All knowledge features reimplemented in pixel UI**: HUD, pixel task-grouped Tasks window, Markdown editor (Source + rendered Preview with headings, lists, clickable checkboxes, tables, code, quotes, wikilinks, attachment thumbnails; Details tab for metadata of all 11 document types, tags, project/constellation, attachments, backlinks, task/event recurrence & reminders, project completion, mission stages), FTS5 Search palette with camera flight, Calendar + Day planner with lazy daily Journal/Plan, Missions, Planetary Systems, Universes (create/switch/demo/backup + portal flash), Help, six-tab Settings (General/Audio/Security/Data/Constellations/About), pixel Lock screen (Argon2, shake + red flash on error, camera return), pixel effects (star birth, supernova, deadline pulse, idle dimming, new year, portal flash), auto-backups (7 daily + 4 weekly retention) and reminders.
- **New original chiptune audio** generated by `scripts/generate_pixel_audio.py`: `ambient_singularity.wav` (cozy C-major pixel-space arpeggio loop, 37.9 s), `ambient_nebula.wav` (darker D-minor synth pulse, 42.9 s) and 13 8-bit SFX (click, hover, select, open, create, supernova, portal, unlock, deny, whoosh, pulse, error, save); master/music/SFX volume and mute; graceful no-audio fallback.
- **Robust input and shutdown**: edge-triggered click pipeline (UI acts on left press; scene clicks fire on release without drag; no egui click thresholds), pure hit-test helpers with unit tests; single-instance lock in `$XDG_RUNTIME_DIR/quazar.lock`; clean process exit on window close / Mod+Q (no leftover processes, focus returns normally); default 1440×900 window with optional `--fullscreen`/F11.
- **New reproducible asset pipeline**: `scripts/generate_pixel_assets.py` (sprites/icons/app icon), `scripts/generate_pixel_audio.py` (music/SFX), `scripts/verify_pixel_assets.py` (606 checks), `scripts/build_assets.sh`.
- **CLI/QA tools**: `--fullscreen`, `--windowed`, `--no-audio`, `--demo`, `--scenario <name>`, `--screenshot <path>`, `--screenshot-delay <secs>`, `--version`, `--help`.
- **Verified with real injected input**: clicking the singularity opens the radial menu and sets `hint_seen`; New Note → submenu → Note creates a Markdown document and opens the editor; clicking the title/body fields and typing via uinput saves real edits; preview checkbox/Ctrl+E, task quick-add, Settings tab clicks, search/Ctrl+F, F1/F3/F11, Ctrl+L lock, wrong/right password (shake/denied → unlock), window close via Mod+Q exits 0 with no leftover process, and a second instance exits without opening a window.
- **Polish from visual QA**: label auto-fit helper for buttons/octagons/tabs (no truncated labels such as NEW PROJECT, NEW MISSION, OPEN JOURNAL), 2D Day next/prev with Today/Tomorrow badges, proper body-text word spacing in source/preview, collision-free Help columns, lock-card hint wrapped inside the card, 18 final screenshots in `docs/screenshots/`.
- **Final checks**: 196 workspace tests (116 core + 80 pixel client), fmt/clippy clean, release build 0.2.0, 60 FPS reported by F3 diagnostics (frame 16.6 ms, logical 720×450, scale ×2, window 1440×900).

### Removed

- Old 3D/eframe/egui/wgpu client, WGSL shaders, GLB loader, 3D camera, rodio audio, Sculta `.sculta`/`.glb` models and generators, old 3D icon/audio assets, old 3D screenshots and their documentation (remain only in git history).

### Kept

- `quazar-core` unchanged (116 tests, five timezones): file-first Markdown vault, FTS5 index, tasks/recurrence/DST, calendar, links, attachments, constellations, backups, import/export, Argon2 lock config, demo seed, safe export/import fixes.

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
