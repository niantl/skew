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
