//! One run's network, database server, forwarders and apps (ADR 007).

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::path::Path;
use std::rc::Rc;
use std::time::{Duration, Instant};

use super::compose::{Resolved, Source};
use super::database::{DatabaseHandle, Databases, Server};
use super::journal::{Journal, Resource};
use super::process::Output;
use super::{Failure, HarnessError, RunIdentity, clean, docker, random_hex};
use crate::scenario::{Scenario, Version};

const POSTGRES: &str =
    "postgres@sha256:d010eedf02d9fddccef1645e12d6ea4154b2b412606e130bc2149740613fcbc0";
const FORWARDER: &str =
    "alpine/socat@sha256:9377a8c05fe81402d2f68885eb417d485c02c1456b9ca6b8b60ce09064252908";
const ISOLATED: &str = "com.docker.network.bridge.gateway_mode_ipv4=isolated";
const BRIDGE_FOUND: &str = "bridge-found";
/// Downloads and builds depend on the network connection.
const SLOW: Duration = Duration::from_secs(600);

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AppState {
    Running,
    Exited { code: i64, oom: bool },
}

/// Removes everything the run created when it goes out of scope, also if starting fails halfway.
struct Run {
    identity: RunIdentity,
    journal: Rc<RefCell<Journal>>,
    finished: bool,
}

pub struct Session {
    run: Run,
    scenario: Scenario,
    services: Resolved,
    /// The built or named image of each service.
    images: BTreeMap<String, String>,
    ports: [u16; 2],
    server: Server,
    commands: u32,
    /// Containers of commands that have ended.
    used: Vec<Resource>,
}

/// A container, network, volume or image, and the `docker` arguments that create it.
struct Creation {
    resource: Resource,
    args: Vec<String>,
    env: Vec<(&'static str, String)>,
    timeout: Duration,
}

impl Session {
    /// Starts everything but the apps. `dir` holds one folder for each run.
    pub fn start(
        scenario: &Scenario,
        services: Resolved,
        dir: &Path,
    ) -> Result<Session, HarnessError> {
        let stage = "starting a run";
        let identity =
            RunIdentity::random().map_err(|e| HarnessError::failed(stage, "run ID", e))?;
        let journal = Journal::create(&dir.join(&identity.id))
            .map_err(|e| HarnessError::new(stage, &identity.id, e))?;
        let run = Run {
            identity,
            journal: Rc::new(RefCell::new(journal)),
            finished: false,
        };
        let id = &run.identity;
        for image in [POSTGRES, FORWARDER] {
            pull_if_missing(image)?;
        }

        let password = || random_hex(16).map_err(|e| HarnessError::failed(stage, "password", e));
        let (admin_password, app_password) = (password()?, password()?);
        let (inner, edge, data) = (id.name("inner"), id.name("edge"), id.name("data"));
        run.create(vec![
            run.new_network(&inner, &["--internal", "--opt", ISOLATED]),
            run.new_network(&edge, &[]),
            Creation {
                resource: Resource::Volume(data.clone()),
                args: words(&["volume", "create"], id, &[&data]),
                env: vec![],
                timeout: docker::QUICK,
            },
        ])?;

        let mut database = run.new_container(
            "db",
            &["--detach", "--memory", "512m", "--pids-limit", "256"],
        );
        database.env = vec![("POSTGRES_PASSWORD", admin_password.clone())];
        database.args.extend(
            [
                "--network",
                &inner,
                "--network-alias",
                &id.host("db"),
                "--env",
                "POSTGRES_PASSWORD",
                "--volume",
                &format!("{data}:/var/lib/postgresql"),
                POSTGRES,
                // The data never outlives the run, so it doesn't need to survive a crash.
                "-c",
                "fsync=off",
                "-c",
                "full_page_writes=off",
                "-c",
                "synchronous_commit=off",
            ]
            .map(String::from),
        );
        let mut creations = vec![
            database,
            run.forwarder("fwd-db", &id.host("db"), 5432),
            run.forwarder("fwd-v1", &id.host("app-v1"), scenario.versions.v1.port),
            run.forwarder("fwd-v2", &id.host("app-v2"), scenario.versions.v2.port),
        ];
        let mut images = BTreeMap::new();
        let mut built: Vec<(&Source, String)> = Vec::new();
        for (name, service) in &services {
            let image = match &service.source {
                Source::Image(image) => {
                    pull_if_missing(image)?;
                    image.clone()
                }
                source => match built.iter().find(|(s, _)| *s == source) {
                    Some((_, image)) => image.clone(),
                    None => {
                        let image = id.name(&format!("image-{}", built.len()));
                        creations.push(run.build(source, &image));
                        built.push((source, image.clone()));
                        image
                    }
                },
            };
            images.insert(name.clone(), image);
        }
        creations.push(run.isolation_probe(&inner)?);
        let outputs = run.create(creations)?;
        // No app is started before this has passed.
        require_no_host_address(&inner, &outputs[outputs.len() - 1].stdout)?;

        let port = |part: &str| published_port(&id.name(part));
        let ports = [port("fwd-v1")?, port("fwd-v2")?];
        let server = Server {
            container: id.name("db"),
            host: id.host("db"),
            port: port("fwd-db")?,
            admin_password,
            app_password,
        };
        server.prepare()?;
        Ok(Session {
            run,
            scenario: scenario.clone(),
            services,
            images,
            ports,
            server,
            commands: 0,
            used: Vec::new(),
        })
    }

    pub fn id(&self) -> &str {
        &self.run.identity.id
    }

    pub fn scenario(&self) -> &Scenario {
        &self.scenario
    }

    pub fn databases(&self) -> Result<Databases, HarnessError> {
        Databases::connect(&self.server, &self.run.identity, self.run.journal.clone())
    }

    /// The layers of each service's image. The image ID won't do: it changes with the run's labels.
    pub fn image_layers(&self) -> Result<BTreeMap<String, String>, HarnessError> {
        let stage = "reading image layers";
        let layers = |image: &String| {
            let args = [
                "image",
                "inspect",
                "--format",
                "{{json .RootFS.Layers}}",
                image,
            ];
            docker::ok(stage, image, &args, docker::QUICK)
        };
        self.images
            .iter()
            .map(|(service, image)| Ok((service.clone(), layers(image)?.trim().to_string())))
            .collect()
    }

    /// The address of an app, as seen from this computer.
    pub fn base_url(&self, v: Version) -> String {
        format!("http://127.0.0.1:{}", self.ports[v as usize])
    }

    /// Creates the app's container and waits until it is ready. Returns how long the waiting took.
    pub fn start_app(&mut self, v: Version, db: &DatabaseHandle) -> Result<Duration, HarnessError> {
        let part = format!("app-{v}");
        let service = self.scenario.versions.get(v).service.clone();
        let alias = self.run.identity.host(&part);
        let creation = self.service_container(
            &part,
            &service,
            None,
            db,
            &["--detach", "--network-alias", &alias],
        );
        self.run.create(vec![creation])?;
        let start = Instant::now();
        self.wait_until_ready(v)?;
        Ok(start.elapsed())
    }

    /// Removes the app's container. Starting it again gives a new process with empty memory.
    pub fn stop_app(&mut self, v: Version) -> Result<(), HarnessError> {
        self.run.remove(&self.app_container(v))
    }

    /// Removes these apps and the containers of all commands that have ended.
    pub fn remove_used(
        &mut self,
        apps: impl IntoIterator<Item = Version>,
    ) -> Result<(), HarnessError> {
        let mut all = std::mem::take(&mut self.used);
        all.extend(apps.into_iter().map(|v| self.app_container(v)));
        let mut journal = self.run.journal.borrow_mut();
        clean::remove(&self.run.identity.id, &mut journal, &all)
    }

    pub fn app_state(&self, v: Version) -> Result<AppState, HarnessError> {
        let stage = "checking the app";
        let name = self.run.identity.name(&format!("app-{v}"));
        let format = "{{.State.Running}} {{.State.ExitCode}} {{.State.OOMKilled}}";
        let text = docker::ok(
            stage,
            &name,
            &["container", "inspect", "--format", format, &name],
            docker::QUICK,
        )?;
        match text.split_whitespace().collect::<Vec<_>>()[..] {
            ["true", ..] => Ok(AppState::Running),
            ["false", code, oom] => Ok(AppState::Exited {
                code: code
                    .parse()
                    .map_err(|e| HarnessError::failed(stage, &name, e))?,
                oom: oom == "true",
            }),
            _ => Err(HarnessError::failed(
                stage,
                &name,
                format!("unexpected state '{text}'"),
            )),
        }
    }

    /// Runs a command in a new container of a service. Its exit code is the caller's to judge.
    pub fn run_command(
        &mut self,
        service: &str,
        cmd: &[String],
        db: &DatabaseHandle,
    ) -> Result<Output, HarnessError> {
        let stage = "running a command";
        self.commands += 1;
        let mut creation = self.service_container(
            &format!("cmd-{}", self.commands),
            service,
            Some(cmd),
            db,
            &[],
        );
        creation.timeout = Duration::from_millis(self.scenario.limits.migrate_ms);
        let resource = creation.resource.clone();
        self.run.intend(&resource)?;
        let result = creation.run();
        match result {
            // Killing `docker run` after a timeout doesn't stop its container.
            Err(_) => self.run.remove(&resource)?,
            // It has ended. Removing containers is slow, so `remove_used` does all of them at once.
            Ok(_) => self.used.push(resource),
        }
        let output = result?;
        let resource = format!("{service}: {}", cmd.join(" "));
        match output.code {
            Some(125) | None => Err(HarnessError::failed(stage, resource, output.stderr.trim())),
            Some(_) => Ok(output),
        }
    }

    /// Removes everything the run created. Only this reports whether that worked.
    pub fn finish(mut self) -> Result<(), HarnessError> {
        self.run.finish()
    }

    fn app_container(&self, v: Version) -> Resource {
        Resource::Container(self.run.identity.name(&format!("app-{v}")))
    }

    fn service_container(
        &self,
        part: &str,
        service: &str,
        command: Option<&[String]>,
        db: &DatabaseHandle,
        options: &[&str],
    ) -> Creation {
        let name = self.run.identity.name(part);
        let mut args = self.services[service].run_args(
            &self.run.identity,
            &self.scenario.limits,
            &name,
            &self.images[service],
            command,
        );
        let options = options.iter().chain(&["--env", "DATABASE_URL"]);
        args.splice(1..1, options.map(|o| o.to_string()));
        Creation {
            resource: Resource::Container(name),
            args,
            env: vec![("DATABASE_URL", db.url().into())],
            timeout: docker::QUICK,
        }
    }

    fn wait_until_ready(&self, v: Version) -> Result<(), HarnessError> {
        let stage = "waiting for the app";
        let ready = &self.scenario.versions.get(v).ready;
        let after = Duration::from_millis(self.scenario.limits.ready_ms);
        let url = format!("{}{}", self.base_url(v), ready.path);
        let agent: ureq::Agent = ureq::Agent::config_builder()
            .timeout_global(Some(Duration::from_secs(2)))
            .http_status_as_error(false)
            .max_redirects(0)
            .proxy(None)
            .build()
            .into();
        let start = Instant::now();
        loop {
            let last = match agent.get(&url).call() {
                Ok(response) if response.status().as_u16() == ready.status => return Ok(()),
                Ok(response) => format!("status {}", response.status().as_u16()),
                Err(e) => e.to_string(),
            };
            let name = self.run.identity.name(&format!("app-{v}"));
            if let AppState::Exited { code, oom } = self.app_state(v)? {
                let log = docker::run(
                    &["container", "logs", "--tail", "20", &name],
                    &[],
                    docker::QUICK,
                )
                .map(|o| format!("{}{}", o.stdout, o.stderr).trim().to_string())
                .unwrap_or_default();
                return Err(HarnessError::new(
                    stage,
                    name,
                    Failure::AppExited { code, oom, log },
                ));
            }
            if start.elapsed() >= after {
                return Err(HarnessError::new(
                    stage,
                    name,
                    Failure::NotReady { after, last },
                ));
            }
            std::thread::sleep(Duration::from_millis(100));
        }
    }
}

impl Creation {
    fn name(&self) -> &str {
        match &self.resource {
            Resource::Container(n)
            | Resource::Network(n)
            | Resource::Volume(n)
            | Resource::Image(n) => n,
            Resource::Database { name, .. } => name,
        }
    }

    fn run(&self) -> Result<Output, HarnessError> {
        let env: Vec<_> = self.env.iter().map(|(k, v)| (*k, v.as_str())).collect();
        docker::run(&self.args, &env, self.timeout)
            .map_err(|e| docker::error("creating", self.name(), e))
    }
}

impl Run {
    fn intend(&self, resource: &Resource) -> Result<(), HarnessError> {
        let mut journal = self.journal.borrow_mut();
        journal
            .intend(resource)
            .map_err(|e| HarnessError::new("recording", &self.identity.id, e))
    }

    /// Creates all of them at the same time. Every intent is on disk before the first one starts.
    fn create(&self, creations: Vec<Creation>) -> Result<Vec<Output>, HarnessError> {
        for creation in &creations {
            self.intend(&creation.resource)?;
        }
        let results: Vec<_> = std::thread::scope(|threads| {
            let running: Vec<_> = creations
                .iter()
                .map(|c| threads.spawn(|| c.run()))
                .collect();
            running
                .into_iter()
                .map(|t| t.join().expect("creating does not panic"))
                .collect()
        });
        let mut outputs = Vec::new();
        for (creation, result) in creations.iter().zip(results) {
            let output = result?;
            if output.code != Some(0) {
                return Err(HarnessError::failed(
                    "creating",
                    creation.name(),
                    output.stderr.trim(),
                ));
            }
            let mut journal = self.journal.borrow_mut();
            journal
                .created(&creation.resource)
                .map_err(|e| HarnessError::new("recording", &self.identity.id, e))?;
            outputs.push(output);
        }
        Ok(outputs)
    }

    fn new_network(&self, name: &str, options: &[&str]) -> Creation {
        let mut args = words(&["network", "create"], &self.identity, options);
        args.push(name.into());
        Creation {
            resource: Resource::Network(name.into()),
            args,
            env: vec![],
            timeout: docker::QUICK,
        }
    }

    /// The caller adds the image and what follows it.
    fn new_container(&self, part: &str, options: &[&str]) -> Creation {
        let name = self.identity.name(part);
        let mut args = words(&["run", "--name", &name], &self.identity, options);
        args.extend(["--security-opt", "no-new-privileges"].map(String::from));
        Creation {
            resource: Resource::Container(name),
            args,
            env: vec![],
            timeout: docker::QUICK,
        }
    }

    /// Passes connections to one fixed address. It takes no destination from the client.
    fn forwarder(&self, part: &str, host: &str, port: u16) -> Creation {
        let mut creation = self.new_container(
            part,
            &[
                "--detach",
                "--memory",
                "64m",
                "--pids-limit",
                "256",
                "--publish",
                "127.0.0.1::9000",
            ],
        );
        creation.args.extend([
            "--network".into(),
            self.identity.name("edge"),
            "--network".into(),
            self.identity.name("inner"),
            FORWARDER.into(),
            "TCP-LISTEN:9000,fork,reuseaddr".into(),
            format!("TCP:{host}:{port},connect-timeout=3"),
        ]);
        creation
    }

    fn build(&self, source: &Source, image: &str) -> Creation {
        let Source::Build {
            context,
            dockerfile,
            args: build_args,
            target,
        } = source
        else {
            unreachable!("only builds are built");
        };
        let file = dockerfile.to_string_lossy();
        let mut args = words(
            &["build", "--quiet", "--tag", image],
            &self.identity,
            &["--file", &file],
        );
        for (key, value) in build_args {
            args.extend(["--build-arg".into(), format!("{key}={value}")]);
        }
        args.extend(target.iter().flat_map(|t| ["--target".into(), t.clone()]));
        args.push(context.to_string_lossy().into_owned());
        Creation {
            resource: Resource::Image(image.into()),
            args,
            env: vec![],
            timeout: SLOW,
        }
    }

    /// Checks what is in effect, not what was asked for: Docker accepts a misspelled option without a word.
    /// Returns the container that looks at the network's bridge from the Docker host.
    fn isolation_probe(&self, network: &str) -> Result<Creation, HarnessError> {
        let stage = "checking isolation";
        let format = format!(
            "{{{{.Id}}}} {{{{.Internal}}}} {{{{.EnableIPv6}}}} {{{{index .Options \"{}\"}}}}",
            ISOLATED.split('=').next().unwrap_or_default()
        );
        let args = ["network", "inspect", "--format", &format, network];
        let text = docker::ok(stage, network, &args, docker::QUICK)?;
        let bridge = match text.split_whitespace().collect::<Vec<_>>()[..] {
            [id, "true", "false", "isolated"] if id.len() > 12 => format!("br-{}", &id[..12]),
            _ => {
                let why = format!("internal, IPv6 and gateway mode are '{}'", text.trim());
                return Err(HarnessError::new(stage, network, Failure::NotIsolated(why)));
            }
        };
        let mut probe = self.new_container(
            "probe",
            &["--memory", "64m", "--network", "host", "--entrypoint", "sh"],
        );
        let script = format!(
            "ip link show {bridge} >/dev/null 2>&1 && echo {BRIDGE_FOUND}; ip -o addr show {bridge}; true"
        );
        probe.args.extend([FORWARDER.into(), "-c".into(), script]);
        Ok(probe)
    }

    fn remove(&self, resource: &Resource) -> Result<(), HarnessError> {
        clean::remove(
            &self.identity.id,
            &mut self.journal.borrow_mut(),
            std::slice::from_ref(resource),
        )
    }

    fn finish(&mut self) -> Result<(), HarnessError> {
        self.finished = true;
        let id = &self.identity.id;
        let mut journal = self.journal.borrow_mut();
        let outstanding = Journal::outstanding(journal.path())
            .map_err(|e| HarnessError::new("finishing", id, e))?;
        clean::remove(id, &mut journal, &outstanding)?;
        match clean::leftovers(id)? {
            left if left.is_empty() => Ok(()),
            left => Err(HarnessError::failed(
                "finishing",
                id,
                format!("still there: {}", left.join(", ")),
            )),
        }
    }
}

impl Drop for Run {
    fn drop(&mut self) {
        if !self.finished
            && let Err(e) = self.finish()
        {
            eprintln!("warning: run {} was not cleaned up: {e}", self.identity.id);
        }
    }
}

fn words(before: &[&str], identity: &RunIdentity, after: &[&str]) -> Vec<String> {
    let mut words: Vec<String> = before.iter().map(|w| w.to_string()).collect();
    words.extend(identity.labels());
    words.extend(after.iter().map(|w| w.to_string()));
    words
}

/// Judges what the probe saw. With an address on the bridge, apps could reach the Docker host.
fn require_no_host_address(network: &str, seen: &str) -> Result<(), HarnessError> {
    let mut lines = seen.lines();
    let why = if lines.next() != Some(BRIDGE_FOUND) {
        "its bridge could not be inspected".into()
    } else if let Some(address) = lines.find(|l| !l.contains("inet6 fe80:")) {
        format!("the Docker host has an address on it: {}", address.trim())
    } else {
        return Ok(());
    };
    Err(HarnessError::new(
        "checking isolation",
        network,
        Failure::NotIsolated(why),
    ))
}

fn pull_if_missing(image: &str) -> Result<(), HarnessError> {
    let stage = "getting an image";
    let found = docker::run(
        &["image", "inspect", "--format", "{{.Id}}", image],
        &[],
        docker::QUICK,
    )
    .map_err(|e| docker::error(stage, image, e))?;
    if found.code != Some(0) {
        docker::ok(stage, image, &["pull", "--quiet", image], SLOW)?;
    }
    Ok(())
}

fn published_port(container: &str) -> Result<u16, HarnessError> {
    let stage = "finding a port";
    let text = docker::ok(
        stage,
        container,
        &["container", "port", container, "9000/tcp"],
        docker::QUICK,
    )?;
    text.lines()
        .find_map(|l| l.strip_prefix("127.0.0.1:")?.parse().ok())
        .ok_or_else(|| {
            HarnessError::failed(
                stage,
                container,
                format!("not on 127.0.0.1: '{}'", text.trim()),
            )
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_address_on_the_bridge_is_refused() {
        let link_local = "5: br-0  inet6 fe80::1/64 scope link\n";
        let ok = |seen: &str| require_no_host_address("net", seen).is_ok();
        assert!(ok("bridge-found\n"));
        assert!(ok(&format!("bridge-found\n{link_local}")));
        assert!(!ok(&format!(
            "bridge-found\n{link_local}5: br-0  inet 172.23.0.1/16 scope global br-0\n"
        )));
        assert!(!ok(
            "bridge-found\n5: br-0  inet6 fd00::1/64 scope global\n"
        ));
        // Nothing seen is not the same as nothing there.
        assert!(!ok(""));
    }
}

#[cfg(all(test, feature = "docker-tests"))]
mod docker_tests {
    use super::*;
    use crate::run::testing::*;

    const V1: Version = Version::V1;

    #[test]
    fn app_becomes_ready_and_finish_leaves_no_labelled_resource() {
        let dir = tempfile::tempdir().unwrap();
        let mut s = stable(dir.path(), |_| {});
        let id = s.id().to_string();
        let db = v1_database(&mut s);
        s.start_app(V1, &db).unwrap();
        assert_eq!(s.app_state(V1).unwrap(), AppState::Running);
        assert_eq!(get(&s, V1, "/health"), (200, r#"{"status": "ok"}"#.into()));
        assert_eq!(get(&s, V1, "/notes/1").0, 404);
        assert!(labelled(&id).len() >= 8);
        s.finish().unwrap();
        assert_eq!(labelled(&id), Vec::<String>::new());
        let journal = dir.path().join(&id).join("journal.jsonl");
        assert!(Journal::outstanding(&journal).unwrap().is_empty());
    }

    #[test]
    fn restarted_app_has_fresh_memory() {
        let dir = tempfile::tempdir().unwrap();
        let mut s = stable(dir.path(), |_| {});
        let db = v1_database(&mut s);
        s.start_app(V1, &db).unwrap();
        get(&s, V1, "/requests-seen");
        assert_eq!(get(&s, V1, "/requests-seen").1, r#"{"count": 2}"#);
        s.stop_app(V1).unwrap();
        s.start_app(V1, &db).unwrap();
        assert_eq!(get(&s, V1, "/requests-seen").1, r#"{"count": 1}"#);
        s.finish().unwrap();
    }

    #[test]
    fn app_without_ready_endpoint_times_out() {
        let dir = tempfile::tempdir().unwrap();
        let mut s = stable(dir.path(), |s| {
            s.versions.v1.ready.path = "/nowhere/1".into();
            s.limits.ready_ms = 20_000;
        });
        let db = v1_database(&mut s);
        let error = s.start_app(V1, &db).unwrap_err();
        assert!(
            matches!(&error.failure, Failure::NotReady { last, .. } if last == "status 404"),
            "{error}"
        );
        // The app itself is up, so only the missing endpoint kept it from being ready.
        assert_eq!(s.app_state(V1).unwrap(), AppState::Running);
        assert_eq!(get(&s, V1, "/health").0, 200);
        s.finish().unwrap();
    }

    #[test]
    fn app_that_stops_is_reported_with_its_log() {
        let dir = tempfile::tempdir().unwrap();
        let mut s = stable_with(
            dir.path(),
            |_| {},
            |services| {
                let script = "print('no config'); raise SystemExit(3)";
                services.get_mut("app").unwrap().command =
                    Some(["python", "-c", script].map(String::from).into());
            },
        );
        let db = v1_database(&mut s);
        let error = s.start_app(V1, &db).unwrap_err();
        assert!(
            matches!(&error.failure, Failure::AppExited { code: 3, oom: false, log } if log == "no config"),
            "{error}"
        );
        s.finish().unwrap();
    }

    #[test]
    fn app_cannot_reach_internet() {
        let dir = tempfile::tempdir().unwrap();
        let mut s = stable(dir.path(), |_| {});
        let db = v1_database(&mut s);
        let connect = |host: &str, port: u16| {
            ["python", "-c", &format!("import socket; socket.create_connection(('{host}', {port}), 5); print('connected')")]
                .map(String::from)
        };
        // The database answers, so the same code can connect to what it may reach.
        let database = s.run.identity.host("db");
        assert_eq!(
            s.run_command("app", &connect(&database, 5432), &db)
                .unwrap()
                .stdout,
            "connected\n"
        );
        for host in ["1.1.1.1", "192.168.65.254"] {
            let output = s.run_command("app", &connect(host, 443), &db).unwrap();
            assert_eq!(output.code, Some(1));
            assert!(
                output.stderr.contains("Network is unreachable"),
                "{}",
                output.stderr
            );
        }
        s.finish().unwrap();
    }

    #[test]
    fn a_network_that_is_not_isolated_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        let s = stable(dir.path(), |_| {});
        for (part, option) in [
            ("plain", None),
            (
                "misspelled",
                Some("com.docker.network.bridge.gateway_mode=isolated"),
            ),
        ] {
            let name = s.run.identity.name(part);
            let options: Vec<&str> = ["--internal"]
                .into_iter()
                .chain(option.iter().flat_map(|o| ["--opt", o]))
                .collect();
            // Docker itself accepts both without an error.
            s.run
                .create(vec![s.run.new_network(&name, &options)])
                .unwrap();
            let error = s.run.isolation_probe(&name).err().expect("must be refused");
            assert!(matches!(error.failure, Failure::NotIsolated(_)), "{error}");
        }
        s.finish().unwrap();
    }

    #[test]
    fn command_timeout_removes_its_container() {
        let dir = tempfile::tempdir().unwrap();
        let mut s = stable(dir.path(), |s| s.limits.migrate_ms = 8_000);
        let db = s.databases().unwrap().create_empty().unwrap();
        let error = s
            .run_command("app", &["sleep".into(), "300".into()], &db)
            .unwrap_err();
        assert!(matches!(error.failure, Failure::TimedOut(_)), "{error}");
        assert!(!labelled(s.id()).iter().any(|n| n.contains("cmd")));
        s.finish().unwrap();
    }

    #[test]
    fn unrelated_container_survives_and_a_wrong_label_stops_cleanup() {
        let dir = tempfile::tempdir().unwrap();
        let s = stable(dir.path(), |_| {});
        let id = s.id().to_string();
        let other = Unrelated::start(&format!("unrelated-{id}"), &[]);
        // Right name, listed in the journal, but another run's label.
        let imposter = Unrelated::start(
            &s.run.identity.name("imposter"),
            &[
                "--label",
                "dev.skew.owner=skew",
                "--label",
                "dev.skew.run=ffffffff",
            ],
        );
        s.run
            .intend(&Resource::Container(imposter.0.clone()))
            .unwrap();
        let error = s.finish().unwrap_err();
        assert!(
            matches!(&error.failure, Failure::NotOwned { found } if found == "skew/ffffffff"),
            "{error}"
        );
        assert!(other.is_running() && imposter.is_running());
        drop(imposter);
        let cleaned = clean::clean(dir.path(), true).unwrap();
        assert!(
            matches!(&cleaned[..], [(run, Ok(clean::RunState::Removed(_)))] if *run == id),
            "{cleaned:?}"
        );
        assert_eq!(labelled(&id), Vec::<String>::new());
        assert!(other.is_running());
    }

    #[test]
    fn two_sessions_at_once_do_not_interact() {
        let dir = tempfile::tempdir().unwrap();
        let (mut a, mut b) = (stable(dir.path(), |_| {}), stable(dir.path(), |_| {}));
        let (db_a, db_b) = (v1_database(&mut a), v1_database(&mut b));
        a.start_app(V1, &db_a).unwrap();
        b.start_app(V1, &db_b).unwrap();
        post_note(&a, V1, "only in a");
        assert_eq!(get(&a, V1, "/notes/1").0, 200);
        assert_eq!(get(&b, V1, "/notes/1").0, 404);
        a.finish().unwrap();
        assert_eq!(get(&b, V1, "/health").0, 200);
        b.finish().unwrap();
    }
}
