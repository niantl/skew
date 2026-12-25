//! Runs references and schedules, and sums up what they show.

use crate::compare::judge::{Judgement, References, judge};
use crate::compare::{Class, Finding, diff};
use crate::plan::{self, RunPlan};
use crate::run::Execute;
use crate::scenario::Scenario;
use crate::trace::{InvalidReason, RunStatus, Trace};

/// How often each reference runs. Runs that disagree show which paths can't be judged.
const REPEATS: usize = 3;

pub const OK: i32 = 0;
pub const DIVERGENCE: i32 = 1;
pub const ATTENTION: i32 = 2;
pub const INVALID: i32 = 3;
pub const HARNESS_FAILURE: i32 = 4;

pub struct Judged {
    pub trace: Trace,
    pub judgement: Judgement,
}

/// Everything one `skew check` ran.
#[derive(Default)]
pub struct Experiment {
    pub refs: References,
    pub r2_migrated: Option<Trace>,
    pub no_transition: Option<Trace>,
    /// Why no schedule can be judged, if the no-transition check failed.
    pub blocked: Option<String>,
    pub schedules: Vec<Judged>,
}

impl Experiment {
    /// Runs the references, then the schedules. Stops at the first failure of the harness or scenario,
    /// because nothing after it could be trusted.
    pub fn run(
        exec: &mut dyn Execute,
        s: &Scenario,
        schedules: impl IntoIterator<Item = RunPlan>,
    ) -> Experiment {
        let mut e = Experiment::default();
        for (plan, slot) in [(plan::r1(s), 0), (plan::r2(s), 1)] {
            for _ in 0..REPEATS {
                let trace = exec.execute(s, &plan);
                [&mut e.refs.r1, &mut e.refs.r2][slot].push(trace);
                // Nothing can be judged without every reference.
                if e.invalid().next().is_some() {
                    return e;
                }
            }
        }
        e.r2_migrated = Some(exec.execute(s, &plan::r2_migrated(s)));
        if e.is_broken() {
            return e;
        }
        let trace = exec.execute(s, &plan::no_transition(s));
        e.blocked = no_transition_mismatch(&trace, &e.refs);
        e.no_transition = Some(trace);
        if e.is_broken() || e.blocked.is_some() {
            return e;
        }
        for plan in schedules {
            let trace = exec.execute(s, &plan);
            let judgement = judge(&trace, &e.refs, s);
            e.schedules.push(Judged { trace, judgement });
            if e.is_broken() {
                break;
            }
        }
        e
    }

    pub fn traces(&self) -> impl Iterator<Item = &Trace> {
        let refs = self.refs.r1.iter().chain(&self.refs.r2);
        let checks = self.r2_migrated.iter().chain(&self.no_transition);
        refs.chain(checks)
            .chain(self.schedules.iter().map(|j| &j.trace))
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
            InvalidReason::RequestTimeout { .. } => ATTENTION,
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
    pub fn exit_code(&self) -> i32 {
        let from_runs = self.invalid().map(|(_, r)| self.code_of(r));
        let from_schedules = self.schedules.iter().flat_map(|j| match &j.judgement {
            Judgement::Inconclusive(_) => vec![ATTENTION],
            Judgement::Judged(findings) => {
                findings.iter().map(|f| code_of_class(f.class)).collect()
            }
        });
        let mut codes: Vec<i32> = from_runs.chain(from_schedules).collect();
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

/// The same path as R1 under another name must give what R1 gave.
fn no_transition_mismatch(trace: &Trace, refs: &References) -> Option<String> {
    let RunStatus::Valid = trace.status else {
        return Some("the no-transition check did not finish".into());
    };
    trace.observations.iter().find_map(|o| {
        let same = |r: &Trace| {
            r.of(&o.op)
                .is_some_and(|r| diff::diff(&r.outcome, &o.outcome).is_empty())
        };
        let unstable = refs
            .r1
            .iter()
            .any(|r| r.of(&o.op).map(|x| &x.outcome) != refs.r1[0].of(&o.op).map(|x| &x.outcome));
        (!unstable && !refs.r1.iter().any(same)).then(|| {
            format!(
                "without any transition, '{}' already differs from R1",
                o.op.0
            )
        })
    })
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
    use super::testing::{Fake, is_schedule, ok};
    use super::*;
    use crate::plan::{PlanKind, Step};
    use crate::scenario::testing::address;
    use crate::scenario::{Outcome, Version};
    use crate::schedule::text;
    use serde_json::{Value, json};

    fn check(
        answer: impl FnMut(&RunPlan, usize, Version) -> Result<Value, InvalidReason>,
    ) -> Experiment {
        let s = address();
        let steps = "!expand !start_v2 !backfill update-address@v1 read-address@v2 !stop_v1";
        let steps = text::parse(steps, &s, Outcome::Complete).unwrap();
        Experiment::run(
            &mut Fake(answer),
            &s,
            [plan::schedule(&s, Outcome::Complete, steps)],
        )
    }

    fn harness() -> InvalidReason {
        InvalidReason::Harness("x".into())
    }

    #[test]
    fn codes_follow_what_happened() {
        assert_eq!(check(|_, _, _| Ok(ok())).exit_code(), OK);
        assert_eq!(
            check(|p, _, _| Ok(json!(is_schedule(p)))).exit_code(),
            ATTENTION,
            "the setup differs too"
        );
        let read = |p: &RunPlan, n: usize, _| Ok(json!(is_schedule(p) && n == 5));
        assert_eq!(check(read).exit_code(), DIVERGENCE);
        let by_version =
            |_: &RunPlan, n: usize, v| Ok(json!(if n > 0 && v == Version::V2 { 2 } else { 1 }));
        assert_eq!(check(by_version).exit_code(), ATTENTION);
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
        assert_eq!(schedule_fails.exit_code(), HARNESS_FAILURE);
        // The schedule would be clean, but a reference failed.
        let reference_fails = check(|p, _, _| {
            if p.kind == PlanKind::R2 {
                Err(harness())
            } else {
                Ok(ok())
            }
        });
        assert_eq!(reference_fails.exit_code(), HARNESS_FAILURE);
        assert!(reference_fails.schedules.is_empty());
        let timeout = check(|p, _, _| match is_schedule(p) {
            true => Err(InvalidReason::RequestTimeout {
                op: address().operations[0].id.clone(),
            }),
            false => Ok(ok()),
        });
        assert_eq!(timeout.exit_code(), ATTENTION);
        assert_eq!(Experiment::default().exit_code(), ATTENTION);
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
        assert_eq!(check(|p, n, _| fail(p, n)).exit_code(), INVALID);
        let only_mixed = check(|p, n, _| if is_schedule(p) { fail(p, n) } else { Ok(ok()) });
        assert_eq!(only_mixed.exit_code(), HARNESS_FAILURE);
    }

    #[test]
    fn a_no_transition_run_that_differs_from_r1_blocks_everything() {
        let e = check(|p, _, _| Ok(json!(p.kind == PlanKind::NoTransition)));
        assert!(e.blocked.is_some() && e.schedules.is_empty());
        assert_eq!(e.exit_code(), ATTENTION);
    }
}
