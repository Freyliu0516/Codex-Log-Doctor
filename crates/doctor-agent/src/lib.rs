//! Low-overhead sampler and opt-in, bounded per-minute history.

use chrono::{DateTime, Datelike, Utc};
use doctor_config::Config;
use doctor_core::{
    ActivityDelta, DoctorError, EnvironmentSummary, Finding, OBSERVATION_SCHEMA_VERSION,
    Observation, RateDelta, calculate_activity_delta, calculate_rate_delta,
};
use doctor_os::{ProcessCollector, sample_files};
use doctor_policy::Analyzer;
use doctor_sqlite::{SafeReader, SupportedSchemaRegistry};
use serde::{Deserialize, Serialize};
use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Instant;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MinuteRecord {
    pub schema_version: u32,
    pub timestamp: DateTime<Utc>,
    pub database_bytes: u64,
    pub wal_bytes: u64,
    pub max_log_id: Option<i64>,
    pub process_write_bytes_total: Option<u64>,
    pub findings: Vec<Finding>,
    pub skipped: bool,
}

#[derive(Debug, Clone)]
pub struct HistoryStore {
    root: PathBuf,
    retention_days: u32,
    max_daily_bytes: u64,
    max_total_bytes: u64,
}

impl HistoryStore {
    #[must_use]
    pub fn new(root: PathBuf, config: &doctor_config::AgentConfig) -> Self {
        Self {
            root,
            retention_days: config.retention_days,
            max_daily_bytes: config.max_daily_bytes,
            max_total_bytes: config.max_total_bytes,
        }
    }

    pub fn write(&self, record: &MinuteRecord) -> Result<PathBuf, DoctorError> {
        let day = format!(
            "{:04}-{:02}-{:02}",
            record.timestamp.year(),
            record.timestamp.month(),
            record.timestamp.day()
        );
        let directory = self.root.join(day);
        fs::create_dir_all(&directory)?;
        let path = directory.join(record.timestamp.format("%H%M.json.zst").to_string());
        let temporary = path.with_extension("zst.partial");
        let bytes = serde_json::to_vec(record)?;
        let compressed = zstd::stream::encode_all(bytes.as_slice(), 3)
            .map_err(|error| DoctorError::Internal(format!("zstd error: {error}")))?;
        let mut file = File::create(&temporary)?;
        file.write_all(&compressed)?;
        file.sync_all()?;
        fs::rename(&temporary, &path)?;
        self.enforce_budgets()?;
        Ok(path)
    }

    fn enforce_budgets(&self) -> Result<(), DoctorError> {
        let mut files = collect_history_files(&self.root)?;
        files.sort_by_key(|(path, _)| path.clone());
        let now = std::time::SystemTime::now();
        let retention = std::time::Duration::from_secs(u64::from(self.retention_days) * 86_400);
        for (path, _) in &files {
            if fs::metadata(path)
                .and_then(|metadata| metadata.modified())
                .ok()
                .and_then(|modified| now.duration_since(modified).ok())
                .is_some_and(|age| age > retention)
            {
                fs::remove_file(path)?;
            }
        }
        files = collect_history_files(&self.root)?;
        files.sort_by_key(|(path, _)| path.clone());
        trim_to_limit(&mut files, self.max_total_bytes)?;
        for entry in fs::read_dir(&self.root).into_iter().flatten().flatten() {
            if entry.path().is_dir() {
                let mut daily = collect_history_files(&entry.path())?;
                daily.sort_by_key(|(path, _)| path.clone());
                trim_to_limit(&mut daily, self.max_daily_bytes)?;
            }
        }
        Ok(())
    }
}

fn collect_history_files(root: &Path) -> Result<Vec<(PathBuf, u64)>, DoctorError> {
    if !root.exists() {
        return Ok(Vec::new());
    }
    let mut output = Vec::new();
    for entry in fs::read_dir(root)? {
        let entry = entry?;
        let path = entry.path();
        if path.is_dir() {
            output.extend(collect_history_files(&path)?);
        } else if path.extension().and_then(|value| value.to_str()) == Some("zst") {
            output.push((path, entry.metadata()?.len()));
        }
    }
    Ok(output)
}

fn trim_to_limit(files: &mut [(PathBuf, u64)], limit: u64) -> Result<(), DoctorError> {
    let mut total = files.iter().map(|(_, bytes)| bytes).sum::<u64>();
    for (path, bytes) in files.iter() {
        if total <= limit {
            break;
        }
        fs::remove_file(path)?;
        total = total.saturating_sub(*bytes);
    }
    Ok(())
}

pub fn observe(
    database: &Path,
    codex_home: PathBuf,
    config: &Config,
    collector: &mut ProcessCollector,
) -> Result<(Observation, Vec<Finding>), DoctorError> {
    let observation = collect_observation(database, codex_home, config, collector)?;
    let analyzer = Analyzer::new(
        config.thresholds.clone(),
        config.sampling.confirmation_windows,
    );
    let findings = analyzer.analyze_snapshot(
        &observation.database,
        observation
            .process_samples
            .iter()
            .filter(|process| process.opens_database)
            .count(),
        std::env::var("RUST_LOG").is_ok_and(|value| value.eq_ignore_ascii_case("warn")),
        observation.skipped_sample,
    );
    Ok((observation, findings))
}

#[derive(Debug)]
pub struct Monitor {
    collector: ProcessCollector,
    analyzer: Analyzer,
    previous: Option<(Observation, Instant)>,
}

impl Monitor {
    #[must_use]
    pub fn new(config: &Config) -> Self {
        Self {
            collector: ProcessCollector::default(),
            analyzer: Analyzer::new(
                config.thresholds.clone(),
                config.sampling.confirmation_windows,
            ),
            previous: None,
        }
    }

    pub fn sample(
        &mut self,
        database: &Path,
        codex_home: PathBuf,
        config: &Config,
    ) -> Result<(Observation, Vec<Finding>), DoctorError> {
        let sampled_at = Instant::now();
        let observation = collect_observation(database, codex_home, config, &mut self.collector)?;
        let mut findings = self.analyzer.analyze_snapshot(
            &observation.database,
            observation
                .process_samples
                .iter()
                .filter(|process| process.opens_database)
                .count(),
            std::env::var("RUST_LOG").is_ok_and(|value| value.eq_ignore_ascii_case("warn")),
            observation.skipped_sample,
        );
        if let Some((previous, previous_at)) = &self.previous {
            let elapsed = sampled_at.duration_since(*previous_at);
            let (rate, activity) = if observation.skipped_sample || previous.skipped_sample {
                (reset_rate(elapsed), empty_activity())
            } else {
                (
                    highest_process_rate(previous, &observation, elapsed),
                    calculate_activity_delta(&previous.database, &observation.database),
                )
            };
            findings.extend(self.analyzer.analyze_window(&rate, &activity));
        }
        self.previous = Some((observation.clone(), sampled_at));
        Ok((observation, findings))
    }
}

fn collect_observation(
    database: &Path,
    codex_home: PathBuf,
    config: &Config,
    collector: &mut ProcessCollector,
) -> Result<Observation, DoctorError> {
    let processes = collector.collect(database);
    let mut reader = SafeReader::new(database.to_path_buf());
    reader.recent_rows = config.sampling.recent_rows;
    reader.busy_timeout = std::time::Duration::from_millis(config.sampling.busy_timeout_ms);
    let (database_sample, skipped_sample) =
        match reader.sample(&SupportedSchemaRegistry::with_builtin_codex_schemas()) {
            Ok(sample) => (sample, false),
            Err(DoctorError::Busy(_)) => {
                let files = sample_files(database);
                let mut sample = doctor_core::DatabaseSample::empty(database.to_path_buf());
                sample.database_bytes = files.database_bytes;
                sample.wal_bytes = files.wal_bytes;
                sample.shm_bytes = files.shm_bytes;
                sample.schema_supported = true;
                sample.schema_fingerprint = "sample-skipped-busy".into();
                (sample, true)
            }
            Err(error) => return Err(error),
        };
    let observation = Observation {
        schema_version: OBSERVATION_SCHEMA_VERSION,
        timestamp: Utc::now(),
        codex_home,
        process_samples: processes,
        database: database_sample,
        environment: EnvironmentSummary {
            os: std::env::consts::OS.into(),
            architecture: std::env::consts::ARCH.into(),
            tool_version: env!("CARGO_PKG_VERSION").into(),
            codex_version: None,
            history_enabled: config.agent.history_enabled,
        },
        skipped_sample,
    };
    Ok(observation)
}

fn highest_process_rate(
    previous: &Observation,
    current: &Observation,
    elapsed: std::time::Duration,
) -> RateDelta {
    let mut best = None;
    for after in &current.process_samples {
        if let Some(before) = previous
            .process_samples
            .iter()
            .find(|before| before.pid == after.pid)
        {
            let rate = calculate_rate_delta(before, after, elapsed);
            if best.as_ref().is_none_or(|existing: &RateDelta| {
                rate.write_bytes_per_second.unwrap_or_default()
                    > existing.write_bytes_per_second.unwrap_or_default()
            }) {
                best = Some(rate);
            }
        }
    }
    best.unwrap_or_else(|| reset_rate(elapsed))
}

fn reset_rate(elapsed: std::time::Duration) -> RateDelta {
    RateDelta {
        elapsed,
        read_bytes: None,
        write_bytes: None,
        read_bytes_per_second: None,
        write_bytes_per_second: None,
        counter_reset: false,
        process_restarted: true,
    }
}

const fn empty_activity() -> ActivityDelta {
    ActivityDelta {
        insert_delta: 0,
        retained_delta: 0,
        churn_ratio: 0.0,
        database_bytes_delta: 0,
        wal_bytes_delta: 0,
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ServiceRegistration {
    pub schema_version: u32,
    pub platform: String,
    pub agent: PathBuf,
    pub database: PathBuf,
    pub codex_home: PathBuf,
    pub network_enabled: bool,
}

pub fn install_service(
    marker: &Path,
    database: &Path,
    codex_home: &Path,
) -> Result<(), DoctorError> {
    let agent = agent_executable()?;
    let registration = ServiceRegistration {
        schema_version: 1,
        platform: std::env::consts::OS.into(),
        agent: agent.clone(),
        database: database.to_path_buf(),
        codex_home: codex_home.to_path_buf(),
        network_enabled: false,
    };
    register_platform_service(&agent, database, codex_home)?;
    if let Some(parent) = marker.parent() {
        fs::create_dir_all(parent)?;
    }
    let temporary = marker.with_extension("json.partial");
    let mut file = File::create(&temporary)?;
    file.write_all(&serde_json::to_vec_pretty(&registration)?)?;
    file.sync_all()?;
    fs::rename(temporary, marker)?;
    Ok(())
}

pub fn uninstall_service(marker: &Path) -> Result<(), DoctorError> {
    unregister_platform_service()?;
    if marker.exists() {
        fs::remove_file(marker)?;
    }
    Ok(())
}

pub fn service_installed(_marker: &Path) -> Result<bool, DoctorError> {
    platform_service_registered()
}

#[cfg(target_os = "windows")]
fn platform_service_registered() -> Result<bool, DoctorError> {
    let output = Command::new("schtasks.exe")
        .args(["/Query", "/TN", "CodexLogDoctorAgent"])
        .output()?;
    Ok(output.status.success())
}

#[cfg(target_os = "linux")]
fn platform_service_registered() -> Result<bool, DoctorError> {
    let output = Command::new("systemctl")
        .args(["--user", "is-enabled", "--quiet", "codex-log-agent.service"])
        .output()?;
    Ok(output.status.success())
}

#[cfg(target_os = "macos")]
fn platform_service_registered() -> Result<bool, DoctorError> {
    let service = format!("gui/{}/org.community.codex-log-agent", current_uid()?);
    let output = Command::new("launchctl")
        .args(["print", &service])
        .output()?;
    Ok(output.status.success())
}

fn agent_executable() -> Result<PathBuf, DoctorError> {
    let current = std::env::current_exe()?;
    let filename = format!("codex-log-agent{}", std::env::consts::EXE_SUFFIX);
    let agent = current.with_file_name(filename);
    if !agent.is_file() {
        return Err(DoctorError::Refused(format!(
            "agent executable is not installed beside {}",
            current.display()
        )));
    }
    Ok(agent)
}

#[cfg(target_os = "windows")]
fn register_platform_service(
    agent: &Path,
    database: &Path,
    codex_home: &Path,
) -> Result<(), DoctorError> {
    let task_command = format!(
        "\"{}\" --database \"{}\" --codex-home \"{}\"",
        agent.display(),
        database.display(),
        codex_home.display()
    );
    run_service_command(
        "schtasks.exe",
        &[
            "/Create",
            "/F",
            "/SC",
            "ONLOGON",
            "/TN",
            "CodexLogDoctorAgent",
            "/TR",
            &task_command,
        ],
    )?;
    run_service_command("schtasks.exe", &["/Run", "/TN", "CodexLogDoctorAgent"])
}

#[cfg(target_os = "windows")]
fn unregister_platform_service() -> Result<(), DoctorError> {
    run_service_command(
        "schtasks.exe",
        &["/Delete", "/F", "/TN", "CodexLogDoctorAgent"],
    )
}

#[cfg(target_os = "linux")]
fn register_platform_service(
    agent: &Path,
    database: &Path,
    codex_home: &Path,
) -> Result<(), DoctorError> {
    let home = directories::UserDirs::new()
        .ok_or_else(|| DoctorError::InvalidConfiguration("home directory unavailable".into()))?;
    let unit_directory = home.home_dir().join(".config/systemd/user");
    fs::create_dir_all(&unit_directory)?;
    let unit = format!(
        "[Unit]\nDescription=Codex Log Doctor agent\n\n[Service]\nExecStart={} --database {} --codex-home {}\nRestart=on-failure\n\n[Install]\nWantedBy=default.target\n",
        systemd_escape(agent),
        systemd_escape(database),
        systemd_escape(codex_home)
    );
    fs::write(unit_directory.join("codex-log-agent.service"), unit)?;
    run_service_command("systemctl", &["--user", "daemon-reload"])?;
    run_service_command(
        "systemctl",
        &["--user", "enable", "--now", "codex-log-agent.service"],
    )
}

#[cfg(target_os = "linux")]
fn unregister_platform_service() -> Result<(), DoctorError> {
    run_service_command(
        "systemctl",
        &["--user", "disable", "--now", "codex-log-agent.service"],
    )?;
    let home = directories::UserDirs::new()
        .ok_or_else(|| DoctorError::InvalidConfiguration("home directory unavailable".into()))?;
    let unit = home
        .home_dir()
        .join(".config/systemd/user/codex-log-agent.service");
    if unit.exists() {
        fs::remove_file(unit)?;
    }
    run_service_command("systemctl", &["--user", "daemon-reload"])
}

#[cfg(target_os = "linux")]
fn systemd_escape(path: &Path) -> String {
    path.to_string_lossy()
        .replace('\\', "\\\\")
        .replace(' ', "\\x20")
}

#[cfg(target_os = "macos")]
fn register_platform_service(
    agent: &Path,
    database: &Path,
    codex_home: &Path,
) -> Result<(), DoctorError> {
    let home = directories::UserDirs::new()
        .ok_or_else(|| DoctorError::InvalidConfiguration("home directory unavailable".into()))?;
    let directory = home.home_dir().join("Library/LaunchAgents");
    fs::create_dir_all(&directory)?;
    let plist_path = directory.join("org.community.codex-log-agent.plist");
    let plist = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n<plist version=\"1.0\"><dict><key>Label</key><string>org.community.codex-log-agent</string><key>ProgramArguments</key><array><string>{}</string><string>--database</string><string>{}</string><string>--codex-home</string><string>{}</string></array><key>RunAtLoad</key><true/><key>KeepAlive</key><true/></dict></plist>",
        xml_escape(agent),
        xml_escape(database),
        xml_escape(codex_home)
    );
    fs::write(&plist_path, plist)?;
    let domain = format!("gui/{}", current_uid()?);
    let plist_path = plist_path.to_string_lossy().into_owned();
    run_service_command("launchctl", &["bootstrap", &domain, &plist_path])
}

#[cfg(target_os = "macos")]
fn unregister_platform_service() -> Result<(), DoctorError> {
    let service = format!("gui/{}/org.community.codex-log-agent", current_uid()?);
    run_service_command("launchctl", &["bootout", &service])?;
    let home = directories::UserDirs::new()
        .ok_or_else(|| DoctorError::InvalidConfiguration("home directory unavailable".into()))?;
    let plist = home
        .home_dir()
        .join("Library/LaunchAgents/org.community.codex-log-agent.plist");
    if plist.exists() {
        fs::remove_file(plist)?;
    }
    Ok(())
}

#[cfg(target_os = "macos")]
fn current_uid() -> Result<String, DoctorError> {
    let output = Command::new("id").arg("-u").output()?;
    if !output.status.success() {
        return Err(DoctorError::Refused(
            "could not determine the user ID".into(),
        ));
    }
    Ok(String::from_utf8_lossy(&output.stdout).trim().into())
}

#[cfg(target_os = "macos")]
fn xml_escape(path: &Path) -> String {
    path.to_string_lossy()
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

fn run_service_command(program: &str, arguments: &[&str]) -> Result<(), DoctorError> {
    let output = Command::new(program).args(arguments).output()?;
    if output.status.success() {
        Ok(())
    } else {
        Err(DoctorError::Refused(format!(
            "service manager failed: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        )))
    }
}

#[must_use]
pub fn minute_record(observation: &Observation, findings: Vec<Finding>) -> MinuteRecord {
    MinuteRecord {
        schema_version: OBSERVATION_SCHEMA_VERSION,
        timestamp: observation.timestamp,
        database_bytes: observation.database.database_bytes,
        wal_bytes: observation.database.wal_bytes,
        max_log_id: observation.database.max_log_id,
        process_write_bytes_total: observation
            .process_samples
            .iter()
            .filter_map(|process| process.write_bytes_total)
            .max(),
        findings,
        skipped: observation.skipped_sample,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use doctor_test_support::CONTENT_CANARY;

    #[test]
    fn history_schema_cannot_contain_log_content() -> Result<(), DoctorError> {
        let record = MinuteRecord {
            schema_version: 1,
            timestamp: Utc::now(),
            database_bytes: 1,
            wal_bytes: 2,
            max_log_id: Some(3),
            process_write_bytes_total: Some(4),
            findings: Vec::new(),
            skipped: false,
        };
        let serialized = serde_json::to_string(&record)?;
        assert!(!serialized.contains(CONTENT_CANARY));
        assert!(!serialized.contains("prompt"));
        Ok(())
    }

    #[test]
    fn store_obeys_tiny_total_budget() -> Result<(), DoctorError> {
        let directory = tempfile::tempdir()?;
        let config = doctor_config::AgentConfig {
            max_total_bytes: 1,
            max_daily_bytes: 1,
            ..doctor_config::AgentConfig::default()
        };
        let store = HistoryStore::new(directory.path().to_path_buf(), &config);
        let record = MinuteRecord {
            schema_version: 1,
            timestamp: Utc::now(),
            database_bytes: 1,
            wal_bytes: 2,
            max_log_id: Some(3),
            process_write_bytes_total: Some(4),
            findings: Vec::new(),
            skipped: false,
        };
        let _ = store.write(&record)?;
        assert!(collect_history_files(directory.path())?.is_empty());
        Ok(())
    }
}
