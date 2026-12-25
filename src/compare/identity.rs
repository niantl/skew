//! One-to-one matching of generated values such as IDs (section 13.5 of the plan).

use std::collections::BTreeMap;

use serde_json::Value;

/// How well a match is supported.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Strength {
    /// First seen somewhere in a response.
    Seen,
    /// Both runs captured it from the same place.
    Captured,
}

#[derive(Debug, Clone, Default)]
struct Namespace {
    right_of: BTreeMap<String, (String, Strength)>,
    left_of: BTreeMap<String, String>,
}

/// The matches of one comparison. They never carry over to another one.
#[derive(Debug, Clone, Default)]
pub struct Identities(BTreeMap<String, Namespace>);

impl Identities {
    /// Succeeds if both values are new or already belong to each other. A failure says how strong the
    /// match is that it contradicts.
    pub fn relate(
        &mut self,
        namespace: &str,
        left: &Value,
        right: &Value,
        strength: Strength,
    ) -> Result<(), Strength> {
        let space = self.0.entry(namespace.into()).or_default();
        let (left, right) = (left.to_string(), right.to_string());
        match (space.right_of.get(&left), space.left_of.get(&right)) {
            (None, None) => {
                space.left_of.insert(right.clone(), left.clone());
                space.right_of.insert(left, (right, strength));
                Ok(())
            }
            (Some((r, _)), Some(_)) if *r == right => Ok(()),
            (Some((_, s)), _) => Err(*s),
            (None, Some(l)) => Err(space.right_of.get(l).map_or(Strength::Seen, |(_, s)| *s)),
        }
    }

    /// The value on the right that belongs to this one.
    pub fn right_of(&self, namespace: &str, left: &Value) -> Option<&str> {
        let (right, _) = self.0.get(namespace)?.right_of.get(&left.to_string())?;
        Some(right)
    }

    pub fn is_matched_right(&self, namespace: &str, right: &Value) -> bool {
        self.0
            .get(namespace)
            .is_some_and(|s| s.left_of.contains_key(&right.to_string()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn matches_are_one_to_one_in_each_namespace() {
        let mut ids = Identities::default();
        let mut relate = |space: &str, a: i32, b: i32| {
            ids.relate(space, &json!(a), &json!(b), Strength::Seen)
                .is_ok()
        };
        assert!(relate("customer", 1, 10));
        assert!(relate("customer", 1, 10));
        assert!(
            !relate("customer", 1, 11),
            "one left value, two right values"
        );
        assert!(
            !relate("customer", 2, 10),
            "two left values, one right value"
        );
        assert!(relate("order", 1, 11), "another namespace");
    }
}
