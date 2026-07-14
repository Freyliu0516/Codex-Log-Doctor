//! Stable domain model and rate calculations for Codex Log Doctor.

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use std::fmt;
use std::path::PathBuf;
use std::str::FromStr;
use std::time::Duration;

pub const OBSERVATION_SCHEMA_VERSION: u32 = 1;
pub const REPORT_SCHEMA_VERSION: u32 = 1;
pub const MANIFEST_SCHEMA_VERSION: u32 = 1;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "UPPERCASE")]
pub enum LogLevel {
    Trace,
    Debug,
    Info,
    Warn,
    Error,
    Unknown,
}

impl LogLevel {
    #[must_use]
    pub const fn is_trace(self) -> bool {
        matches!(self, Self::Trace)
    }
}

impl FromStr for LogLevel {
    type Err = std::convert::Infallible;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        Ok(match value.trim().to_ascii_uppercase().as_str() {
            "TRACE" => Self::Trace,
            "DEBUG" => Self::Debug,
            "INFO" => Self::Info,
            "WARN" | "WARNING" => Self::Warn,
            "ERROR" => Self::Error,
            _ => Self::Unknown,
        })
    }
}

impl fmt::Display for LogLevel {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let value = match self {
            Self::Trace => "TRACE",
            Self::Debug => "DEBUG",
            Self::Info => "INFO",
            Self::Warn => "WARN",
            Self::Error => "ERROR",
            Self::Unknown => "UNKNOWN",
        };
        formatter.write_str(value)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct RedactedString(pub String);

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EnvironmentSummary {
    pub os: String,
    pub architecture: String,
    pub tool_version: String,
    pub codex_version: Option<String>,
    pub history_enabled: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Observation {
    pub schema_version: u32,
    pub timestamp: DateTime<Utc>,
    pub codex_home: PathBuf,
    pub process_samples: Vec<ProcessSample>,
    pub database: DatabaseSample,
    pub environment: EnvironmentSummary,
    pub skipped_sample: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProcessSample {
    pub pid: u32,
    pub executable_hash: String,
    pub started_at: Option<DateTime<Utc>>,
    pub read_bytes_total: Option<u64>,
    pub write_bytes_total: Option<u64>,
    pub cpu_time_ms: Option<u64>,
    pub rss_bytes: Option<u64>,
    pub opens_database: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DatabaseSample {
    pub path: PathBuf,
    pub database_bytes: u64,
    pub wal_bytes: u64,
    pub shm_bytes: u64,
    pub page_size: Option<u64>,
    pub page_count: Option<u64>,
    pub freelist_count: Option<u64>,
    pub max_log_id: Option<i64>,
    pub recent_rows: Vec<RowMetadata>,
    pub schema_fingerprint: String,
    pub schema_supported: bool,
    pub journal_mode: Option<String>,
}

impl DatabaseSample {
    #[must_use]
    pub fn empty(path: PathBuf) -> Self {
        Self {
            path,
            database_bytes: 0,
            wal_bytes: 0,
            shm_bytes: 0,
            page_size: None,
            page_count: None,
            freelist_count: None,
            max_log_id: None,
            recent_rows: Vec::new(),
            schema_fingerprint: String::new(),
            schema_supported: false,
            journal_mode: None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RowMetadata {
    pub id: i64,
    pub timestamp: i64,
    pub level: LogLevel,
    pub target: RedactedString,
    pub estimated_bytes: Option<u64>,
    pub has_thread_id: bool,
    pub has_process_uuid: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum FindingCode {
    TraceDominant,
    WriteRateHigh,
    InsertDeleteChurn,
    WalGrowth,
    DatabaseOversized,
    FreePageBloat,
    RetentionUndocumented,
    RustLogIneffective,
    MultipleWriters,
    SqliteLockContention,
    UnsupportedSchema,
    GuardTriggerActive,
    MaintenanceRequired,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Severity {
    Info,
    Warning,
    Critical,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Confidence {
    Low,
    Medium,
    High,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Evidence {
    pub metric: String,
    pub value: f64,
    pub unit: String,
    pub note: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Action {
    pub command: String,
    pub description: String,
    pub writes_data: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Finding {
    pub code: FindingCode,
    pub severity: Severity,
    pub confidence: Confidence,
    pub title: String,
    pub evidence: Vec<Evidence>,
    pub remediation: Vec<Action>,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct RateDelta {
    pub elapsed: Duration,
    pub read_bytes: Option<u64>,
    pub write_bytes: Option<u64>,
    pub read_bytes_per_second: Option<f64>,
    pub write_bytes_per_second: Option<f64>,
    pub counter_reset: bool,
    pub process_restarted: bool,
}

#[must_use]
pub fn calculate_rate_delta(
    before: &ProcessSample,
    after: &ProcessSample,
    elapsed: Duration,
) -> RateDelta {
    let process_restarted = before.pid != after.pid || before.started_at != after.started_at;
    let read_bytes = monotonic_delta(before.read_bytes_total, after.read_bytes_total);
    let write_bytes = monotonic_delta(before.write_bytes_total, after.write_bytes_total);
    let counter_reset = !process_restarted
        && (counter_decreased(before.read_bytes_total, after.read_bytes_total)
            || counter_decreased(before.write_bytes_total, after.write_bytes_total));
    let seconds = elapsed.as_secs_f64();
    let rate = |value: Option<u64>| {
        if seconds > 0.0 {
            value.map(|bytes| u64_as_f64(bytes) / seconds)
        } else {
            None
        }
    };

    RateDelta {
        elapsed,
        read_bytes: (!process_restarted).then_some(read_bytes).flatten(),
        write_bytes: (!process_restarted).then_some(write_bytes).flatten(),
        read_bytes_per_second: (!process_restarted).then_some(rate(read_bytes)).flatten(),
        write_bytes_per_second: (!process_restarted).then_some(rate(write_bytes)).flatten(),
        counter_reset,
        process_restarted,
    }
}

fn monotonic_delta(before: Option<u64>, after: Option<u64>) -> Option<u64> {
    before
        .zip(after)
        .and_then(|(left, right)| right.checked_sub(left))
}

fn counter_decreased(before: Option<u64>, after: Option<u64>) -> bool {
    before.zip(after).is_some_and(|(left, right)| right < left)
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct ActivityDelta {
    pub insert_delta: u64,
    pub retained_delta: i64,
    pub churn_ratio: f64,
    pub database_bytes_delta: i64,
    pub wal_bytes_delta: i64,
}

#[must_use]
pub fn calculate_activity_delta(before: &DatabaseSample, after: &DatabaseSample) -> ActivityDelta {
    let insert_delta = before
        .max_log_id
        .zip(after.max_log_id)
        .and_then(|(left, right)| right.checked_sub(left))
        .and_then(|value| u64::try_from(value).ok())
        .unwrap_or(0);
    let retained_delta = i64::try_from(after.recent_rows.len()).unwrap_or(i64::MAX)
        - i64::try_from(before.recent_rows.len()).unwrap_or(i64::MAX);
    let churn_ratio = u64_as_f64(insert_delta) / i64_as_f64(retained_delta.max(1));

    ActivityDelta {
        insert_delta,
        retained_delta,
        churn_ratio,
        database_bytes_delta: signed_delta(before.database_bytes, after.database_bytes),
        wal_bytes_delta: signed_delta(before.wal_bytes, after.wal_bytes),
    }
}

fn signed_delta(before: u64, after: u64) -> i64 {
    let delta = i128::from(after) - i128::from(before);
    i64::try_from(delta).unwrap_or(if delta.is_negative() {
        i64::MIN
    } else {
        i64::MAX
    })
}

#[allow(clippy::cast_precision_loss)]
fn u64_as_f64(value: u64) -> f64 {
    value as f64
}

#[allow(clippy::cast_precision_loss)]
fn i64_as_f64(value: i64) -> f64 {
    value as f64
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OperationPlan {
    pub schema_version: u32,
    pub operation: String,
    pub database: PathBuf,
    pub codex_running: bool,
    pub schema_supported: bool,
    pub backup_destination: Option<PathBuf>,
    pub estimated_reclaimed_bytes: Option<u64>,
    pub steps: Vec<PlanStep>,
    pub rollback_available: bool,
    pub refusal_reasons: Vec<String>,
}

impl OperationPlan {
    #[must_use]
    pub fn can_apply(&self) -> bool {
        !self.codex_running && self.schema_supported && self.refusal_reasons.is_empty()
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlanStep {
    pub number: u32,
    pub description: String,
    pub mutates_data: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(i32)]
pub enum ExitCode {
    Healthy = 0,
    Findings = 2,
    UnsupportedSchema = 3,
    Busy = 4,
    UnsafeToModify = 5,
    InvalidConfiguration = 6,
    InternalError = 10,
}

#[derive(Debug, thiserror::Error)]
pub enum DoctorError {
    #[error("operation refused: {0}")]
    Refused(String),
    #[error("resource is busy: {0}")]
    Busy(String),
    #[error("unsupported schema: {0}")]
    UnsupportedSchema(String),
    #[error("invalid configuration: {0}")]
    InvalidConfiguration(String),
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
    #[error("serialization error: {0}")]
    Serialization(#[from] serde_json::Error),
    #[error("internal error: {0}")]
    Internal(String),
}

#[cfg(test)]
#[path = "tests.rs"]
mod tests;
