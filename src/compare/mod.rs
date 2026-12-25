//! Compares what a run saw with its references (section 13 of the plan). Pure: no Docker, no clock.

pub mod diff;
pub mod identity;
pub mod judge;
pub mod path;
pub mod rules;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::signature::Signature;
use path::JsonPath;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DiffKind {
    Status,
    Missing,
    Extra,
    Type,
    Value,
    Order,
    Identity,
    Crash,
    Invariant,
    Migration,
}

/// `left` is what was expected, `right` what was seen.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Difference {
    pub path: JsonPath,
    pub kind: DiffKind,
    pub left: Option<Value>,
    pub right: Option<Value>,
    /// What a rule found wrong, in words.
    pub note: Option<String>,
}

/// How the references relate to what was seen.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RefPattern {
    RefsAgree,
    BrokeExpected,
    MatchesOther,
    MatchesNeither,
    SingleReference,
    /// An invariant needs none.
    NoReference,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum Class {
    InvariantViolation,
    BehavioralDivergence,
    VersionDifference,
    ExpectedDifference,
    Inconclusive,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Finding {
    pub class: Class,
    pub signature: Signature,
    /// An earlier operation in the same run had already diverged.
    pub downstream: bool,
    pub expected: Option<Value>,
    pub actual: Option<Value>,
    /// Why nothing can be concluded, or which rule applied.
    pub note: Option<String>,
}
