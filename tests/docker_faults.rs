//! P2-T7: whatever breaks, Skew must say so. None of these may ever look like a clean result.
#![cfg(feature = "docker-tests")]

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

const SKEW: &str = env!("CARGO_BIN_EXE_skew");
const SCHEDULE: &str = "!start_v2 !change act@v2 !stop_v1";
const CLEAN: &str = "NO_VIOLATION_FOUND";

struct Case {
    dir: tempfile::TempDir,
    env: Vec<(&'static str, &'static str)>,
}

struct Result {
    code: Option<i32>,
    text: String,
}

impl Case {
    /// The fixture with these words replaced in its scenario.
    fn new(changes: &[(&str, &str)]) -> Case {
        let dir = tempfile::tempdir().unwrap();
        let from = concat!(env!("CARGO_MANIFEST_DIR"), "/fixtures/controls/faults/.");
        let copied = Command::new("cp")
            .args(["-r", from])
            .arg(dir.path())
            .status()
            .unwrap();
        assert!(copied.success());
        let file = dir.path().join("scenario.yaml");
        let mut text = std::fs::read_to_string(&file).unwrap();
        for (old, new) in changes {
            assert!(text.contains(old), "{old}");
            text = text.replace(old, new);
        }
        std::fs::write(file, text).unwrap();
        Case { dir, env: vec![] }
    }

    /// Runs the check. `disturb` gets the run's folder, once there is one, and the run's ID.
    fn check(&self, disturb: impl FnOnce(&Path, &str)) -> Result {
        let mut skew = Command::new(SKEW);
        skew.args(["check", "scenario.yaml", "--schedule", SCHEDULE])
            .current_dir(self.dir.path())
            .envs(self.env.iter().copied())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        let mut child = skew.spawn().unwrap();
        while self.run().is_none() && child.try_wait().unwrap().is_none() {
            std::thread::sleep(Duration::from_millis(20));
        }
        if let Some(run) = self.run() {
            disturb(&run, run.file_name().unwrap().to_str().unwrap());
        }
        let output = child.wait_with_output().unwrap();
        let text = String::from_utf8([output.stdout, output.stderr].concat()).unwrap();
        println!("{text}");
        Result {
            code: output.status.code(),
            text,
        }
    }

    fn run(&self) -> Option<PathBuf> {
        let mut runs = std::fs::read_dir(self.dir.path().join(".skew/runs")).ok()?;
        Some(runs.next()?.unwrap().path())
    }

    fn expect(&self, code: i32, says: &str, disturb: impl FnOnce(&Path, &str)) {
        let result = self.check(disturb);
        assert_eq!(result.code, Some(code));
        assert!(
            result.text.contains(says),
            "the output doesn't say '{says}'"
        );
        assert!(!result.text.contains(CLEAN));
    }
}

fn docker(args: &[&str]) -> String {
    let output = Command::new("docker").args(args).output().unwrap();
    String::from_utf8_lossy(&output.stdout).into_owned()
}

fn wait_until(what: &str, mut done: impl FnMut() -> bool) {
    let start = Instant::now();
    while !done() {
        assert!(
            start.elapsed() < Duration::from_secs(300),
            "never happened: {what}"
        );
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// Waits until the setup request was answered. The slow request follows at once.
fn during_a_request(id: &str) {
    let app = format!("skew-{id}-app-v1");
    wait_until("the setup is done", || {
        let logs = Command::new("docker")
            .args(["container", "logs", &app])
            .output()
            .unwrap();
        String::from_utf8_lossy(&logs.stderr).contains("POST /items")
    });
    std::thread::sleep(Duration::from_secs(1));
}

/// Waits until all references are done, so that the schedule is running.
fn during_the_schedule(run: &Path, id: &str) {
    wait_until("the references are done", || {
        run.join("traces/00008.json").exists()
    });
    let app = format!("skew-{id}-app-v2");
    wait_until("V2 runs", || {
        docker(&["container", "ls", "--format", "{{.Names}}"]).contains(&app)
    });
}

#[test]
fn control_without_a_fault_is_clean() {
    let result = Case::new(&[]).check(|_, _| {});
    assert_eq!(result.code, Some(0));
    assert!(result.text.contains(CLEAN));
}

#[test]
fn app_killed_from_outside_during_a_request() {
    Case::new(&[("/act", "/slow")]).expect(4, "killed by signal 9", |_, id| {
        during_a_request(id);
        docker(&["container", "kill", &format!("skew-{id}-app-v1")]);
    });
}

#[test]
fn app_over_its_memory_limit() {
    Case::new(&[("/act", "/hog")]).expect(4, "memory limit", |_, _| {});
}

#[test]
fn postgres_stopped_during_a_schedule() {
    Case::new(&[]).expect(4, "INVALID RUN", |run, id| {
        during_the_schedule(run, id);
        docker(&["container", "stop", "--time", "0", &format!("skew-{id}-db")]);
    });
}

#[test]
fn docker_unavailable_at_the_start() {
    let mut case = Case::new(&[]);
    case.env = vec![("DOCKER_HOST", "tcp://127.0.0.1:1")];
    case.expect(4, "error", |_, _| {});
}

#[test]
fn forwarder_stopped() {
    Case::new(&[("/act", "/slow")]).expect(4, "the app is still running", |_, id| {
        during_a_request(id);
        docker(&[
            "container",
            "stop",
            "--time",
            "0",
            &format!("skew-{id}-fwd-v1"),
        ]);
    });
}

#[test]
fn request_timeout_is_inconclusive() {
    Case::new(&[("/act", "/slow"), ("request_ms: 15000", "request_ms: 3000")]).expect(
        2,
        "time limit",
        |_, _| {},
    );
}

#[test]
fn readiness_never_reached() {
    Case::new(&[
        ("path: /health, status: 200", "path: /health, status: 299"),
        ("ready_ms: 60000", "ready_ms: 8000"),
    ])
    .expect(4, "ready", |_, _| {});
}

#[test]
fn migration_that_always_fails_is_the_scenarios_fault() {
    Case::new(&[("\"change\"]", "\"fail\"]")]).expect(3, "this migration always fails", |_, _| {});
}

#[test]
fn migration_hangs() {
    Case::new(&[
        ("\"change\"]", "\"hang\"]"),
        ("migrate_ms: 60000", "migrate_ms: 25000"),
    ])
    .expect(4, "no result after", |_, _| {});
}

#[test]
fn trace_folder_not_writable() {
    use std::os::unix::fs::PermissionsExt;
    Case::new(&[]).expect(4, "ermission denied", |run, _| {
        let traces = run.join("traces");
        wait_until("there is a trace folder", || traces.exists());
        std::fs::set_permissions(traces, std::fs::Permissions::from_mode(0o500)).unwrap();
    });
}

#[test]
fn cleanup_fails_after_a_clean_result() {
    let case = Case::new(&[]);
    let mut other = String::new();
    case.expect(4, "edge", |run, id| {
        during_the_schedule(run, id);
        other = format!("unrelated-{id}");
        docker(&[
            "run",
            "--detach",
            "--name",
            &other,
            "--network",
            &format!("skew-{id}-edge"),
            "alpine:latest",
            "sleep",
            "600",
        ]);
    });
    docker(&["container", "rm", "--force", &other]);
    let clean = Command::new(SKEW)
        .args(["clean", "--apply"])
        .current_dir(case.dir.path())
        .status()
        .unwrap();
    assert!(clean.success());
}
