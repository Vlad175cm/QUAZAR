# QUAZAR Pixel Edition — Architecture

## Overview

QUAZAR is a single-binary offline Linux desktop application written in Rust. The **Pixel Edition** (2026-12-27 redesign) keeps the reviewed headless knowledge core (`quazar-core`) and replaces the former 3D/eframe/egui renderer with a lightweight 2D pixel client built on **macroquad 0.4.16** and a custom pixel UI toolkit.

```
┌──────────────────────────────────────────────────────────────────────────┐
│ quazar-app  (macroquad 0.4.16, 2D, custom pixel widgets)                 │
│                                                                          │
│  main.rs     CLI, single-instance lock, window conf, macroquad loop      │
│  app.rs      QuazarApp state, input/click pipeline, flights, lock,       │
│              effects, auto-backup, reminders, snapshots/scenarios        │
│  gfx.rs      720×450 RenderTarget → integer nearest ×2 blit; fonts;      │
│              ornate pixel window frames, octagonal buttons, text input,  │
│              scroll areas, tabs, checkboxes, tooltips, toasts            │
│  input.rs    window→logical mouse mapping, hit grids, keyboard, TextEdit │
│  camera.rs   2D camera: center, quantized zoom steps, fly_to, parallax   │
│  world.rs    deterministic 2D layout: stars, planets, constellations,    │
│              Temporal Space, comets, links, parallax star/asteroid fields │
│  scene.rs    rendering the pixel cosmos, selection/hover, effects        │
│  effects.rs  pixel particle rings for births, supernovae, portal         │
│  audio.rs    macroquad audio: 2 chiptune loops + 13 SFX, volume/mute     │
│  assets.rs   embedded fonts/sprites/icons/WAV via include_bytes!         │
│  ui/         hud, radial (+ New submenu), editor, preview, search,       │
│              calendar + Day, tasks/missions/projects/universes/help,     │
│              settings (6 tabs), lock screen                              │
│  format.rs, markdown_view.rs, backup_rotation.rs, ui_state.rs, cli.rs    │
└──────────────────────────────────┬───────────────────────────────────────┘
                                   │
┌──────────────────────────────────▼───────────────────────────────────────┐
│ quazar-core (unchanged, 116 tests, no GPU/network/UI)                    │
│  model, markdown, universe, index (SQLite/FTS5), links, search, tasks,   │
│  calendar + anchored/DST recurrence, constellations, attachments, trash, │
│  backup/restore, import/export, config + Argon2 lock, demo seed          │
└──────────────────────────────────┬───────────────────────────────────────┘
                                   │
                 XDG filesystem: Markdown vaults + SQLite index
```

## Pixel rendering pipeline

1. **Logical canvas:** everything (cosmos, HUD, windows, text, icons) is rendered into a 720×450 `RenderTarget` with nearest filtering. The world camera is a `Camera2D` over logical coordinates; UI is drawn in screen-space logical pixels.
2. **Integer scaling:** the window (default 1440×900, resizable, F11/--fullscreen) displays the render target at `scale = max(1, floor(min(w/720, h/450)))` with nearest-neighbour filtering, centred with letterboxing. On a 1440×900 screen this is exactly ×2. Window mouse coordinates are converted to logical canvas coordinates through the same scale/offset.
3. **Parallax cosmos:**
   - deterministic procedural star layers (hundreds of 1–2 px twinkling stars at depths 0.10/0.22/0.40, count/brightness scaled by `1 − exp(−docs/40)`);
   - generated semi-transparent nebula sprites (`nebula_a/b.png`) at parallax 0.3–0.6; generated asteroids at 0.7;
   - main world layer at 1.0: pixel black hole (144×96), planets, doc stars, constellation groups/beacons, links, date stars and comets.
   - empty first launch: plain deep-indigo background, black hole and the fading `Click the singularity` hint only (no HUD, no sky, no nebula).
4. **Pixel UI toolkit (`gfx.rs`):** 9-slice-style ornate frames drawn procedurally with crisp rectangles (dark indigo fill, dark outer edge, violet/pink inner lines, gold corner gems, title bar with icon and close ×), octagonal radial buttons (with fit-to-frame labels and vertically centered icon + 1–2 line captions), beveled pixel buttons, tabs, checkboxes, cycle selectors, sliders, scroll regions with pixel scrollbars, text inputs with caret/selection, tooltips and toasts. **Fonts:** one family — **JetBrainsMono Nerd Font Mono** Regular/Bold (embedded TTFs, SIL OFL 1.1) — rendered by a **1-bit pixel text renderer**: `fontdue` rasterizes each glyph at integer pixel sizes, coverage is thresholded to strictly on/off pixels and packed into nearest-filtered atlases; glyph quads are drawn pixel-aligned and tinted, so headings, labels, body, code and HUD text are all crisp pixel glyphs with no anti-aliasing. `FontKind` roles map Heading/LabelBold → Bold and Label/Body → Regular. Text is clipped/wrapped to its panel.
5. **Assets embedded:** every font, sprite, icon and WAV is compiled into the binary via `include_bytes!`; installing the app copies only the binary, desktop entry and icons.

## World model (2D)

- **Camera:** world origin at the black hole; default centre (0,0), zoom 1.0 (720×450 logical view). Zoom steps `[0.5, 0.75, 1.0, 1.25, 1.5, 2.0]`; smooth interpolation; wheel zoom anchored at cursor; WASD/arrows/drag pan; Shift speeds movement; Home flies to the black-hole pose; `fly_to(pose, secs)` for cinematic star flights; input cancels flights; closing docs/search selection returns to the stored pose.
- **Black hole:** at world origin, sprite 144×96; hover ellipse and click open the radial menu.
- **Document stars:** deterministic positions derived from UUID + type:
  - projects: planets on lower-left/lower-right arc (`planet_terran/ringed/ice.png`), member docs orbit each planet; project doc = planet;
  - constellations: clusters on the upper arc with chain links, sparkle beacon and uppercase pixel label (labels hidden while any window/radial/lock is open);
  - remaining docs: ten type sectors on an outer ellipse avoiding the central black hole, planets and temporal lane (all within the default view at zoom 1);
  - colors by type; tasks due within 48 h pulse; idle documents dim after `star_dimming_days` (configurable, can be disabled); hover/selection/connection highlights.
- **Temporal Space:** only when `UniverseMeta.temporal_visible` is true (set on first Calendar/Day open). Dates `anchor − 30 … anchor + 90` sit in a compressed horizontal band below the black hole; past amber on the left, future blue on the right, today gold ring; events are comets offset above their date; today's actual offset controls color regardless of anchor.
- **Links:** `universe.link_edges()` drawn as 1 px pixel lines; edges touching the active (hovered/selected/open) document turn bright gold; constellation chains are fainter.
- **Effects:** new-doc sparkle rings; project-completion supernova (expanding pixel rings + particles); portal flash on universe switch; new-year burst; reduced-motion shortens/disables motion.

## Interaction & click pipeline

The previous 3D build suffered from dead mouse clicks (egui rejected clicks when press/release moved slightly or was held too long, and the background widget was not hit-tested). The pixel client uses explicit, edge-triggered input:

- Each frame builds an `InputFrame` with logical mouse position, pressed/released/held/down state, wheel delta, modifier keys and typed characters.
- **UI first:** the topmost active window (or radial/submenu/lock) consumes the pointer inside its rect. Buttons and controls act on **left press** while hovered; text fields set focus on press and place the caret; wheel scrolls the hovered window/scroll region.
- **Scene clicks:** on press over unobstructed space the target under the cursor (document star, planet, date star, comet, black hole) is remembered; camera drag begins only after the pointer moves more than a few logical pixels while held; on release without drag the remembered target activates. No timing thresholds, so slow clicks and small pointer jitter do not break clicks.
- Keyboard input goes to the focused text field (if any) or global shortcuts; camera keys are ignored while typing. Esc closes the topmost layer in order: submenu → radial → overlay → editor → search selection.
- Hit-test helpers are pure functions with unit tests (window→logical mapping, button/radial/BH/star/temporal hits, click consumption).

## Feature windows

- **Radial menu:** 8 octagonal buttons anchored to the black hole screen position: New Note (top), Calendar (upper right), Tasks (right), Search (lower right), Universes (bottom), Missions (lower left), Projects (left), Settings (upper left). New Note opens a 2×4 submenu: Note, Journal, Plan, Task, Event, Diary, Knowledge, List. Hover highlights; outside click/Esc closes.
- **HUD:** shown when not locked, `hud_visible` is true (runtime toggle on `Alt+H`, not persisted) and (`!docs.is_empty()` or hint dismissed): top-left logo + `QUAZAR` + `Your personal universe`; top-right local clock `HH:MM` and `27 DEC 2026`; bottom-left key-cap hints (WASD Move, Drag Pan, Wheel Zoom, Esc Back); bottom-right small pixel planet. `Alt+H` hides/shows the whole HUD; windows, menus, tooltips, toasts and F3 diagnostics are not HUD and stay visible. `Ctrl+H` and `F1` are aliases that toggle the Hotkeys/Controls panel (from anywhere except the lock screen). F3 diagnostics overlay on demand.
- **Editor:** right-side floating ornate window (~356×398 logical) with title bar and tabs `Write` / `Details`. Write: editable title, Source/Preview toggle, Save, Add subtask; scrollable source text editor or rendered Markdown preview (headings, lists, clickable checkboxes via pulldown-cmark offsets, code blocks, tables, quotes, wikilinks, attachment thumbnails). **Title editing:** `TextEdit` supports selection (`Ctrl+A`, Shift+arrows/Home/End, typing/Backspace/Delete replace the selection, click places the caret and clears it). Newly created documents auto-focus the title field with its default title fully selected, so the first typed character replaces “Untitled …”. Autosave persists the core-normalized default title when the draft title is empty, but while the title field is focused the UI keeps the field empty (no snap-back under the caret); when focus leaves the field or the editor closes with an empty title, the field/draft is settled to `DocType::default_title()` and saved. Details: type converter (clears stale structured metadata), tags, project/constellation cyclers (+ create constellation), attachments (path add/remove), backlinks, type-specific fields (Task: status/priority/due/scheduled/recurrence/reminders/checklist/Complete; Event: start/end/all-day with inclusive end/location/recurrence/reminders; Project: progress/complete → supernova; Mission: editable stages + progress). Autosave 0.5 s after changes; save failures keep the draft and block closing; Delete moves to trash.
- **Search:** palette with auto-focused field, type filter, live FTS5 results; Up/Down/Enter/click; first action flies camera to star + highlights links; second Enter/Open opens editor.
- **Calendar & Day:** Monday-first month grid, today highlight, event/task markers, upcoming list; opening reveals Temporal Space. Day window: events (+Event), tasks (complete/add), lazy Journal/Plan autosaving text areas, Open journal/plan, prev/next day.
- **Tasks / Missions / Projects / Universes / Help:** dedicated ornate windows; task grouping Overdue/Today/Upcoming/No date with quick add; mission/planet progress rows and creation; universe switch/create/demo/backup with portal flash; F1 shortcut reference.
- **Settings:** six tabs — General (quality preset, diagnostics, reduce motion, dim idle stars + days, camera speed), Audio (mute, master/music/SFX, test SFX), Security (set/change/remove password with save-then-commit rollback, idle-lock minutes, Lock now, plain-Markdown note), Data (daily auto-backups toggle, backup now + list, import/export Markdown paths, rebuild index, trash restore/empty), Constellations (delete/list/create), About (minimal four lines: name, version — Pixel Edition, stack `Rust + macroquad · 2D pixel renderer`, `Fully offline · local data only`).
- **Lock screen:** Argon2 verification; triggers on startup (if configured), Ctrl+L, or idle timeout; flushes editor/day buffers first (aborts lock on save failure); hides HUD/windows; drifting pixel cosmos + dark overlay + ornate card; wrong password → red flash + shake + `Access denied`; success → camera returns; Quit exits cleanly.

## Data flow & persistence

`quazar-core` remains the single source of truth: Markdown + YAML frontmatter in `docs/`, attachments under `attachments/<doc-uuid>/`, SQLite + FTS5 as rebuildable index, atomic writes, trash, zip backups, import/export. The app holds an in-memory editor draft and flushes with `upsert_doc` after 0.5 s idle or on close/save/destructive transitions; failures keep the draft. Day buffers use the same lazy daily-doc helpers and failure semantics. `ui_state.json` stores only UI state (hint flag, last seen year, camera pose). Config is saved atomically on every settings change; password changes mutate a clone and persist before committing.

## Reliability, shutdown & focus

- **Single instance:** startup acquires an exclusive lock (`$XDG_RUNTIME_DIR/quazar.lock`, PID/liveness checked); a second launch prints a message and exits without opening a window.
- **Clean exit:** closing the window (including the window manager close shortcut), `Quit` buttons, or lock-screen `Quit` stops audio, saves config/state, releases the lock and terminates the process (`std::process::exit(0)` after cleanup). No background threads or child processes remain, so window focus returns to the window manager normally and repeated launches do not stack hidden windows.
- **Default windowed:** default mode is a normal 1440×900 window (fills the target 1440×900 screen) instead of borderless fullscreen; `--fullscreen`/F11 are optional. This avoids the compositor focus/fullscreen issue observed with the old build.

## Security & offline guarantees

Unchanged from the core design: no network code or external launchers; Markdown raw HTML never executed; remote images never fetched; allowlisted attachments with path/symlink/size protections; Argon2id interface-lock hash only; logs omit document content/titles; backups protected against zip-slip/zip-bomb and validated before swapping; export replaces only recognized prior exports and never unrelated directories.

## Crates

| Crate | Key dependencies | Responsibility |
|---|---|---|
| `quazar-core` | serde, rusqlite (bundled), pulldown-cmark, argon2, zip, chrono, uuid, sha2, directories, toml | Unchanged headless vault/search/tasks/calendar/links/attachments/backups/config/password/demo |
| `quazar-app` | macroquad 0.4.16 (audio), fontdue 0.9, quazar-core, chrono, serde/serde_json, uuid, pulldown-cmark, log/env_logger | Pixel renderer, pixel UI toolkit, 2D world/camera, audio, lock screen, app state |
