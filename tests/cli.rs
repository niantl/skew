use std::os::unix::fs::PermissionsExt;

use assert_cmd::Command;

fn fixture(name: &str) -> String {
    format!("{}/fixtures/{name}", env!("CARGO_MANIFEST_DIR"))
}

/// Runs Skew with a `docker` that only records that it was called.
fn skew_with_fake_docker(args: &[&str]) -> (std::process::Output, bool) {
    let dir = tempfile::tempdir().unwrap();
    let calls = dir.path().join("calls");
    let docker = dir.path().join("docker");
    std::fs::write(
        &docker,
        format!("#!/bin/sh\necho \"$@\" >> {}\n", calls.display()),
    )
    .unwrap();
    std::fs::set_permissions(&docker, std::fs::Permissions::from_mode(0o755)).unwrap();
    let path = format!("{}:/usr/bin:/bin", dir.path().display());
    let output = Command::cargo_bin("skew")
        .unwrap()
        .args(args)
        .env("PATH", path)
        .output()
        .unwrap();
    (output, calls.exists())
}

#[test]
fn loading_creates_no_resources() {
    let (output, docker_called) =
        skew_with_fake_docker(&["validate", &fixture("dev/address/faulty.yaml")]);
    assert_eq!(output.status.code(), Some(0));
    assert!(String::from_utf8_lossy(&output.stdout).contains("address-faulty: valid"));
    assert!(!docker_called);
}

#[test]
fn invalid_scenario_exits_with_3() {
    let (output, _) = skew_with_fake_docker(&["validate", &fixture("dev/address/compose.yaml")]);
    assert_eq!(output.status.code(), Some(3));
}

#[test]
fn unknown_command_exits_with_3() {
    let (output, _) = skew_with_fake_docker(&["frobnicate"]);
    assert_eq!(output.status.code(), Some(3));
}

#[test]
fn help_exits_with_0() {
    let (output, _) = skew_with_fake_docker(&["--help"]);
    assert_eq!(output.status.code(), Some(0));
}

#[test]
fn forbidden_compose_setting_exits_with_3() {
    let dir = tempfile::tempdir().unwrap();
    for file in ["scenario.yaml", "compose.yaml"] {
        std::fs::copy(
            fixture(&format!("apps/stable/{file}")),
            dir.path().join(file),
        )
        .unwrap();
    }
    // The fake `docker` answers as `docker compose config` would for a privileged service.
    let docker = dir.path().join("docker");
    let script = r#"#!/bin/sh
echo '{"services": {"app": {"image": "x", "privileged": true}}}'
"#;
    std::fs::write(&docker, script).unwrap();
    std::fs::set_permissions(&docker, std::fs::Permissions::from_mode(0o755)).unwrap();
    let output = Command::cargo_bin("skew")
        .unwrap()
        .args(["up", "scenario.yaml"])
        .current_dir(dir.path())
        .env("PATH", format!("{}:/usr/bin:/bin", dir.path().display()))
        .output()
        .unwrap();
    let message = String::from_utf8_lossy(&output.stderr);
    assert!(message.contains("services.app.privileged"), "{message}");
    assert_eq!(output.status.code(), Some(3));
    assert!(!dir.path().join(".skew").exists());
}

#[test]
fn clean_without_runs_has_nothing_to_do() {
    let dir = tempfile::tempdir().unwrap();
    let output = Command::cargo_bin("skew")
        .unwrap()
        .args(["clean", "--apply"])
        .current_dir(dir.path())
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(0));
    assert_eq!(output.stdout, b"nothing left behind\n");
}

/// Docker's prune commands remove other projects' resources too, so Skew must never use one.
#[test]
fn no_source_file_contains_the_forbidden_word() {
    fn check(dir: &std::path::Path) -> usize {
        let entries = std::fs::read_dir(dir).unwrap().map(|e| e.unwrap().path());
        entries
            .map(|path| {
                if path.is_dir() {
                    return check(&path);
                }
                let text = std::fs::read_to_string(&path).unwrap();
                assert!(!text.contains("prune"), "{}", path.display());
                1
            })
            .sum()
    }
    assert!(
        check(std::path::Path::new(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/src"
        ))) > 10
    );
}

fn stderr_of(command: &mut Command) -> String {
    let output = command.output().unwrap();
    String::from_utf8_lossy(&output.stderr).into_owned()
}

#[test]
fn a_missing_file_is_explained_once() {
    let text = stderr_of(
        Command::cargo_bin("skew")
            .unwrap()
            .args(["check", "nofile.yaml"]),
    );
    assert!(text.contains("cannot read nofile.yaml"), "{text}");
    assert_eq!(text.matches("No such file").count(), 1, "{text}");
}

#[test]
fn missing_or_stopped_docker_comes_with_a_hint() {
    let dir = tempfile::tempdir().unwrap();
    let scenario = fixture("dev/address/faulty.yaml");
    let check = |path: &std::path::Path| {
        let mut skew = Command::cargo_bin("skew").unwrap();
        skew.args(["check", &scenario, "--max-schedules", "1"])
            .current_dir(&dir)
            .env("PATH", path);
        skew.output().unwrap()
    };
    let says = |output: &std::process::Output, hint: &str| {
        let text = String::from_utf8_lossy(&output.stderr);
        assert_eq!(output.status.code(), Some(4), "{text}");
        assert!(text.contains(hint), "{text}");
    };
    says(&check(dir.path()), "hint: install Docker");

    let docker = dir.path().join("docker");
    let script = "#!/bin/sh\necho 'Cannot connect to the Docker daemon at x' >&2\nexit 1\n";
    std::fs::write(&docker, script).unwrap();
    std::fs::set_permissions(&docker, std::fs::Permissions::from_mode(0o755)).unwrap();
    says(&check(dir.path()), "hint: start Docker");
}

#[test]
fn a_reader_that_stops_early_is_no_crash() {
    let mut skew = std::process::Command::new(env!("CARGO_BIN_EXE_skew"))
        .args([
            "plan",
            "--all",
            &fixture("dev/planted/late-backfill.faulty.yaml"),
        ])
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    drop(skew.stdout.take());
    let output = skew.wait_with_output().unwrap();
    assert_eq!(String::from_utf8_lossy(&output.stderr), "");
}
