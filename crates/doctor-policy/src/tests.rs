use super::*;
use doctor_core::{DatabaseSample, LogLevel, RedactedString, RowMetadata};
use std::path::PathBuf;
use std::time::Duration;

#[test]
fn trace_severity_uses_estimated_byte_ratio() {
    let mut database = DatabaseSample::empty(PathBuf::from("logs.sqlite"));
    database.schema_supported = true;
    database.recent_rows = vec![
        RowMetadata {
            id: 1,
            timestamp: 0,
            level: LogLevel::Trace,
            target: RedactedString("trace".into()),
            estimated_bytes: Some(900),
            has_thread_id: false,
            has_process_uuid: true,
        },
        RowMetadata {
            id: 2,
            timestamp: 0,
            level: LogLevel::Warn,
            target: RedactedString("warn".into()),
            estimated_bytes: Some(100),
            has_thread_id: false,
            has_process_uuid: true,
        },
    ];
    let findings =
        Analyzer::new(ThresholdConfig::default(), 3).analyze_snapshot(&database, 1, false, false);
    let trace = findings
        .iter()
        .find(|finding| finding.code == FindingCode::TraceDominant);
    assert_eq!(
        trace.map(|finding| finding.severity),
        Some(Severity::Critical)
    );
}

#[test]
fn churn_requires_three_consecutive_windows() {
    let mut analyzer = Analyzer::new(ThresholdConfig::default(), 3);
    let rate = RateDelta {
        elapsed: Duration::from_secs(1),
        read_bytes: Some(0),
        write_bytes: Some(0),
        read_bytes_per_second: Some(0.0),
        write_bytes_per_second: Some(0.0),
        counter_reset: false,
        process_restarted: false,
    };
    let activity = ActivityDelta {
        insert_delta: 100,
        retained_delta: 1,
        churn_ratio: 100.0,
        database_bytes_delta: 0,
        wal_bytes_delta: 0,
    };
    assert!(analyzer.analyze_window(&rate, &activity).is_empty());
    assert!(analyzer.analyze_window(&rate, &activity).is_empty());
    assert!(
        analyzer
            .analyze_window(&rate, &activity)
            .iter()
            .any(|finding| finding.code == FindingCode::InsertDeleteChurn)
    );
}

#[test]
fn process_restart_resets_write_baseline() {
    let mut analyzer = Analyzer::new(ThresholdConfig::default(), 1);
    let rate = RateDelta {
        elapsed: Duration::from_secs(1),
        read_bytes: None,
        write_bytes: None,
        read_bytes_per_second: None,
        write_bytes_per_second: None,
        counter_reset: false,
        process_restarted: true,
    };
    let activity = ActivityDelta {
        insert_delta: 0,
        retained_delta: 0,
        churn_ratio: 0.0,
        database_bytes_delta: 0,
        wal_bytes_delta: 0,
    };
    assert!(analyzer.analyze_window(&rate, &activity).is_empty());
}
