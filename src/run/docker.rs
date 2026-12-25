//! Calls the `docker` command (ADR 004).

use std::collections::BTreeMap;
use std::os::unix::process::CommandExt;
use std::process::{Child, Command, Stdio};
use std::time::Duration;

use super::process::{self, CommandSpec, Output, ProcessError};
use super::{Failure, HarnessError};

/// Long enough for a slow Docker Desktop, short enough to notice that it hangs.
pub const QUICK: Duration = Duration::from_secs(60);
/// For creating things. The first ones after a build took over 60 s twice (docs/evidence/p7/review/lib.txt).
pub const CREATE: Duration = Duration::from_secs(180);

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

/// Starts `docker` and doesn't wait for it. Its output goes to a file.
pub fn start<S: AsRef<str>>(
    args: &[S],
    extra_env: &[(&str, &str)],
    log: std::fs::File,
) -> std::io::Result<Child> {
    let spec = spec(args, extra_env);
    Command::new(spec.program)
        .args(spec.args)
        .env_clear()
        .envs(spec.env)
        .stdin(Stdio::null())
        .stdout(log.try_clone()?)
        .stderr(log)
        .process_group(0)
        .spawn()
}

/// Runs `docker` and returns its result, whatever its exit code.
pub fn run<S: AsRef<str>>(
    args: &[S],
    extra_env: &[(&str, &str)],
    timeout: Duration,
) -> Result<Output, ProcessError> {
    process::run(&spec(args, extra_env), timeout)
}

fn spec<S: AsRef<str>>(args: &[S], extra_env: &[(&str, &str)]) -> CommandSpec {
    let mut env = environment();
    env.extend(
        extra_env
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string())),
    );
    CommandSpec {
        program: "docker".into(),
        args: args.iter().map(|a| a.as_ref().to_string()).collect(),
        env,
    }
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
