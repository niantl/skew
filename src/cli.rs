//! The command line. Exit codes are fixed in section 16.2 of the plan.

use std::path::{Path, PathBuf};
use std::sync::mpsc;

use clap::{Parser, Subcommand};

use crate::run::clean::{self, RunState};
use crate::run::compose::{self, ComposeError};
use crate::run::session::Session;
use crate::scenario::{self, ScenarioError, Version};

const OK: i32 = 0;
const INVALID: i32 = 3;
const HARNESS_FAILURE: i32 = 4;

/// One folder for each run, below the current folder.
const RUNS: &str = ".skew/runs";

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
    /// Start one version on a new, isolated database, and remove everything at Ctrl+C.
    Up {
        scenario: PathBuf,
        /// v1 or v2
        #[arg(long, default_value = "v1", value_parser = parse_version)]
        version: Version,
    },
    /// List what interrupted runs in this folder left behind.
    Clean {
        /// Remove it, if its labels show that it belongs to the run.
        #[arg(long)]
        apply: bool,
    },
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
            let forbidden = e
                .downcast_ref::<ComposeError>()
                .is_some_and(|e| !matches!(e, ComposeError::Harness(_)));
            if e.is::<ScenarioError>() || forbidden {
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
        Command::Up { scenario, version } => up(&scenario, version),
        Command::Clean { apply } => clean(apply),
    }
}

fn parse_version(text: &str) -> Result<Version, String> {
    match text {
        "v1" => Ok(Version::V1),
        "v2" => Ok(Version::V2),
        _ => Err("use v1 or v2".into()),
    }
}

fn up(scenario: &Path, version: Version) -> anyhow::Result<()> {
    let scenario = scenario::load(scenario)?;
    let services = compose::resolve(&scenario)?;
    // The first Ctrl+C ends the current step and cleans up. The second one exits at once.
    let (sender, stop) = mpsc::sync_channel(1);
    ctrlc::set_handler(move || {
        if sender.try_send(()).is_err() {
            std::process::exit(HARNESS_FAILURE);
        }
        eprintln!("stopping and cleaning up; press Ctrl+C again to exit at once");
    })?;
    let stopped = || stop.try_recv().is_ok();

    println!("starting {} {version} ...", scenario.name);
    let mut session = Session::start(&scenario, services, Path::new(RUNS))?;
    println!("run {}", session.id());
    let mut databases = session.databases()?;
    if !stopped() {
        let template = databases.build_template(&mut session, version)?;
        let database = databases.clone_from(&template)?;
        if !stopped() {
            session.start_app(version, &database)?;
            println!(
                "ready at {} - press Ctrl+C to stop",
                session.base_url(version)
            );
            stop.recv()?;
        }
    }
    session.finish()?;
    println!("removed everything the run created");
    Ok(())
}

fn clean(apply: bool) -> anyhow::Result<()> {
    let runs = clean::clean(Path::new(RUNS), apply)?;
    if runs.is_empty() {
        println!("nothing left behind");
    }
    let mut failed = 0;
    for (id, state) in runs {
        match state {
            Ok(RunState::InUse) => println!("{id}: in use, skipped"),
            Ok(RunState::Left(resources)) => {
                println!(
                    "{id}: {} left; remove with: skew clean --apply",
                    resources.len()
                );
                for resource in resources {
                    println!("  {resource:?}");
                }
            }
            Ok(RunState::Removed(resources)) => println!("{id}: removed {}", resources.len()),
            Err(e) => {
                failed += 1;
                eprintln!("{id}: {e}");
            }
        }
    }
    anyhow::ensure!(failed == 0, "{failed} runs could not be cleaned");
    Ok(())
}
