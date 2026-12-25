//! Traces on disk: one JSON file for each run plan, readable only by its owner.

use std::fs::{self, OpenOptions};
use std::io::Write;
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::{Trace, redact};

pub const FORMAT: u32 = 1;
pub const TOTAL_LIMIT: u64 = 1 << 30;

#[derive(Debug, thiserror::Error)]
pub enum StoreError {
    #[error("{}: {source}", path.display())]
    Io {
        path: PathBuf,
        source: std::io::Error,
    },
    #[error("{}: {problem}", path.display())]
    Format { path: PathBuf, problem: String },
    #[error("the traces of this run need more than {limit} bytes")]
    TooLarge { limit: u64 },
}

#[derive(Serialize, Deserialize)]
struct File {
    skew_trace: u32,
    /// How many places were redacted.
    redacted: usize,
    trace: Value,
}

pub struct Store {
    dir: PathBuf,
    count: u32,
    written: u64,
    limit: u64,
}

impl Store {
    pub fn create(dir: &Path, limit: u64) -> Result<Store, StoreError> {
        fs::DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(dir)
            .map_err(|source| StoreError::Io {
                path: dir.into(),
                source,
            })?;
        Ok(Store {
            dir: dir.into(),
            count: 0,
            written: 0,
            limit,
        })
    }

    pub fn save(&mut self, trace: &Trace) -> Result<PathBuf, StoreError> {
        self.count += 1;
        let path = self.dir.join(format!("{:05}.json", self.count));
        let io = |source| StoreError::Io {
            path: path.clone(),
            source,
        };
        let mut value = serde_json::to_value(trace).map_err(|e| io(e.into()))?;
        let redacted = redact::redact(&mut value, &trace.secrets);
        let file = File {
            skew_trace: FORMAT,
            redacted,
            trace: value,
        };
        let text = serde_json::to_vec(&file).map_err(|e| io(e.into()))?;
        self.written += text.len() as u64;
        if self.written > self.limit {
            return Err(StoreError::TooLarge { limit: self.limit });
        }
        write_private(&path, &text).map_err(io)?;
        Ok(path)
    }
}

/// Writes next to the file and then renames, so that nobody ever sees half a file.
pub fn write_private(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let temporary = path.with_extension("part");
    let mut file = OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .mode(0o600)
        .open(&temporary)?;
    file.write_all(bytes)?;
    file.sync_all()?;
    fs::rename(&temporary, path)
}

pub fn load(path: &Path) -> Result<Trace, StoreError> {
    let wrong = |problem: String| StoreError::Format {
        path: path.into(),
        problem,
    };
    let bytes = fs::read(path).map_err(|source| StoreError::Io {
        path: path.into(),
        source,
    })?;
    let file: File = serde_json::from_slice(&bytes).map_err(|e| wrong(e.to_string()))?;
    if file.skew_trace != FORMAT {
        return Err(wrong(format!(
            "format {}, but this Skew reads format {FORMAT}",
            file.skew_trace
        )));
    }
    serde_json::from_value(file.trace).map_err(|e| wrong(e.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::plan;
    use crate::scenario::testing::example;
    use crate::scenario::{OpId, Version};
    use crate::trace::{Body, Observation, OpOutcome, SentRequest, Timing};
    use serde_json::json;
    use std::os::unix::fs::PermissionsExt;

    fn trace(path: &str, sent: Value, body: Body) -> Trace {
        let mut trace = Trace::new(&plan::r1(&example()));
        trace.timings.push(Timing {
            stage: "clone".into(),
            ms: 5,
        });
        trace.observations.push(Observation {
            op: OpId("a".into()),
            version: Version::V1,
            request: Some(SentRequest {
                method: "POST".into(),
                path: path.into(),
                json: Some(sent),
                headers: Default::default(),
            }),
            outcome: OpOutcome::Response { status: 200, body },
            sent_at_ms: 1,
            elapsed_ms: 2,
        });
        trace
    }

    fn save(trace: &Trace) -> (PathBuf, tempfile::TempDir) {
        let dir = tempfile::tempdir().unwrap();
        let mut store = Store::create(&dir.path().join("traces"), TOTAL_LIMIT).unwrap();
        (store.save(trace).unwrap(), dir)
    }

    #[test]
    fn trace_round_trips() {
        let t = trace(
            "/x",
            json!({"a": [1, null, "b"]}),
            Body::Json(json!({"b": 1.50})),
        );
        let (path, _dir) = save(&t);
        assert_eq!(load(&path).unwrap(), t);
        assert_eq!(
            fs::metadata(&path).unwrap().permissions().mode() & 0o777,
            0o600
        );
    }

    #[test]
    fn numbers_survive_as_written() {
        let body: Value =
            serde_json::from_str(r#"{"n": 9007199254740993, "d": 1.0, "e": 1e400}"#).unwrap();
        let (path, _dir) = save(&trace("/x", json!(null), Body::Json(body)));
        let text = fs::read_to_string(path).unwrap();
        assert!(
            text.contains("9007199254740993") && text.contains("\"d\":1.0"),
            "{text}"
        );
    }

    #[test]
    fn authorization_is_never_written() {
        let body = json!({"Authorization": "Bearer abc123", "user": {"accessToken": "abc123", "name": "Ada"}});
        let (path, _dir) = save(&trace(
            "/x",
            json!({"password": "hunter2"}),
            Body::Json(body),
        ));
        let text = fs::read_to_string(path).unwrap();
        assert!(
            !text.contains("abc123") && !text.contains("hunter2"),
            "{text}"
        );
        assert!(
            text.contains("Ada") && text.contains("\"redacted\":3"),
            "{text}"
        );
    }

    #[test]
    fn secret_capture_is_never_written() {
        let secret = "s3cr/t \"x\"";
        let mut t = trace(
            "/a?s=s3cr%2Ft%20%22x%22",
            json!({"note": format!("it is {secret}")}),
            Body::Text(json!({"v": secret}).to_string()),
        );
        t.secrets = vec![secret.into(), "98765".into()];
        t.observations[0].outcome = OpOutcome::Response {
            status: 200,
            body: Body::Json(json!([98765, secret])),
        };
        let (path, _dir) = save(&t);
        let text = fs::read_to_string(path).unwrap();
        assert!(!text.contains("s3cr") && !text.contains("98765"), "{text}");
    }

    #[test]
    fn format_version_mismatch_is_refused() {
        let (path, _dir) = save(&trace("/x", json!(1), Body::Empty));
        let text = fs::read_to_string(&path)
            .unwrap()
            .replace("\"skew_trace\":1", "\"skew_trace\":2");
        fs::write(&path, text).unwrap();
        assert!(matches!(load(&path), Err(StoreError::Format { .. })));
    }

    #[test]
    fn trace_size_limit_is_enforced() {
        let dir = tempfile::tempdir().unwrap();
        let mut store = Store::create(dir.path(), 1500).unwrap();
        let t = trace("/x", json!("x".repeat(400)), Body::Empty);
        assert!(store.save(&t).is_ok());
        assert!(matches!(store.save(&t), Err(StoreError::TooLarge { .. })));
    }
}
