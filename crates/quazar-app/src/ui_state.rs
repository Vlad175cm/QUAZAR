//! Tiny UI-only state persisted at `<state_dir>/ui_state.json`:
//! first-use hint, last seen year and the last camera pose.
//!
//! Also hosts the pure lock/idle helpers so they can be unit-tested without an
//! egui context.

use std::path::PathBuf;

use quazar_core::Paths;
use serde::{Deserialize, Serialize};

use crate::camera::CameraPose;

/// UI-only state stored as JSON (not part of the vault or global config).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct UiState {
    /// True once the first-use "Click the singularity" hint has been dismissed.
    pub hint_seen: bool,
    /// Last local year seen at startup (used for the new-year burst).
    pub year_last_seen: Option<i32>,
    /// `[target.x, target.y, target.z, yaw, pitch, distance]` (FOV comes from config).
    /// Stored as six floats: the brief's `[f32; 5]` sketch listed six components.
    pub camera: Option<[f32; 6]>,
}

impl UiState {
    pub fn path(paths: &Paths) -> PathBuf {
        paths.state_dir.join("ui_state.json")
    }

    /// Load from disk; a missing or malformed file yields defaults.
    pub fn load(paths: &Paths) -> Self {
        let file = Self::path(paths);
        match std::fs::read_to_string(&file) {
            Ok(text) => match serde_json::from_str::<UiState>(&text) {
                Ok(state) => state,
                Err(err) => {
                    log::warn!("ignoring malformed ui_state.json: {err}");
                    Self::default()
                }
            },
            Err(_) => Self::default(),
        }
    }

    /// Save atomically (temp file + rename) to `<state_dir>/ui_state.json`.
    pub fn save(&self, paths: &Paths) -> std::io::Result<()> {
        std::fs::create_dir_all(&paths.state_dir)?;
        let file = Self::path(paths);
        let tmp = file.with_extension("json.tmp");
        let text = serde_json::to_string_pretty(self)
            .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;
        std::fs::write(&tmp, text)?;
        std::fs::rename(&tmp, &file)?;
        Ok(())
    }

    /// Decode the stored camera pose with the given vertical FOV (degrees).
    pub fn camera_pose(&self, fov_y: f32) -> Option<CameraPose> {
        let c = self.camera?;
        if !c.iter().all(|v| v.is_finite()) {
            return None;
        }
        Some(
            CameraPose {
                target: glam::Vec3::new(c[0], c[1], c[2]),
                yaw: c[3],
                pitch: c[4],
                distance: c[5],
                fov_y,
            }
            .clamped(),
        )
    }

    /// Store a camera pose (FOV is intentionally not persisted; config owns it).
    pub fn set_camera_pose(&mut self, pose: &CameraPose) {
        self.camera = Some([
            pose.target.x,
            pose.target.y,
            pose.target.z,
            pose.yaw,
            pose.pitch,
            pose.distance,
        ]);
    }
}

/// Initial lock state at startup: locked only when a real password hash is
/// configured and `lock_on_startup` is enabled.
pub fn initial_locked(has_password: bool, lock_on_startup: bool) -> bool {
    has_password && lock_on_startup
}

/// Idle auto-lock rule: requires a configured password, an unlocked session,
/// a non-zero timeout and at least that many seconds without input.
pub fn should_idle_lock(
    idle_minutes: u32,
    has_password: bool,
    locked: bool,
    idle_secs: f32,
) -> bool {
    has_password && !locked && idle_minutes > 0 && idle_secs >= idle_minutes as f32 * 60.0
}

/// True when a previously seen year differs from the current local year.
pub fn is_new_year(prev: Option<i32>, current: i32) -> bool {
    matches!(prev, Some(p) if p != current)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ui_state_roundtrip_and_corrupt_fallback() {
        let dir = std::env::temp_dir().join(format!("quazar-ui-state-test-{}", std::process::id()));
        let paths = Paths::from_root(&dir);
        let mut state = UiState {
            hint_seen: true,
            year_last_seen: Some(2026),
            camera: None,
        };
        let pose = CameraPose {
            target: glam::Vec3::new(1.0, 2.0, 3.0),
            yaw: 0.4,
            pitch: 0.2,
            distance: 14.0,
            fov_y: 50.0,
        };
        state.set_camera_pose(&pose);
        state.save(&paths).unwrap();
        let loaded = UiState::load(&paths);
        assert_eq!(loaded, state);
        let decoded = loaded.camera_pose(50.0).unwrap();
        assert!((decoded.distance - 14.0).abs() < 1e-4);
        assert!((decoded.yaw - 0.4).abs() < 1e-6);
        assert_eq!(decoded.fov_y, 50.0);

        std::fs::write(UiState::path(&paths), "{ not json").unwrap();
        assert_eq!(UiState::load(&paths), UiState::default());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn lock_startup_and_idle_rules() {
        assert!(!initial_locked(false, true));
        assert!(!initial_locked(false, false));
        assert!(initial_locked(true, true));
        assert!(!initial_locked(true, false));

        // Idle lock requires a password, unlocked session and timeout > 0.
        assert!(!should_idle_lock(15, false, false, 10_000.0));
        assert!(!should_idle_lock(0, true, false, 10_000.0));
        assert!(!should_idle_lock(15, true, true, 10_000.0));
        assert!(!should_idle_lock(15, true, false, 15.0 * 60.0 - 0.1));
        assert!(should_idle_lock(15, true, false, 15.0 * 60.0));
        assert!(should_idle_lock(5, true, false, 301.0));
    }

    #[test]
    fn new_year_detection() {
        assert!(!is_new_year(None, 2026));
        assert!(!is_new_year(Some(2026), 2026));
        assert!(is_new_year(Some(2025), 2026));
        assert!(is_new_year(Some(2027), 2026));
    }
}
