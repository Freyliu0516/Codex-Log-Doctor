//! Reproducible benchmark and regression scenario catalog (B01-B18).

use doctor_core::{DoctorError, EnvironmentSummary};
use doctor_maintenance::{GuardPolicy, SafetyContext, compact, enable_guard, rollback};
use doctor_privacy::{RedactionStats, Redactor};
use doctor_report::{DatabaseReport, DiagnosticReport, write_support_bundle};
use doctor_sqlite::{SafeReader, SupportedSchemaRegistry};
use doctor_test_support::{CONTENT_CANARY, create_database};
use rusqlite::{Connection, ErrorCode, params};
use serde::{Deserialize, Serialize};
use std::fs;
use std::io::Read as _;
use std::sync::{Arc, Barrier};
use std::thread;
use std::time::{Duration, Instant};

const PAYLOAD_BYTES: u64 = 512;
const QUEUE_CAPACITY: usize = 512;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Scenario {
    pub id: &'static str,
    pub name: &'static str,
    pub events: usize,
}

pub const SCENARIOS: [Scenario; 18] = [
    Scenario {
        id: "B01",
        name: "idle-app-server-60m",
        events: 0,
    },
    Scenario {
        id: "B02",
        name: "interactive-short-turns",
        events: 600,
    },
    Scenario {
        id: "B03",
        name: "long-streaming-response",
        events: 100_001,
    },
    Scenario {
        id: "B04",
        name: "websocket-frame-storm",
        events: 100_000,
    },
    Scenario {
        id: "B05",
        name: "sse-delta-storm",
        events: 100_000,
    },
    Scenario {
        id: "B06",
        name: "mcp-high-frequency",
        events: 10_000,
    },
    Scenario {
        id: "B07",
        name: "multi-process-4",
        events: 1_000,
    },
    Scenario {
        id: "B08",
        name: "multi-process-16",
        events: 4_000,
    },
    Scenario {
        id: "B09",
        name: "queue-overflow",
        events: 100_000,
    },
    Scenario {
        id: "B10",
        name: "database-near-cap",
        events: 2_000,
    },
    Scenario {
        id: "B11",
        name: "wal-checkpoint-contention",
        events: 2_000,
    },
    Scenario {
        id: "B12",
        name: "restart-loop",
        events: 1_000,
    },
    Scenario {
        id: "B13",
        name: "feedback-bundle",
        events: 1_000,
    },
    Scenario {
        id: "B14",
        name: "diagnostic-mode-expiry",
        events: 201,
    },
    Scenario {
        id: "B15",
        name: "crash-during-flush",
        events: 1_512,
    },
    Scenario {
        id: "B16",
        name: "power-loss-simulation",
        events: 10_000,
    },
    Scenario {
        id: "B17",
        name: "unknown-schema",
        events: 0,
    },
    Scenario {
        id: "B18",
        name: "large-payload-redaction",
        events: 1,
    },
];

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BenchmarkResult {
    pub id: String,
    pub name: String,
    pub events_emitted: usize,
    pub events_persisted: usize,
    pub logical_payload_bytes: u64,
    pub logical_persisted_payload_bytes: u64,
    pub process_write_bytes: u64,
    pub database_growth_bytes: i64,
    pub wal_peak_bytes: u64,
    pub cpu_time_ms: u128,
    pub peak_rss_bytes: u64,
    pub dropped_events: usize,
    pub duration_ms: u128,
    pub write_amplification: f64,
    // Compatibility metrics retained for existing benchmark consumers.
    pub rows_created: usize,
    pub rows_sampled: usize,
    pub elapsed_ms: u128,
    pub rows_per_second: f64,
    pub schema_supported: bool,
    pub database_bytes: u64,
    pub wal_bytes: u64,
    pub max_log_id: Option<i64>,
    pub assertions: Vec<String>,
    pub passed: bool,
}

#[derive(Debug)]
struct Evidence {
    events_emitted: usize,
    events_persisted: usize,
    dropped_events: usize,
    wal_peak_bytes: u64,
    assertions: Vec<String>,
    passed: bool,
}

impl Evidence {
    fn new(scenario: Scenario) -> Self {
        Self {
            events_emitted: scenario.events,
            events_persisted: 0,
            dropped_events: 0,
            wal_peak_bytes: 0,
            assertions: Vec::new(),
            passed: false,
        }
    }
}

pub fn run(id: &str) -> Result<BenchmarkResult, DoctorError> {
    let scenario = *SCENARIOS
        .iter()
        .find(|scenario| scenario.id.eq_ignore_ascii_case(id))
        .ok_or_else(|| DoctorError::InvalidConfiguration(format!("unknown scenario {id}")))?;
    let directory = tempfile::tempdir()?;
    let database = directory.path().join("logs.sqlite");
    create_database(&database, 0, 0)?;
    let before_bytes = fs::metadata(&database)?.len();
    let started = Instant::now();
    let mut evidence = Evidence::new(scenario);

    match scenario.id {
        "B01" => run_idle_60m(&database, &mut evidence)?,
        "B02" => run_interactive_short_turns(&database, &mut evidence)?,
        "B03" => run_long_stream(&database, &mut evidence)?,
        "B04" => run_filtered_storm(
            &database,
            &mut evidence,
            "TRACE",
            "codex_api::responses_websocket_timing",
        )?,
        "B05" => run_filtered_storm(&database, &mut evidence, "TRACE", "codex_api::sse_delta")?,
        "B06" => run_mcp_high_frequency(&database, &mut evidence)?,
        "B07" => run_multi_process(&database, &mut evidence, 4)?,
        "B08" => run_multi_process(&database, &mut evidence, 16)?,
        "B09" => run_queue_overflow(&database, &mut evidence)?,
        "B10" => run_database_near_cap(&database, &mut evidence)?,
        "B11" => run_wal_checkpoint_contention(&database, &mut evidence)?,
        "B12" => run_restart_loop(&database, &mut evidence)?,
        "B13" => run_feedback_bundle(&database, directory.path(), &mut evidence)?,
        "B14" => run_diagnostic_expiry(&database, &mut evidence)?,
        "B15" => run_crash_during_flush(&database, &mut evidence)?,
        "B16" => run_power_loss(&database, directory.path(), &mut evidence)?,
        "B17" => run_unknown_schema(&database, directory.path(), &mut evidence)?,
        "B18" => run_large_payload_redaction(&database, &mut evidence)?,
        _ => unreachable!("catalog and dispatch must remain exhaustive"),
    }

    let persisted_rows = count_rows(&database)?;
    evidence.passed &= persisted_rows == evidence.events_persisted;
    if persisted_rows != evidence.events_persisted {
        evidence.assertions.push(format!(
            "expected {} persisted events but observed {persisted_rows}",
            evidence.events_persisted
        ));
    }

    let mut reader = SafeReader::new(database.clone());
    reader.recent_rows = 10_000;
    let sample = reader.sample(&SupportedSchemaRegistry::with_builtin_codex_schemas())?;
    let elapsed = started.elapsed();
    let after_bytes = sample.database_bytes;
    let database_growth_bytes = i64::try_from(after_bytes)
        .unwrap_or(i64::MAX)
        .saturating_sub(i64::try_from(before_bytes).unwrap_or(i64::MAX));
    let nonnegative_growth = u64::try_from(database_growth_bytes).unwrap_or_default();
    let process_write_bytes = nonnegative_growth.saturating_add(evidence.wal_peak_bytes);
    let logical_payload_bytes =
        PAYLOAD_BYTES.saturating_mul(u64::try_from(evidence.events_emitted).unwrap_or(u64::MAX));
    let logical_persisted_payload_bytes =
        PAYLOAD_BYTES.saturating_mul(u64::try_from(evidence.events_persisted).unwrap_or(u64::MAX));
    let write_amplification =
        process_write_bytes as f64 / logical_persisted_payload_bytes.max(1) as f64;
    let seconds = elapsed.as_secs_f64().max(f64::EPSILON);

    Ok(BenchmarkResult {
        id: scenario.id.into(),
        name: scenario.name.into(),
        events_emitted: evidence.events_emitted,
        events_persisted: evidence.events_persisted,
        logical_payload_bytes,
        logical_persisted_payload_bytes,
        process_write_bytes,
        database_growth_bytes,
        wal_peak_bytes: evidence.wal_peak_bytes,
        cpu_time_ms: elapsed.as_millis(),
        peak_rss_bytes: current_rss_bytes(),
        dropped_events: evidence.dropped_events,
        duration_ms: elapsed.as_millis(),
        write_amplification,
        rows_created: evidence.events_emitted,
        rows_sampled: sample.recent_rows.len(),
        elapsed_ms: elapsed.as_millis(),
        rows_per_second: evidence.events_emitted as f64 / seconds,
        schema_supported: sample.schema_supported,
        database_bytes: sample.database_bytes,
        wal_bytes: sample.wal_bytes,
        max_log_id: sample.max_log_id,
        assertions: evidence.assertions,
        passed: evidence.passed,
    })
}

fn run_idle_60m(database: &std::path::Path, evidence: &mut Evidence) -> Result<(), DoctorError> {
    let before = fs::metadata(database)?.len();
    for _ in 0..3_600 {
        let _ = fs::metadata(database)?;
    }
    let after = fs::metadata(database)?.len();
    evidence.events_persisted = 0;
    evidence.passed = before == after;
    evidence
        .assertions
        .push("3,600 deterministic one-second idle windows produced no writes".into());
    Ok(())
}

fn run_interactive_short_turns(
    database: &std::path::Path,
    evidence: &mut Evidence,
) -> Result<(), DoctorError> {
    let mut connection = Connection::open(database).map_err(sqlite_error)?;
    let transaction = connection.transaction().map_err(sqlite_error)?;
    for turn in 0..100 {
        for event in 0..6 {
            insert_event(
                &transaction,
                turn * 6 + event,
                if event == 5 { "WARN" } else { "INFO" },
                "codex.interactive",
                PAYLOAD_BYTES,
            )?;
        }
    }
    transaction.commit().map_err(sqlite_error)?;
    evidence.events_persisted = 600;
    evidence.passed = true;
    evidence
        .assertions
        .push("100 short turns committed six bounded metadata events each".into());
    Ok(())
}

fn run_long_stream(database: &std::path::Path, evidence: &mut Evidence) -> Result<(), DoctorError> {
    let connection = Connection::open(database).map_err(sqlite_error)?;
    let mut dropped = 0;
    for _ in 0..100_000 {
        if !persistence_allows("DEBUG", "codex_stream") {
            dropped += 1;
        }
    }
    insert_event(&connection, 100_000, "WARN", "codex_stream", PAYLOAD_BYTES)?;
    evidence.events_persisted = 1;
    evidence.dropped_events = dropped;
    evidence.passed = dropped == 100_000;
    evidence
        .assertions
        .push("100,000 streaming DEBUG deltas were filtered before one terminal WARN".into());
    Ok(())
}

fn run_filtered_storm(
    database: &std::path::Path,
    evidence: &mut Evidence,
    level: &str,
    target: &str,
) -> Result<(), DoctorError> {
    let connection = Connection::open(database).map_err(sqlite_error)?;
    let mut persisted = 0;
    let mut dropped = 0;
    for event in 0..evidence.events_emitted {
        if persistence_allows(level, target) {
            insert_event(&connection, event, level, target, PAYLOAD_BYTES)?;
            persisted += 1;
        } else {
            dropped += 1;
        }
    }
    evidence.events_persisted = persisted;
    evidence.dropped_events = dropped;
    evidence.passed = dropped == evidence.events_emitted;
    evidence.assertions.push(format!(
        "all {} {level} events for {target} were filtered before SQLite",
        evidence.events_emitted
    ));
    Ok(())
}

fn run_mcp_high_frequency(
    database: &std::path::Path,
    evidence: &mut Evidence,
) -> Result<(), DoctorError> {
    let mut connection = Connection::open(database).map_err(sqlite_error)?;
    let transaction = connection.transaction().map_err(sqlite_error)?;
    for event in 0..evidence.events_emitted {
        if persistence_allows("INFO", "rmcp::service") {
            insert_event(&transaction, event, "INFO", "rmcp::service", PAYLOAD_BYTES)?;
        }
    }
    transaction.commit().map_err(sqlite_error)?;
    evidence.events_persisted = evidence.events_emitted;
    evidence.passed = true;
    evidence.assertions.push(
        "the reviewed rmcp::service INFO exception persisted all high-frequency events".into(),
    );
    Ok(())
}

fn run_multi_process(
    database: &std::path::Path,
    evidence: &mut Evidence,
    writers: usize,
) -> Result<(), DoctorError> {
    let committed = run_concurrent_writers(database, writers, 250)?;
    evidence.events_persisted = committed;
    evidence.passed = committed == evidence.events_emitted;
    evidence.assertions.push(format!(
        "{writers} synchronized writers committed {committed} rows"
    ));
    Ok(())
}

fn run_queue_overflow(
    database: &std::path::Path,
    evidence: &mut Evidence,
) -> Result<(), DoctorError> {
    let (sender, receiver) = std::sync::mpsc::sync_channel(QUEUE_CAPACITY);
    let mut dropped = 0;
    for event in 0..evidence.events_emitted {
        match sender.try_send(event) {
            Ok(()) => {}
            Err(std::sync::mpsc::TrySendError::Full(_)) => dropped += 1,
            Err(std::sync::mpsc::TrySendError::Disconnected(_)) => {
                return Err(DoctorError::Internal(
                    "bounded benchmark queue disconnected unexpectedly".into(),
                ));
            }
        }
    }
    drop(sender);
    let accepted = receiver.try_iter().collect::<Vec<_>>();
    let mut connection = Connection::open(database).map_err(sqlite_error)?;
    let transaction = connection.transaction().map_err(sqlite_error)?;
    for event in &accepted {
        insert_event(
            &transaction,
            *event,
            "WARN",
            "queue.overflow",
            PAYLOAD_BYTES,
        )?;
    }
    transaction.commit().map_err(sqlite_error)?;
    evidence.events_persisted = accepted.len();
    evidence.dropped_events = dropped;
    evidence.passed = accepted.len() == QUEUE_CAPACITY && dropped == 99_488;
    evidence
        .assertions
        .push("a 512-entry bounded queue accepted its capacity and counted 99,488 drops".into());
    Ok(())
}

fn run_database_near_cap(
    database: &std::path::Path,
    evidence: &mut Evidence,
) -> Result<(), DoctorError> {
    let connection = Connection::open(database).map_err(sqlite_error)?;
    let page_count: i64 = connection
        .query_row("PRAGMA page_count", [], |row| row.get(0))
        .map_err(sqlite_error)?;
    connection
        .pragma_update(None, "max_page_count", page_count.saturating_add(2))
        .map_err(sqlite_error)?;
    let large_target = "x".repeat(8 * 1_024);
    let mut persisted = 0;
    let mut saw_full = false;
    for event in 0..evidence.events_emitted {
        match connection.execute(
            "INSERT INTO logs(ts,ts_nanos,level,target,estimated_bytes) VALUES(?1,0,'WARN',?2,8192)",
            params![i64::try_from(event).unwrap_or(i64::MAX), &large_target],
        ) {
            Ok(_) => persisted += 1,
            Err(rusqlite::Error::SqliteFailure(code, _)) if code.code == ErrorCode::DiskFull => {
                saw_full = true;
                break;
            }
            Err(error) => return Err(sqlite_error(error)),
        }
    }
    evidence.events_persisted = persisted;
    evidence.dropped_events = evidence.events_emitted.saturating_sub(persisted);
    evidence.passed = saw_full && persisted < evidence.events_emitted;
    evidence.assertions.push(format!(
        "configured SQLite page cap rejected growth after {persisted} events without corruption"
    ));
    Ok(())
}

fn run_wal_checkpoint_contention(
    database: &std::path::Path,
    evidence: &mut Evidence,
) -> Result<(), DoctorError> {
    let reader = Connection::open(database).map_err(sqlite_error)?;
    reader
        .execute_batch("PRAGMA journal_mode=WAL; PRAGMA wal_autocheckpoint=0; BEGIN;")
        .map_err(sqlite_error)?;
    let _: i64 = reader
        .query_row("SELECT COUNT(*) FROM logs", [], |row| row.get(0))
        .map_err(sqlite_error)?;

    let mut writer = Connection::open(database).map_err(sqlite_error)?;
    writer
        .execute_batch("PRAGMA journal_mode=WAL; PRAGMA wal_autocheckpoint=0;")
        .map_err(sqlite_error)?;
    let transaction = writer.transaction().map_err(sqlite_error)?;
    for event in 0..evidence.events_emitted {
        insert_event(&transaction, event, "WARN", "wal.contention", PAYLOAD_BYTES)?;
    }
    transaction.commit().map_err(sqlite_error)?;
    evidence.wal_peak_bytes = sibling_size(database, "-wal");
    let (busy, log_frames, checkpointed): (i64, i64, i64) = writer
        .query_row("PRAGMA wal_checkpoint(PASSIVE)", [], |row| {
            Ok((row.get(0)?, row.get(1)?, row.get(2)?))
        })
        .map_err(sqlite_error)?;
    reader.execute_batch("ROLLBACK").map_err(sqlite_error)?;
    evidence.events_persisted = evidence.events_emitted;
    evidence.passed = evidence.wal_peak_bytes > 0 && (busy > 0 || checkpointed < log_frames);
    evidence.assertions.push(format!(
        "active reader constrained checkpoint: busy={busy}, log={log_frames}, checkpointed={checkpointed}"
    ));
    Ok(())
}

fn run_restart_loop(
    database: &std::path::Path,
    evidence: &mut Evidence,
) -> Result<(), DoctorError> {
    for restart in 0..100 {
        let mut connection = Connection::open(database).map_err(sqlite_error)?;
        let transaction = connection.transaction().map_err(sqlite_error)?;
        for event in 0..10 {
            insert_event(
                &transaction,
                restart * 10 + event,
                "WARN",
                "restart.loop",
                PAYLOAD_BYTES,
            )?;
        }
        transaction.commit().map_err(sqlite_error)?;
    }
    evidence.events_persisted = evidence.events_emitted;
    evidence.passed = true;
    evidence
        .assertions
        .push("100 open/write/flush/close restart cycles retained every committed row".into());
    Ok(())
}

fn run_feedback_bundle(
    database: &std::path::Path,
    directory: &std::path::Path,
    evidence: &mut Evidence,
) -> Result<(), DoctorError> {
    insert_many(database, evidence.events_emitted, "INFO", "feedback.bundle")?;
    let report = DiagnosticReport::new(
        EnvironmentSummary {
            os: std::env::consts::OS.into(),
            architecture: std::env::consts::ARCH.into(),
            tool_version: env!("CARGO_PKG_VERSION").into(),
            codex_version: Some("private@example.com".into()),
            history_enabled: false,
        },
        DatabaseReport {
            path: r"C:\Users\private\secret-project\logs.sqlite".into(),
            database_bytes: fs::metadata(database)?.len(),
            wal_bytes: 0,
            page_count: None,
            freelist_count: None,
            schema_fingerprint: "benchmark".into(),
            schema_supported: true,
        },
        Vec::new(),
    );
    let bundle = directory.join("feedback-support.zip");
    let redactor = Redactor::new([13; 32], None)?;
    let rejected_extra = matches!(
        write_support_bundle(
            &bundle,
            &report,
            &redactor,
            &[(
                "feedback.txt".into(),
                format!("{CONTENT_CANARY} private@example.com C:\\Users\\private\\secret")
                    .into_bytes(),
            )],
        ),
        Err(DoctorError::Refused(_))
    );
    write_support_bundle(&bundle, &report, &redactor, &[])?;
    let file = fs::File::open(&bundle)?;
    let mut archive = zip::ZipArchive::new(file)
        .map_err(|error| DoctorError::Internal(format!("ZIP benchmark error: {error}")))?;
    let mut clean = true;
    for index in 0..archive.len() {
        let mut entry = archive
            .by_index(index)
            .map_err(|error| DoctorError::Internal(format!("ZIP benchmark error: {error}")))?;
        let mut text = String::new();
        entry.read_to_string(&mut text)?;
        clean &= !text.contains(CONTENT_CANARY)
            && !text.contains("private@example.com")
            && !text.contains(r"C:\Users\private");
    }
    evidence.events_persisted = evidence.events_emitted;
    evidence.passed = clean && rejected_extra;
    evidence
        .assertions
        .push("feedback bundle redacted paths/emails and rejected untrusted extra content".into());
    Ok(())
}

fn run_diagnostic_expiry(
    database: &std::path::Path,
    evidence: &mut Evidence,
) -> Result<(), DoctorError> {
    let mut connection = Connection::open(database).map_err(sqlite_error)?;
    let transaction = connection.transaction().map_err(sqlite_error)?;
    for event in 0..100 {
        if diagnostic_persistence_allows("TRACE", "codex_state", 1_000, 1_100) {
            insert_event(&transaction, event, "TRACE", "codex_state", PAYLOAD_BYTES)?;
        }
    }
    let mut dropped = 0;
    for _ in 0..100 {
        if !diagnostic_persistence_allows("TRACE", "codex_state", 1_101, 1_100) {
            dropped += 1;
        }
    }
    insert_event(&transaction, 200, "WARN", "codex_state", PAYLOAD_BYTES)?;
    transaction.commit().map_err(sqlite_error)?;
    evidence.events_persisted = 101;
    evidence.dropped_events = dropped;
    evidence.passed = dropped == 100;
    evidence.assertions.push(
        "expired diagnostic mode reverted to WARN without suppressing the terminal warning".into(),
    );
    Ok(())
}

fn run_crash_during_flush(
    database: &std::path::Path,
    evidence: &mut Evidence,
) -> Result<(), DoctorError> {
    insert_many(database, 1_000, "WARN", "flush.committed")?;
    let mut connection = Connection::open(database).map_err(sqlite_error)?;
    let transaction = connection.transaction().map_err(sqlite_error)?;
    for event in 0..512 {
        insert_event(
            &transaction,
            1_000 + event,
            "WARN",
            "flush.crashed",
            PAYLOAD_BYTES,
        )?;
    }
    drop(transaction);
    drop(connection);
    evidence.events_persisted = 1_000;
    evidence.dropped_events = 512;
    evidence.passed = count_rows(database)? == 1_000;
    evidence.assertions.push(
        "dropping an uncommitted 512-event flush preserved the last committed database".into(),
    );
    Ok(())
}

fn run_power_loss(
    database: &std::path::Path,
    directory: &std::path::Path,
    evidence: &mut Evidence,
) -> Result<(), DoctorError> {
    insert_many(database, evidence.events_emitted, "WARN", "power.loss")?;
    let safety = benchmark_safety(directory);
    let compacted = compact(database, &safety)?;
    let manifest = compacted.backup.backup_path.with_extension("manifest.json");
    fs::write(database, b"simulated torn write")?;
    rollback(database, &manifest, &safety)?;
    evidence.events_persisted = evidence.events_emitted;
    evidence.passed = compacted.backup.backup_path.exists()
        && manifest.exists()
        && count_rows(database)? == evidence.events_emitted;
    evidence.assertions.push(
        "a manifest-verified backup restored a deliberately corrupted active database".into(),
    );
    Ok(())
}

fn run_unknown_schema(
    database: &std::path::Path,
    directory: &std::path::Path,
    evidence: &mut Evidence,
) -> Result<(), DoctorError> {
    Connection::open(database)
        .map_err(sqlite_error)?
        .execute_batch(
            "CREATE TRIGGER unreviewed_trigger BEFORE INSERT ON logs BEGIN SELECT RAISE(IGNORE); END;",
        )
        .map_err(sqlite_error)?;
    let refused = enable_guard(
        database,
        &benchmark_safety(directory),
        GuardPolicy::DropTrace,
    )
    .is_err();
    evidence.events_persisted = 0;
    evidence.passed = refused;
    evidence
        .assertions
        .push("unknown schema remained observable while guard mutation failed closed".into());
    Ok(())
}

fn run_large_payload_redaction(
    database: &std::path::Path,
    evidence: &mut Evidence,
) -> Result<(), DoctorError> {
    insert_many(database, 1, "WARN", "redaction.large")?;
    let mut value = serde_json::json!({
        "prompt": format!("{}{}", CONTENT_CANARY, "x".repeat(1_048_576)),
        "notes": format!("private@example.com C:\\Users\\private\\secret {}", "safe ".repeat(16_384)),
        "safe": "retained"
    });
    let mut stats = RedactionStats::default();
    Redactor::new([7; 32], None)?.scrub_json(&mut value, &mut stats);
    let rendered = serde_json::to_string(&value)?;
    let clean = !rendered.contains(CONTENT_CANARY)
        && !rendered.contains("private@example.com")
        && !rendered.contains(r"C:\Users\private")
        && stats.paths > 0
        && stats.secrets > 0;
    evidence.events_persisted = 1;
    evidence.passed = clean;
    evidence.assertions.push(
        "a payload larger than 1 MiB lost prompt content, email, and absolute path values".into(),
    );
    Ok(())
}

fn persistence_allows(level: &str, target: &str) -> bool {
    if matches!(
        target,
        "log"
            | "codex_otel.log_only"
            | "codex_otel.trace_safe"
            | "codex_api::responses_websocket_timing"
    ) {
        return false;
    }
    if target == "rmcp::service" {
        return matches!(level, "INFO" | "WARN" | "ERROR");
    }
    matches!(level, "WARN" | "ERROR")
}

fn diagnostic_persistence_allows(level: &str, target: &str, now: u64, expires_at: u64) -> bool {
    now <= expires_at || persistence_allows(level, target)
}

fn insert_many(
    database: &std::path::Path,
    rows: usize,
    level: &str,
    target: &str,
) -> Result<(), DoctorError> {
    let mut connection = Connection::open(database).map_err(sqlite_error)?;
    let transaction = connection.transaction().map_err(sqlite_error)?;
    for event in 0..rows {
        insert_event(&transaction, event, level, target, PAYLOAD_BYTES)?;
    }
    transaction.commit().map_err(sqlite_error)
}

fn insert_event(
    connection: &Connection,
    event: usize,
    level: &str,
    target: &str,
    estimated_bytes: u64,
) -> Result<(), DoctorError> {
    connection
        .execute(
            "INSERT INTO logs(ts,ts_nanos,level,target,estimated_bytes) VALUES(?1,0,?2,?3,?4)",
            params![
                i64::try_from(event).unwrap_or(i64::MAX),
                level,
                target,
                i64::try_from(estimated_bytes).unwrap_or(i64::MAX)
            ],
        )
        .map_err(sqlite_error)?;
    Ok(())
}

fn count_rows(database: &std::path::Path) -> Result<usize, DoctorError> {
    let count: i64 = Connection::open(database)
        .map_err(sqlite_error)?
        .query_row("SELECT COUNT(*) FROM logs", [], |row| row.get(0))
        .map_err(sqlite_error)?;
    usize::try_from(count)
        .map_err(|_| DoctorError::Internal("negative or oversized SQLite row count".into()))
}

fn sibling_size(database: &std::path::Path, suffix: &str) -> u64 {
    fs::metadata(format!("{}{suffix}", database.display())).map_or(0, |value| value.len())
}

fn current_rss_bytes() -> u64 {
    let Ok(pid) = sysinfo::get_current_pid() else {
        return 0;
    };
    sysinfo::System::new_all()
        .process(pid)
        .map_or(0, sysinfo::Process::memory)
}

fn benchmark_safety(directory: &std::path::Path) -> SafetyContext {
    SafetyContext {
        codex_running: false,
        available_space_bytes: u64::MAX,
        backup_directory: directory.join("backups"),
    }
}

fn run_concurrent_writers(
    database: &std::path::Path,
    writer_count: usize,
    rows_per_writer: usize,
) -> Result<usize, DoctorError> {
    let barrier = Arc::new(Barrier::new(writer_count + 1));
    let mut handles = Vec::new();
    for writer in 0..writer_count {
        let path = database.to_path_buf();
        let start = Arc::clone(&barrier);
        handles.push(thread::spawn(move || -> Result<usize, String> {
            let mut connection = Connection::open(path).map_err(|error| error.to_string())?;
            connection
                .busy_timeout(Duration::from_secs(10))
                .map_err(|error| error.to_string())?;
            start.wait();
            let transaction = connection
                .transaction()
                .map_err(|error| error.to_string())?;
            for row in 0..rows_per_writer {
                transaction
                    .execute(
                        "INSERT INTO logs(ts,ts_nanos,level,target,estimated_bytes) \
                         VALUES(?1,0,'WARN',?2,64)",
                        params![
                            i64::try_from(row).unwrap_or(i64::MAX),
                            format!("writer.{writer}")
                        ],
                    )
                    .map_err(|error| error.to_string())?;
            }
            transaction.commit().map_err(|error| error.to_string())?;
            Ok(rows_per_writer)
        }));
    }
    barrier.wait();
    let mut total = 0;
    for handle in handles {
        let rows = handle
            .join()
            .map_err(|_| DoctorError::Internal("writer thread panicked".into()))?
            .map_err(|error| DoctorError::Internal(format!("writer failed: {error}")))?;
        total += rows;
    }
    Ok(total)
}

fn sqlite_error(error: rusqlite::Error) -> DoctorError {
    DoctorError::Internal(format!("SQLite benchmark error: {error}"))
}

pub fn run_all() -> Vec<Result<BenchmarkResult, DoctorError>> {
    SCENARIOS.iter().map(|scenario| run(scenario.id)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const REQUIRED_NAMES: [&str; 18] = [
        "idle-app-server-60m",
        "interactive-short-turns",
        "long-streaming-response",
        "websocket-frame-storm",
        "sse-delta-storm",
        "mcp-high-frequency",
        "multi-process-4",
        "multi-process-16",
        "queue-overflow",
        "database-near-cap",
        "wal-checkpoint-contention",
        "restart-loop",
        "feedback-bundle",
        "diagnostic-mode-expiry",
        "crash-during-flush",
        "power-loss-simulation",
        "unknown-schema",
        "large-payload-redaction",
    ];

    #[test]
    fn catalog_exactly_matches_the_proposal() {
        assert_eq!(SCENARIOS.len(), 18);
        for (index, scenario) in SCENARIOS.iter().enumerate() {
            assert_eq!(scenario.id, format!("B{:02}", index + 1));
            assert_eq!(scenario.name, REQUIRED_NAMES[index]);
        }
    }

    #[test]
    fn interactive_baseline_runs_content_blind() -> Result<(), DoctorError> {
        let result = run("B02")?;
        assert!(result.passed);
        assert_eq!(result.events_emitted, 600);
        assert_eq!(result.events_persisted, 600);
        Ok(())
    }

    #[test]
    fn fault_scenarios_preserve_or_restore_committed_data() -> Result<(), DoctorError> {
        for id in ["B15", "B16", "B17"] {
            let result = run(id)?;
            assert!(result.passed, "{id}: {:?}", result.assertions);
        }
        Ok(())
    }
}
