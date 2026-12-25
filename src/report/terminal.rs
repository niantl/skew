//! The report on the terminal.

use std::fmt::Write;

use serde_json::Value;

use super::{
    Times, acknowledged_probes, describe, example, factors, others, secrets, summary, visible,
};
use crate::compare::{Class, Finding};
use crate::explore::{Experiment, Group, REPEATS, is_failure};
use crate::plan::RunPlan;
use crate::scenario::Scenario;
use crate::schedule::text;
use crate::trace::redact;

/// More rows or runs than this are only counted.
const MOST_SHOWN: usize = 6;

/// Only call this after everything was cleaned up: a failed cleanup must not follow a clean result.
pub fn report(e: &Experiment, s: &Scenario, times: Times) -> String {
    let secrets = secrets(e);
    let mut out = String::new();
    let clear = |text: &str| redact::redact_text(text, &secrets);
    for (trace, reason) in e.invalid().take(MOST_SHOWN) {
        let _ = writeln!(
            out,
            "INVALID RUN {}\n  {}",
            which(&trace.plan, s),
            clear(&reason.to_string())
        );
    }
    let more = e.invalid().count().saturating_sub(MOST_SHOWN);
    if more > 0 {
        let _ = writeln!(
            out,
            "... and {more} more invalid runs, all listed in the JSON report"
        );
    }
    if let Some(why) = &e.blocked {
        let _ = writeln!(out, "INCONCLUSIVE: {}", clear(why));
    }
    for g in &e.groups {
        if let Some(f) = example(e, g) {
            finding(&mut out, f, &secrets);
            group(&mut out, g, e, s, &secrets);
        }
    }
    for (f, count) in others(e) {
        finding(&mut out, f, &secrets);
        let _ = writeln!(out, "  in {count} of {} schedules", e.schedules.len());
    }
    for (trace, f) in e.broken_alone(s) {
        finding(&mut out, &f, &secrets);
        let alone = if is_failure(f.class) {
            ", so it needs no rollout"
        } else {
            ""
        };
        let _ = writeln!(out, "  in {:?}{alone}", trace.plan.kind);
    }
    for (rule, count) in s.rules.iter().zip(&e.uses) {
        let op = rule.op.as_ref().map_or("*", |o| &o.0);
        let reason = rule
            .reason
            .as_ref()
            .map(|r| format!(" ({r})"))
            .unwrap_or_default();
        let name = format!("{} for {op} {}{reason}", rule.kind.name(), rule.path);
        let _ = match count.used {
            0 => writeln!(out, "warning: the rule {name} was never used"),
            used => writeln!(
                out,
                "rule {name}: used {used} times, hid {} differences",
                count.hidden
            ),
        };
    }
    for (id, reason) in acknowledged_probes(s) {
        let _ = writeln!(
            out,
            "note: the probe '{id}' may change data ({reason}); later probes depend on it"
        );
    }
    if let Some(result) = summary(e, s) {
        let _ = writeln!(out, "{result}");
    }
    let run = e.schedules.len();
    let valid = e.schedules.iter().filter(|j| j.trace.is_valid()).count();
    let unclear = e
        .schedules
        .iter()
        .filter(|j| super::json::is_inconclusive(&j.judgement))
        .count();
    let _ = writeln!(
        out,
        "schedules: {run} of {} legal ones run ({:.0}%), {valid} valid, {unclear} inconclusive; {} extra runs to confirm and explain",
        e.legal,
        100.0 * run as f64 / e.legal.max(1) as f64,
        e.reruns.len()
    );
    if let Some(why) = &e.stopped {
        let _ = writeln!(out, "stopped early: {why}");
    }
    let first = e
        .first_finding
        .map(|t| format!(", first finding after {:.0} s", t.as_secs_f64()));
    let _ = writeln!(
        out,
        "time: {:.0} s in total, {:.0} s of it setup{}",
        times.total.as_secs_f64(),
        times.setup.as_secs_f64(),
        first.unwrap_or_default()
    );
    out
}

fn which(plan: &RunPlan, s: &Scenario) -> String {
    format!("{:?}: {}", plan.kind, text::print(plan.explored(s)))
}

fn finding(out: &mut String, f: &Finding, secrets: &[String]) {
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
    if f.class != Class::Inconclusive {
        let show = |v: &Option<Value>| match v {
            None => "nothing".to_string(),
            Some(v) => shorten(&visible(v, Some(&f.signature), secrets).to_string()),
        };
        let _ = writeln!(
            out,
            "  expected: {}\n  actual:   {}",
            show(&f.expected),
            show(&f.actual)
        );
    }
    if let Some(op) = &f.signature.origin {
        let _ = writeln!(out, "  this value was sent by: {}", op.0);
    }
    if let Some(note) = &f.note {
        let _ = writeln!(out, "  note: {}", redact::redact_text(note, secrets));
    }
}

fn group(out: &mut String, g: &Group, e: &Experiment, s: &Scenario, secrets: &[String]) {
    let _ = writeln!(
        out,
        "  schedule: {}",
        which(&e.schedules[g.first].trace.plan, s)
    );
    let _ = writeln!(
        out,
        "  evidence: the same failure in {REPEATS} of {REPEATS} reruns, and in {} of {} schedules",
        g.count,
        e.schedules.len()
    );
    if let Some(a) = &g.attribution {
        for sentence in factors(a) {
            let _ = writeln!(out, "  {sentence}");
        }
        if a.factors.is_empty() {
            let _ = writeln!(
                out,
                "  no single change removed it, so its cause is only suspected"
            );
        }
        if !a.not_necessary.is_empty() {
            let all: Vec<String> = a.not_necessary.iter().map(describe).collect();
            let _ = writeln!(out, "  still there after changing: {}", all.join("; "));
        }
        for (change, why) in &a.not_tested {
            let _ = writeln!(out, "  not tested: {}, because {why}", describe(change));
        }
        if !a.labels.is_empty() {
            let all: Vec<String> = a.labels.iter().map(ToString::to_string).collect();
            let _ = writeln!(out, "  kind: {}", all.join(", "));
        }
    }
    match &g.database {
        None => {}
        Some(Err(why)) => {
            let _ = writeln!(
                out,
                "  database: unknown: {}",
                redact::redact_text(why, secrets)
            );
        }
        Some(Ok(rows)) => {
            let _ = writeln!(
                out,
                "  database: {} rows differ from a run whose rollout ended before the first explored request (shown, not judged)",
                rows.len()
            );
            for r in rows.iter().take(MOST_SHOWN) {
                let side = if r.in_failing_run {
                    "here only "
                } else {
                    "there only"
                };
                let row = shorten(&visible(&r.row, None, secrets).to_string());
                let _ = writeln!(out, "    {side} {}: {row}", r.table);
            }
        }
    }
}

fn shorten(text: &str) -> String {
    const MOST: usize = 200;
    match text.char_indices().nth(MOST) {
        Some((end, _)) => format!("{}...", &text[..end]),
        None => text.into(),
    }
}
