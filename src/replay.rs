//! Replay files: a saved finding and everything needed to run it again (section 15.1 of the plan).

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};

use crate::explore::Experiment;
use crate::plan::RunPlan;
use crate::signature::Signature;
use crate::trace::{RunStatus, Trace, redact, store};

/// 2: a finding also holds its value's origin. 3: the seed of the order it was found in.
const FORMAT: u32 = 3;

#[derive(Debug, Serialize, Deserialize)]
pub struct ReplayFile {
    pub skew_replay: u32,
    pub tool: String,
    pub scenario: PathBuf,
    pub scenario_sha256: String,
    /// The layers of each service's image.
    pub images: BTreeMap<String, String>,
    pub plan: RunPlan,
    /// The seed, if schedules ran in a random order.
    pub seed: Option<u64>,
    pub finding: Signature,
    /// What was seen, with secrets removed.
    pub observations: Value,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verdict {
    Reproduced,
    NotReproduced,
    Inconclusive,
}

#[derive(Debug, thiserror::Error)]
pub enum ReplayError {
    #[error("{}: {problem}", path.display())]
    Unusable { path: PathBuf, problem: String },
}

pub fn sha256_of(path: &Path) -> std::io::Result<String> {
    let bytes = std::fs::read(path)?;
    Ok(Sha256::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect())
}

pub fn save(
    path: &Path,
    scenario: &Path,
    images: BTreeMap<String, String>,
    trace: &Trace,
    finding: &Signature,
    seed: Option<u64>,
) -> std::io::Result<()> {
    let mut observations = serde_json::to_value(&trace.observations)?;
    redact::redact(&mut observations, &trace.secrets);
    let file = ReplayFile {
        skew_replay: FORMAT,
        tool: env!("CARGO_PKG_VERSION").into(),
        scenario: scenario.canonicalize()?,
        scenario_sha256: sha256_of(scenario)?,
        images,
        plan: trace.plan.clone(),
        seed,
        finding: finding.clone(),
        observations,
    };
    store::write_private(path, &serde_json::to_vec_pretty(&file)?)
}

pub fn load(path: &Path) -> Result<ReplayFile, ReplayError> {
    let unusable = |problem: String| ReplayError::Unusable {
        path: path.into(),
        problem,
    };
    let bytes = std::fs::read(path).map_err(|e| unusable(e.to_string()))?;
    let file: ReplayFile = serde_json::from_slice(&bytes).map_err(|e| unusable(e.to_string()))?;
    if file.skew_replay != FORMAT {
        return Err(unusable(format!(
            "format {}, but this Skew reads format {FORMAT}",
            file.skew_replay
        )));
    }
    let now = sha256_of(&file.scenario)
        .map_err(|e| unusable(format!("{}: {e}", file.scenario.display())))?;
    if now != file.scenario_sha256 {
        return Err(unusable(format!(
            "{} has changed since the finding was saved",
            file.scenario.display()
        )));
    }
    Ok(file)
}

/// Whether the experiment, which ran the saved schedule, shows the saved finding again. With other images
/// a missing finding says nothing about the saved one.
pub fn verdict(e: &Experiment, finding: &Signature, same_images: bool) -> Verdict {
    let Some(run) = e.schedules.first() else {
        return Verdict::Inconclusive;
    };
    if run.trace.status != RunStatus::Valid
        || matches!(
            run.judgement,
            crate::compare::judge::Judgement::Inconclusive(_)
        )
    {
        return Verdict::Inconclusive;
    }
    let mut same = run
        .judgement
        .findings()
        .iter()
        .filter(|f| f.signature == *finding);
    match same.next() {
        Some(f) if f.class == crate::compare::Class::Inconclusive => Verdict::Inconclusive,
        Some(_) => Verdict::Reproduced,
        None if same_images => Verdict::NotReproduced,
        None => Verdict::Inconclusive,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::explore::testing::{Fake, is_schedule, ok, options};
    use crate::plan::schedule;
    use crate::scenario::Outcome;
    use crate::scenario::testing::example;
    use crate::schedule::text;
    use serde_json::json;

    fn experiment(faulty: bool) -> Experiment {
        let s = example();
        let steps = "!expand !start_v2 !backfill update-address@v1 read-address@v2 !stop_v1";
        let plan = schedule(
            &s,
            Outcome::Complete,
            text::parse(steps, &s, Outcome::Complete).unwrap(),
        );
        let mut fake =
            Fake(
                move |p: &RunPlan, n: usize, _| match faulty && is_schedule(p) && n == 5 {
                    true => Ok(json!({"token": "hide-me"})),
                    false => Ok(ok()),
                },
            );
        Experiment::run(&mut fake, &s, [plan], &options(false))
    }

    #[test]
    fn a_saved_finding_loads_again_and_is_recognised() {
        let dir = tempfile::tempdir().unwrap();
        let scenario = dir.path().join("scenario.yaml");
        std::fs::write(&scenario, "x").unwrap();
        let e = experiment(true);
        let (trace, finding) = e.findings().next().unwrap();
        let path = dir.path().join("finding.json");
        save(
            &path,
            &scenario,
            BTreeMap::new(),
            trace,
            &finding.signature,
            None,
        )
        .unwrap();
        assert!(!std::fs::read_to_string(&path).unwrap().contains("hide-me"));
        let file = load(&path).unwrap();
        assert_eq!(
            (&file.plan, &file.finding),
            (&trace.plan, &finding.signature)
        );

        assert_eq!(verdict(&e, &file.finding, true), Verdict::Reproduced);
        assert_eq!(
            verdict(&experiment(false), &file.finding, true),
            Verdict::NotReproduced
        );
        assert_eq!(
            verdict(&experiment(false), &file.finding, false),
            Verdict::Inconclusive
        );
        assert_eq!(
            verdict(&Experiment::default(), &file.finding, true),
            Verdict::Inconclusive
        );

        std::fs::write(&scenario, "y").unwrap();
        assert!(load(&path).unwrap_err().to_string().contains("has changed"));
    }
}
