//! Removes a run's resources by the rules in section 20.2 of the plan: the journal lists it, its name has the
//! run's prefix, and its labels match. Any mismatch stops the cleanup.

use std::collections::BTreeMap;
use std::path::Path;
use std::time::{Duration, Instant};

use super::journal::{FILE_NAME, Journal, JournalError, Resource};
use super::{Failure, HarnessError, OWNER, OWNER_LABEL, RUN_LABEL, docker};

const STAGE: &str = "removing";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Kind {
    Container,
    Network,
    Volume,
    Image,
}

/// Containers first, because the others can't be removed while a container uses them.
const ORDER: [Kind; 4] = [Kind::Container, Kind::Network, Kind::Volume, Kind::Image];

impl Kind {
    fn name_in(self, resource: &Resource) -> Option<&str> {
        match (self, resource) {
            (Kind::Container, Resource::Container(name))
            | (Kind::Network, Resource::Network(name))
            | (Kind::Volume, Resource::Volume(name))
            | (Kind::Image, Resource::Image(name)) => Some(name),
            _ => None,
        }
    }

    fn remove_command(self) -> &'static [&'static str] {
        match self {
            Kind::Container => &["container", "rm", "--force", "--volumes"],
            Kind::Network => &["network", "rm"],
            Kind::Volume => &["volume", "rm"],
            Kind::Image => &["image", "rm"],
        }
    }
}

/// Removes these resources of run `id`, and records each one. One that is already gone counts as removed.
pub(super) fn remove(
    id: &str,
    journal: &mut Journal,
    resources: &[Resource],
) -> Result<(), HarnessError> {
    delete(id, resources, &ORDER)?;
    for kind in ORDER {
        for resource in resources.iter().filter(|r| kind.name_in(r).is_some()) {
            journal
                .removed(resource)
                .map_err(|e| HarnessError::new(STAGE, id, e))?;
        }
    }
    Ok(())
}

fn delete(id: &str, resources: &[Resource], kinds: &[Kind]) -> Result<(), HarnessError> {
    for kind in kinds {
        let names: Vec<&str> = resources.iter().filter_map(|r| kind.name_in(r)).collect();
        if names.is_empty() {
            continue;
        }
        let existing = existing(*kind, id)?;
        let mut present = Vec::new();
        for name in names {
            let refuse = |found: &str| {
                let found = found.to_string();
                Err(HarnessError::new(STAGE, name, Failure::NotOwned { found }))
            };
            if !name.starts_with(&prefix(id)) {
                return refuse("a name from outside the run");
            }
            match existing.get(name) {
                None => {}
                Some(label) if *label == format!("{OWNER}/{id}") => present.push(name),
                Some(label) => return refuse(label),
            }
        }
        if !present.is_empty() {
            let args: Vec<&str> = kind
                .remove_command()
                .iter()
                .chain(&present)
                .copied()
                .collect();
            docker::ok(STAGE, &present.join(", "), &args, docker::QUICK)?;
        }
    }
    Ok(())
}

/// Everything with the run's prefix that still exists.
pub(super) fn leftovers(id: &str) -> Result<Vec<String>, HarnessError> {
    let mut names = Vec::new();
    for kind in ORDER {
        names.extend(existing(kind, id)?.into_keys());
    }
    Ok(names)
}

fn prefix(id: &str) -> String {
    format!("skew-{id}-")
}

/// Name and `owner/run` labels of what exists with the run's prefix. Listing tells "nothing there" apart
/// from "Docker failed", which a failed `inspect` doesn't do reliably.
fn existing(kind: Kind, id: &str) -> Result<BTreeMap<String, String>, HarnessError> {
    let stage = "listing resources";
    let prefix = prefix(id);
    let labels = |name: &str| {
        format!("{{{{{name}}}}}\t{{{{.Label \"{OWNER_LABEL}\"}}}}/{{{{.Label \"{RUN_LABEL}\"}}}}")
    };
    let by_name = format!("name={prefix}");
    let list = |args: &[&str]| docker::ok(stage, id, args, docker::QUICK);
    let text = match kind {
        Kind::Container => list(&[
            "container",
            "ls",
            "--all",
            "--filter",
            &by_name,
            "--format",
            &labels(".Names"),
        ])?,
        Kind::Network => list(&[
            "network",
            "ls",
            "--filter",
            &by_name,
            "--format",
            &labels(".Name"),
        ])?,
        Kind::Volume => list(&[
            "volume",
            "ls",
            "--filter",
            &by_name,
            "--format",
            &labels(".Name"),
        ])?,
        Kind::Image => {
            // `docker image ls` can't print labels.
            let reference = format!("reference={prefix}*");
            let found = list(&[
                "image",
                "ls",
                "--filter",
                &reference,
                "--format",
                "{{.Repository}}",
            ])?;
            let mut text = String::new();
            for name in found.lines() {
                let format = format!(
                    "{{{{index .Config.Labels \"{OWNER_LABEL}\"}}}}/{{{{index .Config.Labels \"{RUN_LABEL}\"}}}}"
                );
                let label = list(&["image", "inspect", "--format", &format, name])?;
                text += &format!("{name}\t{}\n", label.trim());
            }
            text
        }
    };
    Ok(text
        .lines()
        .filter_map(|line| line.split_once('\t'))
        .filter(|(name, _)| name.starts_with(&prefix))
        .map(|(name, label)| (name.to_string(), label.to_string()))
        .collect())
}

/// What `clean` found out about one run.
#[derive(Debug, PartialEq, Eq)]
pub enum RunState {
    /// Another Skew holds its journal.
    InUse,
    Left(Vec<Resource>),
    Removed(Vec<Resource>),
}

/// Looks at every run in `dir` that didn't end properly, and with `apply` removes what it left. A problem
/// with one run doesn't keep the others from being cleaned.
pub fn clean(
    dir: &Path,
    apply: bool,
) -> std::io::Result<Vec<(String, Result<RunState, HarnessError>)>> {
    let entries = match std::fs::read_dir(dir) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        entries => entries?,
    };
    let mut runs = Vec::new();
    for entry in entries {
        let entry = entry?;
        let id = entry.file_name().to_string_lossy().into_owned();
        let journal = entry.path().join(FILE_NAME);
        let is_run = id.len() == 8 && id.bytes().all(|b| b.is_ascii_hexdigit());
        if is_run && journal.exists() {
            runs.push((id, journal));
        }
    }
    runs.sort();
    Ok(runs
        .into_iter()
        .filter_map(|(id, journal)| {
            let state = clean_run(&id, &journal, apply).transpose()?;
            Some((id, state))
        })
        .collect())
}

fn clean_run(id: &str, path: &Path, apply: bool) -> Result<Option<RunState>, HarnessError> {
    let failed = |e| HarnessError::new("reading a journal", id, e);
    let mut journal = match Journal::open(path) {
        Err(JournalError::Locked(_)) => return Ok(Some(RunState::InUse)),
        journal => journal.map_err(failed)?,
    };
    let left = Journal::outstanding(path).map_err(failed)?;
    if left.is_empty() {
        return Ok(None);
    }
    if !apply {
        return Ok(Some(RunState::Left(left)));
    }
    // A killed Skew leaves its `docker` commands running, and they may still create something. Removing
    // the containers ends the ones that wait for a container.
    let start = Instant::now();
    while docker_is_busy_with(id) {
        if start.elapsed() > docker::QUICK {
            let after = docker::QUICK;
            return Err(HarnessError::new(
                "waiting for docker commands",
                id,
                Failure::TimedOut(after),
            ));
        }
        delete(id, &left, &[Kind::Container])?;
        std::thread::sleep(Duration::from_millis(500));
    }
    remove(id, &mut journal, &left)?;
    match leftovers(id)? {
        names if names.is_empty() => Ok(Some(RunState::Removed(left))),
        names => Err(HarnessError::failed(
            STAGE,
            id,
            format!("still there: {}", names.join(", ")),
        )),
    }
}

/// Whether a `docker` command that names this run is still running.
fn docker_is_busy_with(id: &str) -> bool {
    let prefix = prefix(id);
    let processes = std::fs::read_dir("/proc").into_iter().flatten().flatten();
    processes
        .filter_map(|p| std::fs::read(p.path().join("cmdline")).ok())
        .any(|line| {
            let line = String::from_utf8_lossy(&line).into_owned();
            let mut words = line.split('\0');
            words
                .next()
                .is_some_and(|program| program.ends_with("docker"))
                && words.any(|word| word.contains(&prefix))
        })
}
