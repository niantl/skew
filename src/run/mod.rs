//! Everything that touches Docker, processes and databases.

pub mod clean;
pub mod compose;
pub mod database;
pub mod docker;
pub mod execute;
pub mod http;
pub mod journal;
pub mod pool;
pub mod process;
mod reuse;
pub mod session;
#[cfg(all(test, feature = "docker-tests"))]
mod testing;

use std::io::Read;
use std::time::Duration;

use crate::explore::Tables;
use crate::plan::RunPlan;
use crate::scenario::Scenario;
use crate::trace::Trace;
use journal::JournalError;

/// Runs plans. Attribution and minimization are tested with another one that needs no Docker.
pub trait Execute {
    /// Returns a trace even when something fails, so that a failure can't be lost.
    fn execute(&mut self, s: &Scenario, plan: &RunPlan) -> Trace;

    /// Runs plans until `each` returns `false`. `each` gets the traces in the order of the plans.
    fn execute_all(
        &mut self,
        s: &Scenario,
        plans: &[RunPlan],
        each: &mut dyn FnMut(Trace) -> bool,
    ) {
        for plan in plans {
            if !each(self.execute(s, plan)) {
                break;
            }
        }
    }

    /// Whether an app that can't diverge passes the no-transition check here.
    fn self_test(&mut self) -> Result<bool, String>;

    /// Runs a plan once more and returns what is in the database at its end.
    fn tables(&mut self, s: &Scenario, plan: &RunPlan) -> Result<Tables, String>;
}

pub const OWNER_LABEL: &str = "dev.skew.owner";
pub const OWNER: &str = "skew";
pub const RUN_LABEL: &str = "dev.skew.run";

/// Identifies one run. Its resources carry the ID in their name and labels, its databases the token.
#[derive(Debug, Clone)]
pub struct RunIdentity {
    pub id: String,
    pub token: String,
}

impl RunIdentity {
    pub fn random() -> std::io::Result<RunIdentity> {
        Ok(RunIdentity {
            id: random_hex(4)?,
            token: random_hex(16)?,
        })
    }

    /// The name of a container, network, volume or image of this run.
    pub fn name(&self, part: &str) -> String {
        format!("skew-{}-{part}", self.id)
    }

    /// A name inside the run's network. `.internal` is reserved, so outside DNS never answers for it.
    pub fn host(&self, part: &str) -> String {
        format!("{part}.skew-{}.internal", self.id)
    }

    pub fn labels(&self) -> [String; 4] {
        [
            "--label".into(),
            format!("{OWNER_LABEL}={OWNER}"),
            "--label".into(),
            format!("{RUN_LABEL}={}", self.id),
        ]
    }
}

pub fn random_hex(bytes: usize) -> std::io::Result<String> {
    let mut buffer = vec![0; bytes];
    std::fs::File::open("/dev/urandom")?.read_exact(&mut buffer)?;
    Ok(buffer.iter().map(|b| format!("{b:02x}")).collect())
}

/// A failure of Skew or its environment. It never says anything about the app under test.
#[derive(Debug, thiserror::Error)]
#[error("{stage} ({resource}): {failure}")]
pub struct HarnessError {
    pub stage: &'static str,
    pub resource: String,
    pub failure: Failure,
}

#[derive(Debug, thiserror::Error)]
pub enum Failure {
    #[error("{0}")]
    Failed(String),
    #[error("no result after {0:?}")]
    TimedOut(Duration),
    #[error("not removed: its labels say '{found}', not this run")]
    NotOwned { found: String },
    #[error("the network is not isolated: {0}")]
    NotIsolated(String),
    #[error("the app stopped with exit code {code} before it was ready{}\n{log}", if *.oom { " (out of memory)" } else { "" })]
    AppExited { code: i64, oom: bool, log: String },
    #[error("the app did not answer as ready within {after:?}; last result: {last}")]
    NotReady { after: Duration, last: String },
    #[error(transparent)]
    Journal(#[from] JournalError),
}

impl HarnessError {
    pub fn new(
        stage: &'static str,
        resource: impl Into<String>,
        failure: impl Into<Failure>,
    ) -> HarnessError {
        HarnessError {
            stage,
            resource: resource.into(),
            failure: failure.into(),
        }
    }

    pub fn failed(
        stage: &'static str,
        resource: impl Into<String>,
        detail: impl ToString,
    ) -> HarnessError {
        HarnessError::new(stage, resource, Failure::Failed(detail.to_string()))
    }
}
