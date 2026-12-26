# QUAZAR — Architecture

## Overview

QUAZAR is a single-binary offline Linux desktop application written in Rust. It combines a headless knowledge-base core with a custom 3D renderer and an on-demand egui interface.

```
┌─────────────────────────────────────────────────────────────────────┐
│ quazar-app (eframe 0.31 / egui 0.31 / wgpu 24 / winit 0.30)         │
│                                                                     │
│  app.rs ── state, scene snapshot builder, interaction, auto-save    │
│  ui/    ── radial menu, editor, search, calendar/day, missions,     │
│            projects, universes, settings, lock screen, HUD          │
│  layout.rs ─ deterministic positions of stars, planets, dates       │
│  camera.rs ─ orbit/fly camera + smooth transitions                  │
│  scene3d.rs ─ GPU-agnostic scene snapshot (stars/lines/meshes)      │
│  render/  ─ egui_wgpu callback: HDR scene → bloom → LDR composite   │
│  audio.rs ─ rodio loops + SFX (graceful fallback)                   │
└───────────────────────────────┬─────────────────────────────────────┘
                                │
┌───────────────────────────────▼─────────────────────────────────────┐
│ quazar-core (no GPU, no network, no UI)                             │
│  model, markdown, universe, index (SQLite/FTS5), links, search,     │
│  tasks, calendar, constellations, attachments, backup, import/     │
│  export, config, Argon2 lock hash, demo seed                        │
└───────────────────────────────┬─────────────────────────────────────┘
                                │
              XDG filesystem: Markdown vaults + SQLite index
```

## Rendering pipeline

`eframe` owns the window, event loop, wgpu device/queue and the final egui render pass. QUAZAR renders its 3D world offscreen inside an `egui_wgpu::CallbackTrait::prepare` using the command encoder provided by egui-wgpu, then draws the finished LDR frame as a full-screen quad in `paint`.

Per frame, in `prepare`:

1. **Scene pass** → `Rgba16Float` HDR color (scaled by dynamic resolution, 0.67–1.0) + `Depth32Float`.
   - Full-screen **Gargantua shader**: ray from camera through pixel; analytic gravitational lensing (two-segment bent ray), shadow for rays with impact parameter `b < b_crit`, photon ring, procedural turbulent accretion disk with Doppler beaming, lensed top/bottom arcs, palette colors, procedural background starfield/nebula whose density comes from `SceneSnapshot.star_density`.
   - **Meshes** (Sculta GLB models: planets, comets, beacons, portal station) with depth test and write, lit by the black hole as a warm point light at the origin plus cool ambient.
   - **Stars** (instanced billboards, additive, depth-tested, no depth write): document stars, date stars, Today ring, supernova shockwave, pulse rings, dust.
   - **Lines** (additive line list): gravitational links and constellation lines; highlighted links are brighter and bloom.
2. **Bloom chain**: bright-pass/downsample pyramid (half → 1/16) and tent-filter upsample; additive combine with HDR scene.
3. **Composite pass** → native-resolution LDR texture (`Rgba8UnormSrgb` when the egui target is sRGB, else manual gamma). Applies exposure, ACES tone mapping, vignette and subtle film grain/dither.

In `paint`, a tiny full-screen pipeline samples the composite texture into the egui render pass. egui then draws all windows, labels, menus and overlays on top at native resolution.

### Performance strategy

- Target: **≥ 60 FPS at 1440×900 on High** on the Intel HD 6000 development machine.
- The black hole shader avoids ray-marching geodesics: one bent two-segment ray, one or two disk samples, compact 3–4 octave value-noise FBM, cheap cell-hash background stars. The known-working prototype runs ~60 FPS at native resolution on the target GPU.
- Dynamic internal resolution: the app measures real frame rate over a short window; below 57 FPS it steps 3D render scale down by 0.04 (floor 0.67), above 59.2 FPS it recovers up to 1.0. egui and the final composite remain at native resolution, so text stays sharp.
- Bloom runs at reduced resolution with few passes; empty buffers are avoided; targets are recreated only on resize.
- Only visible document entities become GPU instances (hundreds–thousands, not millions); the decorative background is entirely procedural in the shader.

## Scene model and layout

`quazar-app` converts core documents into deterministic scene objects every time data changes:

- **Black hole** at world origin; disk lies in the `y = 0` plane, `r_in = 2.7`, `r_out = 12.5` in shader units. The default camera orbits from `(0, 2.35, 19)` looking at `(0, 0.2, 0)` with 46° vertical FOV.
- **Project planets**: each project document is a Sculta planet at a deterministic angle/radius around the black hole. Documents with `project_id` orbit that planet as a local cluster. Planet completion triggers a supernova star billboard at the planet position.
- **Constellations**: constellation centers are spaced around the upper shell; member documents cluster around the beacon; constellation lines + Sculta beacon mesh mark the group.
- **Document clusters**: remaining documents are grouped by type sector around the black hole (radius 22–36), deterministic from UUID. Color encodes document type.
- **Temporal Space** (only after first opening Calendar/Temporal): dates from `anchor − 30` to `anchor + 90` days sit on a curved temporal band below the black hole (`x` grows from past to future, non-linear compression, today at origin with a gold ring). Events appear as Sculta comets offset above their date star. Past/future use different palette accents; Today pulses.
- **Background density**: `star_density = 1 − exp(−doc_count / 28)` (0 for an empty universe). Empty universe → only the black hole and the first-use hint.
- **Links**: `[[wikilinks]]` resolved by core create scene lines between document stars. When a document is hovered/selected/opened, its linked documents and lines are highlighted.
- **Idle dimming**: if enabled, documents not opened for more than `star_dimming_days` get reduced intensity (configurable, default 30 days). Approaching deadlines (< 48 h) add a pulse. Reduced motion disables pulses/supernova motion/star birth bursts.

## Interaction flow

- The 3D view is drawn first; egui receives input on top. Camera control only reacts when egui does not want pointer/keyboard input, so typing in the editor never moves the camera.
- **Picking**: project document stars, date stars, comets, and the black hole to screen coordinates using the current camera matrices. Hover shows a glass tooltip (title, type, excerpt). Clicking a star stores the current camera pose, flies the camera to the star, opens the floating editor; closing restores the stored pose.
- **Radial menu**: clicking the black hole opens an 11-item animated menu centered on the projected singularity. Actions either create a document and open the editor, or open one of the floating overlays. It is the only global navigation mechanism.
- **Search**: FTS5 results in a floating palette; selecting a result stores camera pose, flies to the star, selects it and highlights linked documents. A second Enter/Open opens the editor.
- **Temporal Space** is hidden until the user first opens Calendar/Temporal; this flips `UniverseMeta.temporal_visible` and saves it.
- **Universes**: switching saves the current universe, opens another vault folder, resets the camera, and plays a portal flash/SFX.
- **Lock screen**: when `AppConfig.password_hash` is set, startup (if lock_on_startup), `Ctrl+L`, or idle timeout locks the UI. The lock screen renders the same 3D scene with a slow cinematic orbit around the black hole, a dim overlay and a centered glass prompt; a failed attempt plays a soft red edge pulse, shakes the card and clears the field, while a successful Argon2 verification fades the UI back in and flies the camera to the saved pose. Pending editor/day buffers are flushed first; if saving fails, locking is aborted so nothing is lost. The vault remains plain Markdown on disk.

## Data flow & persistence

- **Source of truth**: `quazar-core::Universe` loads every `docs/*.md` file (YAML frontmatter + Markdown body), keeps them in memory, and rebuilds the SQLite/FTS5 index on open. Every mutation (`create_doc`, `upsert_doc`, `rename_doc`, `delete_doc`, `complete_task`, attachments, constellations, reminders, etc.) writes the Markdown file atomically and updates the index.
- **Auto-save**: the editor keeps a working copy of the open document; 500 ms after the last edit (or on `Ctrl+S`/close) it calls `upsert_doc`. Pending edits are flushed before closing, switching documents/universes, or locking. If writing fails, the editor stays open with the unsaved buffer and shows a persistent error.
- **Daily docs**: `ensure_daily_doc(date, Journal|Plan)` creates the Markdown file lazily; the Day view opens buffers only when the user types.
- **Attachments**: allowlisted files ≤ 25 MB are copied to `attachments/<doc-uuid>/<sha12>-<name>` and referenced from frontmatter; no symlinks or traversal.
- **Backups**: at startup `quazar-app::backup_rotation` creates a zip snapshot in `backups/` if none exists from the last 24 hours, then prunes older snapshots down to the newest 7 plus the newest snapshot of each of up to 4 older ISO weeks. Manual “Backup now” exists in Settings → Data and Universes. Core provides safe zip-slip/bomb-protected `restore_backup` (covered by tests); the v1 Settings UI creates and lists backups but has no one-click restore button. Import/export of a Markdown folder is available in Settings.
- **Config**: `AppConfig` in `~/.config/quazar/config.toml` (vault root, current universe, quality, volumes, dimming, lock settings, Argon2 hash). Runtime state: logs in `~/.local/state/quazar/`.

## Security & offline guarantees

- No HTTP client, no listening sockets, no telemetry, no update checks, and no external process launching: QUAZAR never calls `xdg-open` or a browser; external links and remote images in Markdown are never opened or fetched. Reminders are in-app (toast + pulsing star), not desktop notifications.
- Markdown preview never executes raw HTML; external resources are not fetched; link schemes are allowlisted.
- Attachments reject symlinks, path traversal (`..`), executables/scripts/SVG/HTML by allowlist; `attachment_path` verifies canonical containment inside the vault.
- Password is only a UI lock (Argon2id PHC hash in config); vault files stay plaintext and readable outside the app (explicit user decision).
- Logs never contain document titles, bodies, URLs from notes, or password hashes.

## Crates

| Crate | Depends on | Responsibility |
|---|---|---|
| `quazar-core` | serde, rusqlite (bundled), pulldown-cmark, argon2, zip, chrono, uuid, sha2, directories | Domain model, Markdown/frontmatter, vault storage, index/search, tasks, calendar, links, attachments, backup, config/password, demo seed |
| `quazar-app` | eframe/egui/wgpu, glam, gltf, rodio, quazar-core | Renderer, shaders, models, audio, camera, layout, UI, lock screen, app state |
