//! Traces saved at Checkpoint A must keep giving the same findings, whatever happens to the comparison.

use std::path::Path;
use std::time::Instant;

use skew::compare::judge::{References, judge};
use skew::plan::PlanKind;
use skew::scenario;
use skew::trace::store;

fn findings(case: &str) -> Vec<(String, bool)> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let s = scenario::load(&root.join(format!("fixtures/dev/address/{case}.yaml"))).unwrap();
    let mut refs = References::default();
    let mut run = None;
    for n in 1..=9 {
        let trace =
            store::load(&root.join(format!("tests/data/traces/{case}/{n:05}.json"))).unwrap();
        match trace.plan.kind {
            PlanKind::R1 => refs.r1.push(trace),
            PlanKind::R2 => refs.r2.push(trace),
            PlanKind::Schedule(_) => run = Some(trace),
            _ => {}
        }
    }
    let start = Instant::now();
    let judgement = judge(&run.unwrap(), &refs, &s, &mut Vec::new());
    println!("{case}: judged in {:?}", start.elapsed());
    judgement
        .findings()
        .iter()
        .map(|f| (f.signature.to_string(), f.downstream))
        .collect()
}

#[test]
fn checkpoint_a_traces_give_the_same_findings() {
    assert_eq!(findings("corrected"), []);
    let expected = [
        (
            "read-address@v2 $.address value refs_agree".to_string(),
            false,
        ),
        ("final-read@v2 $.address value refs_agree".to_string(), true),
    ];
    assert_eq!(findings("faulty"), expected);
}
