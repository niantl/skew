//! The command line. Exit codes are fixed in section 16.2 of the plan.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use clap::{Parser, Subcommand};

use crate::explore::{self, Experiment, HARNESS_FAILURE, INVALID, OK, Options};
use crate::plan;
use crate::replay::{self, ReplayError, Verdict};
use crate::report::{Times, json, terminal};
use crate::run::clean::{self, RunState};
use crate::run::compose::{self, ComposeError};
use crate::run::pool::{self, Pool};
use crate::run::session::Session;
use crate::scenario::{self, Outcome, Scenario, ScenarioError, Version};
use crate::schedule::fixed::fixed;
use crate::schedule::generate::{NoSchedule, schedules};
use crate::schedule::order::{self, Order};
use crate::schedule::text::{self, ScheduleTextError};
use crate::trace::store::write_private;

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
    /// Run every rollout schedule and compare each with both versions alone.
    Check(CheckArgs),
    /// Count the schedules and show the first ones. Starts nothing.
    Plan {
        scenario: PathBuf,
        /// Show every schedule.
        #[arg(long)]
        all: bool,
        /// Print the exploration orders of the evaluation protocol as JSON
        #[arg(long)]
        orders: bool,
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

#[derive(clap::Args)]
struct CheckArgs {
    /// The scenario file.
    scenario: PathBuf,
    /// Run only this one, for example "!expand !start_v2 update-address@v1 !stop_v1".
    #[arg(long, conflicts_with_all = ["max_schedules", "order", "seed"])]
    schedule: Option<String>,
    /// complete, or abort to stop v2 where the rollout would stop v1; both by default
    #[arg(long, value_parser = parse_outcome)]
    outcome: Option<Outcome>,
    /// exhaustive, systematic (the most different schedules first) or random
    #[arg(long, default_value = "exhaustive", value_parser = ["exhaustive", "systematic", "random"])]
    order: String,
    /// Gives the same random order again.
    #[arg(long, default_value_t = 1)]
    seed: u64,
    /// Run at most this many schedules.
    #[arg(long, value_parser = clap::value_parser!(u32).range(1..))]
    max_schedules: Option<u32>,
    /// Start no new schedule after this many minutes.
    #[arg(long, value_parser = clap::value_parser!(u32).range(1..))]
    max_minutes: Option<u32>,
    /// Schedules to run at the same time, each on its own database server; by default as many as fit in memory, or 1 for a short run
    #[arg(long, value_parser = clap::value_parser!(u32).range(1..=8))]
    workers: Option<u32>,
    /// Exit with 2 if a limit left schedules out.
    #[arg(long)]
    require_complete: bool,
    /// Only find failures; don't look for what they need.
    #[arg(long)]
    no_attribution: bool,
}

/// What to do about the two most common problems.
fn hint(problem: &str) -> Option<&'static str> {
    let has = |text| problem.contains(text);
    if has("program not found: docker") {
        Some("install Docker with the Compose plugin; `docker compose version` must work here")
    } else if has("Cannot connect to the Docker daemon")
        || has("failed to connect to the docker API")
    {
        Some("start Docker, and try again when `docker info` works")
    } else {
        None
    }
}

pub fn main() -> i32 {
    // `skew plan --all | head` closes the pipe early. The run still ends and cleans up, but without a crash message.
    let default = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let text = info.payload().downcast_ref::<String>();
        if !text.is_some_and(|t| t.starts_with("failed printing to stdout")) {
            default(info);
        }
    }));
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
            let problem = format!("{e:#}");
            eprintln!("error: {problem}");
            if let Some(hint) = hint(&problem) {
                eprintln!("hint: {hint}");
            }
            let forbidden = e
                .downcast_ref::<ComposeError>()
                .is_some_and(|e| !matches!(e, ComposeError::Harness(_)));
            if e.is::<ScenarioError>()
                || e.is::<ScheduleTextError>()
                || e.is::<ReplayError>()
                || e.is::<NoSchedule>()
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
        Command::Check(args) => check(&args),
        Command::Plan {
            scenario,
            orders: true,
            ..
        } => show_orders(&scenario),
        Command::Plan { scenario, all, .. } => show_plan(&scenario, all),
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
fn runner(s: &Scenario, workers: usize) -> anyhow::Result<Pool> {
    let services = compose::resolve(s)?;
    let stop = Arc::new(AtomicBool::new(false));
    let flag = stop.clone();
    ctrlc::set_handler(move || {
        if flag.swap(true, Ordering::Relaxed) {
            std::process::exit(HARNESS_FAILURE);
        }
        eprintln!("stopping and cleaning up; press Ctrl+C again to exit at once");
    })?;
    Ok(Pool::start(s, &services, Path::new(RUNS), &stop, workers)?)
}

fn check(args: &CheckArgs) -> anyhow::Result<i32> {
    let started = Instant::now();
    let s = scenario::load(&args.scenario)?;
    let mut seed = None;
    let (plans, legal) = match &args.schedule {
        Some(schedule) => {
            let outcome = args.outcome.unwrap_or(Outcome::Complete);
            (
                vec![plan::schedule(
                    &s,
                    outcome,
                    text::parse(schedule, &s, outcome)?,
                )],
                1,
            )
        }
        None => {
            let mut all = Vec::new();
            for outcome in args.outcome.map_or(s.rollout.outcomes.clone(), |o| vec![o]) {
                all.extend(schedules(&s, outcome)?);
            }
            let legal = all.len();
            let order = match args.order.as_str() {
                "systematic" => Order::Systematic,
                "random" => {
                    seed = Some(args.seed);
                    Order::Random { seed: args.seed }
                }
                _ => Order::Exhaustive,
            };
            let ordered = order::order(all, &order);
            if let Some(all) = ordered.sampled_from {
                println!(
                    "note: a sample of {} of the {all} schedules was ordered",
                    ordered.plans.len()
                );
            }
            (ordered.plans, legal)
        }
    };
    let options = Options {
        started,
        legal,
        max_schedules: args.max_schedules.map(|n| n as usize),
        max_time: args
            .max_minutes
            .map(|m| Duration::from_secs(60 * u64::from(m))),
        attribute: !args.no_attribution,
    };
    let most = options
        .max_schedules
        .unwrap_or(plans.len())
        .min(plans.len());
    let workers = args
        .workers
        .map_or_else(|| pool::default_workers(&s, most), |n| n as usize);
    eprintln!("starting containers; the first run also downloads and builds images");
    let mut runner = runner(&s, workers)?;
    let setup = started.elapsed();
    let experiment = Experiment::run(&mut runner, &s, plans, &options);
    let folder = runner.folder().to_path_buf();
    let mut saved = Vec::new();
    if !experiment.groups.is_empty() {
        let images = runner.image_layers()?;
        for (n, group) in experiment.groups.iter().enumerate() {
            let file = folder.join(format!("finding-{}.json", n + 1));
            let trace = &experiment.schedules[group.first].trace;
            replay::save(
                &file,
                &args.scenario,
                images.clone(),
                trace,
                &group.signature,
                seed,
            )?;
            saved.push(file);
        }
    }
    let stages = timings(&experiment, runner.finish()?);
    let times = Times {
        setup,
        total: started.elapsed(),
    };
    let mut json = json::report(&experiment, &s, times, seed);
    json["stages"] = stages;
    json["workers"] = workers.into();
    write_private(
        &folder.join("report.json"),
        &serde_json::to_vec_pretty(&json)?,
    )?;
    print!("{}", terminal::report(&experiment, &s, times));
    println!("full report: {}", folder.join("report.json").display());
    for file in saved {
        println!("run it again with: skew replay {}", file.display());
    }
    let code = experiment.exit_code(&s);
    let partial = args.require_complete && !experiment.is_complete();
    Ok(if code == OK && partial {
        explore::ATTENTION
    } else {
        code
    })
}

/// The orders and seeds that the evaluation protocol fixes, so that saved results can be scored for each of them.
fn show_orders(path: &Path) -> anyhow::Result<i32> {
    const SEEDS: std::ops::RangeInclusive<u64> = 1..=20;
    let s = scenario::load(path)?;
    let mut all = Vec::new();
    for outcome in s.rollout.outcomes.clone() {
        all.extend(schedules(&s, outcome)?);
    }
    let name =
        |p: &plan::RunPlan| serde_json::json!([p.kind.outcome(), text::print(p.explored(&s))]);
    let names = |plans: &[plan::RunPlan]| plans.iter().map(name).collect::<Vec<_>>();
    let random: std::collections::BTreeMap<_, _> = SEEDS
        .map(|seed| {
            let ordered = order::order(all.clone(), &Order::Random { seed });
            (seed.to_string(), names(&ordered.plans))
        })
        .collect();
    let fixed: std::collections::BTreeMap<_, _> =
        fixed(&s).iter().map(|(id, p)| (*id, name(p))).collect();
    let value = serde_json::json!({
        "scenario": s.name,
        "exhaustive": names(&all),
        "systematic": names(&order::order(all.clone(), &Order::Systematic).plans),
        "random": random,
        "fixed": fixed,
    });
    println!("{value}");
    Ok(OK)
}

fn show_plan(path: &Path, all: bool) -> anyhow::Result<i32> {
    /// Measured on one laptop with read-only apps (docs/evidence/p7/reference-b1) and with others (docs/evidence/p6/corrected.txt).
    const SECONDS_EACH: [usize; 2] = [2, 21];
    const FIRST: usize = 5;
    let s = scenario::load(path)?;
    let mut total = 0;
    for outcome in s.rollout.outcomes.clone() {
        let plans: Vec<_> = schedules(&s, outcome)?.collect();
        println!("{outcome:?}: {} schedules", plans.len());
        for plan in plans.iter().take(if all { usize::MAX } else { FIRST }) {
            println!("  {}", text::print(plan.explored(&s)));
        }
        if !all && plans.len() > FIRST {
            println!("  ... --all shows the other {}", plans.len() - FIRST);
        }
        total += plans.len();
    }
    let minutes = SECONDS_EACH.map(|each| 1 + (total * each).div_ceil(60));
    println!(
        "{total} schedules in total: roughly {} minutes if all apps have `read_only: true` in the Compose file, otherwise {}",
        minutes[0], minutes[1]
    );
    println!("by hand one might test:");
    for (name, plan) in fixed(&s) {
        println!(
            "  {name} {:?}: {}",
            plan.kind.outcome(),
            text::print(plan.explored(&s))
        );
    }
    Ok(OK)
}

fn replay(path: &Path) -> anyhow::Result<i32> {
    let started = Instant::now();
    let file = replay::load(path)?;
    let s = scenario::load(&file.scenario)?;
    let mut runner = runner(&s, 1)?;
    let setup = started.elapsed();
    let same_images = runner.image_layers()? == file.images;
    let options = Options {
        started,
        legal: 1,
        max_schedules: None,
        max_time: None,
        attribute: false,
    };
    let experiment = Experiment::run(&mut runner, &s, [file.plan.clone()], &options);
    timings(&experiment, runner.finish()?);
    let times = Times {
        setup,
        total: started.elapsed(),
    };
    print!("{}", terminal::report(&experiment, &s, times));
    if !same_images {
        println!("note: the images are not the ones the finding was saved with");
    }
    let (word, code) = match replay::verdict(&experiment, &file.finding, same_images) {
        Verdict::Reproduced => ("reproduced", explore::DIVERGENCE),
        Verdict::NotReproduced => ("not_reproduced", OK),
        Verdict::Inconclusive => ("inconclusive", explore::ATTENTION),
    };
    println!("{word}: {}", file.finding);
    let codes = [code, experiment.exit_code(&s)];
    let first = [
        HARNESS_FAILURE,
        INVALID,
        explore::DIVERGENCE,
        explore::ATTENTION,
    ];
    Ok(first.into_iter().find(|c| codes.contains(c)).unwrap_or(OK))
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
fn timings(e: &Experiment, session: Vec<crate::trace::Timing>) -> serde_json::Value {
    let mut stages: std::collections::BTreeMap<String, Vec<u64>> = Default::default();
    let runs = e.traces().flat_map(|t| t.timings.iter().cloned());
    for t in session.into_iter().chain(runs) {
        stages.entry(t.stage).or_default().push(t.ms);
    }
    let mut all = serde_json::Map::new();
    for (stage, mut ms) in stages {
        ms.sort();
        let total: u64 = ms.iter().sum();
        let at = |part: usize| ms[(ms.len() - 1) * part / 100];
        let row = serde_json::json!({"times": ms.len(), "median": at(50), "p95": at(95), "max": at(100), "total": total});
        all.insert(stage.clone(), row);
        eprintln!(
            "time {stage}: {} times, median {} ms, total {total} ms",
            ms.len(),
            at(50)
        );
    }
    all.into()
}
