use clap::{Parser, Subcommand, ValueEnum};
use doctor_agent::{Monitor, install_service, observe, service_installed, uninstall_service};
use doctor_benchmark::{SCENARIOS, run as run_benchmark, run_all};
use doctor_config::Config;
use doctor_core::{DoctorError, ExitCode, Finding, OperationPlan, Severity};
use doctor_maintenance::{
    GuardPolicy, SafetyContext, checkpoint, compact, disable_guard, enable_guard, plan,
    purge_before, rollback,
};
use doctor_os::{ProcessCollector, available_space};
use doctor_privacy::Redactor;
use doctor_report::{
    DatabaseReport, DiagnosticReport, encrypt_bundle_for_recipient, write_support_bundle,
};
use doctor_sqlite::{
    SafeReader, SupportedSchemaRegistry, discover_codex_home, discover_log_databases,
    open_read_only, schema_fingerprint,
};
use doctor_tui::{DashboardModel, render_text};
use std::fs;
use std::path::{Path, PathBuf};
use std::thread;
use std::time::Duration;

#[derive(Debug, Parser)]
#[command(version, about = "Content-blind diagnostics for Codex SQLite logging")]
struct Arguments {
    #[arg(long, global = true)]
    config: Option<PathBuf>,
    #[arg(long, global = true)]
    codex_home: Option<PathBuf>,
    #[arg(long, global = true)]
    database: Option<PathBuf>,
    #[command(subcommand)]
    command: Command,
}

#[derive(Debug, Subcommand)]
enum Command {
    Status {
        #[arg(long)]
        json: bool,
    },
    Watch {
        #[arg(long, default_value_t = 0)]
        samples: usize,
        #[arg(long)]
        plain: bool,
    },
    Report {
        #[arg(long, value_enum, default_value_t = ReportFormat::Markdown)]
        format: ReportFormat,
        #[arg(long)]
        output: Option<PathBuf>,
        #[arg(long)]
        bundle: Option<PathBuf>,
        #[arg(long, requires = "bundle")]
        age_recipient: Option<String>,
    },
    Diagnose {
        #[arg(long)]
        json: bool,
    },
    Guard {
        #[command(subcommand)]
        command: GuardCommand,
    },
    Maintenance {
        #[command(subcommand)]
        command: MaintenanceCommand,
    },
    Benchmark {
        #[arg(long, default_value = "all")]
        scenario: String,
        #[arg(long)]
        list: bool,
    },
    Service {
        #[command(subcommand)]
        command: ServiceCommand,
    },
    Doctor,
}

#[derive(Debug, Clone, Copy, ValueEnum)]
enum ReportFormat {
    Json,
    Markdown,
}

#[derive(Debug, Subcommand)]
enum GuardCommand {
    Status,
    Enable {
        #[arg(long, value_enum, default_value_t = GuardPolicyArgument::DropTrace)]
        policy: GuardPolicyArgument,
        #[arg(long)]
        apply: bool,
    },
    Disable {
        #[arg(long)]
        apply: bool,
    },
}

#[derive(Debug, Clone, Copy, ValueEnum)]
enum GuardPolicyArgument {
    DropTrace,
    DropTraceDebug,
}

impl From<GuardPolicyArgument> for GuardPolicy {
    fn from(value: GuardPolicyArgument) -> Self {
        match value {
            GuardPolicyArgument::DropTrace => Self::DropTrace,
            GuardPolicyArgument::DropTraceDebug => Self::DropTraceDebug,
        }
    }
}

#[derive(Debug, Subcommand)]
enum MaintenanceCommand {
    Checkpoint {
        #[arg(long)]
        apply: bool,
    },
    Compact {
        #[arg(long)]
        apply: bool,
    },
    Purge {
        #[arg(long)]
        before: i64,
        #[arg(long, default_value_t = 5_000)]
        batch_rows: usize,
        #[arg(long)]
        apply: bool,
    },
    Rollback {
        #[arg(long)]
        manifest: PathBuf,
        #[arg(long)]
        apply: bool,
    },
}

#[derive(Debug, Subcommand)]
enum ServiceCommand {
    Status,
    Install {
        #[arg(long)]
        apply: bool,
    },
    Uninstall {
        #[arg(long)]
        apply: bool,
    },
}

fn main() {
    let code = match run() {
        Ok(code) => code,
        Err(error) => {
            eprintln!("{error}");
            error_exit_code(&error)
        }
    };
    std::process::exit(code as i32);
}

fn run() -> Result<ExitCode, DoctorError> {
    let arguments = Arguments::parse();
    let config = Config::load(arguments.config.as_deref())?;
    if matches!(&arguments.command, Command::Benchmark { .. }) {
        return benchmark_command(&arguments.command);
    }
    let (home, database) = resolve_database(&arguments, &config)?;
    match arguments.command {
        Command::Status { json } | Command::Diagnose { json } => {
            status_command(&home, &database, &config, json)
        }
        Command::Watch { samples, plain } => {
            watch_command(&home, &database, &config, samples, plain)
        }
        Command::Report {
            format,
            output,
            bundle,
            age_recipient,
        } => report_command(
            &home,
            &database,
            &config,
            format,
            output.as_deref(),
            bundle.as_deref(),
            age_recipient.as_deref(),
        ),
        Command::Guard { command } => guard_command(&database, command),
        Command::Maintenance { command } => maintenance_command(&database, &config, command),
        Command::Service { command } => service_command(&home, &database, command),
        Command::Doctor => doctor_command(&home, &database, &config),
        Command::Benchmark { .. } => Err(DoctorError::Internal("unreachable command".into())),
    }
}

fn resolve_database(
    arguments: &Arguments,
    config: &Config,
) -> Result<(PathBuf, PathBuf), DoctorError> {
    if let Some(database) = &arguments.database {
        let home = arguments
            .codex_home
            .clone()
            .or_else(|| database.parent().map(Path::to_path_buf))
            .ok_or_else(|| DoctorError::InvalidConfiguration("database has no parent".into()))?;
        return Ok((home, database.clone()));
    }
    let home = discover_codex_home(
        arguments.codex_home.as_deref(),
        config.codex_home.as_deref(),
    )
    .ok_or_else(|| DoctorError::InvalidConfiguration("Codex home was not found".into()))?;
    let databases = discover_log_databases(&home)?;
    let database = databases.last().cloned().ok_or_else(|| {
        DoctorError::InvalidConfiguration("no Codex logs SQLite database was found".into())
    })?;
    Ok((home, database))
}

fn status_command(
    home: &Path,
    database: &Path,
    config: &Config,
    json: bool,
) -> Result<ExitCode, DoctorError> {
    let mut collector = ProcessCollector::default();
    let (observation, findings) = observe(database, home.to_path_buf(), config, &mut collector)?;
    if json {
        let report = make_report(&observation, findings.clone())?;
        let redactor = Redactor::random(
            directories::UserDirs::new().map(|dirs| dirs.home_dir().to_path_buf()),
        )?;
        println!("{}", report.sanitized_json(&redactor)?);
    } else {
        print_summary(&observation.database, &findings);
    }
    Ok(findings_exit_code(
        &findings,
        observation.database.schema_supported,
    ))
}

fn watch_command(
    home: &Path,
    database: &Path,
    config: &Config,
    samples: usize,
    plain: bool,
) -> Result<ExitCode, DoctorError> {
    let mut monitor = Monitor::new(config);
    let mut completed = 0_usize;
    loop {
        let (observation, findings) = monitor.sample(database, home.to_path_buf(), config)?;
        let current_exit = findings_exit_code(&findings, observation.database.schema_supported);
        if plain {
            print_summary(&observation.database, &findings);
        } else {
            let model = DashboardModel {
                database_bytes: observation.database.database_bytes,
                wal_bytes: observation.database.wal_bytes,
                write_bytes_per_second: None,
                findings,
                skipped_samples: u64::from(observation.skipped_sample),
            };
            print!("\x1b[2J\x1b[H{}", render_text(&model, 80, 20));
        }
        completed = completed.saturating_add(1);
        if samples > 0 && completed >= samples {
            return Ok(current_exit);
        }
        thread::sleep(config.sampling.interval());
    }
}

fn report_command(
    home: &Path,
    database: &Path,
    config: &Config,
    format: ReportFormat,
    output: Option<&Path>,
    bundle: Option<&Path>,
    age_recipient: Option<&str>,
) -> Result<ExitCode, DoctorError> {
    let mut collector = ProcessCollector::default();
    let (observation, findings) = observe(database, home.to_path_buf(), config, &mut collector)?;
    let mut report = make_report(&observation, findings.clone())?;
    let redactor =
        Redactor::random(directories::UserDirs::new().map(|dirs| dirs.home_dir().to_path_buf()))?;
    report.database.path = redactor.redact_path(database);
    report.privacy.paths_redacted = 1;
    let rendered = match format {
        ReportFormat::Json => report.sanitized_json(&redactor)?,
        ReportFormat::Markdown => report.sanitized_markdown(&redactor)?,
    };
    if let Some(path) = output {
        fs::write(path, rendered.as_bytes())?;
    } else {
        println!("{rendered}");
    }
    if let Some(path) = bundle {
        if let Some(recipient) = age_recipient {
            let plaintext = path.with_extension("zip.plaintext-partial");
            write_support_bundle(&plaintext, &report, &redactor, &[])?;
            let encryption_result = encrypt_bundle_for_recipient(&plaintext, path, recipient);
            let removal_result = fs::remove_file(&plaintext);
            encryption_result?;
            removal_result?;
        } else {
            write_support_bundle(path, &report, &redactor, &[])?;
        }
        eprintln!("support bundle: {}", path.display());
    }
    Ok(findings_exit_code(
        &findings,
        observation.database.schema_supported,
    ))
}

fn make_report(
    observation: &doctor_core::Observation,
    findings: Vec<Finding>,
) -> Result<DiagnosticReport, DoctorError> {
    let redactor =
        Redactor::random(directories::UserDirs::new().map(|dirs| dirs.home_dir().to_path_buf()))?;
    Ok(DiagnosticReport::new(
        observation.environment.clone(),
        DatabaseReport {
            path: redactor.redact_path(&observation.database.path),
            database_bytes: observation.database.database_bytes,
            wal_bytes: observation.database.wal_bytes,
            page_count: observation.database.page_count,
            freelist_count: observation.database.freelist_count,
            schema_fingerprint: observation.database.schema_fingerprint.clone(),
            schema_supported: observation.database.schema_supported,
        },
        findings,
    ))
}

fn guard_command(database: &Path, command: GuardCommand) -> Result<ExitCode, DoctorError> {
    if matches!(command, GuardCommand::Status) {
        let connection = open_read_only(database, Duration::from_millis(50))?;
        let fingerprint = schema_fingerprint(&connection)?;
        let active = fingerprint
            .triggers
            .iter()
            .any(|name| name == doctor_sqlite::GUARD_TRIGGER_NAME);
        println!("guard_active={active}");
        return Ok(if active {
            ExitCode::Findings
        } else {
            ExitCode::Healthy
        });
    }
    let (safety, schema_supported) = safety_context(database)?;
    match command {
        GuardCommand::Enable { policy, apply } => {
            let operation_plan = plan("guard-enable", database, &safety, schema_supported);
            show_plan(&operation_plan)?;
            if apply {
                require_applicable(&operation_plan)?;
                println!(
                    "{}",
                    serde_json::to_string_pretty(&enable_guard(database, &safety, policy.into())?)?
                );
            }
        }
        GuardCommand::Disable { apply } => {
            let operation_plan = plan("guard-disable", database, &safety, schema_supported);
            show_plan(&operation_plan)?;
            if apply {
                require_applicable(&operation_plan)?;
                println!(
                    "{}",
                    serde_json::to_string_pretty(&disable_guard(database, &safety)?)?
                );
            }
        }
        GuardCommand::Status => {}
    }
    Ok(ExitCode::Healthy)
}

fn maintenance_command(
    database: &Path,
    config: &Config,
    command: MaintenanceCommand,
) -> Result<ExitCode, DoctorError> {
    let (name, apply) = match &command {
        MaintenanceCommand::Checkpoint { apply } => ("checkpoint", *apply),
        MaintenanceCommand::Compact { apply } => ("compact", *apply),
        MaintenanceCommand::Purge { apply, .. } => ("purge", *apply),
        MaintenanceCommand::Rollback { apply, .. } => ("rollback", *apply),
    };
    let (safety, schema_supported) = if name == "rollback" {
        (base_safety_context(database)?, true)
    } else {
        safety_context(database)?
    };
    let operation_plan = plan(name, database, &safety, schema_supported);
    show_plan(&operation_plan)?;
    if !apply {
        return Ok(ExitCode::Healthy);
    }
    require_applicable(&operation_plan)?;
    match command {
        MaintenanceCommand::Checkpoint { .. } => println!(
            "{}",
            serde_json::to_string_pretty(&checkpoint(database, &safety)?)?
        ),
        MaintenanceCommand::Compact { .. } => println!(
            "{}",
            serde_json::to_string_pretty(&compact(database, &safety)?)?
        ),
        MaintenanceCommand::Purge {
            before, batch_rows, ..
        } => println!(
            "{}",
            serde_json::to_string_pretty(&purge_before(
                database,
                &safety,
                before,
                batch_rows.min(config.maintenance.purge_batch_rows),
                Duration::from_millis(config.maintenance.purge_sleep_ms),
            )?)?
        ),
        MaintenanceCommand::Rollback { manifest, .. } => {
            rollback(database, &manifest, &safety)?;
            println!("rollback complete");
        }
    }
    Ok(ExitCode::Healthy)
}

fn safety_context(database: &Path) -> Result<(SafetyContext, bool), DoctorError> {
    let safety = base_safety_context(database)?;
    let mut reader = SafeReader::new(database.to_path_buf());
    reader.recent_rows = 1;
    let sample = reader.sample(&SupportedSchemaRegistry::with_builtin_codex_schemas())?;
    Ok((safety, sample.schema_supported))
}

fn base_safety_context(database: &Path) -> Result<SafetyContext, DoctorError> {
    let mut collector = ProcessCollector::default();
    let codex_running = !collector.collect(database).is_empty();
    let parent = database
        .parent()
        .ok_or_else(|| DoctorError::InvalidConfiguration("database has no parent".into()))?;
    let backup_directory = parent.join("codex-log-doctor-backups");
    let available = available_space(parent).unwrap_or(0);
    Ok(SafetyContext {
        codex_running,
        available_space_bytes: available,
        backup_directory,
    })
}

fn require_applicable(operation_plan: &OperationPlan) -> Result<(), DoctorError> {
    if operation_plan.can_apply() {
        Ok(())
    } else {
        Err(DoctorError::Refused(
            operation_plan.refusal_reasons.join("; "),
        ))
    }
}

fn show_plan(operation_plan: &OperationPlan) -> Result<(), DoctorError> {
    println!("{}", serde_json::to_string_pretty(operation_plan)?);
    Ok(())
}

fn benchmark_command(command: &Command) -> Result<ExitCode, DoctorError> {
    let Command::Benchmark { scenario, list } = command else {
        return Err(DoctorError::Internal("benchmark dispatch error".into()));
    };
    if *list {
        for item in SCENARIOS {
            println!("{}\t{}", item.id, item.name);
        }
        return Ok(ExitCode::Healthy);
    }
    let results = if scenario == "all" {
        run_all()
    } else {
        vec![run_benchmark(scenario)]
    };
    let mut failed = false;
    for result in results {
        match result {
            Ok(result) => {
                failed |= !result.passed;
                println!("{}", serde_json::to_string(&result)?);
            }
            Err(error) => {
                failed = true;
                eprintln!("{error}");
            }
        }
    }
    Ok(if failed {
        ExitCode::Findings
    } else {
        ExitCode::Healthy
    })
}

fn service_command(
    home: &Path,
    database: &Path,
    command: ServiceCommand,
) -> Result<ExitCode, DoctorError> {
    let directory = directories::ProjectDirs::from("org", "community", "codex-log-doctor")
        .ok_or_else(|| DoctorError::InvalidConfiguration("service directory unavailable".into()))?
        .config_dir()
        .to_path_buf();
    let marker = directory.join("agent-service.json");
    match command {
        ServiceCommand::Status => println!("installed={}", service_installed(&marker)?),
        ServiceCommand::Install { apply } => {
            println!("plan: register a per-user agent for {}", database.display());
            if apply {
                install_service(&marker, database, home)?;
                println!("service specification installed at {}", marker.display());
            }
        }
        ServiceCommand::Uninstall { apply } => {
            println!("plan: remove the per-user agent specification");
            if apply {
                uninstall_service(&marker)?;
            }
        }
    }
    Ok(ExitCode::Healthy)
}

fn doctor_command(home: &Path, database: &Path, config: &Config) -> Result<ExitCode, DoctorError> {
    config.validate()?;
    let reader = SafeReader::new(database.to_path_buf());
    let sample = reader.sample(&SupportedSchemaRegistry::with_builtin_codex_schemas())?;
    println!("configuration=ok");
    println!("codex_home={}", home.display());
    println!("database_readable=true");
    println!("schema_supported={}", sample.schema_supported);
    println!("network_used=false");
    Ok(if sample.schema_supported {
        ExitCode::Healthy
    } else {
        ExitCode::UnsupportedSchema
    })
}

fn print_summary(database: &doctor_core::DatabaseSample, findings: &[Finding]) {
    println!(
        "database_bytes={} wal_bytes={} schema_supported={}",
        database.database_bytes, database.wal_bytes, database.schema_supported
    );
    if findings.is_empty() {
        println!("healthy: no findings");
    }
    for finding in findings {
        println!(
            "{:?} {:?}: {}",
            finding.severity, finding.code, finding.title
        );
    }
}

fn findings_exit_code(findings: &[Finding], schema_supported: bool) -> ExitCode {
    if !schema_supported {
        ExitCode::UnsupportedSchema
    } else if findings
        .iter()
        .any(|finding| finding.severity >= Severity::Warning)
    {
        ExitCode::Findings
    } else {
        ExitCode::Healthy
    }
}

fn error_exit_code(error: &DoctorError) -> ExitCode {
    match error {
        DoctorError::UnsupportedSchema(_) => ExitCode::UnsupportedSchema,
        DoctorError::Busy(_) => ExitCode::Busy,
        DoctorError::Refused(_) => ExitCode::UnsafeToModify,
        DoctorError::InvalidConfiguration(_) => ExitCode::InvalidConfiguration,
        DoctorError::Io(_) | DoctorError::Serialization(_) | DoctorError::Internal(_) => {
            ExitCode::InternalError
        }
    }
}
