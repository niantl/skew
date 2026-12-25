//! Differences between two runs, strict unless the scenario declares a rule (sections 13.3 to 13.5 of the plan).

use std::collections::BTreeMap;

use serde::Serialize;
use serde_json::Value;

use super::identity::{Identities, Strength};
use super::path::{JsonPath, Segment};
use super::rules::{self, Kind, NotBefore, Rule};
use super::{DiffKind, Difference};
use crate::scenario::{OpId, Operation, Scenario, Version};
use crate::trace::{Body, Observation, OpOutcome, Trace};

/// How often a rule was used in an experiment.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
pub struct Use {
    pub used: u64,
    /// How often it accepted something the strict comparison would have reported.
    pub hidden: u64,
}

/// What one operation showed in one run compared with another.
#[derive(Debug, Clone, Default)]
pub struct OpDiff {
    pub differences: Vec<Difference>,
    /// Lists whose elements could be matched in more than one way.
    pub ambiguous: Vec<JsonPath>,
}

/// Compares two runs, operation by operation. `left` is what was expected. Matches between generated
/// values hold for these two runs only.
pub fn traces(
    left: &Trace,
    right: &Trace,
    s: &Scenario,
    uses: &mut Vec<Use>,
) -> BTreeMap<OpId, OpDiff> {
    uses.resize(s.rules.len(), Use::default());
    let mut ids = Identities::default();
    let mut all = BTreeMap::new();
    for r in &right.observations {
        let (Some(l), Some(op)) = (left.of(&r.op), s.operation(&r.op)) else {
            continue;
        };
        let implied = captured_ids(op, &s.rules);
        let declared = s
            .rules
            .iter()
            .enumerate()
            .filter(|(_, rule)| rule.is_for(&op.id));
        let rules: Vec<(Option<usize>, &Rule)> = declared
            .map(|(n, rule)| (Some(n), rule))
            .chain(implied.iter().map(|rule| (None, rule)))
            .collect();
        let mut c = Comparison {
            rules,
            times: [
                Times {
                    trace: left,
                    seen: l,
                },
                Times {
                    trace: right,
                    seen: r,
                },
            ],
            ids: &mut ids,
            uses,
            result: OpDiff::default(),
        };
        c.outcomes();
        all.insert(op.id.clone(), c.result);
    }
    all
}

/// A capture with an identity says that the value at its path is generated.
fn captured_ids(op: &Operation, declared: &[Rule]) -> Vec<Rule> {
    let implied = op.capture.values().filter_map(|c| {
        let path = JsonPath::parse(c.path.as_ref()?).ok()?;
        let taken = declared
            .iter()
            .any(|r| r.is_for(&op.id) && r.path == path && !matches!(r.kind, Kind::View(_)));
        let kind = Kind::Identity(c.identity.clone().filter(|_| !taken)?);
        Some(Rule {
            op: Some(op.id.clone()),
            path,
            kind,
            reason: None,
        })
    });
    implied.collect()
}

/// When things happened in one of the two runs.
struct Times<'a> {
    trace: &'a Trace,
    seen: &'a Observation,
}

impl Times<'_> {
    fn of(&self, event: &NotBefore) -> Option<u64> {
        match event {
            NotBefore::RunStart => self.trace.observations.first().map(|o| o.sent_at_ms),
            NotBefore::Operation(op) => self.trace.of(op).map(|o| o.sent_at_ms),
        }
    }
}

struct Comparison<'a> {
    rules: Vec<(Option<usize>, &'a Rule)>,
    times: [Times<'a>; 2],
    ids: &'a mut Identities,
    uses: &'a mut Vec<Use>,
    result: OpDiff,
}

impl<'a> Comparison<'a> {
    fn outcomes(&mut self) {
        let seen = [self.times[0].seen, self.times[1].seen];
        let (left, right) = (&seen[0].outcome, &seen[1].outcome);
        let kind = match (left, right) {
            (
                OpOutcome::Response { status: a, body: x },
                OpOutcome::Response { status: b, body: y },
            ) if a == b => {
                let (x, y) = (
                    self.through_views(x, seen[0].version),
                    self.through_views(y, seen[1].version),
                );
                return self.bodies(&x, &y);
            }
            (OpOutcome::Response { .. }, OpOutcome::Response { .. }) => DiffKind::Status,
            (a, b) if a == b => return,
            (OpOutcome::NotExecuted { .. }, _) => DiffKind::Extra,
            (_, OpOutcome::NotExecuted { .. }) => DiffKind::Missing,
            _ => DiffKind::Crash,
        };
        let (left, right) = (summary(left), summary(right));
        self.add(&JsonPath::Status, kind, Some(&left), Some(&right));
    }

    fn add(
        &mut self,
        path: &JsonPath,
        kind: DiffKind,
        left: Option<&Value>,
        right: Option<&Value>,
    ) {
        self.add_with(path, kind, left, right, None);
    }

    fn add_with(
        &mut self,
        path: &JsonPath,
        kind: DiffKind,
        left: Option<&Value>,
        right: Option<&Value>,
        note: Option<String>,
    ) {
        self.result.differences.push(Difference {
            path: path.clone(),
            kind,
            left: left.cloned(),
            right: right.cloned(),
            note,
        });
    }

    fn count(&mut self, rule: Option<usize>, used: u64, hidden: bool) {
        if let Some(n) = rule {
            self.uses[n].used += used;
            self.uses[n].hidden += u64::from(hidden);
        }
    }

    fn through_views(&mut self, body: &Body, version: Version) -> Body {
        let Body::Json(value) = body else {
            return body.clone();
        };
        let mut value = value.clone();
        for (n, rule) in self.rules.clone() {
            if let Some(from) = rules::source(rule, version) {
                let (changed, moved) = rules::view(&value, from, &rule.path);
                value = changed;
                self.count(n, moved as u64, moved > 0);
            }
        }
        Body::Json(value)
    }

    fn bodies(&mut self, left: &Body, right: &Body) {
        let root = JsonPath::root();
        match (left, right) {
            (Body::Json(a), Body::Json(b)) => self.values(&root, a, b),
            (a, b) if a == b => {}
            (a, b) => {
                let kind = kind_of_change(a, b);
                self.add(&root, kind, Some(&as_value(a)), Some(&as_value(b)));
            }
        }
    }

    fn rule_at(&self, path: &JsonPath) -> Option<(Option<usize>, &'a Rule)> {
        let found = self
            .rules
            .iter()
            .find(|(_, r)| !matches!(r.kind, Kind::View(_)) && r.path.matches(path));
        found.map(|(n, r)| (*n, *r))
    }

    fn values(&mut self, path: &JsonPath, left: &Value, right: &Value) {
        let Some((n, rule)) = self.rule_at(path).map(|(n, r)| (n, r.kind.clone())) else {
            return self.strictly(path, left, right);
        };
        let both_null = left.is_null() && right.is_null();
        let same_type = std::mem::discriminant(left) == std::mem::discriminant(right);
        let differ = left != right;
        match rule {
            Kind::Ignore => self.count(n, 1, differ),
            Kind::View(_) | Kind::Expected(_) => {
                self.count(n, 1, false);
                self.strictly(path, left, right);
            }
            // The rules below are about values that exist. A change from or to null is not one.
            _ if both_null => self.count(n, 1, false),
            // Equal lists need no matching, so repeated keys are no problem in them.
            Kind::Unordered { key } if differ && left.is_array() && right.is_array() => {
                let before = self.result.differences.len() + self.result.ambiguous.len();
                self.unordered(path, left, right, key.as_ref());
                let after = self.result.differences.len() + self.result.ambiguous.len();
                self.count(n, 1, differ && before == after);
            }
            _ if !same_type => self.strictly(path, left, right),
            Kind::Unordered { .. } => self.strictly(path, left, right),
            Kind::Identity(namespace) => {
                let strength = if n.is_none() {
                    Strength::Captured
                } else {
                    Strength::Seen
                };
                match self.ids.relate(&namespace, left, right, strength) {
                    Ok(()) => self.count(n, 1, differ),
                    Err(contradicted) => {
                        self.count(n, 1, false);
                        let how = match contradicted {
                            Strength::Captured => "a match from a capture",
                            Strength::Seen => {
                                "a match only seen in responses, which is weaker evidence"
                            }
                        };
                        let note = format!("contradicts {how} in '{namespace}'");
                        self.add_with(
                            path,
                            DiffKind::Identity,
                            Some(left),
                            Some(right),
                            Some(note),
                        );
                    }
                }
            }
            Kind::Timestamp { not_before } => {
                let limits = self
                    .times
                    .each_ref()
                    .map(|t| not_before.as_ref().and_then(|e| t.of(e)));
                let checked =
                    rules::timestamp(left, limits[0]).and(rules::timestamp(right, limits[1]));
                self.checked(n, path, left, right, checked);
            }
            Kind::Format(pattern) => {
                let fits = |v: &Value| match v
                    .as_str()
                    .map_or_else(|| pattern.is_match(&v.to_string()), |t| pattern.is_match(t))
                {
                    true => Ok(()),
                    false => Err(format!("{v} doesn't have the declared format")),
                };
                let checked = fits(left).and(fits(right));
                self.checked(n, path, left, right, checked);
            }
            Kind::SameNumber => match rules::same_number(left, right) {
                true => self.count(n, 1, differ),
                false => {
                    self.count(n, 1, false);
                    self.strictly(path, left, right);
                }
            },
        }
    }

    fn checked(
        &mut self,
        n: Option<usize>,
        path: &JsonPath,
        left: &Value,
        right: &Value,
        checked: Result<(), String>,
    ) {
        self.count(n, 1, checked.is_ok() && left != right);
        if let Err(note) = checked {
            self.add_with(path, DiffKind::Value, Some(left), Some(right), Some(note));
        }
    }

    /// Matches elements by key, whatever their position.
    fn unordered(&mut self, path: &JsonPath, left: &Value, right: &Value, key: Option<&JsonPath>) {
        let (Some(a), Some(b)) = (left.as_array(), right.as_array()) else {
            return;
        };
        let keys = |items: &[Value]| -> Option<Vec<Value>> {
            let of = |item: &Value| match key {
                Some(key) => key.get(item).cloned(),
                None => (!item.is_object() && !item.is_array()).then(|| item.clone()),
            };
            items.iter().map(of).collect()
        };
        let (Some(left_keys), Some(right_keys)) = (keys(a), keys(b)) else {
            return self.strictly(path, left, right);
        };
        let mut key_path = path.child(Segment::Index(0));
        for segment in key.map(JsonPath::segments).unwrap_or_default() {
            key_path = key_path.child(segment.clone());
        }
        let namespace = self
            .rule_at(&key_path)
            .and_then(|(_, rule)| match &rule.kind {
                Kind::Identity(namespace) => Some(namespace.clone()),
                _ => None,
            });
        let repeats = |keys: &[Value]| keys.iter().enumerate().any(|(n, k)| keys[..n].contains(k));
        if (key.is_some() || namespace.is_some()) && (repeats(&left_keys) || repeats(&right_keys)) {
            return self.result.ambiguous.push(path.clone());
        }

        let key_text: Vec<String> = right_keys.iter().map(Value::to_string).collect();
        let mut free: Vec<usize> = (0..b.len()).collect();
        let mut pairs = Vec::new();
        let mut unmatched = Vec::new();
        for (n, k) in left_keys.iter().enumerate() {
            let known = match &namespace {
                Some(space) => self.ids.right_of(space, k).map(str::to_string),
                None => Some(k.to_string()),
            };
            let place = known.and_then(|k| free.iter().position(|m| key_text[*m] == k));
            match place {
                Some(place) => pairs.push((n, free.remove(place))),
                None => unmatched.push(n),
            }
        }
        if let Some(space) = &namespace {
            // Only elements whose ID has no partner yet may belong to each other.
            let new_left: Vec<usize> = unmatched
                .iter()
                .copied()
                .filter(|n| self.ids.right_of(space, &left_keys[*n]).is_none())
                .collect();
            let new_right: Vec<usize> = free
                .iter()
                .copied()
                .filter(|m| !self.ids.is_matched_right(space, &right_keys[*m]))
                .collect();
            match (&new_left[..], &new_right[..]) {
                ([n], [m]) => {
                    pairs.push((*n, *m));
                    unmatched.retain(|x| x != n);
                    free.retain(|x| x != m);
                }
                ([], _) | (_, []) => {}
                // Skew doesn't guess which belongs to which.
                _ => return self.result.ambiguous.push(path.clone()),
            }
        }
        pairs.sort();
        for (n, m) in pairs {
            self.values(&path.child(Segment::Index(n)), &a[n], &b[m]);
        }
        for n in unmatched {
            self.add(
                &path.child(Segment::Any),
                DiffKind::Missing,
                Some(&a[n]),
                None,
            );
        }
        for m in free {
            self.add(
                &path.child(Segment::Any),
                DiffKind::Extra,
                None,
                Some(&b[m]),
            );
        }
    }

    fn only_one(&mut self, path: &JsonPath, left: Option<&Value>, right: Option<&Value>) {
        if let Some((
            n,
            Rule {
                kind: Kind::Ignore, ..
            },
        )) = self.rule_at(path)
        {
            return self.count(n, 1, true);
        }
        let kind = if right.is_none() {
            DiffKind::Missing
        } else {
            DiffKind::Extra
        };
        self.add(path, kind, left, right);
    }

    fn strictly(&mut self, path: &JsonPath, left: &Value, right: &Value) {
        match (left, right) {
            (Value::Object(a), Value::Object(b)) => {
                for (name, x) in a {
                    let child = path.child(Segment::Field(name.clone()));
                    match b.get(name) {
                        Some(y) => self.values(&child, x, y),
                        None => self.only_one(&child, Some(x), None),
                    }
                }
                for (name, y) in b.iter().filter(|(name, _)| !a.contains_key(*name)) {
                    self.only_one(&path.child(Segment::Field(name.clone())), None, Some(y));
                }
            }
            (Value::Array(a), Value::Array(b)) => {
                if a != b && is_reordered(a, b) {
                    return self.add(path, DiffKind::Order, Some(left), Some(right));
                }
                for n in 0..a.len().max(b.len()) {
                    let child = path.child(Segment::Index(n));
                    match (a.get(n), b.get(n)) {
                        (Some(x), Some(y)) => self.values(&child, x, y),
                        (x, y) => self.only_one(&child, x, y),
                    }
                }
            }
            (a, b) if a == b => {}
            (a, b) => self.add(path, kind_of_change(a, b), Some(a), Some(b)),
        }
    }
}

fn kind_of_change<T>(a: &T, b: &T) -> DiffKind {
    match std::mem::discriminant(a) == std::mem::discriminant(b) {
        true => DiffKind::Value,
        false => DiffKind::Type,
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

fn as_value(body: &Body) -> Value {
    match body {
        Body::Empty => Value::Null,
        Body::Json(v) => v.clone(),
        Body::Text(t) => t.as_str().into(),
        Body::Opaque { sha256, len } => format!("{len} bytes with SHA-256 {sha256}").into(),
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
    use crate::plan;
    use crate::scenario::testing::example;
    use proptest::prelude::*;
    use serde_json::json;

    const START: u64 = 1_766_664_000_000; // 2025-12-25T12:00:00Z

    fn scenario(rules: Value) -> Scenario {
        let mut s = example();
        let raw: Vec<crate::scenario::Rule> = serde_json::from_value(rules).unwrap();
        s.rules = rules::parse(&raw, |_| true).unwrap();
        s
    }

    /// A run in which `read-address` has this outcome, after a setup that captured this ID.
    fn run(id: Value, outcome: OpOutcome) -> Trace {
        let s = example();
        let mut trace = Trace::new(&plan::r1(&s));
        let setup = OpOutcome::Response {
            status: 201,
            body: Body::Json(json!({ "id": id })),
        };
        for (op, outcome) in [(&s.setup[0], setup), (&s.operations[1], outcome)] {
            trace.observations.push(Observation {
                op: op.id.clone(),
                version: Version::V1,
                request: None,
                outcome,
                sent_at_ms: START,
                elapsed_ms: 1,
            });
        }
        trace
    }

    fn body(value: &Value) -> OpOutcome {
        OpOutcome::Response {
            status: 200,
            body: Body::Json(value.clone()),
        }
    }

    fn full(rules: Value, a: &Value, b: &Value) -> (OpDiff, Vec<Use>) {
        let s = scenario(rules);
        let mut uses = Vec::new();
        let mut all = traces(
            &run(json!(1), body(a)),
            &run(json!(1), body(b)),
            &s,
            &mut uses,
        );
        (all.remove(&s.operations[1].id).unwrap(), uses)
    }

    fn with(rules: Value, a: Value, b: Value) -> Vec<(String, DiffKind)> {
        let (d, _) = full(rules, &a, &b);
        assert!(d.ambiguous.is_empty());
        d.differences
            .into_iter()
            .map(|d| (d.path.to_string(), d.kind))
            .collect()
    }

    fn found(left: &str, right: &str) -> Vec<(String, DiffKind)> {
        with(
            json!([]),
            serde_json::from_str(left).unwrap(),
            serde_json::from_str(right).unwrap(),
        )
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
        let s = example();
        let kinds = |a: &OpOutcome, b: &OpOutcome| {
            let all = traces(
                &run(json!(1), a.clone()),
                &run(json!(1), b.clone()),
                &s,
                &mut Vec::new(),
            );
            all[&s.operations[1].id]
                .differences
                .iter()
                .map(|d| (d.path.clone(), d.kind))
                .collect::<Vec<_>>()
        };
        let status = |status| OpOutcome::Response {
            status,
            body: Body::Text(status.to_string()),
        };
        let crash = OpOutcome::AppCrashed { exit_code: 1 };
        assert_eq!(
            kinds(&status(200), &status(500)),
            [(JsonPath::Status, DiffKind::Status)]
        );
        assert_eq!(
            kinds(&status(200), &crash),
            [(JsonPath::Status, DiffKind::Crash)]
        );
        assert_eq!(kinds(&crash, &crash), []);
        let text = OpOutcome::Response {
            status: 200,
            body: Body::Text("{}".into()),
        };
        assert_eq!(
            kinds(&body(&json!({})), &text),
            [(JsonPath::root(), DiffKind::Type)]
        );
    }

    // For each rule: a legitimate difference it accepts, and a defect it still reports.

    #[test]
    fn identity() {
        let rules = json!([{"op": "read-address", "path": "$.ids[*]", "identity": "x"}, {"op": "*", "path": "$.owner", "identity": "x"}]);
        assert_eq!(
            with(
                rules.clone(),
                json!({"ids": [1, 2], "owner": 2}),
                json!({"ids": [7, 9], "owner": 9})
            ),
            []
        );
        assert_eq!(
            with(
                rules.clone(),
                json!({"ids": [1, 2], "owner": 2}),
                json!({"ids": [7, 9], "owner": 7})
            ),
            one("$.owner", DiffKind::Identity)
        );
        assert_eq!(
            with(rules, json!({"owner": 1}), json!({"owner": null})),
            one("$.owner", DiffKind::Type)
        );
        assert_eq!(
            with(json!([]), json!({"owner": 1}), json!({"owner": 2})),
            one("$.owner", DiffKind::Value),
            "no rule, so strict"
        );
    }

    #[test]
    fn a_captured_id_is_matched_without_a_rule_and_then_known() {
        let s = scenario(json!([{"op": "read-address", "path": "$.id", "identity": "customer"}]));
        let compare = |id: Value| {
            let all = traces(
                &run(json!(1), body(&json!({"id": 1}))),
                &run(json!(5), body(&json!({"id": id}))),
                &s,
                &mut Vec::new(),
            );
            assert!(all[&s.setup[0].id].differences.is_empty());
            all[&s.operations[1].id].differences.clone()
        };
        assert!(compare(json!(5)).is_empty());
        let wrong = compare(json!(6));
        assert_eq!(wrong[0].kind, DiffKind::Identity);
        assert!(wrong[0].note.as_ref().unwrap().contains("capture"));
    }

    #[test]
    fn timestamp() {
        let rules = json!([{"op": "*", "path": "$.at", "timestamp": {"not_before": "run_start"}}]);
        let at = |t: &str| json!({ "at": t });
        assert_eq!(
            with(
                rules.clone(),
                at("2025-12-25T12:00:01Z"),
                at("2025-12-25T17:35:00+05:30")
            ),
            []
        );
        assert_eq!(
            with(
                rules.clone(),
                at("2025-12-25T12:00:01Z"),
                at("2025-12-25T11:00:00Z")
            ),
            one("$.at", DiffKind::Value)
        );
        let (d, _) = full(
            rules,
            &at("2025-12-25T12:00:01Z"),
            &at("2025-12-25T12:00:01"),
        );
        assert!(
            d.differences[0]
                .note
                .as_ref()
                .unwrap()
                .contains("time zone")
        );
    }

    #[test]
    fn format() {
        let rules = json!([{"op": "*", "path": "$.code", "format": "[A-Z]{3}-[0-9]+"}]);
        assert_eq!(
            with(
                rules.clone(),
                json!({"code": "ABC-1"}),
                json!({"code": "XYZ-22"})
            ),
            []
        );
        assert_eq!(
            with(
                rules,
                json!({"code": "ABC-1"}),
                json!({"code": "ABC-1 or so"})
            ),
            one("$.code", DiffKind::Value)
        );
    }

    #[test]
    fn same_number() {
        let rules = json!([{"op": "*", "path": "$.n", "same_number": true}]);
        let n = |t: &str| serde_json::from_str::<Value>(&format!("{{\"n\": {t}}}")).unwrap();
        assert_eq!(with(rules.clone(), n("1"), n("1.0")), []);
        assert_eq!(with(rules, n("1"), n("1.01")), one("$.n", DiffKind::Value));
    }

    #[test]
    fn unordered() {
        let rules = json!([{"op": "*", "path": "$.items", "unordered": {"key": "$.k"}}, {"op": "*", "path": "$.tags", "unordered": true}]);
        let a = json!({"items": [{"k": 1, "v": "a"}, {"k": 2, "v": "b"}], "tags": ["x", "y", "y"]});
        assert_eq!(
            with(
                rules.clone(),
                a.clone(),
                json!({"items": [{"k": 2, "v": "b"}, {"k": 1, "v": "a"}], "tags": ["y", "x", "y"]})
            ),
            []
        );
        assert_eq!(
            with(
                rules.clone(),
                a.clone(),
                json!({"items": [{"k": 2, "v": "b"}], "tags": ["y", "x", "y"]})
            ),
            one("$.items[*]", DiffKind::Missing)
        );
        assert_eq!(
            with(
                rules.clone(),
                a.clone(),
                json!({"items": [{"k": 2, "v": "b"}, {"k": 1, "v": "?"}], "tags": ["y", "x", "y"]})
            ),
            one("$.items[0].v", DiffKind::Value)
        );
        assert_eq!(
            with(
                rules,
                a.clone(),
                json!({"items": a["items"], "tags": ["y", "x"]})
            ),
            one("$.tags[*]", DiffKind::Missing)
        );
    }

    #[test]
    fn unordered_with_generated_keys_never_guesses() {
        let rules = json!([{"op": "*", "path": "$.items", "unordered": {"key": "$.id"}}, {"op": "*", "path": "$.items[*].id", "identity": "item"}, {"op": "*", "path": "$.last", "identity": "item"}]);
        let list = |ids: &[(i32, &str)]| json!({"items": ids.iter().map(|(id, v)| json!({"id": id, "v": v})).collect::<Vec<_>>()});
        assert_eq!(
            with(rules.clone(), list(&[(1, "a")]), list(&[(7, "a")])),
            []
        );
        let (d, _) = full(
            rules,
            &list(&[(1, "a"), (2, "b")]),
            &list(&[(7, "b"), (8, "a")]),
        );
        assert_eq!(d.ambiguous, [JsonPath::parse("$.items").unwrap()]);
        assert!(d.differences.is_empty());
    }

    #[test]
    fn a_repeated_key_is_ambiguous() {
        let rules = json!([{"op": "*", "path": "$.items", "unordered": {"key": "$.k"}}]);
        let list = |v: &str| json!({"items": [{"k": 1, "v": "a"}, {"k": 1, "v": v}]});
        let (d, _) = full(rules, &list("b"), &list("c"));
        assert_eq!(d.ambiguous, [JsonPath::parse("$.items").unwrap()]);
    }

    #[test]
    fn equal_lists_are_never_ambiguous() {
        let rules = json!([{"op": "*", "path": "$.items", "unordered": {"key": "$.k"}}]);
        let list = json!({"items": [{"k": 1, "v": "a"}, {"k": 1, "v": "b"}]});
        let (d, _) = full(rules, &list, &list);
        assert!(d.ambiguous.is_empty() && d.differences.is_empty());
    }

    #[test]
    fn ignore_and_the_count_of_hidden_differences() {
        let rules = json!([
            {"op": "*", "path": "$.trace", "ignore": true, "reason": "random by design"},
            {"op": "*", "path": "$.gone", "ignore": true, "reason": "optional"},
            {"op": "*", "path": "$.never", "same_number": true}
        ]);
        let (d, uses) = full(
            rules,
            &json!({"trace": 1, "gone": 1, "x": 1}),
            &json!({"trace": 2, "x": 2}),
        );
        assert_eq!(d.differences.len(), 1, "only $.x");
        assert_eq!(
            uses,
            [
                Use { used: 1, hidden: 1 },
                Use { used: 1, hidden: 1 },
                Use::default()
            ]
        );
    }

    #[test]
    fn a_view_maps_names_and_the_rest_is_still_compared() {
        let rules = json!([{"op": "*", "path": "$.name", "view": {"v1": "$.full_name"}}]);
        let mut s = scenario(rules);
        s.operations[1].only = None;
        let mut right = run(json!(1), body(&json!({"name": "Ada", "extra": 1})));
        right.observations[1].version = Version::V2;
        let left = run(json!(1), body(&json!({"full_name": "Ada"})));
        let mut uses = Vec::new();
        let all = traces(&left, &right, &s, &mut uses);
        let paths: Vec<_> = all[&s.operations[1].id]
            .differences
            .iter()
            .map(|d| d.path.to_string())
            .collect();
        assert_eq!(paths, ["$.extra"]);
        assert_eq!(uses[0].used, 1);
    }

    fn any_json() -> impl Strategy<Value = Value> {
        let leaf = prop_oneof![
            Just(Value::Null),
            any::<bool>().prop_map(Value::from),
            (0..4i32).prop_map(Value::from),
            "[ab]{0,2}".prop_map(Value::from)
        ];
        leaf.prop_recursive(3, 16, 3, |inner| {
            prop_oneof![
                prop::collection::vec(inner.clone(), 0..3).prop_map(Value::from),
                prop::collection::btree_map("[xyz]", inner, 0..3)
                    .prop_map(|m| Value::Object(m.into_iter().collect())),
            ]
        })
    }

    proptest! {
        #[test]
        fn law_1_everything_equals_itself(a in any_json()) {
            prop_assert_eq!(with(json!([]), a.clone(), a), []);
        }

        #[test]
        fn law_2_differences_are_symmetric(a in any_json(), b in any_json()) {
            let swapped: Vec<_> = with(json!([]), b.clone(), a.clone()).into_iter().map(|(path, kind)| (path, match kind {
                DiffKind::Missing => DiffKind::Extra,
                DiffKind::Extra => DiffKind::Missing,
                same => same,
            })).collect();
            let mut swapped = swapped;
            let mut straight = with(json!([]), a, b);
            swapped.sort();
            straight.sort();
            prop_assert_eq!(straight, swapped);
        }

        #[test]
        fn law_3_and_4_renaming_is_accepted_and_merging_is_not(ids in prop::collection::vec(0..6i32, 1..8), shift in 1..50i32) {
            let rules = json!([{"op": "*", "path": "$[*]", "identity": "x"}]);
            let renamed: Vec<i32> = ids.iter().map(|i| 100 + (i * 7 + shift) % 97).collect();
            prop_assert_eq!(with(rules.clone(), json!(ids), json!(renamed)), []);
            let merged = json!(vec![1; ids.len()]);
            let distinct = ids.iter().any(|i| *i != ids[0]);
            prop_assert_eq!(!with(rules, json!(ids), merged).is_empty(), distinct);
        }

        #[test]
        fn law_5_a_rule_adds_no_difference_elsewhere(a in any_json(), b in any_json(), kind in 0..4usize) {
            let (a, b) = (json!({"x": a, "y": b}), json!({"x": b, "y": a}));
            let setting = [("ignore", json!(true)), ("same_number", json!(true)), ("unordered", json!(true)), ("identity", json!("i"))][kind].clone();
            let mut rule = json!({"op": "*", "path": "$.x", "reason": "test"});
            rule[setting.0] = setting.1;
            let strict = with(json!([]), a.clone(), b.clone());
            for (path, kind) in full(json!([rule]), &a, &b).0.differences.into_iter().map(|d| (d.path.to_string(), d.kind)) {
                prop_assert!(path.starts_with("$.x") || strict.contains(&(path.clone(), kind)), "{} is new", path);
            }
        }
    }
}
