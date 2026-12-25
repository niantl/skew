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
