//! The command line. Exit codes are fixed in section 16.2 of the plan.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;

use clap::{Parser, Subcommand};

use crate::explore::{self, Experiment, HARNESS_FAILURE, INVALID, OK};
use crate::plan;
use crate::replay::{self, ReplayError, Verdict};
use crate::report::terminal;
use crate::run::clean::{self, RunState};
use crate::run::compose::{self, ComposeError};
use crate::run::execute::Runner;
use crate::run::session::Session;
use crate::scenario::{self, Outcome, Scenario, ScenarioError, Version};
use crate::schedule::text::{self, ScheduleTextError};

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
    /// Run a rollout schedule and compare it with each version alone.
    Check {
        scenario: PathBuf,
        /// For example "!expand !start_v2 update-address@v1 !stop_v1".
        #[arg(long)]
        schedule: String,
        /// complete, or abort to stop v2 where the rollout would stop v1
        #[arg(long, default_value = "complete", value_parser = parse_outcome)]
        outcome: Outcome,
    },
    /// Run a saved finding again.
    Replay { file: PathBuf },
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
        Ok(code) => code,
        Err(e) => {
            eprintln!("error: {e:#}");
            let forbidden = e
                .downcast_ref::<ComposeError>()
                .is_some_and(|e| !matches!(e, ComposeError::Harness(_)));
            if e.is::<ScenarioError>()
                || e.is::<ScheduleTextError>()
                || e.is::<ReplayError>()
                || forbidden
            {
                INVALID
            } else {
                HARNESS_FAILURE
            }
        }
    }
}

fn run(command: Command) -> anyhow::Result<i32> {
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
            Ok(OK)
        }
        Command::Check {
            scenario,
            schedule,
            outcome,
        } => check(&scenario, &schedule, outcome),
        Command::Replay { file } => replay(&file),
        Command::Up { scenario, version } => up(&scenario, version).map(|()| OK),
        Command::Clean { apply } => clean(apply).map(|()| OK),
    }
}

fn parse_version(text: &str) -> Result<Version, String> {
    match text {
        "v1" => Ok(Version::V1),
        "v2" => Ok(Version::V2),
        _ => Err("use v1 or v2".into()),
    }
}

fn parse_outcome(text: &str) -> Result<Outcome, String> {
    match text {
        "complete" => Ok(Outcome::Complete),
        "abort" => Ok(Outcome::Abort),
        _ => Err("use complete or abort".into()),
    }
}

/// Starts a runner that ends after the current step at the first Ctrl+C, and at once at the second.
fn runner(s: &Scenario) -> anyhow::Result<Runner> {
    let services = compose::resolve(s)?;
    let stop = Arc::new(AtomicBool::new(false));
    let flag = stop.clone();
    ctrlc::set_handler(move || {
        if flag.swap(true, Ordering::Relaxed) {
            std::process::exit(HARNESS_FAILURE);
        }
        eprintln!("stopping and cleaning up; press Ctrl+C again to exit at once");
    })?;
    Ok(Runner::start(s, services, Path::new(RUNS), stop)?)
}

fn check(path: &Path, schedule: &str, outcome: Outcome) -> anyhow::Result<i32> {
    let s = scenario::load(path)?;
    let plan = plan::schedule(&s, outcome, text::parse(schedule, &s, outcome)?);
    let mut runner = runner(&s)?;
    let experiment = Experiment::run(&mut runner, &s, [plan]);
    let mut saved = None;
    if let Some((trace, finding)) = experiment.findings().next() {
        let file = runner.folder().join("finding.json");
        replay::save(
            &file,
            path,
            runner.session.image_layers()?,
            trace,
            &finding.signature,
        )?;
        saved = Some(file);
    }
    timings(&experiment, runner.finish()?);
    print!("{}", terminal::report(&experiment, &s));
    if let Some(file) = saved {
        println!("run it again with: skew replay {}", file.display());
    }
    Ok(experiment.exit_code())
}

fn replay(path: &Path) -> anyhow::Result<i32> {
    let file = replay::load(path)?;
    let s = scenario::load(&file.scenario)?;
    let mut runner = runner(&s)?;
    let same_images = runner.session.image_layers()? == file.images;
    let experiment = Experiment::run(&mut runner, &s, [file.plan.clone()]);
    timings(&experiment, runner.finish()?);
    print!("{}", terminal::report(&experiment, &s));
    if !same_images {
        println!("note: the images are not the ones the finding was saved with");
    }
    let (word, code) = match replay::verdict(&experiment, &file.finding, same_images) {
        Verdict::Reproduced => ("reproduced", explore::DIVERGENCE),
        Verdict::NotReproduced => ("not_reproduced", OK),
        Verdict::Inconclusive => ("inconclusive", explore::ATTENTION),
    };
    println!("{word}: {}", file.finding);
    Ok(code.max(experiment.exit_code()))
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

/// Prints where the time went, as the median and total of each stage.
fn timings(e: &Experiment, session: Vec<crate::trace::Timing>) {
    let mut stages: std::collections::BTreeMap<String, Vec<u64>> = Default::default();
    let runs = e.traces().flat_map(|t| t.timings.iter().cloned());
    for t in session.into_iter().chain(runs) {
        stages.entry(t.stage).or_default().push(t.ms);
    }
    for (stage, mut ms) in stages {
        ms.sort();
        let total: u64 = ms.iter().sum();
        eprintln!(
            "time {stage}: {} times, median {} ms, total {total} ms",
            ms.len(),
            ms[ms.len() / 2]
        );
    }
}
