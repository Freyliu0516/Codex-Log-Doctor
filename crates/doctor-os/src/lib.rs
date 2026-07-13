//! Cross-platform, metadata-only process and filesystem collectors.

use chrono::{TimeZone, Utc};
use doctor_core::ProcessSample;
use sha2::{Digest, Sha256};
use std::ffi::OsStr;
use std::fs;
use std::path::{Path, PathBuf};
use sysinfo::{Disks, ProcessRefreshKind, ProcessesToUpdate, System};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileState {
    pub database_bytes: u64,
    pub wal_bytes: u64,
    pub shm_bytes: u64,
    pub modified_unix_nanos: Option<u128>,
}

#[must_use]
pub fn sample_files(database: &Path) -> FileState {
    let metadata = fs::metadata(database).ok();
    FileState {
        database_bytes: metadata.as_ref().map_or(0, fs::Metadata::len),
        wal_bytes: sibling_size(database, "-wal"),
        shm_bytes: sibling_size(database, "-shm"),
        modified_unix_nanos: metadata
            .and_then(|value| value.modified().ok())
            .and_then(|value| value.duration_since(std::time::UNIX_EPOCH).ok())
            .map(|value| value.as_nanos()),
    }
}

fn sibling_size(database: &Path, suffix: &str) -> u64 {
    let path = PathBuf::from(format!("{}{}", database.display(), suffix));
    fs::metadata(path).map_or(0, |metadata| metadata.len())
}

#[derive(Debug)]
pub struct ProcessCollector {
    system: System,
}

impl Default for ProcessCollector {
    fn default() -> Self {
        Self {
            system: System::new(),
        }
    }
}

impl ProcessCollector {
    #[must_use]
    pub fn collect(&mut self, database: &Path) -> Vec<ProcessSample> {
        self.system.refresh_processes_specifics(
            ProcessesToUpdate::All,
            true,
            ProcessRefreshKind::everything(),
        );
        let mut samples = self
            .system
            .processes()
            .iter()
            .filter(|(_, process)| is_codex_process(process.name(), process.exe()))
            .map(|(pid, process)| {
                let disk = process.disk_usage();
                let executable = process.exe().unwrap_or_else(|| Path::new("codex"));
                let started_at = i64::try_from(process.start_time())
                    .ok()
                    .and_then(|seconds| Utc.timestamp_opt(seconds, 0).single());
                ProcessSample {
                    pid: pid.as_u32(),
                    executable_hash: hash_path(executable),
                    started_at,
                    read_bytes_total: Some(disk.total_read_bytes),
                    write_bytes_total: Some(disk.total_written_bytes),
                    cpu_time_ms: Some(process.run_time().saturating_mul(1_000)),
                    rss_bytes: Some(process.memory()),
                    opens_database: process_has_database_open(pid.as_u32(), database),
                }
            })
            .collect::<Vec<_>>();
        samples.sort_by_key(|sample| sample.pid);
        samples
    }
}

fn is_codex_process(name: &OsStr, executable: Option<&Path>) -> bool {
    let name = name.to_string_lossy().to_ascii_lowercase();
    let executable = executable
        .and_then(Path::file_name)
        .map(|value| value.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default();
    [name.as_str(), executable.as_str()].iter().any(|value| {
        if matches!(
            value.trim_end_matches(".exe"),
            "codex-log-doctor" | "codex-log-agent" | "codex-log-bench"
        ) {
            return false;
        }
        value == &"codex"
            || value == &"codex.exe"
            || value.starts_with("codex-")
            || value.contains("openai.codex")
    })
}

fn hash_path(path: &Path) -> String {
    let mut hasher = Sha256::new();
    hasher.update(path.as_os_str().to_string_lossy().as_bytes());
    hex::encode(hasher.finalize())
}

#[cfg(target_os = "linux")]
fn process_has_database_open(pid: u32, database: &Path) -> bool {
    let expected = fs::canonicalize(database).unwrap_or_else(|_| database.to_path_buf());
    let directory = PathBuf::from(format!("/proc/{pid}/fd"));
    fs::read_dir(directory).is_ok_and(|entries| {
        entries.flatten().any(|entry| {
            fs::read_link(entry.path())
                .is_ok_and(|path| fs::canonicalize(&path).unwrap_or(path) == expected)
        })
    })
}

#[cfg(not(target_os = "linux"))]
fn process_has_database_open(_pid: u32, _database: &Path) -> bool {
    // On Windows the maintenance layer performs an exclusive-lock probe, and
    // on macOS it performs a SQLite lock probe. Returning false here avoids
    // claiming attribution from a file-change signal alone.
    false
}

#[must_use]
pub fn available_space(path: &Path) -> Option<u64> {
    let canonical = fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    Disks::new_with_refreshed_list()
        .iter()
        .filter(|disk| canonical.starts_with(disk.mount_point()))
        .max_by_key(|disk| disk.mount_point().components().count())
        .map(sysinfo::Disk::available_space)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sample_files_counts_wal_and_shm() -> Result<(), Box<dyn std::error::Error>> {
        let directory = tempfile::tempdir()?;
        let database = directory.path().join("logs.sqlite");
        fs::write(&database, [0_u8; 12])?;
        fs::write(directory.path().join("logs.sqlite-wal"), [0_u8; 4])?;
        fs::write(directory.path().join("logs.sqlite-shm"), [0_u8; 2])?;
        let state = sample_files(&database);
        assert_eq!(state.database_bytes, 12);
        assert_eq!(state.wal_bytes, 4);
        assert_eq!(state.shm_bytes, 2);
        Ok(())
    }

    #[test]
    fn doctor_binaries_are_not_attributed_to_codex() {
        assert!(!is_codex_process(
            OsStr::new("codex-log-doctor.exe"),
            Some(Path::new("C:/tools/codex-log-doctor.exe"))
        ));
        assert!(is_codex_process(
            OsStr::new("codex.exe"),
            Some(Path::new("C:/tools/codex.exe"))
        ));
    }
}
