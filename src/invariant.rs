//! Invariants: SQL queries that return the rows breaking a rule (section 16.5 of the plan).

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::compare::{Class, DiffKind, Finding, RefPattern};
use crate::plan::{PlanKind, RunPlan, Step};
use crate::scenario::{Invariant, OpId, Outcome, Scenario, Version};
use crate::signature::Signature;
use crate::trace::Trace;

/// How many offending rows are kept.
pub const MOST_ROWS: usize = 5;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Outcomes {
    Holds,
    /// Some of the rows that break it.
    Violated(Vec<Value>),
    /// The query failed or took too long. Never a pass.
    Failed(String),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Checked {
    pub id: String,
    /// How many steps of the plan were done.
    pub after: usize,
    pub outcome: Outcomes,
}

/// Whether the invariant applies once these steps of the plan are done.
pub fn applies(i: &Invariant, plan: &RunPlan, done: &[Step]) -> bool {
    // R2 starts with the schema that all the transitions lead to.
    i.valid_from == "start"
        || plan.kind == PlanKind::R2
        || done
            .iter()
            .any(|s| matches!(s, Step::Transition(id) if id.0 == i.valid_from))
}

/// At most one finding for each invariant: its first violation, or else its first failure.
pub fn findings(trace: &Trace, s: &Scenario) -> Vec<Finding> {
    let version = match trace.plan.kind {
        PlanKind::R2 | PlanKind::R2Migrated | PlanKind::Schedule(Outcome::Complete) => Version::V2,
        _ => Version::V1,
    };
    let of = |i: &Invariant| {
        let mine = || trace.invariants.iter().filter(|c| c.id == i.id);
        let violated = mine().find(|c| matches!(c.outcome, Outcomes::Violated(_)));
        let worst =
            violated.or_else(|| mine().find(|c| matches!(c.outcome, Outcomes::Failed(_))))?;
        let when = format!("after step {} of {}", worst.after, trace.plan.steps.len());
        let (class, actual, note) = match &worst.outcome {
            Outcomes::Violated(rows) => (
                Class::InvariantViolation,
                Some(Value::from(rows.clone())),
                when,
            ),
            Outcomes::Failed(why) => (
                Class::Inconclusive,
                None,
                format!("{when}, the query failed: {why}"),
            ),
            Outcomes::Holds => return None,
        };
        Some(Finding {
            class,
            signature: Signature {
                op: OpId(i.id.clone()),
                path: "invariant".into(),
                kind: DiffKind::Invariant,
                pattern: RefPattern::NoReference,
                version,
                origin: None,
            },
            downstream: false,
            expected: None,
            actual,
            note: Some(note),
        })
    };
    s.invariants.iter().filter_map(of).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::plan;
    use crate::scenario::testing::example;
    use serde_json::json;

    fn invariant(valid_from: &str) -> Invariant {
        Invariant {
            id: "i".into(),
            sql: "SELECT 1".into(),
            valid_from: valid_from.into(),
            every_step: false,
        }
    }

    #[test]
    fn valid_from_is_respected() {
        let s = example();
        let applies = |from: &str, plan: &RunPlan, done: usize| {
            applies(&invariant(from), plan, &plan.steps[..done])
        };
        let r1 = plan::r1(&s);
        assert!(applies("start", &r1, 0));
        assert!(!applies("backfill", &r1, r1.steps.len()));
        assert!(applies("backfill", &plan::r2(&s), 0));
        let migrated = plan::r2_migrated(&s);
        let backfill = migrated
            .steps
            .iter()
            .position(|x| matches!(x, Step::Transition(t) if t.0 == "backfill"))
            .unwrap();
        assert!(!applies("backfill", &migrated, backfill));
        assert!(applies("backfill", &migrated, backfill + 1));
    }

    #[test]
    fn only_a_violation_is_a_violation_and_a_failure_is_no_pass() {
        let mut s = example();
        s.invariants = vec![invariant("start")];
        let mut trace = Trace::new(&plan::r1(&s));
        let mut classes = |outcomes: Vec<Outcomes>| {
            trace.invariants = outcomes
                .into_iter()
                .map(|outcome| Checked {
                    id: "i".into(),
                    after: 1,
                    outcome,
                })
                .collect();
            findings(&trace, &s)
                .iter()
                .map(|f| f.class)
                .collect::<Vec<_>>()
        };
        let failed = || Outcomes::Failed("timeout".into());
        assert_eq!(classes(vec![Outcomes::Holds]), []);
        assert_eq!(
            classes(vec![Outcomes::Holds, failed()]),
            [Class::Inconclusive]
        );
        assert_eq!(
            classes(vec![failed(), Outcomes::Violated(vec![json!(1)])]),
            [Class::InvariantViolation]
        );
    }
}
