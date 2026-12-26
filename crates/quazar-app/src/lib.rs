//! QUAZAR — a living 3D universe for your personal knowledge.
//!
//! `quazar-core` owns documents, search, tasks, calendar, constellations,
//! config and passwords. This crate renders the 3D galaxy (black hole shader,
//! HDR bloom/composite, stars, lines, Sculta GLB meshes, dynamic resolution),
//! provides the orbit/fly camera and audio engine (Phase A), and layers the
//! on-demand egui interface on top (Phase B): radial menu, Markdown editor,
//! search, calendar/day, missions, projects, universes, settings, lock screen.

pub mod app;
pub mod audio;
pub mod backup_rotation;
pub mod camera;
pub mod format;
pub mod layout;
pub mod markdown_view;
pub mod render;
pub mod scene3d;
pub mod theme;
pub mod ui;
pub mod ui_state;

pub use app::{AppOptions, QuazarApp};
pub use camera::{CameraFrame, CameraInput, CameraPose, OrbitCamera};
pub use scene3d::{MeshInstance, ModelKind, Palette, SceneSnapshot, StarInstance};
