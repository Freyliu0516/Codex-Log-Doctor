use clap::Parser;
use doctor_benchmark::{SCENARIOS, run, run_all};

#[derive(Debug, Parser)]
#[command(version, about = "Codex Log Doctor reproducible benchmark runner")]
struct Arguments {
    #[arg(long, default_value = "all")]
    scenario: String,
    #[arg(long)]
    list: bool,
}

fn main() {
    let arguments = Arguments::parse();
    if arguments.list {
        for scenario in SCENARIOS {
            println!("{}\t{}", scenario.id, scenario.name);
        }
        return;
    }
    let results = if arguments.scenario == "all" {
        run_all()
    } else {
        vec![run(&arguments.scenario)]
    };
    let mut failed = false;
    for result in results {
        match result {
            Ok(result) => match serde_json::to_string(&result) {
                Ok(json) => {
                    failed |= !result.passed;
                    println!("{json}");
                }
                Err(error) => {
                    eprintln!("serialization error: {error}");
                    failed = true;
                }
            },
            Err(error) => {
                eprintln!("{error}");
                failed = true;
            }
        }
    }
    if failed {
        std::process::exit(1);
    }
}
