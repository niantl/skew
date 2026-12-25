//! Decides what the differences between a run and its references mean (section 13.6 of the plan).

use std::collections::BTreeMap;

use crate::plan::Step;
use crate::scenario::{OpId, PerVersion, Scenario, Version};
use crate::signature::{self, Origin, Signature};
use crate::trace::{Observation, OpOutcome, Trace};

use super::diff::{OpDiff, Use, traces};
use super::path::JsonPath;
use super::rules::{Kind, Relation, timestamp};
use super::{Class, DiffKind, Difference, Finding, RefPattern};

/// The repeated runs of each version alone.
#[derive(Debug, Clone, Default)]
pub struct References {
    pub r1: Vec<Trace>,
    pub r2: Vec<Trace>,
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

/// `uses` counts how often each rule was applied, over all calls.
pub fn judge(m: &Trace, refs: &References, s: &Scenario, uses: &mut Vec<Use>) -> Judgement {
    let refs_named = refs.r1.iter().map(|t| ("reference R1", t));
    let refs_named = refs_named.chain(refs.r2.iter().map(|t| ("reference R2", t)));
    for (name, trace) in refs_named.chain([("run", m)]) {
        if let crate::trace::RunStatus::Invalid(reason) = &trace.status {
            return Judgement::Inconclusive(format!("the {name} is invalid: {reason}"));
        }
    }
    let (Some(r1), Some(r2)) = (refs.r1.first(), refs.r2.first()) else {
        return Judgement::Inconclusive("a reference is missing".into());
    };
    let seen = PerVersion {
        v1: traces(r1, m, s, uses),
        v2: traces(r2, m, s, uses),
    };
    let between = traces(r1, r2, s, uses);
    let unstable = PerVersion {
        v1: unstable(&refs.r1, s, uses),
        v2: unstable(&refs.r2, s, uses),
    };
    if let Some(op) = prefix_mismatch(m, &seen.v1, &unstable.v1) {
        return Judgement::Inconclusive(format!(
            "'{}' ran before the first transition but differs from R1",
            op.0
        ));
    }
    let mut findings: Vec<Finding> = Vec::new();
    let mut diverged = false;
    for o in &m.observations {
        let Some(op) = s.operation(&o.op) else {
            continue;
        };
        let of = |v: Version| {
            let known = seen.get(v).get(&o.op)?;
            Some(Side {
                seen: known,
                unstable: unstable
                    .get(v)
                    .get(&o.op)
                    .map(Vec::as_slice)
                    .unwrap_or_default(),
            })
        };
        let both = op.supports(Version::V1) && op.supports(Version::V2);
        let (Some(serving), other) = (of(o.version), of(o.version.other()).filter(|_| both)) else {
            return Judgement::Inconclusive(format!("no reference executed '{}'", o.op.0));
        };
        if both && other.is_none() {
            return Judgement::Inconclusive(format!("a reference did not execute '{}'", o.op.0));
        }
        let case = Case {
            s,
            seen: o,
            serving,
            other,
            between: between
                .get(&o.op)
                .map(|d| d.differences.as_slice())
                .unwrap_or_default(),
        };
        let new = case.findings();
        let diverges = new.iter().any(|f| f.class == Class::BehavioralDivergence);
        findings.extend(new.into_iter().map(|f| Finding {
            downstream: diverged,
            ..f
        }));
        diverged |= diverges;
    }
    Judgement::Judged(findings)
}

type Diffs = BTreeMap<OpId, OpDiff>;
type Unstable = BTreeMap<OpId, Vec<Difference>>;

/// Where repeated runs of one reference disagree, although the rules were applied.
pub fn unstable(runs: &[Trace], s: &Scenario, uses: &mut Vec<Use>) -> Unstable {
    let mut all = Unstable::new();
    for again in runs.iter().skip(1) {
        for (op, d) in traces(&runs[0], again, s, uses) {
            all.entry(op).or_default().extend(d.differences);
        }
    }
    all
}

/// The first operation before any transition that doesn't behave as in R1.
fn prefix_mismatch(m: &Trace, from_r1: &Diffs, unstable: &Unstable) -> Option<OpId> {
    let before = m
        .plan
        .steps
        .iter()
        .take_while(|s| matches!(s, Step::Op { .. }))
        .count();
    if before == m.plan.steps.len() {
        return None;
    }
    first_mismatch(m.observations.iter().take(before), from_r1, unstable)
}

/// The first of these operations that differs in a place where R1 itself is stable.
pub fn first_mismatch<'a>(
    observations: impl IntoIterator<Item = &'a Observation>,
    from_r1: &BTreeMap<OpId, OpDiff>,
    unstable: &BTreeMap<OpId, Vec<Difference>>,
) -> Option<OpId> {
    let differs = |o: &&Observation| {
        let known = unstable.get(&o.op).map(Vec::as_slice).unwrap_or_default();
        let new = |d: &Difference| !touched(known, &d.path);
        from_r1
            .get(&o.op)
            .is_some_and(|d| d.differences.iter().any(new))
    };
    observations.into_iter().find(differs).map(|o| o.op.clone())
}

fn touched(all: &[Difference], path: &JsonPath) -> bool {
    all.iter().any(|d| d.path.covers(path))
}

/// What one reference says about an operation.
struct Side<'a> {
    seen: &'a OpDiff,
    unstable: &'a [Difference],
}

/// One operation of a run, with everything needed to judge it.
struct Case<'a> {
    s: &'a Scenario,
    seen: &'a Observation,
    serving: Side<'a>,
    /// Missing if only the serving version supports the operation.
    other: Option<Side<'a>>,
    between: &'a [Difference],
}

impl Case<'_> {
    fn findings(&self) -> Vec<Finding> {
        // If even the status varies, nothing about the operation is known.
        if let Some(d) = self
            .serving
            .unstable
            .iter()
            .find(|d| d.path == JsonPath::Status)
        {
            return vec![self.unstable(d)];
        }
        let from_serving = &self.serving.seen.differences;
        let from_other = self
            .other
            .as_ref()
            .map(|o| o.seen.differences.as_slice())
            .unwrap_or_default();
        let mut paths: Vec<&Difference> = Vec::new();
        for d in from_serving.iter().chain(from_other) {
            if !paths.iter().any(|p| p.path == d.path) {
                paths.push(d);
            }
        }
        let all: Vec<JsonPath> = paths.iter().map(|d| d.path.clone()).collect();
        // The same place seen from both references: keep only the outermost path.
        paths.retain(|d| !all.iter().any(|p| d.path.is_inside(p)));

        let mut findings = Vec::new();
        for d in &paths {
            findings.extend(self.decide(d));
        }
        // An unstable value may happen to be equal this time. That says nothing.
        for d in self.serving.unstable {
            if !findings
                .iter()
                .any(|(p, _): &(JsonPath, Finding)| p.covers(&d.path))
            {
                findings.push((d.path.clone(), self.unstable(d)));
            }
        }
        let lists = self.serving.seen.ambiguous.iter();
        for path in lists.chain(self.other.iter().flat_map(|o| &o.seen.ambiguous)) {
            if !findings.iter().any(|(p, _)| p == path) {
                let d = Difference {
                    path: path.clone(),
                    kind: DiffKind::Identity,
                    left: None,
                    right: None,
                    note: None,
                };
                let why = "several elements of this list could belong to each other";
                findings.push((
                    path.clone(),
                    self.finding(
                        &d,
                        Class::Inconclusive,
                        RefPattern::RefsAgree,
                        Some(why.into()),
                    ),
                ));
            }
        }
        findings.into_iter().map(|(_, f)| f).collect()
    }

    /// Section 13.6 of the plan for one path.
    fn decide(&self, d: &Difference) -> Option<(JsonPath, Finding)> {
        let from_serving = touched(&self.serving.seen.differences, &d.path);
        let (class, pattern) = if touched(self.serving.unstable, &d.path) {
            return Some((d.path.clone(), self.unstable(d)));
        } else if let Some(other) = &self.other {
            let from_other = touched(&other.seen.differences, &d.path);
            if let Some(u) = other.unstable.iter().find(|u| u.path.covers(&d.path)) {
                // As the serving version does it. The other one decides nothing here.
                return from_serving.then(|| (d.path.clone(), self.unstable(u)));
            }
            if !touched(self.between, &d.path) {
                (Class::BehavioralDivergence, RefPattern::RefsAgree)
            } else if let Some(relation) = self.expected(&d.path) {
                let (from_v1, from_v2) = match self.seen.version {
                    Version::V1 => (from_serving, from_other),
                    Version::V2 => (from_other, from_serving),
                };
                let broken = match relation {
                    Relation::ServingReference => from_serving,
                    Relation::V1 => from_v1,
                    Relation::V2 => from_v2,
                };
                match broken {
                    false => (Class::ExpectedDifference, RefPattern::MatchesOther),
                    true => (Class::BehavioralDivergence, RefPattern::BrokeExpected),
                }
            } else if !from_serving {
                (Class::VersionDifference, RefPattern::MatchesOther)
            } else if !from_other {
                (Class::BehavioralDivergence, RefPattern::MatchesOther)
            } else {
                (Class::BehavioralDivergence, RefPattern::MatchesNeither)
            }
        } else {
            (Class::BehavioralDivergence, RefPattern::SingleReference)
        };
        let not_run = matches!(self.seen.outcome, OpOutcome::NotExecuted { .. })
            && d.kind == DiffKind::Missing;
        let why = "not executed, because an earlier operation didn't return a value it needs";
        let note = d.note.clone().or_else(|| not_run.then(|| why.into()));
        Some((d.path.clone(), self.finding(d, class, pattern, note)))
    }

    fn expected(&self, path: &JsonPath) -> Option<Relation> {
        self.s.rules.iter().find_map(|rule| match rule.kind {
            Kind::Expected(relation) if rule.is_for(&self.seen.op) && rule.path.contains(path) => {
                Some(relation)
            }
            _ => None,
        })
    }

    fn unstable(&self, d: &Difference) -> Finding {
        let mut note = "identical reference runs disagree here".to_string();
        if let Some(rule) = suggestion(d) {
            note += &format!("; if the API allows that, declare the rule: {rule}");
        }
        self.finding(d, Class::Inconclusive, RefPattern::RefsAgree, Some(note))
    }

    fn finding(
        &self,
        d: &Difference,
        class: Class,
        pattern: RefPattern,
        note: Option<String>,
    ) -> Finding {
        let origin = signature::origin(self.s, d.right.as_ref());
        let repeated = "several operations send the value that came back; use different ones to see its origin";
        Finding {
            class,
            signature: Signature {
                op: self.seen.op.clone(),
                path: d.path.without_positions().to_string(),
                kind: d.kind,
                pattern,
                version: self.seen.version,
                origin: match &origin {
                    Origin::One(op) => Some(op.clone()),
                    _ => None,
                },
            },
            downstream: false,
            expected: d.left.clone(),
            actual: d.right.clone(),
            note: note.or_else(|| (origin == Origin::Repeated).then(|| repeated.into())),
        }
    }
}

/// A rule that would accept two values that differ between identical runs. Only ever shown, never applied.
fn suggestion(d: &Difference) -> Option<&'static str> {
    let (left, right) = (d.left.as_ref()?, d.right.as_ref()?);
    if d.kind == DiffKind::Order {
        return Some("unordered: {key: <path>}");
    }
    if timestamp(left, None).is_ok() && timestamp(right, None).is_ok() {
        return Some("timestamp: {not_before: run_start}");
    }
    let generated = |v: &serde_json::Value| {
        v.is_number() || v.as_str().is_some_and(|t| t.len() >= 8 && !t.contains(' '))
    };
    (d.kind == DiffKind::Value && generated(left) && generated(right))
        .then_some("identity: <namespace>")
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Judges without counting rules.
    fn judge(m: &Trace, refs: &References, s: &Scenario) -> Judgement {
        super::judge(m, refs, s, &mut Vec::new())
    }

    use crate::plan::{self, RunPlan};
    use crate::scenario::Outcome;
    use crate::scenario::testing::example;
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
        let s = example();
        References {
            r1: vec![trace(plan::r1(&s), r1); 3],
            r2: vec![trace(plan::r2(&s), r2); 3],
        }
    }

    fn mixed(read: Value) -> Trace {
        let s = example();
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
        classes(&judge(&mixed(read), &refs(r1, r2), &example()))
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
        let mut s = example();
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
        let s = example();
        let mut refs = refs(json!({"x": 1, "y": 1}), json!({"x": 1, "y": 1}));
        refs.r1[2] = trace(plan::r1(&s), json!({"x": 2, "y": 1}));
        let found = classes(&judge(&mixed(json!({"x": 3, "y": 2})), &refs, &s));
        assert_eq!(found[0].0, Class::Inconclusive);
        assert_eq!(found[1].0, Class::BehavioralDivergence);
        // Equal by chance is not a pass either, if V2 served it and V2's own reference varies.
        refs.r2[2] = trace(plan::r2(&s), json!({"x": 2, "y": 1}));
        let lucky = judge(&mixed(json!({"x": 1, "y": 1})), &refs, &s);
        assert_eq!(classes(&lucky)[0].0, Class::Inconclusive);
        assert!(
            lucky.findings()[0]
                .note
                .as_ref()
                .unwrap()
                .contains("identity: <namespace>")
        );
    }

    #[test]
    fn an_unstable_r2_matters_only_where_r2_is_needed() {
        let s = example();
        let mut refs = refs(json!({"x": 1}), json!({"x": 1}));
        refs.r2[1] = trace(plan::r2(&s), json!({"x": 2}));
        let steps = "update-address@v1 !expand read-address@v1 !start_v2 !backfill !stop_v1";
        let steps = text::parse(steps, &s, Outcome::Complete).unwrap();
        let v1_reads =
            |read: Value| trace(plan::schedule(&s, Outcome::Complete, steps.clone()), read);
        // V1 served the read just as V1 does alone, whatever V2 would have said.
        assert!(judge(&v1_reads(json!({"x": 1})), &refs, &s).is_clean());
        assert_eq!(
            classes(&judge(&v1_reads(json!({"x": 5})), &refs, &s))[0].0,
            Class::Inconclusive
        );
        // V2 served it, so its own reference must be stable.
        assert_eq!(
            classes(&judge(&mixed(json!({"x": 1})), &refs, &s))[0].0,
            Class::Inconclusive
        );
    }

    #[test]
    fn a_varying_status_makes_the_operation_inconclusive() {
        let s = example();
        let mut refs = refs(json!({"x": 1}), json!({"x": 1}));
        refs.r2[1].observations[2].outcome = OpOutcome::Response {
            status: 503,
            body: Body::Empty,
        };
        let found = classes(&judge(&mixed(json!({"x": 2})), &refs, &s));
        assert_eq!(
            found.iter().map(|f| f.0).collect::<Vec<_>>(),
            [Class::Inconclusive]
        );
    }

    /// Every combination of references, result, serving version, rule and stability.
    #[test]
    fn the_whole_decision_table() {
        let raw = |relation: &str| json!([{"op": "read-address", "path": "$.x", "expected": relation, "reason": "test"}]);
        for refs_equal in [true, false] {
            for seen in ["r1", "r2", "neither"] {
                for serving in [Version::V1, Version::V2] {
                    for rule in [
                        None,
                        Some("equals_serving_reference"),
                        Some("equals_v1"),
                        Some("equals_v2"),
                    ] {
                        for stable in [true, false] {
                            let mut s = example();
                            if let Some(relation) = rule {
                                let raw: Vec<crate::scenario::Rule> =
                                    serde_json::from_value(raw(relation)).unwrap();
                                s.rules = crate::compare::rules::parse(&raw, |_| true).unwrap();
                            }
                            let (one, two) = (
                                json!({"x": 1}),
                                json!({"x": if refs_equal { 1 } else { 2 }}),
                            );
                            let value = match seen {
                                "r1" => one.clone(),
                                "r2" => two.clone(),
                                _ => json!({"x": 3}),
                            };
                            let mut refs = refs(one, two);
                            if !stable {
                                let runs = if serving == Version::V1 {
                                    &mut refs.r1
                                } else {
                                    &mut refs.r2
                                };
                                runs[1].observations[2].outcome = OpOutcome::Response {
                                    status: 200,
                                    body: Body::Json(json!({"x": 9})),
                                };
                            }
                            let steps = format!(
                                "!expand !start_v2 !backfill update-address@v1 read-address@{serving} !stop_v1"
                            );
                            let steps = text::parse(&steps, &s, Outcome::Complete).unwrap();
                            let run = trace(plan::schedule(&s, Outcome::Complete, steps), value);
                            let found = classes(&judge(&run, &refs, &s));

                            let is_v1 = seen == "r1" || (refs_equal && seen == "r2");
                            let is_v2 = seen == "r2" || (refs_equal && seen == "r1");
                            let is_serving = if serving == Version::V1 { is_v1 } else { is_v2 };
                            use {Class::*, RefPattern::*};
                            let expected = if !stable {
                                vec![Inconclusive]
                            } else if refs_equal {
                                if is_v1 {
                                    vec![]
                                } else {
                                    vec![BehavioralDivergence]
                                }
                            } else if let Some(relation) = rule {
                                let holds = match relation {
                                    "equals_v1" => is_v1,
                                    "equals_v2" => is_v2,
                                    _ => is_serving,
                                };
                                vec![if holds {
                                    ExpectedDifference
                                } else {
                                    BehavioralDivergence
                                }]
                            } else if is_serving {
                                vec![VersionDifference]
                            } else {
                                vec![BehavioralDivergence]
                            };
                            let case = format!(
                                "{refs_equal} {seen} {serving} {rule:?} {stable}: {found:?}"
                            );
                            assert_eq!(
                                found.iter().map(|f| f.0).collect::<Vec<_>>(),
                                expected,
                                "{case}"
                            );
                            if stable
                                && !refs_equal
                                && rule.is_some()
                                && expected == [BehavioralDivergence]
                            {
                                assert_eq!(found[0].1, BrokeExpected, "{case}");
                            }
                            if stable && !refs_equal && rule.is_none() && seen == "neither" {
                                assert_eq!(found[0].1, MatchesNeither, "{case}");
                            }
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn identity_of_a_finding_ignores_values_and_positions() {
        let list = |n: usize, v: &str| {
            let mut items = vec![json!({"v": "same"}); 3];
            items[n] = json!({ "v": v });
            judge(
                &mixed(json!(items)),
                &refs(
                    json!(vec![json!({"v": "same"}); 3]),
                    json!(vec![json!({"v": "same"}); 3]),
                ),
                &example(),
            )
            .findings()[0]
                .signature
                .clone()
        };
        assert_eq!(list(0, "a"), list(2, "b"));
        assert_eq!(list(0, "a").path, "$[*].v");
        assert_eq!(
            list(0, "11 Setup Street").origin,
            Some(OpId("create-customer".into()))
        );
        assert_ne!(list(0, "11 Setup Street"), list(0, "a"));
    }

    #[test]
    fn nothing_is_concluded_from_an_invalid_run_or_reference() {
        let bad = RunStatus::Invalid(InvalidReason::Harness("x".into()));
        let s = example();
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
        let judgement = judge(&run, &refs(json!(1), json!(1)), &example());
        assert!(
            matches!(&judgement, Judgement::Inconclusive(why) if why.contains("create-customer")),
            "{judgement:?}"
        );
    }

    #[test]
    fn later_divergences_are_downstream() {
        let mut run = mixed(json!(2));
        run.observations.last_mut().unwrap().outcome = OpOutcome::AppCrashed { exit_code: 1 };
        let judgement = judge(&run, &refs(json!(1), json!(1)), &example());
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
        let judgement = judge(&run, &refs(json!({"a": 1}), json!({"b": 1})), &example());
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
