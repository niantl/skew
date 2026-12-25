//! Checks that a parsed scenario makes sense as a whole.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::Value;

use crate::compare::path::JsonPath;

use super::load::invalid;
use super::*;

type Checked = Result<(), ScenarioError>;

const METHODS: [&str; 7] = ["GET", "HEAD", "POST", "PUT", "PATCH", "DELETE", "OPTIONS"];
/// Keeps the search in `running_versions` small.
const MAX_TRANSITIONS: usize = 16;

pub(super) fn validate(s: &Scenario, compose: &Value) -> Checked {
    if s.name.is_empty()
        || !s
            .name
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
    {
        return Err(invalid(
            "name",
            "use lowercase letters, digits and '-' only",
        ));
    }
    limits(&s.limits)?;
    services(s, compose)?;
    transitions(&s.rollout)?;
    operations(s)?;
    unique("invariants", s.invariants.iter().map(|i| &i.id))?;
    for i in &s.invariants {
        let known = |t: &Transition| t.id.0 == i.valid_from;
        if i.valid_from != "start" && !s.rollout.transitions.iter().any(known) {
            return Err(invalid(
                format!("invariants.{}.valid_from", i.id),
                format!("there is no transition '{}'", i.valid_from),
            ));
        }
    }
    Ok(())
}

fn limits(l: &Limits) -> Checked {
    let values = [
        ("request_ms", l.request_ms),
        ("ready_ms", l.ready_ms),
        ("migrate_ms", l.migrate_ms),
        ("memory_mb", l.memory_mb),
        ("cpus", l.cpus.into()),
    ];
    match values.iter().find(|(_, value)| *value == 0) {
        Some((name, _)) => Err(invalid(format!("limits.{name}"), "must be more than 0")),
        None => Ok(()),
    }
}

fn unique<'a>(field: &str, ids: impl Iterator<Item = &'a String>) -> Checked {
    let mut seen = BTreeSet::new();
    for id in ids {
        if !seen.insert(id) {
            return Err(invalid(field, format!("'{id}' is used twice")));
        }
    }
    Ok(())
}

fn services(s: &Scenario, compose: &Value) -> Checked {
    let mut used = Vec::new();
    for v in [Version::V1, Version::V2] {
        let app = s.versions.get(v);
        used.push((format!("versions.{v}.service"), &app.service));
        origin_form(&format!("versions.{v}.ready.path"), &app.ready.path)?;
        let schema = s.schema.get(v);
        used.push((format!("schema.{v}.service"), &schema.service));
        command(&format!("schema.{v}"), &schema.command)?;
    }
    for t in &s.rollout.transitions {
        if let TransitionKind::Migrate(c) = &t.kind {
            let field = format!("rollout.transitions.{}", t.id.0);
            command(&field, &c.command)?;
            used.push((format!("{field}.service"), &c.service));
        }
    }
    for (name, support) in &s.support_services {
        let field = format!("support_services.{name}");
        if used.iter().any(|(_, other)| *other == name) {
            return Err(invalid(field, "is already an app or a migration"));
        }
        command(&field, &support.ready)?;
        used.push((field, name));
    }
    for (field, name) in used {
        let Some(service) = compose.get("services").and_then(|all| all.get(name)) else {
            return Err(invalid(
                field,
                format!("the Compose file has no service '{name}'"),
            ));
        };
        let sets_url = match service.get("environment") {
            Some(Value::Object(map)) => map.contains_key("DATABASE_URL"),
            Some(Value::Array(list)) => list
                .iter()
                .filter_map(Value::as_str)
                .any(|e| e.split('=').next() == Some("DATABASE_URL")),
            _ => false,
        };
        if sets_url {
            return Err(database_url(name));
        }
    }
    Ok(())
}

fn database_url(service: &str) -> ScenarioError {
    invalid(
        format!("services.{service}.environment.DATABASE_URL"),
        "Skew sets this itself, so that it only ever uses its own database",
    )
}

fn command(field: &str, words: &[String]) -> Checked {
    match words.first() {
        Some(program) if !program.is_empty() => Ok(()),
        _ => Err(invalid(format!("{field}.command"), "is empty")),
    }
}

fn transitions(rollout: &Rollout) -> Checked {
    let all = &rollout.transitions;
    let field = "rollout.transitions";
    unique(field, all.iter().map(|t| &t.id.0))?;
    if all.len() > MAX_TRANSITIONS {
        return Err(invalid(
            field,
            format!("at most {MAX_TRANSITIONS} are allowed"),
        ));
    }
    let index: BTreeMap<_, _> = all.iter().enumerate().map(|(n, t)| (&t.id, n)).collect();
    // For each transition, a bit for every transition that must come first.
    let mut needs = Vec::new();
    for t in all {
        let mut bits = 0u32;
        for id in &t.after {
            let n = index.get(id).ok_or_else(|| {
                invalid(
                    format!("{field}.{}.after", t.id.0),
                    format!("there is no transition '{}'", id.0),
                )
            })?;
            bits |= 1 << n;
        }
        needs.push(bits);
    }

    if rollout.outcomes.is_empty() {
        return Err(invalid("rollout.outcomes", "list complete, abort or both"));
    }
    for outcome in &rollout.outcomes {
        let kinds: Vec<_> = all.iter().map(|t| t.kind_for(*outcome)).collect();
        if *outcome == Outcome::Abort
            && !all
                .iter()
                .any(|t| t.kind == TransitionKind::Stop(Version::V1))
        {
            return Err(invalid(
                "rollout.outcomes",
                "abort replaces 'stop v1' with 'stop v2', but nothing stops v1",
            ));
        }
        running_versions(all, &kinds, &needs)?;
    }
    Ok(())
}

/// Follows every order the constraints allow, and checks each start and stop in it.
fn running_versions(all: &[Transition], kinds: &[TransitionKind], needs: &[u32]) -> Checked {
    let complete = (1u32 << all.len()) - 1;
    let mut seen = BTreeSet::new();
    let mut open = vec![(0u32, vec![Version::V1])];
    while let Some((done, running)) = open.pop() {
        if !seen.insert((done, running.clone())) {
            continue;
        }
        let enabled = (0..all.len()).filter(|n| done & (1 << n) == 0 && needs[*n] & !done == 0);
        let mut stuck = done != complete;
        for n in enabled {
            stuck = false;
            let mut next = running.clone();
            let problem = match kinds[n] {
                TransitionKind::Migrate(_) => None,
                TransitionKind::Start(v) if running.contains(&v) => {
                    Some(format!("{v} is already running at this point"))
                }
                TransitionKind::Start(v) => {
                    next.push(v);
                    next.sort();
                    None
                }
                TransitionKind::Stop(v) if !running.contains(&v) => {
                    Some(format!("{v} may not be running at this point"))
                }
                TransitionKind::Stop(_) if running.len() == 1 => {
                    Some("this could stop the last running version".into())
                }
                TransitionKind::Stop(v) => {
                    next.retain(|r| *r != v);
                    None
                }
            };
            if let Some(problem) = problem {
                return Err(invalid(
                    format!("rollout.transitions.{}", all[n].id.0),
                    problem,
                ));
            }
            open.push((done | 1 << n, next));
        }
        if stuck {
            return Err(invalid(
                "rollout.transitions",
                "the 'after' lists form a cycle",
            ));
        }
    }
    Ok(())
}

fn operations(s: &Scenario) -> Checked {
    let all = || s.setup.iter().chain(&s.operations).chain(&s.probes);
    unique("operations", all().map(|o| &o.id.0))?;
    let ever: BTreeSet<_> = all().flat_map(|o| o.capture.keys()).collect();
    let mut made = BTreeSet::new();
    for op in all() {
        let field = format!("operations.{}", op.id.0);
        if op.only.as_ref().is_some_and(Vec::is_empty) {
            return Err(invalid(format!("{field}.only"), "is empty"));
        }
        for request in std::iter::once(&op.request).chain(op.variants.values()) {
            if !METHODS.contains(&request.method.as_str()) {
                return Err(invalid(
                    format!("{field}.request.method"),
                    format!("unknown method '{}'", request.method),
                ));
            }
            let path = format!("{field}.request.path");
            origin_form(&path, &request.path)?;
            let mut texts = vec![(path, &request.path)];
            for (name, value) in &request.headers {
                header_name(&format!("{field}.request.headers"), name)?;
                let header = format!("{field}.request.headers.{name}");
                if value.contains(char::is_control) {
                    return Err(invalid(header, "must not contain control characters"));
                }
                texts.push((header, value));
            }
            for (path, text) in texts {
                for name in placeholders(text)
                    .ok_or_else(|| invalid(&path, "a '{' or '}' has no partner"))?
                {
                    if !ever.contains(&name) {
                        return Err(invalid(path, format!("nothing captures '{name}'")));
                    }
                    if !made.contains(&name) {
                        return Err(invalid(
                            path,
                            format!("'{name}' is used before it is captured"),
                        ));
                    }
                }
            }
        }
        for (name, capture) in &op.capture {
            let field = format!("{field}.capture.{name}");
            match (&capture.path, &capture.header, &capture.cookie) {
                (Some(path), None, None) => path_syntax(&format!("{field}.path"), path)?,
                (None, Some(header), None) => header_name(&format!("{field}.header"), header)?,
                (None, None, Some(cookie)) => header_name(&format!("{field}.cookie"), cookie)?,
                _ => return Err(invalid(field, "needs one of path, header and cookie")),
            }
        }
        made.extend(op.capture.keys().cloned());
    }
    if let Some(op) = s
        .setup
        .iter()
        .chain(&s.operations)
        .find(|o| o.mutates.is_some())
    {
        let field = format!("operations.{}.mutates", op.id.0);
        return Err(invalid(
            field,
            "is only for probes; other operations may always change data",
        ));
    }
    for probe in &s.probes {
        let field = format!("probes.{}", probe.id.0);
        let reads_only = std::iter::once(&probe.request)
            .chain(probe.variants.values())
            .all(|r| r.method == "GET" || r.method == "HEAD");
        if !reads_only && !probe.observational && probe.mutates.is_none() {
            return Err(invalid(
                field,
                "a probe must not change data; use GET or HEAD, or set 'observational: true' with a reason",
            ));
        }
        if (!reads_only || probe.mutates.is_some())
            && probe.reason.as_deref().unwrap_or("").trim().is_empty()
        {
            return Err(invalid(
                format!("{field}.reason"),
                "is required with 'observational: true' or 'mutates: acknowledged'",
            ));
        }
    }
    Ok(())
}

/// Header and cookie names follow the same rule: letters, digits and a few signs.
fn header_name(field: &str, name: &str) -> Checked {
    let is_token = |b: u8| b.is_ascii_alphanumeric() || b"!#$%&'*+-.^_`|~".contains(&b);
    match !name.is_empty() && name.bytes().all(is_token) {
        true => Ok(()),
        false => Err(invalid(field, format!("'{name}' is not a valid name"))),
    }
}

/// The path is appended to the app's address, so it must not be able to change the host.
fn origin_form(field: &str, path: &str) -> Checked {
    if path.starts_with('/') && !path.contains(|c: char| c.is_whitespace() || c.is_control()) {
        Ok(())
    } else {
        Err(invalid(
            field,
            format!("'{path}' must start with '/' and contain no spaces"),
        ))
    }
}

/// The names in `{...}`, or `None` if the braces don't match.
fn placeholders(path: &str) -> Option<Vec<String>> {
    let mut names = Vec::new();
    let mut rest = path;
    while let Some(open) = rest.find(['{', '}']) {
        let (name, after) = rest[open..].strip_prefix('{')?.split_once('}')?;
        if name.is_empty() || name.contains(['{', '/']) {
            return None;
        }
        names.push(name.to_string());
        rest = after;
    }
    Some(names)
}

/// Paths into a response support `$`, `.name`, `[0]` and `[*]` only.
fn path_syntax(field: &str, path: &str) -> Checked {
    match JsonPath::parse(path) {
        Ok(_) => Ok(()),
        Err(at) => Err(invalid(
            field,
            format!("'{path}' is not a path, see position {at}; use $, .name, [0] and [*]"),
        )),
    }
}
