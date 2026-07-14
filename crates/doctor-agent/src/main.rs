use clap::Parser;
use doctor_agent::{HistoryStore, Monitor, minute_record};
use doctor_config::Config;
use std::path::PathBuf;
use std::thread;

#[derive(Debug, Parser)]
#[command(version, about = "Codex Log Doctor low-overhead local agent")]
struct Arguments {
    #[arg(long)]
    database: PathBuf,
    #[arg(long)]
    codex_home: Option<PathBuf>,
    #[arg(long)]
    config: Option<PathBuf>,
    #[arg(long)]
    history_directory: Option<PathBuf>,
    #[arg(long)]
    once: bool,
}

fn main() {
    if let Err(error) = run() {
        eprintln!("{error}");
        std::process::exit(10);
    }
}

fn run() -> Result<(), doctor_core::DoctorError> {
    let arguments = Arguments::parse();
    let config = Config::load(arguments.config.as_deref())?;
    let codex_home = arguments
        .codex_home
        .or_else(|| {
            arguments
                .database
                .parent()
                .map(std::path::Path::to_path_buf)
        })
        .ok_or_else(|| {
            doctor_core::DoctorError::InvalidConfiguration("cannot determine Codex home".into())
        })?;
    let history_directory = arguments
        .history_directory
        .unwrap_or_else(|| codex_home.join("log-doctor-history"));
    let store = HistoryStore::new(history_directory, &config.agent);
    let mut monitor = Monitor::new(&config);
    loop {
        let (observation, findings) =
            monitor.sample(&arguments.database, codex_home.clone(), &config)?;
        println!(
            "{} findings={} db_bytes={} wal_bytes={}",
            observation.timestamp,
            findings.len(),
            observation.database.database_bytes,
            observation.database.wal_bytes
        );
        if config.agent.history_enabled {
            let _ = store.write(&minute_record(&observation, findings))?;
        }
        if arguments.once {
            break;
        }
        thread::sleep(config.sampling.interval());
    }
    Ok(())
}
