//! Fingerprint-gated and content-blind SQLite observation.

use doctor_core::{DatabaseSample, DoctorError, LogLevel, RedactedString, RowMetadata};
use doctor_os::sample_files;
use rusqlite::{Connection, OpenFlags, OptionalExtension, params};
use sha2::{Digest, Sha256};
use std::collections::{BTreeSet, HashSet};
use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::str::FromStr;
use std::time::Duration;

pub const GUARD_TRIGGER_NAME: &str = "codex_log_doctor_level_guard";
pub const GUARD_DROP_TRACE_SQL: &str = "CREATE TRIGGER codex_log_doctor_level_guard BEFORE INSERT ON logs \
     WHEN upper(NEW.level) = 'TRACE' BEGIN SELECT RAISE(IGNORE); END;";
pub const GUARD_DROP_TRACE_DEBUG_SQL: &str = "CREATE TRIGGER codex_log_doctor_level_guard BEFORE INSERT ON logs \
     WHEN upper(NEW.level) IN ('TRACE','DEBUG') BEGIN SELECT RAISE(IGNORE); END;";
const REQUIRED_COLUMNS: [&str; 4] = ["id", "ts", "level", "target"];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SchemaFingerprint {
    pub digest: String,
    pub without_doctor_guard: String,
    pub user_version: i64,
    pub application_id: i64,
    pub migration_versions: Vec<i64>,
    pub triggers: Vec<String>,
}

#[derive(Debug, Clone, Default)]
pub struct SupportedSchemaRegistry {
    fingerprints: HashSet<String>,
}

impl SupportedSchemaRegistry {
    #[must_use]
    pub fn with_builtin_codex_schemas() -> Self {
        let mut registry = Self::default();
        if let Ok(fingerprint) = canonical_codex_logs_v2_fingerprint() {
            registry.insert(fingerprint.digest);
            registry.insert(fingerprint.without_doctor_guard);
        }
        registry
    }

    pub fn insert(&mut self, fingerprint: impl Into<String>) {
        self.fingerprints.insert(fingerprint.into());
    }

    #[must_use]
    pub fn supports(&self, fingerprint: &SchemaFingerprint) -> bool {
        self.fingerprints.contains(&fingerprint.digest)
            || self
                .fingerprints
                .contains(&fingerprint.without_doctor_guard)
    }

    #[must_use]
    pub fn all(&self) -> Vec<String> {
        let mut values = self.fingerprints.iter().cloned().collect::<Vec<_>>();
        values.sort();
        values
    }
}

#[derive(Debug, Clone)]
pub struct SafeReader {
    pub database: PathBuf,
    pub recent_rows: usize,
    pub busy_timeout: Duration,
}

impl SafeReader {
    #[must_use]
    pub fn new(database: PathBuf) -> Self {
        Self {
            database,
            recent_rows: 10_000,
            busy_timeout: Duration::from_millis(50),
        }
    }

    pub fn sample(
        &self,
        registry: &SupportedSchemaRegistry,
    ) -> Result<DatabaseSample, DoctorError> {
        let connection = open_read_only(&self.database, self.busy_timeout)?;
        let fingerprint = schema_fingerprint(&connection)?;
        let columns = logs_columns(&connection)?;
        if !REQUIRED_COLUMNS
            .iter()
            .all(|required| columns.contains(*required))
        {
            return Err(DoctorError::UnsupportedSchema(
                "logs table is missing required metadata columns".into(),
            ));
        }

        let files = sample_files(&self.database);
        let max_log_id = connection
            .query_row("SELECT MAX(id) FROM logs", [], |row| row.get(0))
            .optional()
            .map_err(map_sqlite_error)?
            .flatten();
        let page_size = pragma_u64(&connection, "page_size")?;
        let page_count = pragma_u64(&connection, "page_count")?;
        let freelist_count = pragma_u64(&connection, "freelist_count")?;
        let journal_mode = connection
            .query_row("PRAGMA journal_mode", [], |row| row.get::<_, String>(0))
            .optional()
            .map_err(map_sqlite_error)?;

        Ok(DatabaseSample {
            path: self.database.clone(),
            database_bytes: files.database_bytes,
            wal_bytes: files.wal_bytes,
            shm_bytes: files.shm_bytes,
            page_size,
            page_count,
            freelist_count,
            max_log_id,
            recent_rows: recent_metadata(&connection, &columns, self.recent_rows)?,
            schema_fingerprint: fingerprint.digest.clone(),
            schema_supported: registry.supports(&fingerprint),
            journal_mode,
        })
    }
}

/// Opens a SQLite database through an explicit `file:` URI with `mode=ro` and
/// applies the project's bounded, query-only metadata connection policy.
pub fn open_read_only(path: &Path, busy_timeout: Duration) -> Result<Connection, DoctorError> {
    let uri = sqlite_read_only_uri(path)?;
    let connection = Connection::open_with_flags(
        uri,
        OpenFlags::SQLITE_OPEN_READ_ONLY
            | OpenFlags::SQLITE_OPEN_NO_MUTEX
            | OpenFlags::SQLITE_OPEN_URI,
    )
    .map_err(map_sqlite_error)?;
    connection
        .busy_timeout(busy_timeout)
        .map_err(map_sqlite_error)?;
    connection
        .execute_batch(
            "PRAGMA query_only=ON;\nPRAGMA cache_size=-2048;\nPRAGMA trusted_schema=OFF;",
        )
        .map_err(map_sqlite_error)?;
    Ok(connection)
}

fn sqlite_read_only_uri(path: &Path) -> Result<String, DoctorError> {
    let absolute = fs::canonicalize(path)?;
    let absolute_text = absolute.to_string_lossy();
    let portable = if let Some(unc) = absolute_text.strip_prefix(r"\\?\UNC\") {
        format!(r"\\{unc}")
    } else {
        absolute_text
            .strip_prefix(r"\\?\")
            .unwrap_or(&absolute_text)
            .to_owned()
    };
    let normalized = portable.replace('\\', "/");
    let mut encoded = String::with_capacity(normalized.len());
    for byte in normalized.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'/' | b':' | b'-' | b'.' | b'_' | b'~') {
            encoded.push(char::from(byte));
        } else {
            use std::fmt::Write as _;
            write!(encoded, "%{byte:02X}")
                .map_err(|error| DoctorError::Internal(error.to_string()))?;
        }
    }
    Ok(format!("file:{encoded}?mode=ro"))
}

fn pragma_u64(connection: &Connection, name: &str) -> Result<Option<u64>, DoctorError> {
    let statement = match name {
        "page_size" => "PRAGMA page_size",
        "page_count" => "PRAGMA page_count",
        "freelist_count" => "PRAGMA freelist_count",
        _ => return Err(DoctorError::Internal(format!("unsupported PRAGMA {name}"))),
    };
    connection
        .query_row(statement, [], |row| row.get::<_, i64>(0))
        .optional()
        .map_err(map_sqlite_error)
        .map(|value| value.and_then(|number| u64::try_from(number).ok()))
}

fn recent_metadata(
    connection: &Connection,
    columns: &BTreeSet<String>,
    limit: usize,
) -> Result<Vec<RowMetadata>, DoctorError> {
    let estimated = if columns.contains("estimated_bytes") {
        "estimated_bytes"
    } else {
        "NULL"
    };
    let thread = if columns.contains("thread_id") {
        "thread_id IS NOT NULL"
    } else {
        "0"
    };
    let process = if columns.contains("process_uuid") {
        "process_uuid IS NOT NULL"
    } else {
        "0"
    };
    // These identifiers are selected only from a fixed allowlist above. The
    // query never names or reads content-bearing columns.
    let sql = format!(
        "SELECT id, ts, level, target, {estimated}, {thread}, {process} \
         FROM logs ORDER BY id DESC LIMIT ?1"
    );
    let limit = i64::try_from(limit.min(100_000)).unwrap_or(100_000);
    let mut statement = connection.prepare(&sql).map_err(map_sqlite_error)?;
    let rows = statement
        .query_map(params![limit], |row| {
            let raw_level: String = row.get(2)?;
            let estimated: Option<i64> = row.get(4)?;
            Ok(RowMetadata {
                id: row.get(0)?,
                timestamp: row.get(1)?,
                level: LogLevel::from_str(&raw_level).unwrap_or(LogLevel::Unknown),
                target: RedactedString(capped_target(row.get::<_, String>(3)?)),
                estimated_bytes: estimated.and_then(|value| u64::try_from(value).ok()),
                has_thread_id: row.get(5)?,
                has_process_uuid: row.get(6)?,
            })
        })
        .map_err(map_sqlite_error)?;
    rows.collect::<Result<Vec<_>, _>>()
        .map_err(map_sqlite_error)
}

fn capped_target(value: String) -> String {
    const MAX_TARGET_CHARS: usize = 512;
    value.chars().take(MAX_TARGET_CHARS).collect()
}

pub fn schema_fingerprint(connection: &Connection) -> Result<SchemaFingerprint, DoctorError> {
    let user_version = connection
        .query_row("PRAGMA user_version", [], |row| row.get(0))
        .map_err(map_sqlite_error)?;
    let application_id = connection
        .query_row("PRAGMA application_id", [], |row| row.get(0))
        .map_err(map_sqlite_error)?;
    let migration_versions = migration_versions(connection)?;
    let objects = schema_objects(connection)?;
    let columns = table_info_components(connection, "logs")?;
    let triggers = objects
        .iter()
        .filter(|component| component.starts_with("trigger|"))
        .filter_map(|component| component.split('|').nth(1).map(str::to_owned))
        .collect::<Vec<_>>();
    let base = fingerprint_input(
        user_version,
        application_id,
        &migration_versions,
        &objects,
        &columns,
        false,
    );
    let without_guard = fingerprint_input(
        user_version,
        application_id,
        &migration_versions,
        &objects,
        &columns,
        true,
    );
    Ok(SchemaFingerprint {
        digest: hash_text(&base),
        without_doctor_guard: hash_text(&without_guard),
        user_version,
        application_id,
        migration_versions,
        triggers,
    })
}

fn fingerprint_input(
    user_version: i64,
    application_id: i64,
    migrations: &[i64],
    objects: &[String],
    columns: &[String],
    remove_doctor_guard: bool,
) -> String {
    let mut components = vec![
        format!("user_version={user_version}"),
        format!("application_id={application_id}"),
        format!("migrations={migrations:?}"),
    ];
    components.extend(
        objects
            .iter()
            .filter(|component| !(remove_doctor_guard && is_approved_guard_component(component)))
            .cloned(),
    );
    components.extend(columns.iter().cloned());
    components.join("\n")
}

fn is_approved_guard_component(component: &str) -> bool {
    [GUARD_DROP_TRACE_SQL, GUARD_DROP_TRACE_DEBUG_SQL]
        .iter()
        .any(|sql| {
            component
                == format!(
                    "trigger|{GUARD_TRIGGER_NAME}|{}",
                    normalize_sql(sql).trim_end_matches(';')
                )
        })
}

fn schema_objects(connection: &Connection) -> Result<Vec<String>, DoctorError> {
    let mut statement = connection
        .prepare(
            "SELECT type, name, COALESCE(sql, '') FROM sqlite_master \
             WHERE type IN ('table','index','trigger') ORDER BY type, name",
        )
        .map_err(map_sqlite_error)?;
    let rows = statement
        .query_map([], |row| {
            let object_type: String = row.get(0)?;
            let name: String = row.get(1)?;
            let sql: String = row.get(2)?;
            Ok(format!(
                "{}|{}|{}",
                object_type.to_ascii_lowercase(),
                name.to_ascii_lowercase(),
                normalize_sql(&sql)
            ))
        })
        .map_err(map_sqlite_error)?;
    rows.collect::<Result<Vec<_>, _>>()
        .map_err(map_sqlite_error)
}

fn table_info_components(connection: &Connection, table: &str) -> Result<Vec<String>, DoctorError> {
    if table != "logs" {
        return Err(DoctorError::UnsupportedSchema(table.into()));
    }
    let mut statement = connection
        .prepare("PRAGMA table_info(logs)")
        .map_err(map_sqlite_error)?;
    let rows = statement
        .query_map([], |row| {
            let cid: i64 = row.get(0)?;
            let name: String = row.get(1)?;
            let data_type: String = row.get(2)?;
            let not_null: i64 = row.get(3)?;
            let default_value: Option<String> = row.get(4)?;
            let primary_key: i64 = row.get(5)?;
            Ok(format!(
                "column|{cid}|{}|{}|{not_null}|{}|{primary_key}",
                name.to_ascii_lowercase(),
                data_type.to_ascii_lowercase(),
                default_value.unwrap_or_default().to_ascii_lowercase()
            ))
        })
        .map_err(map_sqlite_error)?;
    rows.collect::<Result<Vec<_>, _>>()
        .map_err(map_sqlite_error)
}

fn logs_columns(connection: &Connection) -> Result<BTreeSet<String>, DoctorError> {
    Ok(table_info_components(connection, "logs")?
        .iter()
        .filter_map(|component| component.split('|').nth(2))
        .map(str::to_owned)
        .collect())
}

fn migration_versions(connection: &Connection) -> Result<Vec<i64>, DoctorError> {
    let exists: bool = connection
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type='table' AND name='_sqlx_migrations')",
            [],
            |row| row.get(0),
        )
        .map_err(map_sqlite_error)?;
    if !exists {
        return Ok(Vec::new());
    }
    let mut statement = connection
        .prepare("SELECT version FROM _sqlx_migrations WHERE success=1 ORDER BY version")
        .map_err(map_sqlite_error)?;
    let rows = statement
        .query_map([], |row| row.get(0))
        .map_err(map_sqlite_error)?;
    rows.collect::<Result<Vec<_>, _>>()
        .map_err(map_sqlite_error)
}

fn normalize_sql(sql: &str) -> String {
    sql.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_ascii_lowercase()
}

fn hash_text(value: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(value.as_bytes());
    hex::encode(hasher.finalize())
}

pub fn discover_codex_home(explicit: Option<&Path>, configured: Option<&Path>) -> Option<PathBuf> {
    let mut candidates = Vec::new();
    candidates.extend(explicit.map(Path::to_path_buf));
    if let Some(home) = env::var_os("CODEX_HOME") {
        candidates.push(PathBuf::from(home));
    }
    candidates.extend(configured.map(Path::to_path_buf));
    if let Some(user) = directories::UserDirs::new() {
        candidates.push(user.home_dir().join(".codex"));
        #[cfg(target_os = "macos")]
        candidates.push(user.home_dir().join("Library/Application Support/Codex"));
        #[cfg(target_os = "linux")]
        candidates.push(user.home_dir().join(".local/share/codex"));
    }
    #[cfg(target_os = "windows")]
    {
        candidates.extend(env::var_os("APPDATA").map(|path| PathBuf::from(path).join("Codex")));
        candidates.extend(
            env::var_os("LOCALAPPDATA").map(|path| PathBuf::from(path).join("OpenAI/Codex")),
        );
    }
    candidates.into_iter().find(|path| path.is_dir())
}

pub fn discover_log_databases(home: &Path) -> Result<Vec<PathBuf>, DoctorError> {
    let mut databases = fs::read_dir(home)?
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| {
            let name = path
                .file_name()
                .and_then(|value| value.to_str())
                .unwrap_or_default();
            name == "logs.sqlite" || (name.starts_with("logs_") && name.ends_with(".sqlite"))
        })
        .filter(|path| is_log_database(path))
        .collect::<Vec<_>>();
    databases.sort();
    Ok(databases)
}

fn is_log_database(path: &Path) -> bool {
    open_read_only(path, Duration::from_millis(50))
        .and_then(|connection| logs_columns(&connection))
        .is_ok_and(|columns| {
            REQUIRED_COLUMNS
                .iter()
                .all(|required| columns.contains(*required))
        })
}

pub fn canonical_codex_logs_v2_fingerprint() -> Result<SchemaFingerprint, DoctorError> {
    let connection = Connection::open_in_memory().map_err(map_sqlite_error)?;
    create_canonical_codex_schema(&connection)?;
    schema_fingerprint(&connection)
}

pub fn create_canonical_codex_schema(connection: &Connection) -> Result<(), DoctorError> {
    connection
        .execute_batch(
            "CREATE TABLE _sqlx_migrations (\n\
                version BIGINT PRIMARY KEY,\n\
                description TEXT NOT NULL,\n\
                installed_on TIMESTAMP NOT NULL DEFAULT CURRENT_TIMESTAMP,\n\
                success BOOLEAN NOT NULL,\n\
                checksum BLOB NOT NULL,\n\
                execution_time BIGINT NOT NULL\n\
             );\n\
             INSERT INTO _sqlx_migrations(version,description,success,checksum,execution_time)\n\
             VALUES(1,'logs',1,X'00',0),(2,'logs feedback log body',1,X'00',0);\n\
             CREATE TABLE logs (\n\
                id INTEGER PRIMARY KEY AUTOINCREMENT,\n\
                ts INTEGER NOT NULL,\n\
                ts_nanos INTEGER NOT NULL,\n\
                level TEXT NOT NULL,\n\
                target TEXT NOT NULL,\n\
                feedback_log_body TEXT,\n\
                module_path TEXT,\n\
                file TEXT,\n\
                line INTEGER,\n\
                thread_id TEXT,\n\
                process_uuid TEXT,\n\
                estimated_bytes INTEGER NOT NULL DEFAULT 0\n\
             );\n\
             CREATE INDEX idx_logs_process_uuid_threadless_ts\n\
               ON logs(process_uuid, ts DESC, ts_nanos DESC, id DESC) WHERE thread_id IS NULL;\n\
             CREATE INDEX idx_logs_thread_id ON logs(thread_id);\n\
             CREATE INDEX idx_logs_thread_id_ts ON logs(thread_id, ts DESC, ts_nanos DESC, id DESC);\n\
             CREATE INDEX idx_logs_ts ON logs(ts DESC, ts_nanos DESC, id DESC);",
        )
        .map_err(map_sqlite_error)
}

fn map_sqlite_error(error: rusqlite::Error) -> DoctorError {
    match &error {
        rusqlite::Error::SqliteFailure(code, _)
            if matches!(
                code.code,
                rusqlite::ErrorCode::DatabaseBusy | rusqlite::ErrorCode::DatabaseLocked
            ) =>
        {
            DoctorError::Busy(error.to_string())
        }
        _ => DoctorError::InvalidConfiguration(format!("SQLite error: {error}")),
    }
}

#[cfg(test)]
#[path = "tests.rs"]
mod tests;
