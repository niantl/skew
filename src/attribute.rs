//! Changes one thing at a time to find what a divergence needs (section 16.3 of the plan).

use std::collections::BTreeSet;

use serde::Serialize;

use crate::compare::Class;
use crate::compare::diff::traces;
use crate::compare::judge::{Judgement, unstable};
use crate::compare::path::JsonPath;
use crate::explore::{Experiment, Judged, REPEATS};
use crate::plan::{self, RunPlan, Step};
use crate::run::Execute;
use crate::scenario::{OpId, Outcome, Scenario, TransitionId, TransitionKind, Version};
use crate::schedule::text;
use crate::signature::Signature;
use crate::trace::Trace;

/// How many other positions of one transition may be tried with new runs.
const MOST_POSITIONS: usize = 3;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Change {
    Version(OpId, Version),
    Position(TransitionId),
    Outcome,
}

/// One change that removed the divergence in every run.
#[derive(Debug, Clone, Serialize)]
pub struct Factor {
    pub change: Change,
    pub schedule: String,
    pub runs: usize,
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct Attribution {
    pub factors: Vec<Factor>,
    /// The divergence was still there after these changes.
    pub not_necessary: Vec<Change>,
    /// Nothing is known about these changes, for the given reason.
    pub not_tested: Vec<(Change, String)>,
    pub labels: BTreeSet<Label>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Label {
    VersionIncompatibility,
    MigrationOrBackfill,
    MixedVersionCoexistence,
    Rollback,
}

impl std::fmt::Display for Label {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Label::VersionIncompatibility => "version incompatibility",
            Label::MigrationOrBackfill => "migration or backfill",
            Label::MixedVersionCoexistence => "mixed-version coexistence",
            Label::Rollback => "rollback",
        })
    }
}

enum Tried {
    Clean,
    Diverges,
    Unknown(String),
}

/// Runs the interventions for one failure identity, starting from a schedule that showed it.
pub fn attribute(
    e: &mut Experiment,
    exec: &mut dyn Execute,
    s: &Scenario,
    sig: &Signature,
    from: &RunPlan,
) -> Attribution {
    let mut a = Attribution::default();
    let outcome = from.kind.outcome();
    let steps = from.explored(s).to_vec();

    for (n, step) in steps.iter().enumerate() {
        let Step::Op { op, version } = step else {
            continue;
        };
        let other = version.other();
        if !s.operation(op).is_some_and(|o| o.supports(other)) {
            continue;
        }
        let change = Change::Version(op.clone(), other);
        let mut flipped = steps.clone();
        flipped[n] = Step::Op {
            op: op.clone(),
            version: other,
        };
        match legal(s, outcome, flipped) {
            Some(plan) => {
                let tried = attempt(e, exec, s, sig, &plan);
                a.record(change, &plan, s, tried);
            }
            None => a
                .not_tested
                .push((change, format!("{other} isn't running at this point"))),
        }
    }

    for (n, step) in steps.iter().enumerate() {
        let Step::Transition(id) = step else { continue };
        let mut places: Vec<usize> = (0..steps.len()).filter(|p| *p != n).collect();
        places.sort_by_key(|p| (p.abs_diff(n), *p));
        let candidates = places.into_iter().filter_map(|p| {
            let mut moved = steps.clone();
            let step = moved.remove(n);
            moved.insert(p, step);
            legal(s, outcome, moved)
        });
        let mut result = Tried::Unknown("the rollout allows no other position".into());
        let mut plan = from.clone();
        let mut open = None;
        let mut new = 0;
        for candidate in candidates {
            // Results that exist already cost nothing. Only new runs are limited.
            if known(e, &candidate, sig).is_none() {
                if new == MOST_POSITIONS {
                    open.get_or_insert(format!(
                        "only the {MOST_POSITIONS} nearest positions were run"
                    ));
                    continue;
                }
                new += 1;
            }
            result = attempt(e, exec, s, sig, &candidate);
            match &result {
                Tried::Clean => {
                    plan = candidate;
                    break;
                }
                Tried::Diverges => {}
                Tried::Unknown(why) => {
                    open.get_or_insert(why.clone());
                }
            }
        }
        // One position without an answer leaves the question open, unless another one is clean.
        if let (Some(why), false) = (open, matches!(result, Tried::Clean)) {
            result = Tried::Unknown(why);
        }
        a.record(Change::Position(id.clone()), &plan, s, result);
    }

    if outcome == Outcome::Abort {
        match legal(s, Outcome::Complete, steps) {
            Some(plan) => {
                let tried = attempt(e, exec, s, sig, &plan);
                a.record(Change::Outcome, &plan, s, tried);
            }
            None => {
                let why = "v1 can't serve the last operations if the rollout completes";
                a.not_tested.push((Change::Outcome, why.into()));
            }
        }
    }
    a.labels = labels(e, exec, s, sig, from, &a.factors);
    a
}

impl Attribution {
    fn record(&mut self, change: Change, plan: &RunPlan, s: &Scenario, tried: Tried) {
        match tried {
            Tried::Clean => self.factors.push(Factor {
                change,
                schedule: text::print(plan.explored(s)),
                runs: REPEATS,
            }),
            Tried::Diverges => self.not_necessary.push(change),
            Tried::Unknown(why) => self.not_tested.push((change, why)),
        }
    }
}

fn legal(s: &Scenario, outcome: Outcome, steps: Vec<Step>) -> Option<RunPlan> {
    text::parse(&text::print(&steps), s, outcome).ok()?;
    Some(plan::schedule(s, outcome, steps))
}

/// What one run says about the operation and path of this identity. The identity itself may change: a
/// flipped reader has another one by definition.
fn shows(j: &Judged, sig: &Signature) -> Tried {
    let findings = match &j.judgement {
        Judgement::Inconclusive(why) => return Tried::Unknown(why.clone()),
        Judgement::Judged(findings) => findings,
    };
    let ran = j.trace.of(&sig.op).is_some();
    let mut result = match &j.trace.failed_migration {
        Some(id) if !ran && id.0 != sig.op.0 => {
            Tried::Unknown(format!("the migration '{}' failed first", id.0))
        }
        _ => Tried::Clean,
    };
    for f in findings
        .iter()
        .filter(|f| f.signature.op == sig.op && hides(&f.signature.path, &sig.path))
    {
        match f.class {
            Class::BehavioralDivergence | Class::InvariantViolation => return Tried::Diverges,
            Class::Inconclusive => result = Tried::Unknown("this place can't be judged".into()),
            Class::VersionDifference | Class::ExpectedDifference => {}
        }
    }
    result
}

/// Whether a finding at the first path says something about the second one.
fn hides(found: &str, wanted: &str) -> bool {
    match (JsonPath::parse(found), JsonPath::parse(wanted)) {
        (Ok(found), Ok(wanted)) => found.covers(&wanted),
        // With another status, or a crash, there is no body to look at.
        (Err(_), Ok(_)) => true,
        _ => found == wanted,
    }
}

/// What the runs so far say about a schedule. A clean result needs three runs made to confirm it.
fn known(e: &Experiment, plan: &RunPlan, sig: &Signature) -> Option<Tried> {
    let same = |j: &&Judged| j.trace.plan == *plan;
    if e.schedules
        .iter()
        .filter(same)
        .any(|j| matches!(shows(j, sig), Tried::Diverges))
    {
        return Some(Tried::Diverges);
    }
    let repeats: Vec<Tried> = e
        .reruns
        .iter()
        .filter(same)
        .map(|j| shows(j, sig))
        .collect();
    if repeats.iter().any(|t| matches!(t, Tried::Diverges)) {
        return Some(Tried::Diverges);
    }
    let enough = repeats.len() >= REPEATS;
    let unknown = repeats.into_iter().find(|t| matches!(t, Tried::Unknown(_)));
    unknown.or(enough.then_some(Tried::Clean))
}

fn attempt(
    e: &mut Experiment,
    exec: &mut dyn Execute,
    s: &Scenario,
    sig: &Signature,
    plan: &RunPlan,
) -> Tried {
    loop {
        if let Some(tried) = known(e, plan, sig) {
            return tried;
        }
        if !e.has_time() {
            return Tried::Unknown("the time limit was reached".into());
        }
        let done = e.reruns.iter().filter(|j| j.trace.plan == *plan).count();
        e.rerun(exec, s, plan, REPEATS - done);
    }
}

fn labels(
    e: &mut Experiment,
    exec: &mut dyn Execute,
    s: &Scenario,
    sig: &Signature,
    from: &RunPlan,
    factors: &[Factor],
) -> BTreeSet<Label> {
    let mut labels = BTreeSet::new();
    let expanded = plan::r1_expanded(s);
    if expanded
        .steps
        .iter()
        .any(|x| matches!(x, Step::Transition(_)))
    {
        while e.r1_expanded.len() < REPEATS
            && e.r1_expanded.iter().all(Trace::is_valid)
            && e.has_time()
        {
            e.r1_expanded.push(exec.execute(s, &expanded));
        }
    }
    let old_app = e.r1_expanded.len() == REPEATS && differ(&e.refs.r1, &e.r1_expanded, s, sig);
    if old_app || differ(&e.refs.r1, &e.refs.r2, s, sig) {
        labels.insert(Label::VersionIncompatibility);
    }
    let migrates = |f: &Factor| match &f.change {
        Change::Position(id) => s
            .transition(id)
            .is_some_and(|t| matches!(t.kind, TransitionKind::Migrate(_))),
        _ => false,
    };
    if factors.iter().any(migrates) || differ(&e.refs.r2, e.r2_migrated.as_slice(), s, sig) {
        labels.insert(Label::MigrationOrBackfill);
    }
    if factors.iter().any(|f| f.change == Change::Outcome) {
        labels.insert(Label::Rollback);
    }
    if factors
        .iter()
        .any(|f| matches!(f.change, Change::Version(..)))
    {
        let mut alone = |v: Version| {
            let on_v = |step: &Step| match step {
                Step::Op { op, .. } => Step::Op {
                    op: op.clone(),
                    version: v,
                },
                transition => transition.clone(),
            };
            let steps = from.explored(s).iter().map(on_v).collect();
            let plan = legal(s, from.kind.outcome(), steps);
            plan.is_some_and(|plan| matches!(attempt(e, exec, s, sig, &plan), Tried::Clean))
        };
        if alone(Version::V1) && alone(Version::V2) {
            labels.insert(Label::MixedVersionCoexistence);
        }
    }
    labels
}

/// Whether every run on the right differs from the left at this place, and neither side varies there.
fn differ(left: &[Trace], right: &[Trace], s: &Scenario, sig: &Signature) -> bool {
    let mut uses = Vec::new();
    let here =
        |d: &crate::compare::Difference| hides(&d.path.without_positions().to_string(), &sig.path);
    let varies = |runs: &[Trace], uses: &mut Vec<_>| {
        !runs.is_empty()
            && unstable(runs, s, uses)
                .get(&sig.op)
                .is_some_and(|all| all.iter().any(here))
    };
    let all_valid = left.iter().chain(right).all(Trace::is_valid);
    if !all_valid || right.is_empty() || varies(left, &mut uses) || varies(right, &mut uses) {
        return false;
    }
    let Some(left) = left.first() else {
        return false;
    };
    right.iter().all(|r| {
        let found = traces(left, r, s, &mut uses);
        found
            .get(&sig.op)
            .is_some_and(|d| d.differences.iter().any(here))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::explore::testing::{Fake, options};
    use crate::scenario::testing::example;
    use crate::trace::InvalidReason;
    use serde_json::{Value, json};

    type Answer = Result<Value, InvalidReason>;

    /// Runs one schedule against a made-up app and returns its single confirmed failure.
    fn run(
        schedule: &str,
        outcome: Outcome,
        app: impl FnMut(&RunPlan, usize, Version) -> Answer,
    ) -> Attribution {
        let s = example();
        let steps = text::parse(schedule, &s, outcome).unwrap();
        let plan = plan::schedule(&s, outcome, steps);
        let mut e = Experiment::run(&mut Fake(app), &s, [plan], &options(true));
        assert!(!e.groups.is_empty(), "{:?}", e.blocked);
        e.groups.remove(0).attribution.unwrap()
    }

    /// The version that served an operation, if it ran before position `n`.
    fn served(p: &RunPlan, n: usize, name: &str) -> Option<(usize, Version)> {
        p.steps[..n].iter().enumerate().find_map(|(at, x)| match x {
            Step::Op { op, version } if op.0 == name => Some((at, *version)),
            _ => None,
        })
    }

    fn done(p: &RunPlan, name: &str) -> Option<usize> {
        p.steps
            .iter()
            .position(|x| matches!(x, Step::Transition(id) if id.0 == name))
    }

    fn is(p: &RunPlan, n: usize, name: &str) -> bool {
        matches!(&p.steps[n], Step::Op { op, .. } if op.0 == name)
    }

    /// V2 reads an old value if V1 wrote after the backfill.
    fn stale(p: &RunPlan, n: usize, v: Version) -> bool {
        let late = served(p, n, "update-address").is_some_and(|(at, by)| {
            by == Version::V1 && done(p, "backfill").is_some_and(|b| b < at)
        });
        is(p, n, "read-address") && v == Version::V2 && late
    }

    const FAILS: &str = "!expand !start_v2 !backfill update-address@v1 read-address@v2 !stop_v1";

    #[test]
    fn both_the_writer_and_the_backfill_are_factors() {
        let a = run(FAILS, Outcome::Complete, |p, n, v| {
            Ok(json!({"stale": stale(p, n, v)}))
        });
        let changes: Vec<_> = a.factors.iter().map(|f| f.change.clone()).collect();
        assert!(
            changes.contains(&Change::Version(OpId("update-address".into()), Version::V2)),
            "{a:?}"
        );
        assert!(
            changes.contains(&Change::Position(TransitionId("backfill".into()))),
            "{a:?}"
        );
        assert!(
            a.not_necessary
                .contains(&Change::Position(TransitionId("stop_v1".into()))),
            "{a:?}"
        );
        assert!(a.labels.contains(&Label::MigrationOrBackfill));
        assert!(a.labels.contains(&Label::MixedVersionCoexistence));
        assert!(!a.labels.contains(&Label::VersionIncompatibility));
    }

    #[test]
    fn a_change_that_only_gives_another_identity_is_no_factor() {
        // Both versions read a wrong value, each its own one.
        let a = run(FAILS, Outcome::Complete, |p, n, v| {
            let wrong = matches!(p.kind, plan::PlanKind::Schedule(_)) && is(p, n, "read-address");
            Ok(json!({"x": if wrong { v.to_string() } else { "right".into() }}))
        });
        assert!(
            a.not_necessary
                .contains(&Change::Version(OpId("read-address".into()), Version::V1))
        );
        assert!(a.factors.is_empty() && a.labels.is_empty());
    }

    #[test]
    fn an_invalid_run_leaves_the_question_open() {
        let a = run(FAILS, Outcome::Complete, |p, n, v| {
            let flipped =
                served(p, p.steps.len(), "update-address").is_some_and(|(_, by)| by == Version::V2);
            if matches!(p.kind, plan::PlanKind::Schedule(_)) && flipped {
                return Err(InvalidReason::RequestTimeout {
                    op: OpId("update-address".into()),
                });
            }
            Ok(json!({"stale": stale(p, n, v)}))
        });
        let change = Change::Version(OpId("update-address".into()), Version::V2);
        assert!(a.not_tested.iter().any(|(c, _)| *c == change), "{a:?}");
        assert!(!a.not_necessary.contains(&change));
    }

    #[test]
    fn an_abort_that_alone_causes_it_is_a_rollback() {
        let steps = "!expand !start_v2 !backfill update-address@v2 read-address@v2 !stop_v1";
        let a = run(steps, Outcome::Abort, |p, n, v| {
            let lost = is(p, n, "final-read")
                && v == Version::V1
                && served(p, n, "update-address").is_some_and(|(_, by)| by == Version::V2);
            Ok(json!({ "lost": lost }))
        });
        assert!(
            a.factors.iter().any(|f| f.change == Change::Outcome),
            "{a:?}"
        );
        assert!(a.labels.contains(&Label::Rollback));
    }
}
