//! What a user gets to see. Every report is made from the same facts, and none contains a secret.

pub mod json;
pub mod terminal;

use std::time::Duration;

use serde_json::Value;

use crate::attribute::{Attribution, Change};
use crate::compare::{Class, Finding};
use crate::explore::{Experiment, Group, OK};
use crate::scenario::{Mutates, Scenario};
use crate::signature::Signature;
use crate::trace::redact;

/// Measured by the caller, because the experiment doesn't include starting and cleaning up.
#[derive(Debug, Clone, Copy, Default)]
pub struct Times {
    pub setup: Duration,
    pub total: Duration,
}

/// Every secret of every run.
fn secrets(e: &Experiment) -> Vec<String> {
    let mut all: Vec<String> = e.traces().flat_map(|t| t.secrets.iter().cloned()).collect();
    all.sort();
    all.dedup();
    all
}

/// A value from a response or the database, without secrets.
fn visible(value: &Value, at: Option<&Signature>, secrets: &[String]) -> Value {
    let last = at.and_then(|s| s.path.rsplit('.').next());
    if last.is_some_and(redact::is_sensitive) {
        return redact::REDACTED.into();
    }
    let mut value = value.clone();
    redact::redact(&mut value, secrets);
    value
}

/// The finding of a group in the schedule that showed it first.
fn example<'a>(e: &'a Experiment, g: &Group) -> Option<&'a Finding> {
    let findings = e.schedules.get(g.first)?.judgement.findings();
    findings.iter().find(|f| f.signature == g.signature)
}

/// What is not a confirmed failure, once for each class and identity, with the number of schedules.
fn others(e: &Experiment) -> Vec<(&Finding, usize)> {
    let mut all: Vec<(&Finding, usize)> = Vec::new();
    for (_, f) in e
        .findings()
        .filter(|(_, f)| !crate::explore::is_failure(f.class))
    {
        let same =
            |(k, _): &&mut (&Finding, usize)| k.class == f.class && k.signature == f.signature;
        match all.iter_mut().find(same) {
            Some((_, count)) => *count += 1,
            None => all.push((f, 1)),
        }
    }
    all
}

/// Only this is the unqualified result. Anything unclear or incomplete makes it impossible.
fn summary(e: &Experiment, s: &Scenario) -> Option<String> {
    let clean = e.exit_code(s) == OK
        && !e
            .findings()
            .any(|(_, f)| f.class != Class::ExpectedDifference);
    clean.then(|| match e.is_complete() {
        true => "NO_VIOLATION_FOUND".into(),
        false => format!(
            "NO_VIOLATION_FOUND in {} of {} schedules",
            e.schedules.len(),
            e.legal
        ),
    })
}

fn describe(change: &Change) -> String {
    match change {
        Change::Version(op, to) => format!("the version of '{}' to {to}", op.0),
        Change::Position(id) => format!("the position of '{}'", id.0),
        Change::Outcome => "the outcome from abort to complete".into(),
    }
}

/// The standard wording of section 16.3 of the plan. It never claims a cause.
fn factors(a: &Attribution) -> Vec<String> {
    let said = a.factors.iter().map(|f| {
        format!(
            "In this scenario and schedule, changing {} removed the divergence in {} of {} runs.",
            describe(&f.change),
            f.runs,
            f.runs
        )
    });
    said.collect()
}

fn acknowledged_probes(s: &Scenario) -> impl Iterator<Item = (&str, &str)> {
    let known = s
        .probes
        .iter()
        .filter(|p| p.mutates == Some(Mutates::Acknowledged));
    known.map(|p| (p.id.0.as_str(), p.reason.as_deref().unwrap_or("")))
}
