//! The scenario file (section 17 of the plan): its types, and loading them safely.

mod load;
mod validate;

pub use load::{ScenarioError, load};

use std::collections::BTreeMap;
use std::fmt;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(transparent)]
pub struct OpId(pub String);

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(transparent)]
pub struct TransitionId(pub String);

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Version {
    V1,
    V2,
}

impl Version {
    pub fn other(self) -> Version {
        match self {
            Version::V1 => Version::V2,
            Version::V2 => Version::V1,
        }
    }
}

impl fmt::Display for Version {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Version::V1 => "v1",
            Version::V2 => "v2",
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Outcome {
    Complete,
    Abort,
}

/// One value for each version.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PerVersion<T> {
    pub v1: T,
    pub v2: T,
}

impl<T> PerVersion<T> {
    pub fn get(&self, version: Version) -> &T {
        match version {
            Version::V1 => &self.v1,
            Version::V2 => &self.v2,
        }
    }

    pub fn get_mut(&mut self, version: Version) -> &mut T {
        match version {
            Version::V1 => &mut self.v1,
            Version::V2 => &mut self.v2,
        }
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct App {
    pub service: String,
    pub port: u16,
    pub ready: Ready,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Ready {
    pub path: String,
    pub status: u16,
}

/// A command run in a new container of a Compose service.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ServiceCommand {
    pub service: String,
    pub command: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TransitionKind {
    Migrate(ServiceCommand),
    Start(Version),
    Stop(Version),
}

#[derive(Debug, Clone)]
pub struct Transition {
    pub id: TransitionId,
    pub kind: TransitionKind,
    pub after: Vec<TransitionId>,
}

impl Transition {
    /// An abort stops V2 where a completed rollout would stop V1.
    pub fn kind_for(&self, outcome: Outcome) -> TransitionKind {
        match (outcome, &self.kind) {
            (Outcome::Abort, TransitionKind::Stop(Version::V1)) => {
                TransitionKind::Stop(Version::V2)
            }
            (_, kind) => kind.clone(),
        }
    }
}

#[derive(Debug, Clone)]
pub struct Rollout {
    pub outcomes: Vec<Outcome>,
    pub transitions: Vec<Transition>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Request {
    pub method: String,
    pub path: String,
    pub json: Option<Value>,
    #[serde(default)]
    pub headers: BTreeMap<String, String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Capture {
    /// Exactly one of `path`, `header` and `cookie` says where the value is.
    pub path: Option<String>,
    pub header: Option<String>,
    pub cookie: Option<String>,
    pub identity: Option<String>,
    secret: Option<bool>,
}

impl Capture {
    /// What comes from a header is a secret unless the file says otherwise.
    pub fn is_secret(&self) -> bool {
        self.secret.unwrap_or(self.path.is_none())
    }
}

/// A service that both versions need, such as a cache. It is new in every schedule, and reached by its name.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Support {
    /// Runs in the container until it succeeds.
    pub ready: Vec<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Operation {
    pub id: OpId,
    pub request: Request,
    #[serde(default)]
    pub capture: BTreeMap<String, Capture>,
    #[serde(default)]
    pub variants: BTreeMap<Version, Request>,
    /// Versions that support the operation. `None` means both.
    pub only: Option<Vec<Version>>,
    #[serde(default)]
    pub observational: bool,
    /// For a probe that is known to change data. It needs a reason.
    pub mutates: Option<Mutates>,
    pub reason: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Mutates {
    Acknowledged,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Compare {
    #[serde(default)]
    pub rules: Vec<Rule>,
}

/// A rule as written in the file. `compare::rules::parse` checks it.
#[derive(Debug, Clone, Deserialize)]
pub struct Rule {
    pub op: String,
    pub path: String,
    #[serde(flatten)]
    pub settings: BTreeMap<String, Value>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Invariant {
    pub id: String,
    pub sql: String,
    /// A transition ID, or `start`.
    pub valid_from: String,
    /// Checks it after every step, not only at the end.
    #[serde(default)]
    pub every_step: bool,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct Limits {
    pub request_ms: u64,
    pub ready_ms: u64,
    pub migrate_ms: u64,
    pub memory_mb: u64,
    pub cpus: u32,
}

impl Default for Limits {
    fn default() -> Self {
        Limits {
            request_ms: 5_000,
            ready_ms: 30_000,
            migrate_ms: 60_000,
            memory_mb: 512,
            cpus: 1,
        }
    }
}

#[derive(Debug, Clone)]
pub struct Scenario {
    pub name: String,
    /// The folder that holds the scenario file. Nothing outside it may be used.
    pub folder: PathBuf,
    pub compose: PathBuf,
    pub versions: PerVersion<App>,
    pub schema: PerVersion<ServiceCommand>,
    pub support_services: BTreeMap<String, Support>,
    pub rollout: Rollout,
    pub setup: Vec<Operation>,
    pub operations: Vec<Operation>,
    pub probes: Vec<Operation>,
    /// What `compare` declares, in the order of the file.
    pub rules: Vec<crate::compare::rules::Rule>,
    pub invariants: Vec<Invariant>,
    pub limits: Limits,
}

impl Operation {
    pub fn supports(&self, version: Version) -> bool {
        self.only
            .as_ref()
            .is_none_or(|only| only.contains(&version))
    }

    pub fn request_for(&self, version: Version) -> &Request {
        self.variants.get(&version).unwrap_or(&self.request)
    }
}

impl Scenario {
    /// Setup, explored operations and probes, in the order they run.
    pub fn all_operations(&self) -> impl Iterator<Item = &Operation> {
        self.setup
            .iter()
            .chain(&self.operations)
            .chain(&self.probes)
    }

    pub fn operation(&self, id: &OpId) -> Option<&Operation> {
        self.all_operations().find(|o| o.id == *id)
    }

    pub fn transition(&self, id: &TransitionId) -> Option<&Transition> {
        self.rollout.transitions.iter().find(|t| t.id == *id)
    }
}

#[cfg(test)]
pub mod testing {
    use super::*;

    pub fn example() -> Scenario {
        let file = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/tests/data/example/scenario.yaml"
        );
        load(std::path::Path::new(file)).unwrap()
    }

    /// The example with this many explored operations, `o1`, `o2` and so on.
    pub fn with_operations(count: usize) -> Scenario {
        let mut s = example();
        let read = s.operations.remove(1);
        s.operations = (1..=count)
            .map(|n| Operation {
                id: OpId(format!("o{n}")),
                ..read.clone()
            })
            .collect();
        s
    }
}
