//! Runs any plan from a clean state. References and schedules all come through here, so that a reference
//! can't quietly follow a different path.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use super::compose::Resolved;
use super::database::{DatabaseHandle, Databases, Template};
use super::http::{self, Bindings, HttpFailure};
use super::session::{AppState, Session};
use super::{Execute, HarnessError};
use crate::plan::{RunPlan, Step};
use crate::scenario::{Operation, PerVersion, Scenario, TransitionKind, Version};
use crate::trace::store::{Store, TOTAL_LIMIT};
use crate::trace::{InvalidReason, Observation, OpOutcome, RunStatus, Timing, Trace};

/// How long a stopped container may take to show up as stopped.
const EXIT_NOTICE: Duration = Duration::from_secs(3);
/// The exit code of a process killed by signal 9. Skew can't tell who sent it (ADR 011).
const KILLED: i64 = 137;

pub struct Runner {
    pub session: Session,
    databases: Databases,
    templates: PerVersion<Option<Template>>,
    store: Store,
    folder: PathBuf,
    stop: Arc<AtomicBool>,
    /// Time spent outside of single runs.
    pub setup: Vec<Timing>,
}

/// What one run has created so far.
#[derive(Default)]
struct State {
    database: Option<DatabaseHandle>,
    running: BTreeSet<Version>,
}

fn harness(e: impl std::fmt::Display) -> InvalidReason {
    InvalidReason::Harness(e.to_string())
}

fn timed<T>(timings: &mut Vec<Timing>, stage: &str, work: impl FnOnce() -> T) -> T {
    let start = Instant::now();
    let result = work();
    timings.push(Timing {
        stage: stage.into(),
        ms: start.elapsed().as_millis() as u64,
    });
    result
}

impl Runner {
    /// `runs` holds one folder for each run. `stop` ends the work after the current step.
    pub fn start(
        s: &Scenario,
        services: Resolved,
        runs: &Path,
        stop: Arc<AtomicBool>,
    ) -> Result<Runner, HarnessError> {
        let mut setup = Vec::new();
        let session = timed(&mut setup, "session", || Session::start(s, services, runs))?;
        let folder = runs.join(session.id());
        let store = Store::create(&folder.join("traces"), TOTAL_LIMIT)
            .map_err(|e| HarnessError::failed("creating the trace folder", session.id(), e))?;
        let databases = session.databases()?;
        Ok(Runner {
            session,
            databases,
            templates: PerVersion { v1: None, v2: None },
            store,
            folder,
            stop,
            setup,
        })
    }

    /// The run's folder, for traces and replay files.
    pub fn folder(&self) -> &Path {
        &self.folder
    }

    pub fn finish(self) -> Result<Vec<Timing>, HarnessError> {
        let mut timings = self.setup;
        timed(&mut timings, "finish", || self.session.finish())?;
        Ok(timings)
    }

    fn template(&mut self, v: Version) -> Result<(), HarnessError> {
        let slot = match v {
            Version::V1 => &mut self.templates.v1,
            Version::V2 => &mut self.templates.v2,
        };
        if slot.is_none() {
            let build = || self.databases.build_template(&mut self.session, v);
            *slot = Some(timed(&mut self.setup, "template", build)?);
        }
        Ok(())
    }

    fn run(
        &mut self,
        s: &Scenario,
        trace: &mut Trace,
        state: &mut State,
    ) -> Result<(), InvalidReason> {
        let plan = trace.plan.clone();
        self.template(plan.schema).map_err(harness)?;
        let template = self
            .templates
            .get(plan.schema)
            .as_ref()
            .ok_or_else(|| harness("no template"))?;
        let clone = || self.databases.clone_from(template);
        state.database = Some(timed(&mut trace.timings, "clone", clone).map_err(harness)?);
        self.start_app(plan.initial, trace, state)?;
        let mut bindings = Bindings::new(s);
        let result = plan.steps.iter().try_for_each(|step| {
            if self.stop.load(Ordering::Relaxed) {
                return Err(harness("interrupted by the user"));
            }
            match step {
                Step::Op { op, version } => {
                    let op = s
                        .operation(op)
                        .ok_or_else(|| harness(format!("no operation '{}'", op.0)))?;
                    self.operation(s, op, *version, &mut bindings, trace)
                }
                Step::Transition(id) => {
                    let t = s
                        .transition(id)
                        .ok_or_else(|| harness(format!("no transition '{}'", id.0)))?;
                    let kind = t.kind_for(plan.kind.outcome());
                    self.transition(&t.id, &kind, trace, state)
                }
            }
        });
        trace.secrets = bindings.secrets;
        result
    }

    fn transition(
        &mut self,
        id: &crate::scenario::TransitionId,
        kind: &TransitionKind,
        trace: &mut Trace,
        state: &mut State,
    ) -> Result<(), InvalidReason> {
        match kind {
            TransitionKind::Start(v) => self.start_app(*v, trace, state),
            TransitionKind::Stop(v) => {
                state.running.remove(v);
                let stop = || self.session.stop_app(*v);
                timed(&mut trace.timings, "stop", stop).map_err(harness)
            }
            TransitionKind::Migrate(c) => {
                let db = state
                    .database
                    .as_ref()
                    .ok_or_else(|| harness("no database"))?;
                let run = || self.session.run_command(&c.service, &c.command, db);
                let output = timed(&mut trace.timings, "migrate", run).map_err(harness)?;
                match output.code {
                    Some(0) => Ok(()),
                    code => Err(InvalidReason::MigrationFailed {
                        transition: id.clone(),
                        exit_code: code.unwrap_or(-1),
                        stderr: last_lines(&output.stderr),
                    }),
                }
            }
        }
    }

    fn start_app(
        &mut self,
        v: Version,
        trace: &mut Trace,
        state: &mut State,
    ) -> Result<(), InvalidReason> {
        let db = state
            .database
            .as_ref()
            .ok_or_else(|| harness("no database"))?;
        let before = self.databases.schema_fingerprint(db).map_err(harness)?;
        state.running.insert(v);
        let start = Instant::now();
        let ready = self.session.start_app(v, db).map_err(harness)?;
        let start = start.elapsed().saturating_sub(ready);
        for (stage, time) in [("start", start), ("ready", ready)] {
            trace.timings.push(Timing {
                stage: stage.into(),
                ms: time.as_millis() as u64,
            });
        }
        if self.databases.schema_fingerprint(db).map_err(harness)? != before {
            return Err(InvalidReason::MigratesOnStartup { version: v });
        }
        Ok(())
    }

    fn operation(
        &mut self,
        s: &Scenario,
        op: &Operation,
        version: Version,
        bindings: &mut Bindings,
        trace: &mut Trace,
    ) -> Result<(), InvalidReason> {
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default();
        let mut observation = Observation {
            op: op.id.clone(),
            version,
            request: None,
            outcome: OpOutcome::NotExecuted {
                missing: String::new(),
            },
            sent_at_ms: now.as_millis() as u64,
            elapsed_ms: 0,
        };
        match http::prepare(op, version, bindings) {
            Err(missing) => observation.outcome = OpOutcome::NotExecuted { missing },
            Ok(request) => {
                let limit = Duration::from_millis(s.limits.request_ms);
                let base = self.session.base_url(version);
                let start = Instant::now();
                let result = http::perform(op, &request, &base, bindings, limit);
                observation.elapsed_ms = start.elapsed().as_millis() as u64;
                observation.request = Some(request);
                observation.outcome = match result {
                    Ok(outcome) => outcome,
                    Err(HttpFailure::Timeout) => {
                        return Err(InvalidReason::RequestTimeout { op: op.id.clone() });
                    }
                    Err(failure) => self.after_lost_connection(op, version, &failure)?,
                };
            }
        }
        trace.timings.push(Timing {
            stage: "request".into(),
            ms: observation.elapsed_ms,
        });
        trace.observations.push(observation);
        Ok(())
    }

    /// Only an app that ended by itself is an observation. Everything else is a failure of the harness.
    fn after_lost_connection(
        &self,
        op: &Operation,
        v: Version,
        failure: &HttpFailure,
    ) -> Result<OpOutcome, InvalidReason> {
        let start = Instant::now();
        loop {
            let why = match self.session.app_state(v).map_err(harness)? {
                AppState::Running if start.elapsed() < EXIT_NOTICE => {
                    std::thread::sleep(Duration::from_millis(200));
                    continue;
                }
                AppState::Running => "the app is still running",
                AppState::Exited { oom: true, .. } => "the app exceeded its memory limit",
                AppState::Exited { code: KILLED, .. } => "the app was killed by signal 9",
                AppState::Exited { code, .. } => {
                    return Ok(OpOutcome::AppCrashed { exit_code: code });
                }
            };
            return Err(harness(format!("'{}' on {v}: {failure}; {why}", op.id.0)));
        }
    }

    fn clean_up(&mut self, trace: &mut Trace, state: State) -> Result<(), InvalidReason> {
        let stops: Vec<_> = state
            .running
            .iter()
            .map(|v| timed(&mut trace.timings, "stop", || self.session.stop_app(*v)))
            .collect();
        for result in stops {
            result.map_err(harness)?;
        }
        match state.database {
            Some(db) => {
                timed(&mut trace.timings, "drop", || self.databases.drop(db)).map_err(harness)
            }
            None => Ok(()),
        }
    }
}

impl Execute for Runner {
    fn execute(&mut self, s: &Scenario, plan: &RunPlan) -> Trace {
        let mut trace = Trace::new(plan);
        let mut state = State::default();
        let ran = self.run(s, &mut trace, &mut state);
        let cleaned = self.clean_up(&mut trace, state);
        if let Err(reason) = ran.and(cleaned) {
            trace.status = RunStatus::Invalid(reason);
        }
        if let Err(e) = self.store.save(&trace) {
            trace.status = RunStatus::Invalid(harness(e));
        }
        trace
    }
}

fn last_lines(text: &str) -> String {
    let lines: Vec<&str> = text.trim().lines().collect();
    lines[lines.len().saturating_sub(5)..].join("\n")
}

#[cfg(all(test, feature = "docker-tests"))]
mod docker_tests {
    use super::*;
    use crate::plan;
    use crate::run::compose;
    use crate::scenario::testing::address;
    use crate::scenario::{Outcome, ServiceCommand};
    use crate::schedule::text;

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
}
