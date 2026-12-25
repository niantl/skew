//! What makes two findings the same one (section 15.2 of the plan). It holds no raw values.

use std::fmt;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::compare::{DiffKind, RefPattern};
use crate::scenario::{OpId, Scenario, Version};

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct Signature {
    pub op: OpId,
    /// List positions are written as `[*]`.
    pub path: String,
    pub kind: DiffKind,
    pub pattern: RefPattern,
    pub version: Version,
    /// The operation whose input came back, if only one sent this value.
    pub origin: Option<OpId>,
}

/// Shorter texts, such as "ok", appear by chance.
const SHORTEST_LITERAL: usize = 4;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Origin {
    Unknown,
    One(OpId),
    /// Several operations send this text, so nobody can tell which one it came from.
    Repeated,
}

/// Finds the operation that sent exactly this text.
pub fn origin(s: &Scenario, seen: Option<&Value>) -> Origin {
    let Some(Value::String(text)) = seen else {
        return Origin::Unknown;
    };
    if text.chars().count() < SHORTEST_LITERAL {
        return Origin::Unknown;
    }
    let sends = |op: &&crate::scenario::Operation| {
        let requests = std::iter::once(&op.request).chain(op.variants.values());
        requests
            .filter_map(|r| r.json.as_ref())
            .any(|json| holds(json, text))
    };
    let mut senders = s.all_operations().filter(sends);
    match (senders.next(), senders.next()) {
        (Some(op), None) => Origin::One(op.id.clone()),
        (Some(_), Some(_)) => Origin::Repeated,
        _ => Origin::Unknown,
    }
}

fn holds(json: &Value, text: &str) -> bool {
    match json {
        Value::String(s) => s == text,
        Value::Array(items) => items.iter().any(|v| holds(v, text)),
        Value::Object(fields) => fields.values().any(|v| holds(v, text)),
        _ => false,
    }
}

impl fmt::Display for Signature {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let word = |v: serde_json::Result<serde_json::Value>| match v {
            Ok(serde_json::Value::String(s)) => s,
            _ => String::new(),
        };
        let kind = word(serde_json::to_value(self.kind));
        let pattern = word(serde_json::to_value(self.pattern));
        write!(
            f,
            "{}@{} {} {kind} {pattern}",
            self.op.0, self.version, self.path
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scenario::testing::example;
    use serde_json::json;

    #[test]
    fn a_literal_leads_to_the_operation_that_sent_it() {
        let mut s = example();
        let of = |s: &Scenario, v: Value| origin(s, Some(&v));
        assert_eq!(
            of(&s, json!("11 Setup Street")),
            Origin::One(OpId("create-customer".into()))
        );
        assert_eq!(of(&s, json!("nobody sent this")), Origin::Unknown);
        assert_eq!(of(&s, json!(12345)), Origin::Unknown);
        s.operations[0].request.json = Some(json!({"street": "11 Setup Street", "x": "abc"}));
        assert_eq!(of(&s, json!("11 Setup Street")), Origin::Repeated);
        assert_eq!(
            of(&s, json!("abc")),
            Origin::Unknown,
            "too short to mean anything"
        );
    }
}
