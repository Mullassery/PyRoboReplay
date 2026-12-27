//! The CLI must report what the recording holds, and say so when it cannot.

use serde_json::Value;
use std::process::{Command, Output};

const BAG: &str = "tests/fixtures/ros2_cdr_fixture.db3";

fn run(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_pyroboreplay"))
        .args(args)
        .output()
        .expect("run the CLI")
}

fn json(args: &[&str]) -> Value {
    let output = run(args);
    assert!(output.status.success(), "{output:?}");
    serde_json::from_slice(&output.stdout).expect("stdout must be only JSON")
}

#[test]
fn compare_reports_real_totals() {
    let result = json(&["compare", BAG, BAG, "--json"]);
    let first = &result["data"]["first"];
    assert!(first["events"].as_u64().unwrap() > 0);
    assert_eq!(first, &result["data"]["second"]);

    let text = String::from_utf8(run(&["compare", BAG, BAG]).stdout).unwrap();
    assert!(text.contains("Events by type"));
}

#[test]
fn compare_fails_on_a_missing_bag() {
    assert!(!run(&["compare", BAG, "no_such_bag.db3"]).status.success());
}

#[test]
fn gap_detection_names_the_checks_it_could_not_run() {
    let result = json(&["analyze", BAG, "--detect-gaps", "--format", "json"]);
    let not_run = result["checks_not_run"].as_array().unwrap();
    assert!(not_run.iter().any(|c| c["check"] == "motor efficiency"));

    let text = String::from_utf8(run(&["analyze", BAG, "--detect-gaps"]).stdout).unwrap();
    assert!(text.contains("Checks not run"));
    assert!(!text.contains("well-calibrated"));
}

#[test]
fn replay_filters_apply_to_json() {
    let all = json(&["replay", BAG, "--json"]).to_string();
    let lidar = json(&["replay", BAG, "--sensor", "lidar", "--json"]).to_string();
    assert_ne!(all, lidar);
    for filter in [
        ["--robot", "no_such_robot"],
        ["--start-time", "2999-01-01T00:00:00Z"],
        ["--end-time", "not a time"],
    ] {
        let output = run(&["replay", BAG, filter[0], filter[1], "--json"]);
        assert!(!output.status.success(), "{filter:?}");
    }
}
