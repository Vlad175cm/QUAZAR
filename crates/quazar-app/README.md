# QUAZAR — application crate (`quazar`)

Phase B application: the real, core-driven immersive UI layered on the Phase A
renderer, camera and audio engines. `quazar-core` owns all data (Markdown vaults,
SQLite/FTS5 index, config, Argon2 password hash); this crate owns the 3D galaxy
and the on-demand egui interface.

See `README-PHASE-A.md` for the renderer / camera / audio integration contract.

## Layout

```
crates/quazar-app/
  Cargo.toml            package `quazar`, lib + bin `quazar`
  src/main.rs           CLI, window icon, eframe launch
  src/app.rs            QuazarApp state, scene snapshot builder, picking, flows, frame loop
  src/layout.rs         deterministic 3D layout (planets, constellations, sectors, Temporal Space, comets)
  src/format.rs         International English date/time, parsing, hex colors, checklist toggle helper
  src/ui_state.rs       ui_state.json (hint, last year, camera pose) + lock/idle pure helpers
  src/theme.rs          dark glass/gold style, vector icons, tracked text, animation
  src/markdown_view.rs  pulldown-cmark → egui preview (wikilinks, checklists, scrollable tables,
                        attachment images via image crate: png/jpeg/gif/webp)
  src/backup_rotation.rs startup auto-backup + pure 7 daily / 4 weekly retention selector
  src/ui/mod.rs         overlay enum, shared state, glass window helper
  src/ui/radial.rs      11-item radial menu around the black hole
  src/ui/editor.rs      floating Markdown editor + metadata for every document type
  src/ui/search.rs      floating FTS5 search palette
  src/ui/calendar.rs    Calendar month grid + Day window (events, tasks, lazy journal/plan)
  src/ui/overlays.rs    Missions, Projects ("Planetary Systems"), Universes, F1 help
  src/ui/settings.rs    Settings: General, Audio, Security & Lock, Data, Constellations, About
  src/ui/lock.rs        cinematic lock screen (Argon2 verification via core)
  src/ui/hud.rs         toasts, first-use hint, tooltip, selection chip, F3 diagnostics, flash
  src/camera.rs, audio.rs, scene3d.rs, render/**, shaders/**   Phase A engines
```

## Running

```bash
quazar                         # borderless fullscreen
quazar --windowed              # 1440x900 window (development / screenshots)
quazar --no-audio              # do not open an audio output device
quazar --demo                  # seed the current universe with 36 demo docs if empty
quazar --scenario <name>       # open a UI state right after startup:
                               #   radial | search | calendar | day | missions | projects
                               #   universes | settings | settings_security | editor
                               #   editor_preview | editor_task | help
                               #   (unknown names are warned and ignored)
quazar --screenshot <path>     # request an egui-wgpu screenshot after a delay, save PNG, exit
quazar --screenshot-delay <s>  # seconds before the screenshot (default 3.5)
quazar --help | --version
```

`--scenario` is a development / screenshot aid only. It never bypasses the lock
screen: startup locking depends solely on the real `config.toml` password hash
and `lock_on_startup`.

## Startup and persistence

- XDG paths via `Paths::discover()`: config `~/.config/quazar/config.toml`,
  vaults `~/.local/share/quazar/vaults/<uuid>/`, state `~/.local/state/quazar/`.
- If `config.current_universe` is missing or invalid, the first universe from
  `Universe::list()` is used; if none exists, `"Main Universe"` (palette
  `gargantua`) is created and recorded in the config.
- `roll_over_recurring(now)` runs at startup; a toast reports how many tasks
  were advanced.
- Event editing follows core semantics: timed events require `end > start`;
  all-day events store UTC midnight of local calendar dates and treat the end
  date inclusively (`start == end` is one day). Converting between timed and
  all-day uses `format::convert_timed_to_all_day` / `convert_all_day_to_timed`
  (single-day all-day ↔ 09:00–10:00 local; multi-day ↔ 09:00 first day to 17:00
  last day). Changing a document's type clears structured metadata the new type
  does not own (task/event/project/mission, daily_date for non-Journal/Plan).
- UI-only state `<state_dir>/ui_state.json`: `{ hint_seen, year_last_seen, camera }`
  where `camera = [target.x, target.y, target.z, yaw, pitch, distance]`
  (`[f32; 6]`; the brief's `[f32; 5]` sketch listed six components — FOV comes
  from config). Saved on hint dismissal, year change, lock, flight end and
  periodically (~5 s) / on exit.
- An empty first launch renders only the black hole plus a fading-in
  `"Click the singularity"` line (`star_density = 0`, no portal station, no
  panels). Clicking the black hole marks the hint as seen and opens the radial
  menu.
- Reminders are polled once per second (`due_reminders` → `mark_reminder_fired`
  → toast `"Reminder: …"` + star pulse). A year change at startup triggers a
  portal flash, a burst and the toast `"A new year begins — <year>"`.
- **Automatic backups** (`config.backup_enabled`, default on): at startup, if
  there is no backup or the newest one is older than 24 h, a snapshot is
  written with `Universe::backup_now()`. Retention (`src/backup_rotation.rs`,
  `backups_to_prune`) keeps the newest 7 backups plus the newest backup of each
  of up to 4 older ISO weeks (7 daily + 4 weekly); older files are removed only
  when they are direct children of `backups_dir()`. Failures are logged as
  warnings. Settings → Data has a "Daily automatic backups" toggle.

## Controls

All shortcuts from `docs/SHORTCUTS.md` are implemented: drag orbit, middle /
Shift+drag pan, wheel zoom, WASD/QE move (Shift boost, Space brake, Home home),
star click to fly + open, black-hole click for the radial menu, `Esc` closes one
layer at a time (radial → overlay → editor → selection), `F11` fullscreen,
`Ctrl+F` / `/` search, `Ctrl+E` preview, `Ctrl+S` save, `Ctrl+L` lock (or open
Settings → Security when no password is set), `F1` help, `F3` diagnostics,
`Enter` on a selected search result opens the editor.

## Scene model

- Palette from `universe.meta.palette`; `star_density = 1 - exp(-docs / 40)`
  capped at `0.85` (`0` for an empty universe; at least `0.58` while locked).
- Projects → Sculta planets on a narrow back arc within ±0.62 rad (radius
  29–31.5, y 3–6.5; even index = terran, odd = ringed) with linked documents
  clustered around them; constellations spread within ±0.66 rad on the upper
  shell (radius 38–41, y 11–14) with a beacon, chain lines and a projected
  label (labels are shown only during free exploration); other documents →
  ten type sectors within ±0.93 rad (radius 23–32, y −4..+8, jitter ±0.06 rad);
  Temporal Space (`-30..=+90` days around `temporal_anchor`, today at
  `(0, −8.5, −6)`) is hidden until Calendar/Day is opened and the camera flies
  to the selected date star from distance ~10.8; events → comets (scale
  0.26–0.30, soft cyan emissive) offset by local time of day.
- Only the active (hovered / selected / open) document or planet gets a modest
  ring marker (`doc_size × 1.25`); connected documents receive an intensity
  boost only. Base `[[wikilink]]` edges are faint cool blue (intensity 0.08),
  highlighted edges touching the active document are gold (~1.45), and
  constellation chains sit at 0.22 (0.9 when a member is active).
- Birth rings for new documents, supernovae for completed projects, deadline
  pulses for open tasks due within 48 h, idle dimming and `reduce_motion`
  support. Effects use the palette ring color; the decorative portal station
  is placed away from the black hole and only shown when the universe has
  documents or is locked. All planets, constellation centres and placed
  documents are kept behind the black-hole plane (`z <= +5`) and framed by the
  home camera (asserted by unit tests).

## Dynamic resolution

`config.quality` caps the internal 3D render scale: Auto/High → 1.0, Medium →
0.90, Low → 0.75; floor 0.67. The Phase A controller steps down 0.04 when a 1 s
window is below 57 FPS and recovers +0.02 per second above 59.2 FPS up to the
cap. One FPS line per second is logged at `info`.

## Testing

```bash
cargo test -p quazar
cargo clippy -p quazar --all-targets -- -D warnings
cargo build --release -p quazar
```

For manual / screenshot runs use isolated XDG directories so the real user
config and vaults are never touched:

```bash
export XDG_CONFIG_HOME=/tmp/quazar-test-$USER/config \
       XDG_DATA_HOME=/tmp/quazar-test-$USER/data \
       XDG_STATE_HOME=/tmp/quazar-test-$USER/state \
       XDG_CACHE_HOME=/tmp/quazar-test-$USER/cache
WAYLAND_DISPLAY=wayland-0 ./target/release/quazar --windowed --no-audio \
  --demo --scenario radial --screenshot /tmp/quazar-radial.png --screenshot-delay 4
```

`--screenshot` uses `egui::ViewportCommand::Screenshot` and saves the image
received through `egui::Event::Screenshot` with the `image` crate; the
egui-wgpu capture includes the 3D callback frame.

## Privacy / offline

No HTTP client, no listening sockets, no telemetry. Raw HTML in Markdown is
shown as plain text; remote images and external links are never fetched or
opened. Logs never contain document titles or bodies. The optional password
locks this interface only — vault files stay plain Markdown on disk.
