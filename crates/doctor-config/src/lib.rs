//! Versioned configuration with privacy-preserving defaults.

use doctor_core::DoctorError;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

pub const CONFIG_SCHEMA_VERSION: u32 = 1;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Config {
    pub schema_version: u32,
    pub codex_home: Option<PathBuf>,
    pub sampling: SamplingConfig,
    pub thresholds: ThresholdConfig,
    pub privacy: PrivacyConfig,
    pub agent: AgentConfig,
    pub maintenance: MaintenanceConfig,
    pub adapter: AdapterConfig,
    pub updates: UpdateConfig,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            schema_version: CONFIG_SCHEMA_VERSION,
            codex_home: None,
            sampling: SamplingConfig::default(),
            thresholds: ThresholdConfig::default(),
            privacy: PrivacyConfig::default(),
            agent: AgentConfig::default(),
            maintenance: MaintenanceConfig::default(),
            adapter: AdapterConfig::default(),
            updates: UpdateConfig::default(),
        }
    }
}

impl Config {
    pub fn load(path: Option<&Path>) -> Result<Self, DoctorError> {
        let Some(path) = path.map(Path::to_path_buf).or_else(default_config_path) else {
            return Ok(Self::default());
        };
        if !path.exists() {
            return Ok(Self::default());
        }
        let source = fs::read_to_string(&path)?;
        let config: Self = toml::from_str(&source)
            .map_err(|error| DoctorError::InvalidConfiguration(error.to_string()))?;
        config.validate()?;
        Ok(config)
    }

    pub fn validate(&self) -> Result<(), DoctorError> {
        if self.schema_version != CONFIG_SCHEMA_VERSION {
            return Err(DoctorError::InvalidConfiguration(format!(
                "unsupported config schema version {}",
                self.schema_version
            )));
        }
        if self.sampling.interval_ms < 100 {
            return Err(DoctorError::InvalidConfiguration(
                "sampling.interval_ms must be at least 100".into(),
            ));
        }
        if self.sampling.recent_rows == 0 || self.sampling.recent_rows > 100_000 {
            return Err(DoctorError::InvalidConfiguration(
                "sampling.recent_rows must be in 1..=100000".into(),
            ));
        }
        if self.agent.retention_days == 0 || self.agent.max_total_bytes == 0 {
            return Err(DoctorError::InvalidConfiguration(
                "agent retention and size limits must be non-zero".into(),
            ));
        }
        if self.privacy.include_content {
            return Err(DoctorError::InvalidConfiguration(
                "content collection is not supported by this tool".into(),
            ));
        }
        Ok(())
    }
}

fn default_config_path() -> Option<PathBuf> {
    directories::ProjectDirs::from("org", "community", "codex-log-doctor")
        .map(|directories| directories.config_dir().join("config.toml"))
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct SamplingConfig {
    pub interval_ms: u64,
    pub recent_rows: usize,
    pub busy_timeout_ms: u64,
    pub confirmation_windows: usize,
}

impl Default for SamplingConfig {
    fn default() -> Self {
        Self {
            interval_ms: 1_000,
            recent_rows: 10_000,
            busy_timeout_ms: 50,
            confirmation_windows: 3,
        }
    }
}

impl SamplingConfig {
    #[must_use]
    pub const fn interval(&self) -> Duration {
        Duration::from_millis(self.interval_ms)
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ThresholdConfig {
    pub warning_write_bytes_per_second: f64,
    pub critical_write_bytes_per_second: f64,
    pub database_warning_bytes: u64,
    pub wal_warning_bytes: u64,
    pub freelist_warning_ratio: f64,
    pub trace_info_ratio: f64,
    pub trace_warning_ratio: f64,
    pub trace_critical_ratio: f64,
    pub churn_min_inserts: u64,
    pub churn_min_ratio: f64,
}

impl Default for ThresholdConfig {
    fn default() -> Self {
        Self {
            warning_write_bytes_per_second: 256.0 * 1_024.0,
            critical_write_bytes_per_second: 2.0 * 1_024.0 * 1_024.0,
            database_warning_bytes: 256 * 1_024 * 1_024,
            wal_warning_bytes: 64 * 1_024 * 1_024,
            freelist_warning_ratio: 0.30,
            trace_info_ratio: 0.25,
            trace_warning_ratio: 0.50,
            trace_critical_ratio: 0.75,
            churn_min_inserts: 100,
            churn_min_ratio: 10.0,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct PrivacyConfig {
    pub include_content: bool,
    pub redact_paths: bool,
    pub scan_secrets: bool,
    pub allow_no_redact: bool,
}

impl Default for PrivacyConfig {
    fn default() -> Self {
        Self {
            include_content: false,
            redact_paths: true,
            scan_secrets: true,
            allow_no_redact: false,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct AgentConfig {
    pub history_enabled: bool,
    pub retention_days: u32,
    pub max_daily_bytes: u64,
    pub max_total_bytes: u64,
    pub notification_cooldown_seconds: u64,
}

impl Default for AgentConfig {
    fn default() -> Self {
        Self {
            history_enabled: false,
            retention_days: 7,
            max_daily_bytes: 5 * 1_024 * 1_024,
            max_total_bytes: 50 * 1_024 * 1_024,
            notification_cooldown_seconds: 300,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct MaintenanceConfig {
    pub require_stopped_codex: bool,
    pub require_backup: bool,
    pub purge_batch_rows: usize,
    pub purge_sleep_ms: u64,
    pub backup_directory: Option<PathBuf>,
}

impl Default for MaintenanceConfig {
    fn default() -> Self {
        Self {
            require_stopped_codex: true,
            require_backup: true,
            purge_batch_rows: 5_000,
            purge_sleep_ms: 25,
            backup_directory: None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(default, deny_unknown_fields)]
pub struct AdapterConfig {
    pub supported_fingerprints: Vec<String>,
    pub supported_codex_versions: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(default, deny_unknown_fields)]
pub struct UpdateConfig {
    pub enabled: bool,
}

#[cfg(test)]
#[path = "tests.rs"]
mod tests;
