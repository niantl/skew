//! The report on the terminal.

use std::fmt::Write;

use serde_json::Value;

use crate::compare::judge::Judgement;
use crate::compare::{Class, Finding};
use crate::explore::{Experiment, OK};
use crate::plan::RunPlan;
use crate::scenario::Scenario;
use crate::schedule::text;
use crate::trace::{Trace, redact};

/// Only call this after everything was cleaned up: a failed cleanup must not follow a clean result.
pub fn report(e: &Experiment, s: &Scenario) -> String {
    let mut out = String::new();
    for (trace, reason) in e.invalid() {
        let _ = writeln!(out, "INVALID RUN {}\n  {reason}", describe(&trace.plan, s));
    }
    if let Some(why) = &e.blocked {
        let _ = writeln!(out, "INCONCLUSIVE: {why}");
    }
    for judged in &e.schedules {
        if let (Judgement::Inconclusive(why), true) = (&judged.judgement, judged.trace.is_valid()) {
            let _ = writeln!(
                out,
                "INCONCLUSIVE {}\n  {why}",
                describe(&judged.trace.plan, s)
            );
        }
    }
    for (trace, f) in e.findings() {
        finding(&mut out, f, trace, s);
    }
    let valid = e.schedules.iter().filter(|j| j.trace.is_valid()).count();
    if e.exit_code() == OK && e.findings().next().is_none() {
        out += "NO_VIOLATION_FOUND\n";
    }
    let _ = writeln!(out, "schedules: {} run, {valid} valid", e.schedules.len());
    out
}

fn describe(plan: &RunPlan, s: &Scenario) -> String {
    format!("{:?}: {}", plan.kind, text::print(plan.explored(s)))
}

fn finding(out: &mut String, f: &Finding, trace: &Trace, s: &Scenario) {
    let class = match serde_json::to_value(f.class) {
        Ok(Value::String(class)) => class,
        _ => String::new(),
    };
    let downstream = if f.downstream {
        " (downstream of an earlier divergence)"
    } else {
        ""
    };
    let _ = writeln!(out, "{class}{downstream}\n  {}", f.signature);
    let _ = writeln!(out, "  schedule: {}", text::print(trace.plan.explored(s)));
    if f.class != Class::Inconclusive {
        let sensitive = f
            .signature
            .path
            .rsplit('.')
            .next()
            .is_some_and(redact::is_sensitive);
        let show = |v: &Option<Value>| match v {
            None => "nothing".to_string(),
            Some(_) if sensitive => redact::REDACTED.into(),
            Some(v) => {
                let mut v = v.clone();
                redact::redact(&mut v, &trace.secrets);
                shorten(&v.to_string())
            }
        };
        let _ = writeln!(
            out,
            "  expected: {}\n  actual:   {}",
            show(&f.expected),
            show(&f.actual)
        );
    }
    if let Some(note) = &f.note {
        let _ = writeln!(out, "  note: {note}");
    }
}

fn shorten(text: &str) -> String {
    const MOST: usize = 200;
    match text.char_indices().nth(MOST) {
        Some((end, _)) => format!("{}...", &text[..end]),
        None => text.into(),
    }
}
