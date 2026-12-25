//! Every legal schedule, each exactly once (section 14 of the plan).

use std::collections::BTreeSet;

use crate::plan::{self, RunPlan, Step};
use crate::scenario::{Outcome, Scenario, TransitionId, Version};

#[derive(Debug, PartialEq, Eq, thiserror::Error)]
#[error("no schedule is legal: '{op}' needs {version}, which never runs")]
pub struct NoSchedule {
    pub op: String,
    pub version: Version,
}

/// A schedule that is still being built.
struct Partial<'a> {
    next_op: usize,
    done: BTreeSet<&'a TransitionId>,
    running: BTreeSet<Version>,
    steps: Vec<Step>,
}

/// Lists the schedules in a fixed order: transitions before operations, V1 before V2.
pub fn schedules(
    s: &Scenario,
    outcome: Outcome,
) -> Result<impl Iterator<Item = RunPlan> + '_, NoSchedule> {
    // Loading a scenario makes sure that V1 still runs when V2 starts. So the only thing that can rule
    // out every schedule is an operation for a version that never starts.
    let starts_v2 = s.rollout.transitions.iter().any(|t| {
        let mut running = BTreeSet::new();
        plan::apply(&t.kind_for(outcome), &mut running);
        running.contains(&Version::V2)
    });
    if !starts_v2 && let Some(op) = s.operations.iter().find(|o| !o.supports(Version::V1)) {
        return Err(NoSchedule {
            op: op.id.0.clone(),
            version: Version::V2,
        });
    }

    let mut open = vec![Partial {
        next_op: 0,
        done: BTreeSet::new(),
        running: BTreeSet::from([Version::V1]),
        steps: Vec::new(),
    }];
    Ok(std::iter::from_fn(move || {
        while let Some(p) = open.pop() {
            if p.next_op == s.operations.len() && p.done.len() == s.rollout.transitions.len() {
                return Some(plan::schedule(s, outcome, p.steps));
            }
            let mut children = Vec::new();
            for t in &s.rollout.transitions {
                if !p.done.contains(&t.id) && t.after.iter().all(|a| p.done.contains(a)) {
                    let mut next = p.with(Step::Transition(t.id.clone()));
                    next.done.insert(&t.id);
                    plan::apply(&t.kind_for(outcome), &mut next.running);
                    children.push(next);
                }
            }
            if let Some(op) = s.operations.get(p.next_op) {
                for v in p.running.iter().filter(|v| op.supports(**v)) {
                    let mut next = p.with(plan::op(op, *v));
                    next.next_op += 1;
                    children.push(next);
                }
            }
            open.extend(children.into_iter().rev());
        }
        None
    }))
}

impl<'a> Partial<'a> {
    fn with(&self, step: Step) -> Partial<'a> {
        let mut steps = self.steps.clone();
        steps.push(step);
        Partial {
            next_op: self.next_op,
            done: self.done.clone(),
            running: self.running.clone(),
            steps,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scenario::testing::{example, with_operations};
    use crate::schedule::text;

    fn texts(s: &Scenario, outcome: Outcome) -> Vec<String> {
        schedules(s, outcome)
            .unwrap()
            .map(|p| text::print(p.explored(s)))
            .collect()
    }

    #[test]
    fn no_operations_give_one_schedule() {
        let s = with_operations(0);
        assert_eq!(
            texts(&s, Outcome::Complete),
            ["!expand !start_v2 !backfill !stop_v1"]
        );
    }

    #[test]
    fn one_operation_gives_these_seven() {
        let s = with_operations(1);
        let mut found = texts(&s, Outcome::Complete);
        found.sort();
        let mut expected = [
            "o1@v1 !expand !start_v2 !backfill !stop_v1",
            "!expand o1@v1 !start_v2 !backfill !stop_v1",
            "!expand !start_v2 o1@v1 !backfill !stop_v1",
            "!expand !start_v2 o1@v2 !backfill !stop_v1",
            "!expand !start_v2 !backfill o1@v1 !stop_v1",
            "!expand !start_v2 !backfill o1@v2 !stop_v1",
            "!expand !start_v2 !backfill !stop_v1 o1@v2",
        ];
        expected.sort();
        assert_eq!(found, expected);
    }

    #[test]
    fn every_schedule_is_legal_and_setup_and_probes_never_move() {
        let s = example();
        for (outcome, last) in [
            (Outcome::Complete, Version::V2),
            (Outcome::Abort, Version::V1),
        ] {
            for p in schedules(&s, outcome).unwrap() {
                let text = text::print(p.explored(&s));
                assert_eq!(
                    text::parse(&text, &s, outcome).unwrap(),
                    p.explored(&s),
                    "{text}"
                );
                assert_eq!(p.steps[0], plan::op(&s.setup[0], Version::V1));
                assert_eq!(*p.steps.last().unwrap(), plan::op(&s.probes[0], last));
            }
        }
    }

    #[test]
    fn an_operation_of_v2_waits_for_v2() {
        let mut s = with_operations(2);
        s.operations[0].only = Some(vec![Version::V2]);
        let all = texts(&s, Outcome::Complete);
        assert!(!all.is_empty());
        assert!(
            all.iter()
                .all(|t| t.find("!start_v2") < t.find("o1@v2") && !t.contains("o1@v1"))
        );
    }

    #[test]
    fn independent_transitions_run_in_both_orders() {
        let mut s = with_operations(0);
        let backfill = &mut s.rollout.transitions[2];
        backfill.after = vec![TransitionId("expand".into())];
        s.rollout.transitions[3].after = vec![
            TransitionId("start_v2".into()),
            TransitionId("backfill".into()),
        ];
        assert_eq!(
            texts(&s, Outcome::Complete),
            [
                "!expand !start_v2 !backfill !stop_v1",
                "!expand !backfill !start_v2 !stop_v1"
            ]
        );
    }

    #[test]
    fn a_batched_backfill_adds_a_phase() {
        let mut s = with_operations(1);
        let mut second = s.rollout.transitions[2].clone();
        second.id = TransitionId("backfill_2".into());
        second.after = vec![TransitionId("backfill".into())];
        s.rollout.transitions[3].after = vec![second.id.clone()];
        s.rollout.transitions.insert(3, second);
        assert_eq!(texts(&s, Outcome::Complete).len(), 9);
    }

    #[test]
    fn an_impossible_scenario_says_why() {
        let mut s = with_operations(1);
        s.rollout.transitions.truncate(1);
        s.operations[0].only = Some(vec![Version::V2]);
        let error = schedules(&s, Outcome::Complete).err().unwrap();
        assert_eq!(
            error.to_string(),
            "no schedule is legal: 'o1' needs v2, which never runs"
        );
    }
}
