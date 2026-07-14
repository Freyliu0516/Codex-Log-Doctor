//! Synthetic fixtures containing unmistakable canary content.

use doctor_core::DoctorError;
use doctor_sqlite::create_canonical_codex_schema;
use rusqlite::{Connection, params};
use std::path::Path;

pub const CONTENT_CANARY: &str = "SECRET_PROMPT_CANARY_NEVER_COLLECT";

pub fn create_database(path: &Path, rows: usize, trace_percent: u8) -> Result<(), DoctorError> {
    let mut connection = Connection::open(path)
        .map_err(|error| DoctorError::Internal(format!("SQLite error: {error}")))?;
    create_canonical_codex_schema(&connection)?;
    let transaction = connection
        .transaction()
        .map_err(|error| DoctorError::Internal(format!("SQLite error: {error}")))?;
    {
        let mut statement = transaction
            .prepare(
                "INSERT INTO logs(ts,ts_nanos,level,target,feedback_log_body,estimated_bytes) \
                 VALUES(?1,0,?2,?3,?4,?5)",
            )
            .map_err(|error| DoctorError::Internal(format!("SQLite error: {error}")))?;
        for index in 0..rows {
            let level = if index % 100 < usize::from(trace_percent) {
                "TRACE"
            } else {
                "INFO"
            };
            statement
                .execute(params![
                    i64::try_from(index).unwrap_or(i64::MAX),
                    level,
                    "synthetic.target",
                    CONTENT_CANARY,
                    if level == "TRACE" { 512 } else { 64 }
                ])
                .map_err(|error| DoctorError::Internal(format!("SQLite error: {error}")))?;
        }
    }
    transaction
        .commit()
        .map_err(|error| DoctorError::Internal(format!("SQLite error: {error}")))
}
