//! Checks the generator against a second way of finding all schedules. It shares no code with it: it builds
//! every arrangement, legal or not, and then throws away the illegal ones by reading them as text.

use std::collections::BTreeSet;
use std::path::Path;

use skew::scenario::{self, OpId, Outcome, Scenario, TransitionId};
use skew::schedule::generate::schedules;
use skew::schedule::text;

fn scenario(operations: usize) -> Scenario {
    let file = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/data/example/scenario.yaml"
    );
    let mut s = scenario::load(Path::new(file)).unwrap();
    let read = s.operations[1].clone();
    s.operations = (1..=operations)
        .map(|n| {
            let mut o = read.clone();
            o.id = OpId(format!("o{n}"));
            o
        })
        .collect();
    s
}

/// A transition as the oracle sees it: name, what it does to the running versions, what comes before.
#[derive(Clone)]
struct Move {
    name: &'static str,
    starts: &'static str,
    stops: &'static str,
    after: Vec<&'static str>,
}

fn step(
    name: &'static str,
    starts: &'static str,
    stops: &'static str,
    after: &[&'static str],
) -> Move {
    Move {
        name,
        starts,
        stops,
        after: after.to_vec(),
    }
}

fn standard() -> Vec<Move> {
    vec![
        step("expand", "", "", &[]),
        step("start_v2", "v2", "", &["expand"]),
        step("backfill", "", "", &["start_v2"]),
        step("stop_v1", "", "v1", &["backfill"]),
    ]
}

/// Every order of these words.
fn permutations(words: &[String]) -> Vec<Vec<String>> {
    if words.is_empty() {
        return vec![vec![]];
    }
    let mut all = Vec::new();
    for n in 0..words.len() {
        let mut rest = words.to_vec();
        let first = rest.remove(n);
        for mut tail in permutations(&rest) {
            tail.insert(0, first.clone());
            all.push(tail);
        }
    }
    all
}

/// Every way to merge `b` into `a` that keeps the order inside each.
fn merges(a: &[String], b: &[String]) -> Vec<Vec<String>> {
    if a.is_empty() || b.is_empty() {
        return vec![[a, b].concat()];
    }
    let mut all = Vec::new();
    for mut tail in merges(&a[1..], b) {
        tail.insert(0, a[0].clone());
        all.push(tail);
    }
    for mut tail in merges(a, &b[1..]) {
        tail.insert(0, b[0].clone());
        all.push(tail);
    }
    all
}

fn legal(words: &[String], moves: &[Move], abort: bool) -> bool {
    let mut running = BTreeSet::from(["v1"]);
    let mut done = BTreeSet::new();
    for word in words {
        if let Some((_, version)) = word.split_once('@') {
            if !running.contains(version) {
                return false;
            }
            continue;
        }
        let m = moves.iter().find(|m| word[1..] == *m.name).unwrap();
        if !m.after.iter().all(|a| done.contains(a)) {
            return false;
        }
        done.insert(m.name);
        if !m.starts.is_empty() {
            running.insert(m.starts);
        }
        if !m.stops.is_empty() {
            running.remove(if abort { "v2" } else { m.stops });
        }
    }
    true
}

fn oracle(operations: usize, moves: &[Move], abort: bool) -> BTreeSet<String> {
    let names: Vec<String> = moves.iter().map(|m| format!("!{}", m.name)).collect();
    let mut found = BTreeSet::new();
    for order in permutations(&names) {
        // Skip early what no placement of operations can make legal.
        if !legal(&order, moves, abort) {
            continue;
        }
        for versions in 0..1u32 << operations {
            let ops: Vec<String> = (0..operations)
                .map(|n| format!("o{}@v{}", n + 1, 1 + (versions >> n & 1)))
                .collect();
            for words in merges(&order, &ops) {
                if legal(&words, moves, abort) {
                    found.insert(words.join(" "));
                }
            }
        }
    }
    found
}

fn compare(operations: usize, moves: &[Move]) -> [usize; 2] {
    let mut s = scenario(operations);
    let template = s.rollout.transitions.clone();
    s.rollout.transitions = moves
        .iter()
        .map(|m| {
            let like = if !m.starts.is_empty() {
                "start_v2"
            } else if !m.stops.is_empty() {
                "stop_v1"
            } else {
                "expand"
            };
            let mut t = template.iter().find(|t| t.id.0 == like).unwrap().clone();
            t.id = TransitionId(m.name.into());
            t.after = m.after.iter().map(|a| TransitionId((*a).into())).collect();
            t
        })
        .collect();
    [Outcome::Complete, Outcome::Abort].map(|outcome| {
        let list: Vec<String> = schedules(&s, outcome)
            .unwrap()
            .map(|p| text::print(p.explored(&s)))
            .collect();
        let set: BTreeSet<String> = list.iter().cloned().collect();
        assert_eq!(set.len(), list.len(), "a schedule was generated twice");
        assert!(
            set == oracle(operations, moves, outcome == Outcome::Abort),
            "the sets differ"
        );
        set.len()
    })
}

#[test]
fn the_generator_finds_exactly_the_legal_schedules() {
    let batched = vec![
        step("expand", "", "", &[]),
        step("start_v2", "v2", "", &["expand"]),
        step("backfill_1", "", "", &["start_v2"]),
        step("backfill_2", "", "", &["backfill_1"]),
        step("stop_v1", "", "v1", &["backfill_2"]),
    ];
    let partial_order = vec![
        step("expand", "", "", &[]),
        step("start_v2", "v2", "", &["expand"]),
        step("index", "", "", &["expand"]),
        step("backfill", "", "", &["start_v2"]),
        step("stop_v1", "", "v1", &["backfill"]),
    ];
    let contract_last = vec![
        step("start_v2", "v2", "", &[]),
        step("stop_v1", "", "v1", &["start_v2"]),
        step("contract", "", "", &["stop_v1"]),
    ];
    for operations in 0..=4 {
        compare(operations, &standard());
        compare(operations, &contract_last);
    }
    for operations in 0..=3 {
        compare(operations, &batched);
        compare(operations, &partial_order);
    }
    compare(4, &batched);
    compare(4, &partial_order);
}

/// S(n) from section 12.4. It exists only here, so that the generator can't have used it.
fn formula(n: u64) -> u64 {
    let choose_2 = |x: u64| x * (x - 1) / 2;
    (0..=n)
        .map(|k| (k + 1) * 2u64.pow(k as u32) * choose_2(n - k + 2))
        .sum()
}

#[test]
fn counts_match_the_plan() {
    let count = |n: usize, outcome| schedules(&scenario(n), outcome).unwrap().count();
    for (n, expected) in [
        (0, 1),
        (1, 7),
        (2, 30),
        (3, 102),
        (4, 303),
        (5, 825),
        (6, 2_116),
        (8, 12_381),
    ] {
        assert_eq!(count(n, Outcome::Complete), expected);
        assert_eq!(formula(n as u64), expected as u64);
        if n <= 4 {
            assert_eq!(oracle(n, &standard(), false).len(), expected);
        }
    }
    assert_eq!(count(4, Outcome::Complete) + count(4, Outcome::Abort), 606);
}
