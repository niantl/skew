//! Runs references and schedules, and sums up what they show.

use std::collections::BTreeMap;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::time::{Duration, Instant};

use serde::Serialize;
use serde_json::Value;

use crate::attribute::{Attribution, attribute};
use crate::compare::diff::{Use, traces};
use crate::compare::judge::{Judgement, References, first_mismatch, judge, unstable};
use crate::compare::{Class, DiffKind, Finding, RefPattern};
use crate::invariant;
use crate::plan::{self, RunPlan, Step};
use crate::run::Execute;
use crate::scenario::{OpId, Scenario, TransitionId, Version};
use crate::signature::Signature;
use crate::trace::{InvalidReason, RunStatus, Trace};

/// How often each reference runs. Runs that disagree show which paths can't be judged.
pub const REPEATS: usize = 3;
/// After this many harness failures in a row, the environment is broken.
const MOST_FAILURES: usize = 3;
const DIAGNOSIS_RUNS: usize = 5;
/// shortcut: interventions cost many runs, so only this many failures get them; raise it with parallel runs.
const MOST_EXPLAINED: usize = 5;

pub const OK: i32 = 0;
pub const DIVERGENCE: i32 = 1;
pub const ATTENTION: i32 = 2;
pub const INVALID: i32 = 3;
pub const HARNESS_FAILURE: i32 = 4;

const PROGRESS_EVERY: Duration = Duration::from_secs(20);

pub struct Judged {
    pub trace: Trace,
    pub judgement: Judgement,
}

pub struct Options {
    /// When the command started. Reported times count from here.
    pub started: Instant,
    /// How many legal schedules there are, whether or not all of them are to run.
    pub legal: usize,
    pub max_schedules: Option<usize>,
    /// No new schedule or intervention starts after this long.
    pub max_time: Option<Duration>,
    pub attribute: bool,
}

impl Options {
    /// Says on stderr what a long run is doing. The report goes to stdout.
    fn progress(&self, what: &str) {
        eprintln!("[{:4} s] {what}", self.started.elapsed().as_secs());
    }
}

/// All schedules with the same failure identity. It was seen again in every one of three reruns.
pub struct Group {
    pub signature: Signature,
    /// The first schedule that showed it.
    pub first: usize,
    /// How many schedules showed it.
    pub count: usize,
    pub attribution: Option<Attribution>,
    /// Rows that differ from a run whose rollout ended before the first explored request, or why they are unknown.
    pub database: Option<Result<Vec<RowDifference>, String>>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct RowDifference {
    pub table: String,
    /// `true` if only the failing run has this row, `false` if only the reference has it.
    pub in_failing_run: bool,
    pub row: Value,
}

/// The rows of each table.
pub type Tables = BTreeMap<String, Vec<Value>>;

/// Everything one `skew check` ran.
#[derive(Default)]
pub struct Experiment {
    pub refs: References,
    pub r2_migrated: Option<Trace>,
    pub r1_expanded: Vec<Trace>,
    pub no_transition: Option<Trace>,
    /// Why no schedule can be judged, if a check of the method itself failed.
    pub blocked: Option<String>,
    pub schedules: Vec<Judged>,
    /// Confirmations and interventions. They never count as coverage.
    pub reruns: Vec<Judged>,
    pub groups: Vec<Group>,
    /// How often each rule of the scenario was applied.
    pub uses: Vec<Use>,
    pub legal: usize,
    /// Why exploration ended before every schedule had run.
    pub stopped: Option<String>,
    pub first_finding: Option<Duration>,
    deadline: Option<Instant>,
}

impl Experiment {
    /// Runs the references, then the schedules. Partial results are kept, whatever happens.
    pub fn run(
        exec: &mut dyn Execute,
        s: &Scenario,
        schedules: impl IntoIterator<Item = RunPlan>,
        o: &Options,
    ) -> Experiment {
        let mut e = Experiment {
            legal: o.legal,
            deadline: o.max_time.map(|t| o.started + t),
            ..Experiment::default()
        };
        o.progress("running each version alone, for comparison");
        let references: Vec<RunPlan> = [plan::r1(s), plan::r2(s)]
            .iter()
            .flat_map(|p| vec![p.clone(); REPEATS])
            .collect();
        exec.execute_all(s, &references, &mut |trace| {
            let runs = if e.refs.r1.len() < REPEATS {
                &mut e.refs.r1
            } else {
                &mut e.refs.r2
            };
            let valid = trace.is_valid();
            runs.push(trace);
            valid
        });
        // Nothing can be judged without every reference.
        if e.invalid().next().is_some() {
            return e;
        }
        e.r2_migrated = Some(exec.execute(s, &plan::r2_migrated(s)));
        if e.is_broken() {
            return e;
        }
        let plan = plan::no_transition(s);
        let trace = exec.execute(s, &plan);
        let mismatch = no_transition_mismatch(&trace, &e.refs, s);
        e.no_transition = Some(trace);
        if let Some(why) = mismatch {
            e.blocked = Some(e.diagnose(exec, s, &plan, why));
        }
        if e.is_broken() || e.blocked.is_some() {
            return e;
        }

        let plans: Vec<RunPlan> = schedules.into_iter().collect();
        let most = o.max_schedules.unwrap_or(plans.len()).min(plans.len());
        let mut unusable = None;
        if e.has_time() {
            let mut in_a_row = 0;
            o.progress(&format!("running {most} schedules"));
            let mut last = Instant::now();
            exec.execute_all(s, &plans[..most], &mut |trace| {
                let judged = e.judge(trace, s);
                if e.first_finding.is_none() && !failures(&judged).is_empty() {
                    e.first_finding = Some(o.started.elapsed());
                }
                e.stopped = e.reason_to_stop(&judged, &mut in_a_row);
                if let (Judgement::Inconclusive(why), true) =
                    (&judged.judgement, judged.trace.is_valid())
                {
                    unusable = Some((judged.trace.plan.clone(), why.clone()));
                }
                e.schedules.push(judged);
                if last.elapsed() > PROGRESS_EVERY {
                    last = Instant::now();
                    o.progress(&format!("{} of {most} schedules done", e.schedules.len()));
                }
                e.stopped.is_none() && unusable.is_none() && e.has_time()
            });
        }
        if let Some((plan, why)) = unusable {
            e.blocked = Some(e.diagnose(exec, s, &plan, why));
        } else if e.stopped.is_none() && e.schedules.len() < plans.len() {
            e.stopped = Some(match e.schedules.len() == most {
                true => format!("the limit of {most} schedules was reached"),
                false => "the time limit was reached".into(),
            });
        }
        if e.schedules.iter().any(|j| !failures(j).is_empty()) {
            o.progress("divergence found; running it again to confirm and explain it");
        }
        for n in 0..e.schedules.len() {
            e.confirm(exec, s, n);
        }
        if o.attribute && e.blocked.is_none() {
            e.explain(exec, s);
        }
        e
    }

    /// One failed run is counted and the next one starts. These are the cases in which that is pointless.
    fn reason_to_stop(&self, judged: &Judged, in_a_row: &mut usize) -> Option<String> {
        let code = match &judged.trace.status {
            RunStatus::Invalid(InvalidReason::Interrupted) => {
                return Some("interrupted by the user".into());
            }
            RunStatus::Invalid(reason) => self.code_of(reason),
            RunStatus::Valid => OK,
        };
        *in_a_row = if code == HARNESS_FAILURE {
            *in_a_row + 1
        } else {
            0
        };
        if code == INVALID {
            return Some("the scenario can't be tested".into());
        }
        (*in_a_row == MOST_FAILURES).then(|| format!("{in_a_row} harness failures in a row"))
    }

    pub fn has_time(&self) -> bool {
        self.deadline.is_none_or(|d| Instant::now() < d)
    }

    pub fn is_complete(&self) -> bool {
        self.schedules.len() >= self.legal && self.stopped.is_none()
    }

    fn judge(&mut self, mut trace: Trace, s: &Scenario) -> Judged {
        let failed = self.failed_migration(&trace);
        if let Some(f) = &failed {
            trace.failed_migration = Some(TransitionId(f.signature.op.0.clone()));
            trace.status = RunStatus::Valid;
        }
        let judged = guarded(|| judge(&trace, &self.refs, s, &mut self.uses));
        let mut judgement = judged.unwrap_or_else(|reason| {
            let why = reason.to_string();
            trace.status = RunStatus::Invalid(reason);
            Judgement::Inconclusive(why)
        });
        if let Judgement::Judged(findings) = &mut judgement {
            findings.extend(invariant::findings(&trace, s));
            let downstream = findings.iter().any(|f| is_failure(f.class));
            findings.extend(failed.map(|f| Finding { downstream, ..f }));
        }
        Judged { trace, judgement }
    }

    /// ADR 013: the command ended by itself with an error, and the same rollout works without traffic.
    fn failed_migration(&self, trace: &Trace) -> Option<Finding> {
        let RunStatus::Invalid(InvalidReason::MigrationFailed {
            transition,
            exit_code,
            stderr,
        }) = &trace.status
        else {
            return None;
        };
        let by_itself = *exit_code > 0 && ![125, 137].contains(exit_code);
        let works_alone = self.r2_migrated.as_ref().is_some_and(Trace::is_valid);
        (by_itself && works_alone).then(|| Finding {
            class: Class::BehavioralDivergence,
            signature: Signature {
                op: OpId(transition.0.clone()),
                path: "migration".into(),
                kind: DiffKind::Migration,
                pattern: RefPattern::SingleReference,
                version: Version::V2,
                origin: None,
            },
            downstream: false,
            expected: Some("the migration succeeds, as it does without traffic".into()),
            actual: Some(format!("exit code {exit_code}: {stderr}").into()),
            note: Some("the steps after it did not run".into()),
        })
    }

    /// Runs a schedule again, outside of the coverage.
    pub fn rerun(&mut self, exec: &mut dyn Execute, s: &Scenario, plan: &RunPlan, times: usize) {
        exec.execute_all(s, &vec![plan.clone(); times], &mut |trace| {
            let judged = self.judge(trace, s);
            let valid = judged.trace.is_valid();
            self.reruns.push(judged);
            valid
        });
    }

    /// Reruns a schedule that shows a new failure. Whatever doesn't repeat every time is inconclusive.
    fn confirm(&mut self, exec: &mut dyn Execute, s: &Scenario, n: usize) {
        let seen = failures(&self.schedules[n]);
        let mut new = Vec::new();
        for signature in seen {
            match self.groups.iter_mut().find(|g| g.signature == signature) {
                Some(group) => group.count += 1,
                None => new.push(signature),
            }
        }
        if new.is_empty() {
            return;
        }
        let plan = self.schedules[n].trace.plan.clone();
        let first = self.reruns.len();
        self.rerun(exec, s, &plan, REPEATS);
        let again: Vec<Vec<Signature>> = self.reruns[first..].iter().map(failures).collect();
        let Judgement::Judged(findings) = &mut self.schedules[n].judgement else {
            return;
        };
        for signature in &new {
            let times = again.iter().filter(|r| r.contains(signature)).count();
            if times == REPEATS {
                self.groups.push(Group {
                    signature: signature.clone(),
                    first: n,
                    count: 1,
                    attribution: None,
                    database: None,
                });
                continue;
            }
            for f in findings.iter_mut().filter(|f| f.signature == *signature) {
                f.class = Class::Inconclusive;
                f.note = Some(format!(
                    "seen again in only {times} of {REPEATS} reruns of this schedule"
                ));
            }
        }
        // A failure that shows up only now is just as unstable.
        for rerun in &self.reruns[first..] {
            for f in rerun.judgement.findings() {
                let known = self.groups.iter().any(|g| g.signature == f.signature)
                    || findings.iter().any(|k| k.signature == f.signature);
                if is_failure(f.class) && !known {
                    let note = Some("seen only when the same schedule ran again".into());
                    findings.push(Finding {
                        class: Class::Inconclusive,
                        note,
                        ..f.clone()
                    });
                }
            }
        }
    }

    /// Looks for the factors of each failure and for its traces in the database.
    fn explain(&mut self, exec: &mut dyn Execute, s: &Scenario) {
        let mut upgraded = None;
        for n in 0..self.groups.len().min(MOST_EXPLAINED) {
            let signature = self.groups[n].signature.clone();
            let plan = self.schedules[self.groups[n].first].trace.plan.clone();
            let attribution = attribute(self, exec, s, &signature, &plan);
            self.groups[n].attribution = Some(attribution);
            if self.has_time() {
                let reference =
                    upgraded.get_or_insert_with(|| exec.tables(s, &plan::r2_migrated(s)));
                let reference = reference.clone();
                let rows = reference.and_then(|r| Ok(row_differences(&exec.tables(s, &plan)?, &r)));
                self.groups[n].database = Some(rows);
            }
        }
    }

    /// Section 16.4 of the plan: is it the app, or Skew?
    fn diagnose(
        &mut self,
        exec: &mut dyn Execute,
        s: &Scenario,
        plan: &RunPlan,
        why: String,
    ) -> String {
        let before = plan
            .steps
            .iter()
            .take_while(|x| matches!(x, Step::Op { .. }))
            .count();
        let r1 = plan::r1(s);
        let mut first_steps = plan.clone();
        first_steps.steps.truncate(before);
        let runs = [&r1, plan].map(|p| {
            (0..DIAGNOSIS_RUNS)
                .map(|_| exec.execute(s, p))
                .collect::<Vec<_>>()
        });
        let mut uses = Vec::new();
        let is_first = |op: &OpId| {
            first_steps
                .steps
                .iter()
                .any(|x| matches!(x, Step::Op { op: o, .. } if o == op))
        };
        let mut varies = |runs: &[Trace]| {
            let all = unstable(runs, s, &mut uses);
            all.into_iter()
                .any(|(op, d)| is_first(&op) && !d.is_empty())
        };
        let [r1_runs, plan_runs] = &runs;
        let verdict = if runs.iter().flatten().any(|t| !t.is_valid()) {
            "undetermined, because a repeated run was invalid".to_string()
        } else if varies(r1_runs) || varies(plan_runs) {
            "instability: identical runs disagree".into()
        } else {
            let from_r1 = traces(&r1_runs[0], &plan_runs[0], s, &mut Vec::new());
            let differs = from_r1
                .iter()
                .any(|(op, d)| is_first(op) && !d.differences.is_empty());
            match differs.then(|| exec.self_test()) {
                None => "instability: the difference did not come back".into(),
                Some(Ok(true)) => {
                    "undetermined: Skew's built-in stable app passes the same check".into()
                }
                Some(Ok(false)) => {
                    "suspected harness malfunction: Skew's built-in stable app fails too".into()
                }
                Some(Err(e)) => {
                    format!("undetermined: the built-in stable app could not be tested: {e}")
                }
            }
        };
        let judged = |trace| Judged {
            trace,
            judgement: Judgement::Inconclusive("repeated for a diagnosis".into()),
        };
        self.reruns.extend(runs.into_iter().flatten().map(judged));
        format!("{why}\n  diagnosis: {verdict}")
    }

    /// Invariants that fail with one version alone. No rollout is needed to break them.
    pub fn broken_alone(&self, s: &Scenario) -> Vec<(&Trace, Finding)> {
        let refs = [self.refs.r1.first(), self.refs.r2.first()];
        let of = |t| invariant::findings(t, s).into_iter().map(move |f| (t, f));
        refs.into_iter().flatten().flat_map(of).collect()
    }

    pub fn traces(&self) -> impl Iterator<Item = &Trace> {
        let refs = self.refs.r1.iter().chain(&self.refs.r2);
        let checks = self.r2_migrated.iter().chain(&self.no_transition);
        refs.chain(checks)
            .chain(&self.r1_expanded)
            .chain(self.schedules.iter().chain(&self.reruns).map(|j| &j.trace))
    }

    pub fn invalid(&self) -> impl Iterator<Item = (&Trace, &InvalidReason)> {
        self.traces().filter_map(|t| match &t.status {
            RunStatus::Invalid(reason) => Some((t, reason)),
            RunStatus::Valid => None,
        })
    }

    pub fn findings(&self) -> impl Iterator<Item = (&Trace, &Finding)> {
        self.schedules
            .iter()
            .flat_map(|j| j.judgement.findings().iter().map(|f| (&j.trace, f)))
    }

    fn is_broken(&self) -> bool {
        self.invalid().any(|(_, r)| self.code_of(r) >= INVALID)
    }

    fn code_of(&self, reason: &InvalidReason) -> i32 {
        match reason {
            InvalidReason::RequestTimeout { .. } | InvalidReason::Interrupted => ATTENTION,
            InvalidReason::MigratesOnStartup { .. } | InvalidReason::ProbeMutates { .. } => INVALID,
            // A migration that fails without any mixed versions is unusable for every schedule.
            InvalidReason::MigrationFailed { transition, .. } => {
                let alone = self.r2_migrated.as_ref().map(|t| &t.status);
                match alone {
                    Some(RunStatus::Invalid(InvalidReason::MigrationFailed {
                        transition: t,
                        ..
                    })) if t == transition => INVALID,
                    _ => HARNESS_FAILURE,
                }
            }
            InvalidReason::Harness(_) => HARNESS_FAILURE,
        }
    }

    /// Section 16.2 of the plan. When several apply, the order is 4, 3, 1, 2, 0.
    pub fn exit_code(&self, s: &Scenario) -> i32 {
        let from_runs = self.invalid().map(|(_, r)| self.code_of(r));
        let from_schedules = self.schedules.iter().flat_map(|j| match &j.judgement {
            Judgement::Inconclusive(_) => vec![ATTENTION],
            Judgement::Judged(findings) => {
                findings.iter().map(|f| code_of_class(f.class)).collect()
            }
        });
        let alone = self.broken_alone(s);
        let alone = alone.iter().map(|(_, f)| code_of_class(f.class));
        let mut codes: Vec<i32> = from_runs.chain(from_schedules).chain(alone).collect();
        if self.blocked.is_some() || self.schedules.is_empty() {
            codes.push(ATTENTION);
        }
        [HARNESS_FAILURE, INVALID, DIVERGENCE, ATTENTION]
            .into_iter()
            .find(|c| codes.contains(c))
            .unwrap_or(OK)
    }
}

fn code_of_class(class: Class) -> i32 {
    match class {
        Class::InvariantViolation | Class::BehavioralDivergence => DIVERGENCE,
        Class::VersionDifference | Class::Inconclusive => ATTENTION,
        Class::ExpectedDifference => OK,
    }
}

/// A mistake in the comparison must not look like a result.
fn guarded(work: impl FnOnce() -> Judgement) -> Result<Judgement, InvalidReason> {
    let why = "the comparison failed; this is a defect in Skew";
    catch_unwind(AssertUnwindSafe(work)).map_err(|_| InvalidReason::Harness(why.into()))
}

pub fn is_failure(class: Class) -> bool {
    code_of_class(class) == DIVERGENCE
}

/// The different failure identities of one run.
fn failures(j: &Judged) -> Vec<Signature> {
    let mut all: Vec<Signature> = Vec::new();
    for f in j.judgement.findings() {
        if is_failure(f.class) && !all.contains(&f.signature) {
            all.push(f.signature.clone());
        }
    }
    all
}

fn row_differences(failing: &Tables, reference: &Tables) -> Vec<RowDifference> {
    let only_in = |a: &Tables, b: &Tables, in_failing_run: bool| {
        let mut rows = Vec::new();
        for (table, mine) in a {
            let mut others = b.get(table).cloned().unwrap_or_default();
            for row in mine {
                match others.iter().position(|o| o == row) {
                    Some(n) => drop(others.swap_remove(n)),
                    None => rows.push(RowDifference {
                        table: table.clone(),
                        in_failing_run,
                        row: row.clone(),
                    }),
                }
            }
        }
        rows
    };
    [
        only_in(failing, reference, true),
        only_in(reference, failing, false),
    ]
    .concat()
}

/// The same path as R1 under another name must give what R1 gave.
fn no_transition_mismatch(trace: &Trace, refs: &References, s: &Scenario) -> Option<String> {
    let RunStatus::Valid = trace.status else {
        return Some("the no-transition check did not finish".into());
    };
    let mut uses = Vec::new();
    let from_r1 = traces(refs.r1.first()?, trace, s, &mut uses);
    let op = first_mismatch(
        &trace.observations,
        &from_r1,
        &unstable(&refs.r1, s, &mut uses),
    )?;
    Some(format!(
        "without any transition, '{}' already differs from R1",
        op.0
    ))
}

#[cfg(test)]
pub mod testing {
    use super::*;
    use crate::plan::{PlanKind, Step};
    use crate::scenario::Version;
    use crate::trace::{Body, Observation, OpOutcome};
    use serde_json::json;

    /// Answers without Docker. `answer` gets the plan, the position in it and the version.
    pub struct Fake<F>(pub F);

    impl<F: FnMut(&RunPlan, usize, Version) -> Result<serde_json::Value, InvalidReason>> Execute
        for Fake<F>
    {
        fn execute(&mut self, _: &Scenario, plan: &RunPlan) -> Trace {
            let mut trace = Trace::new(plan);
            for (n, step) in plan.steps.iter().enumerate() {
                let version = match step {
                    Step::Op { version, .. } => *version,
                    Step::Transition(_) => Version::V1,
                };
                let body = match (self.0)(plan, n, version) {
                    Ok(body) => body,
                    Err(reason) => {
                        trace.status = RunStatus::Invalid(reason);
                        break;
                    }
                };
                if let Step::Op { op, version } = step {
                    trace.observations.push(Observation {
                        op: op.clone(),
                        version: *version,
                        request: None,
                        outcome: OpOutcome::Response {
                            status: 200,
                            body: Body::Json(body),
                        },
                        sent_at_ms: 0,
                        elapsed_ms: 0,
                    });
                }
            }
            trace
        }

        fn self_test(&mut self) -> Result<bool, String> {
            Ok(true)
        }

        fn tables(&mut self, _: &Scenario, _: &RunPlan) -> Result<Tables, String> {
            Ok(Tables::new())
        }
    }

    pub fn options(attribute: bool) -> Options {
        Options {
            started: Instant::now(),
            legal: 1,
            max_schedules: None,
            max_time: None,
            attribute,
        }
    }

    pub fn is_schedule(plan: &RunPlan) -> bool {
        matches!(plan.kind, PlanKind::Schedule(_))
    }

    pub fn ok() -> serde_json::Value {
        json!({"ok": true})
    }
}

#[cfg(test)]
mod tests {
    use super::testing::{Fake, is_schedule, ok, options};
    use super::*;
    use crate::plan::{PlanKind, Step};
    use crate::scenario::Outcome;
    use crate::scenario::testing::example;
    use crate::schedule::generate::schedules;
    use crate::schedule::text;
    use serde_json::json;

    fn check(
        answer: impl FnMut(&RunPlan, usize, Version) -> Result<Value, InvalidReason>,
    ) -> Experiment {
        let s = example();
        let steps = "!expand !start_v2 !backfill update-address@v1 read-address@v2 !stop_v1";
        let steps = text::parse(steps, &s, Outcome::Complete).unwrap();
        Experiment::run(
            &mut Fake(answer),
            &s,
            [plan::schedule(&s, Outcome::Complete, steps)],
            &options(false),
        )
    }

    fn harness() -> InvalidReason {
        InvalidReason::Harness("x".into())
    }

    #[test]
    fn codes_follow_what_happened() {
        assert_eq!(check(|_, _, _| Ok(ok())).exit_code(&example()), OK);
        assert_eq!(
            check(|p, _, _| Ok(json!(is_schedule(p)))).exit_code(&example()),
            ATTENTION,
            "the setup differs too"
        );
        let read = |p: &RunPlan, n: usize, _| Ok(json!(is_schedule(p) && n == 5));
        assert_eq!(check(read).exit_code(&example()), DIVERGENCE);
        let by_version =
            |_: &RunPlan, n: usize, v| Ok(json!(if n > 0 && v == Version::V2 { 2 } else { 1 }));
        assert_eq!(check(by_version).exit_code(&example()), ATTENTION);
    }

    #[test]
    fn a_failure_is_never_clean() {
        let schedule_fails = check(|p, _, _| {
            if is_schedule(p) {
                Err(harness())
            } else {
                Ok(ok())
            }
        });
        assert_eq!(schedule_fails.exit_code(&example()), HARNESS_FAILURE);
        // The schedule would be clean, but a reference failed.
        let reference_fails = check(|p, _, _| {
            if p.kind == PlanKind::R2 {
                Err(harness())
            } else {
                Ok(ok())
            }
        });
        assert_eq!(reference_fails.exit_code(&example()), HARNESS_FAILURE);
        assert!(reference_fails.schedules.is_empty());
        let timeout = check(|p, _, _| match is_schedule(p) {
            true => Err(InvalidReason::RequestTimeout {
                op: example().operations[0].id.clone(),
            }),
            false => Ok(ok()),
        });
        assert_eq!(timeout.exit_code(&example()), ATTENTION);
        assert_eq!(Experiment::default().exit_code(&example()), ATTENTION);
    }

    #[test]
    fn a_failed_migration_is_the_scenarios_fault_only_if_it_always_fails() {
        let fail = |p: &RunPlan, n: usize| match &p.steps[n] {
            Step::Transition(t) if t.0 == "backfill" => Err(InvalidReason::MigrationFailed {
                transition: t.clone(),
                exit_code: 1,
                stderr: String::new(),
            }),
            _ => Ok(ok()),
        };
        assert_eq!(check(|p, n, _| fail(p, n)).exit_code(&example()), INVALID);
        // ADR 013: after traffic only, and every time, it is a divergence.
        let only_mixed = check(|p, n, _| if is_schedule(p) { fail(p, n) } else { Ok(ok()) });
        assert_eq!(only_mixed.exit_code(&example()), DIVERGENCE);
        assert_eq!(only_mixed.groups[0].signature.op.0, "backfill");
        // Not every time, or not by itself: nothing is concluded, or the harness is at fault.
        let mut runs = 0;
        let sometimes = check(|p, n, _| {
            runs += usize::from(is_schedule(p) && n == 0);
            if is_schedule(p) && runs != 3 {
                fail(p, n)
            } else {
                Ok(ok())
            }
        });
        assert_eq!(sometimes.exit_code(&example()), ATTENTION);
        for code in [137, -1] {
            let killed = check(|p, n, _| match fail(p, n) {
                Err(InvalidReason::MigrationFailed {
                    transition, stderr, ..
                }) if is_schedule(p) => Err(InvalidReason::MigrationFailed {
                    transition,
                    exit_code: code,
                    stderr,
                }),
                _ => Ok(ok()),
            });
            assert_eq!(killed.exit_code(&example()), HARNESS_FAILURE, "{code}");
        }
    }

    #[test]
    fn a_no_transition_run_that_differs_from_r1_blocks_everything() {
        let e = check(|p, _, _| Ok(json!(p.kind == PlanKind::NoTransition)));
        assert!(e.blocked.is_some() && e.schedules.is_empty());
        assert_eq!(e.exit_code(&example()), ATTENTION);
    }

    /// Runs all 60 schedules of the example, or as many as the options allow.
    fn explore(
        o: Options,
        app: impl FnMut(&RunPlan, usize, Version) -> Result<Value, InvalidReason>,
    ) -> Experiment {
        let s = example();
        let all = [Outcome::Complete, Outcome::Abort]
            .map(|o| schedules(&s, o).unwrap().collect::<Vec<_>>());
        Experiment::run(
            &mut Fake(app),
            &s,
            all.concat(),
            &Options { legal: 60, ..o },
        )
    }

    /// The app answers wrongly at the last step of a schedule, as often as `wrong` says.
    fn wrong_at_the_end(wrong: impl Fn(usize) -> bool) -> Experiment {
        let mut runs = 0;
        check(move |p, n, _| {
            let last = is_schedule(p) && n + 1 == p.steps.len();
            runs += usize::from(last);
            Ok(json!(last && wrong(runs)))
        })
    }

    #[test]
    fn every_schedule_runs_once_and_one_failure_is_one_group() {
        let e = explore(options(false), |p, n, _| {
            Ok(json!(is_schedule(p) && n + 1 == p.steps.len()))
        });
        assert!(e.is_complete());
        let mut plans: Vec<_> = e
            .schedules
            .iter()
            .map(|j| format!("{:?}", j.trace.plan))
            .collect();
        plans.sort();
        plans.dedup();
        assert_eq!(plans.len(), 60);
        // The final read is served by V2 after a complete rollout and by V1 after an abort.
        assert_eq!(
            e.groups.iter().map(|g| g.count).collect::<Vec<_>>(),
            [30, 30]
        );
        assert_eq!(e.reruns.len(), 2 * REPEATS);
        assert!(e.first_finding.is_some());
    }

    #[test]
    fn a_budget_stops_with_its_coverage() {
        let e = explore(
            Options {
                max_schedules: Some(7),
                ..options(false)
            },
            |_, _, _| Ok(ok()),
        );
        assert_eq!((e.schedules.len(), e.is_complete()), (7, false));
        assert!(e.stopped.as_ref().unwrap().contains("7 schedules"));
        assert_eq!(e.exit_code(&example()), OK);
        let e = explore(
            Options {
                max_time: Some(Duration::ZERO),
                ..options(false)
            },
            |_, _, _| Ok(ok()),
        );
        assert_eq!((e.schedules.len(), e.exit_code(&example())), (0, ATTENTION));
    }

    #[test]
    fn single_failures_are_counted_and_three_in_a_row_stop() {
        let mut runs = 0;
        let e = explore(options(false), |p, n, _| {
            runs += usize::from(is_schedule(p) && n == 0);
            if is_schedule(p) && runs % 3 == 0 {
                Err(harness())
            } else {
                Ok(ok())
            }
        });
        assert_eq!((e.schedules.len(), e.invalid().count()), (60, 20));
        assert_eq!(e.exit_code(&example()), HARNESS_FAILURE);
        let e = explore(options(false), |p, _, _| {
            if is_schedule(p) {
                Err(harness())
            } else {
                Ok(ok())
            }
        });
        assert_eq!(e.schedules.len(), 3);
        assert!(e.stopped.unwrap().contains("3 harness failures"));
    }

    #[test]
    fn an_interruption_keeps_what_is_there() {
        let mut runs = 0;
        let e = explore(options(false), |p, n, _| {
            runs += usize::from(is_schedule(p) && n == 0);
            if runs == 5 {
                Err(InvalidReason::Interrupted)
            } else {
                Ok(ok())
            }
        });
        assert_eq!(e.schedules.len(), 5);
        assert_eq!(e.exit_code(&example()), ATTENTION);
    }

    #[test]
    fn a_failure_must_repeat_every_time() {
        assert_eq!(wrong_at_the_end(|_| true).groups.len(), 1);
        // Run 1 finds it, runs 2 to 4 are the reruns.
        for wrong in [&[1][..], &[1, 3], &[1, 2, 3]] {
            let e = wrong_at_the_end(|run| wrong.contains(&run));
            assert!(e.groups.is_empty());
            assert_eq!(
                e.exit_code(&example()),
                ATTENTION,
                "wrong in runs {wrong:?}"
            );
        }
    }

    #[test]
    fn a_comparison_that_breaks_is_a_harness_failure() {
        let reason = guarded(|| panic!("a defect")).err().unwrap();
        assert_eq!(Experiment::default().code_of(&reason), HARNESS_FAILURE);
    }

    /// The first operation differs from R1 although nothing was deployed yet.
    fn diagnosed(
        stable_app: Result<bool, String>,
        answer: impl FnMut(&RunPlan, usize, Version) -> Result<Value, InvalidReason>,
    ) -> String {
        struct With<F>(Fake<F>, Result<bool, String>);
        impl<F: FnMut(&RunPlan, usize, Version) -> Result<Value, InvalidReason>> Execute for With<F> {
            fn execute(&mut self, s: &Scenario, plan: &RunPlan) -> Trace {
                self.0.execute(s, plan)
            }
            fn self_test(&mut self) -> Result<bool, String> {
                self.1.clone()
            }
            fn tables(&mut self, s: &Scenario, plan: &RunPlan) -> Result<Tables, String> {
                self.0.tables(s, plan)
            }
        }
        let e = Experiment::run(
            &mut With(Fake(answer), stable_app),
            &example(),
            [],
            &options(false),
        );
        assert_eq!(e.exit_code(&example()), ATTENTION);
        e.blocked.unwrap()
    }

    #[test]
    fn a_failed_check_is_diagnosed() {
        let always = |p: &RunPlan, _: usize, _| Ok(json!(p.kind == PlanKind::NoTransition));
        assert!(diagnosed(Ok(true), always).contains("undetermined"));
        assert!(diagnosed(Ok(false), always).contains("suspected harness malfunction"));
        assert!(diagnosed(Err("no Docker".into()), always).contains("undetermined"));
        let mut calls = 0;
        let unstable = move |p: &RunPlan, _: usize, _| {
            calls += 1;
            Ok(json!(if p.kind == PlanKind::NoTransition {
                calls
            } else {
                0
            }))
        };
        assert!(diagnosed(Ok(true), unstable).contains("instability"));
    }

    #[test]
    fn rows_are_compared_as_a_set() {
        let tables =
            |rows: Value| Tables::from([("t".to_string(), rows.as_array().unwrap().clone())]);
        let found = row_differences(&tables(json!([1, 2, 2])), &tables(json!([2, 1, 3])));
        let short: Vec<_> = found
            .iter()
            .map(|d| (d.in_failing_run, d.row.clone()))
            .collect();
        assert_eq!(short, [(true, json!(2)), (false, json!(3))]);
    }
}
