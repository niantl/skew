//! Decides what the differences between a run and its references mean (section 13.6 of the plan).

use crate::plan::Step;
use crate::scenario::{OpId, Scenario, Version};
use crate::signature::Signature;
use crate::trace::{Observation, OpOutcome, Trace};

use super::diff::diff;
use super::path::JsonPath;
use super::{Class, DiffKind, Difference, Finding, RefPattern};

/// The repeated runs of each version alone.
#[derive(Debug, Clone, Default)]
pub struct References {
    pub r1: Vec<Trace>,
    pub r2: Vec<Trace>,
}

impl References {
    fn of(&self, version: Version) -> &[Trace] {
        match version {
            Version::V1 => &self.r1,
            Version::V2 => &self.r2,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum Judgement {
    /// Nothing can be concluded from this run, not even that it is clean.
    Inconclusive(String),
    Judged(Vec<Finding>),
}

impl Judgement {
    pub fn findings(&self) -> &[Finding] {
        match self {
            Judgement::Judged(findings) => findings,
            Judgement::Inconclusive(_) => &[],
        }
    }

    pub fn is_clean(&self) -> bool {
        matches!(self, Judgement::Judged(f) if f.is_empty())
    }
}

pub fn judge(m: &Trace, refs: &References, s: &Scenario) -> Judgement {
    for (name, trace) in [("run", m)]
        .into_iter()
        .chain(refs.r1.iter().map(|t| ("reference R1", t)))
        .chain(refs.r2.iter().map(|t| ("reference R2", t)))
    {
        if let crate::trace::RunStatus::Invalid(reason) = &trace.status {
            return Judgement::Inconclusive(format!("the {name} is invalid: {reason}"));
        }
    }
    if refs.r1.is_empty() || refs.r2.is_empty() {
        return Judgement::Inconclusive("a reference is missing".into());
    }
    if let Some(op) = prefix_mismatch(m, refs) {
        return Judgement::Inconclusive(format!(
            "'{}' ran before the first transition but differs from R1",
            op.0
        ));
    }
    let mut findings: Vec<Finding> = Vec::new();
    let mut diverged = false;
    for seen in &m.observations {
        let Some(op) = s.operation(&seen.op) else {
            continue;
        };
        let single = !op.supports(Version::V1) || !op.supports(Version::V2);
        let new = match observation(seen, refs, single) {
            Ok(new) => new,
            Err(why) => return Judgement::Inconclusive(why),
        };
        let diverges = new.iter().any(|f| f.class == Class::BehavioralDivergence);
        findings.extend(new.into_iter().map(|f| Finding {
            downstream: diverged,
            ..f
        }));
        diverged |= diverges;
    }
    Judgement::Judged(findings)
}

/// The first operation before any transition that doesn't behave as in R1.
fn prefix_mismatch(m: &Trace, refs: &References) -> Option<OpId> {
    let before = m
        .plan
        .steps
        .iter()
        .take_while(|s| matches!(s, Step::Op { .. }))
        .count();
    if before == m.plan.steps.len() {
        return None;
    }
    let differs = |o: &&Observation| {
        let expected = refs
            .r1
            .iter()
            .filter_map(|r| r.of(&o.op))
            .map(|r| &r.outcome);
        // A path that R1 itself doesn't repeat says nothing about the prefix.
        let mut expected = expected.peekable();
        expected.peek().is_none() || expected.all(|e| !diff(e, &o.outcome).is_empty())
    };
    m.observations
        .iter()
        .take(before)
        .find(differs)
        .map(|o| o.op.clone())
}

fn observation(
    seen: &Observation,
    refs: &References,
    single: bool,
) -> Result<Vec<Finding>, String> {
    let outcomes = |v: Version| -> Vec<&OpOutcome> {
        refs.of(v)
            .iter()
            .filter_map(|t| t.of(&seen.op))
            .map(|o| &o.outcome)
            .collect()
    };
    let serving = outcomes(seen.version);
    let other = if single {
        Vec::new()
    } else {
        outcomes(other(seen.version))
    };
    if serving.is_empty() || (!single && other.is_empty()) {
        return Err(format!("no reference executed '{}'", seen.op.0));
    }
    let unstable: Vec<JsonPath> = [&serving, &other]
        .into_iter()
        .flat_map(|all| all.iter().skip(1).flat_map(|o| diff(all[0], o)))
        .map(|d| d.path)
        .collect();

    let from_serving = diff(serving[0], &seen.outcome);
    let from_other = other
        .first()
        .map(|o| diff(o, &seen.outcome))
        .unwrap_or_default();
    let between = other
        .first()
        .map(|o| diff(serving[0], o))
        .unwrap_or_default();
    let touched = |all: &[Difference], path: &JsonPath| all.iter().any(|d| d.path.covers(path));

    let mut findings = Vec::new();
    let mut paths: Vec<&Difference> = Vec::new();
    for d in from_serving.iter().chain(&from_other) {
        if !paths.iter().any(|p| p.path == d.path) {
            paths.push(d);
        }
    }
    let all: Vec<JsonPath> = paths.iter().map(|d| d.path.clone()).collect();
    // The same place seen from both references: keep only the outermost path.
    paths.retain(|d| !all.iter().any(|p| d.path.is_inside(p)));
    for d in paths {
        let (class, pattern) = if unstable.iter().any(|p| p.covers(&d.path)) {
            (Class::Inconclusive, RefPattern::RefsAgree)
        } else if single {
            (Class::BehavioralDivergence, RefPattern::SingleReference)
        } else if !touched(&between, &d.path) {
            (Class::BehavioralDivergence, RefPattern::RefsAgree)
        } else if !touched(&from_serving, &d.path) {
            (Class::VersionDifference, RefPattern::MatchesOther)
        } else if !touched(&from_other, &d.path) {
            (Class::BehavioralDivergence, RefPattern::MatchesOther)
        } else {
            (Class::BehavioralDivergence, RefPattern::MatchesNeither)
        };
        findings.push(finding(seen, d, class, pattern));
    }
    Ok(findings)
}

fn finding(seen: &Observation, d: &Difference, class: Class, pattern: RefPattern) -> Finding {
    let note = match class {
        Class::Inconclusive => Some("identical reference runs disagree here".into()),
        _ if matches!(seen.outcome, OpOutcome::NotExecuted { .. })
            && d.kind == DiffKind::Missing =>
        {
            Some("not executed, because an earlier operation didn't return a value it needs".into())
        }
        _ => None,
    };
    Finding {
        class,
        signature: Signature {
            op: seen.op.clone(),
            path: d.path.without_positions().to_string(),
            kind: d.kind,
            pattern,
            version: seen.version,
        },
        downstream: false,
        expected: d.left.clone(),
        actual: d.right.clone(),
        note,
    }
}

fn other(v: Version) -> Version {
    match v {
        Version::V1 => Version::V2,
        Version::V2 => Version::V1,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::plan::{self, RunPlan};
    use crate::scenario::Outcome;
    use crate::scenario::testing::address;
    use crate::schedule::text;
    use crate::trace::{Body, InvalidReason, RunStatus};
    use serde_json::{Value, json};

    const READ: &str = "read-address";

    /// Every operation answers with this, except `read-address`.
    fn trace(plan: RunPlan, read: Value) -> Trace {
        let mut trace = Trace::new(&plan);
        for step in &plan.steps {
            let Step::Op { op, version } = step else {
                continue;
            };
            let body = if op.0 == READ {
                read.clone()
            } else {
                json!({"ok": true})
            };
            trace.observations.push(Observation {
                op: op.clone(),
                version: *version,
                request: None,
                outcome: OpOutcome::Response {
                    status: 200,
                    body: Body::Json(body),
                },
                sent_at_ms: 0,
                elapsed_ms: 1,
            });
        }
        trace
    }

    fn refs(r1: Value, r2: Value) -> References {
        let s = address();
        References {
            r1: vec![trace(plan::r1(&s), r1); 3],
            r2: vec![trace(plan::r2(&s), r2); 3],
        }
    }

    fn mixed(read: Value) -> Trace {
        let s = address();
        let steps = "!expand !start_v2 !backfill update-address@v1 read-address@v2 !stop_v1";
        let steps = text::parse(steps, &s, Outcome::Complete).unwrap();
        trace(plan::schedule(&s, Outcome::Complete, steps), read)
    }

    fn classes(j: &Judgement) -> Vec<(Class, RefPattern)> {
        assert!(matches!(j, Judgement::Judged(_)), "{j:?}");
        j.findings()
            .iter()
            .map(|f| (f.class, f.signature.pattern))
            .collect()
    }

    fn judged(read: Value, r1: Value, r2: Value) -> Vec<(Class, RefPattern)> {
        classes(&judge(&mixed(read), &refs(r1, r2), &address()))
    }

    #[test]
    fn every_branch_of_the_decision() {
        let (a, b, c) = (json!({"x": "a"}), json!({"x": "b"}), json!({"x": "c"}));
        let v = |x: &Value| x.clone();
        assert_eq!(judged(v(&a), v(&a), v(&a)), []);
        assert_eq!(
            judged(v(&b), v(&a), v(&a)),
            [(Class::BehavioralDivergence, RefPattern::RefsAgree)]
        );
        // V2 served the read, so b is what its own reference says.
        assert_eq!(
            judged(v(&b), v(&a), v(&b)),
            [(Class::VersionDifference, RefPattern::MatchesOther)]
        );
        assert_eq!(
            judged(v(&a), v(&a), v(&b)),
            [(Class::BehavioralDivergence, RefPattern::MatchesOther)]
        );
        assert_eq!(
            judged(v(&c), v(&a), v(&b)),
            [(Class::BehavioralDivergence, RefPattern::MatchesNeither)]
        );
    }

    #[test]
    fn a_path_is_judged_apart_from_a_version_difference_next_to_it() {
        let found = judged(
            json!({"x": "bad", "new": 1}),
            json!({"x": "a"}),
            json!({"x": "a", "new": 1}),
        );
        assert_eq!(
            found,
            [
                (Class::BehavioralDivergence, RefPattern::RefsAgree),
                (Class::VersionDifference, RefPattern::MatchesOther)
            ]
        );
    }

    #[test]
    fn an_operation_of_one_version_has_one_reference() {
        let mut s = address();
        s.operations[1].only = Some(vec![Version::V2]);
        let run = |r2: Value| {
            let refs = References {
                r1: vec![trace(plan::r1(&s), json!(0)); 3],
                r2: vec![trace(plan::r2(&s), r2); 3],
            };
            classes(&judge(&mixed(json!(1)), &refs, &s))
        };
        assert_eq!(run(json!(1)), []);
        assert_eq!(
            run(json!(2)),
            [(Class::BehavioralDivergence, RefPattern::SingleReference)]
        );
    }

    #[test]
    fn a_path_that_references_do_not_repeat_is_inconclusive() {
        let s = address();
        let mut refs = refs(json!({"x": 1, "y": 1}), json!({"x": 1, "y": 1}));
        refs.r1[2] = trace(plan::r1(&s), json!({"x": 2, "y": 1}));
        let found = classes(&judge(&mixed(json!({"x": 3, "y": 2})), &refs, &s));
        assert_eq!(found[0].0, Class::Inconclusive);
        assert_eq!(found[1].0, Class::BehavioralDivergence);
    }

    #[test]
    fn nothing_is_concluded_from_an_invalid_run_or_reference() {
        let bad = RunStatus::Invalid(InvalidReason::Harness("x".into()));
        let s = address();
        let mut run = mixed(json!(1));
        run.status = bad.clone();
        assert!(matches!(
            judge(&run, &refs(json!(1), json!(1)), &s),
            Judgement::Inconclusive(_)
        ));
        let mut refs = refs(json!(1), json!(1));
        refs.r2[1].status = bad;
        let judgement = judge(&mixed(json!(1)), &refs, &s);
        assert!(matches!(judgement, Judgement::Inconclusive(_)) && !judgement.is_clean());
        assert!(!judge(&mixed(json!(1)), &References::default(), &s).is_clean());
    }

    #[test]
    fn a_difference_before_the_first_transition_is_not_a_finding() {
        let mut run = mixed(json!(1));
        run.observations[0].outcome = OpOutcome::AppCrashed { exit_code: 1 };
        let judgement = judge(&run, &refs(json!(1), json!(1)), &address());
        assert!(
            matches!(&judgement, Judgement::Inconclusive(why) if why.contains("create-customer")),
            "{judgement:?}"
        );
    }

    #[test]
    fn later_divergences_are_downstream() {
        let mut run = mixed(json!(2));
        run.observations.last_mut().unwrap().outcome = OpOutcome::AppCrashed { exit_code: 1 };
        let judgement = judge(&run, &refs(json!(1), json!(1)), &address());
        let marks: Vec<_> = judgement
            .findings()
            .iter()
            .map(|f| (f.signature.op.0.as_str(), f.downstream))
            .collect();
        assert_eq!(marks, [(READ, false), ("final-read", true)]);
    }

    #[test]
    fn an_error_status_is_judged_as_a_whole() {
        let mut run = mixed(json!(1));
        run.observations[2].outcome = OpOutcome::Response {
            status: 500,
            body: Body::Text("oops".into()),
        };
        let judgement = judge(&run, &refs(json!({"a": 1}), json!({"b": 1})), &address());
        let f = &judgement.findings()[0];
        assert_eq!(
            f.signature.to_string(),
            "read-address@v2 status status refs_agree"
        );
        assert_eq!(
            (f.expected.clone(), f.actual.clone()),
            (Some(json!(200)), Some(json!(500)))
        );
    }
}
