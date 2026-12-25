//! `skew up` and `skew clean` as real processes, stopped in every way a user or the system can stop them.
#![cfg(feature = "docker-tests")]

use std::io::{BufRead, BufReader};
use std::path::Path;
use std::process::{Child, ChildStdout, Command, Stdio};

const SKEW: &str = env!("CARGO_BIN_EXE_skew");

struct Up {
    process: Child,
    output: BufReader<ChildStdout>,
}

impl Up {
    fn start(dir: &Path) -> Up {
        let scenario = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/fixtures/apps/stable/scenario.yaml"
        );
        let mut process = Command::new(SKEW)
            .args(["up", scenario])
            .current_dir(dir)
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let output = BufReader::new(process.stdout.take().unwrap());
        Up { process, output }
    }

    /// The rest of the first line that starts with this.
    fn wait_for(&mut self, start: &str) -> String {
        let mut line = String::new();
        while self.output.read_line(&mut line).unwrap() > 0 {
            if let Some(rest) = line.strip_prefix(start) {
                return rest.trim().to_string();
            }
            line.clear();
        }
        panic!("skew ended without saying '{start}'");
    }

    fn signal(&mut self, name: &str) -> std::process::ExitStatus {
        let pid = self.process.id().to_string();
        assert!(
            Command::new("kill")
                .args([name, &pid])
                .status()
                .unwrap()
                .success()
        );
        self.process.wait().unwrap()
    }
}

fn clean(dir: &Path, args: &[&str]) -> String {
    let output = Command::new(SKEW)
        .arg("clean")
        .args(args)
        .current_dir(dir)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout).unwrap()
}

fn labelled(id: &str) -> usize {
    let filter = format!("label=dev.skew.run={id}");
    [
        &["ps", "-aq"][..],
        &["network", "ls", "-q"],
        &["volume", "ls", "-q"],
        &["image", "ls", "-q"],
    ]
    .iter()
    .map(|args| {
        let output = Command::new("docker")
            .args(*args)
            .args(["--filter", &filter])
            .output()
            .unwrap();
        assert!(output.status.success());
        output.stdout.iter().filter(|b| **b == b'\n').count()
    })
    .sum()
}

fn run_id(dir: &Path) -> String {
    let mut runs = std::fs::read_dir(dir.join(".skew/runs")).unwrap();
    runs.next()
        .unwrap()
        .unwrap()
        .file_name()
        .into_string()
        .unwrap()
}

fn answers(url: &str) -> bool {
    ureq::get(format!("{url}/health")).call().is_ok()
}

#[test]
fn a_running_run_is_skipped_and_a_killed_one_is_cleaned() {
    let dir = tempfile::tempdir().unwrap();
    let mut up = Up::start(dir.path());
    let id = up.wait_for("run ");
    let ready = up.wait_for("ready at ");
    let url = ready.split(' ').next().unwrap();
    assert!(answers(url));
    assert_eq!(
        clean(dir.path(), &["--apply"]),
        format!("{id}: in use, skipped\n")
    );
    assert!(answers(url));

    up.signal("-KILL");
    let before = labelled(&id);
    assert!(before >= 8, "{before}");
    assert!(clean(dir.path(), &[]).starts_with(&format!("{id}: ")));
    assert_eq!(labelled(&id), before, "listing must not remove anything");
    assert!(clean(dir.path(), &["--apply"]).starts_with(&format!("{id}: removed ")));
    assert_eq!(labelled(&id), 0);
    assert_eq!(clean(dir.path(), &["--apply"]), "nothing left behind\n");
}

#[test]
fn a_run_killed_while_docker_is_creating_is_cleaned() {
    let dir = tempfile::tempdir().unwrap();
    let mut up = Up::start(dir.path());
    up.wait_for("starting ");
    let journal = || {
        let runs = std::fs::read_dir(dir.path().join(".skew/runs")).ok()?;
        let run = runs.flatten().next()?;
        std::fs::read_to_string(run.path().join("journal.jsonl")).ok()
    };
    while !journal().is_some_and(|text| text.contains("-probe")) {
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    // The containers are now being created by `docker` commands that outlive Skew.
    up.signal("-KILL");
    let id = run_id(dir.path());
    assert!(clean(dir.path(), &["--apply"]).starts_with(&format!("{id}: removed ")));
    assert_eq!(labelled(&id), 0);
    std::thread::sleep(std::time::Duration::from_secs(10));
    assert_eq!(labelled(&id), 0, "something was created after cleaning");
}

#[test]
fn one_interrupt_cleans_up() {
    let dir = tempfile::tempdir().unwrap();
    let mut up = Up::start(dir.path());
    let id = up.wait_for("run ");
    up.wait_for("ready at ");
    assert!(up.signal("-INT").success());
    assert_eq!(labelled(&id), 0);
    assert_eq!(clean(dir.path(), &[]), "nothing left behind\n");
}
