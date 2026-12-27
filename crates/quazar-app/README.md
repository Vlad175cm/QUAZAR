# QUAZAR Pixel Edition — `quazar-app`

`crates/quazar-app` is the **QUAZAR Pixel Edition** client: a 2D pixel-art
universe for personal knowledge built on top of the headless `quazar-core`
crate and rendered with **macroquad 0.4.16** (feature `audio` only — no egui,
wgpu or 3D code).

* Cargo package: `quazar` (lib `quazar`, binary `quazar`)
* Rendering: one logical **720×450** canvas, blitted with integer /
  nearest-neighbour scaling (1440×900 = exact ×2)
* Data: every document is a Markdown file with YAML frontmatter in the active
  universe (see `crates/quazar-core/API.md`); SQLite/FTS5 is the rebuildable
  index. The UI never writes vault files directly — it goes through `Universe`.
* Assets: fonts, sprites, icons and audio are compiled into the binary with
  `include_bytes!`; a run needs no asset files next to the executable.

---

## Build, run, verify

```bash
# from the workspace root (~/QUAZAR)
cargo build --release -p quazar --offline
./target/release/quazar                    # windowed 1440×900
./target/release/quazar --demo --no-audio  # seed the demo universe, silent
./target/release/quazar --help

# checks
cargo fmt -p quazar -- --check
cargo clippy -p quazar --all-targets --offline -- -D warnings
cargo test -p quazar --offline             # 105 unit tests
cargo test -p quazar-core --offline        # core suite

# install (repo root Makefile): binary + hicolor icons + quazar.desktop
make install
```

The app writes only under the XDG directories reported by
`quazar_core::Paths::discover()`:

| Path | Content |
| --- | --- |
| `<config>/quazar/config.toml` | `AppConfig` (vault root, volumes, password hash, lock/idle settings, …) |
| `<data>/quazar/vaults/<uuid>/` | universes: `universe.toml`, `docs/*.md`, `attachments/`, `backups/`, `index.sqlite` |
| `<state>/quazar/ui_state.json` | `hint_seen`, last camera pose (`center`, `zoom`), `year_last_seen` |
| `$XDG_RUNTIME_DIR/quazar.lock` | single-instance `flock` file containing the owner PID |

For isolated runs (tests, e2e, screenshots) point `XDG_CONFIG_HOME`,
`XDG_DATA_HOME`, `XDG_STATE_HOME`, `XDG_CACHE_HOME` and `XDG_RUNTIME_DIR` at a
temporary directory. If the isolated runtime dir is used on Wayland, link the
compositor socket (`wayland-0`) and, for audio, the PipeWire/Pulse socket
(`pulse`) into it.

---

## Architecture

```
crates/quazar-app/src/
  main.rs            CLI parse, quit handling, single-instance lock, macroquad window config
  lib.rs             run_app(): render target, blit, main loop, screenshot exit, instance lock
  cli.rs             Cli / Scenario parsing (pure, unit-tested) + help text
  app.rs             QuazarApp: state, frame(), input routing, camera gestures, global keys,
                     scenarios, autosave, reminders, toasts, diagnostics, exit
  gfx.rs             palette, 1-bit pixel font renderer (fontdue atlases + glyph quads),
                     text layout, pixel primitives, ornate panels, buttons, checkboxes,
                     cycle selectors, sliders, text fields (with selection), scrollbars
  input.rs           ViewportMap (window↔logical), InputFrame snapshot, TextEdit model
                     (selection anchor, select-all, shift navigation)
  camera.rs          2D camera: centre + quantized zoom, pan, smooth flights, parallax
  world.rs           deterministic 2D layout (stars, project planets + member orbits,
                     constellations, comets, date stars, Temporal axis), hit testing
  scene.rs           draws the world: parallax nebula/star layers, black hole, links,
                     stars, planets, comets, date stars, hover tooltip, effects
  effects.rs         transient effects (star birth, supernova, portal, New Year, pulse/fade)
  assets.rs          include_bytes! sprites/icons, texture cache, runtime attachment images
  audio.rs           AudioState: embedded WAV validation/loading, ambient loops, SFX, volumes
  backup_rotation.rs startup backup + 7 daily / 4 weekly retention (pure selection helpers)
  format.rs          date/time formatting & parsing, checklist helpers, hex colours
  markdown_view.rs   Markdown → pixel blocks/inlines AST (pulldown-cmark) for the preview
  ui/mod.rs          module list
  ui/hud.rs          logo, QUAZAR, subtitle, clock/date, bottom hint bar, planet emblem
                     (Alt+H hides/shows the whole HUD; not persisted)
  ui/radial.rs       radial menu around the black hole (8 octagonal buttons) + "Create new"
                     submenu (Note, Journal, Plan, Task, Event, Diary, Knowledge, List)
  ui/editor.rs       document editor window: Write / Details tabs, source/preview, metadata,
                     structured Task/Event/Project/Mission fields, attachments, backlinks
  ui/preview.rs      Markdown preview layout: headings, lists, checkboxes, quotes, code,
                     tables, images, wikilinks, clickable checkboxes/links
  ui/search.rs       FTS search palette with type filter, results, fly-to / open
  ui/calendar.rs     month grid (Monday first), upcoming list, Day window (events, tasks,
                     inline task add, Journal/Plan buffers with debounced autosave)
  ui/overlays.rs     Tasks, Missions, Planetary Systems (Projects), Universes, Help;
                     overlay routing and universe switching / demo / backup flows
  ui/settings.rs     Settings: General, Audio, Security, Data, Constellations, About
  ui/lock.rs         pixel lock screen: password field, Unlock/Quit, deny shake, unlock flash
  ui_state.rs        persistent UI state (hint_seen, camera pose, year_last_seen) + helpers
```

### Frame pipeline (`lib.rs::run_app`)

1. `QuazarApp::new(cli)` opens the vault (`Universe::open`/`create`), applies
   config, runs `roll_over_recurring`, optional `--demo` seeding, the startup
   backup and loads `ui_state.json`.
2. `Fonts::load()` + `Assets::load()` decode the embedded fonts/textures.
3. `AudioState::load()` runs after the first window frame (or
   `AudioState::disabled` for `--no-audio`).
4. A **720×450** `render_target` (nearest filter) and a logical `Camera2D`
   covering `(0..720, 0..450)` are created.
5. Every frame:
   * `ViewportMap::from_window(screen_width(), screen_height())` computes the
     largest integer scale that fits the window (≥ 1; fractional only if the
     window is smaller than 720×450) and a centred letterbox offset.
     `InputFrame::capture(&map)` snapshots mouse position in logical
     coordinates (plus window coordinates), buttons, wheel, keys, modifiers
     and typed characters.
   * `QuazarApp::frame(&mut ui)` draws into the logical target (scene → HUD →
     effects → overlays/editor/radial → tooltip → toasts → diagnostics) and
     updates state.
   * The target is blitted to the window with `dest_size = 720*scale ×
     450*scale` at the letterbox offset, `flip_y`, nearest filtering.
6. `--screenshot <path>` waits `--screenshot-delay` seconds, saves the window
   framebuffer as PNG (`get_screen_data().export_png`), saves UI state and
   exits 0. `--scenario <name>` configures a UI state on the first frame (the
   lock screen always wins over a scenario).

The app uses `prevent_quit()` so the window-manager close request is handled by
`QuazarApp::frame` (`is_quit_requested()`) instead of terminating abruptly.

### Logical coordinate system

* Canvas origin is top-left, `+x` right, `+y` down, size `720 × 450`.
* `ViewportMap::to_logical(win)` = `(win - offset) / scale`; `to_window` is the
  inverse. At 1440×900 this is simply `÷2`.
* All widgets, layout constants, click tests and camera maths work in logical
  coordinates. UI is drawn and processed before the scene, so a press consumed
  by a window/overlay/radial button never reaches the scene.
* Scene clicks are press + release without moving more than **4 logical px**;
  dragging beyond that pans the camera. Wheel zoom is quantized
  (`0.5, 0.75, 1.0, 1.25, 1.5, 2.0`) and anchored at the cursor.

---

## Pixel toolkit (`gfx.rs`)

### Palette and fonts

`C_VOID`, `C_SPACE`, `C_PANEL`…`C_PANEL_4`, `C_PURPLE`, `C_PINK`, `C_GOLD`,
`C_PEACH`, `C_ORANGE`, `C_LAVENDER`, `C_RED`, `C_GREEN`, `C_CYAN`, `C_BLUE`,
`C_VIOLET`, … (deep indigo panels, violet/pink double frames, warm gold accents).

All UI text uses **JetBrainsMono Nerd Font Mono** (Regular + Bold, SIL Open
Font License 1.1, embedded). Macroquad's own anti-aliased text path
(`load_ttf_font_from_bytes` / `draw_text_ex` / `measure_text`) is no longer
used; text is rendered by a **1-bit pixel glyph renderer** built on `fontdue`:

| Role | Face | Typical use |
| --- | --- | --- |
| `FontKind::Heading` | Bold | logo, HUD clock, lock title, Markdown H1 |
| `FontKind::Label` | Regular | body labels, fields, captions, key hints |
| `FontKind::LabelBold` | Bold | buttons, window titles, emphasis labels |
| `FontKind::Body` | Regular | editor source, Markdown preview, snippets, lists |

How the renderer works (`gfx.rs`):

* **Atlases at startup** — `Fonts::load()` rasterizes the glyph set with
  fontdue at every integer size `7..=20` for both faces, thresholds each
  glyph's coverage at **0.50** into strictly on/off pixels, and packs the
  bitmaps into a `Texture2D` per (face, size) pair (nearest filter, 1 px
  transparent gutter). The glyph set covers printable ASCII, Latin-1, the UI
  symbols (`— – · • × … ← → ↑ ↓ ✓ ▸ ◂ ° ’ “ ” ≈ − ∂ π □`, ...), Greek and basic
  Cyrillic; unknown characters fall back to `?`.
* **Integer advances** — glyphs advance by `round(metrics.advance_width)`
  pixels (JetBrains Mono is 0.6 em monospaced). `Ui::text` draws one
  pixel-aligned, color-tinted textured quad per glyph, and `Ui::text_width`
  sums the exact same integer advances, so wrapping, truncation, centering,
  caret placement and click hit-testing agree with what is on screen.
* **Baseline / top-left semantics** — callers still pass the top-left `(x, y)`
  of a nominal `size`-tall text box. The baseline is positioned so the
  cap-height box (`M`) is vertically centred inside it, using fontdue's
  `ymin`/`height` metrics per glyph.
* **Size remap for thin stems** — JetBrains Mono regular at 10 px puts the
  middle stem of `m` at ~0.37 coverage, which thresholds to a blob or to an
  `n`; 8 px has the same problem. `raster_size()` maps 8 → 9 and 10 → 11 for
  both faces (used for atlases and measurement), which keeps `m`/`w` clean
  with 1-bit pixels while still fitting the nominal requested height box.
* **Button label fitting** — `Ui::fit_label(kind, size, min_size, label,
  max_w)` shrinks the font step by step down to `min_size` and only falls back
  to `..` truncation if the label still does not fit. `Ui::button` uses it
  (min 7 px), so button labels such as `New Project`, `New Mission` or
  `Open journal` never show `..`. The radial `oct_button` fits each label
  line (10 px bold, min 8) and centres the 1–2 line block between the icon and
  the bottom border, so `New / Note` stays fully inside the octagon.

### Widgets (`Ui` methods unless noted)

| Item | Behaviour |
| --- | --- |
| `panel(rect)` | ornate window body: drop shadow, dark/purple/pink double border, deep indigo fill, gold corner gems + sparkle pixels |
| `window_frame(rect, icon, title)` | panel + title bar (icon, truncated title) + decorative `− □` + clickable `×` (returns true when `×` is pressed) |
| `button(rect, label, icon, style, enabled)` | beveled pixel button; styles `Normal`, `Primary`, `Gold`, `Danger`, `Tab`, `TabActive`, `Ghost`; hover/press/disabled palettes; consumes the click even when disabled; label auto-fit |
| `icon_button(rect, icon, style, enabled)` | square 16×16-glyph button |
| `oct_button(rect, icon, lines, enabled)` | octagonal radial-menu button with icon + 1–2 label lines (auto-fit), hover glow and press offset |
| `checkbox(rect, checked, label)` / `checkbox_visual` | 13×13 pixel checkbox + optional label |
| `cycle_selector(rect, value, enabled)` | `‹ value ›` selector; returns `Some(-1/+1)` when the left/right zone is pressed |
| `slider(rect, &mut value)` | `− / +` buttons plus clickable track |
| `text_field(ui, edit, focus, id, rect, placeholder, style, enabled)` | single-line (horizontal scroll) and multiline (word wrap, vertical scroll, wheel, tiny scrollbar) editing; masked mode for passwords; caret blinking; selection block highlight (behind text or bullets); returns `FieldOut { changed, submitted, focused }` |
| `scroll_region(area, content_h, view_h, &mut offset)` / `scrollbar(...)` | mouse-wheel scrolling clamped to content with a pixel scrollbar |
| `badge`, `inset`, `divider` | pill badges/tags, dark inset boxes, 1 px dividers |
| `icon`, `icon_center`, `sprite_center`, `sprite_size` | draw embedded 16×16 icons / pixel sprites at logical sizes |

Pixel primitives: `fill`, `frame`, `oct_bands`, `draw_octagon`,
`pixel_line_points` (Bresenham), `pixel_line`, `dotted_line`.

`Ui` also tracks one-frame interaction state: `click_consumed` (exactly one
widget reacts to a press), `click_this_frame` (click SFX), `hover_hand`
(pointer cursor), `wheel_consumed`.

### Text model (`input.rs::TextEdit`)

`TextEdit` stores UTF-8 text, a byte caret on char boundaries, a selection
anchor (`selection_anchor: Option<usize>`), blink timer, scroll offset,
`multiline` and `mask` flags. It handles insert / backspace / delete / arrows /
home / end / up-down (column-preserving) / Enter (newline in multiline, submit
in single-line), skips control characters, and ignores typed characters while
`Ctrl`/`Alt` is held so shortcuts do not leak into text.

Selection behaviour:

* `select_all()` (Ctrl+A) anchors at 0 and puts the caret at the end.
* Typing (`insert_char` / `insert_str`) replaces the selection; Backspace and
  Delete remove it.
* `Shift+Left/Right/Home/End` (and `Shift+Up/Down`) extend the selection from
  the anchor; plain arrows / Home / End collapse it first (Left/Right to the
  selection start/end), and a mouse click clears the selection and places the
  caret.
* The field draws a purple selection block behind the selected range in both
  single-line and wrapped multiline modes; masked fields highlight the bullet
  cells the same way. Selection state is pure UI model (unit-tested without a
  GPU).

Autosave: editor 0.5 s after the last change, Day journal/plan 0.6 s.

### Editor title behaviour

* **New documents** created from the radial `New Note` submenu, `New Project`,
  `New Mission`, Day `+ Event` / newly lazily-created daily Journal/Plan, and
  wikilink ghost documents open with the title field focused and **all of its
  default title selected** (`EditorState::new_focused` →
  `take_pending_title_focus()`), so the first typed character replaces
  `Untitled project`. Existing documents opened normally never steal focus.
* **While the title field is focused**, an empty title stays empty in the UI
  even if autosave runs: the draft (with the empty title) is written through
  `Universe::upsert_doc` (the core stores the type default on disk), then
  `EditorState::apply_save_sync` keeps the buffer empty, mirrors the snapshot,
  and clears `dirty` so there is no autosave loop. Typing a name later saves
  it normally.
* **When focus leaves the title field** (blur to another field/button/tab,
  overlay opened) `normalize_unfocused_title()` fills an empty/whitespace
  title with `doc_type.default_title()`, trims surrounding spaces, syncs the
  field, and marks the draft dirty so autosave persists it.
* **On close/exit** `normalize_editor_title()` normalizes an empty title
  before flushing, so the saved file gets `Untitled project` (or the matching
  type default) and the editor closes normally. Reloading the editor from the
  core after structured field changes preserves an actively edited title
  buffer (including an empty one) instead of clobbering it.

---

## Windows and flows

* **First launch** — empty universe: only the pixel black hole and
  `Click the singularity`; no HUD, no stars. The first click on the black hole
  sets `hint_seen` in `ui_state.json`, reveals the HUD/world and opens the
  radial menu.
* **Radial menu** — 8 octagonal buttons clockwise from the top: `New Note`,
  `Calendar`, `Tasks`, `Search`, `Universes`, `Missions`, `Projects`,
  `Settings`; anchored to the black hole and clamped inside the canvas.
  `New Note` opens the 2×4 creation submenu (Note, Journal, Plan, Task, Event,
  Diary, Knowledge, List). Clicking outside closes the submenu first, then the
  ring; `Esc` does the same. Selecting a type creates the document via
  `Universe::create_doc` and opens the editor with the title focused and
  selected. Each octagonal button fits its 1–2 label lines and centres the
  block above the bottom border (`New / Note` never overflows the frame).
* **HUD** — logo, `QUAZAR`, `Your personal universe`, local time and date,
  bottom control hints (`WASD Move`, `Drag Pan`, `Wheel Zoom`, `Esc Back`)
  and the small planet emblem. Hidden on the first-launch hint and while
  locked; hints are hidden while a window/radial is open. `Alt+H` toggles the
  entire HUD off/on at runtime (not persisted; windows, radial menu,
  tooltips, toasts, selection chip and F3 diagnostics stay unaffected).
* **Scene** — deterministic layout (`world.rs`): documents are stars coloured
  by type and arranged in sectors, projects are planets with member-task
  orbits, constellations group documents above, events are comets in the
  Temporal band, dates are stars in Temporal Space (revealed on first opening
  Calendar/Day: 30 days past … 90 days future, today has a gold ring).
  Wikilinks/backlinks are 1 px pixel lines; active/hovered documents glow.
  Hovering shows a pixel tooltip; clicking flies the camera and opens the
  editor (or Day for a date star). Background: parallax nebulae, 360 stars,
  asteroid sprites.
* **Editor** (`ui/editor.rs`, rect 356×400 on the right): title field,
  `Source / Preview / Save` (plus `Add subtask` for tasks), Markdown source
  text area or rendered preview (`ui/preview.rs`), `Write / Details` tabs.
  Details edits type, tags, project, constellation, task fields (status,
  priority, due, scheduled, repeat frequency/interval/until, reminders,
  parent/subtasks), event fields (start/end/all-day, location, recurrence,
  reminders), project status/progress, mission stages, attachments, backlinks
  and `Move to trash`. Status bar shows saved/unsaved, word count and doc id.
* **Search** (`Ctrl+F` or `/` when idle) — live FTS5 query, type filter cycle,
  result rows with type icon, title and excerpt; `Up/Down` move, `Enter`/click
  flies to the star and highlights it, second `Enter`/`Open` opens the editor;
  `Esc` closes.
* **Calendar / Day** — Monday-first 6-week month grid with event dots (violet/
  pink) and task markers (orange), previous/next/Today, arrow keys, upcoming
  events list. Clicking a date opens the Day window: events (up to 3 + more),
  tasks with checkboxes, inline `Add task for this day…`, `+ Event`,
  `Journal` and `Plan` multiline buffers with debounced autosave and
  `Open journal` / `Open plan` buttons, `←/→` day switching, `Today` button
  only when viewing another day, relative badge (`Today`, `Tomorrow`,
  `Yesterday`) right-aligned to its own width.
* **Tasks** — quick-add field + `Add`, grouped `Overdue / Today / Upcoming /
  No date`, checkbox completes (recurring tasks roll to the next occurrence),
  click row opens the editor.
* **Missions** — `New Mission` creates and opens a mission; rows show progress
  bar and done/total.
* **Planetary Systems (Projects)** — `New Project`; rows show planet sprite,
  name, status and `n/m tasks done` with mini progress bar.
* **Universes** — list of vault universes with active badge / `Enter` buttons,
  new-universe name + palette selector + `Create`, `Create Demo Universe`
  (36 showcase docs) and `Backup Current`; switching plays the portal flash
  and switches ambient music.
* **Settings** — tabs `General`, `Audio`, `Security`, `Data`, `Clusters`,
  `About`: quality preset, diagnostics checkbox (F3), reduce motion, star
  dimming; volumes/mute/Test SFX; password set/change/remove with Argon2
  (`AppConfig::set_password`), idle lock cycle, `Lock now`; backup now,
  import/export Markdown, rebuild index, trash list/restore/empty; rename/
  create/delete constellations. `About` is intentionally minimal: logo,
  `QUAZAR`, `Version 0.3.0 — Pixel Edition` (from `CARGO_PKG_VERSION`),
  `Rust + macroquad · 2D pixel renderer`, `Fully offline · local data only`.
* **Lock screen** — full-screen drifting space background + centred ornate
  card (`QUAZAR / Event horizon access`, masked password field, `Unlock`,
  `Quit`). Wrong password: red edge flash, card shake, `Access denied`, field
  cleared, stays locked. Correct password: `Unlocked` toast, warm edge flash,
  ambient music resumes and the camera flies back to its pre-lock pose.
  `Esc` never bypasses the lock. Triggered at startup (password + config
  `lock_on_startup`), `Ctrl+L`, or idle timeout.
* **Hotkeys / Help (`F1` or `Ctrl+H`)** — aliases from anywhere except the
  lock screen; toggles the scrollable `Hotkeys — Controls` window built from
  `HELP_SECTIONS` (camera, radial menu, editor/title behaviour, search,
  calendar/day, lock, `Alt+H`, `F3`, `F11`). If another overlay is open it
  switches to Hotkeys; an open editor is flushed first (save failure keeps
  the current state and toasts).
* **Diagnostics (`F3` / config)** — FPS/frame time, scale + window size, doc/
  star/edge counts, camera pose/zoom, audio state.
* **Backups** — on startup, when enabled and the newest backup is > 24 h old:
  create a backup and prune to the newest 7 daily + newest backup of up to 4
  older ISO weeks (`backup_rotation.rs`, pure helpers unit-tested).

---

## Controls

| Input | Action |
| --- | --- |
| Click `Click the singularity` / black hole | Open the radial menu (first click reveals HUD/world) |
| `WASD` / arrow keys | Pan the camera (hold `Shift` to go faster) |
| Drag on space | Pan the camera (click without drag = select) |
| Mouse wheel | Zoom in/out in quantized steps, anchored at cursor |
| `Home` | Fly back to the black hole |
| Click star / planet / comet / date | Fly to it and open editor (or Day) |
| `F1` or `Ctrl+H` | Toggle the Hotkeys / Help window (also from a focused text field; never types `h`) |
| `Alt+H` | Hide / show the HUD (logo, `QUAZAR` title, subtitle, clock/date, key hints, planet emblem); never types `h` |
| `F3` | Toggle diagnostics overlay |
| `F11` | Toggle fullscreen (`--fullscreen` starts fullscreen) |
| `Ctrl+F` or `/` (when idle) | Open Search |
| `Ctrl+L` | Lock the interface (when a password is set) |
| `Ctrl+E` | Toggle Source / Preview in the editor |
| `Ctrl+S` | Save the editor now |
| `Esc` | Close topmost window / submenu / deselect + fly back; ignored on the lock screen |
| `Enter` (star highlighted) | Open the selected document in the editor |
| Lock screen | Type password, `Enter` submit, `Tab` move focus (password → Unlock → Quit) |

---

## CLI

```
quazar [OPTIONS]

  --windowed              Start in a normal 1440x900 window (default)
  --fullscreen            Start fullscreen (F11 toggles at runtime)
  --no-audio              Disable music and sound effects
  --demo                  Seed the demo universe when the current one is empty
  --scenario <name>       Dev aid: open a specific UI state on startup
  --screenshot <path>     Save a PNG screenshot and exit
  --screenshot-delay <s>  Seconds to wait before the screenshot (default 2.6)
  -h, --help              Print help
  -V, --version           Print version
```

Scenarios (`--scenario`): `radial`, `new_menu`, `search`, `calendar`, `day`,
`tasks`, `missions`, `projects`, `universes`, `settings`, `settings_security`,
`settings_about`, `editor`, `editor_preview`, `editor_task`, `help`.

Scenarios only configure UI state; the lock screen and `--no-audio` still
apply. Screenshots are taken from the blitted window framebuffer, so at
1440×900 they are 1440×900 PNGs (720×450 logical ×2 nearest).

Example isolated capture:

```bash
X=/tmp/quazar-shots
mkdir -p "$X"/{config,data,state,cache,run}
ln -sf /run/user/1000/wayland-0 "$X/run/wayland-0"
XDG_CONFIG_HOME=$X/config XDG_DATA_HOME=$X/data XDG_STATE_HOME=$X/state \
XDG_CACHE_HOME=$X/cache XDG_RUNTIME_DIR=$X/run DISPLAY=:1 \
  ./target/release/quazar --demo --scenario editor --no-audio \
  --screenshot /tmp/quazar-px-editor.png --screenshot-delay 1.2
```

---

## Embedded assets

Everything is compiled in via `include_bytes!` relative to `../../../assets/`:

* `assets/fonts/` — `JetBrainsMonoNerdFontMono-Regular.ttf` and
  `JetBrainsMonoNerdFontMono-Bold.ttf` (plus `JetBrainsMonoNerdFont-OFL.txt`),
  rasterized at runtime by fontdue into 1-bit atlases. Older pixel fonts in
  the folder are no longer referenced or embedded by the app.
* `assets/sprites/` — 12 PNGs: `blackhole` (144×96), `planet_terran`,
  `planet_ringed`, `planet_ice`, `comet`, `asteroid_a/b/c`, `nebula_a/b`,
  `sparkle`, `logo`.
* `assets/icons/` — 43 16×16 PNG glyphs (`note`, `journal`, `plan`, `task`,
  `event`, `diary`, `knowledge`, `list`, `calendar`, `search`, `missions`,
  `projects`, `universes`, `settings`, `tasks`, `attachment`, `clock`,
  `lock`, `save`, `edit`, `eye`, `trash`, `link`, `plus`, `close`, `minimize`,
  `maximize`, `prev`, `next`, `back`, `check`, `star`, `planet`, `folder`,
  `import`, `export`, `backup`, `refresh`, `volume`, `mute`, `palette`,
  `help`, `info`).
* `assets/audio/` — `ambient_singularity.wav` and `ambient_nebula.wav`
  (stereo seamless loops) plus 13 mono SFX (`click`, `hover`, `select`,
  `open`, `create`, `supernova`, `portal`, `unlock`, `deny`, `whoosh`,
  `pulse`, `error`, `save`).

`assets.rs` decodes sprites/icons once (nearest filter) and caches runtime
attachment images for the Markdown preview. `audio.rs` checks each embedded
WAV's RIFF/WAVE/fmt/data header (`looks_like_pcm_wav`) before decoding, so a
broken asset is skipped with a warning instead of panicking. Ambient music is
selected by universe palette: `gargantua`/`quasar` → `ambient_singularity`,
`crimson`/`monochrome` → `ambient_nebula`; volumes are
`master × music` / `master × sfx`, and mute silences both.

> Audio device note: macroquad's `audio` feature creates its `quad-snd` ALSA
> context when the window is created, even with `--no-audio`. With a reachable
> audio server (PipeWire/Pulse, e.g. `$XDG_RUNTIME_DIR/pulse/native`) it opens
> cleanly and QUAZAR plays music/SFX (`audio ready: 13 sfx, ambient=true`).
> If no audio server/ALSA PCM is reachable, `quad-snd` logs an ALSA error on
> its own thread and the UI keeps running silently; use `--no-audio` to skip
> QUAZAR's own playback. `AudioState::load` itself never panics.

---

## Single instance, focus and closing

* **Single instance** — `acquire_instance_lock()` opens
  `$XDG_RUNTIME_DIR/quazar.lock` (falls back to `/tmp/quazar-<uid>.lock`) and
  takes a non-blocking exclusive `flock`, then writes its PID. A second launch
  fails the lock, prints
  `quazar: QUAZAR is already running (pid <pid>)` and exits with status 0
  without opening a window. The kernel drops the lock if a process crashes, so
  a stale file never blocks.
* **Closing** — the window manager close request (`Mod+Q` on vlswm or the
  window close button) is intercepted via `prevent_quit()` and
  `is_quit_requested()` in `QuazarApp::frame` → `request_exit()`: flush the
  editor and Day buffers, save `ui_state.json`, stop audio, remove the lock
  file and `std::process::exit(0)`. No threads/child processes are spawned by
  the app. `Quit` on the lock screen takes the same path.
* **Focus / input** — the app never grabs or redirects input globally; it
  reads pointer, keyboard, wheel and text from macroquad in logical
  coordinates. Cursor icon changes to a hand over clickable widgets via
  `set_mouse_cursor` (no custom cursor capture).

---

## Tests

`cargo test -p quazar --offline` runs 105 library unit tests (no window/GPU
required): CLI parsing and scenarios, `ViewportMap` integer-scale letterbox
mapping and roundtrips, `TextEdit` editing/navigation plus selection
operations (insert/backspace/delete replace, Ctrl+A, Shift navigation,
collapse, click-clears helper, masked fields, Ctrl+H/Alt+H chords do not
type), pixel-line and primitives checks, camera zoom/flight maths, world
layout determinism and hit testing (including temporal visibility and member
orbits), date/format parsing (local/UTC, recurrence helpers), checklist
helpers, Markdown AST parsing, link classification and tight-list inline
preservation, editor state/serialisation/conversion, title-save sync helpers
(empty title stays empty while active, blur/close normalizes to default, new
doc focus/select flag), calendar grid/re-anchoring, overlay/help invariants,
1-bit font atlas checks (glyph coverage, strict on/off alpha, integer
advances, radial label fit), backup rotation selection, audio WAV header
validation/volume mixing, lock submit decision logic, UI-state and new-year
helpers.

The binary is not covered by an automated GUI test harness; interface flows
were exercised end-to-end with real injected input (kernel `uinput` through
`ydotool` for pointer clicks/typing and X11 `XWarpPointer`/`XTest` for exact
positions/keys) under the Wayland/XWayland session, plus screenshot capture
for every scenario.

---

## Known limits

* Single window: overlays replace each other; the editor is hidden while an
  overlay is open (it is flushed first).
* The lock screen protects the UI only; vault Markdown files remain plain text
  on disk (documented in the UI and Help).
* Search and Markdown preview are intentionally lightweight pixel renderers
  (no HTML, external images are blocked to alt text).
* The pixel font atlases are prebuilt for integer sizes `7..=20`; text sizes
  are clamped to that range, and characters outside the baked glyph set
  (ASCII, Latin-1, UI punctuation/arrows/maths, Greek, basic Cyrillic) render
  as `?`.
* `--scenario` is a development/screenshot aid and never bypasses the lock
  screen.
