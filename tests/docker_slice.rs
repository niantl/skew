//! The whole path: find a real rollout defect, save it, and reproduce it from the saved file.
#![cfg(feature = "docker-tests")]

use std::path::Path;
use std::process::Command;

fn skew(dir: &Path, args: &[&str]) -> (Option<i32>, String) {
    let output = Command::new(env!("CARGO_BIN_EXE_skew"))
        .args(args)
        .current_dir(dir)
        .output()
        .unwrap();
    let text = String::from_utf8([output.stdout, output.stderr].concat()).unwrap();
    println!("{text}");
    (output.status.code(), text)
}

#[test]
fn the_address_defect_is_found_and_reproduced() {
    let dir = tempfile::tempdir().unwrap();
    let scenario = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/fixtures/dev/address/faulty.yaml"
    );
    let schedule = "!expand !start_v2 !backfill update-address@v1 read-address@v2 !stop_v1";
    let (code, text) = skew(
        dir.path(),
        &[
            "check",
            scenario,
            "--schedule",
            schedule,
            "--no-attribution",
        ],
    );
    assert_eq!(code, Some(1));
    // One divergence that is not downstream of another.
    let first = "BEHAVIORAL_DIVERGENCE\n  read-address@v2 $.address value refs_agree\n";
    assert_eq!(text.matches("BEHAVIORAL_DIVERGENCE\n").count(), 1);
    assert!(text.contains(first));
    for change in [
        "the version of 'update-address' to v2",
        "the position of 'backfill'",
    ] {
        let sentence = format!("changing {change} removed the divergence in 3 of 3 runs.");
        assert!(text.contains(&sentence), "{sentence}");
    }

    let file = text
        .split("skew replay ")
        .nth(1)
        .unwrap()
        .lines()
        .next()
        .unwrap();
    let (code, text) = skew(dir.path(), &["replay", file]);
    assert_eq!(code, Some(1));
    assert!(text.contains("\nreproduced: read-address@v2 $.address value refs_agree\n"));
}
