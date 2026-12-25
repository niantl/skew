//! Strict differences between two outcomes (section 13.3 of the plan).

use serde_json::Value;

use super::path::{JsonPath, Segment};
use super::{DiffKind, Difference};
use crate::trace::{Body, OpOutcome};

pub fn diff(left: &OpOutcome, right: &OpOutcome) -> Vec<Difference> {
    let whole = |kind| {
        vec![Difference {
            path: JsonPath::Status,
            kind,
            left: Some(summary(left)),
            right: Some(summary(right)),
        }]
    };
    match (left, right) {
        (
            OpOutcome::Response { status: a, body: x },
            OpOutcome::Response { status: b, body: y },
        ) => {
            if a != b {
                return whole(DiffKind::Status);
            }
            let mut found = Vec::new();
            bodies(x, y, &mut found);
            found
        }
        (a, b) if a == b => Vec::new(),
        (OpOutcome::NotExecuted { .. }, _) => whole(DiffKind::Extra),
        (_, OpOutcome::NotExecuted { .. }) => whole(DiffKind::Missing),
        _ => whole(DiffKind::Crash),
    }
}

/// An outcome in a few words, for reports.
fn summary(outcome: &OpOutcome) -> Value {
    match outcome {
        OpOutcome::Response { status, .. } => (*status).into(),
        OpOutcome::AppCrashed { exit_code } => {
            format!("app crashed with exit code {exit_code}").into()
        }
        OpOutcome::NotExecuted { missing } => {
            format!("not executed: no value for '{missing}'").into()
        }
    }
}

fn bodies(left: &Body, right: &Body, found: &mut Vec<Difference>) {
    let root = JsonPath::root();
    match (left, right) {
        (Body::Json(a), Body::Json(b)) => values(&root, a, b, found),
        (a, b) if a == b => {}
        (a, b) => {
            let same_type = std::mem::discriminant(a) == std::mem::discriminant(b);
            let kind = if same_type {
                DiffKind::Value
            } else {
                DiffKind::Type
            };
            found.push(Difference {
                path: root,
                kind,
                left: Some(as_value(a)),
                right: Some(as_value(b)),
            });
        }
    }
}

fn as_value(body: &Body) -> Value {
    match body {
        Body::Empty => Value::Null,
        Body::Json(v) => v.clone(),
        Body::Text(t) => t.as_str().into(),
        Body::Opaque { sha256, len } => format!("{len} bytes with SHA-256 {sha256}").into(),
    }
}

fn values(path: &JsonPath, left: &Value, right: &Value, found: &mut Vec<Difference>) {
    let mut add = |path: JsonPath, kind, left: Option<&Value>, right: Option<&Value>| {
        found.push(Difference {
            path,
            kind,
            left: left.cloned(),
            right: right.cloned(),
        });
    };
    match (left, right) {
        (Value::Object(a), Value::Object(b)) => {
            for (name, x) in a {
                let child = path.child(Segment::Field(name.clone()));
                match b.get(name) {
                    Some(y) => values(&child, x, y, found),
                    None => found.push(Difference {
                        path: child,
                        kind: DiffKind::Missing,
                        left: Some(x.clone()),
                        right: None,
                    }),
                }
            }
            for (name, y) in b.iter().filter(|(name, _)| !a.contains_key(*name)) {
                let child = path.child(Segment::Field(name.clone()));
                found.push(Difference {
                    path: child,
                    kind: DiffKind::Extra,
                    left: None,
                    right: Some(y.clone()),
                });
            }
        }
        (Value::Array(a), Value::Array(b)) => {
            if a != b && is_reordered(a, b) {
                return add(path.clone(), DiffKind::Order, Some(left), Some(right));
            }
            for n in 0..a.len().max(b.len()) {
                let child = path.child(Segment::Index(n));
                match (a.get(n), b.get(n)) {
                    (Some(x), Some(y)) => values(&child, x, y, found),
                    (x, y) => {
                        let kind = if y.is_none() {
                            DiffKind::Missing
                        } else {
                            DiffKind::Extra
                        };
                        found.push(Difference {
                            path: child,
                            kind,
                            left: x.cloned(),
                            right: y.cloned(),
                        });
                    }
                }
            }
        }
        (a, b) if a == b => {}
        (a, b) => {
            let same_type = std::mem::discriminant(a) == std::mem::discriminant(b);
            let kind = if same_type {
                DiffKind::Value
            } else {
                DiffKind::Type
            };
            add(path.clone(), kind, Some(a), Some(b));
        }
    }
}

fn is_reordered(a: &[Value], b: &[Value]) -> bool {
    let sorted = |list: &[Value]| {
        let mut words: Vec<String> = list.iter().map(Value::to_string).collect();
        words.sort();
        words
    };
    a.len() == b.len() && sorted(a) == sorted(b)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn found(left: &str, right: &str) -> Vec<(String, DiffKind)> {
        let json = |t: &str| OpOutcome::Response {
            status: 200,
            body: Body::Json(serde_json::from_str(t).unwrap()),
        };
        diff(&json(left), &json(right))
            .into_iter()
            .map(|d| (d.path.to_string(), d.kind))
            .collect()
    }

    fn one(path: &str, kind: DiffKind) -> Vec<(String, DiffKind)> {
        vec![(path.into(), kind)]
    }

    #[test]
    fn key_order_does_not_matter() {
        assert_eq!(found(r#"{"a":1,"b":2}"#, r#"{"b":2,"a":1}"#), []);
    }

    #[test]
    fn each_kind_of_difference_has_its_path() {
        assert_eq!(
            found(r#"{"a":1}"#, r#"{"a":2}"#),
            one("$.a", DiffKind::Value)
        );
        assert_eq!(found(r#"{"a":1}"#, r#"{}"#), one("$.a", DiffKind::Missing));
        assert_eq!(found(r#"{}"#, r#"{"a":1}"#), one("$.a", DiffKind::Extra));
        assert_eq!(
            found(r#"{"a":1}"#, r#"{"a":"1"}"#),
            one("$.a", DiffKind::Type)
        );
        assert_eq!(
            found(r#"{"a":1}"#, r#"{"a":1.0}"#),
            one("$.a", DiffKind::Value)
        );
        assert_eq!(
            found(r#"{"a":null}"#, r#"{"a":"1"}"#),
            one("$.a", DiffKind::Type)
        );
        assert_eq!(
            found(r#"{"a":9007199254740993}"#, r#"{"a":9007199254740992}"#),
            one("$.a", DiffKind::Value)
        );
        assert_eq!(
            found(r#"{"a":{"b":[{"c":1}]}}"#, r#"{"a":{"b":[{"c":2}]}}"#),
            one("$.a.b[0].c", DiffKind::Value)
        );
    }

    #[test]
    fn list_order_matters() {
        assert_eq!(found("[1,2]", "[2,1]"), one("$", DiffKind::Order));
        assert_eq!(found("[1,2]", "[1]"), one("$[1]", DiffKind::Missing));
        assert_eq!(found("[1]", "[1,2]"), one("$[1]", DiffKind::Extra));
    }

    #[test]
    fn status_and_crash_differ_as_a_whole() {
        let status = |status| OpOutcome::Response {
            status,
            body: Body::Text(status.to_string()),
        };
        let crash = OpOutcome::AppCrashed { exit_code: 1 };
        let kinds = |a: &OpOutcome, b: &OpOutcome| {
            diff(a, b)
                .iter()
                .map(|d| (d.path.clone(), d.kind))
                .collect::<Vec<_>>()
        };
        assert_eq!(
            kinds(&status(200), &status(500)),
            [(JsonPath::Status, DiffKind::Status)]
        );
        assert_eq!(
            kinds(&status(200), &crash),
            [(JsonPath::Status, DiffKind::Crash)]
        );
        assert_eq!(kinds(&crash, &crash), []);
    }

    #[test]
    fn text_and_json_are_different_types() {
        let with = |body| OpOutcome::Response { status: 200, body };
        let d = diff(
            &with(Body::Json(serde_json::json!({}))),
            &with(Body::Text("{}".into())),
        );
        assert_eq!(d[0].kind, DiffKind::Type);
    }
}
