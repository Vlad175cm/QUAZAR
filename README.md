# QUAZAR

**An immersive 3D universe for your personal knowledge — built entirely in Rust for Linux, offline by design.**

QUAZAR turns your notes, journals, tasks, plans and projects into a living star field around a Gargantua-inspired black hole. There are no permanent sidebars, dashboards or navigation bars: the black hole is the control center, documents are stars, projects are planets, events are comets, dates form a hidden-until-needed Temporal Space, and everything else appears only when you ask for it.

The interface, errors and documentation are intentionally in English only. Dates use International English (`26 Dec 2026`, 24-hour time, week starting Monday).

---

## Screenshots

All screenshots are captured from the release build at 1440×900 (fresh isolated data directory, `--demo` showcase universe).

| First launch — only the singularity | Demo universe |
|---|---|
| ![First launch](docs/screenshots/01-first-launch.jpg) | ![Home](docs/screenshots/02-home.jpg) |

| Radial menu around the black hole | Floating Markdown editor |
|---|---|
| ![Radial menu](docs/screenshots/03-radial-menu.jpg) | ![Editor](docs/screenshots/04-editor.jpg) |

| Rendered Markdown preview | Search that flies the camera |
|---|---|
| ![Preview](docs/screenshots/05-editor-preview.jpg) | ![Search](docs/screenshots/07-search.jpg) |

| Calendar | Day view over Temporal Space |
|---|---|
| ![Calendar](docs/screenshots/08-calendar.jpg) | ![Day](docs/screenshots/09-day.jpg) |

| Cinematic lock screen | Settings |
|---|---|
| ![Lock screen](docs/screenshots/15-lock-screen.jpg) | ![Settings](docs/screenshots/13-settings.jpg) |

More views: [task metadata editor](docs/screenshots/06-editor-task.jpg) · [missions](docs/screenshots/10-missions.jpg) · [planetary systems](docs/screenshots/11-projects.jpg) · [universes](docs/screenshots/12-universes.jpg) · [security settings](docs/screenshots/14-settings-security.jpg) · [shortcuts](docs/screenshots/16-shortcuts.jpg).

---

## Highlights

- **Gargantua black hole** — analytic gravitational lensing, photon ring, turbulent accretion disk with Doppler asymmetry, lensed arcs, HDR bloom and filmic tone mapping in a custom `wgpu` renderer. Ships with four palettes: Gargantua (gold), Quasar (blue), Crimson, Monochrome.
- **First launch is just the black hole** — an empty universe shows only the singularity and the subtle hint “Click the singularity”. Cosmic background stars and nebulae emerge as your knowledge base grows; new empty universes start dark again.
- **Radial menu around the black hole** — New Note, New Journal, New Plan, New Task, New Event, Calendar, Search, Missions, Projects, Universes, Settings. No always-visible panels.
- **Stars are documents** — hover a star for title, type and preview; click it and the camera flies in cinematically, opens a translucent floating editor, and returns to the exact previous camera pose when closed.
- **Free spaceflight camera** — orbit, pan, zoom, WASD/QE movement, Shift boost, inertia, smooth flights; travel as far from the black hole as you like (up to 4000 units, with no boundaries).
- **Markdown documents** — source editor with toggleable rendered preview: headings, lists, clickable checklists, tables, code blocks, quotes, images from attachments, and `[[Wikilinks]]` with backlinks. Eleven document types: note, journal, diary, event, task, plan, project, mission, knowledge, list, attachment document.
- **File-first storage** — every document is a `.md` file with YAML frontmatter; SQLite + FTS5 is only a rebuildable index. Your vault remains readable outside QUAZAR.
- **Full task system** — statuses, priorities, deadlines, scheduled dates, checklist subtasks, recurring tasks (daily/weekly/monthly/yearly with intervals and end dates), reminders, project links.
- **Calendar and daily planner** — Monday-first month grid, events with start/end, all-day support, locations, reminders and recurrence, upcoming events, clickable dates, lazy daily journal and plan documents, quick task assignment.
- **Temporal Space** — a band of date stars below the black hole, hidden until you first open Calendar. Past and future occupy different sides and colours; today has a golden ring; events appear as comets near their date.
- **Search that moves the camera** — full-text search with type filters. Choosing a result flies the camera to the star and highlights its gravitational links; a second Enter or click opens it.
- **Gravitational connections** — `[[wikilinks]]` become glowing lines between stars; selecting or hovering a document highlights its connected stars and lines. Renaming a document rewrites links across the vault.
- **Constellations** — custom groups with coloured connecting lines, a Sculta beacon and a floating label; deleting a constellation never deletes documents.
- **Planetary systems** — every project is a Sculta planet in orbit around the black hole; documents assigned to the project cluster around its planet. Completing a project triggers a supernova.
- **Missions** — objectives with editable stages, progress bars and a dedicated overlay.
- **Many universes** — independent vault folders, indexes, palettes, trash and backups. Switch universes from the black hole; each empty universe begins with only a black hole.
- **Living visual effects** — a ring of light when a new star is born, supernovae, approaching-deadline pulses, optional idle dimming of long-unopened stars (30 days by default), a new-year event, and a “Reduce motion” mode.
- **Cinematic app lock** — optional Argon2-protected lock screen with a slowly orbiting black hole, glass password prompt, red pulse/shake on “Access denied”, and a smooth camera return after unlock. Triggers on launch, `Ctrl+L`, or idle timeout (5/15/30/60 min).
- **Original audio** — embedded, offline, 60-second seamless dark ambient loops (“Gargantua” and “Event Horizon”) plus ten cosmic sound effects; volume/mute controls in Settings. Original generated audio only — no copyrighted tracks.
- **Sculta 3D models** — all polygonal models (terran and ringed planets, comet, constellation beacon, portal station, emblem) are generated from parametric `.sculta` sources with Sculta 0.4.7 and embedded as GLB. A black-hole app icon with PNG/SVG variants is included.
- **Strictly offline** — no HTTP client, no listening sockets, no telemetry, no update checks, no cloud or mobile sync, and no AI features.

---

## Quick start

Requirements: Linux x86_64 (tested on Arch Linux with Wayland `vlswm`, Intel HD Graphics 6000, and XWayland fallback), a recent stable Rust toolchain, Vulkan or OpenGL drivers, and the usual `eframe`/`winit`/`rodio` system libraries (`wayland`, `libxkbcommon`, ALSA/PipeWire; `pkg-config` and a C compiler for the bundled SQLite build). Crates are fetched from crates.io at build time; the built application makes **zero** network requests.

```bash
cd ~/QUAZAR
cargo build --release
./target/release/quazar                 # fullscreen borderless (default)
./target/release/quazar --windowed      # 1440×900 window
./target/release/quazar --no-audio      # never open the audio device
```

Install the binary, desktop entry and icons into `~/.local`:

```bash
make install      # binary in ~/.local/bin/quazar, desktop file + icons in ~/.local/share
```

### Development and testing flags

| Flag | Purpose |
|---|---|
| `--windowed` | 1440×900 window instead of fullscreen |
| `--no-audio` | Do not open an audio output device |
| `--demo` | On an empty current universe, seed 36 showcase documents (all types, projects, mission, constellation, events, tasks, journal, attachments) |
| `--scenario <name>` | Testing aid: open a state at startup (`radial`, `search`, `calendar`, `day`, `missions`, `projects`, `universes`, `settings`, `editor`, `help`) |
| `--screenshot <path>` | Render for `--screenshot-delay` seconds, save the frame to PNG and exit |
| `--screenshot-delay <secs>` | Delay before screenshot (default 3.5) |

Example isolated demo run (never touches real user data):

```bash
export XDG_CONFIG_HOME=/tmp/quazar-demo/config XDG_DATA_HOME=/tmp/quazar-demo/data \
       XDG_STATE_HOME=/tmp/quazar-demo/state XDG_CACHE_HOME=/tmp/quazar-demo/cache
mkdir -p "$XDG_CONFIG_HOME" "$XDG_DATA_HOME" "$XDG_STATE_HOME" "$XDG_CACHE_HOME"
./target/release/quazar --windowed --demo --scenario radial \
  --screenshot /tmp/quazar-radial.png --screenshot-delay 4
```

---

## Controls

The full reference is in [`docs/SHORTCUTS.md`](docs/SHORTCUTS.md). The essentials:

- **Left-drag** empty space to orbit · **wheel** zoom · **middle-drag / Shift+drag** pan · **WASD/QE** move · **Shift** boost · **Space** brake · **Home** return to the home view.
- **Click the black hole** for the radial menu. **Hover** a star for its preview; **click** it to fly in and open the editor.
- **Esc** closes the topmost thing. **F3** toggles diagnostics; **F1** shows shortcut help; **F11** toggles fullscreen.
- **Ctrl+E** toggles Markdown source/preview; **Ctrl+S** saves immediately; **Ctrl+F** or `/` opens search; **Ctrl+L** locks the interface when a password is set.

---

## Data, privacy and security

QUAZAR is file-first and offline. By default:

| Path | Contents |
|---|---|
| `~/.config/quazar/config.toml` | Settings, current universe, volumes, quality, optional password hash |
| `~/.local/share/quazar/vaults/<universe>/` | One universe: `docs/*.md`, `attachments/`, `.trash/`, `backups/`, `index.sqlite`, `universe.toml` |
| `~/.local/state/quazar/` | `quazar.log`, UI-only `ui_state.json`, crash logs |
| `~/.cache/quazar/` | Caches |

The project source in `~/QUAZAR` contains no personal data. You can choose another vault root in `config.toml`.

Security properties and explicit limits:

- **No network code and no external launchers**: no HTTP client, no listening sockets, no telemetry, no update check; QUAZAR never opens external programs or links, and external links/images in Markdown are displayed as inert text/placeholders. Reminders are delivered inside the app (toast + pulsing star), not through desktop notifications.
- **Markdown is never executed**: raw HTML is escaped, remote images are never fetched, link schemes are allowlisted.
- **Attachments**: allowlist only (`png`, `jpg`, `jpeg`, `webp`, `gif`, `pdf`, `txt`, `md`, `csv`, `json`), max 25 MB, max 20 per document, rejects symlinks, path traversal, executables and SVG/HTML/JS.
- **Atomic saves and backups**: every write goes through a temp file + `sync_all` + rename; if no backup exists from the last 24 hours, a zip snapshot is created automatically at startup (7 newest daily + up to 4 older weekly keepers), and old snapshots beyond that policy are pruned. Manual “Backup now” lives in Settings → Data and in Universes. A corrupt `index.sqlite` is automatically deleted and rebuilt from Markdown.
- **The password lock is an interface lock, not disk encryption.** The password is stored only as an Argon2id PHC hash in `config.toml`; vault files remain plain Markdown readable outside QUAZAR. Use OS permissions and full-disk encryption if you need at-rest confidentiality.
- **Logs** never contain document titles, bodies, note URLs or password hashes.

More details: [`docs/DATA_FORMAT.md`](docs/DATA_FORMAT.md).

---

## Project layout

```text
~/QUAZAR/
├── Cargo.toml                  workspace (quazar-core + quazar-app)
├── crates/
│   ├── quazar-core/            headless core: model, Markdown, vault, FTS5 index, tasks,
│   │                           calendar, links, search, trash, attachments, backups,
│   │                           import/export, config + Argon2 lock, demo seed (116 tests)
│   └── quazar-app/             eframe 0.31 + egui + wgpu 24 application:
│                               renderer, WGSL shaders, camera, audio, layout, UI, lock screen
│                               (76 tests, including pure helpers, backup rotation, failure paths)
├── assets/
│   ├── models/                 6 Sculta .sculta sources + .glb + previews
│   ├── audio/                  2 ambient loops + 10 SFX (original, generated)
│   └── icons/                  black-hole icon (512/256/128 PNG + SVG)
├── scripts/                    reproducible generators (models, audio, icon, notices)
├── docs/                       plan, questionnaire, architecture, data format, shortcuts, screenshots
├── Makefile, quazar.desktop    install/uninstall + desktop entry
└── README.md, CHANGELOG.md, THIRD_PARTY_NOTICES.md
```

Architecture: [`docs/ARCHITECTURE.md`](docs/ARCHITECTURE.md). Core API: [`crates/quazar-core/API.md`](crates/quazar-core/API.md). Implementation plan and requirements answers: [`docs/plans/`](docs/plans/).

### How the 3D and UI cooperate

- The 3D scene is rendered offscreen in HDR by a custom renderer (`crates/quazar-app/src/render/`): the black hole shader, Sculta GLB planets/comets/beacons, additive stars and link lines, a 4-level bloom pyramid, then ACES tone mapping into an LDR texture that is composited into the egui frame.
- `egui` draws all interaction surfaces — radial menu, floating document window, search palette, calendar/day view, overlays, settings and lock screen — on top of the 3D frame. Nothing persistent is drawn unless the user opens it.
- Dynamic resolution keeps 3D rendering at 60 FPS on the target Intel HD 6000 at 1440×900 on High: the internal 3D resolution scales between 67% and 100% while egui and the final composite remain at native resolution.
- The audio engine uses `rodio` with embedded WAV data; if no audio device is available, the app simply disables sound and keeps running.

---

## Development

```bash
make check          # cargo fmt --check + clippy -D warnings + cargo test --workspace
cargo test -p quazar-core
cargo test -p quazar
cargo build --release -p quazar
python3 scripts/verify_assets.py          # validate GLBs, WAVs, icon
bash scripts/build_all.sh                 # regenerate all assets (Sculta, audio, icon)
python3 scripts/generate_notices.py       # refresh THIRD_PARTY_NOTICES.md
printf '%s' 'password' | cargo run -p quazar-core --example hash_password
```

Requirements for regenerating assets: `sculta` 0.4.7 in `PATH`, Python 3 with numpy and Pillow. The audio loops and SFX are deterministic; no copyrighted samples are used.

---

## Known limitations (v1)

- Markdown editing is **source + togglable preview**, not a WYSIWYG/live-preview editor like Obsidian.
- The app-level password protects only the interface; it does not encrypt the vault on disk.
- No plugins, custom scripts, user themes, persistent per-document version history, or multiple simultaneous document windows.
- Search is full-text (prefix matching) across the current universe; no fuzzy search or search across all universes at once.
- The interface and documentation are English-only; dates use International English formats.
- No AI/LLM features, no cloud or mobile sync, no analytics, no auto-update, no ICS/Notion import, no AppImage/Flatpak/DEB/PKGBUILD packaging (release binary + `make install` only).
- Reminders are in-app only (toast + pulsing star); desktop notifications via D-Bus are not wired up. External links/attachments are never opened in external apps.
- Trash items stay restorable until you press “Empty trash” in Settings → Data; there is no automatic age-based trash purge. A full-universe backup restore is available in the core API (`restore_backup`) and tested, but Settings lists backups and creates them without a one-click restore button in v1.
- Screen-reader support is not a v1 guarantee (keyboard navigation, focus, reduced motion, contrast and UI scaling are implemented; egui/AccessKit integration is best-effort).
- In the rare case that neither Vulkan nor OpenGL is available, QUAZAR shows a clear error instead of a 2D fallback.
- Rendered 3D models are art-directed procedural assets; Sculta studio previews (white background) differ from the in-app lighting.

---

## License

This is a private project; no public license has been chosen. Third-party crates and assets are listed in [`THIRD_PARTY_NOTICES.md`](THIRD_PARTY_NOTICES.md).
