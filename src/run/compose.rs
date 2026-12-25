//! Turns the user's Compose file into the few settings Skew allows (section 20.4 of the plan). Compose only
//! reads the file. Skew starts the containers itself with `docker run`, which was measured to be faster.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde_json::Value;

use super::{HarnessError, RunIdentity, docker};
use crate::scenario::{Limits, Scenario, TransitionKind};

#[derive(Debug, thiserror::Error)]
pub enum ComposeError {
    #[error("services.{service}.{field}: not allowed, because it could reach outside the run")]
    Forbidden { service: String, field: String },
    #[error("services.{service}: {problem}")]
    Unusable { service: String, problem: String },
    #[error(transparent)]
    Harness(#[from] HarnessError),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Source {
    Image(String),
    Build {
        context: PathBuf,
        dockerfile: PathBuf,
        args: BTreeMap<String, String>,
        target: Option<String>,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Service {
    pub source: Source,
    pub command: Option<Vec<String>>,
    pub entrypoint: Option<Vec<String>>,
    pub environment: BTreeMap<String, String>,
    pub working_dir: Option<String>,
    pub user: Option<String>,
    pub tmpfs: Vec<String>,
    pub read_only: bool,
}

/// The services the scenario uses, by name.
pub type Resolved = BTreeMap<String, Service>;

/// Everything else in a service is refused, whether Skew knows it or not.
const SERVICE_FIELDS: [&str; 10] = [
    "image",
    "build",
    "command",
    "entrypoint",
    "environment",
    "working_dir",
    "user",
    "tmpfs",
    "read_only",
    "networks",
];
const BUILD_FIELDS: [&str; 4] = ["context", "dockerfile", "args", "target"];
const PROCESS_LIMIT: u32 = 256;

pub fn resolve(scenario: &Scenario) -> Result<Resolved, ComposeError> {
    let stage = "reading the Compose file";
    let file = scenario.compose.to_string_lossy();
    let folder = scenario.folder.to_string_lossy();
    // Unresolved `env_file` entries stay visible, so that `select` can refuse them.
    let args = [
        "compose",
        "--file",
        &file,
        "--project-directory",
        &folder,
        "config",
        "--format",
        "json",
        "--no-env-resolution",
    ];
    let text = docker::ok(stage, &file, &args, docker::QUICK)?;
    let config = serde_json::from_str(&text).map_err(|e| HarnessError::failed(stage, &*file, e))?;

    let mut names: Vec<&str> = [&scenario.versions.v1, &scenario.versions.v2]
        .map(|app| app.service.as_str())
        .into();
    names.extend([&scenario.schema.v1, &scenario.schema.v2].map(|c| c.service.as_str()));
    for t in &scenario.rollout.transitions {
        if let TransitionKind::Migrate(c) = &t.kind {
            names.push(&c.service);
        }
    }
    names.extend(scenario.support_services.keys().map(String::as_str));
    select(&config, &names, &scenario.folder)
}

fn select(config: &Value, names: &[&str], folder: &Path) -> Result<Resolved, ComposeError> {
    names
        .iter()
        .map(|name| Ok((name.to_string(), service(config, name, folder)?)))
        .collect()
}

fn service(config: &Value, name: &str, folder: &Path) -> Result<Service, ComposeError> {
    let unusable = |problem: String| ComposeError::Unusable {
        service: name.into(),
        problem,
    };
    let forbidden = |field: String| ComposeError::Forbidden {
        service: name.into(),
        field,
    };
    let fields = config["services"][name]
        .as_object()
        .ok_or_else(|| unusable("is not in the Compose file".into()))?;
    if let Some(field) = fields
        .keys()
        .find(|k| !SERVICE_FIELDS.contains(&k.as_str()))
    {
        return Err(forbidden(field.clone()));
    }
    for (network, settings) in fields
        .get("networks")
        .and_then(Value::as_object)
        .into_iter()
        .flatten()
    {
        // Compose adds an empty `default` by itself. Skew ignores it and uses its own network.
        let own = network == "default" && settings.is_null();
        if !own || !config["networks"]["default"]["external"].is_null() {
            return Err(forbidden(format!("networks.{network}")));
        }
    }

    let text = |field: &str| fields.get(field).and_then(Value::as_str).map(unescape);
    let words = |field: &str| match fields.get(field) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Array(list)) => list
            .iter()
            .map(|w| w.as_str().map(unescape))
            .collect::<Option<Vec<_>>>()
            .map(Some)
            .ok_or_else(|| unusable(format!("{field} is not a list of words"))),
        Some(_) => Err(unusable(format!("{field} is not a list of words"))),
    };
    let environment = string_map(fields.get("environment"));
    if environment.contains_key("DATABASE_URL") {
        return Err(forbidden("environment.DATABASE_URL".into()));
    }

    let source = match (
        fields.get("build").and_then(Value::as_object),
        text("image"),
    ) {
        (Some(build), _) => {
            if let Some(field) = build.keys().find(|k| !BUILD_FIELDS.contains(&k.as_str())) {
                return Err(forbidden(format!("build.{field}")));
            }
            let inside = |path: PathBuf| match path.canonicalize() {
                Ok(real) if real.starts_with(folder) => Ok(real),
                Ok(_) => Err(unusable(format!(
                    "{} is outside the scenario's folder",
                    path.display()
                ))),
                Err(e) => Err(unusable(format!("{}: {e}", path.display()))),
            };
            let part = |field: &str| build.get(field).and_then(Value::as_str);
            let context = inside(folder.join(part("context").unwrap_or(".")))?;
            let dockerfile = inside(context.join(part("dockerfile").unwrap_or("Dockerfile")))?;
            Source::Build {
                context,
                dockerfile,
                args: string_map(build.get("args")),
                target: part("target").map(unescape),
            }
        }
        // `docker run` would take a leading '-' for one of its own options.
        (None, Some(image)) if image.starts_with('-') => {
            return Err(unusable(format!("'{image}' is not an image name")));
        }
        (None, Some(image)) => Source::Image(image),
        (None, None) => return Err(unusable("needs an image or a build".into())),
    };
    Ok(Service {
        source,
        command: words("command")?,
        entrypoint: words("entrypoint")?,
        environment,
        working_dir: text("working_dir"),
        user: text("user"),
        tmpfs: words("tmpfs")?.unwrap_or_default(),
        read_only: fields.get("read_only") == Some(&Value::Bool(true)),
    })
}

/// Names without a value would be taken from the host's environment, so they are left out.
fn string_map(value: Option<&Value>) -> BTreeMap<String, String> {
    value
        .and_then(Value::as_object)
        .into_iter()
        .flatten()
        .filter_map(|(k, v)| Some((k.clone(), unescape(v.as_str()?))))
        .collect()
}

/// `docker compose config` writes every `$` as `$$`.
fn unescape(text: &str) -> String {
    text.replace("$$", "$")
}

impl Service {
    /// The arguments of `docker` that start this service in the run's isolated network.
    pub fn run_args(
        &self,
        identity: &RunIdentity,
        limits: &Limits,
        name: &str,
        image: &str,
        command: Option<&[String]>,
    ) -> Vec<String> {
        let memory = format!("{}m", limits.memory_mb);
        let mut args: Vec<String> = ["run", "--name", name].map(String::from).into();
        args.extend(identity.labels());
        for (option, value) in [
            ("--network", identity.name("inner")),
            ("--memory", memory.clone()),
            // The same as --memory, so that there is no swap on top of it.
            ("--memory-swap", memory),
            ("--cpus", limits.cpus.to_string()),
            ("--pids-limit", PROCESS_LIMIT.to_string()),
            ("--security-opt", "no-new-privileges".into()),
        ] {
            args.extend([option.into(), value]);
        }
        let optional = [("--workdir", &self.working_dir), ("--user", &self.user)];
        for (option, value) in optional {
            args.extend(value.iter().flat_map(|v| [option.into(), v.clone()]));
        }
        for mount in &self.tmpfs {
            args.extend(["--tmpfs".into(), mount.clone()]);
        }
        for (key, value) in &self.environment {
            args.extend(["--env".into(), format!("{key}={value}")]);
        }
        if self.read_only {
            args.push("--read-only".into());
        }
        // `docker run` takes one word as entrypoint. The others go in front of the command.
        let mut before_command = Vec::new();
        if let Some(entrypoint) = &self.entrypoint {
            args.push("--entrypoint".into());
            args.push(entrypoint.first().cloned().unwrap_or_default());
            before_command.extend(entrypoint.iter().skip(1).cloned());
        }
        args.push(image.into());
        args.extend(before_command);
        args.extend(
            command
                .or(self.command.as_deref())
                .unwrap_or_default()
                .iter()
                .cloned(),
        );
        args
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// Saved output of `docker compose config`, with its folder replaced by one that exists.
    fn saved() -> (Value, tempfile::TempDir) {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir(dir.path().join("app")).unwrap();
        std::fs::write(dir.path().join("app/Dockerfile"), "FROM scratch\n").unwrap();
        let folder = dir.path().canonicalize().unwrap();
        let text = include_str!("../../tests/data/compose-config.json");
        let text = text.replace("/scenario", folder.to_str().unwrap());
        (serde_json::from_str(&text).unwrap(), dir)
    }

    fn select_web(change: impl FnOnce(&mut Value)) -> Result<Service, ComposeError> {
        let (mut config, dir) = saved();
        config["networks"]["default"] = json!({ "name": "cfg_default", "ipam": {} });
        change(&mut config);
        let folder = dir.path().canonicalize().unwrap();
        select(&config, &["web"], &folder).map(|mut all| all.remove("web").unwrap())
    }

    fn args(service: &Service, command: Option<&[String]>) -> Vec<String> {
        let identity = RunIdentity {
            id: "0123abcd".into(),
            token: "t0ken".into(),
        };
        service.run_args(
            &identity,
            &Limits::default(),
            "skew-0123abcd-app",
            "the-image",
            command,
        )
    }

    fn has(args: &[String], wanted: &[&str]) -> bool {
        args.windows(wanted.len()).any(|w| w == wanted)
    }

    #[test]
    fn a_simple_service_passes() {
        let web = select_web(|_| {}).unwrap();
        assert_eq!(web.command.unwrap(), ["python", "v1.py"]);
        assert_eq!(web.working_dir.unwrap(), "/app");
        assert_eq!(web.user.unwrap(), "1000");
        assert_eq!(web.tmpfs, ["/tmp"]);
        assert!(web.read_only);
        assert_eq!(web.environment["N"], "5");
        let Source::Build { args, target, .. } = web.source else {
            panic!()
        };
        assert_eq!((args["A"].as_str(), target.as_deref()), ("1", Some("x")));
    }

    #[test]
    fn compose_escaping_is_undone() {
        assert_eq!(select_web(|_| {}).unwrap().environment["PLAIN"], "a$b");
    }

    #[test]
    fn everything_that_reaches_outside_is_refused_by_name() {
        let (config, _dir) = saved();
        let bad = config["services"]["bad"].as_object().unwrap().clone();
        let mut fields: Vec<(String, Value)> = bad
            .into_iter()
            .filter(|(k, _)| {
                !["command", "entrypoint", "image", "environment"].contains(&k.as_str())
            })
            .collect();
        for expected in [
            "privileged",
            "cap_add",
            "network_mode",
            "pid",
            "devices",
            "volumes",
            "ports",
            "container_name",
            "env_file",
            "depends_on",
        ] {
            assert!(
                fields.iter().any(|(k, _)| k == expected),
                "{expected} is not in the saved output"
            );
        }
        for name in [
            "ipc",
            "userns_mode",
            "uts",
            "security_opt",
            "secrets",
            "configs",
            "extra_hosts",
            "links",
            "volumes_from",
            "cgroup_parent",
            "a_field_nobody_knows",
        ] {
            fields.push((name.into(), json!("host")));
        }
        for (field, value) in fields {
            let result = select_web(|c| c["services"]["web"][&field] = value);
            match result {
                Err(ComposeError::Forbidden { service, field: f }) => {
                    assert_eq!((service.as_str(), &f), ("web", &field))
                }
                other => panic!("{field}: {other:?}"),
            }
        }
    }

    #[test]
    fn unknown_build_settings_are_refused() {
        for field in [
            "network",
            "ssh",
            "secrets",
            "privileged",
            "entitlements",
            "additional_contexts",
            "dockerfile_inline",
        ] {
            let result = select_web(|c| c["services"]["web"]["build"][field] = json!("host"));
            assert!(
                matches!(result, Err(ComposeError::Forbidden { field: f, .. }) if f == format!("build.{field}"))
            );
        }
    }

    #[test]
    fn networks_other_than_an_own_default_are_refused() {
        let external =
            select_web(|c| c["networks"]["default"] = json!({ "name": "other", "external": true }));
        assert!(
            matches!(external, Err(ComposeError::Forbidden { field, .. }) if field == "networks.default")
        );
        let second = select_web(|c| {
            c["services"]["web"]["networks"] = json!({ "default": null, "office": null })
        });
        assert!(
            matches!(second, Err(ComposeError::Forbidden { field, .. }) if field == "networks.office")
        );
    }

    #[test]
    fn build_must_stay_inside_the_scenario_folder() {
        for (field, value) in [
            ("context", "/etc"),
            ("context", "https://example.com/x.git"),
            ("dockerfile", "/etc/hostname"),
            ("dockerfile", "../../../../../../etc/hostname"),
        ] {
            let result = select_web(|c| c["services"]["web"]["build"][field] = json!(value));
            assert!(
                matches!(result, Err(ComposeError::Unusable { .. })),
                "{field}={value}: {result:?}"
            );
        }
    }

    #[test]
    fn database_url_is_refused_after_resolving_too() {
        let result =
            select_web(|c| c["services"]["web"]["environment"]["DATABASE_URL"] = json!("x"));
        assert!(
            matches!(result, Err(ComposeError::Forbidden { field, .. }) if field == "environment.DATABASE_URL")
        );
    }

    #[test]
    fn a_service_needs_an_image_or_a_build() {
        let result = select_web(|c| {
            c["services"]["web"]
                .as_object_mut()
                .unwrap()
                .remove("build");
        });
        assert!(matches!(result, Err(ComposeError::Unusable { .. })));
    }

    #[test]
    fn an_image_name_cannot_be_read_as_an_option() {
        let result = select_web(|c| {
            let web = c["services"]["web"].as_object_mut().unwrap();
            web.remove("build");
            web.insert("image".into(), json!("--privileged"));
        });
        assert!(matches!(result, Err(ComposeError::Unusable { .. })));
    }

    #[test]
    fn unused_services_are_not_judged() {
        // `bad` is in the saved file, but only `web` was asked for.
        assert!(select_web(|_| {}).is_ok());
    }

    #[test]
    fn containers_are_labelled_limited_and_isolated() {
        let args = args(&select_web(|_| {}).unwrap(), None);
        for wanted in [
            ["--name", "skew-0123abcd-app"],
            ["--label", "dev.skew.owner=skew"],
            ["--label", "dev.skew.run=0123abcd"],
            ["--network", "skew-0123abcd-inner"],
            ["--memory", "512m"],
            ["--memory-swap", "512m"],
            ["--cpus", "1"],
            ["--pids-limit", "256"],
            ["--security-opt", "no-new-privileges"],
            ["--user", "1000"],
            ["--workdir", "/app"],
            ["--tmpfs", "/tmp"],
            ["--env", "PLAIN=a$b"],
        ] {
            assert!(has(&args, &wanted), "{wanted:?} is not in {args:?}");
        }
        assert!(args.contains(&"--read-only".to_string()));
        assert!(
            !args
                .iter()
                .any(|a| a.starts_with("--publish") || a.starts_with("-p")),
            "{args:?}"
        );
        assert!(args.ends_with(&["the-image".into(), "python".into(), "v1.py".into()]));
    }

    #[test]
    fn entrypoint_words_come_before_the_command() {
        let mut web = select_web(|_| {}).unwrap();
        web.entrypoint = Some(vec!["/bin/entry".into(), "--flag".into()]);
        let args = args(&web, Some(&["migrate".into()]));
        assert!(has(&args, &["--entrypoint", "/bin/entry"]));
        assert!(args.ends_with(&["the-image".into(), "--flag".into(), "migrate".into()]));
    }
}
