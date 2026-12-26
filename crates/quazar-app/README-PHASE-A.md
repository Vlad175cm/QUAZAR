# QUAZAR — Phase A (renderer, camera, audio) integration notes

Phase A delivers the complete 3D rendering stack of `quazar` (package `quazar`,
binary `quazar`) as a runnable eframe 0.31 / egui-wgpu / wgpu 24 application on
the target machine (Intel HD 6000, Wayland, 1440×900). It draws a self-contained
demo universe (Gargantua black hole + Sculta models + stars + lines + bloom)
with an OrbitCamera, embedded audio and a minimal F3 overlay.

**Phase B** replaces the demo scene with `quazar-core` data and adds the real UI.
Everything the renderer, camera and audio engines need is already public; Phase B
should not need to touch `render/`, `shaders/`, `camera.rs`, `audio.rs` or `scene3d.rs`
except for additive extensions.

## Run

```bash
cargo run --release -p quazar -- --windowed   # 1440×900 window (default is borderless fullscreen)
cargo run --release -p quazar -- --no-audio   # do not open an audio device
```

Controls: left-drag orbit · middle-drag or Shift+left-drag pan · wheel zoom ·
WASD / QE move target (Shift ×3, Space brake) · Home fly home · F3 diagnostics ·
F11 fullscreen.

Logs go to stderr (`RUST_LOG`, default `info`): startup lines list GPU adapter,
loaded models and audio state; one `fps=… scale=… render=…×… stars=… lines=… meshes=…`
line per second is emitted at `info`.

## Crate layout

```
crates/quazar-app/
  Cargo.toml                 package `quazar`, lib + bin `quazar`
  README-PHASE-A.md          this file
  src/lib.rs                 public modules + re-exports
  src/main.rs                CLI (--windowed, --no-audio, --help, --version) + eframe launch
  src/app.rs                 QuazarApp (eframe::App), overlay, dynamic resolution, build_demo_snapshot
  src/camera.rs              OrbitCamera, CameraPose, CameraInput, CameraFrame
  src/scene3d.rs             SceneSnapshot, StarInstance, LineVertex, MeshInstance, ModelKind, Palette
  src/audio.rs               AudioEngine, MusicTrack, Sfx
  src/render/mod.rs          SceneRenderer + SceneCallback (egui_wgpu::CallbackTrait)
  src/render/models.rs       embedded GLB parsing → GPU models (+ procedural fallback)
  src/shaders/
    blackhole.wgsl           analytic Gargantua HDR shader (rays from inv_view_proj)
    star.wgsl                additive billboards: 5 styles
    line.wgsl                additive LineList
    mesh.wgsl                lit GLB meshes (BH point light + cool fill + emissive)
    bloom.wgsl               bright pass + 2× downsample
    composite.wgsl           bloom combine → exposure → ACES → vignette → grain/dither → optional gamma
    paint.wgsl               LDR → egui pass blit
```

All models (`assets/models/*.glb`) and audio (`assets/audio/*.wav`) are embedded
with `include_bytes!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../assets/…"))`, so
the installed binary is self-contained. Keep those files in the repo when rebuilding.

## How Phase B draws a frame

1. In `QuazarApp::new` (or any place with `CreationContext`) the `SceneRenderer`
   is created once and inserted into egui's callback resources:

   ```rust
   let rs = cc.wgpu_render_state.as_ref().unwrap();
   let renderer = SceneRenderer::new(&rs.device, &rs.queue, rs.target_format);
   rs.renderer.write().callback_resources.insert(renderer);
   ```

2. Each frame, inside a `CentralPanel` with `Frame::NONE`, add the callback
   **before** any overlay/UI painted in the same layer so UI draws on top:

   ```rust
   let snapshot = Arc::new(SceneSnapshot {
       time,                         // seconds, monotonic
       camera: camera.frame(aspect, viewport_px),
       palette: Palette::from_name("gargantua"),
       star_density: doc_count_density,   // 0..=1 → procedural sky density
       render_scale: self.render_scale,   // 0.67..=1.0 (dynamic resolution)
       temporal_glow,                     // 0..=1 extra pulsing glow
       lock_glow: 0.0,                    // 0..=1 lock-screen rim lift
       stars, lines, meshes,
   });
   ui.painter().add(egui_wgpu::Callback::new_paint_callback(rect, SceneCallback { snapshot }));
   ```

   The callback rect should be the full window (the renderer sizes its offscreen
   targets from egui's screen descriptor; `paint` fills the callback viewport).

3. `SceneCallback::prepare` records scene → bloom (4 mips) → composite into the
   LDR target; `paint` blits the LDR target into egui's render pass. Nothing
   else is required from the app.

`build_demo_snapshot(time, camera_frame, render_scale)` in `app.rs` is the
placeholder to replace with a function that converts core state (documents,
projects, tasks, calendar, universes) into `SceneSnapshot` data. It is isolated
from everything else.

## `SceneSnapshot` semantics

- **Coordinates**: right-handed, Y up, world units ≈ meters. Black hole at
  `(0,0,0)`, accretion disk in the `XZ` plane. Camera default pose looks at
  `(0, 0.2, 0)` from distance 19, pitch 6.5°, FOV 46°, camera y ≈ 2.35.
- **`StarInstance`** (48 bytes, Pod):
  `pos`, `size` (world-space billboard half-extent; bright core ≈ 0.25×size),
  `color` (linear RGB), `intensity` (HDR multiplier), `style` (`star_style::*`),
  `ring` (style-specific), `phase` (`0..1` twinkle/pulse offset), `_pad`.
  - style 0 `DOCUMENT`: hot core + halo + 4-point spikes (twinkles).
  - style 1 `DATE`: soft orb; `ring > 0.5` adds the crisp "today" ring.
  - style 2 `SUPERNOVA`: expanding shockwave; `ring` = age `0..1`, grow `size`
    with age, fade `intensity` (the shader also fades near age 1).
  - style 3 `RING`: hollow pulsing ring/pulse marker (portal aura, selection).
  - style 4 `DUST`: large ultra-soft nebula/dust sprite.
  Helpers: `StarInstance::document/date/supernova/ring_marker/dust`, `.with_phase`, `.with_ring`.
- **`LineVertex`** (28 bytes): `pos`, `color = [r,g,b,intensity]`; shader adds
  `rgb * intensity`. Push pairs with `push_line(&mut lines, a, b, color, intensity)`.
  Faint links use `intensity ≈ 0.2–0.5`; highlighted links `1.2–1.8` bloom.
  Depth-tested `LessEqual` against meshes (planets occlude lines), not written.
- **`MeshInstance`**: `model: ModelKind`, `transform` (column-major mat4),
  `tint` (`rgb` scales base color, `a` scales baked material emissive),
  `emissive` (`rgb` glow color, `a` strength). Helpers:
  `MeshInstance::from_trs(kind, translation, rotation_y, scale)`,
  `from_transform`, `.with_tint(rgb, a)`, `.with_emissive(rgb, strength)`.
  - Models are **Y-up**: planets have poles on ±Y (terran radius 1.0; ringed
    radius 1.0, ring span ≈ 4.2 → `nominal_radius()` 2.1); comet nucleus near
    origin with **tail along +X** (length ≈ 2.05); beacon crystal along +Y
    (height 1.2); portal station ring lies in the **XZ plane** with +Y as the
    portal axis (radius 2.0); emblem outer diameter ≈ 4.8. Use
    `ModelKind::nominal_radius()` for framing/fly-to distances. See `.sculta`
    comments in `assets/models/` for details; no axis correction is needed in
    the renderer.
  - Lit by a warm point light at the black hole (origin, attenuation
    `1/(1+0.015 d²)`) plus weak cool camera/top fill and ambient, and by
    material/instance emissive. Opaque; depth-tested/written.
- **`Palette`**: `gargantua()`, `quasar()`, `crimson()`, `monochrome()`,
  `from_name("gargantua" | "quasar" | "crimson" | "monochrome")` (case-insensitive),
  `presets()`. Colors are linear RGB. `bg_tint` is the deep-space base radiance
  (small: ≈ 0.003–0.01).
- **`star_density`** `0..=1`: 0 disables procedural background stars/nebula
  (pure deep space, shader branches it off); demo uses 0.45.
- **`temporal_glow`** `0..=1`: adds subtle breathing to disk brightness and
  bloom strength; 0 is calm.
- **`lock_glow`** `0..=1`: cold rim lift + slight exposure boost for the lock
  screen; 0 in normal use.
- **`render_scale`**: clamped by the renderer to `0.67..=1.0`; offscreen HDR
  target is `round(screen_px × scale)` (min 2×2), bloom at 1/2, 1/4, 1/8, 1/16
  of that, composite at native resolution.

`SceneSnapshot` is `Clone + Send + Sync + 'static`; wrap it in `Arc` for the callback.

## Camera (`camera.rs`)

```rust
let mut cam = OrbitCamera::home();               // or OrbitCamera::at_pose(pose)
cam.set_viewport(Vec2::new(w_px, h_px));         // physical px, before update()
cam.update(dt, &CameraInput { ..Default::default() }, enabled);
let frame: CameraFrame = cam.frame(aspect, [w_px, h_px]);

let pose = cam.pose();                           // Copy CameraPose { target, yaw, pitch, distance, fov_y }
cam.set_pose(pose);
cam.fly_to(pose, 0.9);                           // smooth flight; manual input cancels it
cam.cancel_flight();
```

- `CameraPose::position()/forward()/right()/up()`, `clamped()`; `HOME_*` constants.
- `CameraInput`: `orbit_delta` / `pan_delta` (pixels this frame), `zoom` (notches,
  + = closer), `move_right` / `move_up` / `move_forward` (`-1..1`), `boost`
  (Shift ×3), `brake` (Space), `home` (fly home). Pass `enabled = false` while a
  UI widget wants the pointer/keyboard; active flights and inertia still advance.
- Picking: `cam.world_to_screen(world, aspect, screen_px) -> Option<ScreenPoint>`
  (top-left pixel origin, `None` behind camera; `ScreenPoint { pos, ndc, depth, in_front }`),
  `cam.screen_ray(pos_px, screen_px) -> (origin, dir)`.
  `cam.frame(...)` gives `view_proj`, `inv_view_proj`, `view`, `proj`, `cam_pos`,
  `viewport`, `fov_y`, `energy`.
- The app's input handling (in `app.rs`) is a good starting point for Phase B:
  use `ui.interact(rect, id, Sense::click_and_drag())` as the background layer
  and drop drags when `resp.hovered()` is false (i.e. pointer over a window).
  Keyboard input is gated on `!ctx.wants_keyboard_input()`.

## Dynamic resolution and diagnostics

`QuazarApp` measures real frame times with `Instant` and closes a 1 s window:
- FPS < 57 → `render_scale = max(0.67, scale − 0.04)`;
- FPS > 59.2 for ≥ 1 s → `render_scale = min(1.0, scale + 0.02)`.
The scale goes into `snapshot.render_scale`; the renderer only recreates
textures when the resulting pixel size changes. F3 shows smoothed FPS, 1 s
average, ms/frame, scale, render/screen size, counts, camera pose, GPU info and
audio state. One FPS log line per second is written at info level.

## Audio (`audio.rs`)

```rust
let mut audio = AudioEngine::new(0.35, 0.85, 0.90, false); // master, music, sfx, muted
audio.is_enabled();                    // false if no output device (graceful fallback)
audio.play_music(MusicTrack::Gargantua);   // loops; EventHorizon also available
audio.stop_music();
audio.sfx(Sfx::Click);                 // Click, Select, Open, Create, Supernova, Portal, Unlock, Deny, Whoosh, Pulse
audio.set_volumes(master, music, sfx);
audio.set_muted(true);
```

Uses rodio 0.23 (`playback`, `wav` features only) on the default output device;
opening failure or panic yields a disabled engine with a warning — the app
continues. Music is a looping `Player` at `master × music`; each SFX is a
detached one-shot `Player` at `master × sfx` (0 when muted). Embedded WAVs:
`ambient_gargantua.wav`, `ambient_event_horizon.wav` + 10 SFX.

## Suggestions for Phase B wiring

- Keep `QuazarApp` as the shell: replace `build_demo_snapshot` calls with a
  `SceneBuilder` fed by core state; keep `self.render_scale`, `self.camera`,
  `self.audio` and add UI windows as separate `egui::Window`/`Area` layers
  (they sit above the `CentralPanel` callback automatically).
- Use `ModelKind` + `MeshInstance` for project planets, mission comets, beacons,
  portal stations and the emblem; `StarInstance` for documents/dates; `push_line`
  for links/constellations.
- Click picking: use `response.clicked()` / `hover_pos` + `world_to_screen` per
  star/mesh (project `StarInstance::pos` and `MeshInstance` translation), or
  `screen_ray` for analytic tests. Open a document → `fly_to` target pose; close
  → `fly_to` previous pose (`cancel_flight` on any manual camera input is automatic).
- Additive extensions (extra snapshot fields, star styles) belong in
  `scene3d.rs` + the matching WGSL; existing fields/behaviour should stay stable.
