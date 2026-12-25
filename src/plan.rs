//! Run plans: everything Skew executes, references included, is one of these (section 12.1 of the plan).

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};

use crate::scenario::{
    OpId, Operation, Outcome, Scenario, Transition, TransitionId, TransitionKind, Version,
};

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Step {
    Op { op: OpId, version: Version },
    Transition(TransitionId),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PlanKind {
    R1,
    R2,
    R2Migrated,
    R1Expanded,
    NoTransition,
    Schedule(Outcome),
}

impl PlanKind {
    /// References always complete the rollout.
    pub fn outcome(self) -> Outcome {
        match self {
            PlanKind::Schedule(outcome) => outcome,
            _ => Outcome::Complete,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RunPlan {
    pub kind: PlanKind,
    /// The version whose empty schema the database starts with.
    pub schema: Version,
    pub initial: Version,
    pub steps: Vec<Step>,
}

pub fn op(op: &Operation, version: Version) -> Step {
    Step::Op {
        op: op.id.clone(),
        version,
    }
}

fn on(version: Version, ops: &[Operation]) -> impl Iterator<Item = Step> {
    ops.iter()
        .filter(move |o| o.supports(version))
        .map(move |o| op(o, version))
}

fn one_version(s: &Scenario, kind: PlanKind, version: Version) -> RunPlan {
    let steps = on(version, &s.setup)
        .chain(on(version, &s.operations))
        .chain(on(version, &s.probes))
        .collect();
    RunPlan {
        kind,
        schema: version,
        initial: version,
        steps,
    }
}

/// Everything on V1 with V1's schema.
pub fn r1(s: &Scenario) -> RunPlan {
    one_version(s, PlanKind::R1, Version::V1)
}

/// Everything on V2 with V2's own schema. It never sees a migration.
pub fn r2(s: &Scenario) -> RunPlan {
    one_version(s, PlanKind::R2, Version::V2)
}

/// The path of a schedule without its transitions. It must behave like R1.
pub fn no_transition(s: &Scenario) -> RunPlan {
    one_version(s, PlanKind::NoTransition, Version::V1)
}

/// The whole rollout happens between setup and the first explored operation.
pub fn r2_migrated(s: &Scenario) -> RunPlan {
    let transitions = s.rollout.transitions.iter();
    let steps = on(Version::V1, &s.setup)
        .chain(in_order(transitions.collect()).map(|t| Step::Transition(t.id.clone())))
        .chain(on(Version::V2, &s.operations))
        .chain(on(Version::V2, &s.probes))
        .collect();
    RunPlan {
        kind: PlanKind::R2Migrated,
        schema: Version::V1,
        initial: Version::V1,
        steps,
    }
}

/// V1 on the new schema: only migrations that can run while V1 is still there.
pub fn r1_expanded(s: &Scenario) -> RunPlan {
    let mut late: BTreeSet<&TransitionId> = BTreeSet::new();
    let ordered: Vec<&Transition> = in_order(s.rollout.transitions.iter().collect()).collect();
    for t in &ordered {
        if t.kind == TransitionKind::Stop(Version::V1) || t.after.iter().any(|a| late.contains(a)) {
            late.insert(&t.id);
        }
    }
    let migrations = ordered
        .iter()
        .filter(|t| matches!(t.kind, TransitionKind::Migrate(_)) && !late.contains(&t.id))
        .map(|t| Step::Transition(t.id.clone()));
    let steps = on(Version::V1, &s.setup)
        .chain(migrations)
        .chain(on(Version::V1, &s.operations))
        .chain(on(Version::V1, &s.probes))
        .collect();
    RunPlan {
        kind: PlanKind::R1Expanded,
        schema: Version::V1,
        initial: Version::V1,
        steps,
    }
}

/// Adds the pinned setup and probes to an explored path. The version that remains serves the probes.
pub fn schedule(s: &Scenario, outcome: Outcome, explored: Vec<Step>) -> RunPlan {
    let mut running = BTreeSet::from([Version::V1]);
    for t in &s.rollout.transitions {
        apply(&t.kind_for(outcome), &mut running);
    }
    let last = running.into_iter().next_back().unwrap_or(Version::V2);
    let steps = on(Version::V1, &s.setup)
        .chain(explored)
        .chain(on(last, &s.probes))
        .collect();
    RunPlan {
        kind: PlanKind::Schedule(outcome),
        schema: Version::V1,
        initial: Version::V1,
        steps,
    }
}

pub fn apply(kind: &TransitionKind, running: &mut BTreeSet<Version>) {
    match kind {
        TransitionKind::Migrate(_) => {}
        TransitionKind::Start(v) => {
            running.insert(*v);
        }
        TransitionKind::Stop(v) => {
            running.remove(v);
        }
    }
}

/// The transitions in an order that respects every `after`. Loading has ruled out cycles.
fn in_order(mut left: Vec<&Transition>) -> impl Iterator<Item = &Transition> {
    let mut done: BTreeSet<&TransitionId> = BTreeSet::new();
    std::iter::from_fn(move || {
        let next = left
            .iter()
            .position(|t| t.after.iter().all(|a| done.contains(a)))?;
        let t = left.remove(next);
        done.insert(&t.id);
        Some(t)
    })
}

impl RunPlan {
    /// The explored part, without setup and probes.
    pub fn explored(&self, s: &Scenario) -> &[Step] {
        let is = |ops: &[Operation], step: &Step| match step {
            Step::Op { op, .. } => ops.iter().any(|o| o.id == *op),
            Step::Transition(_) => false,
        };
        let start = self.steps.iter().take_while(|x| is(&s.setup, x)).count();
        let probes = self
            .steps
            .iter()
            .rev()
            .take_while(|x| is(&s.probes, x))
            .count();
        &self.steps[start..self.steps.len() - probes]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scenario::testing::address;
    use crate::schedule::text;

    fn all(plan: &RunPlan) -> String {
        text::print(&plan.steps)
    }

    #[test]
    fn exact_steps_for_the_address_scenario() {
        let s = address();
        assert_eq!(
            all(&r1(&s)),
            "create-customer@v1 update-address@v1 read-address@v1 final-read@v1"
        );
        assert_eq!(
            all(&r2(&s)),
            "create-customer@v2 update-address@v2 read-address@v2 final-read@v2"
        );
        assert_eq!(
            all(&r2_migrated(&s)),
            "create-customer@v1 !expand !start_v2 !backfill !stop_v1 update-address@v2 read-address@v2 final-read@v2"
        );
        assert_eq!(
            all(&r1_expanded(&s)),
            "create-customer@v1 !expand !backfill update-address@v1 read-address@v1 final-read@v1"
        );
        assert_eq!(
            (r2(&s).schema, r2_migrated(&s).schema),
            (Version::V2, Version::V1)
        );
        assert_eq!(r1(&s).steps, no_transition(&s).steps);
    }

    #[test]
    fn r1_expanded_leaves_out_what_depends_on_stop_v1() {
        let mut s = address();
        let mut contract = s.rollout.transitions[2].clone();
        contract.id = TransitionId("contract".into());
        contract.after = vec![TransitionId("stop_v1".into())];
        s.rollout.transitions.push(contract);
        assert!(!all(&r1_expanded(&s)).contains("contract"));
        assert!(all(&r2_migrated(&s)).contains("!stop_v1 !contract"));
    }

    #[test]
    fn the_remaining_version_serves_the_probes() {
        let s = address();
        let complete = schedule(&s, Outcome::Complete, vec![]);
        let abort = schedule(&s, Outcome::Abort, vec![]);
        assert!(all(&complete).ends_with("final-read@v2"));
        assert!(all(&abort).ends_with("final-read@v1"));
        assert!(complete.explored(&s).is_empty());
    }

    #[test]
    fn a_version_only_runs_what_it_supports() {
        let mut s = address();
        s.operations[0].only = Some(vec![Version::V2]);
        assert!(!all(&r1(&s)).contains("update-address"));
        assert!(all(&r2(&s)).contains("update-address"));
    }
}
