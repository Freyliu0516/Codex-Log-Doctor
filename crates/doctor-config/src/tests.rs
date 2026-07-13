use super::*;

#[test]
fn defaults_are_private_offline_and_read_only() {
    let config = Config::default();
    assert!(!config.privacy.include_content);
    assert!(config.privacy.redact_paths);
    assert!(!config.updates.enabled);
    assert!(config.maintenance.require_stopped_codex);
    assert!(config.maintenance.require_backup);
}

#[test]
fn unknown_keys_are_rejected() {
    let error = toml::from_str::<Config>("schema_version=1\ntelemetry=true")
        .err()
        .map(|value| value.to_string())
        .unwrap_or_default();
    assert!(error.contains("unknown field"));
}

#[test]
fn content_collection_cannot_be_enabled() {
    let mut config = Config::default();
    config.privacy.include_content = true;
    assert!(config.validate().is_err());
}
