//! The report as JSON, for other programs. `format` changes when a field changes its meaning.

use serde_json::{Value, json};

use super::{
    Times, acknowledged_probes, describe, example, factors, others, secrets, summary, visible,
};
use crate::attribute::Change;
use crate::compare::Finding;
use crate::compare::judge::Judgement;
use crate::explore::Experiment;
use crate::scenario::Scenario;
use crate::schedule::text;
use crate::trace::redact;

const FORMAT: u32 = 1;

pub fn report(e: &Experiment, s: &Scenario, times: Times, seed: Option<u64>) -> Value {
    let secrets = secrets(e);
    let finding = |f: &Finding| {
        let show = |v: &Option<Value>| v.as_ref().map(|v| visible(v, Some(&f.signature), &secrets));
        json!({
            "class": f.class,
            "identity": f.signature,
            "expected": show(&f.expected),
            "actual": show(&f.actual),
            "note": f.note.as_ref().map(|n| redact::redact_text(n, &secrets)),
            "downstream": f.downstream,
        })
    };
    let changes = |all: &[Change]| all.iter().map(describe).collect::<Vec<_>>();
    let confirmed = e.groups.iter().map(|g| {
        let trace = &e.schedules[g.first].trace;
        json!({
            "finding": example(e, g).map(finding),
            "reruns": { "same": crate::explore::REPEATS, "of": crate::explore::REPEATS },
            "schedules": g.count,
            "first_schedule": text::print(trace.plan.explored(s)),
            "outcome": trace.plan.kind.outcome(),
            "attribution": g.attribution.as_ref().map(|a| json!({
                "necessary_in_this_context": factors(a),
                "schedules_without_it": a.factors.iter().map(|f| &f.schedule).collect::<Vec<_>>(),
                "not_necessary": changes(&a.not_necessary),
                "not_tested": a.not_tested.iter().map(|(c, why)| json!({"change": describe(c), "why": why})).collect::<Vec<_>>(),
                "labels": a.labels,
            })),
            "database": g.database.as_ref().map(|d| match d {
                Ok(rows) => json!(rows.iter().map(|r| json!({
                    "table": r.table,
                    "in_failing_run": r.in_failing_run,
                    "row": visible(&r.row, None, &secrets),
                })).collect::<Vec<_>>()),
                Err(why) => json!({"unknown": redact::redact_text(why, &secrets)}),
            }),
        })
    });
    let unjudged = e
        .schedules
        .iter()
        .filter(|j| matches!(j.judgement, Judgement::Inconclusive(_)));
    let inconclusive = e
        .schedules
        .iter()
        .filter(|j| is_inconclusive(&j.judgement))
        .count();
    let executed = e.schedules.len();
    json!({
        "format": FORMAT,
        "tool": env!("CARGO_PKG_VERSION"),
        "scenario": s.name,
        "result": summary(e, s),
        "exit_code": e.exit_code(s),
        "schedules": {
            "legal": e.legal,
            "executed": executed,
            "coverage": executed as f64 / e.legal.max(1) as f64,
            "complete": e.is_complete(),
            "valid": e.schedules.iter().filter(|j| j.trace.is_valid()).count(),
            "inconclusive": inconclusive,
            "stopped": e.stopped,
            "seed": seed,
        },
        "seconds": {
            "setup": times.setup.as_secs_f64(),
            "first_finding": e.first_finding.map(|t| t.as_secs_f64()),
            "total": times.total.as_secs_f64(),
        },
        "blocked": e.blocked.as_ref().map(|b| redact::redact_text(b, &secrets)),
        "confirmed": confirmed.collect::<Vec<_>>(),
        "other": others(e).into_iter().map(|(f, n)| json!({"finding": finding(f), "schedules": n})).collect::<Vec<_>>(),
        "without_rollout": e.broken_alone(s).iter().map(|(t, f)| json!({"finding": finding(f), "run": t.plan.kind})).collect::<Vec<_>>(),
        "not_judged": unjudged.map(|j| json!({
            "schedule": text::print(j.trace.plan.explored(s)),
            "why": match &j.judgement {
                Judgement::Inconclusive(why) => redact::redact_text(why, &secrets),
                Judgement::Judged(_) => String::new(),
            },
        })).collect::<Vec<_>>(),
        "invalid_runs": e.invalid().map(|(t, why)| json!({
            "run": t.plan.kind,
            "schedule": text::print(t.plan.explored(s)),
            "why": redact::redact_text(&why.to_string(), &secrets),
        })).collect::<Vec<_>>(),
        // Every schedule in the order it ran, so that other orders can be scored without running them.
        "runs": e.schedules.iter().map(|j| json!({
            "schedule": text::print(j.trace.plan.explored(s)),
            "outcome": j.trace.plan.kind.outcome(),
            "valid": j.trace.is_valid(),
            "inconclusive": is_inconclusive(&j.judgement),
            "findings": j.judgement.findings().iter().map(|f| json!({
                "class": f.class, "identity": f.signature, "downstream": f.downstream,
            })).collect::<Vec<_>>(),
            "ms": j.trace.timings.iter().map(|t| t.ms).sum::<u64>(),
        })).collect::<Vec<_>>(),
        "rules": s.rules.iter().enumerate().map(|(n, r)| {
            let count = e.uses.get(n).copied().unwrap_or_default();
            json!({"kind": r.kind.name(), "op": r.op, "path": r.path.to_string(), "reason": r.reason, "used": count.used, "hidden": count.hidden})
        }).collect::<Vec<_>>(),
        "probes_that_change_data": acknowledged_probes(s).map(|(id, reason)| json!({"probe": id, "reason": reason})).collect::<Vec<_>>(),
    })
}

pub(super) fn is_inconclusive(j: &Judgement) -> bool {
    match j {
        Judgement::Inconclusive(_) => true,
        Judgement::Judged(all) => all
            .iter()
            .any(|f| f.class == crate::compare::Class::Inconclusive),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::explore::testing::{Fake, options};
    use crate::plan::{self, PlanKind, RunPlan, Step};
    use crate::report::terminal;
    use crate::run::Execute;
    use crate::scenario::testing::example;
    use crate::scenario::{Outcome, Version};
    use crate::trace::Trace;

    /// Adds a captured secret to every run.
    struct Leaky<F>(Fake<F>);

    impl<F> Execute for Leaky<F>
    where
        Fake<F>: Execute,
    {
        fn execute(&mut self, s: &Scenario, plan: &RunPlan) -> Trace {
            let mut trace = self.0.execute(s, plan);
            trace.secrets = vec!["tok-12345".into()];
            trace
        }
        fn self_test(&mut self) -> Result<bool, String> {
            Ok(true)
        }
        fn tables(
            &mut self,
            _: &Scenario,
            plan: &RunPlan,
        ) -> Result<crate::explore::Tables, String> {
            let row = json!({"token": "abc", "text": format!("{:?} tok-12345", plan.kind)});
            Ok([("t".to_string(), vec![row])].into())
        }
    }

    #[test]
    fn reports_have_every_item_and_no_secret() {
        let s = example();
        let steps = "!expand !start_v2 !backfill update-address@v1 read-address@v2 !stop_v1";
        let plan = plan::schedule(
            &s,
            Outcome::Complete,
            text::parse(steps, &s, Outcome::Complete).unwrap(),
        );
        let app = |p: &RunPlan, n: usize, v: Version| {
            let wrong = matches!(p.kind, PlanKind::Schedule(_))
                && v == Version::V2
                && matches!(&p.steps[n], Step::Op { op, .. } if op.0 == "read-address");
            Ok(
                json!({"x": if wrong { "old tok-12345" } else { "new" }, "password": if wrong { "hunter2" } else { "other" }}),
            )
        };
        let e = Experiment::run(&mut Leaky(Fake(app)), &s, [plan], &options(true));
        assert_eq!(e.groups.len(), 2);
        let value = report(&e, &s, Times::default(), None);
        assert_eq!(value["runs"].as_array().unwrap().len(), 1);
        assert_eq!(value["runs"][0]["schedule"], steps);
        assert_eq!(value["runs"][0]["findings"].as_array().unwrap().len(), 2);
        for field in ["legal", "executed", "coverage", "valid", "inconclusive"] {
            assert!(
                value["schedules"].get(field).is_some_and(|v| !v.is_null()),
                "{field}"
            );
        }
        for field in ["setup", "first_finding", "total"] {
            assert!(value["seconds"][field].is_number(), "{field}");
        }
        assert_eq!(value["format"], 1);
        let printed = terminal::report(&e, &s, Times::default());
        for text in [value.to_string(), printed.clone()] {
            for secret in ["tok-12345", "hunter2", "abc"] {
                assert!(!text.contains(secret), "{secret} in {text}");
            }
            assert!(!text.to_lowercase().contains("proved"));
            assert!(text.contains("In this scenario and schedule, changing the version of 'read-address' to v1 removed the divergence in 3 of 3 runs."), "{text}");
        }
        assert!(!printed.contains("NO_VIOLATION_FOUND"));
    }

    #[test]
    fn a_partial_clean_run_says_how_much_it_covered() {
        let s = example();
        let plan = |text| {
            plan::schedule(
                &s,
                Outcome::Complete,
                text::parse(text, &s, Outcome::Complete).unwrap(),
            )
        };
        let one = plan("!expand !start_v2 !backfill update-address@v1 read-address@v2 !stop_v1");
        let options = crate::explore::Options {
            legal: 30,
            ..options(false)
        };
        let e = Experiment::run(
            &mut Fake(|_: &RunPlan, _, _| Ok(json!(1))),
            &s,
            [one],
            &options,
        );
        assert!(
            terminal::report(&e, &s, Times::default())
                .contains("NO_VIOLATION_FOUND in 1 of 30 schedules\n")
        );
    }
}
