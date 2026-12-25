//! Calls the `docker` command (ADR 004).

use std::collections::BTreeMap;
use std::time::Duration;

use super::process::{self, CommandSpec, Output, ProcessError};
use super::{Failure, HarnessError};

/// Long enough for a slow Docker Desktop, short enough to notice that it hangs.
pub const QUICK: Duration = Duration::from_secs(60);

/// What the `docker` command itself needs. Nothing else from Skew's environment reaches it.
const NEEDED: [&str; 10] = [
    "PATH",
    "HOME",
    "DOCKER_HOST",
    "DOCKER_CONTEXT",
    "DOCKER_CONFIG",
    "DOCKER_TLS_VERIFY",
    "DOCKER_CERT_PATH",
    "XDG_RUNTIME_DIR",
    "WSL_INTEROP",
    "WSL_DISTRO_NAME",
];

fn environment() -> BTreeMap<String, String> {
    NEEDED
        .iter()
        .filter_map(|name| Some((name.to_string(), std::env::var(name).ok()?)))
        .collect()
}

/// Runs `docker` and returns its result, whatever its exit code.
pub fn run<S: AsRef<str>>(
    args: &[S],
    extra_env: &[(&str, &str)],
    timeout: Duration,
) -> Result<Output, ProcessError> {
    let mut env = environment();
    env.extend(
        extra_env
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string())),
    );
    let spec = CommandSpec {
        program: "docker".into(),
        args: args.iter().map(|a| a.as_ref().to_string()).collect(),
        env,
    };
    process::run(&spec, timeout)
}

/// Runs `docker` and returns its output. Any exit code but 0 is an error.
pub fn ok<S: AsRef<str>>(
    stage: &'static str,
    resource: &str,
    args: &[S],
    timeout: Duration,
) -> Result<String, HarnessError> {
    let output = run(args, &[], timeout).map_err(|e| error(stage, resource, e))?;
    match output.code {
        Some(0) => Ok(output.stdout),
        _ => Err(HarnessError::failed(stage, resource, output.stderr.trim())),
    }
}

pub fn error(stage: &'static str, resource: &str, e: ProcessError) -> HarnessError {
    match e {
        ProcessError::TimedOut { after } => {
            HarnessError::new(stage, resource, Failure::TimedOut(after))
        }
        other => HarnessError::failed(stage, resource, other),
    }
}
