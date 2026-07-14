use super::*;

fn process(pid: u32, started_at: Option<DateTime<Utc>>, written: u64) -> ProcessSample {
    ProcessSample {
        pid,
        executable_hash: "hash".into(),
        started_at,
        read_bytes_total: Some(written / 2),
        write_bytes_total: Some(written),
        cpu_time_ms: Some(1),
        rss_bytes: Some(2),
        opens_database: true,
    }
}

#[test]
fn rate_delta_uses_monotonic_counters() {
    let started = Some(Utc::now());
    let delta = calculate_rate_delta(
        &process(1, started, 1_000),
        &process(1, started, 3_000),
        Duration::from_secs(2),
    );
    assert_eq!(delta.write_bytes, Some(2_000));
    assert_eq!(delta.write_bytes_per_second, Some(1_000.0));
    assert!(!delta.counter_reset);
    assert!(!delta.process_restarted);
}

#[test]
fn counter_reset_never_produces_negative_rate() {
    let started = Some(Utc::now());
    let delta = calculate_rate_delta(
        &process(1, started, 3_000),
        &process(1, started, 1_000),
        Duration::from_secs(1),
    );
    assert_eq!(delta.write_bytes, None);
    assert_eq!(delta.write_bytes_per_second, None);
    assert!(delta.counter_reset);
}

#[test]
fn restart_reestablishes_baseline() {
    let before = process(1, Some(Utc::now()), 10_000);
    let after = process(2, Some(Utc::now()), 100);
    let delta = calculate_rate_delta(&before, &after, Duration::from_secs(1));
    assert!(delta.process_restarted);
    assert_eq!(delta.write_bytes_per_second, None);
}

#[test]
fn activity_detects_insert_delete_churn_without_file_growth() {
    let mut before = DatabaseSample::empty(PathBuf::from("logs.sqlite"));
    before.max_log_id = Some(100);
    before.database_bytes = 4_096;
    before.recent_rows = vec![];
    let mut after = before.clone();
    after.max_log_id = Some(350);
    after.recent_rows = vec![RowMetadata {
        id: 350,
        timestamp: 0,
        level: LogLevel::Trace,
        target: RedactedString("target".into()),
        estimated_bytes: Some(100),
        has_thread_id: false,
        has_process_uuid: true,
    }];
    let delta = calculate_activity_delta(&before, &after);
    assert_eq!(delta.insert_delta, 250);
    assert!((delta.churn_ratio - 250.0).abs() < f64::EPSILON);
    assert_eq!(delta.database_bytes_delta, 0);
}
