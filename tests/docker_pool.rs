//! Reused containers and several workers must give exactly what new containers and one worker give.
#![cfg(feature = "docker-tests")]

use std::path::Path;
use std::process::Command;
use std::sync::Arc;

use skew::plan::{self, RunPlan};
use skew::run::Execute;
use skew::run::compose;
use skew::run::execute::Runner;
use skew::run::pool::Pool;
use skew::scenario::{self, Outcome, Scenario};
use skew::schedule::text;
use skew::trace::{InvalidReason, OpOutcome, RunStatus, Trace};

/// Two schedules in which the versions disagree, and three in which they don't.
const SCHEDULES: [&str; 5] = [
    "!expand !start_v2 !backfill update-address@v1 read-address@v2 !stop_v1",
    "update-address@v1 !expand !start_v2 !backfill read-address@v2 !stop_v1",
    "!expand !start_v2 !backfill update-address@v1 read-address@v1 !stop_v1",
    "!expand !start_v2 !backfill !stop_v1 update-address@v2 read-address@v2",
    "!expand !start_v2 update-address@v1 !backfill read-address@v2 !stop_v1",
];

fn address() -> (Scenario, Vec<RunPlan>) {
    let file = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/fixtures/dev/address/faulty.yaml"
    );
    let s = scenario::load(Path::new(file)).unwrap();
    let plan = |steps: &str| {
        let steps = text::parse(steps, &s, Outcome::Complete).unwrap();
        plan::schedule(&s, Outcome::Complete, steps)
    };
    let plans = SCHEDULES.map(plan).to_vec();
    (s, plans)
}

fn services(s: &Scenario, read_only: bool) -> compose::Resolved {
    let mut services = compose::resolve(s).unwrap();
    services.values_mut().for_each(|x| x.read_only = read_only);
    services
}

fn run(exec: &mut dyn Execute, s: &Scenario, plans: &[RunPlan]) -> Vec<Trace> {
    let mut traces = Vec::new();
    exec.execute_all(s, plans, &mut |t| {
        traces.push(t);
        true
    });
    traces
}

fn outcomes(traces: &[Trace]) -> Vec<Vec<&OpOutcome>> {
    let of = |t: &'_ Trace| assert_eq!(t.status, RunStatus::Valid, "{:?}", t.plan);
    traces.iter().for_each(of);
    traces
        .iter()
        .map(|t| t.observations.iter().map(|o| &o.outcome).collect())
        .collect()
}

/// Everything that carries the label of a run in this folder.
fn left(dir: &Path) -> Vec<String> {
    let ids = std::fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().into_string().unwrap());
    let mut all = Vec::new();
    for id in ids {
        let filter = format!("label=dev.skew.run={id}");
        for kind in [&["ps", "--all"][..], &["network", "ls"], &["volume", "ls"]] {
            let output = Command::new("docker")
                .args(kind)
                .args(["--quiet", "--filter", &filter])
                .output()
                .unwrap();
            assert!(output.status.success());
            all.extend(
                String::from_utf8(output.stdout)
                    .unwrap()
                    .lines()
                    .map(String::from),
            );
        }
    }
    all
}

#[test]
fn reuse_and_workers_change_no_answer() {
    let dir = tempfile::tempdir().unwrap();
    let (s, plans) = address();
    let mut new = Runner::start(&s, services(&s, false), dir.path(), Arc::default()).unwrap();
    let expected = run(&mut new, &s, &plans);
    new.finish().unwrap();
    let expected = outcomes(&expected);
    assert_ne!(
        expected[0], expected[3],
        "the plans must include a divergence"
    );

    let mut reused = Runner::start(&s, services(&s, true), dir.path(), Arc::default()).unwrap();
    // Twice, so that every plan also follows the last one.
    for _ in 0..2 {
        assert_eq!(outcomes(&run(&mut reused, &s, &plans)), expected);
    }
    reused.finish().unwrap();

    let mut pool = Pool::start(&s, &services(&s, true), dir.path(), &Arc::default(), 3).unwrap();
    let traces = run(&mut pool, &s, &plans);
    assert_eq!(outcomes(&traces), expected);
    assert!(
        traces.iter().map(|t| &t.plan).eq(&plans),
        "in the order of the plans"
    );
    pool.finish().unwrap();
    assert!(left(dir.path()).is_empty());
}

#[test]
fn a_broken_worker_does_not_affect_the_others() {
    let dir = tempfile::tempdir().unwrap();
    let (s, plans) = address();
    let plans = [plans.clone(), plans].concat();
    let mut pool = Pool::start(&s, &services(&s, true), dir.path(), &Arc::default(), 2).unwrap();
    // The first worker loses its database server.
    let id = pool
        .folder()
        .file_name()
        .unwrap()
        .to_str()
        .unwrap()
        .to_string();
    let database = format!("skew-{id}-db");
    let killed = Command::new("docker")
        .args(["kill", &database])
        .output()
        .unwrap();
    assert!(killed.status.success());
    let traces = run(&mut pool, &s, &plans);
    assert_eq!(traces.len(), plans.len(), "no plan is lost");
    let failed = |t: &&Trace| matches!(t.status, RunStatus::Invalid(InvalidReason::Harness(_)));
    assert_eq!(traces.iter().filter(failed).count(), 1);
    assert_eq!(
        traces.iter().filter(|t| t.is_valid()).count(),
        plans.len() - 1
    );
    let _ = pool.finish();
    assert!(left(dir.path()).is_empty());
}
