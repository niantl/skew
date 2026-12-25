//! The executor with real containers.
#![cfg(feature = "docker-tests")]

use std::path::Path;
use std::sync::Arc;

use skew::invariant::Outcomes;
use skew::plan;
use skew::run::Execute;
use skew::run::compose;
use skew::run::execute::Runner;
use skew::scenario::{self, Outcome, Scenario, ServiceCommand, Version};
use skew::schedule::text;
use skew::trace::{InvalidReason, OpOutcome, RunStatus, Trace};

fn address() -> Scenario {
    let file = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/fixtures/dev/address/faulty.yaml"
    );
    scenario::load(Path::new(file)).unwrap()
}

fn runner(s: &Scenario, dir: &Path) -> Runner {
    let services = compose::resolve(s).unwrap();
    Runner::start(s, services, dir, Arc::default()).unwrap()
}

fn outcomes(t: &Trace) -> Vec<&OpOutcome> {
    assert_eq!(t.status, RunStatus::Valid);
    t.observations.iter().map(|o| &o.outcome).collect()
}

/// One session for these checks, because starting it takes far longer than each of them.
#[test]
fn plans_are_repeatable_and_leave_nothing_running() {
    let dir = tempfile::tempdir().unwrap();
    let s = address();
    let mut runner = runner(&s, dir.path());
    // r1_and_r2_agree_on_address_fixture
    let r1 = runner.execute(&s, &plan::r1(&s));
    let r2 = runner.execute(&s, &plan::r2(&s));
    assert_eq!(outcomes(&r1), outcomes(&r2));
    assert_eq!(r1.observations.len(), 4);
    // execute_leaves_no_app_running
    assert!(runner.session.app_state(Version::V1).is_err());
    assert!(runner.session.app_state(Version::V2).is_err());
    // same_plan_twice_gives_same_observations, order_of_plans_does_not_matter
    let steps = "!expand !start_v2 !backfill update-address@v1 read-address@v2 !stop_v1";
    let steps = text::parse(steps, &s, Outcome::Complete).unwrap();
    let mixed = plan::schedule(&s, Outcome::Complete, steps);
    let first = runner.execute(&s, &mixed);
    let again = runner.execute(&s, &mixed);
    let r1_after = runner.execute(&s, &plan::r1(&s));
    assert_eq!(outcomes(&first), outcomes(&again));
    assert_eq!(outcomes(&r1), outcomes(&r1_after));
    assert_ne!(outcomes(&first), outcomes(&r1));
    runner.finish().unwrap();
}

#[test]
fn app_that_migrates_on_startup_is_rejected() {
    let dir = tempfile::tempdir().unwrap();
    let s = address();
    let mut services = compose::resolve(&s).unwrap();
    let ServiceCommand { service, .. } = &s.schema.v1;
    let app = services.get_mut(service).unwrap();
    let start = app.command.take().unwrap().join(" ");
    app.command = Some(
        [
            "sh".into(),
            "-c".into(),
            format!("python migrate.py expand && exec {start}"),
        ]
        .into(),
    );
    let mut runner = Runner::start(&s, services, dir.path(), Arc::default()).unwrap();
    let trace = runner.execute(&s, &plan::r1(&s));
    assert_eq!(
        trace.status,
        RunStatus::Invalid(InvalidReason::MigratesOnStartup {
            version: Version::V1
        })
    );
    runner.finish().unwrap();
}

fn views(file: &str) -> Scenario {
    let folder = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/fixtures/controls/view-counter/"
    );
    scenario::load(&Path::new(folder).join(file)).unwrap()
}

#[test]
fn a_probe_that_changes_data_must_be_declared() {
    let dir = tempfile::tempdir().unwrap();
    let s = views("undeclared.yaml");
    let mut runner = runner(&s, dir.path());
    let trace = runner.execute(&s, &plan::r1(&s));
    let op = s.probes[0].id.clone();
    assert_eq!(
        trace.status,
        RunStatus::Invalid(InvalidReason::ProbeMutates { op })
    );
    let declared = views("acknowledged.yaml");
    assert_eq!(
        runner.execute(&declared, &plan::r1(&declared)).status,
        RunStatus::Valid
    );
    // Skew's built-in stable app starts beside it.
    assert_eq!(runner.self_test(), Ok(true));
    runner.finish().unwrap();
}

#[test]
fn invariants_never_pass_by_accident() {
    let dir = tempfile::tempdir().unwrap();
    let s = views("invariants.yaml");
    let mut runner = runner(&s, dir.path());
    let trace = runner.execute(&s, &plan::r1(&s));
    let tables = runner.tables(&s, &plan::r1(&s)).unwrap();
    runner.finish().unwrap();
    assert_eq!(trace.status, RunStatus::Valid);
    let of = |id: &str| -> Vec<&Outcomes> {
        let mine = trace.invariants.iter().filter(|c| c.id == id);
        mine.map(|c| &c.outcome).collect()
    };
    assert_eq!(
        of("text-present"),
        vec![&Outcomes::Holds; trace.plan.steps.len()]
    );
    assert!(matches!(of("never-viewed")[..], [Outcomes::Violated(rows)] if rows.len() == 1));
    assert!(of("after-index").is_empty());
    for (id, says) in [
        ("writes", "read-only"),
        ("slow", "timeout"),
        ("broken", "does not exist"),
    ] {
        assert!(
            matches!(of(id)[..], [Outcomes::Failed(why)] if why.contains(says)),
            "{id}: {:?}",
            of(id)
        );
    }
    // The write inside an invariant changed nothing.
    assert_eq!(tables["public.notes"].len(), 1);
}

#[test]
fn support_services_are_new_in_every_schedule() {
    let dir = tempfile::tempdir().unwrap();
    let file = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/fixtures/controls/login/scenario.yaml"
    );
    let mut s = scenario::load(Path::new(file)).unwrap();
    let mut started = runner(&s, dir.path());
    let steps = text::parse("!start_v2 visit@v2 !stop_v1", &s, Outcome::Complete).unwrap();
    let mixed = plan::schedule(&s, Outcome::Complete, steps);
    for plan in [&plan::r1(&s), &mixed, &mixed] {
        let trace = started.execute(&s, plan);
        let seen: Vec<String> = outcomes(&trace).iter().map(|o| format!("{o:?}")).collect();
        // The session cookie works, and the cache has never counted a visit before.
        assert!(
            seen[1].contains("ada") && seen[1].contains("Number(1)"),
            "{seen:?}"
        );
        assert!(seen[2].contains("Number(2)"), "{seen:?}");
        let [secret] = &trace.secrets[..] else {
            panic!("one cookie")
        };
        assert_eq!(secret.len(), 32);
        for file in std::fs::read_dir(started.folder().join("traces")).unwrap() {
            let text = std::fs::read_to_string(file.unwrap().path()).unwrap();
            assert!(!text.contains(secret), "the cookie was saved");
        }
    }
    // One that never becomes ready is a failure of the harness, not a finding.
    s.support_services.get_mut("cache").unwrap().ready = vec!["false".into()];
    s.limits.ready_ms = 1_000;
    started.finish().unwrap();
    let mut never = runner(&s, dir.path());
    let trace = never.execute(&s, &plan::r1(&s));
    never.finish().unwrap();
    let RunStatus::Invalid(InvalidReason::Harness(why)) = &trace.status else {
        panic!("{:?}", trace.status)
    };
    assert!(why.contains("support"), "{why}");
}
