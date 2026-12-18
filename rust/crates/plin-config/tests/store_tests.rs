use std::fs;
use std::os::unix::fs::{symlink, PermissionsExt};
use std::path::Path;

use plin_config::{
    snapshot_path, Config, ConfigError, ConfigStore, ConfigStoreError, LoadedConfig,
};

fn config_with_playfield_volume(volume: u8) -> Config {
    let mut config = Config::example();
    config
        .profiles
        .get_mut("cabinet")
        .unwrap()
        .audio
        .volume
        .playfield = volume;
    config
}

fn mode_0644(path: &Path) -> u32 {
    fs::metadata(path).unwrap().permissions().mode() & 0o777
}

fn only_file_names(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir(dir)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
}

#[test]
fn save_atomic_writes_active_and_keeps_previous_valid_snapshot() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("config.toml");
    let backup = snapshot_path(&path);
    assert_eq!(backup, dir.path().join("config.toml.bak"));

    let v1 = config_with_playfield_volume(80);
    ConfigStore::save_atomic(&path, &v1).unwrap();
    assert_eq!(mode_0644(&path), 0o644);
    assert!(!backup.exists(), "first save has no previous snapshot");
    assert_eq!(only_file_names(dir.path()), vec!["config.toml"]);
    let loaded: LoadedConfig = ConfigStore::load_with_recovery(&path).unwrap();
    assert_eq!(loaded.config, v1);
    assert!(!loaded.was_recovered());
    assert!(loaded.recovery_warning.is_none());
    assert!(loaded.recovered_from.is_none());

    let v2 = config_with_playfield_volume(55);
    ConfigStore::save_atomic(&path, &v2).unwrap();
    assert_eq!(mode_0644(&path), 0o644);
    assert_eq!(mode_0644(&backup), 0o644);
    assert_eq!(
        only_file_names(dir.path()),
        vec!["config.toml", "config.toml.bak"]
    );

    let active = Config::load_strict(&path).unwrap();
    assert_eq!(active, v2);
    let snapshot = Config::load_strict(&backup).unwrap();
    assert_eq!(snapshot, v1);

    let loaded = ConfigStore::load_with_recovery(&path).unwrap();
    assert_eq!(loaded.config, v2);
    assert!(loaded.recovery_warning.is_none());
}

#[test]
fn save_atomic_rejects_invalid_config_without_writing() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("config.toml");
    let valid = config_with_playfield_volume(70);
    ConfigStore::save_atomic(&path, &valid).unwrap();

    let mut invalid = valid.clone();
    invalid.schema = 2;
    let error = ConfigStore::save_atomic(&path, &invalid).unwrap_err();
    assert_eq!(error.kind(), "validation");
    assert_eq!(Config::load_strict(&path).unwrap(), valid);
    assert!(!snapshot_path(&path).exists());
}

#[test]
fn recovers_from_malformed_active_file_with_warning() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("config.toml");
    let backup = snapshot_path(&path);
    let v1 = config_with_playfield_volume(81);
    let v2 = config_with_playfield_volume(82);
    ConfigStore::save_atomic(&path, &v1).unwrap();
    ConfigStore::save_atomic(&path, &v2).unwrap();

    let corrupt = "schema = 1\n[profiles.cabinet\n";
    fs::write(&path, corrupt).unwrap();
    let loaded = ConfigStore::load_with_recovery(&path).unwrap();
    assert_eq!(loaded.config, v1);
    assert!(loaded.was_recovered());
    let warning = loaded.recovery_warning.as_deref().unwrap();
    assert!(warning.contains("recovered"), "{warning}");
    assert!(warning.contains("snapshot"), "{warning}");
    assert!(warning.contains("warning"), "{warning}");
    assert_eq!(loaded.recovered_from.as_deref(), Some(backup.as_path()));
    // Loads are read-only: the corrupt active file remains until a save/repair.
    assert_eq!(fs::read_to_string(&path).unwrap(), corrupt);
}

#[test]
fn recovers_from_truncated_active_file() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("config.toml");
    let v1 = config_with_playfield_volume(40);
    let v2 = config_with_playfield_volume(41);
    ConfigStore::save_atomic(&path, &v1).unwrap();
    ConfigStore::save_atomic(&path, &v2).unwrap();

    let active_text = fs::read_to_string(&path).unwrap();
    let truncated = &active_text[..active_text.len() / 2];
    fs::write(&path, truncated).unwrap();
    let loaded = ConfigStore::load_with_recovery(&path).unwrap();
    assert_eq!(loaded.config, v1);
    assert!(loaded.recovery_warning.unwrap().contains("recovered"));
}

#[test]
fn recovers_from_semantically_invalid_active_file() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("config.toml");
    let v1 = config_with_playfield_volume(42);
    let v2 = config_with_playfield_volume(43);
    ConfigStore::save_atomic(&path, &v1).unwrap();
    ConfigStore::save_atomic(&path, &v2).unwrap();

    let text = fs::read_to_string(&path).unwrap();
    let corrupted = text.replacen("schema = 1", "schema = 99", 1);
    assert_ne!(text, corrupted);
    fs::write(&path, corrupted).unwrap();

    let loaded = ConfigStore::load_with_recovery(&path).unwrap();
    assert_eq!(loaded.config, v1);
    assert!(loaded
        .recovery_warning
        .unwrap()
        .contains("unsupported schema 99"));
}

#[test]
fn corrupt_active_without_snapshot_is_an_error() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("config.toml");
    fs::write(&path, "not = [valid toml").unwrap();
    let error = ConfigStore::load_with_recovery(&path).unwrap_err();
    assert_eq!(error.kind(), "toml");
    assert!(matches!(
        error,
        ConfigStoreError::Config(ConfigError::Toml { .. })
    ));
}

#[test]
fn missing_active_is_an_error() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("config.toml");
    let error = ConfigStore::load_with_recovery(&path).unwrap_err();
    assert_eq!(error.kind(), "io");
}

#[test]
fn corrupt_snapshot_reports_recovery_failure() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("config.toml");
    let backup = snapshot_path(&path);
    ConfigStore::save_atomic(&path, &config_with_playfield_volume(60)).unwrap();
    ConfigStore::save_atomic(&path, &config_with_playfield_volume(61)).unwrap();
    fs::write(&path, "broken active").unwrap();
    fs::write(&backup, "broken backup").unwrap();

    let error = ConfigStore::load_with_recovery(&path).unwrap_err();
    assert_eq!(error.kind(), "recovery_failed");
    assert!(matches!(error, ConfigStoreError::RecoveryFailed { .. }));
    let message = error.to_string();
    assert!(message.contains("config.toml"), "{message}");
    assert!(message.contains("config.toml.bak"), "{message}");
}

#[test]
fn saving_over_corrupt_active_preserves_last_valid_snapshot() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("config.toml");
    let backup = snapshot_path(&path);
    let v1 = config_with_playfield_volume(30);
    let v2 = config_with_playfield_volume(31);
    let v3 = config_with_playfield_volume(32);
    ConfigStore::save_atomic(&path, &v1).unwrap();
    ConfigStore::save_atomic(&path, &v2).unwrap();
    fs::write(&path, "corrupt active").unwrap();

    ConfigStore::save_atomic(&path, &v3).unwrap();
    assert_eq!(Config::load_strict(&path).unwrap(), v3);
    assert_eq!(Config::load_strict(&backup).unwrap(), v1);

    let loaded = ConfigStore::load_with_recovery(&path).unwrap();
    assert_eq!(loaded.config, v3);
    assert!(loaded.recovery_warning.is_none());
}

#[test]
fn symlink_config_paths_are_rejected() {
    let dir = tempfile::tempdir().unwrap();
    let victim = dir.path().join("victim.toml");
    let victim_data = Config::example().to_toml_string().unwrap();
    fs::write(&victim, &victim_data).unwrap();

    let link = dir.path().join("config.toml");
    symlink(&victim, &link).unwrap();

    let load_error = ConfigStore::load_with_recovery(&link).unwrap_err();
    assert_eq!(load_error.kind(), "symlink");
    assert!(matches!(
        load_error,
        ConfigStoreError::Config(ConfigError::SymlinkRejected { .. })
    ));

    let save_error =
        ConfigStore::save_atomic(&link, &config_with_playfield_volume(10)).unwrap_err();
    assert_eq!(save_error.kind(), "symlink");
    assert_eq!(fs::read_to_string(&victim).unwrap(), victim_data);
}

#[test]
fn symlink_snapshot_paths_are_rejected() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("config.toml");
    let backup = snapshot_path(&path);
    let victim = dir.path().join("victim.toml");
    fs::write(&victim, "victim").unwrap();

    let v1 = config_with_playfield_volume(20);
    ConfigStore::save_atomic(&path, &v1).unwrap();
    symlink(&victim, &backup).unwrap();

    let save_error =
        ConfigStore::save_atomic(&path, &config_with_playfield_volume(21)).unwrap_err();
    assert_eq!(save_error.kind(), "symlink");
    assert_eq!(fs::read_to_string(&victim).unwrap(), "victim");
    assert_eq!(Config::load_strict(&path).unwrap(), v1);

    let load_error = ConfigStore::load_with_recovery(&path).unwrap_err();
    assert_eq!(load_error.kind(), "symlink");
    assert_eq!(fs::read_to_string(&victim).unwrap(), "victim");
}

#[test]
fn save_rejects_non_regular_active_path() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("config.toml");
    fs::create_dir(&path).unwrap();
    let error = ConfigStore::save_atomic(&path, &Config::example()).unwrap_err();
    assert!(matches!(
        error,
        ConfigStoreError::Config(ConfigError::InvalidPath { .. })
    ));
    let error = ConfigStore::load_with_recovery(&path).unwrap_err();
    assert_eq!(error.kind(), "invalid_path");
}
