//! Places in a response: `$.items[0].name`, or `status`.

use std::fmt;

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Segment {
    Field(String),
    Index(usize),
    /// Any position in a list.
    Any,
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum JsonPath {
    /// The response as a whole: its status, or a crash instead of a response.
    Status,
    Body(Vec<Segment>),
}

impl JsonPath {
    pub fn root() -> JsonPath {
        JsonPath::Body(Vec::new())
    }

    pub fn segments(&self) -> &[Segment] {
        match self {
            JsonPath::Status => &[],
            JsonPath::Body(segments) => segments,
        }
    }

    pub fn child(&self, segment: Segment) -> JsonPath {
        let mut segments = self.segments().to_vec();
        segments.push(segment);
        JsonPath::Body(segments)
    }

    /// Loading a scenario has already checked the syntax of the paths in it.
    pub fn parse(text: &str) -> Option<JsonPath> {
        let mut rest = text.strip_prefix('$')?;
        let mut segments = Vec::new();
        while !rest.is_empty() {
            if let Some(after) = rest.strip_prefix('[') {
                let (index, after) = after.split_once(']')?;
                segments.push(match index {
                    "*" => Segment::Any,
                    number => Segment::Index(number.parse().ok()?),
                });
                rest = after;
            } else {
                let after = rest.strip_prefix('.')?;
                let end = after.find(['.', '[']).unwrap_or(after.len());
                if end == 0 {
                    return None;
                }
                segments.push(Segment::Field(after[..end].into()));
                rest = &after[end..];
            }
        }
        Some(JsonPath::Body(segments))
    }

    /// The value at this path, if it has no `[*]`.
    pub fn get<'a>(&self, body: &'a serde_json::Value) -> Option<&'a serde_json::Value> {
        self.segments()
            .iter()
            .try_fold(body, |v, segment| match segment {
                Segment::Field(name) => v.get(name),
                Segment::Index(n) => v.get(n),
                Segment::Any => None,
            })
    }

    /// Whether a difference here says that the values at `other` differ too. When the status differs,
    /// the bodies were not compared, so nothing in them is known to be equal.
    pub fn covers(&self, other: &JsonPath) -> bool {
        match (self, other) {
            (JsonPath::Status, _) => true,
            (JsonPath::Body(_), JsonPath::Status) => false,
            (JsonPath::Body(a), JsonPath::Body(b)) => a.starts_with(b) || b.starts_with(a),
        }
    }

    pub fn is_inside(&self, other: &JsonPath) -> bool {
        self != other
            && matches!((self, other), (JsonPath::Body(a), JsonPath::Body(b)) if a.starts_with(b))
    }

    /// For failure identities, where a list position means nothing.
    pub fn without_positions(&self) -> JsonPath {
        match self {
            JsonPath::Status => JsonPath::Status,
            JsonPath::Body(segments) => {
                let general = |s: &Segment| match s {
                    Segment::Index(_) => Segment::Any,
                    other => other.clone(),
                };
                JsonPath::Body(segments.iter().map(general).collect())
            }
        }
    }
}

impl fmt::Display for JsonPath {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let JsonPath::Body(segments) = self else {
            return f.write_str("status");
        };
        f.write_str("$")?;
        for segment in segments {
            match segment {
                Segment::Field(name) => write!(f, ".{name}")?,
                Segment::Index(n) => write!(f, "[{n}]")?,
                Segment::Any => f.write_str("[*]")?,
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn paths_round_trip_and_find_values() {
        for text in ["$", "$.a", "$.a[0].b", "$[*].x"] {
            assert_eq!(JsonPath::parse(text).unwrap().to_string(), text);
        }
        for text in ["", "a", "$a", "$.", "$..a", "$[x]", "$[0"] {
            assert!(JsonPath::parse(text).is_none(), "{text}");
        }
        let body = json!({"a": [{"b": 7}]});
        assert_eq!(
            JsonPath::parse("$.a[0].b").unwrap().get(&body),
            Some(&json!(7))
        );
        assert_eq!(JsonPath::parse("$.a[1].b").unwrap().get(&body), None);
    }
}
