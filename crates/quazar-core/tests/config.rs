use quazar_core::{AppConfig, Paths, QualityPreset};
use std::fs;
use std::path::PathBuf;

#[test]
fn paths_from_root_and_default_config_values() {
    let tmp = tempfile::tempdir().unwrap();
    let paths = Paths::from_root(tmp.path());
    assert_eq!(paths.config_dir, tmp.path().join("config"));
    assert_eq!(paths.data_dir, tmp.path().join("data"));
    assert_eq!(paths.state_dir, tmp.path().join("state"));
    assert_eq!(paths.cache_dir, tmp.path().join("cache"));
    assert_eq!(paths.config_file(), tmp.path().join("config/config.toml"));
    assert_eq!(paths.vault_root_default(), tmp.path().join("data/vaults"));

    // Loading when no config file exists returns defaults without writing.
    let cfg = AppConfig::load(&paths);
    assert_eq!(cfg.vault_root, paths.vault_root_default());
    assert!(!paths.config_file().exists());
    assert_eq!(cfg.current_universe, None);
    assert_eq!(cfg.quality, QualityPreset::Auto);
    assert_eq!(cfg.master_volume, 0.35);
    assert_eq!(cfg.music_volume, 0.8);
    assert_eq!(cfg.sfx_volume, 0.8);
    assert!(!cfg.muted);
    assert_eq!(cfg.password_hash, None);
    assert_eq!(cfg.idle_lock_minutes, 15);
    assert!(cfg.star_dimming_enabled);
    assert_eq!(cfg.star_dimming_days, 30);
    assert!(!cfg.reduce_motion);
    assert!(!cfg.show_fps);
    assert_eq!(cfg.camera_speed, 1.0);
    assert_eq!(cfg.camera_fov, 50.0);
    assert_eq!(cfg.ui_scale, 1.0);
    assert!(cfg.backup_enabled);
    assert!(cfg.lock_on_startup);
    assert!(!cfg.has_password());

    paths.ensure_dirs().unwrap();
    for dir in [
        &paths.config_dir,
        &paths.data_dir,
        &paths.state_dir,
        &paths.cache_dir,
    ] {
        assert!(dir.is_dir());
    }
}

#[test]
fn config_save_load_password_and_no_plaintext_on_disk() {
    let tmp = tempfile::tempdir().unwrap();
    let paths = Paths::from_root(tmp.path());
    let mut cfg = AppConfig::default_for(&paths);
    cfg.quality = QualityPreset::High;
    cfg.master_volume = 0.5;
    cfg.muted = true;
    cfg.current_universe = Some(uuid::Uuid::new_v4());
    cfg.set_password("correct horse battery staple").unwrap();
    cfg.save(&paths).unwrap();

    let on_disk = fs::read_to_string(paths.config_file()).unwrap();
    assert!(on_disk.contains("$argon2id$"));
    assert!(!on_disk.contains("correct horse battery staple"));
    assert!(on_disk.contains("quality = \"high\""));
    assert!(on_disk.contains("master_volume = 0.5"));

    let loaded = AppConfig::load(&paths);
    assert_eq!(loaded.quality, QualityPreset::High);
    assert_eq!(loaded.master_volume, 0.5);
    assert!(loaded.muted);
    assert_eq!(loaded.current_universe, cfg.current_universe);
    assert!(loaded.has_password());
    assert!(loaded.verify_password("correct horse battery staple"));
    assert!(!loaded.verify_password("wrong password"));
    assert!(!loaded.verify_password(""));
    assert_eq!(loaded.password_hash, cfg.password_hash);

    // Re-setting the password produces a fresh salt/hash.
    let first_hash = loaded.password_hash.clone().unwrap();
    let mut second = loaded.clone();
    second.set_password("correct horse battery staple").unwrap();
    assert_ne!(second.password_hash.as_deref(), Some(first_hash.as_str()));
    assert!(second.verify_password("correct horse battery staple"));

    // Tampered hash fails verification.
    let mut tampered = loaded.clone();
    let mut hash = tampered.password_hash.clone().unwrap();
    let last = hash.pop().unwrap();
    hash.push(if last == 'A' { 'B' } else { 'A' });
    tampered.password_hash = Some(hash);
    assert!(!tampered.verify_password("correct horse battery staple"));

    // Clearing the password saves without a hash and disables verification.
    let mut cleared = loaded.clone();
    cleared.clear_password();
    cleared.save(&paths).unwrap();
    let raw = fs::read_to_string(paths.config_file()).unwrap();
    assert!(!raw.contains("argon2"));
    assert!(!raw.contains("password_hash"));
    let reloaded = AppConfig::load(&paths);
    assert!(!reloaded.has_password());
    assert!(!reloaded.verify_password("correct horse battery staple"));
    assert!(AppConfig::default_for(&paths).set_password("").is_err());
}

#[test]
fn config_ignores_unknown_fields_and_defaults_missing_ones() {
    let tmp = tempfile::tempdir().unwrap();
    let paths = Paths::from_root(tmp.path());
    fs::create_dir_all(&paths.config_dir).unwrap();
    fs::write(
        paths.config_file(),
        "quality = \"low\"\nshow_fps = true\nfuture_setting = \"ignored\"\n",
    )
    .unwrap();
    let cfg = AppConfig::load(&paths);
    assert_eq!(cfg.quality, QualityPreset::Low);
    assert!(cfg.show_fps);
    assert_eq!(cfg.vault_root, paths.vault_root_default());
    assert_eq!(cfg.idle_lock_minutes, 15);
    assert!(cfg.lock_on_startup);

    // An empty vault_root in the file falls back to the default vault root.
    fs::write(paths.config_file(), "vault_root = \"\"\n").unwrap();
    assert_eq!(
        AppConfig::load(&paths).vault_root,
        paths.vault_root_default()
    );

    // A custom vault_root is preserved.
    let custom = tmp.path().join("custom-vaults");
    fs::write(
        paths.config_file(),
        format!("vault_root = {:?}\n", custom.to_string_lossy()),
    )
    .unwrap();
    assert_eq!(AppConfig::load(&paths).vault_root, custom);

    // Corrupt TOML falls back to defaults.
    fs::write(paths.config_file(), "not = [valid").unwrap();
    let fallback = AppConfig::load(&paths);
    assert_eq!(fallback.vault_root, paths.vault_root_default());
    assert_eq!(fallback.quality, QualityPreset::Auto);
    assert_eq!(
        PathBuf::from(&fallback.vault_root),
        paths.vault_root_default()
    );
}
