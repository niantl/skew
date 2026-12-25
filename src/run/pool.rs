//! Several runners at once. Each has its own database server, networks, forwarders and apps, so they share
//! nothing but images.

use std::collections::BTreeMap;
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc;

use super::compose::Resolved;
use super::execute::Runner;
use super::{Execute, HarnessError};
use crate::explore::Tables;
use crate::plan::{self, RunPlan};
use crate::scenario::Scenario;
use crate::trace::{InvalidReason, RunStatus, Timing, Trace};

pub struct Pool {
    /// Never empty. The first one does everything that isn't a list of plans.
    runners: Vec<Runner>,
}

/// How many workers fit into the memory that is free now. Each needs a database, two apps, a migration and the
/// support services.
pub fn default_workers(s: &Scenario, schedules: usize) -> usize {
    if !pays_off(schedules) {
        return 1;
    }
    const DATABASE_MB: u64 = 256;
    let free = std::fs::read_to_string("/proc/meminfo")
        .ok()
        .and_then(|text| {
            let line = text.lines().find_map(|l| l.strip_prefix("MemAvailable:"))?;
            line.split_whitespace().next()?.parse::<u64>().ok()
        });
    let cpus = std::thread::available_parallelism().map_or(1, |n| n.get());
    let containers = 3 + s.support_services.len() as u64;
    let each = DATABASE_MB + containers * s.limits.memory_mb;
    workers_for(free.unwrap_or(0) / 1024, each, cpus)
}

/// A second worker takes about 54 s to start and clean up, and then saves 0.7 s per schedule
/// (docs/evidence/p7/scaling-30).
/// shortcut: measured on one computer, measure again if others behave differently.
fn pays_off(schedules: usize) -> bool {
    schedules >= 80
}

fn workers_for(free_mb: u64, each_mb: u64, cpus: usize) -> usize {
    ((free_mb / each_mb.max(1)) as usize).clamp(1, cpus.div_ceil(2).max(1))
}

impl Pool {
    pub fn start(
        s: &Scenario,
        services: &Resolved,
        runs: &Path,
        stop: &Arc<AtomicBool>,
        workers: usize,
    ) -> Result<Pool, HarnessError> {
        // One after another: Docker creates containers no faster at once, and a long queue runs into the time limit.
        // If one fails, those before it clean up when they are dropped.
        let runners = (0..workers.max(1))
            .map(|_| Runner::start(s, services.clone(), runs, stop.clone()))
            .collect::<Result<_, _>>()?;
        Ok(Pool { runners })
    }

    /// The folder of the first worker, for reports and replay files.
    pub fn folder(&self) -> &Path {
        self.runners[0].folder()
    }

    pub fn image_layers(&self) -> Result<BTreeMap<String, String>, HarnessError> {
        self.runners[0].session.image_layers()
    }

    /// Cleans up every worker, also if one of them fails.
    pub fn finish(self) -> Result<Vec<Timing>, HarnessError> {
        let all: Vec<_> = self.runners.into_iter().map(Runner::finish).collect();
        Ok(all.into_iter().collect::<Result<Vec<_>, _>>()?.concat())
    }
}

impl Execute for Pool {
    fn execute(&mut self, s: &Scenario, plan: &RunPlan) -> Trace {
        self.runners[0].execute(s, plan)
    }

    /// Hands the traces over in the order of the plans, whoever finishes first.
    fn execute_all(
        &mut self,
        s: &Scenario,
        plans: &[RunPlan],
        each: &mut dyn FnMut(Trace) -> bool,
    ) {
        let next = AtomicUsize::new(0);
        let enough = AtomicBool::new(false);
        let active = AtomicUsize::new(self.runners.len());
        let (sender, results) = mpsc::channel();
        std::thread::scope(|threads| {
            for runner in &mut self.runners {
                let (sender, next, enough, active) = (sender.clone(), &next, &enough, &active);
                threads.spawn(move || {
                    while !enough.load(Ordering::Relaxed) {
                        let n = next.fetch_add(1, Ordering::Relaxed);
                        let Some(plan) = plans.get(n) else { break };
                        let trace = runner.execute(s, plan);
                        let failed =
                            matches!(trace.status, RunStatus::Invalid(InvalidReason::Harness(_)));
                        let _ = sender.send((n, trace));
                        // A broken worker fails at once, so it would use up the plans of the others.
                        if failed && !runner.execute(s, &plan::r1(s)).is_valid() && !is_last(active)
                        {
                            break;
                        }
                    }
                });
            }
            drop(sender);
            in_order(results.iter(), |trace| {
                let go_on = each(trace);
                if !go_on {
                    enough.store(true, Ordering::Relaxed);
                }
                go_on
            });
        });
    }

    fn self_test(&mut self) -> Result<bool, String> {
        self.runners[0].self_test()
    }

    fn tables(&mut self, s: &Scenario, plan: &RunPlan) -> Result<Tables, String> {
        self.runners[0].tables(s, plan)
    }
}

/// Whether nobody else is left. If somebody is, the caller no longer counts.
fn is_last(active: &AtomicUsize) -> bool {
    let leave = |n: usize| (n > 1).then(|| n - 1);
    active
        .try_update(Ordering::Relaxed, Ordering::Relaxed, leave)
        .is_err()
}

/// Passes on numbered items in order, and drops the rest once `each` says no.
fn in_order<T>(items: impl Iterator<Item = (usize, T)>, mut each: impl FnMut(T) -> bool) {
    let mut early = BTreeMap::new();
    let mut next = 0;
    let mut go_on = true;
    for (n, item) in items {
        early.insert(n, item);
        while let Some(item) = early.remove(&next) {
            next += 1;
            go_on = go_on && each(item);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn results_come_in_order_and_stop_when_told() {
        let run = |last: char| {
            let mut seen = String::new();
            in_order([(2, 'c'), (0, 'a'), (3, 'd'), (1, 'b')].into_iter(), |c| {
                seen.push(c);
                c != last
            });
            seen
        };
        assert_eq!(run('z'), "abcd");
        assert_eq!(run('b'), "ab");
    }

    #[test]
    fn the_last_worker_stays() {
        let active = AtomicUsize::new(3);
        assert_eq!(
            [(); 4].map(|()| is_last(&active)),
            [false, false, true, true]
        );
    }

    #[test]
    fn a_short_run_needs_one_worker() {
        let file = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/fixtures/apps/stable/scenario.yaml"
        );
        let s = crate::scenario::load(Path::new(file)).unwrap();
        assert_eq!(default_workers(&s, 1), 1);
        assert_eq!([79, 80].map(pays_off), [false, true]);
    }

    #[test]
    fn memory_and_processors_limit_the_workers() {
        assert_eq!(workers_for(1_500, 640, 4), 2);
        assert_eq!(workers_for(100, 640, 4), 1);
        assert_eq!(workers_for(64_000, 640, 4), 2);
        assert_eq!(workers_for(64_000, 640, 1), 1);
    }
}
