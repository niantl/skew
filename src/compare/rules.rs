//! The rules a scenario may declare (section 13.4 of the plan). Skew never applies one by itself.

use serde_json::Value;

use super::path::{JsonPath, Segment};
use crate::scenario::{self, OpId, PerVersion, Version};

/// Clocks of the app, the database and this computer may differ this much.
pub const TOLERANCE_MS: i64 = 2_000;

#[derive(Debug, Clone)]
pub struct Rule {
    /// `None` means every operation.
    pub op: Option<OpId>,
    pub path: JsonPath,
    pub kind: Kind,
    pub reason: Option<String>,
}

#[derive(Debug, Clone)]
pub enum Kind {
    Identity(String),
    Timestamp {
        not_before: Option<NotBefore>,
    },
    Format(regex::Regex),
    Unordered {
        key: Option<JsonPath>,
    },
    SameNumber,
    Ignore,
    /// Where each version keeps the value that `path` names.
    View(PerVersion<Option<JsonPath>>),
    Expected(Relation),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NotBefore {
    RunStart,
    Operation(OpId),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Relation {
    ServingReference,
    V1,
    V2,
}

impl Kind {
    pub fn name(&self) -> &'static str {
        match self {
            Kind::Identity(_) => "identity",
            Kind::Timestamp { .. } => "timestamp",
            Kind::Format(_) => "format",
            Kind::Unordered { .. } => "unordered",
            Kind::SameNumber => "same_number",
            Kind::Ignore => "ignore",
            Kind::View(_) => "view",
            Kind::Expected(_) => "expected",
        }
    }
}

/// Reads the rules of a scenario. An error names the rule's position and the problem.
pub fn parse(
    rules: &[scenario::Rule],
    knows: impl Fn(&str) -> bool,
) -> Result<Vec<Rule>, (usize, String)> {
    let mut parsed: Vec<Rule> = Vec::new();
    for (n, raw) in rules.iter().enumerate() {
        let rule = one(raw, &knows).map_err(|problem| (n, problem))?;
        let same_place = |other: &&Rule| {
            let ops = other.op.is_none() || rule.op.is_none() || other.op == rule.op;
            // A view only moves the value. Another rule may then judge it.
            let views = matches!(other.kind, Kind::View(_)) == matches!(rule.kind, Kind::View(_));
            ops && views && other.path == rule.path
        };
        if let Some(other) = parsed.iter().find(same_place) {
            return Err((
                n,
                format!("{} already has the rule '{}'", rule.path, other.kind.name()),
            ));
        }
        parsed.push(rule);
    }
    Ok(parsed)
}

fn one(raw: &scenario::Rule, knows: &impl Fn(&str) -> bool) -> Result<Rule, String> {
    let op = match raw.op.as_str() {
        "*" => None,
        name if knows(name) => Some(OpId(name.into())),
        name => return Err(format!("there is no operation '{name}'")),
    };
    let reason = match raw.settings.get("reason") {
        None => None,
        Some(Value::String(text)) if !text.trim().is_empty() => Some(text.clone()),
        Some(_) => return Err("the reason must be a text".into()),
    };
    let mut kinds = raw.settings.iter().filter(|(k, _)| *k != "reason");
    let (Some((name, value)), None) = (kinds.next(), kinds.next()) else {
        return Err("a rule needs exactly one kind, such as 'identity'".into());
    };
    let kind = kind(name, value, knows)?;
    if matches!(kind, Kind::Ignore | Kind::Expected(_)) && reason.is_none() {
        return Err(format!("'{name}' needs a reason"));
    }
    Ok(Rule {
        op,
        path: path(&raw.path)?,
        kind,
        reason,
    })
}

fn path(text: &str) -> Result<JsonPath, String> {
    JsonPath::parse(text).map_err(|at| {
        format!("'{text}' is not a path, see position {at}; use $, .name, [0] and [*]")
    })
}

fn kind(name: &str, value: &Value, knows: &impl Fn(&str) -> bool) -> Result<Kind, String> {
    let text = |v: &Value| {
        v.as_str()
            .map(str::to_string)
            .ok_or(format!("'{name}' needs a text"))
    };
    // The settings of a rule, of which only these are known.
    let settings = |known: &[&str]| match value {
        Value::Object(map) => match map.keys().find(|k| !known.contains(&k.as_str())) {
            Some(k) => Err(format!("'{name}' has no setting '{k}'")),
            None => Ok(Some(map)),
        },
        Value::Bool(true) | Value::Null => Ok(None),
        _ => Err(format!("'{name}' needs settings or 'true'")),
    };
    let switched_on = || match value {
        Value::Bool(true) => Ok(()),
        _ => Err(format!("'{name}' needs the value 'true'")),
    };
    Ok(match name {
        "identity" => Kind::Identity(text(value)?),
        "timestamp" => {
            let event = settings(&["not_before"])?.and_then(|m| m.get("not_before"));
            let not_before = match event.map(text).transpose()? {
                None => None,
                Some(event) if event == "run_start" => Some(NotBefore::RunStart),
                Some(event) if knows(&event) => Some(NotBefore::Operation(OpId(event))),
                Some(event) => return Err(format!("there is no operation '{event}'")),
            };
            Kind::Timestamp { not_before }
        }
        "format" => {
            let pattern = text(value)?;
            let whole = regex::Regex::new(&format!("^(?:{pattern})$"));
            Kind::Format(whole.map_err(|e| format!("'{pattern}' is not a pattern: {e}"))?)
        }
        "unordered" => {
            let key = settings(&["key"])?.and_then(|m| m.get("key"));
            Kind::Unordered {
                key: key.map(text).transpose()?.map(|k| path(&k)).transpose()?,
            }
        }
        "same_number" => switched_on().map(|()| Kind::SameNumber)?,
        "ignore" => switched_on().map(|()| Kind::Ignore)?,
        "view" => {
            let map = settings(&["v1", "v2"])?.filter(|m| !m.is_empty());
            let map = map.ok_or("'view' needs a path for v1, v2 or both")?;
            let of = |v: &str| {
                map.get(v)
                    .map(text)
                    .transpose()?
                    .map(|p| path(&p))
                    .transpose()
            };
            Kind::View(PerVersion {
                v1: of("v1")?,
                v2: of("v2")?,
            })
        }
        "expected" => Kind::Expected(match text(value)?.as_str() {
            "equals_serving_reference" => Relation::ServingReference,
            "equals_v1" => Relation::V1,
            "equals_v2" => Relation::V2,
            other => {
                return Err(format!(
                    "'{other}' is not a relation; use equals_serving_reference, equals_v1 or equals_v2"
                ));
            }
        }),
        other => return Err(format!("unknown rule '{other}'")),
    })
}

impl Rule {
    pub fn is_for(&self, op: &OpId) -> bool {
        self.op.as_ref().is_none_or(|o| o == op)
    }
}

/// Moves values to the names all versions share. Returns the moved body and how many values moved.
pub fn view(body: &Value, from: &JsonPath, to: &JsonPath) -> (Value, usize) {
    let mut body = body.clone();
    let moved = relocate(&mut body, from.segments(), to.segments());
    (body, moved)
}

fn relocate(value: &mut Value, from: &[Segment], to: &[Segment]) -> usize {
    if let (Some((Segment::Any, from)), Some((Segment::Any, to))) =
        (from.split_first(), to.split_first())
    {
        let items = value.as_array_mut().into_iter().flatten();
        return items.map(|item| relocate(item, from, to)).sum();
    }
    if let (Some((Segment::Field(a), rest_from)), Some((Segment::Field(b), rest_to))) =
        (from.split_first(), to.split_first())
        && a == b
        && !rest_from.is_empty()
        && !rest_to.is_empty()
    {
        return value
            .get_mut(a)
            .map_or(0, |v| relocate(v, rest_from, rest_to));
    }
    let Some((Segment::Field(last), parents)) = from.split_last() else {
        return 0;
    };
    let holder = parents.iter().try_fold(&mut *value, |v, s| match s {
        Segment::Field(name) => v.get_mut(name),
        Segment::Index(n) => v.get_mut(n),
        Segment::Any => None,
    });
    let Some(taken) = holder
        .and_then(Value::as_object_mut)
        .and_then(|map| map.remove(last))
    else {
        return 0;
    };
    let mut place = value;
    for segment in to {
        let Segment::Field(name) = segment else {
            return 0;
        };
        if !place.is_object() {
            *place = Value::Object(serde_json::Map::new());
        }
        place = &mut place[name.as_str()];
    }
    *place = taken;
    1
}

/// Whether two numbers, or two texts that hold numbers, have the same decimal value.
pub fn same_number(a: &Value, b: &Value) -> bool {
    let decimal = |v: &Value| match v {
        Value::Number(n) => normal(&n.to_string()),
        Value::String(s) => normal(s),
        _ => None,
    };
    let same_type = std::mem::discriminant(a) == std::mem::discriminant(b);
    same_type && decimal(a).is_some_and(|x| Some(x) == decimal(b))
}

/// Sign, digits without zeros at either end, and the power of ten. No rounding.
fn normal(text: &str) -> Option<(bool, String, i64)> {
    let (negative, text) = match text.strip_prefix('-') {
        Some(rest) => (true, rest),
        None => (false, text),
    };
    let (number, exponent) = match text.split_once(['e', 'E']) {
        Some((number, exponent)) => (number, exponent.parse::<i64>().ok()?),
        None => (text, 0),
    };
    let (whole, fraction) = number.split_once('.').unwrap_or((number, ""));
    let digits = format!("{whole}{fraction}");
    if whole.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let significant = digits.trim_end_matches('0');
    let power = exponent - fraction.len() as i64 + (digits.len() - significant.len()) as i64;
    let significant = significant.trim_start_matches('0');
    match significant.is_empty() {
        true => Some((false, String::new(), 0)),
        false => Some((negative, significant.into(), power)),
    }
}

/// Checks one timestamp. An error says what is wrong with it.
pub fn timestamp(value: &Value, not_before_ms: Option<u64>) -> Result<(), String> {
    let text = value.as_str().ok_or("a timestamp must be a text")?;
    let time: jiff::Timestamp = text
        .parse()
        .map_err(|_| format!("'{text}' is not an RFC 3339 time with a time zone"))?;
    match not_before_ms {
        Some(earliest) if time.as_millisecond() + TOLERANCE_MS < earliest as i64 => {
            Err(format!("'{text}' is earlier than the event it must follow"))
        }
        _ => Ok(()),
    }
}

/// The source path of a view for one version, if it differs from the common one.
pub fn source(rule: &Rule, version: Version) -> Option<&JsonPath> {
    match &rule.kind {
        Kind::View(paths) => paths.get(version).as_ref().filter(|p| **p != rule.path),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn rules(list: Value) -> Result<Vec<Rule>, (usize, String)> {
        let raw: Vec<scenario::Rule> = serde_json::from_value(list).unwrap();
        parse(&raw, |name| name == "read")
    }

    fn problem(list: Value) -> String {
        rules(list).unwrap_err().1
    }

    #[test]
    fn mistakes_are_named() {
        assert!(
            problem(json!([{"op": "*", "path": "$.a", "ignore": true}])).contains("needs a reason")
        );
        assert!(
            problem(json!([{"op": "*", "path": "$.a", "expected": "equals_v1"}]))
                .contains("needs a reason")
        );
        assert!(
            problem(json!([{"op": "nope", "path": "$.a", "same_number": true}]))
                .contains("no operation 'nope'")
        );
        assert!(problem(json!([{"op": "*", "path": "$.a"}])).contains("exactly one kind"));
        assert!(
            problem(json!([{"op": "*", "path": "$.a", "same_number": true, "identity": "x"}]))
                .contains("exactly one kind")
        );
        assert!(
            problem(json!([{"op": "*", "path": "$.a", "magic": true}]))
                .contains("unknown rule 'magic'")
        );
        assert!(
            problem(json!([{"op": "*", "path": "$.a", "format": "("}])).contains("not a pattern")
        );
        assert!(
            problem(json!([{"op": "*", "path": "$.a", "unordered": {"kye": "$"}}]))
                .contains("no setting 'kye'")
        );
        assert!(
            problem(json!([{"op": "*", "path": "$.a[x]", "same_number": true}]))
                .contains("position 5")
        );
    }

    #[test]
    fn one_path_has_one_rule() {
        let twice = json!([{"op": "*", "path": "$.a", "same_number": true}, {"op": "read", "path": "$.a", "identity": "x"}]);
        assert_eq!(
            rules(twice).unwrap_err(),
            (1, "$.a already has the rule 'same_number'".into())
        );
        let two_sources = json!([{"op": "*", "path": "$.a", "view": {"v1": "$.b"}}, {"op": "*", "path": "$.a", "view": {"v1": "$.c"}}]);
        assert!(rules(two_sources).is_err());
        let view_and_rule = json!([{"op": "*", "path": "$.a", "view": {"v1": "$.b"}}, {"op": "*", "path": "$.a", "same_number": true}]);
        assert!(rules(view_and_rule).is_ok());
    }

    #[test]
    fn numbers_compare_by_value() {
        let same = |a: &str, b: &str| {
            same_number(
                &serde_json::from_str(a).unwrap(),
                &serde_json::from_str(b).unwrap(),
            )
        };
        for (a, b) in [
            ("1", "1.0"),
            ("100", "1e2"),
            ("0.5", "5e-1"),
            ("-0", "0.00"),
            ("\"1.50\"", "\"1.5\""),
            ("9007199254740993", "9007199254740993.0"),
        ] {
            assert!(same(a, b), "{a} {b}");
        }
        for (a, b) in [
            ("1", "1.01"),
            ("1", "-1"),
            ("1", "\"1\""),
            ("10", "1"),
            ("9007199254740993", "9007199254740992"),
            ("\"x\"", "\"x\""),
        ] {
            assert!(!same(a, b), "{a} {b}");
        }
    }

    #[test]
    fn timestamps_need_a_zone_and_an_order() {
        assert!(timestamp(&json!("2026-12-25T10:00:00Z"), None).is_ok());
        assert!(timestamp(&json!("2026-12-25T10:00:00.123+05:30"), None).is_ok());
        assert!(
            timestamp(&json!("2026-12-25T10:00:00"), None)
                .unwrap_err()
                .contains("time zone")
        );
        assert!(timestamp(&json!(5), None).is_err());
        let noon = "2026-12-25T12:00:00Z"
            .parse::<jiff::Timestamp>()
            .unwrap()
            .as_millisecond() as u64;
        assert!(timestamp(&json!("2026-12-25T11:59:59Z"), Some(noon)).is_ok());
        assert!(
            timestamp(&json!("2026-12-25T11:59:50Z"), Some(noon))
                .unwrap_err()
                .contains("earlier")
        );
    }

    #[test]
    fn views_move_values() {
        let p = |t: &str| JsonPath::parse(t).unwrap();
        assert_eq!(
            view(&json!({"full": "Ada", "x": 1}), &p("$.full"), &p("$.name")),
            (json!({"name": "Ada", "x": 1}), 1)
        );
        assert_eq!(
            view(&json!({"a": {"b": 1}}), &p("$.a.b"), &p("$.c.d")),
            (json!({"a": {}, "c": {"d": 1}}), 1)
        );
        let list = json!({"items": [{"n": 1}, {"n": 2}]});
        assert_eq!(
            view(&list, &p("$.items[*].n"), &p("$.items[*].m")),
            (json!({"items": [{"m": 1}, {"m": 2}]}), 2)
        );
        assert_eq!(
            view(&json!({"x": 1}), &p("$.full"), &p("$.name")),
            (json!({"x": 1}), 0)
        );
    }
}
