use std::io::Read;
use std::path::{Path, PathBuf};

use serde::Deserialize;
use serde_json::Value;

use crate::compare::rules;

use super::*;

const MAX_FILE: u64 = 1 << 20;

#[derive(Debug, thiserror::Error)]
pub enum ScenarioError {
    #[error("cannot read {}: {source}", path.display())]
    Read {
        path: PathBuf,
        source: std::io::Error,
    },
    #[error("{} is larger than 1 MiB", .0.display())]
    TooLarge(PathBuf),
    #[error("{}: {problem}", path.display())]
    Syntax { path: PathBuf, problem: String },
    #[error("{field}: {problem}")]
    Invalid { field: String, problem: String },
}

pub(super) fn invalid(field: impl Into<String>, problem: impl Into<String>) -> ScenarioError {
    ScenarioError::Invalid {
        field: field.into(),
        problem: problem.into(),
    }
}

/// The file as written. `Scenario` is what is left after every check.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct File {
    skew: u32,
    name: String,
    compose: PathBuf,
    versions: PerVersion<App>,
    schema: PerVersion<ServiceCommand>,
    #[serde(default)]
    support_services: BTreeMap<String, Support>,
    rollout: RolloutFile,
    #[serde(default)]
    setup: Vec<Operation>,
    operations: Vec<Operation>,
    #[serde(default)]
    probes: Vec<Operation>,
    #[serde(default)]
    compare: Compare,
    #[serde(default)]
    invariants: Vec<Invariant>,
    #[serde(default)]
    limits: Limits,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RolloutFile {
    outcomes: Vec<Outcome>,
    transitions: Vec<TransitionFile>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct TransitionFile {
    id: TransitionId,
    kind: Kind,
    after: Option<Vec<TransitionId>>,
    service: Option<String>,
    command: Option<Vec<String>>,
    version: Option<Version>,
}

#[derive(Deserialize)]
#[serde(rename_all = "lowercase")]
enum Kind {
    Migrate,
    Start,
    Stop,
}

/// Reads and checks a scenario. Nothing is started or created.
pub fn load(path: &Path) -> Result<Scenario, ScenarioError> {
    let unreadable = |path: &Path, source| ScenarioError::Read {
        path: path.into(),
        source,
    };
    let path = path.canonicalize().map_err(|e| unreadable(path, e))?;
    if let Some(warning) = windows_mount_warning(&path) {
        eprintln!("warning: {warning}");
    }
    let file: File = parse(&path)?;
    if file.skew != 1 {
        return Err(invalid(
            "skew",
            format!("format version {} is not supported; use 1", file.skew),
        ));
    }

    let folder = path.parent().unwrap_or(Path::new("/")).to_path_buf();
    let compose = folder.join(&file.compose);
    let compose = compose
        .canonicalize()
        .map_err(|e| invalid("compose", format!("{}: {e}", compose.display())))?;
    if !compose.starts_with(&folder) {
        return Err(invalid(
            "compose",
            "the file is outside the scenario's folder",
        ));
    }
    let services: Value = parse(&compose)?;

    let operations = || {
        file.setup
            .iter()
            .chain(&file.operations)
            .chain(&file.probes)
    };
    let knows = |name: &str| operations().any(|o| o.id.0 == name);
    let rules = rules::parse(&file.compare.rules, knows)
        .map_err(|(n, problem)| invalid(format!("compare.rules[{n}]"), problem))?;

    let scenario = Scenario {
        name: file.name,
        folder,
        compose,
        versions: file.versions,
        schema: file.schema,
        rollout: rollout(file.rollout)?,
        setup: file.setup,
        operations: file.operations,
        probes: file.probes,
        rules,
        support_services: file.support_services,
        invariants: file.invariants,
        limits: file.limits,
    };
    validate::validate(&scenario, &services)?;
    Ok(scenario)
}

fn parse<T: serde::de::DeserializeOwned>(path: &Path) -> Result<T, ScenarioError> {
    let mut text = String::new();
    std::fs::File::open(path)
        .and_then(|f| f.take(MAX_FILE + 1).read_to_string(&mut text))
        .map_err(|source| ScenarioError::Read {
            path: path.into(),
            source,
        })?;
    if text.len() as u64 > MAX_FILE {
        return Err(ScenarioError::TooLarge(path.into()));
    }
    serde_saphyr::from_str(&text).map_err(|e| ScenarioError::Syntax {
        path: path.into(),
        problem: e.to_string(),
    })
}

fn rollout(file: RolloutFile) -> Result<Rollout, ScenarioError> {
    let mut transitions: Vec<Transition> = Vec::new();
    for t in file.transitions {
        let field = |name| format!("rollout.transitions.{}.{name}", t.id.0);
        let missing = |name| invalid(field(name), "is required for this kind");
        let unwanted = match t.kind {
            Kind::Migrate => t.version.is_some().then_some("version"),
            _ if t.service.is_some() => Some("service"),
            _ => t.command.is_some().then_some("command"),
        };
        if let Some(name) = unwanted {
            return Err(invalid(field(name), "does not belong to this kind"));
        }
        let version = || t.version.ok_or_else(|| missing("version"));
        let kind = match t.kind {
            Kind::Migrate => TransitionKind::Migrate(ServiceCommand {
                service: t.service.clone().ok_or_else(|| missing("service"))?,
                command: t.command.clone().ok_or_else(|| missing("command"))?,
            }),
            Kind::Start => TransitionKind::Start(version()?),
            Kind::Stop => TransitionKind::Stop(version()?),
        };
        // Without `after`, a transition follows the one before it.
        let previous = || transitions.last().map(|t| t.id.clone());
        let after = t
            .after
            .clone()
            .unwrap_or_else(|| previous().into_iter().collect());
        transitions.push(Transition {
            id: t.id,
            kind,
            after,
        });
    }
    Ok(Rollout {
        outcomes: file.outcomes,
        transitions,
    })
}

fn windows_mount_warning(path: &Path) -> Option<String> {
    path.starts_with("/mnt").then(|| {
        format!(
            "{} is on a Windows drive: builds will be slow and file permissions may not work",
            path.display()
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const EXAMPLE: &str = include_str!("../../tests/data/example/scenario.yaml");
    const COMPOSE: &str = include_str!("../../tests/data/example/compose.yaml");

    fn load_with(scenario: &str, compose: &str) -> Result<Scenario, ScenarioError> {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("compose.yaml"), compose).unwrap();
        let file = dir.path().join("scenario.yaml");
        std::fs::write(&file, scenario).unwrap();
        load(&file)
    }

    /// Changes one place in the example, and checks that the error mentions every given word.
    fn assert_rejected(from: &str, to: &str, words: &[&str]) {
        assert_eq!(EXAMPLE.matches(from).count(), 1, "not exactly once: {from}");
        let error = load_with(&EXAMPLE.replace(from, to), COMPOSE)
            .expect_err("the scenario should be rejected")
            .to_string();
        for word in words {
            assert!(error.contains(word), "{word:?} is not in: {error}");
        }
    }

    #[test]
    fn the_example_loads() {
        let s = load_with(EXAMPLE, COMPOSE).unwrap();
        assert_eq!(s.name, "address-jsonb");
        assert_eq!(s.versions.get(Version::V2).service, "app_v2");
        assert_eq!(s.rollout.outcomes, [Outcome::Complete, Outcome::Abort]);
        let backfill = &s.rollout.transitions[2];
        assert_eq!(backfill.after, [TransitionId("start_v2".into())]);
        assert!(s.rollout.transitions[0].after.is_empty());
        assert_eq!(s.setup[0].capture["customer"].path.as_deref(), Some("$.id"));
        assert_eq!(s.limits.request_ms, 5000);
    }

    #[test]
    fn the_fixtures_load() {
        for name in [
            "apps/stable/scenario",
            "dev/address/faulty",
            "dev/address/corrected",
        ] {
            let path = format!("{}/fixtures/{name}.yaml", env!("CARGO_MANIFEST_DIR"));
            load(Path::new(&path)).unwrap_or_else(|e| panic!("{name}: {e}"));
        }
    }

    #[test]
    fn unknown_field() {
        assert_rejected(
            "name: address-jsonb",
            "name: address-jsonb\ncolour: red",
            &["colour"],
        );
        assert_rejected("memory_mb: 512", "memory: 512", &["memory"]);
    }

    #[test]
    fn unknown_format_version() {
        assert_rejected("skew: 1", "skew: 2", &["skew", "2"]);
    }

    #[test]
    fn unsafe_name() {
        assert_rejected("name: address-jsonb", "name: \"../x\"", &["name"]);
    }

    #[test]
    fn duplicate_operation_id() {
        assert_rejected(
            "id: read-address",
            "id: create-customer",
            &["create-customer", "twice"],
        );
    }

    #[test]
    fn duplicate_transition_id() {
        assert_rejected("id: backfill", "id: expand", &["expand", "twice"]);
    }

    #[test]
    fn unknown_version() {
        assert_rejected(
            "kind: start,   version: v2",
            "kind: start, version: v3",
            &["v3"],
        );
    }

    #[test]
    fn after_names_a_missing_transition() {
        assert_rejected(
            "id: backfill,",
            "id: backfill, after: [nowhere],",
            &["backfill", "after", "nowhere"],
        );
    }

    #[test]
    fn cycle_in_after() {
        assert_rejected(
            "id: expand,",
            "id: expand, after: [stop_v1],",
            &["after", "cycle"],
        );
    }

    #[test]
    fn unknown_capture_in_a_path() {
        assert_rejected(
            "/customers/{customer}/address",
            "/customers/{client}/address",
            &["update-address", "client"],
        );
    }

    #[test]
    fn capture_used_before_it_is_made() {
        assert_rejected(
            "path: /customers,",
            "path: \"/customers/{customer}\",",
            &["create-customer", "customer", "before"],
        );
    }

    #[test]
    fn unclosed_brace_in_a_path() {
        assert_rejected(
            "/customers/{customer}/address",
            "/customers/{customer/address",
            &["update-address", "path"],
        );
    }

    #[test]
    fn request_path_must_stay_on_the_app() {
        assert_rejected(
            "path: /customers,",
            "path: \"http://example.com/\",",
            &["create-customer", "path"],
        );
        assert_rejected(
            "path: /health, status: 200 } }\n  v2",
            "path: \"@example.com\", status: 200 } }\n  v2",
            &["ready"],
        );
    }

    #[test]
    fn unknown_method() {
        assert_rejected("method: PUT", "method: FETCH", &["update-address", "FETCH"]);
    }

    #[test]
    fn command_given_as_a_string() {
        assert_rejected(
            r#"["python", "migrate.py", "expand"]"#,
            r#""python migrate.py expand""#,
            &["expand"],
        );
    }

    #[test]
    fn empty_command() {
        assert_rejected(
            r#"["python", "migrate.py", "expand"]"#,
            "[]",
            &["expand", "command"],
        );
    }

    #[test]
    fn fields_of_another_transition_kind() {
        assert_rejected(
            "kind: start,   version: v2",
            "kind: start, version: v2, service: app_v2",
            &["start_v2", "service"],
        );
        assert_rejected(
            "kind: stop,    version: v1",
            "kind: stop",
            &["stop_v1", "version"],
        );
    }

    #[test]
    fn database_url_set_by_the_scenario() {
        for environment in [
            "{ DATABASE_URL: x }",
            "[\"DATABASE_URL=x\"]",
            "[DATABASE_URL]",
        ] {
            let compose = format!("{COMPOSE}    environment: {environment}\n");
            let error = load_with(EXAMPLE, &compose).unwrap_err().to_string();
            assert!(
                error.contains("DATABASE_URL") && error.contains("app_v2"),
                "{error}"
            );
        }
    }

    #[test]
    fn service_missing_from_compose() {
        assert_rejected(
            "v1: { service: app_v1, port",
            "v1: { service: web, port",
            &["versions.v1.service", "web"],
        );
    }

    #[test]
    fn probe_that_changes_data_needs_a_reason() {
        let probe = "id: final-read\n    request: { method: GET";
        let post = "id: final-read\n    request: { method: POST";
        assert_rejected(probe, post, &["final-read", "observational"]);
        assert_rejected(
            probe,
            "id: final-read\n    observational: true\n    request: { method: POST",
            &["final-read", "reason"],
        );
        let allowed = EXAMPLE.replace(probe, "id: final-read\n    observational: true\n    reason: a search\n    request: { method: POST");
        load_with(&allowed, COMPOSE).unwrap();
    }

    #[test]
    fn stop_that_removes_the_last_version() {
        assert_rejected(
            "id: stop_v1, ",
            "id: stop_v1, after: [], ",
            &["stop_v1", "last"],
        );
    }

    #[test]
    fn start_of_a_running_version() {
        assert_rejected(
            "kind: start,   version: v2",
            "kind: start, version: v1",
            &["start_v2", "already"],
        );
    }

    #[test]
    fn abort_needs_a_stop_to_replace() {
        assert_rejected(
            "    - { id: stop_v1,  kind: stop,    version: v1 }\n",
            "",
            &["abort"],
        );
    }

    #[test]
    fn capture_path_syntax() {
        assert_rejected(
            "path: $.id, identity",
            "path: \"$..id\", identity",
            &["create-customer", "$..id"],
        );
    }

    #[test]
    fn unknown_rule() {
        assert_rejected(
            "timestamp: { not_before: run_start }",
            "fuzzy: true",
            &["fuzzy"],
        );
    }

    #[test]
    fn invariant_from_an_unknown_transition() {
        assert_rejected(
            "valid_from: start",
            "valid_from: later",
            &["one-address", "later"],
        );
    }

    #[test]
    fn zero_limit() {
        assert_rejected("request_ms: 5000", "request_ms: 0", &["request_ms"]);
    }

    #[test]
    fn compose_path_leaving_the_folder() {
        assert_rejected(
            "compose: compose.yaml",
            "compose: ../compose.yaml",
            &["compose"],
        );
        assert_rejected(
            "compose: compose.yaml",
            "compose: /etc/hostname",
            &["compose", "folder"],
        );
    }

    #[test]
    fn link_leaving_the_folder() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("scenario.yaml"), EXAMPLE).unwrap();
        std::os::unix::fs::symlink("/etc/hostname", dir.path().join("compose.yaml")).unwrap();
        let error = load(&dir.path().join("scenario.yaml"))
            .unwrap_err()
            .to_string();
        assert!(error.contains("folder"), "{error}");
    }

    #[test]
    fn file_over_one_mebibyte() {
        let large = format!("{EXAMPLE}\n# {}", "x".repeat(1 << 20));
        let error = load_with(&large, COMPOSE).unwrap_err().to_string();
        assert!(error.contains("1 MiB"), "{error}");
    }

    #[test]
    fn windows_mount_is_a_warning() {
        assert!(windows_mount_warning(Path::new("/mnt/c/work/scenario.yaml")).is_some());
        assert!(windows_mount_warning(Path::new("/home/me/scenario.yaml")).is_none());
    }
}
