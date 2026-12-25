//! Runs one external command with a time limit. Nothing is inherited from Skew's own environment.

use std::collections::BTreeMap;
use std::io::Read;
use std::os::unix::process::CommandExt;
use std::process::{Command, Stdio};
use std::sync::mpsc::{Receiver, channel};
use std::time::{Duration, Instant};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommandSpec {
    pub program: String,
    pub args: Vec<String>,
    pub env: BTreeMap<String, String>,
}

#[derive(Debug)]
pub struct Output {
    /// `None` when the command was ended by a signal.
    pub code: Option<i32>,
    pub stdout: String,
    pub stderr: String,
    pub elapsed: Duration,
}

#[derive(Debug, thiserror::Error)]
pub enum ProcessError {
    #[error("program not found: {0}")]
    NotFound(String),
    #[error("no result after {after:?}")]
    TimedOut { after: Duration },
    #[error("could not run the command: {0}")]
    Io(#[from] std::io::Error),
}

const MAX_OUTPUT: usize = 16 << 20;
const TRUNCATED: &str = "\n[output cut by skew]";

/// Runs the command to its end, or kills it and every process it started when the time is up.
pub fn run(spec: &CommandSpec, timeout: Duration) -> Result<Output, ProcessError> {
    let start = Instant::now();
    let mut child = Command::new(&spec.program)
        .args(&spec.args)
        .env_clear()
        .envs(&spec.env)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .process_group(0)
        .spawn()
        .map_err(|e| match e.kind() {
            std::io::ErrorKind::NotFound => ProcessError::NotFound(spec.program.clone()),
            _ => ProcessError::Io(e),
        })?;
    let stdout = read_in_background(child.stdout.take());
    let stderr = read_in_background(child.stderr.take());

    let result = (|| {
        let status = loop {
            if let Some(status) = child.try_wait()? {
                break status;
            }
            if start.elapsed() >= timeout {
                return Err(ProcessError::TimedOut { after: timeout });
            }
            std::thread::sleep(Duration::from_millis(10));
        };
        // A process left in the background can hold the output open, so this wait is limited too.
        let collect = |stream: Receiver<std::io::Result<String>>| {
            let left = timeout.saturating_sub(start.elapsed());
            match stream.recv_timeout(left.max(Duration::from_millis(100))) {
                Ok(text) => Ok(text?),
                Err(_) => Err(ProcessError::TimedOut { after: timeout }),
            }
        };
        Ok(Output {
            code: status.code(),
            stdout: collect(stdout)?,
            stderr: collect(stderr)?,
            elapsed: start.elapsed(),
        })
    })();
    if result.is_err() {
        kill_group(child.id());
        let _ = child.wait();
    }
    result
}

/// The child leads its own process group, so this also reaches the processes it started.
fn kill_group(leader: u32) {
    let _ = Command::new("kill")
        .args(["-KILL", "--", &format!("-{leader}")])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
}

fn read_in_background(
    stream: Option<impl Read + Send + 'static>,
) -> Receiver<std::io::Result<String>> {
    let (sender, receiver) = channel();
    std::thread::spawn(move || {
        let _ = sender.send(stream.map_or(Ok(String::new()), read_limited));
    });
    receiver
}

fn read_limited(mut stream: impl Read) -> std::io::Result<String> {
    let mut bytes = Vec::new();
    stream
        .by_ref()
        .take(MAX_OUTPUT as u64)
        .read_to_end(&mut bytes)?;
    // Keep reading, or the command would block on a full pipe.
    let dropped = std::io::copy(&mut stream, &mut std::io::sink())?;
    let mut text = String::from_utf8_lossy(&bytes).into_owned();
    if dropped > 0 {
        text.push_str(TRUNCATED);
    }
    Ok(text)
}

#[cfg(test)]
mod tests {
    use super::*;

    const LONG: Duration = Duration::from_secs(20);

    fn command(program: &str, args: &[&str]) -> CommandSpec {
        CommandSpec {
            program: program.into(),
            args: args.iter().map(|a| a.to_string()).collect(),
            env: BTreeMap::new(),
        }
    }

    fn sh(script: &str) -> CommandSpec {
        command("sh", &["-c", script])
    }

    fn is_running(pid: &str) -> bool {
        // A killed process may stay as a zombie until its parent collects it.
        std::fs::read_to_string(format!("/proc/{}/stat", pid.trim()))
            .is_ok_and(|stat| !stat.contains(") Z "))
    }

    #[test]
    fn exit_code_is_returned() {
        assert_eq!(run(&sh("exit 7"), LONG).unwrap().code, Some(7));
    }

    #[test]
    fn death_by_signal_has_no_exit_code() {
        assert_eq!(run(&sh("kill -9 $$"), LONG).unwrap().code, None);
    }

    #[test]
    fn timeout_kills_child() {
        let dir = tempfile::tempdir().unwrap();
        let pids = dir.path().join("pids");
        // The shell and a grandchild: both must be gone.
        let script = format!(
            "sleep 30 & echo $! > {0}; echo $$ >> {0}; wait",
            pids.display()
        );
        let start = Instant::now();
        let result = run(&sh(&script), Duration::from_millis(200));
        assert!(matches!(result, Err(ProcessError::TimedOut { .. })));
        assert!(start.elapsed() < Duration::from_secs(2));
        std::thread::sleep(Duration::from_millis(100));
        let pids = std::fs::read_to_string(pids).unwrap();
        assert_eq!(pids.lines().count(), 2);
        assert!(!pids.lines().any(is_running), "still running: {pids}");
    }

    #[test]
    fn background_child_holding_the_output_open_is_a_timeout() {
        let start = Instant::now();
        let result = run(&sh("sleep 30 & exit 0"), Duration::from_millis(300));
        assert!(matches!(result, Err(ProcessError::TimedOut { .. })));
        assert!(start.elapsed() < Duration::from_secs(2));
    }

    #[test]
    fn large_output_does_not_deadlock() {
        let script =
            "head -c 5000000 /dev/zero | tr '\\0' o; head -c 5000000 /dev/zero | tr '\\0' e >&2";
        let output = run(&sh(script), LONG).unwrap();
        assert_eq!(output.stdout.len(), 5_000_000);
        assert_eq!(output.stderr.len(), 5_000_000);
    }

    #[test]
    fn endless_output_is_cut_and_marked() {
        let script = format!("head -c {} /dev/zero | tr '\\0' x", MAX_OUTPUT + 1000);
        let output = run(&sh(&script), LONG).unwrap();
        assert!(output.stdout.len() < MAX_OUTPUT + 100);
        assert!(output.stdout.ends_with(TRUNCATED));
    }

    #[test]
    fn parent_environment_is_not_inherited() {
        assert!(std::env::var("CARGO_MANIFEST_DIR").is_ok());
        let mut spec = sh("echo \"[$CARGO_MANIFEST_DIR][$GIVEN]\"");
        spec.env.insert("GIVEN".into(), "yes".into());
        assert_eq!(run(&spec, LONG).unwrap().stdout, "[][yes]\n");
    }

    #[test]
    fn missing_program_is_not_found() {
        let result = run(&command("skew-no-such-program", &[]), LONG);
        assert!(matches!(result, Err(ProcessError::NotFound(p)) if p == "skew-no-such-program"));
    }

    #[test]
    fn shell_characters_are_literal() {
        let output = run(&command("printf", &["%s", "$(id) `id` ; *"]), LONG).unwrap();
        assert_eq!(output.stdout, "$(id) `id` ; *");
    }
}
