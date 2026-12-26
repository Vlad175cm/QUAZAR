//! Application paths (XDG), global configuration and password hashing.

use std::fmt;
use std::path::{Path, PathBuf};
use std::str::FromStr;

use argon2::password_hash::rand_core::OsRng;
use argon2::password_hash::{PasswordHash, PasswordHasher, PasswordVerifier, SaltString};
use argon2::Argon2;
use serde::{Deserialize, Serialize};

use crate::error::{QuazarError, Result};
use crate::universe::atomic_write;

/// Filesystem locations used by QUAZAR.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Paths {
    pub config_dir: PathBuf,
    pub data_dir: PathBuf,
    pub state_dir: PathBuf,
    pub cache_dir: PathBuf,
}

impl Paths {
    /// Discover XDG paths for the current user:
    /// `~/.config/quazar`, `~/.local/share/quazar`, `~/.local/state/quazar`,
    /// `~/.cache/quazar` (honouring `XDG_*` environment overrides).
    pub fn discover() -> Self {
        if let Some(base) = directories::BaseDirs::new() {
            let state = base
                .state_dir()
                .map(Path::to_path_buf)
                .unwrap_or_else(|| base.data_dir().join("state"));
            return Self {
                config_dir: base.config_dir().join("quazar"),
                data_dir: base.data_dir().join("quazar"),
                state_dir: state.join("quazar"),
                cache_dir: base.cache_dir().join("quazar"),
            };
        }
        let home = std::env::var_os("HOME")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("."));
        Self {
            config_dir: home.join(".config/quazar"),
            data_dir: home.join(".local/share/quazar"),
            state_dir: home.join(".local/state/quazar"),
            cache_dir: home.join(".cache/quazar"),
        }
    }

    /// Build isolated paths rooted at `root` (used by tests and portable
    /// setups): `root/config`, `root/data`, `root/state`, `root/cache`.
    pub fn from_root(root: &Path) -> Self {
        Self {
            config_dir: root.join("config"),
            data_dir: root.join("data"),
            state_dir: root.join("state"),
            cache_dir: root.join("cache"),
        }
    }

    /// Path to the global `config.toml`.
    pub fn config_file(&self) -> PathBuf {
        self.config_dir.join("config.toml")
    }

    /// Default vault root (`<data_dir>/vaults`).
    pub fn vault_root_default(&self) -> PathBuf {
        self.data_dir.join("vaults")
    }

    /// Create the application directories if they do not exist.
    pub fn ensure_dirs(&self) -> Result<()> {
        for dir in [
            &self.config_dir,
            &self.data_dir,
            &self.state_dir,
            &self.cache_dir,
        ] {
            std::fs::create_dir_all(dir)?;
        }
        Ok(())
    }
}

/// Rendering quality preset stored in the global config.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum QualityPreset {
    #[default]
    Auto,
    Low,
    Medium,
    High,
}

impl QualityPreset {
    pub fn as_str(self) -> &'static str {
        match self {
            QualityPreset::Auto => "auto",
            QualityPreset::Low => "low",
            QualityPreset::Medium => "medium",
            QualityPreset::High => "high",
        }
    }
}

impl fmt::Display for QualityPreset {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl FromStr for QualityPreset {
    type Err = QuazarError;

    fn from_str(s: &str) -> Result<Self> {
        match s.trim() {
            "auto" => Ok(QualityPreset::Auto),
            "low" => Ok(QualityPreset::Low),
            "medium" => Ok(QualityPreset::Medium),
            "high" => Ok(QualityPreset::High),
            other => Err(QuazarError::InvalidInput(format!(
                "unknown quality preset: {other}"
            ))),
        }
    }
}

fn default_master_volume() -> f32 {
    0.35
}

fn default_music_volume() -> f32 {
    0.8
}

fn default_sfx_volume() -> f32 {
    0.8
}

fn default_idle_lock_minutes() -> u32 {
    15
}

fn default_star_dimming_days() -> u32 {
    30
}

fn default_camera_speed() -> f32 {
    1.0
}

fn default_camera_fov() -> f32 {
    50.0
}

fn default_ui_scale() -> f32 {
    1.0
}

/// Global application configuration stored in `<config_dir>/config.toml`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AppConfig {
    pub vault_root: PathBuf,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub current_universe: Option<uuid::Uuid>,
    pub quality: QualityPreset,
    pub master_volume: f32,
    pub music_volume: f32,
    pub sfx_volume: f32,
    pub muted: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub password_hash: Option<String>,
    pub idle_lock_minutes: u32,
    pub star_dimming_enabled: bool,
    pub star_dimming_days: u32,
    pub reduce_motion: bool,
    pub show_fps: bool,
    pub camera_speed: f32,
    pub camera_fov: f32,
    pub ui_scale: f32,
    pub backup_enabled: bool,
    pub lock_on_startup: bool,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            vault_root: PathBuf::new(),
            current_universe: None,
            quality: QualityPreset::Auto,
            master_volume: default_master_volume(),
            music_volume: default_music_volume(),
            sfx_volume: default_sfx_volume(),
            muted: false,
            password_hash: None,
            idle_lock_minutes: default_idle_lock_minutes(),
            star_dimming_enabled: true,
            star_dimming_days: default_star_dimming_days(),
            reduce_motion: false,
            show_fps: false,
            camera_speed: default_camera_speed(),
            camera_fov: default_camera_fov(),
            ui_scale: default_ui_scale(),
            backup_enabled: true,
            lock_on_startup: true,
        }
    }
}

impl AppConfig {
    /// Default configuration for the given paths (vault root = `<data_dir>/vaults`).
    pub fn default_for(paths: &Paths) -> Self {
        Self {
            vault_root: paths.vault_root_default(),
            ..Self::default()
        }
    }

    /// Load the config from `<config_dir>/config.toml`, falling back to
    /// defaults when the file is missing or cannot be parsed. Missing fields
    /// use their defaults; unknown fields are ignored. Does not write to disk.
    pub fn load(paths: &Paths) -> Self {
        let file = paths.config_file();
        let Ok(text) = std::fs::read_to_string(&file) else {
            return Self::default_for(paths);
        };
        match toml::from_str::<AppConfig>(&text) {
            Ok(mut cfg) => {
                if cfg.vault_root.as_os_str().is_empty() {
                    cfg.vault_root = paths.vault_root_default();
                }
                cfg
            }
            Err(_) => Self::default_for(paths),
        }
    }

    /// Save the config atomically to `<config_dir>/config.toml`.
    pub fn save(&self, paths: &Paths) -> Result<()> {
        std::fs::create_dir_all(&paths.config_dir)?;
        let text = toml::to_string_pretty(self)?;
        atomic_write(&paths.config_file(), text.as_bytes())
    }

    /// Set a new password. Stores only an Argon2id PHC string; rejects empty
    /// (or whitespace-only) passwords.
    pub fn set_password(&mut self, pw: &str) -> Result<()> {
        if pw.is_empty() || pw.trim().is_empty() {
            return Err(QuazarError::Password(
                "password must not be empty".to_string(),
            ));
        }
        let salt = SaltString::generate(&mut OsRng);
        let hash = Argon2::default()
            .hash_password(pw.as_bytes(), &salt)
            .map_err(|e| QuazarError::Password(format!("failed to hash password: {e}")))?;
        self.password_hash = Some(hash.to_string());
        Ok(())
    }

    /// Verify a password against the stored hash. Returns `false` when no
    /// password is set or the stored hash is malformed.
    pub fn verify_password(&self, pw: &str) -> bool {
        let Some(stored) = self.password_hash.as_deref() else {
            return false;
        };
        let Ok(parsed) = PasswordHash::new(stored) else {
            return false;
        };
        Argon2::default()
            .verify_password(pw.as_bytes(), &parsed)
            .is_ok()
    }

    /// Remove the password (lock screen disabled).
    pub fn clear_password(&mut self) {
        self.password_hash = None;
    }

    /// True when a password hash is configured.
    pub fn has_password(&self) -> bool {
        self.password_hash
            .as_deref()
            .is_some_and(|h| !h.trim().is_empty())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn password_set_verify_clear() {
        let mut cfg = AppConfig::default();
        assert!(!cfg.has_password());
        assert!(!cfg.verify_password("anything"));
        assert!(cfg.set_password("").is_err());
        assert!(cfg.set_password("   ").is_err());
        cfg.set_password("correct horse battery staple").unwrap();
        assert!(cfg.has_password());
        let stored = cfg.password_hash.clone().unwrap();
        assert!(stored.starts_with("$argon2id$"));
        assert!(cfg.verify_password("correct horse battery staple"));
        assert!(!cfg.verify_password("wrong password"));
        cfg.clear_password();
        assert!(!cfg.has_password());
        assert!(!cfg.verify_password("correct horse battery staple"));
        assert!(cfg.password_hash.is_none());
    }

    #[test]
    fn password_tampered_hash_fails() {
        let mut cfg = AppConfig::default();
        cfg.set_password("secret").unwrap();
        let mut tampered = cfg.password_hash.clone().unwrap();
        // Flip a character in the hash payload.
        let last = tampered.pop().unwrap();
        tampered.push(if last == 'A' { 'B' } else { 'A' });
        cfg.password_hash = Some(tampered);
        assert!(!cfg.verify_password("secret"));
        cfg.password_hash = Some("not-a-phc-string".into());
        assert!(!cfg.verify_password("secret"));
    }

    #[test]
    fn config_roundtrip_and_defaults() {
        let dir = tempfile::tempdir().unwrap();
        let paths = Paths::from_root(dir.path());
        assert_eq!(paths.config_file(), dir.path().join("config/config.toml"));
        assert_eq!(paths.vault_root_default(), dir.path().join("data/vaults"));
        let mut cfg = AppConfig::default_for(&paths);
        assert_eq!(cfg.vault_root, paths.vault_root_default());
        cfg.current_universe = Some(uuid::Uuid::new_v4());
        cfg.set_password("hunter2").unwrap();
        cfg.save(&paths).unwrap();
        let loaded = AppConfig::load(&paths);
        assert_eq!(loaded.vault_root, cfg.vault_root);
        assert_eq!(loaded.current_universe, cfg.current_universe);
        assert_eq!(loaded.quality, QualityPreset::Auto);
        assert!((loaded.master_volume - 0.35).abs() < f32::EPSILON);
        assert!(loaded.verify_password("hunter2"));

        // Unknown fields and missing fields are tolerated.
        let custom =
            "vault_root = \"/tmp/custom-vault\"\nquality = \"high\"\nunknown_future_key = 42\n";
        std::fs::write(paths.config_file(), custom).unwrap();
        let loaded = AppConfig::load(&paths);
        assert_eq!(loaded.vault_root, PathBuf::from("/tmp/custom-vault"));
        assert_eq!(loaded.quality, QualityPreset::High);
        assert_eq!(loaded.idle_lock_minutes, 15);
        assert!(loaded.lock_on_startup);

        // Corrupt config falls back to defaults.
        std::fs::write(paths.config_file(), "not = [valid toml").unwrap();
        let loaded = AppConfig::load(&paths);
        assert_eq!(loaded.vault_root, paths.vault_root_default());
    }
}
