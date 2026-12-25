//! Helpers for tests that use real containers.

use std::path::Path;
use std::process::Command;

use super::compose::{self, Resolved};
use super::database::DatabaseHandle;
use super::session::Session;
use crate::scenario::{self, Scenario, Version};

pub fn stable(dir: &Path, change: impl FnOnce(&mut Scenario)) -> Session {
    stable_with(dir, change, |_| {})
}

pub fn stable_with(
    dir: &Path,
    change: impl FnOnce(&mut Scenario),
    change_services: impl FnOnce(&mut Resolved),
) -> Session {
    let file = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/fixtures/apps/stable/scenario.yaml"
    );
    let mut scenario = scenario::load(Path::new(file)).unwrap();
    change(&mut scenario);
    let mut services = compose::resolve(&scenario).unwrap();
    change_services(&mut services);
    Session::start(&scenario, services, dir).unwrap()
}

pub fn v1_database(s: &mut Session) -> DatabaseHandle {
    let mut databases = s.databases().unwrap();
    let template = databases.build_template(s, Version::V1).unwrap();
    databases.clone_from(&template).unwrap()
}

pub fn get(s: &Session, v: Version, path: &str) -> (u16, String) {
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .http_status_as_error(false)
        .proxy(None)
        .build()
        .into();
    let mut response = agent
        .get(format!("{}{path}", s.base_url(v)))
        .call()
        .unwrap();
    (
        response.status().as_u16(),
        response.body_mut().read_to_string().unwrap(),
    )
}

pub fn post_note(s: &Session, v: Version, text: &str) {
    let body = serde_json::json!({ "text": text }).to_string();
    let response = ureq::post(format!("{}/notes", s.base_url(v)))
        .send(body)
        .unwrap();
    assert_eq!(response.status().as_u16(), 201);
}

fn docker(args: &[&str]) -> String {
    let output = Command::new("docker").args(args).output().unwrap();
    assert!(
        output.status.success(),
        "{args:?}: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout).unwrap()
}

/// Looks by label with separate commands, so that it doesn't rely on the code being tested.
pub fn labelled(id: &str) -> Vec<String> {
    let filter = format!("label=dev.skew.run={id}");
    [
        docker(&["ps", "-a", "--filter", &filter, "--format", "{{.Names}}"]),
        docker(&[
            "network",
            "ls",
            "--filter",
            &filter,
            "--format",
            "{{.Name}}",
        ]),
        docker(&["volume", "ls", "--filter", &filter, "--format", "{{.Name}}"]),
        docker(&[
            "image",
            "ls",
            "--filter",
            &filter,
            "--format",
            "{{.Repository}}",
        ]),
    ]
    .iter()
    .flat_map(|text| text.lines().map(String::from))
    .collect()
}

/// A container that Skew must not touch. Removed at the end of the test.
pub struct Unrelated(pub String);

impl Unrelated {
    pub fn start(name: &str, options: &[&str]) -> Unrelated {
        let image = ["alpine:latest", "sleep", "600"];
        docker(&[&["run", "--detach", "--name", name], options, &image].concat());
        Unrelated(name.into())
    }

    pub fn is_running(&self) -> bool {
        docker(&["inspect", "--format", "{{.State.Running}}", &self.0]).trim() == "true"
    }
}

impl Drop for Unrelated {
    fn drop(&mut self) {
        let _ = Command::new("docker")
            .args(["rm", "--force", &self.0])
            .output();
    }
}
