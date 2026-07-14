//! Stateful finding engine with consecutive-window confirmation.

use doctor_config::ThresholdConfig;
use doctor_core::{
    Action, ActivityDelta, Confidence, DatabaseSample, Evidence, Finding, FindingCode, RateDelta,
    Severity,
};

#[derive(Debug, Clone)]
pub struct Analyzer {
    thresholds: ThresholdConfig,
    confirmation_windows: usize,
    write_warning_windows: usize,
    write_critical_windows: usize,
    churn_windows: usize,
}

impl Analyzer {
    #[must_use]
    pub fn new(thresholds: ThresholdConfig, confirmation_windows: usize) -> Self {
        Self {
            thresholds,
            confirmation_windows: confirmation_windows.max(1),
            write_warning_windows: 0,
            write_critical_windows: 0,
            churn_windows: 0,
        }
    }

    pub fn analyze_snapshot(
        &self,
        database: &DatabaseSample,
        writer_count: usize,
        rust_log_warn: bool,
        skipped_for_lock: bool,
    ) -> Vec<Finding> {
        let mut findings = Vec::new();
        if !database.schema_supported {
            findings.push(finding(
                FindingCode::UnsupportedSchema,
                Severity::Warning,
                Confidence::High,
                "Log database schema is not in the tested fingerprint registry",
                evidence(
                    "schema_supported",
                    0.0,
                    "boolean",
                    "all mutations are disabled",
                ),
                "codex-log-doctor status --json",
                false,
            ));
        }
        if database.database_bytes > self.thresholds.database_warning_bytes {
            findings.push(finding(
                FindingCode::DatabaseOversized,
                Severity::Warning,
                Confidence::High,
                "Log database exceeds the diagnostic size threshold",
                evidence(
                    "database_bytes",
                    database.database_bytes as f64,
                    "bytes",
                    "size alone is not a physical-write measurement",
                ),
                "codex-log-doctor maintenance compact",
                true,
            ));
        }
        if database.wal_bytes > self.thresholds.wal_warning_bytes {
            findings.push(finding(
                FindingCode::WalGrowth,
                Severity::Warning,
                Confidence::High,
                "SQLite WAL exceeds the diagnostic threshold",
                evidence(
                    "wal_bytes",
                    database.wal_bytes as f64,
                    "bytes",
                    "WAL file metadata",
                ),
                "codex-log-doctor maintenance checkpoint",
                true,
            ));
        }
        if let (Some(free), Some(pages)) = (database.freelist_count, database.page_count)
            && pages > 0
        {
            let ratio = free as f64 / pages as f64;
            if ratio > self.thresholds.freelist_warning_ratio {
                findings.push(finding(
                    FindingCode::FreePageBloat,
                    Severity::Warning,
                    Confidence::High,
                    "SQLite freelist indicates reclaimable pages",
                    evidence(
                        "freelist_ratio",
                        ratio,
                        "ratio",
                        "from SQLite page metadata",
                    ),
                    "codex-log-doctor maintenance compact",
                    true,
                ));
            }
        }
        if writer_count > 1 {
            findings.push(finding(
                FindingCode::MultipleWriters,
                Severity::Warning,
                Confidence::Medium,
                "Multiple Codex processes may be writing",
                evidence(
                    "writer_processes",
                    writer_count as f64,
                    "processes",
                    "process correlation",
                ),
                "codex-log-doctor doctor",
                false,
            ));
        }
        if skipped_for_lock {
            findings.push(finding(
                FindingCode::SqliteLockContention,
                Severity::Info,
                Confidence::High,
                "Sample skipped because the database was busy",
                evidence("skipped_samples", 1.0, "samples", "no retry blocked Codex"),
                "codex-log-doctor watch",
                false,
            ));
        }

        let (trace_rows, trace_bytes, total_bytes) =
            database
                .recent_rows
                .iter()
                .fold((0_u64, 0_u64, 0_u64), |(rows, trace, total), row| {
                    let bytes = row.estimated_bytes.unwrap_or(0);
                    (
                        rows + u64::from(row.level.is_trace()),
                        trace + if row.level.is_trace() { bytes } else { 0 },
                        total.saturating_add(bytes),
                    )
                });
        if !database.recent_rows.is_empty() {
            let row_ratio = trace_rows as f64 / database.recent_rows.len() as f64;
            let byte_ratio = if total_bytes > 0 {
                trace_bytes as f64 / total_bytes as f64
            } else {
                row_ratio
            };
            if byte_ratio >= self.thresholds.trace_info_ratio {
                let severity = if byte_ratio >= self.thresholds.trace_critical_ratio {
                    Severity::Critical
                } else if byte_ratio >= self.thresholds.trace_warning_ratio {
                    Severity::Warning
                } else {
                    Severity::Info
                };
                findings.push(finding(
                    FindingCode::TraceDominant,
                    severity,
                    Confidence::High,
                    "TRACE dominates recent persisted log metadata",
                    Evidence {
                        metric: "trace_estimated_byte_ratio".into(),
                        value: byte_ratio,
                        unit: "ratio".into(),
                        note: format!("TRACE row ratio {row_ratio:.3}"),
                    },
                    "codex-log-doctor guard enable --policy drop-trace",
                    true,
                ));
                if rust_log_warn {
                    findings.push(finding(
                        FindingCode::RustLogIneffective,
                        Severity::Warning,
                        Confidence::High,
                        "RUST_LOG=warn did not prevent persisted TRACE metadata",
                        evidence(
                            "trace_rows",
                            trace_rows as f64,
                            "rows",
                            "recent bounded window",
                        ),
                        "codex-log-doctor report --format markdown",
                        false,
                    ));
                }
            }
        }
        findings
    }

    pub fn analyze_window(&mut self, rate: &RateDelta, activity: &ActivityDelta) -> Vec<Finding> {
        if rate.process_restarted || rate.counter_reset {
            self.write_warning_windows = 0;
            self.write_critical_windows = 0;
        } else if let Some(bytes_per_second) = rate.write_bytes_per_second {
            update_counter(
                &mut self.write_warning_windows,
                bytes_per_second > self.thresholds.warning_write_bytes_per_second,
            );
            update_counter(
                &mut self.write_critical_windows,
                bytes_per_second > self.thresholds.critical_write_bytes_per_second,
            );
        }
        update_counter(
            &mut self.churn_windows,
            activity.insert_delta >= self.thresholds.churn_min_inserts
                && activity.churn_ratio >= self.thresholds.churn_min_ratio,
        );

        let mut findings = Vec::new();
        if self.write_warning_windows >= self.confirmation_windows {
            let critical = self.write_critical_windows >= self.confirmation_windows;
            findings.push(finding(
                FindingCode::WriteRateHigh,
                if critical {
                    Severity::Critical
                } else {
                    Severity::Warning
                },
                Confidence::Medium,
                "Codex process sustained elevated physical writes",
                evidence(
                    "process_write_bytes_per_second",
                    rate.write_bytes_per_second.unwrap_or_default(),
                    "bytes/second",
                    "process-level correlation; may include non-log writes",
                ),
                "codex-log-doctor report",
                false,
            ));
        }
        if self.churn_windows >= self.confirmation_windows {
            findings.push(finding(
                FindingCode::InsertDeleteChurn,
                Severity::Critical,
                Confidence::High,
                "High insert/delete churn detected while retained rows remain bounded",
                evidence(
                    "churn_ratio",
                    activity.churn_ratio,
                    "ratio",
                    &format!("{} inserted IDs", activity.insert_delta),
                ),
                "codex-log-doctor guard enable --policy drop-trace",
                true,
            ));
        }
        findings
    }
}

fn update_counter(counter: &mut usize, condition: bool) {
    *counter = if condition {
        counter.saturating_add(1)
    } else {
        0
    };
}

fn evidence(metric: &str, value: f64, unit: &str, note: &str) -> Evidence {
    Evidence {
        metric: metric.into(),
        value,
        unit: unit.into(),
        note: note.into(),
    }
}

fn finding(
    code: FindingCode,
    severity: Severity,
    confidence: Confidence,
    title: &str,
    evidence: Evidence,
    command: &str,
    writes_data: bool,
) -> Finding {
    Finding {
        code,
        severity,
        confidence,
        title: title.into(),
        evidence: vec![evidence],
        remediation: vec![Action {
            command: command.into(),
            description: "Review a plan before applying any change".into(),
            writes_data,
        }],
    }
}

#[cfg(test)]
#[path = "tests.rs"]
mod tests;
