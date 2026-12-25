//! Seven schedules a careful person might test by hand (section 14.2 of the plan). A baseline.

use crate::plan::{self, RunPlan, Step};
use crate::scenario::{Outcome, Scenario, TransitionKind, Version};
use crate::schedule::text;

/// The fixed schedules that are legal in this scenario, with their names.
pub fn fixed(s: &Scenario) -> Vec<(&'static str, RunPlan)> {
    use Version::{V1, V2};
    let migrated = plan::r2_migrated(s);
    let order: Vec<&Step> = migrated
        .steps
        .iter()
        .filter(|x| matches!(x, Step::Transition(_)))
        .collect();
    let place = |kind: &TransitionKind| {
        let is = |x: &&Step| matches!(x, Step::Transition(id) if s.transition(id).is_some_and(|t| t.kind == *kind));
        order.iter().position(is)
    };
    let (Some(start), Some(stop)) = (
        place(&TransitionKind::Start(V2)),
        place(&TransitionKind::Stop(V1)),
    ) else {
        return Vec::new();
    };
    // How many transitions are done in the phases P0, P2, P3 and P4 of the standard rollout.
    let (p0, p2, p3, p4) = (0, start + 1, stop, order.len());
    let half = s.operations.len().div_ceil(2);
    type Place = (usize, Version);
    let split = |a: Place, b: Place| move |n: usize| if n < half { a } else { b };
    let turns =
        |a: Version, b: Version| move |n: usize| (p3, if n.is_multiple_of(2) { a } else { b });
    let build = |outcome: Outcome, place: &dyn Fn(usize) -> Place| {
        let places: Vec<Place> = (0..s.operations.len()).map(place).collect();
        let mut steps = Vec::new();
        for done in 0..=order.len() {
            let here = s
                .operations
                .iter()
                .zip(&places)
                .filter(|(_, p)| p.0 == done);
            steps.extend(here.map(|(o, p)| plan::op(o, p.1)));
            steps.extend(order.get(done).copied().cloned());
        }
        let legal = text::parse(&text::print(&steps), s, outcome).is_ok();
        (legal && s.rollout.outcomes.contains(&outcome)).then(|| plan::schedule(s, outcome, steps))
    };
    let complete = Outcome::Complete;
    [
        ("FS1", build(complete, &|_| (p0, V1))),
        ("FS2", build(complete, &|_| (p4, V2))),
        ("FS3", build(complete, &split((p0, V1), (p4, V2)))),
        ("FS4", build(complete, &turns(V1, V2))),
        ("FS5", build(complete, &turns(V2, V1))),
        ("FS6", build(complete, &split((p2, V2), (p3, V1)))),
        ("FS7", build(Outcome::Abort, &split((p3, V2), (p4, V1)))),
    ]
    .into_iter()
    .filter_map(|(name, plan)| Some((name, plan?)))
    .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scenario::testing::with_operations;

    #[test]
    fn the_seven_for_four_operations() {
        let s = with_operations(4);
        let found: Vec<_> = fixed(&s)
            .iter()
            .map(|(name, p)| format!("{name} {}", text::print(p.explored(&s))))
            .collect();
        assert_eq!(
            found,
            [
                "FS1 o1@v1 o2@v1 o3@v1 o4@v1 !expand !start_v2 !backfill !stop_v1",
                "FS2 !expand !start_v2 !backfill !stop_v1 o1@v2 o2@v2 o3@v2 o4@v2",
                "FS3 o1@v1 o2@v1 !expand !start_v2 !backfill !stop_v1 o3@v2 o4@v2",
                "FS4 !expand !start_v2 !backfill o1@v1 o2@v2 o3@v1 o4@v2 !stop_v1",
                "FS5 !expand !start_v2 !backfill o1@v2 o2@v1 o3@v2 o4@v1 !stop_v1",
                "FS6 !expand !start_v2 o1@v2 o2@v2 !backfill o3@v1 o4@v1 !stop_v1",
                "FS7 !expand !start_v2 !backfill o1@v2 o2@v2 !stop_v1 o3@v1 o4@v1",
            ]
        );
    }

    #[test]
    fn illegal_ones_are_left_out() {
        let mut s = with_operations(2);
        s.operations[0].only = Some(vec![Version::V2]);
        s.rollout.outcomes = vec![Outcome::Complete];
        let names: Vec<_> = fixed(&s).iter().map(|(name, _)| *name).collect();
        assert_eq!(names, ["FS2", "FS5", "FS6"]);
    }
}
