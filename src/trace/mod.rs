//! What one run did and saw (section 18 of the plan).

pub mod redact;
pub mod store;

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::plan::RunPlan;
use crate::scenario::{OpId, TransitionId, Version};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Body {
    Empty,
    Json(Value),
    Text(String),
    Opaque { sha256: String, len: u64 },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OpOutcome {
    Response { status: u16, body: Body },
    AppCrashed { exit_code: i64 },
    NotExecuted { missing: String },
}

/// The request as it was sent, with captured values filled in.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SentRequest {
    pub method: String,
    pub path: String,
    pub json: Option<Value>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub headers: BTreeMap<String, String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Observation {
    pub op: OpId,
    pub version: Version,
    /// Missing if a value it needs was never captured.
    pub request: Option<SentRequest>,
    pub outcome: OpOutcome,
    /// Milliseconds since 1970, when the request was sent.
    pub sent_at_ms: u64,
    pub elapsed_ms: u64,
}

/// Why nothing can be concluded from a run.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, thiserror::Error)]
#[serde(rename_all = "snake_case")]
pub enum InvalidReason {
    #[error("no answer to '{}' within the time limit", op.0)]
    RequestTimeout { op: OpId },
    #[error("migration '{}' failed with exit code {exit_code}: {stderr}", transition.0)]
    MigrationFailed {
        transition: TransitionId,
        exit_code: i32,
        stderr: String,
    },
    #[error(
        "{version} changed the database schema while it started; run migrations as transitions"
    )]
    MigratesOnStartup { version: Version },
    #[error("probe '{}' changed the database; declare 'mutates: acknowledged' with a reason", op.0)]
    ProbeMutates { op: OpId },
    #[error("interrupted by the user")]
    Interrupted,
    /// Skew, Docker or the database failed.
    #[error("{0}")]
    Harness(String),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RunStatus {
    Valid,
    Invalid(InvalidReason),
}

/// One timed step, such as `clone` or `start`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Timing {
    pub stage: String,
    pub ms: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Trace {
    pub plan: RunPlan,
    pub status: RunStatus,
    pub observations: Vec<Observation>,
    pub timings: Vec<Timing>,
    #[serde(default)]
    pub invariants: Vec<crate::invariant::Checked>,
    /// A migration that failed by itself, although it works without traffic (ADR 013). The run ended there.
    #[serde(default)]
    pub failed_migration: Option<TransitionId>,
    /// Captured values marked `secret`. They exist only in memory.
    #[serde(skip)]
    pub secrets: Vec<String>,
}

impl Trace {
    pub fn new(plan: &RunPlan) -> Trace {
        Trace {
            plan: plan.clone(),
            status: RunStatus::Valid,
            observations: Vec::new(),
            timings: Vec::new(),
            invariants: Vec::new(),
            failed_migration: None,
            secrets: Vec::new(),
        }
    }

    pub fn is_valid(&self) -> bool {
        self.status == RunStatus::Valid
    }

    pub fn of(&self, op: &OpId) -> Option<&Observation> {
        self.observations.iter().find(|o| o.op == *op)
    }
}
