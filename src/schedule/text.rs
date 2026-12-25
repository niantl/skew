//! The text form (section 14.3): `!expand update-address@v1 !stop_v1`.

use std::collections::BTreeSet;

use crate::plan::{self, Step};
use crate::scenario::{OpId, Outcome, Scenario, TransitionId, Version};

#[derive(Debug, PartialEq, Eq, thiserror::Error)]
pub enum ScheduleTextError {
    #[error("'{0}' is neither !transition nor operation@v1 or operation@v2")]
    Syntax(String),
    #[error("the scenario has no transition '{0}'")]
    UnknownTransition(String),
    #[error("the scenario has no explored operation '{0}'")]
    UnknownOperation(String),
    #[error("'{found}' is out of order; expected '{expected}'")]
    OperationOrder { found: String, expected: String },
    #[error("transition '{0}' is used twice, or before the transitions it depends on")]
    TransitionOrder(String),
    #[error("{version} is not running when '{op}' is sent to it")]
    NotRunning { op: String, version: Version },
    #[error("{version} does not support '{op}'")]
    NotSupported { op: String, version: Version },
    #[error("operation '{0}' is missing")]
    MissingOperation(String),
    #[error("transition '{0}' is missing")]
    MissingTransition(String),
}

pub fn print(steps: &[Step]) -> String {
    let words: Vec<String> = steps
        .iter()
        .map(|step| match step {
            Step::Op { op, version } => format!("{}@{version}", op.0),
            Step::Transition(id) => format!("!{}", id.0),
        })
        .collect();
    words.join(" ")
}

/// Reads a schedule and checks that it is legal. The outcome decides what `stop v1` stops.
pub fn parse(text: &str, s: &Scenario, outcome: Outcome) -> Result<Vec<Step>, ScheduleTextError> {
    use ScheduleTextError as E;
    let mut steps = Vec::new();
    let mut running = BTreeSet::from([Version::V1]);
    let mut done: BTreeSet<&TransitionId> = BTreeSet::new();
    let mut operations = s.operations.iter();
    for word in text.split_whitespace() {
        if let Some(name) = word.strip_prefix('!') {
            let all = &s.rollout.transitions;
            let t = all
                .iter()
                .find(|t| t.id.0 == name)
                .ok_or_else(|| E::UnknownTransition(name.into()))?;
            if !t.after.iter().all(|a| done.contains(a)) || !done.insert(&t.id) {
                return Err(E::TransitionOrder(name.into()));
            }
            plan::apply(&t.kind_for(outcome), &mut running);
            steps.push(Step::Transition(t.id.clone()));
            continue;
        }
        let (name, version) = match word.rsplit_once('@') {
            Some((name, "v1")) => (name, Version::V1),
            Some((name, "v2")) => (name, Version::V2),
            _ => return Err(E::Syntax(word.into())),
        };
        if !s.operations.iter().any(|o| o.id.0 == name) {
            return Err(E::UnknownOperation(name.into()));
        }
        let expected = operations
            .next()
            .map_or("a transition or the end", |o| &o.id.0);
        if expected != name {
            return Err(E::OperationOrder {
                found: name.into(),
                expected: expected.into(),
            });
        }
        let op = name.to_string();
        if !running.contains(&version) {
            return Err(E::NotRunning { op, version });
        }
        if !s
            .operation(&OpId(op.clone()))
            .is_some_and(|o| o.supports(version))
        {
            return Err(E::NotSupported { op, version });
        }
        steps.push(Step::Op {
            op: OpId(op),
            version,
        });
    }
    if let Some(o) = operations.next() {
        return Err(E::MissingOperation(o.id.0.clone()));
    }
    match s.rollout.transitions.iter().find(|t| !done.contains(&t.id)) {
        Some(t) => Err(E::MissingTransition(t.id.0.clone())),
        None => Ok(steps),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scenario::testing::address;

    const EXAMPLE: &str = "!expand !start_v2 !backfill update-address@v1 read-address@v2 !stop_v1";

    fn error(text: &str) -> ScheduleTextError {
        parse(text, &address(), Outcome::Complete).unwrap_err()
    }

    #[test]
    fn the_example_round_trips() {
        assert_eq!(
            print(&parse(EXAMPLE, &address(), Outcome::Complete).unwrap()),
            EXAMPLE
        );
    }

    #[test]
    fn each_mistake_has_its_own_error() {
        use ScheduleTextError as E;
        assert_eq!(error("!nope"), E::UnknownTransition("nope".into()));
        assert_eq!(error("nope@v1"), E::UnknownOperation("nope".into()));
        assert_eq!(error("read-address"), E::Syntax("read-address".into()));
        assert_eq!(
            error("read-address@v3"),
            E::Syntax("read-address@v3".into())
        );
        assert!(matches!(error("read-address@v1"), E::OperationOrder { .. }));
        assert!(matches!(
            error("update-address@v2"),
            E::NotRunning {
                version: Version::V2,
                ..
            }
        ));
        assert_eq!(error("!start_v2"), E::TransitionOrder("start_v2".into()));
        assert_eq!(
            error("!expand !expand"),
            E::TransitionOrder("expand".into())
        );
        assert_eq!(
            error("!expand !start_v2 !backfill !stop_v1 update-address@v2"),
            E::MissingOperation("read-address".into())
        );
        assert_eq!(
            error("!expand !start_v2 !backfill update-address@v1 read-address@v2"),
            E::MissingTransition("stop_v1".into())
        );
        assert!(matches!(
            error("!expand !start_v2 !backfill !stop_v1 update-address@v1"),
            E::NotRunning {
                version: Version::V1,
                ..
            }
        ));
    }

    #[test]
    fn after_an_abort_only_v1_is_left() {
        let text = "!expand !start_v2 !backfill update-address@v2 !stop_v1 read-address@v1";
        assert!(parse(text, &address(), Outcome::Abort).is_ok());
        assert!(matches!(error(text), ScheduleTextError::NotRunning { .. }));
    }
}
