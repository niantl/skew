//! The order in which schedules are run (section 14.1 of the plan).

use std::cmp::Reverse;
use std::collections::{BTreeSet, BinaryHeap, HashMap};

use rand_chacha::ChaCha8Rng;
use rand_chacha::rand_core::{Rng, SeedableRng};

use crate::plan::{RunPlan, Step};
use crate::schedule::text;

/// The most schedules `systematic` sorts. Above this it takes a random sample of this size.
pub const SYSTEMATIC_LIMIT: usize = 5_000;
const SAMPLE_SEED: u64 = 1;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Order {
    Exhaustive,
    Systematic,
    Random { seed: u64 },
}

pub struct Ordered {
    pub plans: Vec<RunPlan>,
    /// How many schedules there were, if only a sample of them was kept.
    pub sampled_from: Option<usize>,
}

pub fn order(mut plans: Vec<RunPlan>, order: &Order) -> Ordered {
    let mut sampled_from = None;
    match order {
        Order::Exhaustive => {}
        Order::Random { seed } => shuffle(&mut plans, *seed),
        Order::Systematic => {
            if plans.len() > SYSTEMATIC_LIMIT {
                sampled_from = Some(plans.len());
                shuffle(&mut plans, SAMPLE_SEED);
                plans.truncate(SYSTEMATIC_LIMIT);
            }
            plans = systematic(plans);
        }
    }
    Ordered {
        plans,
        sampled_from,
    }
}

/// Fisher-Yates with ChaCha8, so that a seed gives the same order everywhere.
fn shuffle<T>(items: &mut [T], seed: u64) {
    let mut random = ChaCha8Rng::seed_from_u64(seed);
    for n in (1..items.len()).rev() {
        // Numbers from the incomplete last block would favour some positions.
        let choices = n as u64 + 1;
        let limit = u64::MAX - u64::MAX % choices;
        let pick = std::iter::repeat_with(|| random.next_u64())
            .find(|x| *x < limit)
            .unwrap_or(0);
        items.swap(n, (pick % choices) as usize);
    }
}

/// For each pair of operations, where and on which version both of them ran.
pub fn features(plan: &RunPlan) -> Vec<String> {
    let mut done: BTreeSet<&str> = BTreeSet::new();
    let mut placed = Vec::new();
    for step in &plan.steps {
        match step {
            Step::Transition(id) => {
                done.insert(&id.0);
            }
            Step::Op { op, version } => {
                let phase: Vec<&str> = done.iter().copied().collect();
                placed.push(format!("{}@{version} after [{}]", op.0, phase.join(" ")));
            }
        }
    }
    let pairs = placed.iter().enumerate();
    pairs
        .flat_map(|(n, a)| placed[n + 1..].iter().map(move |b| format!("{a}, {b}")))
        .collect()
}

/// Always takes the schedule with the most features not seen yet; the text decides ties.
fn systematic(plans: Vec<RunPlan>) -> Vec<RunPlan> {
    let mut ids: HashMap<String, usize> = HashMap::new();
    let mut entries: Vec<Option<(RunPlan, Vec<usize>)>> = Vec::new();
    let mut heap = BinaryHeap::new();
    for plan in plans {
        let found: Vec<usize> = features(&plan)
            .into_iter()
            .map(|f| {
                let next = ids.len();
                *ids.entry(f).or_insert(next)
            })
            .collect();
        // The outcome keeps apart two schedules that are written the same way.
        let text = format!("{} {:?}", text::print(&plan.steps), plan.kind);
        heap.push((found.len(), Reverse(text), entries.len()));
        entries.push(Some((plan, found)));
    }
    let mut seen = vec![false; ids.len()];
    let mut result = Vec::new();
    // What a schedule adds can only shrink, so an old count is an upper bound. If the top one is still
    // right when counted again, nothing else can beat it.
    while let Some((bound, text, n)) = heap.pop() {
        let Some((_, found)) = &entries[n] else {
            continue;
        };
        let gain = found.iter().filter(|f| !seen[**f]).count();
        if gain < bound {
            heap.push((gain, text, n));
            continue;
        }
        for f in found {
            seen[*f] = true;
        }
        result.extend(entries[n].take().map(|(plan, _)| plan));
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scenario::testing::with_operations;
    use crate::scenario::{Outcome, Scenario};
    use crate::schedule::generate::schedules;

    fn all(s: &Scenario) -> Vec<RunPlan> {
        schedules(s, Outcome::Complete).unwrap().collect()
    }

    fn texts(plans: &[RunPlan]) -> Vec<String> {
        plans.iter().map(|p| text::print(&p.steps)).collect()
    }

    #[test]
    fn every_order_is_a_permutation_and_repeats() {
        let plans = all(&with_operations(3));
        let mut sorted = texts(&plans);
        sorted.sort();
        for kind in [
            Order::Exhaustive,
            Order::Systematic,
            Order::Random { seed: 7 },
        ] {
            let once = texts(&order(plans.clone(), &kind).plans);
            assert_eq!(once, texts(&order(plans.clone(), &kind).plans));
            let mut found = once;
            found.sort();
            assert_eq!(found, sorted, "{kind:?}");
        }
        let seeds = [1, 2].map(|seed| texts(&order(plans.clone(), &Order::Random { seed }).plans));
        assert_ne!(seeds[0], seeds[1]);
    }

    #[test]
    fn seed_1_always_starts_like_this() {
        // If a new library version changes this, recorded seeds no longer mean the same orders.
        let mut numbers: Vec<u32> = (0..303).collect();
        shuffle(&mut numbers, 1);
        assert_eq!(
            numbers[..10],
            [247, 123, 125, 107, 253, 67, 181, 279, 103, 85]
        );
    }

    #[test]
    fn systematic_never_covers_less_than_generation_order() {
        let plans = all(&with_operations(3));
        let ordered = order(plans.clone(), &Order::Systematic).plans;
        let (mut a, mut b) = (BTreeSet::new(), BTreeSet::new());
        for (x, y) in ordered.iter().zip(&plans) {
            a.extend(features(x));
            b.extend(features(y));
            assert!(a.len() >= b.len());
        }
    }

    #[test]
    fn the_shortcut_picks_what_a_full_count_would() {
        let plans = all(&with_operations(2));
        let mut left = plans.clone();
        let mut seen: BTreeSet<String> = BTreeSet::new();
        for picked in order(plans, &Order::Systematic).plans {
            let gain = |p: &RunPlan| {
                features(p)
                    .into_iter()
                    .filter(|f| !seen.contains(f))
                    .count()
            };
            left.sort_by_key(|p| (Reverse(gain(p)), text::print(&p.steps)));
            let expected = left.remove(0);
            assert_eq!(
                texts(std::slice::from_ref(&picked)),
                texts(std::slice::from_ref(&expected))
            );
            seen.extend(features(&expected));
        }
    }

    #[test]
    fn a_large_set_is_sampled_and_says_so() {
        let plans = all(&with_operations(8));
        let ordered = order(plans, &Order::Systematic);
        assert_eq!(
            (ordered.plans.len(), ordered.sampled_from),
            (SYSTEMATIC_LIMIT, Some(12_381))
        );
    }
}
