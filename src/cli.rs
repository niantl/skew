//! The command line. Exit codes are fixed in section 16.2 of the plan.

use std::path::PathBuf;

use clap::{Parser, Subcommand};

use crate::scenario::{self, ScenarioError};

const OK: i32 = 0;
const INVALID: i32 = 3;
const HARNESS_FAILURE: i32 = 4;

/// Finds behaviour changes caused by rolling deployments.
#[derive(Parser)]
#[command(version)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Check a scenario file. Starts nothing and needs no Docker.
    Validate { scenario: PathBuf },
}

pub fn main() -> i32 {
    let cli = match Cli::try_parse() {
        Ok(cli) => cli,
        Err(e) => {
            let _ = e.print();
            return if e.use_stderr() { INVALID } else { OK };
        }
    };
    match run(cli.command) {
        Ok(()) => OK,
        Err(e) => {
            eprintln!("error: {e:#}");
            if e.is::<ScenarioError>() {
                INVALID
            } else {
                HARNESS_FAILURE
            }
        }
    }
}

fn run(command: Command) -> anyhow::Result<()> {
    match command {
        Command::Validate { scenario } => {
            let s = scenario::load(&scenario)?;
            println!(
                "{}: valid. {} setup, {} explored and {} probe operations; {} transitions.",
                s.name,
                s.setup.len(),
                s.operations.len(),
                s.probes.len(),
                s.rollout.transitions.len()
            );
            Ok(())
        }
    }
}
