//! What makes two findings the same one (section 15.2 of the plan). It holds no raw values.

use std::fmt;

use serde::{Deserialize, Serialize};

use crate::compare::{DiffKind, RefPattern};
use crate::scenario::{OpId, Version};

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct Signature {
    pub op: OpId,
    /// List positions are written as `[*]`.
    pub path: String,
    pub kind: DiffKind,
    pub pattern: RefPattern,
    pub version: Version,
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
