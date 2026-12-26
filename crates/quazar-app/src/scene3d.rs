//! Scene description shared between the application (Phase B UI + core) and the
//! wgpu renderer.
//!
//! A [`SceneSnapshot`] is an immutable, self-contained description of one frame
//! of the 3D universe. The app builds it every frame (it is cheap: a handful of
//! vectors) and hands an `Arc<SceneSnapshot>` to the egui-wgpu paint callback.
//!
//! Coordinate system / conventions:
//! - Right-handed, **Y up**, world units are arbitrary ("1 unit ≈ 1 meter"
//!   for models). The black hole sits at the world origin `(0, 0, 0)` and its
//!   accretion disk lies in the `XZ` plane.
//! - Transforms are column-major 4×4 matrices (`Mat4::to_cols_array_2d()`).
//! - All colors are **linear** RGB in `0..=1` (HDR values > 1 are welcome and
//!   feed the bloom pass).
//! - The embedded Sculta models are already Y-up (see `assets/models/*.sculta`):
//!   * planets: unit radius 1.0, poles on ±Y (`planet_ringed` spans ≈ 4.2 units
//!     because of its rings);
//!   * comet: nucleus near the origin, tail extends along **+X**, length ≈ 2.05;
//!   * beacon: crystal axis on +Y, height 1.2, halo radius 0.44;
//!   * portal station: ring lies in the XZ plane, portal axis = +Y, radius 2.0;
//!   * quazar emblem: event horizon sphere radius 1.0, outer diameter ≈ 4.8.
//!
//! See `ModelKind::nominal_radius()` for the approximate bounding radius.

use glam::Mat4;

pub use glam::Vec3;

/// Which embedded Sculta GLB model a [`MeshInstance`] draws.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum ModelKind {
    /// Ocean world (`planet_terran.glb`), unit radius 1.0, poles ±Y.
    PlanetTerran,
    /// Gas giant with rings (`planet_ringed.glb`), radius ≈ 1.0, rings span ≈ 4.2, poles ±Y.
    PlanetRinged,
    /// Event comet (`comet.glb`): nucleus near origin, tail along +X, length ≈ 2.05.
    Comet,
    /// Constellation beacon (`beacon.glb`): slim crystal along +Y, height 1.2.
    Beacon,
    /// Universe portal / relay station (`portal_station.glb`): ring in XZ plane, radius ≈ 2.0.
    PortalStation,
    /// QUAZAR emblem (`quazar_emblem.glb`): black hole sphere + rings, diameter ≈ 4.8.
    QuazarEmblem,
}

impl ModelKind {
    /// Every model kind in stable index order (`index()` returns the position here).
    pub const ALL: [ModelKind; 6] = [
        ModelKind::PlanetTerran,
        ModelKind::PlanetRinged,
        ModelKind::Comet,
        ModelKind::Beacon,
        ModelKind::PortalStation,
        ModelKind::QuazarEmblem,
    ];

    /// Dense index in `0..ModelKind::ALL.len()` used by the renderer.
    pub fn index(self) -> usize {
        match self {
            ModelKind::PlanetTerran => 0,
            ModelKind::PlanetRinged => 1,
            ModelKind::Comet => 2,
            ModelKind::Beacon => 3,
            ModelKind::PortalStation => 4,
            ModelKind::QuazarEmblem => 5,
        }
    }

    /// Human-readable name (also used in diagnostics).
    pub fn label(self) -> &'static str {
        match self {
            ModelKind::PlanetTerran => "Planet (terran)",
            ModelKind::PlanetRinged => "Planet (ringed)",
            ModelKind::Comet => "Comet",
            ModelKind::Beacon => "Beacon",
            ModelKind::PortalStation => "Portal station",
            ModelKind::QuazarEmblem => "QUAZAR emblem",
        }
    }

    /// Embedded GLB file name (for logs / docs).
    pub fn asset_name(self) -> &'static str {
        match self {
            ModelKind::PlanetTerran => "planet_terran.glb",
            ModelKind::PlanetRinged => "planet_ringed.glb",
            ModelKind::Comet => "comet.glb",
            ModelKind::Beacon => "beacon.glb",
            ModelKind::PortalStation => "portal_station.glb",
            ModelKind::QuazarEmblem => "quazar_emblem.glb",
        }
    }

    /// Approximate world-space bounding radius of the unit-scale model.
    /// Multiply by the instance scale to get the on-screen radius.
    pub fn nominal_radius(self) -> f32 {
        match self {
            ModelKind::PlanetTerran => 1.0,
            ModelKind::PlanetRinged => 2.1,
            ModelKind::Comet => 1.05,
            ModelKind::Beacon => 0.62,
            ModelKind::PortalStation => 2.0,
            ModelKind::QuazarEmblem => 2.4,
        }
    }
}

/// Star sprite styles understood by `star.wgsl`.
pub mod star_style {
    /// Document star: hot core, soft halo, 4-point diffraction spikes, twinkles.
    pub const DOCUMENT: f32 = 0.0;
    /// Date / temporal star: softer orb; with `ring > 0.5` draws a crisp "today" ring.
    pub const DATE: f32 = 1.0;
    /// Supernova burst: expanding shockwave ring; `ring` is age `0..1`, `intensity` fades.
    pub const SUPERNOVA: f32 = 2.0;
    /// Hollow ring / pulse marker (portal aura, selection ring, hover marker).
    pub const RING: f32 = 3.0;
    /// Large ultra-soft dust / nebula sprite.
    pub const DUST: f32 = 4.0;
}

/// One instanced additive billboard star / marker.
///
/// - `pos`: world position (the black hole is at the origin).
/// - `size`: world-space billboard half-extent (halo radius); the bright core is
///   ≈ 0.2–0.3 × `size`. Tiny far stars are clamped to a minimum pixel size.
/// - `color`: linear RGB tint; `intensity`: HDR multiplier (1.0 ≈ bright star,
///   values > 1.5 bloom strongly).
/// - `style`: one of [`star_style`] constants (0..=4).
/// - `ring`: style-specific (date: >0.5 adds the crisp outer ring; supernova:
///   age `0..=1`; otherwise unused).
/// - `phase`: `0..1` random phase for twinkle / pulse variation.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
pub struct StarInstance {
    pub pos: [f32; 3],
    pub size: f32,
    pub color: [f32; 3],
    pub intensity: f32,
    pub style: f32,
    pub ring: f32,
    pub phase: f32,
    pub _pad: f32,
}

impl StarInstance {
    /// Create a star with `ring = 0`, `phase = 0`.
    pub fn new(pos: Vec3, size: f32, color: [f32; 3], intensity: f32, style: f32) -> Self {
        Self {
            pos: pos.to_array(),
            size,
            color,
            intensity,
            style,
            ring: 0.0,
            phase: 0.0,
            _pad: 0.0,
        }
    }

    /// Set the style-specific `ring` parameter (supernova age, today ring flag, ...).
    pub fn with_ring(mut self, ring: f32) -> Self {
        self.ring = ring;
        self
    }

    /// Set the twinkle / pulse phase (`0..1`).
    pub fn with_phase(mut self, phase: f32) -> Self {
        self.phase = phase;
        self
    }

    /// Convenience: a document star (style 0).
    pub fn document(pos: Vec3, size: f32, color: [f32; 3], intensity: f32) -> Self {
        Self::new(pos, size, color, intensity, star_style::DOCUMENT)
    }

    /// Convenience: a date / temporal star (style 1); `today = true` adds the ring.
    pub fn date(pos: Vec3, size: f32, color: [f32; 3], intensity: f32, today: bool) -> Self {
        Self::new(pos, size, color, intensity, star_style::DATE).with_ring(if today {
            1.0
        } else {
            0.0
        })
    }

    /// Convenience: a supernova burst (style 2) with `age` in `0..=1`.
    pub fn supernova(pos: Vec3, size: f32, color: [f32; 3], intensity: f32, age: f32) -> Self {
        Self::new(pos, size, color, intensity, star_style::SUPERNOVA).with_ring(age.clamp(0.0, 1.0))
    }

    /// Convenience: a ring / pulse marker (style 3).
    pub fn ring_marker(pos: Vec3, size: f32, color: [f32; 3], intensity: f32) -> Self {
        Self::new(pos, size, color, intensity, star_style::RING)
    }

    /// Convenience: a soft dust / nebula sprite (style 4).
    pub fn dust(pos: Vec3, size: f32, color: [f32; 3], intensity: f32) -> Self {
        Self::new(pos, size, color, intensity, star_style::DUST)
    }
}

/// Vertex of an additive line segment (drawn as `LineList` pairs).
///
/// `color.rgb` is linear RGB, `color.a` is the intensity multiplier: the shader
/// outputs `rgb * a` added to the HDR buffer. Values `a > 1` bloom (highlighted
/// links); `a` around `0.2–0.5` gives faint constellation lines.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
pub struct LineVertex {
    pub pos: [f32; 3],
    pub color: [f32; 4],
}

impl LineVertex {
    pub fn new(pos: Vec3, color: [f32; 3], intensity: f32) -> Self {
        Self {
            pos: pos.to_array(),
            color: [color[0], color[1], color[2], intensity],
        }
    }
}

/// Append one line segment (`a` → `b`) as two consecutive [`LineVertex`]es.
/// Always push pairs so the `LineList` topology stays aligned.
pub fn push_line(out: &mut Vec<LineVertex>, a: Vec3, b: Vec3, color: [f32; 3], intensity: f32) {
    out.push(LineVertex::new(a, color, intensity));
    out.push(LineVertex::new(b, color, intensity));
}

/// One instance of an embedded GLB model.
///
/// - `model`: which [`ModelKind`] to draw.
/// - `transform`: column-major 4×4 model matrix (position / rotation / scale).
/// - `tint`: `rgb` multiplies the material base color, `a` scales the model's
///   baked emissive materials (1.0 = as authored).
/// - `emissive`: `rgb` is an additional instance glow color, `a` its strength
///   (adds `emissive.rgb * emissive.a * (0.5 + 0.5 * base_color)`).
///
/// Opaque; depth-tested and depth-writing so planets occlude stars behind them.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MeshInstance {
    pub model: ModelKind,
    pub transform: [[f32; 4]; 4],
    pub tint: [f32; 4],
    pub emissive: [f32; 4],
}

impl MeshInstance {
    /// Build from a column-major transform; no tint, no extra emissive.
    pub fn from_transform(model: ModelKind, transform: Mat4) -> Self {
        Self {
            model,
            transform: transform.to_cols_array_2d(),
            tint: [1.0, 1.0, 1.0, 1.0],
            emissive: [0.0, 0.0, 0.0, 0.0],
        }
    }

    /// Translate + Y rotation (radians) + uniform scale.
    pub fn from_trs(model: ModelKind, translation: Vec3, rotation_y: f32, scale: f32) -> Self {
        let m = Mat4::from_scale_rotation_translation(
            Vec3::splat(scale),
            glam::Quat::from_rotation_y(rotation_y),
            translation,
        );
        Self::from_transform(model, m)
    }

    /// `rgb` = base color multiplier, `a` = baked-emissive multiplier.
    pub fn with_tint(mut self, rgb: [f32; 3], a: f32) -> Self {
        self.tint = [rgb[0], rgb[1], rgb[2], a];
        self
    }

    /// Extra emissive glow (e.g. `([0.4, 0.8, 1.0], 0.9)` for an energetic comet).
    pub fn with_emissive(mut self, rgb: [f32; 3], strength: f32) -> Self {
        self.emissive = [rgb[0], rgb[1], rgb[2], strength];
        self
    }

    /// The instance transform as a `Mat4`.
    pub fn transform_mat(&self) -> Mat4 {
        Mat4::from_cols_array_2d(&self.transform)
    }
}

/// Color palette for the black hole shader, model lighting and post-processing.
///
/// All colors are linear RGB. Use [`Palette::from_name`] for presets.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Palette {
    /// Hottest inner-disk / photon-ring highlight color.
    pub disk_hot: [f32; 3],
    /// Mid-disk color (also drives the warm key light on models).
    pub disk_mid: [f32; 3],
    /// Cool outer-disk / Doppler-redshifted color.
    pub disk_cool: [f32; 3],
    /// Photon ring / highlight accent color.
    pub ring: [f32; 3],
    /// Deep-space background base radiance (linear, small values ≈ 0.003–0.01).
    pub bg_tint: [f32; 3],
    /// First procedural nebula tint.
    pub nebula_a: [f32; 3],
    /// Second procedural nebula tint.
    pub nebula_b: [f32; 3],
}

impl Palette {
    /// Warm Interstellar-like gold/amber palette (default).
    pub fn gargantua() -> Self {
        Self {
            disk_hot: [1.0, 0.90, 0.72],
            disk_mid: [1.0, 0.52, 0.18],
            disk_cool: [0.58, 0.14, 0.03],
            ring: [1.0, 0.80, 0.52],
            bg_tint: [0.0035, 0.0045, 0.010],
            nebula_a: [0.09, 0.045, 0.22],
            nebula_b: [0.22, 0.11, 0.04],
        }
    }

    /// Electric cyan / blue quasar palette.
    pub fn quasar() -> Self {
        Self {
            disk_hot: [0.86, 0.97, 1.0],
            disk_mid: [0.25, 0.55, 1.0],
            disk_cool: [0.06, 0.12, 0.45],
            ring: [0.70, 0.90, 1.0],
            bg_tint: [0.002, 0.004, 0.011],
            nebula_a: [0.06, 0.16, 0.36],
            nebula_b: [0.16, 0.08, 0.32],
        }
    }

    /// Red / crimson ember palette.
    pub fn crimson() -> Self {
        Self {
            disk_hot: [1.0, 0.86, 0.78],
            disk_mid: [1.0, 0.22, 0.12],
            disk_cool: [0.32, 0.02, 0.05],
            ring: [1.0, 0.55, 0.45],
            bg_tint: [0.008, 0.002, 0.004],
            nebula_a: [0.26, 0.04, 0.07],
            nebula_b: [0.16, 0.05, 0.12],
        }
    }

    /// Silver / monochrome palette (sober, archival).
    pub fn monochrome() -> Self {
        Self {
            disk_hot: [1.0, 0.98, 0.95],
            disk_mid: [0.78, 0.80, 0.86],
            disk_cool: [0.22, 0.24, 0.30],
            ring: [0.95, 0.96, 1.0],
            bg_tint: [0.004, 0.004, 0.005],
            nebula_a: [0.12, 0.13, 0.16],
            nebula_b: [0.08, 0.08, 0.09],
        }
    }

    /// Case-insensitive preset lookup: `"gargantua"`, `"quasar"`, `"crimson"`,
    /// `"monochrome"`. Unknown names fall back to Gargantua.
    pub fn from_name(name: &str) -> Self {
        match name.trim().to_ascii_lowercase().as_str() {
            "quasar" | "cyan" | "blue" => Self::quasar(),
            "crimson" | "ruby" | "red" => Self::crimson(),
            "monochrome" | "mono" | "silver" | "white" => Self::monochrome(),
            "gargantua" | "interstellar" | "gold" | "amber" | "" => Self::gargantua(),
            other => {
                log::warn!("unknown palette '{other}', falling back to Gargantua");
                Self::gargantua()
            }
        }
    }

    /// All presets with their canonical names.
    pub fn presets() -> [(&'static str, Palette); 4] {
        [
            ("Gargantua", Self::gargantua()),
            ("Quasar", Self::quasar()),
            ("Crimson", Self::crimson()),
            ("Monochrome", Self::monochrome()),
        ]
    }
}

/// Everything the renderer needs for one frame. Cheap to clone (`Vec` buffers);
/// wrapped in `Arc` by the app before handing it to the paint callback.
///
/// `Send + Sync + 'static`: safe to share across the egui-wgpu callback boundary.
#[derive(Clone, Debug)]
pub struct SceneSnapshot {
    /// Animation time in seconds (monotonic, drives twinkle, disk rotation, grain).
    pub time: f32,
    /// Camera matrices + viewport for this frame.
    pub camera: CameraFrame,
    /// Color palette (black hole, lighting, post-processing).
    pub palette: Palette,
    /// Background sky density `0..=1` (0 = no procedural stars/nebula, pure deep space).
    pub star_density: f32,
    /// Dynamic resolution scale `0.67..=1.0` applied to the offscreen HDR scene target.
    pub render_scale: f32,
    /// Extra cinematic glow pulse `0..=1` (bloom + breathing brightness; 0 = calm).
    pub temporal_glow: f32,
    /// Lock-screen glow lift `0..=1` (cold rim + slight exposure lift; 0 = off).
    pub lock_glow: f32,
    /// Additive star / marker billboards.
    pub stars: Vec<StarInstance>,
    /// Additive line list vertices (pairs = segments).
    pub lines: Vec<LineVertex>,
    /// Embedded GLB model instances.
    pub meshes: Vec<MeshInstance>,
}

impl Default for SceneSnapshot {
    fn default() -> Self {
        Self {
            time: 0.0,
            camera: CameraFrame::default(),
            palette: Palette::gargantua(),
            star_density: 0.0,
            render_scale: 1.0,
            temporal_glow: 0.0,
            lock_glow: 0.0,
            stars: Vec::new(),
            lines: Vec::new(),
            meshes: Vec::new(),
        }
    }
}

/// Camera matrices passed to the GPU and helper projections for picking.
///
/// Matrices are column-major `[[f32; 4]; 4]` (matching WGSL `mat4x4<f32>`).
/// Clip-space depth is `0..1` (wgpu / `glam::Mat4::perspective_rh`).
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
pub struct CameraFrame {
    /// `proj * view`.
    pub view_proj: [[f32; 4]; 4],
    /// Inverse of `view_proj` (used by the black hole shader for world-space rays).
    pub inv_view_proj: [[f32; 4]; 4],
    /// World → view.
    pub view: [[f32; 4]; 4],
    /// View → clip.
    pub proj: [[f32; 4]; 4],
    /// World-space camera position.
    pub cam_pos: [f32; 3],
    /// Viewport size in physical pixels `[width, height]`.
    pub viewport: [f32; 2],
    /// Vertical field of view in radians.
    pub fov_y: f32,
    /// Smoothed camera motion energy `0..1` (drives subtle disk brightness).
    pub energy: f32,
}

impl Default for CameraFrame {
    fn default() -> Self {
        let identity = Mat4::IDENTITY.to_cols_array_2d();
        Self {
            view_proj: identity,
            inv_view_proj: identity,
            view: identity,
            proj: identity,
            cam_pos: [0.0, 2.35, 19.0],
            viewport: [1440.0, 900.0],
            fov_y: 46.0_f32.to_radians(),
            energy: 0.0,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn star_instance_layout_is_pod_and_compact() {
        assert_eq!(std::mem::size_of::<StarInstance>(), 48);
        assert_eq!(std::mem::size_of::<LineVertex>(), 28);
        let s = StarInstance::document(Vec3::new(1.0, 2.0, 3.0), 0.3, [1.0, 0.8, 0.5], 1.2);
        assert_eq!(s.pos, [1.0, 2.0, 3.0]);
        assert_eq!(s.style, star_style::DOCUMENT);
    }

    #[test]
    fn palette_lookup() {
        assert_eq!(Palette::from_name("QuAsAr"), Palette::quasar());
        assert_eq!(Palette::from_name("crimson"), Palette::crimson());
        assert_eq!(Palette::from_name("monochrome"), Palette::monochrome());
        assert_eq!(Palette::from_name("something"), Palette::gargantua());
        for (name, pal) in Palette::presets() {
            assert_eq!(Palette::from_name(name), pal);
        }
    }

    #[test]
    fn snapshot_is_send_sync_clone() {
        fn assert_traits<T: Send + Sync + Clone + 'static>() {}
        assert_traits::<SceneSnapshot>();
    }

    #[test]
    fn model_kinds_are_densely_indexed() {
        for (i, k) in ModelKind::ALL.iter().enumerate() {
            assert_eq!(k.index(), i);
        }
    }
}
