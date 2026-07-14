//! Fail-closed maintenance primitives with plans, locking, backups and rollback.

use chrono::{DateTime, Utc};
use doctor_core::{DoctorError, MANIFEST_SCHEMA_VERSION, OperationPlan, PlanStep};
use doctor_sqlite::{
    GUARD_DROP_TRACE_DEBUG_SQL, GUARD_DROP_TRACE_SQL, GUARD_TRIGGER_NAME, SupportedSchemaRegistry,
    schema_fingerprint,
};
use fs2::FileExt;
use rusqlite::{Connection, OpenFlags, params};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::fs::{self, File, OpenOptions};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::thread;
use std::time::Duration;

const LOCK_FILE: &str = ".codex-log-doctor.lock";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum GuardPolicy {
    DropTrace,
    DropTraceDebug,
}

#[derive(Debug, Clone)]
pub struct SafetyContext {
    pub codex_running: bool,
    pub available_space_bytes: u64,
    pub backup_directory: PathBuf,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BackupManifest {
    pub schema_version: u32,
    pub created_at: DateTime<Utc>,
    pub operation: String,
    pub source_fingerprint: String,
    pub source_bytes: u64,
    pub backup_path: PathBuf,
    pub backup_sha256: String,
    pub quick_check: String,
    pub tool_version: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OperationResult {
    pub operation: String,
    pub backup: BackupManifest,
    pub affected_rows: u64,
    pub reclaimed_bytes: u64,
}

#[derive(Debug)]
struct OperationLock {
    file: File,
}

impl OperationLock {
    fn acquire(database: &Path, operation: &str) -> Result<Self, DoctorError> {
        let directory = database
            .parent()
            .ok_or_else(|| DoctorError::Refused("database has no parent directory".into()))?;
        let path = directory.join(LOCK_FILE);
        let mut file = OpenOptions::new()
            .create(true)
            .truncate(false)
            .read(true)
            .write(true)
            .open(path)?;
        file.try_lock_exclusive().map_err(|error| {
            DoctorError::Busy(format!("another maintenance operation is active: {error}"))
        })?;
        file.set_len(0)?;
        file.seek(SeekFrom::Start(0))?;
        write!(
            file,
            "pid={}\nstarted_at={}\noperation={}\nversion={}\n",
            std::process::id(),
            Utc::now().to_rfc3339(),
            operation,
            env!("CARGO_PKG_VERSION")
        )?;
        file.sync_all()?;
        Ok(Self { file })
    }
}

impl Drop for OperationLock {
    fn drop(&mut self) {
        let _ = self.file.unlock();
    }
}

#[must_use]
pub fn plan(
    operation: &str,
    database: &Path,
    safety: &SafetyContext,
    schema_supported: bool,
) -> OperationPlan {
    let is_rollback = operation == "rollback";
    let database_bytes = fs::metadata(database).map_or(0, |metadata| metadata.len());
    let required_space = database_bytes
        .saturating_mul(2)
        .saturating_add(16 * 1_024 * 1_024);
    let backup = (!is_rollback).then(|| planned_backup_path(&safety.backup_directory, operation));
    let mut refusal_reasons = Vec::new();
    if safety.codex_running {
        refusal_reasons.push("Codex is running; stop every Codex process first".into());
    }
    if !schema_supported && !is_rollback {
        refusal_reasons.push("schema fingerprint is not in the tested registry".into());
    }
    if safety.available_space_bytes < required_space {
        refusal_reasons.push(format!(
            "insufficient free space: need at least {required_space} bytes"
        ));
    }
    OperationPlan {
        schema_version: MANIFEST_SCHEMA_VERSION,
        operation: operation.into(),
        database: database.to_path_buf(),
        codex_running: safety.codex_running,
        schema_supported,
        backup_destination: backup,
        estimated_reclaimed_bytes: None,
        steps: vec![
            PlanStep {
                number: 1,
                description: "Acquire the global maintenance lock".into(),
                mutates_data: false,
            },
            PlanStep {
                number: 2,
                description: if is_rollback {
                    "Validate manifest, hash, backup schema, and quick_check".into()
                } else {
                    "Revalidate exact schema and exclusive access".into()
                },
                mutates_data: false,
            },
            PlanStep {
                number: 3,
                description: if is_rollback {
                    "Stage the verified backup beside the active database".into()
                } else {
                    "Create and verify a consistent SQLite backup".into()
                },
                mutates_data: !is_rollback,
            },
            PlanStep {
                number: 4,
                description: format!("Apply {operation}"),
                mutates_data: true,
            },
            PlanStep {
                number: 5,
                description: "Run quick_check and write the manifest".into(),
                mutates_data: false,
            },
        ],
        rollback_available: !is_rollback,
        refusal_reasons,
    }
}

pub fn enable_guard(
    database: &Path,
    safety: &SafetyContext,
    policy: GuardPolicy,
) -> Result<OperationResult, DoctorError> {
    mutate(database, safety, "guard-enable", |connection| {
        connection
            .execute_batch(&format!(
                "DROP TRIGGER IF EXISTS {GUARD_TRIGGER_NAME};\n{}",
                guard_sql(policy)
            ))
            .map_err(sqlite_error)?;
        Ok(0)
    })
}

pub fn disable_guard(
    database: &Path,
    safety: &SafetyContext,
) -> Result<OperationResult, DoctorError> {
    mutate(database, safety, "guard-disable", |connection| {
        connection
            .execute_batch(&format!("DROP TRIGGER IF EXISTS {GUARD_TRIGGER_NAME};"))
            .map_err(sqlite_error)?;
        Ok(0)
    })
}

pub fn checkpoint(database: &Path, safety: &SafetyContext) -> Result<OperationResult, DoctorError> {
    mutate(database, safety, "checkpoint", |connection| {
        connection
            .execute_batch("PRAGMA wal_checkpoint(TRUNCATE);")
            .map_err(sqlite_error)?;
        Ok(0)
    })
}

pub fn purge_before(
    database: &Path,
    safety: &SafetyContext,
    timestamp: i64,
    batch_rows: usize,
    pause: Duration,
) -> Result<OperationResult, DoctorError> {
    if batch_rows == 0 || batch_rows > 5_000 {
        return Err(DoctorError::Refused(
            "purge batch must be in 1..=5000".into(),
        ));
    }
    mutate(database, safety, "purge", |connection| {
        let mut total = 0_u64;
        loop {
            let changed = connection
                .execute(
                    "DELETE FROM logs WHERE id IN (SELECT id FROM logs WHERE ts < ?1 ORDER BY id LIMIT ?2)",
                    params![timestamp, i64::try_from(batch_rows).unwrap_or(5_000)],
                )
                .map_err(sqlite_error)?;
            total = total.saturating_add(u64::try_from(changed).unwrap_or(u64::MAX));
            if changed < batch_rows {
                break;
            }
            thread::sleep(pause);
        }
        Ok(total)
    })
}

pub fn compact(database: &Path, safety: &SafetyContext) -> Result<OperationResult, DoctorError> {
    preflight(database, safety)?;
    let before = fs::metadata(database)?.len();
    fs::create_dir_all(&safety.backup_directory)?;
    let _lock = OperationLock::acquire(database, "compact")?;
    let connection = open_exclusive(database)?;
    let fingerprint = require_supported_schema(&connection)?;
    let backup = create_backup(
        &connection,
        database,
        &safety.backup_directory,
        "compact",
        &fingerprint,
    )?;
    write_manifest(&backup)?;
    let temporary = database.with_extension("sqlite.compacting");
    if temporary.exists() {
        fs::remove_file(&temporary)?;
    }
    connection
        .execute(
            "VACUUM INTO ?1",
            params![temporary.to_string_lossy().as_ref()],
        )
        .map_err(sqlite_error)?;
    verify_database(&temporary)?;
    drop(connection);
    atomic_replace_verified(database, &temporary, "pre-compact", false)?;
    let after = fs::metadata(database)?.len();
    Ok(OperationResult {
        operation: "compact".into(),
        backup,
        affected_rows: 0,
        reclaimed_bytes: before.saturating_sub(after),
    })
}

pub fn rollback(
    database: &Path,
    manifest_path: &Path,
    safety: &SafetyContext,
) -> Result<(), DoctorError> {
    if safety.codex_running {
        return Err(DoctorError::Refused(
            "Codex must be stopped before rollback".into(),
        ));
    }
    let _lock = OperationLock::acquire(database, "rollback")?;
    let manifest: BackupManifest = serde_json::from_slice(&fs::read(manifest_path)?)?;
    if manifest.schema_version != MANIFEST_SCHEMA_VERSION {
        return Err(DoctorError::Refused(format!(
            "unsupported backup manifest version {}",
            manifest.schema_version
        )));
    }
    if manifest.quick_check != "ok" {
        return Err(DoctorError::Refused(
            "backup manifest does not record a successful quick_check".into(),
        ));
    }
    if hash_file(&manifest.backup_path)? != manifest.backup_sha256 {
        return Err(DoctorError::Refused(
            "backup hash does not match its manifest".into(),
        ));
    }
    verify_database(&manifest.backup_path)?;
    let backup_connection = Connection::open_with_flags(
        &manifest.backup_path,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )
    .map_err(sqlite_error)?;
    let backup_fingerprint = require_supported_schema(&backup_connection)?;
    if backup_fingerprint != manifest.source_fingerprint {
        return Err(DoctorError::Refused(
            "backup schema fingerprint does not match its manifest".into(),
        ));
    }
    drop(backup_connection);
    let backup_bytes = fs::metadata(&manifest.backup_path)?.len();
    if safety.available_space_bytes < backup_bytes.saturating_add(16 * 1_024 * 1_024) {
        return Err(DoctorError::Refused(
            "insufficient free space to stage rollback".into(),
        ));
    }
    let temporary = database.with_extension("sqlite.rollback");
    if temporary.exists() {
        return Err(DoctorError::Refused(format!(
            "stale rollback staging file exists: {}",
            temporary.display()
        )));
    }
    fs::copy(&manifest.backup_path, &temporary)?;
    sync_file(&temporary)?;
    if hash_file(&temporary)? != manifest.backup_sha256 {
        fs::remove_file(&temporary)?;
        return Err(DoctorError::Refused(
            "staged rollback copy does not match the manifest hash".into(),
        ));
    }
    verify_database(&temporary)?;
    let staged_connection = Connection::open_with_flags(
        &temporary,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )
    .map_err(sqlite_error)?;
    let staged_fingerprint = require_supported_schema(&staged_connection)?;
    if staged_fingerprint != manifest.source_fingerprint {
        drop(staged_connection);
        fs::remove_file(&temporary)?;
        return Err(DoctorError::Refused(
            "staged rollback schema does not match the manifest".into(),
        ));
    }
    drop(staged_connection);
    atomic_replace_verified(database, &temporary, "pre-rollback", true)?;
    Ok(())
}

fn mutate<F>(
    database: &Path,
    safety: &SafetyContext,
    operation: &str,
    action: F,
) -> Result<OperationResult, DoctorError>
where
    F: FnOnce(&Connection) -> Result<u64, DoctorError>,
{
    preflight(database, safety)?;
    fs::create_dir_all(&safety.backup_directory)?;
    let _lock = OperationLock::acquire(database, operation)?;
    let connection = open_exclusive(database)?;
    let fingerprint = require_supported_schema(&connection)?;
    let backup = create_backup(
        &connection,
        database,
        &safety.backup_directory,
        operation,
        &fingerprint,
    )?;
    write_manifest(&backup)?;
    let affected_rows = action(&connection)?;
    drop(connection);
    verify_database(database)?;
    Ok(OperationResult {
        operation: operation.into(),
        backup,
        affected_rows,
        reclaimed_bytes: 0,
    })
}

fn open_exclusive(path: &Path) -> Result<Connection, DoctorError> {
    let connection = Connection::open_with_flags(
        path,
        OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )
    .map_err(sqlite_error)?;
    connection
        .busy_timeout(Duration::from_millis(50))
        .map_err(sqlite_error)?;
    connection
        .execute_batch(
            "PRAGMA trusted_schema=OFF; PRAGMA locking_mode=EXCLUSIVE; BEGIN EXCLUSIVE; COMMIT;",
        )
        .map_err(sqlite_error)?;
    Ok(connection)
}

fn preflight(database: &Path, safety: &SafetyContext) -> Result<(), DoctorError> {
    if safety.codex_running {
        return Err(DoctorError::Refused(
            "Codex must be stopped before mutation".into(),
        ));
    }
    let source_bytes = fs::metadata(database)?.len();
    if safety.available_space_bytes
        < source_bytes
            .saturating_mul(2)
            .saturating_add(16 * 1_024 * 1_024)
    {
        return Err(DoctorError::Refused(
            "insufficient free space for backup and rollback".into(),
        ));
    }
    Ok(())
}

fn require_supported_schema(connection: &Connection) -> Result<String, DoctorError> {
    let registry = SupportedSchemaRegistry::with_builtin_codex_schemas();
    let fingerprint = schema_fingerprint(connection)?;
    if registry.supports(&fingerprint) {
        Ok(fingerprint.digest)
    } else {
        Err(DoctorError::UnsupportedSchema(fingerprint.digest))
    }
}

fn atomic_replace_verified(
    destination: &Path,
    replacement: &Path,
    displaced_extension: &str,
    preserve_displaced: bool,
) -> Result<(), DoctorError> {
    let mut transaction = ReplacementTransaction::new(
        destination,
        replacement,
        displaced_extension,
        preserve_displaced,
    )?;
    transaction.quarantine_sidecars()?;
    transaction.displace_original()?;
    transaction.install_replacement()?;
    verify_database(destination)?;
    transaction.commit();
    Ok(())
}

/// A filesystem replacement transaction. Until `commit`, every early return
/// runs the same rollback state machine from `Drop`, including errors raised by
/// directory fsync, rename, or post-install verification.
#[derive(Debug)]
struct ReplacementTransaction {
    destination: PathBuf,
    replacement: PathBuf,
    displaced: PathBuf,
    sidecars: [(PathBuf, PathBuf); 2],
    moved_sidecars: [bool; 2],
    had_destination: bool,
    original_displaced: bool,
    replacement_installed: bool,
    preserve_displaced: bool,
    committed: bool,
}

impl ReplacementTransaction {
    fn new(
        destination: &Path,
        replacement: &Path,
        displaced_extension: &str,
        preserve_displaced: bool,
    ) -> Result<Self, DoctorError> {
        let displaced = destination.with_extension(format!("sqlite.{displaced_extension}"));
        if displaced.exists() {
            return Err(DoctorError::Refused(format!(
                "stale recovery file exists: {}",
                displaced.display()
            )));
        }
        let sidecars = ["-wal", "-shm"].map(|suffix| {
            (
                sqlite_sidecar(destination, suffix),
                sqlite_sidecar(&displaced, suffix),
            )
        });
        for (_, recovery) in &sidecars {
            if recovery.exists() {
                return Err(DoctorError::Refused(format!(
                    "stale recovery sidecar exists: {}",
                    recovery.display()
                )));
            }
        }
        Ok(Self {
            destination: destination.to_path_buf(),
            replacement: replacement.to_path_buf(),
            displaced,
            sidecars,
            moved_sidecars: [false; 2],
            had_destination: destination.exists(),
            original_displaced: false,
            replacement_installed: false,
            preserve_displaced,
            committed: false,
        })
    }

    fn quarantine_sidecars(&mut self) -> Result<(), DoctorError> {
        for (index, (active, recovery)) in self.sidecars.iter().enumerate() {
            if active.exists() {
                fs::rename(active, recovery)?;
                self.moved_sidecars[index] = true;
            }
        }
        sync_parent_directory(&self.destination)
    }

    fn displace_original(&mut self) -> Result<(), DoctorError> {
        if self.had_destination {
            fs::rename(&self.destination, &self.displaced)?;
            self.original_displaced = true;
            sync_parent_directory(&self.destination)?;
        }
        Ok(())
    }

    fn install_replacement(&mut self) -> Result<(), DoctorError> {
        fs::rename(&self.replacement, &self.destination)?;
        self.replacement_installed = true;
        sync_parent_directory(&self.destination)
    }

    fn commit(mut self) {
        self.committed = true;
        if !self.preserve_displaced {
            if self.original_displaced {
                let _ = fs::remove_file(&self.displaced);
            }
            for (index, (_, recovery)) in self.sidecars.iter().enumerate() {
                if self.moved_sidecars[index] {
                    let _ = fs::remove_file(recovery);
                }
            }
            let _ = sync_parent_directory(&self.destination);
        }
    }

    fn rollback(&mut self) -> std::io::Result<()> {
        let mut first_error = None;
        if self.replacement_installed {
            if let Err(error) = fs::rename(&self.destination, &self.replacement) {
                first_error = Some(error);
            } else {
                self.replacement_installed = false;
                remove_sqlite_sidecars(&self.destination);
            }
        }

        let can_restore_original = !self.replacement_installed;
        if can_restore_original && self.original_displaced {
            match fs::rename(&self.displaced, &self.destination) {
                Ok(()) => self.original_displaced = false,
                Err(error) => {
                    if first_error.is_none() {
                        first_error = Some(error);
                    }
                }
            }
        }

        let original_is_active = !self.had_destination || !self.original_displaced;
        if original_is_active && !self.replacement_installed {
            for index in (0..self.sidecars.len()).rev() {
                if self.moved_sidecars[index] {
                    let (active, recovery) = &self.sidecars[index];
                    match fs::rename(recovery, active) {
                        Ok(()) => self.moved_sidecars[index] = false,
                        Err(error) => {
                            if first_error.is_none() {
                                first_error = Some(error);
                            }
                        }
                    }
                }
            }
        }
        if let Err(error) = sync_parent_directory(&self.destination)
            && first_error.is_none()
        {
            first_error = Some(match error {
                DoctorError::Io(error) => error,
                other => std::io::Error::other(other.to_string()),
            });
        }
        first_error.map_or(Ok(()), Err)
    }
}

impl Drop for ReplacementTransaction {
    fn drop(&mut self) {
        if !self.committed {
            let _ = self.rollback();
        }
    }
}

fn sqlite_sidecar(database: &Path, suffix: &str) -> PathBuf {
    let mut path = database.as_os_str().to_os_string();
    path.push(suffix);
    PathBuf::from(path)
}

fn remove_sqlite_sidecars(database: &Path) {
    for suffix in ["-wal", "-shm"] {
        let path = sqlite_sidecar(database, suffix);
        if path.exists() {
            let _ = fs::remove_file(path);
        }
    }
}

fn create_backup(
    source: &Connection,
    source_path: &Path,
    directory: &Path,
    operation: &str,
    fingerprint: &str,
) -> Result<BackupManifest, DoctorError> {
    let destination_path = backup_path(directory, operation);
    let mut destination = Connection::open(&destination_path).map_err(sqlite_error)?;
    let backup = rusqlite::backup::Backup::new(source, &mut destination).map_err(sqlite_error)?;
    backup
        .run_to_completion(64, Duration::from_millis(10), None)
        .map_err(sqlite_error)?;
    drop(backup);
    drop(destination);
    sync_file(&destination_path)?;
    let quick_check = verify_database(&destination_path)?;
    Ok(BackupManifest {
        schema_version: MANIFEST_SCHEMA_VERSION,
        created_at: Utc::now(),
        operation: operation.into(),
        source_fingerprint: fingerprint.into(),
        source_bytes: fs::metadata(source_path)?.len(),
        backup_sha256: hash_file(&destination_path)?,
        backup_path: destination_path,
        quick_check,
        tool_version: env!("CARGO_PKG_VERSION").into(),
    })
}

fn verify_database(path: &Path) -> Result<String, DoctorError> {
    let connection = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY)
        .map_err(sqlite_error)?;
    let result: String = connection
        .query_row("PRAGMA quick_check", [], |row| row.get(0))
        .map_err(sqlite_error)?;
    if result != "ok" {
        return Err(DoctorError::Refused(format!(
            "SQLite quick_check failed: {result}"
        )));
    }
    Ok(result)
}

fn write_manifest(manifest: &BackupManifest) -> Result<PathBuf, DoctorError> {
    let path = manifest.backup_path.with_extension("manifest.json");
    let temporary = path.with_extension("json.partial");
    let mut file = File::create(&temporary)?;
    file.write_all(&serde_json::to_vec_pretty(manifest)?)?;
    file.sync_all()?;
    fs::rename(&temporary, &path)?;
    Ok(path)
}

fn backup_path(directory: &Path, operation: &str) -> PathBuf {
    directory.join(format!(
        "logs-{}-{operation}.sqlite",
        Utc::now().format("%Y%m%dT%H%M%S%9fZ")
    ))
}

fn planned_backup_path(directory: &Path, operation: &str) -> PathBuf {
    directory.join(format!("logs-{{utc-timestamp}}-{operation}.sqlite"))
}

fn guard_sql(policy: GuardPolicy) -> &'static str {
    match policy {
        GuardPolicy::DropTrace => GUARD_DROP_TRACE_SQL,
        GuardPolicy::DropTraceDebug => GUARD_DROP_TRACE_DEBUG_SQL,
    }
}

#[cfg(not(target_os = "windows"))]
fn sync_parent_directory(path: &Path) -> Result<(), DoctorError> {
    let parent = path
        .parent()
        .ok_or_else(|| DoctorError::Refused("path has no parent directory".into()))?;
    File::open(parent)?.sync_all()?;
    Ok(())
}

#[cfg(target_os = "windows")]
fn sync_parent_directory(_path: &Path) -> Result<(), DoctorError> {
    Ok(())
}

fn hash_file(path: &Path) -> Result<String, DoctorError> {
    let mut file = File::open(path)?;
    let mut hasher = Sha256::new();
    let mut buffer = [0_u8; 64 * 1_024];
    loop {
        let read = file.read(&mut buffer)?;
        if read == 0 {
            break;
        }
        hasher.update(&buffer[..read]);
    }
    Ok(hex::encode(hasher.finalize()))
}

fn sync_file(path: &Path) -> Result<(), DoctorError> {
    OpenOptions::new()
        .read(true)
        .write(true)
        .open(path)?
        .sync_all()?;
    Ok(())
}

fn sqlite_error(error: rusqlite::Error) -> DoctorError {
    match &error {
        rusqlite::Error::SqliteFailure(code, _)
            if matches!(
                code.code,
                rusqlite::ErrorCode::DatabaseBusy | rusqlite::ErrorCode::DatabaseLocked
            ) =>
        {
            DoctorError::Busy(error.to_string())
        }
        _ => DoctorError::Internal(format!("SQLite error: {error}")),
    }
}

#[must_use]
pub fn is_doctor_guard(trigger: &str) -> bool {
    trigger == GUARD_TRIGGER_NAME
}

#[cfg(test)]
mod tests {
    use super::*;
    use doctor_sqlite::create_canonical_codex_schema;

    fn fixture(directory: &Path) -> Result<PathBuf, DoctorError> {
        let path = directory.join("logs.sqlite");
        let connection = Connection::open(&path).map_err(sqlite_error)?;
        create_canonical_codex_schema(&connection)?;
        connection.execute(
            "INSERT INTO logs(ts,ts_nanos,level,target,estimated_bytes) VALUES(1,0,'TRACE','safe',10)",
            [],
        ).map_err(sqlite_error)?;
        Ok(path)
    }

    fn safety(directory: &Path) -> SafetyContext {
        SafetyContext {
            codex_running: false,
            available_space_bytes: u64::MAX,
            backup_directory: directory.join("backups"),
        }
    }

    #[test]
    fn refuses_running_codex_before_writing() -> Result<(), DoctorError> {
        let directory = tempfile::tempdir()?;
        let database = fixture(directory.path())?;
        let mut context = safety(directory.path());
        context.codex_running = true;
        assert!(matches!(
            enable_guard(&database, &context, GuardPolicy::DropTrace),
            Err(DoctorError::Refused(_))
        ));
        assert!(!context.backup_directory.exists());
        Ok(())
    }

    #[test]
    fn guard_is_backed_up_and_blocks_only_selected_levels() -> Result<(), DoctorError> {
        let directory = tempfile::tempdir()?;
        let database = fixture(directory.path())?;
        let result = enable_guard(&database, &safety(directory.path()), GuardPolicy::DropTrace)?;
        assert!(result.backup.backup_path.exists());
        let connection = Connection::open(database).map_err(sqlite_error)?;
        let trace = connection.execute(
            "INSERT INTO logs(ts,ts_nanos,level,target,estimated_bytes) VALUES(2,0,'TRACE','safe',10)",
            [],
        ).map_err(sqlite_error)?;
        let info = connection.execute(
            "INSERT INTO logs(ts,ts_nanos,level,target,estimated_bytes) VALUES(3,0,'INFO','safe',10)",
            [],
        ).map_err(sqlite_error)?;
        assert_eq!(trace, 0);
        assert_eq!(info, 1);
        Ok(())
    }

    #[test]
    fn unknown_trigger_fails_closed() -> Result<(), DoctorError> {
        let directory = tempfile::tempdir()?;
        let database = fixture(directory.path())?;
        Connection::open(&database)
            .map_err(sqlite_error)?
            .execute_batch(
                "CREATE TRIGGER surprise BEFORE INSERT ON logs BEGIN SELECT RAISE(IGNORE); END;",
            )
            .map_err(sqlite_error)?;
        assert!(matches!(
            enable_guard(&database, &safety(directory.path()), GuardPolicy::DropTrace),
            Err(DoctorError::UnsupportedSchema(_))
        ));
        Ok(())
    }

    #[test]
    fn doctor_prefixed_unknown_trigger_fails_closed() -> Result<(), DoctorError> {
        let directory = tempfile::tempdir()?;
        let database = fixture(directory.path())?;
        Connection::open(&database)
            .map_err(sqlite_error)?
            .execute_batch(
                "CREATE TRIGGER codex_log_doctor_surprise BEFORE INSERT ON logs \
                 BEGIN SELECT RAISE(IGNORE); END;",
            )
            .map_err(sqlite_error)?;
        assert!(matches!(
            enable_guard(&database, &safety(directory.path()), GuardPolicy::DropTrace),
            Err(DoctorError::UnsupportedSchema(_))
        ));
        Ok(())
    }

    #[test]
    fn plans_are_stable_across_repeated_rendering() -> Result<(), DoctorError> {
        let directory = tempfile::tempdir()?;
        let database = fixture(directory.path())?;
        let context = safety(directory.path());
        let first = plan("compact", &database, &context, true);
        let second = plan("compact", &database, &context, true);
        assert_eq!(first, second);
        assert!(
            first
                .backup_destination
                .as_ref()
                .is_some_and(|path| path.to_string_lossy().contains("{utc-timestamp}"))
        );
        Ok(())
    }

    #[test]
    fn purge_is_batched_and_rollback_restores_rows() -> Result<(), DoctorError> {
        let directory = tempfile::tempdir()?;
        let database = fixture(directory.path())?;
        let result = purge_before(&database, &safety(directory.path()), 2, 1, Duration::ZERO)?;
        assert_eq!(result.affected_rows, 1);
        let connection = Connection::open(&database).map_err(sqlite_error)?;
        let rows: i64 = connection
            .query_row("SELECT COUNT(*) FROM logs", [], |row| row.get(0))
            .map_err(sqlite_error)?;
        assert_eq!(rows, 0);
        drop(connection);
        let manifest = result.backup.backup_path.with_extension("manifest.json");
        rollback(&database, &manifest, &safety(directory.path()))?;
        let restored: i64 = Connection::open(&database)
            .map_err(sqlite_error)?
            .query_row("SELECT COUNT(*) FROM logs", [], |row| row.get(0))
            .map_err(sqlite_error)?;
        assert_eq!(restored, 1);
        Ok(())
    }

    #[test]
    fn compact_atomically_replaces_and_preserves_data() -> Result<(), DoctorError> {
        let directory = tempfile::tempdir()?;
        let database = fixture(directory.path())?;
        let result = compact(&database, &safety(directory.path()))?;
        assert!(result.backup.backup_path.exists());
        assert_eq!(verify_database(&database)?, "ok");
        let rows: i64 = Connection::open(database)
            .map_err(sqlite_error)?
            .query_row("SELECT COUNT(*) FROM logs", [], |row| row.get(0))
            .map_err(sqlite_error)?;
        assert_eq!(rows, 1);
        Ok(())
    }

    #[test]
    fn rollback_recovers_a_corrupted_active_database() -> Result<(), DoctorError> {
        let directory = tempfile::tempdir()?;
        let database = fixture(directory.path())?;
        let result = purge_before(&database, &safety(directory.path()), 2, 1, Duration::ZERO)?;
        let manifest = result.backup.backup_path.with_extension("manifest.json");
        fs::write(&database, b"not a sqlite database")?;
        fs::write(sqlite_sidecar(&database, "-wal"), b"stale wal")?;
        fs::write(sqlite_sidecar(&database, "-shm"), b"stale shm")?;
        rollback(&database, &manifest, &safety(directory.path()))?;
        assert_eq!(verify_database(&database)?, "ok");
        let rows: i64 = Connection::open(&database)
            .map_err(sqlite_error)?
            .query_row("SELECT COUNT(*) FROM logs", [], |row| row.get(0))
            .map_err(sqlite_error)?;
        assert_eq!(rows, 1);
        let displaced = database.with_extension("sqlite.pre-rollback");
        assert_eq!(fs::read(&displaced)?, b"not a sqlite database");
        assert_eq!(fs::read(sqlite_sidecar(&displaced, "-wal"))?, b"stale wal");
        assert_eq!(fs::read(sqlite_sidecar(&displaced, "-shm"))?, b"stale shm");
        Ok(())
    }

    #[test]
    fn failed_replacement_verification_restores_original() -> Result<(), DoctorError> {
        let directory = tempfile::tempdir()?;
        let database = fixture(directory.path())?;
        let original_hash = hash_file(&database)?;
        let replacement = directory.path().join("invalid.sqlite");
        fs::write(&replacement, b"invalid sqlite replacement")?;
        assert!(atomic_replace_verified(&database, &replacement, "test-original", false).is_err());
        assert_eq!(hash_file(&database)?, original_hash);
        assert_eq!(verify_database(&database)?, "ok");
        Ok(())
    }

    #[test]
    fn replacement_transaction_drop_restores_every_phase() -> Result<(), DoctorError> {
        let directory = tempfile::tempdir()?;
        for phase in 1..=3 {
            let case = directory.path().join(format!("phase-{phase}"));
            fs::create_dir_all(&case)?;
            let database = case.join("logs.sqlite");
            let replacement = case.join("replacement.sqlite");
            fs::write(&database, b"original")?;
            fs::write(&replacement, b"replacement")?;
            fs::write(sqlite_sidecar(&database, "-wal"), b"original wal")?;
            fs::write(sqlite_sidecar(&database, "-shm"), b"original shm")?;
            {
                let mut transaction =
                    ReplacementTransaction::new(&database, &replacement, "recovery", true)?;
                transaction.quarantine_sidecars()?;
                if phase >= 2 {
                    transaction.displace_original()?;
                }
                if phase >= 3 {
                    transaction.install_replacement()?;
                }
                // Simulate an early return at this phase. Drop must undo it.
            }
            assert_eq!(fs::read(&database)?, b"original");
            assert_eq!(fs::read(&replacement)?, b"replacement");
            assert_eq!(
                fs::read(sqlite_sidecar(&database, "-wal"))?,
                b"original wal"
            );
            assert_eq!(
                fs::read(sqlite_sidecar(&database, "-shm"))?,
                b"original shm"
            );
            let displaced = database.with_extension("sqlite.recovery");
            assert!(!displaced.exists());
            assert!(!sqlite_sidecar(&displaced, "-wal").exists());
            assert!(!sqlite_sidecar(&displaced, "-shm").exists());
        }
        Ok(())
    }
}
