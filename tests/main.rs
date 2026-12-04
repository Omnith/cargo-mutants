// Copyright 2021-2026 Martin Pool

//! Tests for cargo-mutants CLI layer.

#![warn(clippy::pedantic)]
#![allow(
    clippy::needless_raw_string_hashes, // for insta, etc
    clippy::too_many_lines // should fix later
)]

use std::collections::HashSet;
use std::env;
use std::fs::{self, File, create_dir, create_dir_all, read_dir, read_to_string, rename, write};
use std::io::Write as IoWrite;
use std::path::Path;

use indoc::indoc;
use insta::assert_snapshot;
use itertools::Itertools;
use jiff::Timestamp;
use predicate::str::{contains, is_match};
use predicates::prelude::*;
use pretty_assertions::assert_eq;

use regex::Regex;
use serde_json::json;
use similar::TextDiff;
use tempfile::{NamedTempFile, TempDir, tempdir};

mod integration_util;
mod util;
use integration_util::run;
use util::{
    CommandInstaExt, OUTER_TIMEOUT, assert_bytes_eq_json, copy_of_testdata, copy_testdata_to,
    outcome_json_counts,
};

#[test]
fn incorrect_cargo_subcommand() {
    // argv[1] "mutants" is missing here.
    run().arg("wibble").assert().code(1);
}

#[test]
fn missing_cargo_subcommand() {
    // argv[1] "mutants" is missing here.
    run().assert().code(1);
}

#[test]
fn option_in_place_of_cargo_subcommand() {
    // argv[1] "mutants" is missing here.
    run().args(["--list"]).assert().code(1);
}

#[test]
fn show_version() {
    run()
        .args(["mutants", "--version"])
        .assert()
        .success()
        .stdout(
            predicates::str::is_match(
                r"^cargo-mutants \d+\.\d+\.\d+(-[0-9A-Za-z.-]+)?(\+[0-9A-Za-z.-]+)?\n$",
            )
            .unwrap(),
        );
}

#[test]
fn show_help() {
    // Asserting on the entire help message would be a bit too annoying to maintain.
    run()
        .args(["mutants", "--help"])
        .assert()
        .success()
        .stdout(predicates::str::contains(
            "Usage: cargo mutants [OPTIONS] [-- <CARGO_TEST_ARGS>...]",
        ));
}

#[test]
fn emit_config_schema() {
    let output = run()
        .args(["mutants", "--emit-schema=config"])
        .assert()
        .success()
        .get_output()
        .clone();

    let stdout = String::from_utf8(output.stdout).expect("stdout should be valid UTF-8");

    // Parse as JSON to ensure it's valid
    let schema: serde_json::Value =
        serde_json::from_str(&stdout).expect("output should be valid JSON schema");

    // Verify it's a JSON schema with expected structure
    assert_eq!(
        schema["$schema"],
        "https://json-schema.org/draft/2020-12/schema",
    );
    assert_eq!(
        schema["$id"],
        "https://json.schemastore.org/cargo-mutants-config.json"
    );
    assert_eq!(schema["title"], "cargo-mutants configuration");
    assert_eq!(schema["type"], "object");

    // Verify some key properties exist
    let properties = schema["properties"]
        .as_object()
        .expect("schema should have properties object");

    assert!(properties.contains_key("output"));
    assert!(properties.contains_key("test_tool"));
    assert!(properties.contains_key("timeout_multiplier"));
    assert!(properties.contains_key("skip_calls"));

    // Verify the TestTool enum is properly defined
    let definitions = schema["$defs"]
        .as_object()
        .expect("schema should have definitions");
    assert!(definitions.contains_key("TestTool"));
}

#[test]
fn uses_cargo_env_var_to_run_cargo_so_invalid_value_fails() {
    let tmp_src_dir = copy_of_testdata("well_tested");
    let bogus_cargo = "NOTHING_NONEXISTENT_VOID";
    run()
        .env("CARGO", bogus_cargo)
        .args(["mutants", "-d"])
        .arg(tmp_src_dir.path())
        .assert()
        .stderr(
            predicates::str::contains("No such file or directory")
                .or(predicates::str::contains(
                    "The system cannot find the file specified",
                ))
                .or(
                    predicates::str::contains("program not found"), /* Windows */
                ),
        )
        .code(1);
    // TODO: Preferably there would be a more specific exit code for the
    // clean build failing.
}

#[test]
fn tree_with_child_directories_is_well_tested() {
    let tmp_src_dir = copy_of_testdata("with_child_directories");
    run()
        .arg("mutants")
        .arg("-d")
        .arg(tmp_src_dir.path())
        .arg("-Ldebug")
        .assert()
        .success()
        .stderr(
            predicate::str::is_match(
                r#"DEBUG Copied source tree total_bytes=\d{3,} total_files=1[34]"#,
            )
            .unwrap(),
        );
    // The outcomes all have `diff_path` keys and they all identify files.
    let outcomes_json =
        read_to_string(tmp_src_dir.path().join("mutants.out/outcomes.json")).unwrap();
    let json: serde_json::Value = serde_json::from_str(&outcomes_json).unwrap();
    let mut all_diffs = HashSet::new();
    for outcome_json in json["outcomes"].as_array().unwrap() {
        dbg!(&outcome_json);
        if outcome_json["scenario"].as_str() == Some("Baseline") {
            assert!(
                outcome_json
                    .get("diff_path")
                    .expect("has a diff_path")
                    .is_null(),
                "diff_path should be null"
            );
        } else {
            let diff_path = outcome_json["diff_path"].as_str().unwrap();
            let full_diff_path = tmp_src_dir.path().join("mutants.out").join(diff_path);
            assert!(full_diff_path.is_file(), "{diff_path:?} is not a file");
            assert!(all_diffs.insert(diff_path));
            let diff_content = read_to_string(&full_diff_path).expect("read diff file");
            assert!(
                diff_content.starts_with("--- src/"),
                "diff content in {full_diff_path:?} doesn't look right:\n{diff_content}"
            );
        }
    }
}

#[test]
fn copy_testdata_doesnt_include_build_artifacts() {
    // If there is a target or mutants.out in the source directory, we don't want it in the copy,
    // so that the tests are (more) hermetic.
    let tmp_src_dir = copy_of_testdata("factorial");
    assert!(!tmp_src_dir.path().join("mutants.out").exists());
    assert!(!tmp_src_dir.path().join("target").exists());
    assert!(!tmp_src_dir.path().join("mutants.out.old").exists());
    assert!(tmp_src_dir.path().join("Cargo.toml").exists());
}

#[test]
fn small_well_tested_tree_is_clean() {
    let test_start = Timestamp::now();
    let tmp_src_dir = copy_of_testdata("small_well_tested");
    run()
        .arg("mutants")
        // One job, so that mutants are reported in order.
        .args(["--no-times", "--no-shuffle", "-j1", "-v", "-V"])
        // Let the tests finish so that the log has the failed test's output, checked below.
        .arg("--stop-tests-on-failure=false")
        .current_dir(tmp_src_dir.path())
        .assert()
        .success()
        .stdout(predicate::function(|stdout: &str| {
            insta::assert_snapshot!(stdout);
            true
        }));
    // The log file should exist and include something that looks like a diff.
    let log_content = fs::read_to_string(
        tmp_src_dir
            .path()
            .join("mutants.out/log/src__lib.rs_line_5_col_5.log"),
    )
    .unwrap()
    .replace('\r', "");
    println!("log content:\n{log_content}");
    assert!(log_content.contains("*** mutation diff"));
    assert!(log_content.contains(indoc! { r#"
            *** mutation diff:
            --- src/lib.rs
            +++ replace factorial -> u32 with 0
            @@ -1,17 +1,13 @@
        "# }));
    assert!(log_content.contains(indoc! { r#"
             pub fn factorial(n: u32) -> u32 {
            -    let mut a = 1;
            -    for i in 2..=n {
            -        a *= i;
            -    }
            -    a
            +    0 /* ~ changed by cargo-mutants ~ */
             }
            "# }));
    // Also, it should contain output from the failed tests with mutations applied.
    assert!(log_content.contains("test test::test_factorial ... FAILED"));

    assert!(log_content.contains("---- test::test_factorial stdout ----"));
    assert!(log_content.contains("factorial(6) = 0"));

    let outcomes_json =
        read_to_string(tmp_src_dir.path().join("mutants.out/outcomes.json")).unwrap();
    let outcomes: serde_json::Value = outcomes_json.parse().unwrap();

    let start_time = &outcomes["start_time"];
    dbg!(&start_time);
    let start_time: Timestamp = start_time.as_str().unwrap().parse().unwrap();
    assert!(start_time >= test_start);

    let end_time = &outcomes["end_time"];
    dbg!(&end_time);
    let end_time: Timestamp = end_time.as_str().unwrap().parse().unwrap();
    assert!(end_time >= start_time);
    assert!(end_time <= Timestamp::now());

    // Verify cargo_mutants_version field exists
    let version = outcomes["cargo_mutants_version"]
        .as_str()
        .expect("cargo_mutants_version should be present and be a string");
    assert!(
        version.contains('.'),
        "cargo_mutants_version should look like a version"
    );
}

#[test]
fn show_times_prints_timing_breakdown_before_summary_for_small_well_tested() {
    let tmp_src_dir = copy_of_testdata("small_well_tested");
    let output = run()
        .arg("mutants")
        // Embedded mutants have no build phase, so this shows the classic breakdown.
        .args(["--no-schemata", "--no-shuffle", "-j2"])
        .current_dir(tmp_src_dir.path())
        .assert()
        .success()
        .get_output()
        .clone();
    let stdout = String::from_utf8(output.stdout).unwrap();
    println!("{stdout}");
    let lines: Vec<&str> = stdout.lines().collect();
    let time_line = lines
        .iter()
        .position(|l| l.starts_with("Time: "))
        .expect("timing breakdown is printed");
    assert!(
        is_match(r"^Time: \d+s cargo busy in \d+s wall with 2 workers \(\d+% utilized\); baseline [0-9.]+s build \+ [0-9.]+s test$")
            .unwrap()
            .eval(lines[time_line]),
        "unexpected time line: {:?}",
        lines[time_line]
    );
    assert!(lines[time_line + 1].starts_with("  build 4 mutants: median "));
    assert!(lines[time_line + 2].starts_with("  test 4 mutants: median "));
    assert!(lines[time_line + 3].starts_with("  by outcome: 4 caught "));
    assert!(lines[time_line + 4].starts_with("  slowest: "));
    // The summary line stays last, so anything reading the last line is unaffected.
    assert!(lines.last().unwrap().starts_with("4 mutants tested in "));
}

#[test]
fn no_times_omits_timing_breakdown_from_stdout_but_debug_log_has_it() {
    let tmp_src_dir = copy_of_testdata("small_well_tested");
    run()
        .arg("mutants")
        .args(["--no-schemata", "--no-times", "--no-shuffle"])
        .current_dir(tmp_src_dir.path())
        .assert()
        .success()
        .stdout(contains("cargo busy").not());
    let debug_log = read_to_string(tmp_src_dir.path().join("mutants.out/debug.log")).unwrap();
    for event in [
        "timing.lab",
        "timing.phase",
        "timing.baseline_phase",
        "timing.outcome",
        "timing.slowest",
    ] {
        assert!(
            debug_log.contains(&format!(": {event} ")),
            "debug.log lacks {event}:\n{debug_log}"
        );
    }
    assert!(debug_log.contains("timing.phase phase=\"build\" count=4 "));
    assert!(debug_log.contains("timing.outcome outcome=CaughtMutant count=4 "));
}

#[test]
fn test_small_well_tested_tree_with_baseline_skip() {
    let tmp_src_dir = copy_of_testdata("small_well_tested");
    run()
        .arg("mutants")
        .args(["--no-times", "--no-shuffle", "-v", "-V", "--baseline=skip"])
        .arg("-d")
        .arg(tmp_src_dir.path())
        .assert()
        .success()
        .stdout(predicate::function(|stdout: &str| {
            insta::assert_snapshot!(stdout);
            true
        }))
        .stderr(
            predicate::str::contains(
                "An explicit test timeout is recommended when using --baseline=skip",
            )
            .and(predicate::str::contains("Unmutated baseline in").not()),
        );
    assert!(
        !tmp_src_dir
            .path()
            .join("mutants.out/log/baseline.log")
            .exists()
    );
}

#[test]
fn cdylib_tree_is_well_tested() {
    let tmp_src_dir = copy_of_testdata("cdylib");
    run()
        .arg("mutants")
        .args(["--no-times", "--no-shuffle", "-j1", "-v", "-V"])
        .current_dir(tmp_src_dir.path())
        .assert()
        .success()
        .stdout(predicate::function(|stdout: &str| {
            insta::assert_snapshot!(stdout);
            true
        }));
}

#[test]
fn proc_macro_tree_is_well_tested() {
    let tmp_src_dir = copy_of_testdata("proc_macro");
    run()
        .arg("mutants")
        .args(["--no-times", "--no-shuffle", "-v", "-V"])
        .current_dir(tmp_src_dir.path())
        .assert()
        .success()
        .stdout(predicate::str::contains(
            "2 mutants tested: 1 caught, 1 unviable",
        ));
}

#[test]
fn integration_test_source_is_not_mutated() {
    let tmp_src_dir = copy_of_testdata("integration_tests");
    run()
        .args(["mutants", "--no-times", "--no-shuffle", "--list-files"])
        .current_dir(tmp_src_dir.path())
        .assert()
        .success()
        .stdout("src/lib.rs\n");
    run()
        // One job, so that the mutants are listed in order.
        .args(["mutants", "--no-times", "--no-shuffle", "-j1"])
        .current_dir(tmp_src_dir.path())
        .assert()
        .success();
    check_text_list_output(tmp_src_dir.path(), "integration_test_source_is_not_mutated");
}

#[test]
fn uncaught_mutant_in_factorial() {
    let tmp_src_dir = copy_of_testdata("factorial");

    run()
        .arg("mutants")
        .arg("--no-shuffle")
        .arg("--no-times")
        // So that the logs listed below don't depend on the number of CPUs, or on
        // whether llvm-tools is installed.
        .args(["-j1", "--test-selection=all"])
        .arg("-d")
        .arg(tmp_src_dir.path())
        .assert()
        .code(2)
        .stderr("")
        .stdout(predicate::function(|stdout: &str| {
            insta::assert_snapshot!(stdout);
            true
        }));

    // Some log files should have been created
    let log_dir = tmp_src_dir.path().join("mutants.out/log");
    assert!(log_dir.is_dir());

    let mut names = fs::read_dir(log_dir)
        .unwrap()
        .map(Result::unwrap)
        .map(|e| e.file_name().into_string().unwrap())
        .collect_vec();
    names.sort_unstable();

    insta::assert_debug_snapshot!("factorial__log_names", &names);

    // A mutants.json is in the mutants.out directory.
    let mutants_json_path = tmp_src_dir.path().join("mutants.out/mutants.json");
    let mutants_json = fs::read_to_string(&mutants_json_path).unwrap();
    insta::assert_snapshot!("mutants.json", mutants_json);

    // Verify that mutants.json includes diff fields
    let mutants_json_value: serde_json::Value = serde_json::from_str(&mutants_json).unwrap();
    let mutants = mutants_json_value
        .as_array()
        .expect("mutants.json should contain an array");
    assert!(!mutants.is_empty(), "mutants.json should not be empty");
    // Check that all mutants have a diff field with valid content
    for mutant in mutants {
        let obj = mutant.as_object().expect("Mutant should be an object");
        assert!(
            obj.contains_key("diff"),
            "Mutant is missing diff field: {mutant:?}"
        );
        let diff = obj["diff"].as_str().expect("diff should be a string");
        assert!(!diff.is_empty(), "Mutant has empty diff");
        assert!(
            diff.contains("---") && diff.contains("+++"),
            "Mutant diff doesn't look like a unified diff"
        );
    }

    check_text_list_output(tmp_src_dir.path(), "uncaught_mutant_in_factorial");
}

#[test]
fn factorial_mutants_with_all_logs() {
    // The log contains a lot of build output, which is hard to deal with, but let's check that
    // some key lines are there.
    let tmp_src_dir = copy_of_testdata("factorial");
    run()
        .arg("mutants")
        .arg("--all-logs")
        .arg("-v")
        .arg("-V")
        .arg("-d")
        .arg(tmp_src_dir.path())
        .assert()
        .code(2)
        .stderr(
            predicate::str::contains("WARN")
                .or(predicate::str::contains("ERR"))
                .not(),
        )
        .stdout(is_match(r"ok *Unmutated baseline in \d+s").unwrap())
        .stdout(
            is_match(r"MISSED *src/bin/factorial\.rs:\d+:\d+: replace main with \(\) in \d+s")
                .unwrap(),
        )
        .stdout(
            is_match(
                r"caught *src/bin/factorial\.rs:\d+:\d+: replace factorial -> u32 with 0 in \d+s",
            )
            .unwrap(),
        );
}

#[test]
fn factorial_mutants_with_all_logs_and_nocapture() {
    let tmp_src_dir = copy_of_testdata("factorial");
    run()
        .arg("mutants")
        .args(["--all-logs", "-v", "-V"])
        .arg("-d")
        .arg(tmp_src_dir.path())
        .args(["--", "--", "--nocapture"])
        .assert()
        .code(2)
        .stdout(contains("factorial(6) = 720")) // println from the test
        .stdout(contains("factorial(6) = 0")) // The mutated result
        ;
}

#[test]
fn factorial_mutants_no_copy_target() {
    let tmp_src_dir = copy_of_testdata("factorial");
    run()
        .arg("mutants")
        .args(["--no-times"])
        .arg("-d")
        .arg(tmp_src_dir.path())
        .assert()
        .code(2)
        .stderr("")
        .stdout(predicate::function(|stdout: &str| {
            insta::assert_snapshot!(stdout);
            true
        }));
}

#[test]
fn small_well_tested_mutants_with_cargo_arg_release() {
    let tmp_src_dir = copy_of_testdata("small_well_tested");
    run()
        .arg("mutants")
        .args(["--no-times", "--cargo-arg", "--release"])
        .arg("-d")
        .arg(tmp_src_dir.path())
        .assert()
        .success()
        .stderr("")
        .stdout(predicate::function(|stdout: &str| {
            insta::assert_snapshot!(stdout);
            true
        }));
    // Check that it was actually passed.
    let baseline_log_path = &tmp_src_dir.path().join("mutants.out/log/baseline.log");
    println!("{}", baseline_log_path.display());
    let log_content = fs::read_to_string(baseline_log_path).unwrap();
    println!("{log_content}");
    regex::Regex::new(r"cargo.* test --no-run --verbose .* --release")
        .unwrap()
        .captures(&log_content)
        .unwrap();
    regex::Regex::new(r"cargo.* test --verbose .* --release")
        .unwrap()
        .captures(&log_content)
        .unwrap();
}

#[test]
/// The `--output` directory creates the named directory if necessary, and then
/// creates `mutants.out` within it. `mutants.out` is not created in the
/// source directory in this case.
fn output_option() {
    let tmp_src_dir = copy_of_testdata("factorial");
    let output_tmpdir = TempDir::new().unwrap();
    let output_parent = output_tmpdir.path().join("output_parent");
    assert!(
        !tmp_src_dir.path().join("mutants.out").exists(),
        "mutants.out should not be in a clean copy of the test data"
    );
    run()
        .arg("mutants")
        .arg("--output")
        .arg(&output_parent)
        .args(["--check", "--no-times"])
        .arg("-d")
        .arg(tmp_src_dir.path())
        .assert()
        .success();
    assert!(
        !tmp_src_dir.path().join("mutants.out").exists(),
        "mutants.out should not be in the source directory after --output was given"
    );
    let mutants_out = output_parent.join("mutants.out");
    assert!(mutants_out.exists(), "mutants.out is in --output directory");
    for name in [
        "mutants.json",
        "debug.log",
        "outcomes.json",
        "missed.txt",
        "caught.txt",
        "timeout.txt",
        "unviable.txt",
    ] {
        assert!(mutants_out.join(name).is_file(), "{name} is in mutants.out");
    }
}

#[test]
/// Set the `--output` directory via environment variable `CARGO_MUTANTS_OUTPUT`
fn output_option_use_env() {
    let tmp_src_dir = copy_of_testdata("factorial");
    let output_tmpdir = TempDir::new().unwrap();
    let output_via_env = output_tmpdir.path().join("output_via_env");
    assert!(
        !tmp_src_dir.path().join("mutants.out").exists(),
        "mutants.out should not be in a clean copy of the test data"
    );
    run()
        .env("CARGO_MUTANTS_OUTPUT", &output_via_env)
        .arg("mutants")
        .args(["--check", "--no-times"])
        .arg("-d")
        .arg(tmp_src_dir.path())
        .assert()
        .success();
    assert!(
        !tmp_src_dir.path().join("mutants.out").exists(),
        "mutants.out should not be in the source directory"
    );
    let mutants_out = output_via_env.join("mutants.out");
    assert!(
        mutants_out.exists(),
        "mutants.out is in $CARGO_MUTANTS_OUTPUT directory"
    );
    for name in [
        "mutants.json",
        "debug.log",
        "outcomes.json",
        "missed.txt",
        "caught.txt",
        "timeout.txt",
        "unviable.txt",
    ] {
        assert!(mutants_out.join(name).is_file(), "{name} is in mutants.out");
    }
}

#[test]
fn already_failing_tests_are_detected_before_running_mutants() {
    let tmp_src_dir = copy_of_testdata("already_failing_tests");
    run()
        .arg("mutants")
        .current_dir(tmp_src_dir.path())
        .env_remove("RUST_BACKTRACE")
        .assert()
        .code(4)
        .stdout(
            predicate::str::contains("running 1 test\ntest test_factorial ... FAILED")
                .normalize()
                .and(predicate::str::contains("assertion `left == right` failed"))
                .and(predicate::str::contains("72")) // the failing value should be in the output
                .and(predicate::str::contains("lib.rs:11:5"))
                .and(
                    predicate::str::contains("test result: FAILED. 0 passed; 1 failed;")
                        .normalize(),
                ),
        )
        .stderr(predicate::str::contains(
            "cargo test failed in an unmutated tree, so no mutants were tested",
        ));
}

#[test]
fn already_failing_doctests_are_detected() {
    let tmp_src_dir = copy_of_testdata("already_failing_doctests");
    run()
        .arg("mutants")
        .current_dir(tmp_src_dir.path())
        .env_remove("RUST_BACKTRACE")
        .assert()
        .code(4) // CLEAN_TESTS_FAILED
        .stdout(contains("lib.rs - takes_one_arg (line 5) ... FAILED"))
        .stdout(contains(
            "this function takes 1 argument but 3 arguments were supplied",
        ))
        .stderr(predicate::str::contains(
            "cargo test failed in an unmutated tree, so no mutants were tested",
        ));
}

#[test]
fn already_failing_doctests_can_be_skipped_with_cargo_arg() {
    let tmp_src_dir = copy_of_testdata("already_failing_doctests");
    run()
        .arg("mutants")
        .args(["--", "--all-targets"])
        .current_dir(tmp_src_dir.path())
        .env_remove("RUST_BACKTRACE")
        .assert()
        .code(0);
}

#[test]
fn source_tree_parse_fails() {
    let tmp_src_dir = copy_of_testdata("parse_fails");
    run()
        .arg("mutants")
        .current_dir(tmp_src_dir.path())
        .env_remove("RUST_BACKTRACE")
        .assert()
        .failure() // TODO: This should be a distinct error code
        .stderr(contains("Error: failed to parse src/lib.rs"));
}

#[test]
fn source_tree_typecheck_fails() {
    let tmp_src_dir = copy_of_testdata("typecheck_fails");
    run()
        .arg("mutants")
        .current_dir(tmp_src_dir.path())
        .env_remove("RUST_BACKTRACE")
        .assert()
        .failure() // TODO: This should be a distinct error code
        .stdout(is_match(r"FAILED *Unmutated baseline in \d+s").unwrap())
        .stdout(
            contains(r#""1" + 2 // Doesn't work in Rust: just as well!"#)
                .name("The problem source line"),
        )
        .stdout(contains("*** baseline"))
        .stdout(contains("test --no-run"))
        .stdout(contains("lib.rs:6"))
        .stdout(contains("*** result: "))
        .stderr(contains(
            "build failed in an unmutated tree, so no mutants were tested",
        ));
}

/// `CARGO_MUTANTS_MINIMUM_TEST_TIMEOUT` overrides the detected minimum timeout.
#[test]
fn minimum_test_timeout_from_env() {
    let tmp_src_dir = copy_of_testdata("small_well_tested");
    run()
        .arg("mutants")
        .env("CARGO_MUTANTS_MINIMUM_TEST_TIMEOUT", "1234")
        .current_dir(tmp_src_dir.path())
        .timeout(OUTER_TIMEOUT)
        .assert()
        .success()
        .stderr(predicate::str::contains("Auto-set test timeout to 1234s"));
}

/// In this tree, as the name suggests, tests will hang in a clean tree.
///
/// cargo-mutants should notice this when doing baseline tests and return a clean result.
///
/// We run the cargo-mutants subprocess with an enclosing timeout, so that the outer test will
/// fail rather than hang if cargo-mutants own timeout doesn't work as intended.
///
/// All these timeouts are a little brittle if the test machine is very slow.
#[test]
fn timeout_when_unmutated_tree_test_hangs() {
    let tmp_src_dir = copy_of_testdata("already_hangs");
    run()
        .arg("mutants")
        .args(["--timeout", "2.9"])
        .current_dir(tmp_src_dir.path())
        .env_remove("RUST_BACKTRACE")
        .timeout(OUTER_TIMEOUT)
        .assert()
        .code(4) // exit_code::CLEAN_TESTS_FAILED
        .stdout(is_match(r"TIMEOUT *Unmutated baseline in \d+s").unwrap())
        .stderr(contains(
            "cargo test failed in an unmutated tree, so no mutants were tested",
        ));
}

/// Mutation of a const fn (evaluated at compile time) doesn't hang because
/// the compiler's built in check on evaluation time catches it.
#[test]
fn hang_const_fn_is_unviable() {
    let tmp_src_dir = copy_of_testdata("hang_const");
    let out = run()
        .arg("mutants")
        // no explicit timeouts
        .current_dir(tmp_src_dir.path())
        .env_remove("RUST_BACKTRACE")
        .timeout(OUTER_TIMEOUT)
        .assert()
        .code(0);
    println!(
        "output:\n{}",
        String::from_utf8_lossy(&out.get_output().stdout)
    );
    let unviable_txt = read_to_string(tmp_src_dir.path().join("mutants.out/unviable.txt"))
        .expect("read unviable.txt");
    let caught_txt =
        read_to_string(tmp_src_dir.path().join("mutants.out/caught.txt")).expect("read caught.txt");
    let timeout_txt = read_to_string(tmp_src_dir.path().join("mutants.out/timeout.txt"))
        .expect("read timeout.txt");
    assert_eq!(
        unviable_txt,
        "src/lib.rs:2:5: replace should_stop_const -> bool with false\n"
    );
    assert_eq!(timeout_txt, "");
    assert_eq!(caught_txt, "");
    let outcomes_json: serde_json::Value =
        read_to_string(tmp_src_dir.path().join("mutants.out/outcomes.json"))
            .expect("read outcomes.json")
            .parse()
            .expect("parse outcomes.json");
    let outcomes = outcomes_json["outcomes"].as_array().unwrap();
    assert_eq!(outcomes.len(), 2, "should have one baseline and one mutant");
    assert_eq!(
        outcomes[1]["scenario"]["Mutant"]["function"]["function_name"],
        "should_stop_const"
    );
    assert_eq!(outcomes[1]["summary"], "Unviable");
    assert_eq!(outcomes_json["timeout"], 0);

    // The problem should be detected by the build phase without running tests.
    let phases_for_const_fn = outcomes[1]["phase_results"].as_array().unwrap();
    assert_eq!(phases_for_const_fn.len(), 1);
    assert_eq!(phases_for_const_fn[0]["phase"], "Build");
}

/// A tree that hangs when some functions are mutated does not hang cargo-mutants
/// overall, because we impose a timeout. The timeout can be specified on the
/// command line, with decimal seconds.
///
/// This test is a bit at risk of being flaky, because it depends on the progress
/// of real time and tests can be unexpectedly slow on CI.
///
/// The `hang_when_mutated` tree generates three mutants:
///
/// * `controlled_loop` could be replaced to return 0 and this will be
///   detected, because it should normally return at least one.
///
/// * `should_stop` could change to always return `true`, in which case
///   the test will fail and the mutant will be caught because the loop
///   does only one pass.
///
/// * `should_stop` could change to always return `false`, in which case
///   the loop will never stop, but the test should eventually be killed
///   by a timeout.
#[test]
#[ignore = "This test can leak compiler processes that are stuck in a loop"]
fn mutants_causing_tests_to_hang_are_stopped_by_manual_timeout() {
    let tmp_src_dir = copy_of_testdata("hang_when_mutated");
    // Also test that it accepts decimal seconds
    let out = run()
        .arg("mutants")
        .args(["-t", "8.1", "--build-timeout=15.5"])
        .current_dir(tmp_src_dir.path())
        .env_remove("RUST_BACKTRACE")
        .timeout(OUTER_TIMEOUT)
        .assert()
        .code(3); // exit_code::TIMEOUT
    println!(
        "output:\n{}",
        String::from_utf8_lossy(&out.get_output().stdout)
    );
    let unviable_txt = read_to_string(tmp_src_dir.path().join("mutants.out/unviable.txt"))
        .expect("read unviable.txt");
    let caught_txt =
        read_to_string(tmp_src_dir.path().join("mutants.out/caught.txt")).expect("read caught.txt");
    let timeout_txt = read_to_string(tmp_src_dir.path().join("mutants.out/timeout.txt"))
        .expect("read timeout.txt");
    assert!(
        timeout_txt.contains("replace should_stop -> bool with false"),
        "expected text not found in:\n{timeout_txt}"
    );
    assert_eq!(unviable_txt, "", "expected text not found in unviable.txt");
    assert!(
        caught_txt.contains("replace should_stop -> bool with true"),
        "expected text not found in:\n{caught_txt}"
    );
    assert!(
        caught_txt.contains("replace controlled_loop -> usize with 0"),
        "expected text not found in:\n{caught_txt}"
    );
    let outcomes_json: serde_json::Value =
        read_to_string(tmp_src_dir.path().join("mutants.out/outcomes.json"))
            .expect("read outcomes.json")
            .parse()
            .expect("parse outcomes.json");
    assert_eq!(outcomes_json["timeout"], 1);
}

/// If you set `--cap-lints` to `true`, then the compiler's quasi-lint on excessive
/// runtime from a const fn won't protect it from a hang. However, the explicit
/// build timeout will still catch it.
#[test]
fn hang_avoided_by_build_timeout_with_cap_lints() {
    let tmp_src_dir = copy_of_testdata("hang_const");
    let out = run()
        .arg("mutants")
        .args(["--build-timeout=10", "--regex=const", "--cap-lints=true"])
        .current_dir(tmp_src_dir.path())
        .env_remove("RUST_BACKTRACE")
        .timeout(OUTER_TIMEOUT)
        .assert();
    println!(
        "debug log:\n===\n{}\n===",
        read_to_string(tmp_src_dir.path().join("mutants.out/debug.log")).unwrap_or_default()
    );
    out.code(3); // exit_code::TIMEOUT
    let timeout_txt = read_to_string(tmp_src_dir.path().join("mutants.out/timeout.txt"))
        .expect("read timeout.txt");
    assert_eq!(
        timeout_txt, "src/lib.rs:2:5: replace should_stop_const -> bool with false\n",
        "expected text not found in timeout.txt"
    );
}

#[test]
#[ignore = "This test can leak compiler processes that are stuck in a loop"]
fn constfn_mutation_passes_check() {
    let tmp_src_dir = copy_of_testdata("hang_when_mutated");
    let cmd = run()
        .arg("mutants")
        .args(["--check", "--build-timeout=10"])
        .current_dir(tmp_src_dir.path())
        .env_remove("RUST_BACKTRACE")
        .timeout(OUTER_TIMEOUT)
        .assert()
        .code(0);
    println!("{}", String::from_utf8_lossy(&cmd.get_output().stdout));
}

#[test]
fn log_file_names_are_short_and_dont_collide() {
    // The "well_tested" tree can generate multiple mutants from single lines. They get distinct file names.
    let tmp_src_dir = copy_of_testdata("well_tested");
    let cmd_assert = run()
        .arg("mutants")
        .args(["--check", "-v", "-V"])
        .current_dir(tmp_src_dir.path())
        .env_remove("RUST_BACKTRACE")
        .assert()
        .success();
    println!(
        "{}",
        String::from_utf8_lossy(&cmd_assert.get_output().stdout)
    );
    let log_dir = tmp_src_dir.path().join("mutants.out").join("log");
    let all_log_names = read_dir(log_dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_str().unwrap().to_string())
        .inspect(|filename| println!("{filename}"))
        .collect::<Vec<_>>();
    assert!(all_log_names.len() > 10);
    assert!(
        all_log_names.iter().all(|filename| filename.len() < 80),
        "log file names are too long"
    );
    assert!(
        all_log_names
            .iter()
            .any(|filename| filename.ends_with("_001.log")),
        "log file names are not disambiguated"
    );
}

fn setup_relative_dependency(tree_name: &str) -> TempDir {
    let tmp = TempDir::new().unwrap();
    let tmp_path = tmp.path();
    let tmp_testdata = tmp_path.join("testdata");
    create_dir(&tmp_testdata).unwrap();
    copy_testdata_to(tree_name, tmp_testdata.join(tree_name));

    // Make a tiny version of the 'mutants' crate so that it can be imported by a relative
    // dependency or otherwise.
    //
    // This is a bit annoying because
    // - the dependency must be published to crates.io to be a dependency that's overridden
    // - but, we have a copy of it in this tree so we can override the dependency, without
    //   needing to download it during the tests
    copy_testdata_to("mutants_attrs", tmp_path.join("mutants_attrs"));
    tmp
}

#[test]
fn cargo_mutants_in_override_dependency_tree_passes() {
    let tree_name = "override_dependency";
    let tmp = setup_relative_dependency(tree_name);
    run()
        .arg("mutants")
        .arg("--no-times")
        .arg("--no-shuffle")
        .arg("-d")
        .arg(tmp.path().join("testdata").join(tree_name))
        .assert()
        .success()
        .stdout(predicate::function(|stdout: &str| {
            insta::assert_snapshot!(stdout);
            true
        }));
}

#[test]
fn cargo_mutants_in_relative_dependency_tree_passes() {
    let tree_name = "relative_dependency";
    let tmp = setup_relative_dependency(tree_name);
    copy_testdata_to("dependency", tmp.path().join("testdata").join("dependency"));
    run()
        .arg("mutants")
        .arg("--no-times")
        .arg("--no-shuffle")
        .arg("-d")
        .arg(tmp.path().join("testdata").join(tree_name))
        .assert()
        .success()
        .stdout(predicate::function(|stdout: &str| {
            insta::assert_snapshot!(stdout);
            true
        }));
}

#[test]
fn cargo_mutants_in_replace_dependency_tree_passes() {
    let tree_name = "replace_dependency";
    let tmp = setup_relative_dependency(tree_name);
    run()
        .arg("mutants")
        .arg("--no-times")
        .arg("--no-shuffle")
        .arg("-d")
        .arg(tmp.path().join("testdata").join(tree_name))
        .assert()
        .success()
        .stdout(predicate::function(|stdout: &str| {
            insta::assert_snapshot!(stdout);
            true
        }));
}

#[test]
fn cargo_mutants_in_patch_dependency_tree_passes() {
    let tmp = setup_relative_dependency("patch_dependency");
    run()
        .arg("mutants")
        .arg("--no-times")
        .arg("--no-shuffle")
        .arg("-d")
        .arg(tmp.path().join("testdata").join("patch_dependency"))
        .assert()
        .success()
        .stdout(predicate::function(|stdout: &str| {
            insta::assert_snapshot!(stdout);
            true
        }));
}

/// This test would fail if mutants aren't correctly removed from the tree after
/// testing, which would cause all later mutants to be incorrectly marked as
/// caught.
///
/// This was suggested by `Mutant::unapply` being marked as missed.
#[test]
fn mutants_are_unapplied_after_testing_so_later_missed_mutants_are_found() {
    // This needs --no-shuffle because failure to unapply will show up when the
    // uncaught mutant is not the first file tested.
    let tmp_src_dir = copy_of_testdata("unapply");
    run()
        .args(["mutants", "--no-times", "--no-shuffle", "-j1"])
        .arg("-d")
        .arg(tmp_src_dir.path())
        .assert()
        .code(2) // some were missed
        .stdout(predicate::function(|stdout: &str| {
            insta::assert_snapshot!(stdout);
            true
        }));
}

#[test]
fn strict_warnings_about_unused_variables_are_disabled_so_mutants_compile() {
    let tmp_src_dir = copy_of_testdata("strict_warnings");
    run()
        .arg("mutants")
        .arg("--check")
        .arg("--no-times")
        .current_dir(tmp_src_dir.path())
        .env_remove("RUST_BACKTRACE")
        .assert()
        .success();

    run()
        .arg("mutants")
        .arg("--no-times")
        .current_dir(tmp_src_dir.path())
        .env_remove("RUST_BACKTRACE")
        .assert()
        .success();
}

fn check_text_list_output(dir: &Path, test_name: &str) {
    // There is a `missed.txt` file with the right content, etc.
    for name in ["missed", "caught", "timeout", "unviable"] {
        let path = dir.join(format!("mutants.out/{name}.txt"));
        let content = fs::read_to_string(&path).unwrap();
        insta::assert_snapshot!(format!("{test_name}__{name}.txt"), content);
    }
}

/// `cargo mutants --completions SHELL` produces a shell script for some
/// well-known shells.
///
/// We won't check the content but let's just make sure that it succeeds
/// and produces some non-empty output.
#[test]
fn completions_option_generates_something() {
    for shell in ["bash", "fish", "zsh", "powershell"] {
        println!("completions for {shell}");
        run()
            .arg("mutants")
            .arg("--completions")
            .arg(shell)
            .assert()
            .success()
            .stdout(predicate::str::is_empty().not());
    }
}

#[test]
fn config_option_reads_custom_file() {
    let tmp_src_dir = copy_of_testdata("well_tested");

    // Create a custom config file with specific error values
    let custom_config_path = tmp_src_dir.path().join("custom_config.toml");
    fs::write(
        &custom_config_path,
        r#"error_values = ["anyhow::anyhow!(\"custom test error\")", "std::io::Error::new(std::io::ErrorKind::Other, \"custom\")"]
additional_cargo_args = ["--verbose"]
timeout_multiplier = 2.5
"#,
    )
    .unwrap();

    // Test that --config reads the custom file
    let output = run()
        .args(["mutants", "--config"])
        .arg(&custom_config_path)
        .args(["--list", "-d"])
        .arg(tmp_src_dir.path())
        .assert()
        .success()
        .get_output()
        .stdout
        .clone();

    let output_str = String::from_utf8_lossy(&output);

    // Should contain the custom error value from our config file
    assert!(
        output_str.contains("custom test error"),
        "Output should contain custom error value from config file"
    );
}

#[test]
fn config_option_mutual_exclusion_with_no_config() {
    let tmp_src_dir = copy_of_testdata("well_tested");
    let custom_config_path = tmp_src_dir.path().join("test_config.toml");
    fs::write(&custom_config_path, "timeout_multiplier = 2.0").unwrap();

    // Test that --config and --no-config are mutually exclusive
    run()
        .args(["mutants", "--config"])
        .arg(&custom_config_path)
        .args(["--no-config", "--list", "-d"])
        .arg(tmp_src_dir.path())
        .assert()
        .failure()
        .stderr(contains("cannot be used with"));
}

#[test]
fn config_option_nonexistent_file() {
    let tmp_src_dir = copy_of_testdata("well_tested");

    // Test error handling for non-existent config file
    run()
        .args(["mutants", "--config", "/nonexistent/config.toml"])
        .args(["--list", "-d"])
        .arg(tmp_src_dir.path())
        .assert()
        .failure()
        .stderr(
            contains("read config /nonexistent/config.toml").and(
                contains("No such file or directory")
                    .or(contains("The system cannot find the path specified")),
            ),
        );
}

#[test]
fn config_option_vs_default_behavior() {
    let tmp_src_dir = copy_of_testdata("well_tested");

    // Create default .cargo/mutants.toml config
    create_dir(tmp_src_dir.path().join(".cargo")).unwrap();
    fs::write(
        tmp_src_dir.path().join(".cargo/mutants.toml"),
        r#"error_values = ["anyhow::anyhow!(\"default error\")"]"#,
    )
    .unwrap();

    // Create custom config file
    let custom_config_path = tmp_src_dir.path().join("custom.toml");
    fs::write(
        &custom_config_path,
        r#"error_values = ["anyhow::anyhow!(\"custom error\")"]"#,
    )
    .unwrap();

    // Test default behavior (should use .cargo/mutants.toml)
    let default_output = run()
        .args(["mutants", "--list", "-d"])
        .arg(tmp_src_dir.path())
        .assert()
        .success()
        .get_output()
        .stdout
        .clone();

    let default_str = String::from_utf8_lossy(&default_output);
    assert!(
        default_str.contains("default error"),
        "Default behavior should use .cargo/mutants.toml"
    );

    // Test custom config file (should use custom.toml)
    let custom_output = run()
        .args(["mutants", "--config"])
        .arg(&custom_config_path)
        .args(["--list", "-d"])
        .arg(tmp_src_dir.path())
        .assert()
        .success()
        .get_output()
        .stdout
        .clone();

    let custom_str = String::from_utf8_lossy(&custom_output);
    assert!(
        custom_str.contains("custom error"),
        "Custom config should override default config"
    );
    assert!(
        !custom_str.contains("default error"),
        "Custom config should not contain default error values"
    );

    // Test --no-config (should use neither)
    let no_config_output = run()
        .args(["mutants", "--no-config", "--list", "-d"])
        .arg(tmp_src_dir.path())
        .assert()
        .success()
        .get_output()
        .stdout
        .clone();

    let no_config_str = String::from_utf8_lossy(&no_config_output);
    assert!(
        !no_config_str.contains("default error"),
        "--no-config should not use default config"
    );
    assert!(
        !no_config_str.contains("custom error"),
        "--no-config should not use custom config"
    );
}

#[test]
fn cargo_test_arg_option() {
    let testdata = copy_of_testdata("fails_without_feature");
    run()
        .args(["mutants", "--cargo-test-arg=--all-features", "-d"])
        .arg(testdata.path())
        .assert()
        .success();
}

#[test]
fn cargo_test_arg_multiple_options() {
    let testdata = copy_of_testdata("fails_without_feature");
    run()
        .args([
            "mutants",
            "--cargo-test-arg=--all-features",
            "--cargo-test-arg=--no-fail-fast",
            "-d",
        ])
        .arg(testdata.path())
        .assert()
        .success();
}

#[test]
fn cargo_test_arg_and_additional_cargo_test_args_combined() {
    let testdata = copy_of_testdata("fails_without_feature");
    write_config_file(
        &testdata,
        r#"
        additional_cargo_test_args = ["--no-fail-fast"]
        "#,
    );
    run()
        .args(["mutants", "--cargo-test-arg=--all-features", "-d"])
        .arg(testdata.path())
        .assert()
        .success();
}

#[test]
fn example_config_file_can_be_loaded() {
    let tmp_src_dir = copy_of_testdata("well_tested");

    // Test that the example config file in examples/ directory can be loaded successfully
    run()
        .args(["mutants", "--config", "examples/custom_config.toml"])
        .args(["--list", "-d"])
        .arg(tmp_src_dir.path())
        .assert()
        .success()
        .stdout(contains("custom mutant error"));
}

#[test]
fn test_with_nextest_on_small_tree() {
    let tmp_src_dir = copy_of_testdata("small_well_tested");
    let assert = run()
        .args(["mutants", "--test-tool", "nextest", "-vV", "--no-shuffle"])
        .arg("-d")
        .arg(tmp_src_dir.path())
        .assert()
        .stderr(predicates::str::contains("WARN").not())
        .stdout(
            predicates::str::contains("4 mutants tested")
                .and(predicates::str::contains("Found 4 mutants to test"))
                .and(predicates::str::contains("4 caught")),
        )
        .success();
    println!(
        "stdout:\n{}",
        String::from_utf8_lossy(&assert.get_output().stdout)
    );
}

#[test]
fn unexpected_nextest_error_code_causes_a_warning() {
    let temp = TempDir::new().unwrap();
    let path = temp.path();
    write(
        path.join("Cargo.toml"),
        r#"[package]
            name = "cargo-mutants-test"
            version = "0.1.0"
            publish = false
            "#,
    )
    .unwrap();
    create_dir(path.join("src")).unwrap();
    write(
        path.join("src/main.rs"),
        r#"fn main() {
        println!("{}", 1 + 2);
        }"#,
    )
    .unwrap();
    create_dir(path.join(".config")).unwrap();
    write(
        path.join(".config/nextest.toml"),
        r#"nextest-version = { required = "9999.0.0" }"#,
    )
    .unwrap();

    let assert = run()
        .args([
            "mutants",
            "--test-tool",
            "nextest",
            "-vV",
            "--no-shuffle",
            "-Ldebug",
        ])
        .arg("-d")
        .arg(temp.path())
        .assert()
        .stderr(predicates::str::contains(
            "nextest process exited with unexpected code (allowed: [4, 100, 101]) code=92",
        ))
        .code(4); // CLEAN_TESTS_FAILED
    println!(
        "stdout:\n{}",
        String::from_utf8_lossy(&assert.get_output().stdout)
    );
    println!(
        "stderr:\n{}",
        String::from_utf8_lossy(&assert.get_output().stderr)
    );
}

#[test]
fn gitignore_respected_when_enabled() {
    // Make a tree with a (dumb) gitignore that excludes the source file; when you copy it
    // to a build directory with gitignore enabled, the source file should not be there and so the check will fail.
    let tmp = copy_of_testdata("factorial");
    // There must be something that looks like a `.git` dir, otherwise we don't read
    // `.gitignore` files.
    create_dir(tmp.path().join(".git")).unwrap();
    write(tmp.path().join(".gitignore"), b"src\n").unwrap();
    run()
        .args(["mutants", "--check", "--gitignore=true", "-d"])
        .arg(tmp.path())
        .assert()
        .stdout(predicates::str::contains("can't find `factorial` bin"))
        .code(4);
}

#[test]
fn gitignore_can_be_turned_off() {
    // Make a tree with a (dumb) gitignore that excludes the source file; when you copy it
    // to a build directory, with gitignore off, it succeeds.
    let tmp = copy_of_testdata("factorial");
    write(tmp.path().join(".gitignore"), b"src\n").unwrap();
    run()
        .args(["mutants", "--check", "--gitignore=false", "-d"])
        .arg(tmp.path())
        .assert()
        .success();
}

#[test]
fn gitignore_not_respected_by_default() {
    // Make a tree with a (dumb) gitignore that excludes the source file; when you copy it
    // to a build directory by default (gitignore=false), it should succeed because gitignore is ignored.
    let tmp = copy_of_testdata("factorial");
    // There must be something that looks like a `.git` dir, otherwise we don't read
    // `.gitignore` files anyway.
    create_dir(tmp.path().join(".git")).unwrap();
    write(tmp.path().join(".gitignore"), b"src\n").unwrap();
    run()
        .args(["mutants", "--check", "-d"])
        .arg(tmp.path())
        .assert()
        .success();
}

/// A tree containing a symlink that must exist for the tests to pass works properly.
#[test]
fn symlink_in_source_tree_is_copied() {
    let tmp = copy_of_testdata("symlink");
    let testdata = tmp.path().join("testdata");
    #[cfg(unix)]
    std::os::unix::fs::symlink("target", testdata.join("symlink")).unwrap();
    #[cfg(windows)]
    std::os::windows::fs::symlink_file("target", testdata.join("symlink")).unwrap();
    assert!(tmp.path().join("testdata").join("symlink").is_symlink());
    run()
        .args(["mutants", "-d"])
        .arg(tmp.path())
        .assert()
        .success();
}

/// Only on Windows, backslash can be used as a path separator in filters.
#[cfg(windows)]
#[test]
fn list_mutants_well_tested_exclude_folder_containing_backslash_on_windows() {
    // This could be written more simply as `--exclude module` but we want to
    // test that backslash is accepted.
    let tmp = copy_of_testdata("with_child_directories");
    run()
        .arg("mutants")
        .args(["--list", "--exclude", "**\\module\\**\\*.rs"])
        .current_dir(tmp.path())
        .assert()
        .stdout(
            predicates::str::contains(r"src/module")
                .not()
                .and(predicates::str::contains(r"src/methods.rs")),
        );
}

/// If the test hangs and the user (in this case the test suite) interrupts it, then
/// the `cargo test` child should be killed.
///
/// This is a bit hard to directly observe: the property that we really most care
/// about is that _all_ grandchild processes are also killed and nothing is left
/// behind. (On Unix, this is accomplished by use of a pgroup.) However that's a bit
/// hard to mechanically check without reading and interpreting the process tree, which
/// seems likely to be a bit annoying to do portably and without flakes.
/// (But maybe we still should?)
///
/// An easier thing to test is that the cargo-mutants process _thinks_ it has killed
/// the children, and we can observe this in the debug log.
///
/// In this test cargo-mutants has a very long timeout, but the test driver has a
/// short timeout, so it should kill cargo-mutants.
// TODO: An equivalent test on Windows?
#[cfg(unix)]
#[test]
fn interrupt_caught_and_kills_children() {
    // Test a tree that has enough tests that we'll probably kill it before it completes.

    use std::process::{Command, Stdio};
    use std::thread::sleep;
    use std::time::Duration;

    use nix::{
        sys::signal::{SIGTERM, kill},
        unistd::Pid,
    };

    use crate::integration_util::main_binary;

    let tmp_src_dir = copy_of_testdata("well_tested");
    // We can't use `assert_cmd` `timeout` here because that sends the child a `SIGKILL`,
    // which doesn't give it a chance to clean up. And, `std::process::Command` only
    // has an abrupt kill.

    // Drop RUST_BACKTRACE because the traceback mentions "panic" handler functions
    // and we want to check that the process does not panic.

    // Skip baseline because firstly it should already pass but more importantly
    // #333 exhibited only during non-baseline scenarios.
    let args = [
        main_binary().to_str().unwrap(),
        "mutants",
        "--timeout=300",
        "--baseline=skip",
        "--level=trace",
    ];

    println!("Running: {args:?}");
    let mut child = Command::new(args[0])
        .args(&args[1..])
        .current_dir(&tmp_src_dir)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .env_remove("RUST_BACKTRACE")
        .spawn()
        .expect("spawn child");

    sleep(Duration::from_secs(2)); // Let it get started
    assert!(
        child.try_wait().expect("try to wait for child").is_none(),
        "child exited early"
    );

    println!("Sending SIGTERM to cargo-mutants...");
    kill(Pid::from_raw(child.id().cast_signed()), SIGTERM).expect("send SIGTERM");

    println!("Wait for cargo-mutants to exit...");
    let output = child
        .wait_with_output()
        .expect("wait for child after SIGTERM");

    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    println!("stdout:\n{stdout}");
    println!("stderr:\n{stderr}");

    assert!(stderr.contains("interrupted"));
    // We used to look here for some other trace messages about how it's interrupted, but
    // that seems to be racy: sometimes the parent sees the child interrupted before it
    // emits these messages? Anyhow, it's not essential.

    // This shouldn't cause a panic though (#333)
    assert!(!stderr.contains("panic"));
    // And we don't want duplicate messages about workers failing.
    assert!(!stderr.contains("Worker thread failed"));
}

/// When cargo-mutants is interrupted, `outcomes.json` still records every mutant that
/// finished before the interruption: the same ones listed in `caught.txt`, etc.
#[cfg(unix)]
#[test]
fn interrupted_run_leaves_complete_outcomes_json() {
    use std::process::{Command, Stdio};
    use std::thread::sleep;
    use std::time::{Duration, Instant};

    use nix::{
        sys::signal::{SIGTERM, kill},
        unistd::Pid,
    };

    use crate::integration_util::main_binary;

    let tmp_src_dir = copy_of_testdata("well_tested");
    let out_dir = tmp_src_dir.path().join("mutants.out");
    let list_lines = || -> usize {
        ["caught.txt", "missed.txt", "timeout.txt", "unviable.txt"]
            .iter()
            .map(|name| {
                read_to_string(out_dir.join(name))
                    .unwrap_or_default()
                    .lines()
                    .count()
            })
            .sum()
    };
    let mut child = Command::new(main_binary())
        .args(["mutants", "--timeout=300", "--baseline=skip"])
        .current_dir(&tmp_src_dir)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .expect("spawn child");

    // Interrupt after a few mutants have been tested, but before the run completes.
    let deadline = Instant::now() + OUTER_TIMEOUT;
    while list_lines() < 3 {
        assert!(Instant::now() < deadline, "timed out waiting for mutants");
        assert!(
            child.try_wait().expect("try to wait for child").is_none(),
            "child exited early"
        );
        sleep(Duration::from_millis(50));
    }
    kill(Pid::from_raw(child.id().cast_signed()), SIGTERM).expect("send SIGTERM");
    let status = child.wait().expect("wait for child after SIGTERM");
    assert!(!status.success());

    let json: serde_json::Value = serde_json::from_str(
        &read_to_string(out_dir.join("outcomes.json")).expect("read outcomes.json"),
    )
    .expect("parse outcomes.json");
    assert_eq!(json["total_mutants"], list_lines());
    assert_eq!(json["outcomes"].as_array().unwrap().len(), list_lines());
    assert_eq!(json["end_time"], serde_json::Value::Null);
    let names = read_dir(&out_dir)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .filter(|name| name.contains("outcomes"))
        .collect_vec();
    assert_eq!(names, ["outcomes.json"]);
}

#[test]
fn env_var_controls_trace() {
    let tmp = copy_of_testdata("never_type");
    run()
        .env("CARGO_MUTANTS_TRACE_LEVEL", "trace")
        .args(["mutants", "--list"])
        .arg("-d")
        .arg(tmp.path())
        .assert()
        // This is a debug!() message; it should only be seen if the trace var
        // was wired correctly to stderr.
        .stderr(predicate::str::contains(
            "No mutants generated for this return type",
        ));
}

#[test]
fn shard_divides_all_mutants() {
    // For speed, this only lists the mutants, trusting that the mutants
    // that are listed are the ones that are run.
    let tmp = copy_of_testdata("well_tested");
    let common_args = ["mutants", "--list", "-d", tmp.path().to_str().unwrap()];
    let full_list = String::from_utf8(
        run()
            .args(common_args)
            .assert()
            .success()
            .get_output()
            .stdout
            .clone(),
    )
    .unwrap()
    .lines()
    .map(ToOwned::to_owned)
    .collect_vec();

    let n_shards = 5;
    let rr_shard_lists = (0..n_shards)
        .map(|k| {
            String::from_utf8(
                run()
                    .args(common_args)
                    .args([
                        "--shard",
                        &format!("{k}/{n_shards}"),
                        "--sharding=round-robin",
                    ])
                    .assert()
                    .success()
                    .get_output()
                    .stdout
                    .clone(),
            )
            .unwrap()
            .lines()
            .map(ToOwned::to_owned)
            .collect_vec()
        })
        .collect_vec();

    // If you combine all the mutants selected for each shard, you get the
    // full list, with nothing lost or duplicated, disregarding order.
    //
    // If we had a bug where we shuffled before sharding, then the shards would
    // see inconsistent lists and this test would fail in at least some attempts.
    assert_eq!(
        rr_shard_lists.iter().flatten().sorted().collect_vec(),
        full_list.iter().sorted().collect_vec()
    );

    // The shards should also be approximately the same size.
    let shard_lens = rr_shard_lists.iter().map(std::vec::Vec::len).collect_vec();
    assert!(shard_lens.iter().max().unwrap() - shard_lens.iter().min().unwrap() <= 1);

    // And the shards are disjoint
    for i in 0..n_shards {
        for j in 0..n_shards {
            if i != j {
                assert!(
                    rr_shard_lists[i]
                        .iter()
                        .all(|m| !rr_shard_lists[j].contains(m)),
                    "shard {} contains {}",
                    j,
                    rr_shard_lists[j]
                        .iter()
                        .filter(|m| rr_shard_lists[j].contains(m))
                        .join(", ")
                );
            }
        }
    }

    // If you reassemble the round-robin shards in order, you get the original order back.
    //
    // To do so: cycle around the list of shards, taking one from each shard in order, until
    // we get to the end of any list.
    let mut reassembled = Vec::new();
    let mut rr_iters = rr_shard_lists
        .clone()
        .into_iter()
        .map(std::iter::IntoIterator::into_iter)
        .collect_vec();
    let mut i = 0;
    let mut limit = 0;
    for name in rr_iters[i].by_ref() {
        reassembled.push(name);
        i = (i + 1) % n_shards;
        limit += 1;
        assert!(limit < full_list.len() * 2, "too many iterations");
    }

    // Check with slice sharding, the new default
    let slice_shard_lists = (0..n_shards)
        .map(|k| {
            String::from_utf8(
                run()
                    .args(common_args)
                    .args([&format!("--shard={k}/{n_shards}")]) //  "--sharding=slice"
                    .assert()
                    .success()
                    .get_output()
                    .stdout
                    .clone(),
            )
            .unwrap()
            .lines()
            .map(ToOwned::to_owned)
            .collect_vec()
        })
        .collect_vec();

    // These can just be concatenated
    let slice_reassembled = slice_shard_lists.into_iter().flatten().collect_vec();
    assert_eq!(slice_reassembled, full_list);
}

/// Test that `--jobs` seems to launch multiple threads.
///
/// It's a bit hard to assess that multiple jobs really ran in parallel,
/// but we can at least check that the option is accepted, and see that the
/// debug log looks like it's using multiple threads.
#[test]
fn jobs_option_accepted_and_causes_multiple_threads() {
    let testdata = copy_of_testdata("small_well_tested");
    run()
        .arg("mutants")
        .arg("--no-schemata")
        .arg("-d")
        .arg(testdata.path())
        .arg("-j2")
        .arg("--minimum-test-timeout=120") // to avoid flakes on slow CI
        .assert()
        .success();
    let debug_log =
        read_to_string(testdata.path().join("mutants.out/debug.log")).expect("read debug log");
    println!("debug log:\n{debug_log}");
    // This might be brittle, as the ThreadId debug form is not specified, and
    // also _possibly_ everything will complete on one thread before the next
    // gets going, though that seems unlikely.
    let re = Regex::new(r#"start thread thread_id=ThreadId\(\d+\)"#).expect("compile regex");
    let matches = re
        .find_iter(&debug_log)
        .map(|m| m.as_str())
        .unique()
        .collect::<Vec<_>>();
    println!("threadid matches: {matches:?}");
    assert!(
        matches.len() > 1,
        "expected more than {} thread ids in debug log",
        matches.len()
    );
}

/// Run `cargo mutants -j2` on the `seed_target` tree, with extra args, and check that
/// every mutant in package `a` is missed.
///
/// If the seeded build dir reused package `c` as built in the baseline build dir, a test
/// in `a` would fail there and the mutants tested in it would be caught instead.
///
/// Returns the debug log.
fn run_seed_target_tree_and_assert_all_missed(extra_args: &[&str]) -> String {
    let testdata = copy_of_testdata("seed_target");
    run()
        .args(["mutants", "--no-schemata", "-j2", "--no-times"])
        .args(extra_args)
        .arg("-d")
        .arg(testdata.path())
        .timeout(OUTER_TIMEOUT)
        .assert()
        .code(2); // missed mutants
    let debug_log =
        read_to_string(testdata.path().join("mutants.out/debug.log")).expect("read debug log");
    assert_eq!(
        outcome_json_counts(&testdata),
        json!({
            "caught": 0,
            "missed": 4,
            "success": 0,
            "timeout": 0,
            "total_mutants": 4,
            "unviable": 0,
        }),
        "debug log:\n{debug_log}"
    );
    // Both build dirs must have tested at least one mutant, otherwise this test
    // proves nothing about the second one.
    let build_dirs_testing_mutants = Regex::new(r"worker thread\{build_dir=(\S+)\}:mutant\{")
        .unwrap()
        .captures_iter(&debug_log)
        .map(|c| c[1].to_owned())
        .unique()
        .count();
    assert_eq!(build_dirs_testing_mutants, 2, "debug log:\n{debug_log}");
    debug_log
}

#[test]
fn seed_target_rebuilds_workspace_packages_in_seeded_build_dir() {
    let debug_log = run_seed_target_tree_and_assert_all_missed(&[]);
    assert_eq!(
        debug_log.matches("Seeded target dir").count(),
        1,
        "expected one seeded build dir with -j2; debug log:\n{debug_log}"
    );
}

#[test]
fn seed_target_false_gives_same_outcomes_without_seeding() {
    let debug_log = run_seed_target_tree_and_assert_all_missed(&["--seed-target=false"]);
    assert!(
        !debug_log.contains("Seeded target dir"),
        "debug log:\n{debug_log}"
    );
}

#[test]
fn warn_about_too_many_jobs() {
    let testdata = copy_of_testdata("small_well_tested");
    run()
        .arg("mutants")
        .arg("-d")
        .arg(testdata.path())
        .arg("-j40")
        .arg("--shard=0/1000")
        .assert()
        .stderr(predicates::str::contains(
            "WARN --jobs=40 is probably too high",
        ))
        .success();
}

#[test]
#[allow(clippy::too_many_lines)] // long but pretty straightforward
fn iterate_retries_missed_mutants() {
    let temp = tempdir().unwrap();

    write(
        temp.path().join("Cargo.toml"),
        indoc! { r#"
            [package]
            name = "cargo_mutants_iterate"
            edition = "2021"
            version = "0.0.0"
            publish = false
        "# },
    )
    .unwrap();
    create_dir(temp.path().join("src")).unwrap();
    create_dir(temp.path().join("tests")).unwrap();

    // First, write some untested code, and expect that the mutant is missed.
    write(
        temp.path().join("src/lib.rs"),
        indoc! { r#"
            pub fn is_two(a: usize) -> bool { a == 2 }
        "#},
    )
    .unwrap();

    run()
        .arg("mutants")
        .arg("-d")
        .arg(temp.path())
        .arg("--list")
        .assert()
        .success()
        .stderr(predicate::str::is_empty())
        .stdout(indoc! { r#"
            src/lib.rs:1:35: replace is_two -> bool with true
            src/lib.rs:1:35: replace is_two -> bool with false
            src/lib.rs:1:37: replace == with != in is_two
        "# });

    run()
        .arg("mutants")
        .args(["--no-shuffle", "-j1"])
        .arg("-d")
        .arg(temp.path())
        .assert()
        .code(2); // missed mutants

    assert_eq!(
        read_to_string(temp.path().join("mutants.out/missed.txt")).unwrap(),
        indoc! { r#"
            src/lib.rs:1:35: replace is_two -> bool with true
            src/lib.rs:1:35: replace is_two -> bool with false
            src/lib.rs:1:37: replace == with != in is_two
        "# }
    );
    assert_eq!(
        read_to_string(temp.path().join("mutants.out/caught.txt")).unwrap(),
        ""
    );
    assert!(
        !temp
            .path()
            .join("mutants.out/previously_caught.txt")
            .is_file()
    );

    // Now add a test that should catch this.
    write(
        temp.path().join("tests/main.rs"),
        indoc! { r#"
        use cargo_mutants_iterate::*;

        #[test]
        fn some_test() {
            assert!(is_two(2));
            assert!(!is_two(4));
        }
    "#},
    )
    .unwrap();

    run()
        .arg("mutants")
        .args(["--no-shuffle", "-j1"])
        .arg("-d")
        .arg(temp.path())
        .assert()
        .code(0); // caught it

    assert_eq!(
        read_to_string(temp.path().join("mutants.out/missed.txt")).unwrap(),
        ""
    );
    assert_eq!(
        read_to_string(temp.path().join("mutants.out/caught.txt")).unwrap(),
        indoc! { r#"
            src/lib.rs:1:35: replace is_two -> bool with true
            src/lib.rs:1:35: replace is_two -> bool with false
            src/lib.rs:1:37: replace == with != in is_two
        "# }
    );

    // Now that everything's caught, run tests again and there should be nothing to test,
    // on both the first and second run with --iterate
    for _ in 0..2 {
        run()
            .arg("mutants")
            .args(["--list", "--iterate"])
            .arg("-d")
            .arg(temp.path())
            .assert()
            .success()
            .stdout("");
        run()
            .arg("mutants")
            .args(["--no-shuffle", "--iterate", "--in-place"])
            .arg("-d")
            .arg(temp.path())
            .assert()
            .success()
            .stderr(predicate::str::contains(
                "No mutants found under the active filters",
            ))
            .stdout(predicate::str::contains("Found 0 mutants to test"));
        assert_eq!(
            read_to_string(temp.path().join("mutants.out/caught.txt")).unwrap(),
            ""
        );
        assert_eq!(
            read_to_string(temp.path().join("mutants.out/previously_caught.txt"))
                .unwrap()
                .lines()
                .count(),
            3
        );
    }

    // Add some more code and it should be seen as untested.
    let mut src = File::options()
        .append(true)
        .open(temp.path().join("src/lib.rs"))
        .unwrap();
    src.write_all("pub fn not_two(a: usize) -> bool { !is_two(a) }\n".as_bytes())
        .unwrap();
    drop(src);

    // We should see only the new function as untested
    let added_mutants = indoc! { r#"
        src/lib.rs:2:36: replace not_two -> bool with true
        src/lib.rs:2:36: replace not_two -> bool with false
        src/lib.rs:2:36: delete ! in not_two
    "# };
    run()
        .arg("mutants")
        .args(["--list", "--iterate"])
        .arg("-d")
        .arg(temp.path())
        .assert()
        .success()
        .stdout(added_mutants);

    // These are missed by a new incremental run
    run()
        .arg("mutants")
        .args(["--no-shuffle", "--iterate", "--in-place"])
        .arg("-d")
        .arg(temp.path())
        .assert()
        .code(2);
    assert_eq!(
        read_to_string(temp.path().join("mutants.out/missed.txt")).unwrap(),
        added_mutants
    );

    // Add a new test that catches some but not all mutants
    File::options()
        .append(true)
        .open(temp.path().join("tests/main.rs"))
        .unwrap()
        .write_all("#[test] fn three_is_not_two() { assert!(not_two(3)); }\n".as_bytes())
        .unwrap();
    run()
        .arg("mutants")
        .args(["--no-shuffle", "--iterate", "--in-place"])
        .arg("-d")
        .arg(temp.path())
        .assert()
        .code(2);
    assert_eq!(
        read_to_string(temp.path().join("mutants.out/missed.txt")).unwrap(),
        "src/lib.rs:2:36: replace not_two -> bool with true\n"
    );

    // There should only be one more mutant to test
    run()
        .arg("mutants")
        .args(["--list", "--iterate", "--in-place"])
        .arg("-d")
        .arg(temp.path())
        .assert()
        .success()
        .stdout("src/lib.rs:2:36: replace not_two -> bool with true\n");

    // Add another test
    File::options()
        .append(true)
        .open(temp.path().join("tests/main.rs"))
        .unwrap()
        .write_all("#[test] fn two_is_not_not_two() { assert!(!not_two(2)); }\n".as_bytes())
        .unwrap();
    run()
        .arg("mutants")
        .args(["--list", "--iterate", "--in-place"])
        .arg("-d")
        .arg(temp.path())
        .assert()
        .success()
        .stdout("src/lib.rs:2:36: replace not_two -> bool with true\n");
    run()
        .arg("mutants")
        .args(["--no-shuffle", "--iterate", "--in-place"])
        .arg("-d")
        .arg(temp.path())
        .assert()
        .success();
    assert_eq!(
        read_to_string(temp.path().join("mutants.out/missed.txt")).unwrap(),
        ""
    );
    assert_eq!(
        read_to_string(temp.path().join("mutants.out/caught.txt")).unwrap(),
        "src/lib.rs:2:36: replace not_two -> bool with true\n"
    );
    assert_eq!(
        read_to_string(temp.path().join("mutants.out/previously_caught.txt"))
            .unwrap()
            .lines()
            .count(),
        5
    );

    // nothing more is missed
    run()
        .arg("mutants")
        .args(["--list", "--iterate", "--in-place"])
        .arg("-d")
        .arg(temp.path())
        .assert()
        .success()
        .stdout("");
}

/// `INSTA_UPDATE=always` in the environment will cause Insta to update
/// the snapshots, so the tests will pass, so mutants will not be caught.
/// This test checks that cargo-mutants sets the environment variable
/// so that mutants are caught properly.
#[test]
fn insta_test_failures_are_detected() {
    for insta_update in ["auto", "always"] {
        println!("INSTA_UPDATE={insta_update}");
        let tmp_src_dir = copy_of_testdata("insta");
        run()
            .arg("mutants")
            .args(["--no-times", "--no-shuffle", "--caught", "-Ltrace"])
            .env("INSTA_UPDATE", insta_update)
            .current_dir(tmp_src_dir.path())
            .assert()
            .success();
    }
}

#[test]
fn diff_trees_well_tested() {
    for name in &["diff0", "diff1"] {
        let tmp = copy_of_testdata(name);
        run()
            .args(["mutants", "-d"])
            .arg(tmp.path())
            .assert()
            .success();
    }
}

#[test]
fn list_mutants_changed_in_diff1() {
    let src0 = read_to_string("testdata/diff0/src/lib.rs").unwrap();
    let src1 = read_to_string("testdata/diff1/src/lib.rs").unwrap();
    let diff = TextDiff::from_lines(&src0, &src1)
        .unified_diff()
        .context_radius(2)
        .header("a/src/lib.rs", "b/src/lib.rs")
        .to_string();
    println!("{diff}");

    let mut diff_file = NamedTempFile::new().unwrap();
    diff_file.write_all(diff.as_bytes()).unwrap();

    let tmp = copy_of_testdata("diff1");

    run()
        .args(["mutants", "--no-shuffle", "-j1", "-d"])
        .arg(tmp.path())
        .arg("--in-diff")
        .arg(diff_file.path())
        .assert()
        .success();

    // Between these trees we just added one function; the existing unchanged
    // function does not need to be tested.
    assert_eq!(
        read_to_string(tmp.path().join("mutants.out/caught.txt")).unwrap(),
        indoc! { "\
            src/lib.rs:6:5: replace two -> String with String::new()
            src/lib.rs:6:5: replace two -> String with \"xyzzy\".into()
        "}
    );

    let mutants_json: serde_json::Value =
        serde_json::from_str(&read_to_string(tmp.path().join("mutants.out/mutants.json")).unwrap())
            .unwrap();
    assert_eq!(
        mutants_json
            .as_array()
            .expect("mutants.json contains an array")
            .len(),
        2
    );
}

#[test]
fn binary_diff_is_not_an_error_and_matches_nothing() {
    // From https://github.com/sourcefrog/cargo-mutants/issues/391
    let mut diff_file = NamedTempFile::new().unwrap();
    diff_file.write_all(b"Binary files a/test-renderers/expected/renderers/fog-None-wgpu.png and b/test-renderers/expected/renderers/fog-None-wgpu.png differ\n").unwrap();
    let tmp = copy_of_testdata("diff1");
    run()
        .args(["mutants", "--no-shuffle", "-d"])
        .arg(tmp.path())
        .arg("--in-diff")
        .arg(diff_file.path())
        .arg("--list")
        .assert()
        .success()
        .stdout("")
        .stderr(predicate::str::contains("INFO Diff file is empty"));
}

#[test]
fn binary_git_diff_is_not_an_error_and_matches_nothing() {
    // From https://github.com/sourcefrog/cargo-mutants/issues/391
    let mut diff_file = NamedTempFile::new().unwrap();
    diff_file.write_all(
        indoc! {
            "
            diff --git a/test-renderers/expected/renderers/fog-None-wgpu.png b/test-renderers/expected/renderers/fog-None-wgpu.png
            index 616d6ea8..afd1b043 100644
            Binary files a/test-renderers/expected/renderers/fog-None-wgpu.png and b/test-renderers/expected/renderers/fog-None-wgpu.png differ
            "
        }.as_bytes()).unwrap();
    let tmp = copy_of_testdata("diff1");
    run()
        .args(["mutants", "--no-shuffle", "-d"])
        .arg(tmp.path())
        .arg("--in-diff")
        .arg(diff_file.path())
        .arg("--list")
        .assert()
        .success()
        .stdout("")
        .stderr(predicate::str::contains(
            "INFO Diff changes no Rust source files",
        ));
}

#[test]
fn empty_diff_is_not_an_error_and_matches_nothing() {
    let diff_file = NamedTempFile::new().unwrap();
    let tmp = copy_of_testdata("diff1");
    run()
        .args(["mutants", "--no-shuffle", "-d"])
        .arg(tmp.path())
        .arg("--in-diff")
        .arg(diff_file.path())
        .arg("--list")
        .assert()
        .success()
        .stdout("")
        .stderr(predicate::str::contains("INFO Diff file is empty"));
}

// <https://github.com/sourcefrog/cargo-mutants/issues/547>
#[test]
fn diff_containing_non_utf8_is_not_an_error() {
    let mut diff_file = NamedTempFile::new().unwrap();
    diff_file
        .write_all(
            b"--- b   2025-10-05 09:13:10.260014347 -0700
+++ b.8859-1    2025-10-05 09:13:46.056014914 -0700
@@ -1 +1 @@
-\xc3\x9f
+\xdf
",
        )
        .unwrap();
    let tmp = copy_of_testdata("diff1");
    run()
        .args(["mutants", "--no-shuffle", "-d"])
        .arg(tmp.path())
        .arg("--in-diff")
        .arg(diff_file.path())
        .arg("--list")
        .assert()
        .success()
        .stdout("")
        .stderr(" INFO Diff changes no Rust source files\n");
}

/// If the text in the diff doesn't look like the tree then error out.
#[test]
fn mismatched_diff_causes_error() {
    let src0 = read_to_string("testdata/diff0/src/lib.rs").unwrap();
    let src1 = read_to_string("testdata/diff1/src/lib.rs").unwrap();
    let diff = TextDiff::from_lines(&src0, &src1)
        .unified_diff()
        .context_radius(2)
        .header("a/src/lib.rs", "b/src/lib.rs")
        .to_string();
    let diff = diff.replace("fn", "FUNCTION");
    println!("{diff}");

    let mut diff_file = NamedTempFile::new().unwrap();
    diff_file.write_all(diff.as_bytes()).unwrap();

    let tmp = copy_of_testdata("diff1");

    run()
        .args(["mutants", "--no-shuffle", "-d"])
        .arg(tmp.path())
        .arg("--in-diff")
        .arg(diff_file.path())
        .assert()
        .failure()
        .stderr(predicates::str::contains(
            "Diff content doesn't match source file: src/lib.rs",
        ));
}

/// If the diff contains multiple deletions (with a new filename of /dev/null),
/// don't fail.
///
/// <https://github.com/sourcefrog/cargo-mutants/issues/219>
#[test]
fn diff_with_multiple_deletions_is_ok() {
    let diff = indoc! {r#"
        diff --git a/src/monitor/collect.rs b/src/monitor/collect.rs
        deleted file mode 100644
        index d842cf9..0000000
        --- a/src/monitor/collect.rs
        +++ /dev/null
        @@ -1,1 +0,0 @@
        -// Some stuff
        diff --git a/src/monitor/another.rs b/src/monitor/another.rs
        deleted file mode 100644
        index d842cf9..0000000
        --- a/src/monitor/collect.rs
        +++ /dev/null
        @@ -1,1 +0,0 @@
        -// More stuff
    "#};
    let mut diff_file = NamedTempFile::new().unwrap();
    diff_file.write_all(diff.as_bytes()).unwrap();

    let tmp = copy_of_testdata("diff1");

    run()
        .args(["mutants", "--no-shuffle", "-d"])
        .arg(tmp.path())
        .arg("--in-diff")
        .arg(diff_file.path())
        .assert()
        .stderr(predicates::str::contains(
            "INFO Diff changes no Rust source files",
        ))
        .success();
}

#[test]
fn in_place_check_leaves_no_changes() -> anyhow::Result<()> {
    fn check_file(tmp: &Path, new_name: &str, old_name: &str) -> anyhow::Result<()> {
        let orig_path = Path::new("testdata/small_well_tested");
        println!("comparing {new_name} and {old_name}");
        assert_eq!(
            read_to_string(tmp.join(new_name))?.replace("\r\n", "\n"),
            read_to_string(orig_path.join(old_name))?.replace("\r\n", "\n"),
            "{old_name} should be the same as {new_name}"
        );
        Ok(())
    }

    let tmp = copy_of_testdata("small_well_tested");
    let tmp_path = tmp.path();
    let output_tmp = TempDir::with_prefix("in_place_check_leaves_no_changes").unwrap();
    let cmd = run()
        .args(["mutants", "--in-place", "--check", "-d"])
        .arg(tmp.path())
        .arg("-o")
        .arg(output_tmp.path())
        .assert()
        .success();
    println!(
        "stdout:\n{}",
        String::from_utf8_lossy(&cmd.get_output().stdout)
    );
    println!(
        "stderr:\n{}",
        String::from_utf8_lossy(&cmd.get_output().stderr)
    );
    check_file(tmp_path, "Cargo.toml", "Cargo_test.toml")?;
    check_file(tmp_path, "src/lib.rs", "src/lib.rs")?;
    Ok(())
}

#[test]
fn error_value_catches_untested_ok_case() {
    // By default this tree should fail because it's configured to
    // generate an error value, and the tests forgot to check that
    // the code under test does return Ok.
    let tmp = copy_of_testdata("error_value");
    run()
        .arg("mutants")
        .args(["-v", "-V", "--no-times", "--no-shuffle"])
        .arg("-d")
        .arg(tmp.path())
        .assert()
        .code(2)
        .stderr("");
}

#[test]
fn no_config_option_disables_config_file_so_error_value_is_not_generated() {
    // In this case, the config file is not loaded. Error values are not
    // generated by default (because we don't know what a good value for
    // this tree would be), so no mutants are caught.
    let tmp_src_dir = copy_of_testdata("error_value");
    run()
        .arg("mutants")
        .args([
            "-v",
            "-V",
            "--no-times",
            "--no-shuffle",
            "-j1",
            "--no-config",
        ])
        .arg("-d")
        .arg(tmp_src_dir.path())
        .assert()
        .code(0)
        .stderr("")
        .stdout(predicate::function(|stdout: &str| {
            insta::assert_snapshot!(stdout);
            true
        }));
}

#[test]
fn list_mutants_with_error_value_from_command_line_list() {
    // This is not a good error mutant for this tree, which uses
    // anyhow, but it's a good test of the command line option.
    let tmp_src_dir = copy_of_testdata("error_value");
    run()
        .arg("mutants")
        .args([
            "--no-times",
            "--no-shuffle",
            "--no-config",
            "--list",
            "--error=::eyre::eyre!(\"mutant\")",
        ])
        .arg("-d")
        .arg(tmp_src_dir.path())
        .assert()
        .code(0)
        .stderr("")
        .stdout(predicate::function(|stdout: &str| {
            insta::assert_snapshot!(stdout);
            true
        }));
}

#[test]
fn warn_if_error_value_starts_with_err() {
    // Users might misunderstand what should be passed to --error,
    // so give a warning.
    let tmp_src_dir = copy_of_testdata("error_value");
    run()
        .arg("mutants")
        .args([
            "--no-times",
            "--no-shuffle",
            "--no-config",
            "--list",
            "--error=Err(anyhow!(\"mutant\"))",
        ])
        .arg("-d")
        .arg(tmp_src_dir.path())
        .assert()
        .code(0)
        .stderr(predicate::str::contains(
            "error_value option gives the value of the error, and probably should not start with Err(: got Err(anyhow!(\"mutant\"))"
        ));
}

#[test]
fn warn_unresolved_module() {
    let tmp_src_dir = copy_of_testdata("dangling_mod");
    run()
        .arg("mutants")
        .args(["--no-times", "--no-shuffle", "--no-config", "--list"])
        .arg("-d")
        .arg(tmp_src_dir.path())
        .assert()
        .code(0)
        .stderr(predicate::str::contains(
            r#"referent of mod not found definition_site="src/main.rs:3:1" mod_name=nonexistent"#,
        ));
}
#[test]
fn warn_module_outside_of_tree() {
    // manually copy tree, so that external path still resolves correctly for `cargo`
    //
    // [TEMP]/dangling_mod/*
    // [TEMP]/nested_mod/src/paths_in_main/a/foo.rs
    //
    let tree_name = "dangling_mod";
    let tmp_src_dir_parent = TempDir::with_prefix("warn_module_outside_of_tree").unwrap();
    let tmp_src_dir = tmp_src_dir_parent.path().join("dangling_mod");
    cp_r::CopyOptions::new()
        .filter(|path, _stat| {
            Ok(["target", "mutants.out", "mutants.out.old"]
                .iter()
                .all(|p| !path.starts_with(p)))
        })
        .copy_tree(
            std::path::Path::new("testdata").join(tree_name),
            &tmp_src_dir,
        )
        .unwrap();
    rename(
        tmp_src_dir.join("Cargo_test.toml"),
        tmp_src_dir.join("Cargo.toml"),
    )
    .unwrap();

    let external_file_path = tmp_src_dir_parent
        .path()
        .join("nested_mod/src/paths_in_main/a");
    create_dir_all(&external_file_path).unwrap();
    std::fs::copy(
        std::path::Path::new("testdata/nested_mod/src/paths_in_main/a/foo.rs"),
        external_file_path.join("foo.rs"),
    )
    .unwrap();

    run()
        .arg("mutants")
        .args(["--no-times", "--no-shuffle", "--no-config", "--list"])
        .arg("-d")
        .arg(tmp_src_dir)
        .assert()
        .code(0)
        .stderr(predicate::str::contains(
            r#"skipping source outside of tree: "src/../../nested_mod/src/paths_in_main/a/foo.rs""#,
        ));
}

#[test]
fn fail_when_error_value_does_not_parse() {
    let tmp_src_dir = copy_of_testdata("error_value");
    run()
        .arg("mutants")
        .args([
            "--no-times",
            "--no-shuffle",
            "--no-config",
            "--list",
            "--error=shouldn't work",
        ])
        .arg("-d")
        .arg(tmp_src_dir.path())
        .assert()
        .code(1)
        .stderr(predicate::str::contains(indoc! { "
            Error: Failed to parse error value \"shouldn\'t work\"

            Caused by:
                unexpected token
        "}))
        .stdout(predicate::str::is_empty());
}

fn has_color_listing() -> impl Predicate<str> {
    predicates::str::contains("with \x1b[33m0\x1b[0m")
}

fn has_ansi_escape() -> impl Predicate<str> {
    predicates::str::contains("\x1b[")
}

fn has_color_debug() -> impl Predicate<str> {
    predicates::str::contains("\x1b[34mDEBUG\x1b[0m")
}

/// The test fixtures force off colors, even if something else tries to turn it on.
#[test]
fn no_color_in_test_subprocesses_by_default() {
    run()
        .args(["mutants", "-d", "testdata/small_well_tested", "--list"])
        .assert()
        .success()
        .stdout(has_ansi_escape().not())
        .stderr(has_ansi_escape().not());
}

/// Colors can be turned on with `--color` and they show up in the listing and
/// in trace output.
#[test]
fn colors_always_shows_in_stdout_and_trace() {
    run()
        .args([
            "mutants",
            "-d",
            "testdata/small_well_tested",
            "--list",
            "--colors=always",
            "-Ltrace",
        ])
        .assert()
        .success()
        .stdout(has_color_listing())
        .stderr(has_color_debug());
}

#[test]
fn cargo_term_color_env_shows_colors() {
    run()
        .env("CARGO_TERM_COLOR", "always")
        .args([
            "mutants",
            "-d",
            "testdata/small_well_tested",
            "--list",
            "-Ltrace",
        ])
        .assert()
        .success()
        .stdout(has_color_listing())
        .stderr(has_color_debug());
}

#[test]
fn invalid_cargo_term_color_rejected_with_message() {
    run()
        .env("CARGO_TERM_COLOR", "invalid")
        .args([
            "mutants",
            "-d",
            "testdata/small_well_tested",
            "--list",
            "-Ltrace",
        ])
        .assert()
        .stderr(predicate::str::contains(
            // The message does not currently name the variable due to <https://github.com/clap-rs/clap/issues/5202>.
            "invalid value 'invalid'",
        ))
        .code(1);
}

/// Colors can be turned on with `CLICOLOR_FORCE`.
#[test]
fn clicolor_force_shows_in_stdout_and_trace() {
    run()
        .env("CLICOLOR_FORCE", "1")
        .args([
            "mutants",
            "-d",
            "testdata/small_well_tested",
            "--list",
            "--colors=never",
            "-Ltrace",
        ])
        .assert()
        .success()
        .stdout(has_color_listing())
        .stderr(has_color_debug());
}

#[test]
fn small_well_tested_tree_check_only() {
    let tmp_src_dir = copy_of_testdata("small_well_tested");
    run()
        .args(["mutants", "--check", "--no-shuffle", "--no-times"])
        .current_dir(tmp_src_dir.path())
        .assert()
        .success()
        .stdout(indoc! {r"
            Found 4 mutants to test
            ok       Unmutated baseline
            ok       src/lib.rs:5:5: replace factorial -> u32 with 0
            ok       src/lib.rs:5:5: replace factorial -> u32 with 1
            ok       src/lib.rs:7:11: replace *= with += in factorial
            ok       src/lib.rs:7:11: replace *= with /= in factorial
            4 mutants tested: 4 succeeded
        "})
        .stderr(" INFO Not using schemata, since they don't support --check\n");
    let outcomes = outcome_json_counts(&tmp_src_dir);
    assert_eq!(
        outcomes,
        serde_json::json!({
            "success": 4, // They did all build
            "caught": 0, // They weren't actually tested
            "unviable": 0,
            "missed": 0,
            "timeout": 0,
            "total_mutants": 4,
        })
    );
}

#[test]
fn small_well_tested_tree_check_only_shuffled() {
    let tmp_src_dir = copy_of_testdata("small_well_tested");
    run()
        .args(["mutants", "--check", "--no-times", "--shuffle"])
        .current_dir(tmp_src_dir.path())
        .assert()
        .success()
        .stdout(predicate::str::contains("4 mutants tested: 4 succeeded"));
    assert_eq!(
        outcome_json_counts(&tmp_src_dir),
        serde_json::json!({
            "success": 4, // They did all build
            "caught": 0, // They weren't actually tested
            "unviable": 0,
            "missed": 0,
            "timeout": 0,
            "total_mutants": 4,
        })
    );
}

#[test]
fn warning_when_no_mutants_found() {
    let tmp_src_dir = copy_of_testdata("everything_skipped");
    run()
        .args(["mutants", "--check", "--no-times", "--no-shuffle"])
        .current_dir(tmp_src_dir.path())
        .assert()
        .stderr(predicate::str::contains(
            "No mutants found under the active filters",
        ))
        .stdout(predicate::str::contains("Found 0 mutants to test"))
        .success(); // It's arguable, but better if CI doesn't fail in this case.
    // There is no outcomes.json? Arguably a bug.
}

#[test]
fn check_succeeds_in_tree_that_builds_but_fails_tests() {
    // --check doesn't actually run the tests so won't discover that they fail.
    let tmp_src_dir = copy_of_testdata("already_failing_tests");
    run()
        .args(["mutants", "--check", "--no-times", "--no-shuffle"])
        .current_dir(tmp_src_dir.path())
        .env_remove("RUST_BACKTRACE")
        .assert()
        .success()
        .stdout(predicate::function(|stdout: &str| {
            insta::assert_snapshot!(stdout, @r###"
            Found 4 mutants to test
            ok       Unmutated baseline
            ok       src/lib.rs:2:5: replace factorial -> u32 with 0
            ok       src/lib.rs:2:5: replace factorial -> u32 with 1
            ok       src/lib.rs:4:11: replace *= with += in factorial
            ok       src/lib.rs:4:11: replace *= with /= in factorial
            4 mutants tested: 4 succeeded
            "###);
            true
        }));
    assert_eq!(
        outcome_json_counts(&tmp_src_dir),
        serde_json::json!({
            "caught": 0,
            "missed": 0,
            "success": 4,
            "timeout": 0,
            "unviable": 0,
            "total_mutants": 4,
        })
    );
}

#[test]
fn check_tree_with_mutants_skip() {
    let tmp_src_dir = copy_of_testdata("hang_avoided_by_attr");
    run()
        .arg("mutants")
        .args(["--check", "--no-times", "--no-shuffle"])
        .current_dir(tmp_src_dir.path())
        .env_remove("RUST_BACKTRACE")
        .assert()
        .success()
        .stdout(indoc! { r"
            Found 6 mutants to test
            ok       Unmutated baseline
            ok       src/lib.rs:15:5: replace controlled_loop with ()
            ok       src/lib.rs:21:28: replace > with == in controlled_loop
            ok       src/lib.rs:21:28: replace > with < in controlled_loop
            ok       src/lib.rs:21:28: replace > with >= in controlled_loop
            ok       src/lib.rs:21:53: replace * with + in controlled_loop
            ok       src/lib.rs:21:53: replace * with / in controlled_loop
            6 mutants tested: 6 succeeded
            "})
        .stderr(" INFO Not using schemata, since they don't support --check\n");
    assert_eq!(
        outcome_json_counts(&tmp_src_dir),
        serde_json::json!({
            "caught": 0,
            "missed": 0,
            "success": 6,
            "timeout": 0,
            "unviable": 0,
            "total_mutants": 6,
        })
    );
}

#[test]
fn check_tree_where_build_fails() {
    let tmp_src_dir = copy_of_testdata("typecheck_fails");
    run()
        .arg("mutants")
        .args(["--check", "--no-times", "--no-shuffle"])
        .current_dir(tmp_src_dir.path())
        .env_remove("RUST_BACKTRACE")
        .assert()
        .code(4) // clean tests failed
        .stdout(predicate::str::contains("FAILED   Unmutated baseline"));
    assert_eq!(
        outcome_json_counts(&tmp_src_dir),
        serde_json::json!({
            "caught": 0,
            "missed": 0,
            "success": 0,
            "timeout": 0,
            "unviable": 0,
            "total_mutants": 0,
        })
    );
}

#[test]
fn unviable_mutation_of_struct_with_no_default() {
    let tmp_src_dir = copy_of_testdata("struct_with_no_default");
    run()
        .args([
            "mutants",
            "--line-col=false",
            "--check",
            "--no-times",
            "--no-shuffle",
            "-v",
            "-V",
        ])
        .arg("-d")
        .arg(tmp_src_dir.path())
        .assert()
        .success()
        .stdout(
            predicate::str::is_match(
                r"unviable *src/lib.rs:\d+:\d+: replace make_an_s -> S with Default::default\(\)",
            )
            .unwrap(),
        );
    assert_eq!(
        outcome_json_counts(&tmp_src_dir),
        serde_json::json!({
            "success": 0,
            "caught": 0,
            "unviable": 1,
            "missed": 0,
            "timeout": 0,
            "total_mutants": 1,
        })
    );
}

#[test]
fn open_by_manifest_path() {
    let tmp = copy_of_testdata("factorial");
    run()
        .args(["mutants", "--list", "--line-col=false", "--manifest-path"])
        .arg(tmp.path().join("Cargo.toml"))
        .assert()
        .success()
        .stdout(predicates::str::contains(
            "src/bin/factorial.rs: replace main with ()",
        ));
}

#[test]
fn list_warns_about_unmatched_packages() {
    run()
        .args([
            "mutants",
            "--list",
            "-d",
            "testdata/workspace",
            "-p",
            "notapackage",
        ])
        .assert()
        .stderr(predicates::str::contains(
            "Package \"notapackage\" not found in source tree",
        ))
        .code(0);
}

#[test]
fn list_files_json_workspace() {
    // Demonstrates that we get package names in the json listing.
    let tmp = copy_of_testdata("workspace");
    let cmd = run()
        .args(["mutants", "--list-files", "--json"])
        .current_dir(tmp.path())
        .assert()
        .success();
    assert_bytes_eq_json(
        &cmd.get_output().stdout,
        json! {
        [
          {
            "package": "cargo_mutants_testdata_workspace_utils",
            "path": "utils/src/lib.rs"
          },
          {
            "package": "main",
            "path": "main/src/main.rs"
          },
          {
            "package": "main2",
            "path": "main2/src/main.rs"
          }
        ]
        },
    );
}

#[test]
fn list_files_as_json_in_workspace_subdir() {
    let tmp = copy_of_testdata("workspace");
    let cmd = run()
        .args(["mutants", "--list-files", "--json", "--workspace"])
        .current_dir(tmp.path().join("main2"))
        .assert()
        .success();
    assert_bytes_eq_json(
        &cmd.get_output().stdout,
        json! {
            [
              {
                "package": "cargo_mutants_testdata_workspace_utils",
                "path": "utils/src/lib.rs"
              },
              {
                "package": "main",
                "path": "main/src/main.rs"
              },
              {
                "package": "main2",
                "path": "main2/src/main.rs"
              }
            ]
        },
    );
}

#[test]
fn workspace_tree_is_well_tested() {
    let tmp_src_dir = copy_of_testdata("workspace");
    run()
        // Checks each mutant's classic build and test phases.
        .args(["mutants", "--no-schemata", "-d"])
        .arg(tmp_src_dir.path())
        .assert()
        .success();
    // The outcomes.json has some summary data
    let json_str =
        fs::read_to_string(tmp_src_dir.path().join("mutants.out/outcomes.json")).unwrap();
    println!("outcomes.json:\n{json_str}");
    let json: serde_json::Value = json_str.parse().unwrap();
    let total = json["total_mutants"].as_u64().unwrap();
    assert!(total > 8);
    assert_eq!(json["caught"].as_u64().unwrap(), total);
    assert_eq!(json["missed"].as_u64().unwrap(), 0);
    assert_eq!(json["timeout"].as_u64().unwrap(), 0);
    let outcomes = json["outcomes"].as_array().unwrap();

    {
        let baseline = outcomes[0].as_object().unwrap();
        assert_eq!(baseline["scenario"].as_str().unwrap(), "Baseline");
        assert_eq!(baseline["summary"], "Success");
        let baseline_phases = baseline["phase_results"].as_array().unwrap();
        assert_eq!(baseline_phases.len(), 2);
        assert_eq!(baseline_phases[0]["process_status"], "Success");
        assert_eq!(
            baseline_phases[0]["argv"]
                .as_array()
                .unwrap()
                .iter()
                .map(|v| v.as_str().unwrap())
                .skip(1)
                .collect_vec(),
            [
                "test",
                "--no-run",
                "--verbose",
                "--package=cargo_mutants_testdata_workspace_utils@0.1.0",
                "--package=main@0.1.0",
                "--package=main2@0.1.0"
            ]
        );
        assert_eq!(baseline_phases[1]["process_status"], "Success");
        assert_eq!(
            baseline_phases[1]["argv"]
                .as_array()
                .unwrap()
                .iter()
                .map(|v| v.as_str().unwrap())
                .skip(1)
                .collect_vec(),
            [
                "test",
                "--verbose",
                "--package=cargo_mutants_testdata_workspace_utils@0.1.0",
                "--package=main@0.1.0",
                "--package=main2@0.1.0"
            ],
        );
    }

    assert!(outcomes.len() > 9);
    for outcome in &outcomes[1..] {
        let mutant = &outcome["scenario"]["Mutant"];
        let package_name = mutant["package"].as_str().unwrap();
        assert_ne!(package_name, "");
        assert_eq!(outcome["summary"], "CaughtMutant");
        let mutant_phases = outcome["phase_results"].as_array().unwrap();
        assert_eq!(mutant_phases.len(), 2);
        assert_eq!(mutant_phases[0]["process_status"], "Success");
        assert_eq!(
            mutant_phases[0]["argv"].as_array().unwrap()[1..=2],
            ["test", "--no-run"]
        );
        assert_eq!(mutant_phases[1]["process_status"], json!({"Failure": 101}));
        assert_eq!(
            mutant_phases[1]["argv"].as_array().unwrap()[1..=2],
            ["test", "--verbose"],
        );
    }
    {
        let baseline = json["outcomes"][0].as_object().unwrap();
        assert_eq!(baseline["scenario"].as_str().unwrap(), "Baseline");
        assert_eq!(baseline["summary"], "Success");
        let baseline_phases = baseline["phase_results"].as_array().unwrap();
        assert_eq!(baseline_phases.len(), 2);
        assert_eq!(baseline_phases[0]["process_status"], "Success");
        assert_eq!(
            baseline_phases[0]["argv"].as_array().unwrap()[1..]
                .iter()
                .map(|v| v.as_str().unwrap())
                .collect_vec(),
            [
                "test",
                "--no-run",
                "--verbose",
                "--package=cargo_mutants_testdata_workspace_utils@0.1.0",
                "--package=main@0.1.0",
                "--package=main2@0.1.0"
            ],
        );
        assert_eq!(baseline_phases[1]["process_status"], "Success");
        assert_eq!(
            baseline_phases[1]["argv"].as_array().unwrap()[1..]
                .iter()
                .map(|v| v.as_str().unwrap())
                .collect_vec(),
            [
                "test",
                "--verbose",
                "--package=cargo_mutants_testdata_workspace_utils@0.1.0",
                "--package=main@0.1.0",
                "--package=main2@0.1.0"
            ],
        );
    }
}

#[test]
/// Baseline tests in a workspace only test the packages that will later
/// be mutated.
/// See <https://github.com/sourcefrog/cargo-mutants/issues/151>
fn in_workspace_only_relevant_packages_included_in_baseline_tests_by_file_filter() {
    let tmp = copy_of_testdata("package_fails");
    run()
        .args([
            "mutants",
            "-f",
            "passing/src/lib.rs",
            "--no-shuffle",
            "-j1",
            "-d",
        ])
        .arg(tmp.path())
        .assert()
        .success();
    assert_snapshot!(
        read_to_string(tmp.path().join("mutants.out/caught.txt")).unwrap(),
        @r###"
    passing/src/lib.rs:2:5: replace triple -> usize with 0
    passing/src/lib.rs:2:5: replace triple -> usize with 1
    passing/src/lib.rs:2:7: replace * with + in triple
    passing/src/lib.rs:2:7: replace * with / in triple
    "###);
    assert_eq!(
        read_to_string(tmp.path().join("mutants.out/timeout.txt")).unwrap(),
        ""
    );
    assert_eq!(
        read_to_string(tmp.path().join("mutants.out/missed.txt")).unwrap(),
        ""
    );
    assert_eq!(
        read_to_string(tmp.path().join("mutants.out/unviable.txt")).unwrap(),
        ""
    );
}

/// Even the baseline test only tests the explicitly selected packages,
/// so it doesn't fail if some packages don't build.
#[test]
fn baseline_test_respects_package_options() {
    let tmp = copy_of_testdata("package_fails");
    run()
        .args([
            "mutants",
            "--package",
            "cargo-mutants-testdata-package-fails-passing",
            "--no-shuffle",
            "-j1",
            "-d",
        ])
        .arg(tmp.path())
        .assert()
        .success();
    assert_snapshot!(
        read_to_string(tmp.path().join("mutants.out/caught.txt")).unwrap(),
        @r###"
    passing/src/lib.rs:2:5: replace triple -> usize with 0
    passing/src/lib.rs:2:5: replace triple -> usize with 1
    passing/src/lib.rs:2:7: replace * with + in triple
    passing/src/lib.rs:2:7: replace * with / in triple
    "###
    );
    assert_eq!(
        read_to_string(tmp.path().join("mutants.out/timeout.txt")).unwrap(),
        ""
    );
    assert_eq!(
        read_to_string(tmp.path().join("mutants.out/missed.txt")).unwrap(),
        ""
    );
    assert_eq!(
        read_to_string(tmp.path().join("mutants.out/unviable.txt")).unwrap(),
        ""
    );
}

#[test]
fn in_workspace_only_default_members_are_mutated_if_present() {
    let tmp = copy_of_testdata("workspace_default_members");
    run()
        .args(["mutants", "--no-shuffle", "--list", "-d"])
        .arg(tmp.path())
        .assert()
        .success()
        .stdout(
            predicates::ord::eq(
                "\
            main/src/main.rs:1:18: replace + with -\n\
            main/src/main.rs:1:18: replace + with *\n\
            ",
            )
            .normalize(),
        );
}

#[test]
fn cross_package_tests() {
    // This workspace has two packages, one of which contains the tests.
    // Mutating the one with no tests will find test gaps, but
    // either testing the whole workspace, or naming the test package,
    // will show that it's actually all well tested.
    //
    // <https://github.com/sourcefrog/cargo-mutants/issues/394>

    let tmp = copy_of_testdata("cross_package_tests");
    let path = tmp.path();

    // Testing only this one package will find gaps.
    run()
        .args(["mutants", "-v", "--shard=0/4"])
        .arg("--no-times")
        .arg("-d")
        .arg(path.join("lib"))
        .assert()
        .stdout(predicate::str::contains("1 mutant tested: 1 missed"))
        .code(2); // missed mutants

    // Just asking to *mutate* the whole workspace will not cause us
    // to run the tests in "tests" against mutants in "lib".
    run()
        .args(["mutants", "--workspace", "--shard=0/4"])
        .arg("-d")
        .arg(path.join("lib"))
        .assert()
        .stdout(predicate::str::contains("1 missed"))
        .code(2); // missed mutants

    // Similarly, starting in the workspace dir is not enough.
    run()
        .args(["mutants", "-v", "--shard=0/4"])
        .arg("-d")
        .arg(path)
        .assert()
        .stdout(predicate::str::contains("1 missed"))
        .code(2); // missed mutants

    // Testing the whole workspace does catch everything.
    run()
        .args(["mutants", "--test-workspace=true", "--shard=0/4"])
        .arg("-d")
        .arg(path.join("lib"))
        .assert()
        .stdout(predicate::str::contains("1 caught"))
        .code(0);

    // And naming the test package also catches everything.
    run()
        .args([
            "mutants",
            "--test-package=cargo-mutants-testdata-cross-package-tests-tests",
            "--shard=0/4",
        ])
        .arg("-d")
        .arg(path.join("lib"))
        .assert()
        .stdout(predicate::str::contains("1 caught"))
        .code(0);

    // Using the wrong package name gives a warning
    run()
        .args(["mutants", "--test-package=tests"])
        .arg("-d")
        .arg(path.join("lib"))
        .env_remove("RUST_BACKTRACE")
        .assert()
        .stderr(predicate::str::contains(
            "WARN Package \"tests\" not found in source tree\n",
        ))
        .success();

    // You can configure the test package in the workspace
    let cargo_dir = path.join(".cargo");
    create_dir(&cargo_dir).unwrap();
    let mutants_toml_path = cargo_dir.join("mutants.toml");
    write(&mutants_toml_path, b"test_workspace = true").unwrap();
    // Now the mutants are caught
    run()
        .args(["mutants"])
        .arg("--shard=0/4")
        .arg("-d")
        .arg(path.join("lib"))
        .assert()
        .stdout(predicate::str::contains("1 caught"))
        .code(0);

    // It would also work to name the test package
    write(
        &mutants_toml_path,
        br#"test_package = ["cargo-mutants-testdata-cross-package-tests-tests"]"#,
    )
    .unwrap();
    run()
        .args(["mutants"])
        .arg("--shard=0/4")
        .arg("-d")
        .arg(path.join("lib"))
        .assert()
        .stdout(predicate::str::contains("1 caught"))
        .code(0);
}

#[test]
fn list_diff_json_contains_diffs() {
    let tmp = copy_of_testdata("factorial");
    let cmd = run()
        .args(["mutants", "--list", "--json", "--diff", "-d"])
        .arg(tmp.path())
        .assert()
        .success(); // needed for lifetime
    let out = cmd.get_output();
    assert_eq!(String::from_utf8_lossy(&out.stderr), "");
    println!("{}", String::from_utf8_lossy(&out.stdout));
    let out_json = serde_json::from_slice::<serde_json::Value>(&out.stdout).unwrap();
    let mutants_json = out_json.as_array().expect("json output is array");
    assert_eq!(mutants_json.len(), 5);
    assert!(mutants_json.iter().all(|e| {
        e.as_object().unwrap()["diff"]
            .as_str()
            .unwrap()
            .contains("--- src/bin/factorial.rs")
    }));
}

#[test]
fn list_mutants_in_factorial() {
    let tmp = copy_of_testdata("factorial");
    run()
        .arg("mutants")
        .arg("--list")
        .current_dir(&tmp)
        .assert_insta("list_mutants_in_factorial");
}

#[test]
fn list_mutants_in_factorial_json() {
    let tmp = copy_of_testdata("factorial");
    run()
        .arg("mutants")
        .arg("--list")
        .arg("--json")
        .current_dir(tmp.path())
        .assert_insta("list_mutants_in_factorial_json");
}

#[test]
fn list_mutants_in_cfg_attr_mutants_skip() {
    let tmp_src_dir = copy_of_testdata("cfg_attr_mutants_skip");
    run()
        .arg("mutants")
        .arg("--list")
        .current_dir(tmp_src_dir.path())
        .assert_insta("list_mutants_in_cfg_attr_mutants_skip");
}

#[test]
fn list_mutants_in_cfg_attr_mutants_skip_json() {
    let tmp_src_dir = copy_of_testdata("cfg_attr_mutants_skip");
    run()
        .arg("mutants")
        .arg("--list")
        .arg("--json")
        .current_dir(tmp_src_dir.path())
        .assert_insta("list_mutants_in_cfg_attr_mutants_skip_json");
}

#[test]
fn list_mutants_in_cfg_attr_test_skip() {
    let tmp_src_dir = copy_of_testdata("cfg_attr_test_skip");
    run()
        .arg("mutants")
        .arg("--list")
        .current_dir(tmp_src_dir.path())
        .assert_insta("list_mutants_in_cfg_attr_test_skip");
}

#[test]
fn list_mutants_in_cfg_attr_test_skip_json() {
    let tmp_src_dir = copy_of_testdata("cfg_attr_test_skip");
    run()
        .arg("mutants")
        .arg("--list")
        .arg("--json")
        .current_dir(tmp_src_dir.path())
        .assert_insta("list_mutants_in_cfg_attr_test_skip_json");
}

/// A malformed regex inside `#[mutants::exclude_re("...")]` must be reported
/// to the user via the CLI, with the offending source location and the regex
/// parser's human-readable explanation of why the regex is invalid. When the
/// source contains more than one malformed regex, only the first one is
/// reported, locking in the "preserve the first error" semantics of
/// `DiscoveryVisitor` so each run produces a single actionable message.
#[test]
fn exclude_re_attr_two_invalid_regexes_reports_only_the_first() {
    let tmp_src_dir = copy_of_testdata("exclude_re_attr_two_invalid_regexes");
    run()
        .arg("mutants")
        .arg("--list")
        .current_dir(tmp_src_dir.path())
        .env_remove("RUST_BACKTRACE")
        .assert()
        .failure()
        .stderr(contains(
            r#"invalid regex in #[mutants::exclude_re("(first_invalid")]"#,
        ))
        .stderr(contains("src/lib.rs:"))
        .stderr(contains("unclosed group"))
        .stderr(contains("(second_invalid").not());
}

#[test]
fn list_mutants_with_dir_option() {
    let temp = copy_of_testdata("factorial");
    run()
        .arg("mutants")
        .arg("--list")
        .arg("--dir")
        .arg(temp.path())
        .assert_insta("list_mutants_with_dir_option");
}

#[test]
fn list_mutants_with_diffs_in_factorial() {
    let tmp = copy_of_testdata("factorial");
    run()
        .arg("mutants")
        .arg("--list")
        .arg("--diff")
        .current_dir(&tmp)
        .assert_insta("list_mutants_with_diffs_in_factorial");
}

#[test]
fn list_mutants_well_tested() {
    let tmp = copy_of_testdata("well_tested");
    run()
        .arg("mutants")
        .arg("--list")
        .current_dir(tmp.path())
        .assert_insta("list_mutants_well_tested");
}

#[test]
fn list_mutants_well_tested_examine_name_filter() {
    let tmp = copy_of_testdata("well_tested");
    run()
        .arg("mutants")
        .args(["--list", "--file", "nested_function.rs"])
        .current_dir(tmp.path())
        .assert_insta("list_mutants_well_tested_examine_name_filter");
}

#[test]
fn list_mutants_well_tested_exclude_name_filter() {
    let tmp = copy_of_testdata("well_tested");
    run()
        .arg("mutants")
        .args(["--list", "--exclude", "simple_fns.rs"])
        .current_dir(tmp.path())
        .assert_insta("list_mutants_well_tested_exclude_name_filter");
}

#[test]
fn list_mutants_well_tested_exclude_folder_filter() {
    let tmp = copy_of_testdata("with_child_directories");
    run()
        .arg("mutants")
        .args(["--list", "--exclude", "module"])
        .current_dir(tmp.path())
        .assert_insta("list_mutants_well_tested_exclude_folder_filter");
}

#[test]
fn list_mutants_well_tested_examine_and_exclude_name_filter_combined() {
    let tmp = copy_of_testdata("with_child_directories");
    run()
        .arg("mutants")
        .args([
            "--list",
            "--file",
            "src/module/utils/**/*.rs",
            "--exclude",
            "nested_function.rs",
        ])
        .current_dir(tmp.path())
        .assert_insta("list_mutants_well_tested_examine_and_exclude_name_filter_combined");
}

#[test]
fn list_mutants_regex_filters() {
    let tmp = copy_of_testdata("well_tested");
    run()
        .arg("mutants")
        .args(["--list", "--re", "divisible"])
        .arg("-d")
        .arg(tmp.path())
        .assert_insta("list_mutants_regex_filters");
}

#[test]
fn list_mutants_regex_anchored_matches_full_line() {
    let tmp = copy_of_testdata("well_tested");
    run()
        .arg("mutants")
        .args([
            "--list",
            "--re",
            r"^src/simple_fns.rs:\d+:\d+: replace returns_unit with \(\)$",
        ])
        .arg("-d")
        .arg(tmp.path())
        .assert()
        .success()
        .stdout("src/simple_fns.rs:8:5: replace returns_unit with ()\n");
}

#[test]
fn list_mutants_regex_filters_json() {
    let tmp = copy_of_testdata("well_tested");
    run()
        .arg("mutants")
        .args([
            "--list",
            "--re",
            "divisible",
            "--exclude-re",
            "false",
            "--json",
        ])
        .arg("-d")
        .arg(tmp.path())
        .assert_insta("list_mutants_regex_filters_json");
}

#[test]
fn list_mutants_well_tested_multiple_examine_and_exclude_name_filter_with_files_and_folders() {
    let tmp = copy_of_testdata("with_child_directories");
    run()
        .arg("mutants")
        .args(["--list", "--file", "module_methods.rs", "--file", "utils", "--exclude", "**/sub_utils/**", "--exclude", "nested_function.rs"])
        .current_dir(tmp.path())
        .assert_insta("list_mutants_well_tested_multiple_examine_and_exclude_name_filter_with_files_and_folders");
}

#[test]
fn list_mutants_json_well_tested() {
    let tmp = copy_of_testdata("well_tested");
    run()
        .arg("mutants")
        .arg("--list")
        .arg("--json")
        .current_dir(tmp.path())
        .assert_insta("list_mutants_json_well_tested");
}

#[test]
fn list_files_text_well_tested() {
    let tmp = copy_of_testdata("well_tested");
    run()
        .arg("mutants")
        .arg("--list-files")
        .current_dir(tmp.path())
        .assert_insta("list_files_text_well_tested");
}

#[test]
fn list_files_respects_file_filters() {
    // Files matching excludes *are* visited to find references to other modules,
    // but they're not included in --list-files.
    let tmp = copy_of_testdata("well_tested");
    run()
        .arg("mutants")
        .args(["--list-files", "--exclude", "lib.rs"])
        .current_dir(tmp.path())
        .assert()
        .success()
        .stdout(predicate::str::contains("methods.rs"))
        .stdout(predicate::str::contains("lib.rs").not());
}

#[test]
fn list_files_json_well_tested() {
    let tmp = copy_of_testdata("well_tested");
    run()
        .arg("mutants")
        .arg("--list-files")
        .arg("--json")
        .current_dir(tmp.path())
        .assert_insta("list_files_json_well_tested");
}

#[test]
fn no_mutants_in_tree_everything_skipped() {
    let tmp_src_dir = copy_of_testdata("everything_skipped");
    run()
        .args(["mutants", "--list"])
        .arg("--dir")
        .arg(tmp_src_dir.path())
        .assert()
        .stderr(predicate::str::is_empty()) // not an error or warning
        .stdout(predicate::str::is_empty())
        .success();
}

#[test]
fn list_mutants_with_alternate_registry() {
    // For https://github.com/sourcefrog/cargo-mutants/issues/428

    // This tree has a non-default registry that ends up just pointing back to crates.io, but under another name.
    //
    // Without running cargo metadata properly this will fail.
    //
    // The tree doesn't actually generate any mutants.
    //
    // To reproduce the failure it's important that we *don't* run from the tree's directory.
    let tmp = copy_of_testdata("alternate_registry");
    run()
        .arg("mutants")
        .arg("--list")
        .arg("--dir")
        .arg(tmp.path())
        .assert()
        .stdout("")
        .success();
}

fn write_config_file(tempdir: &TempDir, config: &str) {
    let path = tempdir.path();
    create_dir_all(path.join(".cargo")).unwrap();
    write(path.join(".cargo/mutants.toml"), config.as_bytes()).unwrap();
}

#[test]
fn invalid_toml_rejected() {
    let testdata = copy_of_testdata("well_tested");
    write_config_file(
        &testdata,
        r#"what even is this?
        "#,
    );
    run()
        .args(["mutants", "--list-files", "-d"])
        .arg(testdata.path())
        .assert()
        .failure()
        .stderr(predicates::str::contains("Error: parse toml from "));
}

#[test]
fn invalid_field_rejected() {
    let testdata = copy_of_testdata("well_tested");
    write_config_file(
        &testdata,
        r#"wobble = false
        "#,
    );
    run()
        .args(["mutants", "--list-files", "-d"])
        .arg(testdata.path())
        .assert()
        .failure()
        .stderr(
            predicates::str::contains("Error: parse toml from ")
                .and(predicates::str::contains("unknown field `wobble`")),
        );
}

#[test]
fn list_with_config_file_exclusion() {
    let testdata = copy_of_testdata("well_tested");
    write_config_file(
        &testdata,
        r#"exclude_globs = ["src/*_mod.rs"]
        "#,
    );
    run()
        .args(["mutants", "--list-files", "-d"])
        .arg(testdata.path())
        .assert()
        .success()
        .stdout(predicates::str::contains("_mod.rs").not());
    run()
        .args(["mutants", "--list", "-d"])
        .arg(testdata.path())
        .assert()
        .success()
        .stdout(predicates::str::contains("_mod.rs").not());
}

#[test]
fn list_with_config_file_inclusion() {
    let testdata = copy_of_testdata("well_tested");
    write_config_file(
        &testdata,
        r#"examine_globs = ["src/*_mod.rs"]
        "#,
    );
    run()
        .args(["mutants", "--list-files", "-d"])
        .arg(testdata.path())
        .assert()
        .success()
        .stdout(predicates::str::diff(indoc! { "\
            src/inside_mod.rs
            src/item_mod.rs
        " }));
    run()
        .args(["mutants", "--list", "-d"])
        .arg(testdata.path())
        .assert()
        .success()
        .stdout(predicates::str::contains("simple_fns.rs").not());
}

#[test]
fn file_argument_merges_with_config_examine_globs_key() {
    let testdata = copy_of_testdata("well_tested");
    write_config_file(
        &testdata,
        r#"examine_globs = ["src/*_mod.rs"]
        "#,
    );
    run()
        .args(["mutants", "--list-files", "-d"])
        .arg(testdata.path())
        .args(["--file", "src/simple_fns.rs"])
        .assert()
        .success()
        .stdout(predicates::str::diff(indoc! { "\
            src/inside_mod.rs
            src/item_mod.rs
            src/simple_fns.rs
        " }));
}

#[test]
fn exclude_file_argument_merge_with_config() {
    let testdata = copy_of_testdata("well_tested");
    write_config_file(
        &testdata,
        indoc! { r#"
            examine_globs = ["src/*_mod.rs"]
            exclude_globs = ["src/inside_mod.rs"]
        "#},
    );
    run()
        .args(["mutants", "--list-files", "-d"])
        .arg(testdata.path())
        .args(["--file", "src/*.rs"])
        .args(["--exclude", "src/*_mod.rs"])
        .args(["--exclude", "src/s*.rs"])
        .args(["--exclude", "src/n*.rs"])
        .args(["--exclude", "src/b*.rs"])
        .assert()
        .success()
        .stderr("")
        .stdout(predicates::str::diff(indoc! {"\
            src/lib.rs
            src/arc.rs
            src/empty_fns.rs
            src/methods.rs
            src/result.rs
            src/traits.rs
        " }));
}

// Note: copy_target config option parsing and command line override behavior
// is tested in unit tests in src/options.rs, not here, because these integration
// tests cannot easily verify that the target directory was actually copied or not
// (the temporary build directories are cleaned up after cargo-mutants finishes).

#[test]
fn list_with_config_file_regexps() {
    let testdata = copy_of_testdata("well_tested");
    write_config_file(
        &testdata,
        r#"
        # comments are ok
        examine_re = ["divisible"]
        exclude_re = ["-> bool with true"]
        "#,
    );
    let cmd = run()
        .args(["mutants", "--list", "--line-col=false", "-d"])
        .arg(testdata.path())
        .assert()
        .success();
    assert_snapshot!(
        String::from_utf8_lossy(&cmd.get_output().stdout),
        @r###"
    src/simple_fns.rs: replace divisible_by_three -> bool with false
    src/simple_fns.rs: replace == with != in divisible_by_three
    src/simple_fns.rs: replace % with / in divisible_by_three
    src/simple_fns.rs: replace % with + in divisible_by_three
    "###
    );
}

#[test]
fn exclude_re_on_command_line_merged_with_config() {
    let testdata = copy_of_testdata("well_tested");
    write_config_file(
        &testdata,
        r#"
            exclude_re = [".*"]     # would exclude everything
        "#,
    );
    run()
        .args(["mutants", "--list", "-d"])
        .arg(testdata.path())
        .assert()
        .success()
        .stdout(predicates::str::is_empty());
    // Also tests that the alias --exclude-regex is accepted
    let cmd = run()
        .args(["mutants", "--list", "--line-col=false", "-d"])
        .arg(testdata.path())
        .args(["--exclude-regex", " -> "])
        .args(["-f", "src/simple_fns.rs"])
        .assert()
        .success();
    assert_eq!(String::from_utf8_lossy(&cmd.get_output().stdout), "");
}

#[test]
fn tree_fails_without_needed_feature() {
    // The point of this tree is to check that Cargo features can be turned on,
    // but let's make sure it does fail as intended if they're not.
    let testdata = copy_of_testdata("fails_without_feature");
    run()
        .args(["mutants", "-d"])
        .arg(testdata.path())
        .assert()
        .failure()
        .stderr(predicates::str::contains(
            "test failed in an unmutated tree",
        ));
}

#[test]
fn additional_cargo_args() {
    let testdata = copy_of_testdata("fails_without_feature");
    write_config_file(
        &testdata,
        r#"
        additional_cargo_args = ["--features", "needed"]
        "#,
    );
    run()
        .args(["mutants", "-d"])
        .arg(testdata.path())
        .assert()
        .success();
}

#[test]
fn additional_cargo_test_args() {
    let testdata = copy_of_testdata("fails_without_feature");
    write_config_file(
        &testdata,
        r#"
        additional_cargo_test_args = ["--all-features", ]
        "#,
    );
    run()
        .args(["mutants", "-d"])
        .arg(testdata.path())
        .assert()
        .success();
}

#[test]
fn features_config_option() {
    let testdata = copy_of_testdata("fails_without_feature");
    write_config_file(
        &testdata,
        r#"
        features = ["needed"]
        "#,
    );
    run()
        .args(["mutants", "-d"])
        .arg(testdata.path())
        .assert()
        .success();
}

#[test]
fn all_features_config_option() {
    let testdata = copy_of_testdata("fails_without_feature");
    write_config_file(
        &testdata,
        r#"
        all_features = true
        "#,
    );
    run()
        .args(["mutants", "-d"])
        .arg(testdata.path())
        .assert()
        .success();
}

#[test]
/// Set the `--output` directory via `output` config directive.
fn output_option_use_config() {
    let output_tmpdir = TempDir::new().unwrap();
    let output_via_config = output_tmpdir.path().join("output_via_config");
    let testdata = copy_of_testdata("factorial");

    let out_path_str = output_via_config
        .to_string_lossy()
        .escape_default()
        .to_string();
    write_config_file(&testdata, &format!("output = \"{out_path_str}\""));

    assert!(
        !testdata.path().join("mutants.out").exists(),
        "mutants.out should not be in a clean copy of the test data"
    );

    run()
        .arg("mutants")
        .args(["--check", "--no-times"])
        .arg("-d")
        .arg(testdata.path())
        .assert()
        .success();

    assert!(
        !testdata.path().join("mutants.out").exists(),
        "mutants.out should not be in the source directory"
    );
    let mutants_out = output_via_config.join("mutants.out");
    assert!(
        mutants_out.exists(),
        "mutants.out is in changed `output` directory"
    );
    for name in [
        "mutants.json",
        "debug.log",
        "outcomes.json",
        "missed.txt",
        "caught.txt",
        "timeout.txt",
        "unviable.txt",
    ] {
        assert!(mutants_out.join(name).is_file(), "{name} is in mutants.out");
    }
}

#[test]
fn mutate_single_file() {
    let tmp = TempDir::new().unwrap();
    let source_path = tmp.path().join("source.rs");
    write(&source_path, b"fn main() { println!(\"Hello, world!\"); }").unwrap();

    // Generate a list as text
    let cmd = run()
        .arg("mutants")
        .arg("--Zmutate-file")
        .arg(&source_path)
        .assert()
        .success();
    let out = cmd.get_output();
    assert_eq!(String::from_utf8_lossy(&out.stderr), "");
    assert_eq!(
        String::from_utf8_lossy(&out.stdout),
        "source.rs:1:13: replace main with ()\n"
    );

    // Generate a list as JSON
    let cmd = run()
        .arg("mutants")
        .arg("--Zmutate-file")
        .arg(&source_path)
        .arg("--json")
        .assert()
        .success();
    let out = cmd.get_output();
    assert_eq!(String::from_utf8_lossy(&out.stderr), "");
    let json = serde_json::from_slice::<serde_json::Value>(&out.stdout).unwrap();
    dbg!(&json);
    let json = json.as_array().expect("output json should be an array");
    assert_eq!(json.len(), 1);
    let j0 = &json[0];
    assert_eq!(j0["file"].as_str().unwrap(), "source.rs");
    assert_eq!(j0["span"]["start"]["line"].as_u64().unwrap(), 1);
    assert_eq!(j0["replacement"].as_str().unwrap(), "()");

    // Generate with a config from the command line
    let config_path = tmp.path().join("mutants_config.toml");
    write(&config_path, r#"exclude_re = ["main"]"#.as_bytes()).unwrap();
    let cmd = run()
        .arg("mutants")
        .arg("--Zmutate-file")
        .arg(&source_path)
        .arg("--config")
        .arg(&config_path)
        .assert()
        .success();
    let out = cmd.get_output();
    assert_eq!(String::from_utf8_lossy(&out.stderr), "");
    assert_eq!(String::from_utf8_lossy(&out.stdout), "");
}

#[test]
fn in_diff_with_mismatched_content_returns_exit_code_5() {
    // Test that when the diff doesn't match the source tree, we get exit code 5
    let tmp = copy_of_testdata("diff1");

    // Create a diff that shows the new file content as something different
    // from what's actually in the tree. The diff parser will try to match
    // line 1 to be 'WRONG_CONTENT' but the actual file has 'pub fn one() -> String {'
    let diff_text = "\
--- a/src/lib.rs
+++ b/src/lib.rs
@@ -1,3 +1,3 @@
-pub fn old() -> String {
+WRONG_CONTENT
     \"one\".to_owned()
 }
";

    let mut diff_file = NamedTempFile::new().unwrap();
    diff_file.write_all(diff_text.as_bytes()).unwrap();

    run()
        .args(["mutants", "-d"])
        .arg(tmp.path())
        .arg("--in-diff")
        .arg(diff_file.path())
        .assert()
        .code(5)
        .stderr(contains("Diff content doesn't match source file"));
}

#[test]
fn in_diff_with_nonexistent_file_returns_exit_code_6() {
    // Test that a nonexistent diff file returns exit code 6
    let tmp = copy_of_testdata("diff1");

    run()
        .args(["mutants", "-d"])
        .arg(tmp.path())
        .arg("--in-diff")
        .arg("/nonexistent/path/to/diff.patch")
        .assert()
        .code(6)
        .stderr(contains("Failed to read diff file").or(contains("Failed to open diff file")));
}

// Experimental `--schemata` ============================================================

/// Summaries of each mutant's outcome, by mutant name, from a `mutants.out` directory.
fn mutant_summaries(mutants_out: &Path) -> std::collections::BTreeMap<String, String> {
    let outcomes: serde_json::Value = read_to_string(mutants_out.join("outcomes.json"))
        .expect("read outcomes.json")
        .parse()
        .expect("parse outcomes.json");
    outcomes["outcomes"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|outcome| {
            let name = outcome["scenario"]["Mutant"]["name"].as_str()?;
            Some((
                name.to_owned(),
                outcome["summary"].as_str().unwrap().to_owned(),
            ))
        })
        .collect()
}

/// Run cargo-mutants classically and with `--schemata` on copies of the same tree,
/// assert that every mutant, embedded or fallback, has the same outcome both ways and
/// that embedded and fallback mutants together are all the mutants, and return
/// `schemata.json`.
///
/// `schemata_env` is set only for the `--schemata` run.
fn assert_schemata_outcomes_match_classic(
    tree_name: &str,
    args: &[&str],
    schemata_env: &[(&str, &str)],
) -> serde_json::Value {
    assert_schemata_outcomes_match_classic_with(tree_name, args, &[], schemata_env)
}

/// Like [`assert_schemata_outcomes_match_classic`], with `schemata_args` given only
/// to the `--schemata` run.
fn assert_schemata_outcomes_match_classic_with(
    tree_name: &str,
    args: &[&str],
    schemata_args: &[&str],
    schemata_env: &[(&str, &str)],
) -> serde_json::Value {
    let tmp = copy_of_testdata(tree_name);
    let classic_out = tempdir().unwrap();
    let schemata_out = tempdir().unwrap();
    // Mutants' internals asserted by callers, like which tests ran, assume all the
    // tests run, unless the caller chooses coverage-based selection.
    let mut schemata_args = [&["--schemata"], schemata_args].concat();
    if !schemata_args
        .iter()
        .any(|arg| arg.starts_with("--test-selection"))
    {
        schemata_args.push("--test-selection=all");
    }
    for (out, extra_args, env) in [
        (&classic_out, ["--no-schemata"].as_slice(), [].as_slice()),
        (&schemata_out, schemata_args.as_slice(), schemata_env),
    ] {
        let output = run()
            .envs(env.iter().copied())
            .args(["mutants", "--no-times", "-d"])
            .arg(tmp.path())
            .arg("-o")
            .arg(out.path())
            .args(args)
            .args(extra_args)
            .timeout(std::time::Duration::from_secs(600))
            .output()
            .unwrap();
        println!(
            "{extra_args:?} stdout:\n{}\nstderr:\n{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        // Missed mutants and timeouts give nonzero codes, but not a usage or internal error.
        assert!(
            matches!(output.status.code(), Some(0 | 2 | 3)),
            "unexpected exit {:?}",
            output.status
        );
    }
    let classic = mutant_summaries(&classic_out.path().join("mutants.out"));
    let schemata_dir = schemata_out.path().join("mutants.out");
    let schemata = mutant_summaries(&schemata_dir);
    let report: serde_json::Value = read_to_string(schemata_dir.join("schemata.json"))
        .unwrap()
        .parse()
        .unwrap();
    let embedded: HashSet<&str> = report["mutant_tests"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["name"].as_str().unwrap())
        .collect();
    let fallback: HashSet<&str> = report["fallback_mutants"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["name"].as_str().unwrap())
        .collect();
    let all: HashSet<&str> = classic.keys().map(String::as_str).collect();
    assert!(embedded.is_disjoint(&fallback));
    assert_eq!(
        embedded.union(&fallback).copied().collect::<HashSet<_>>(),
        all
    );
    assert_eq!(
        schemata.keys().collect_vec(),
        classic.keys().collect_vec(),
        "every mutant has an outcome"
    );
    let mismatches = classic
        .keys()
        .filter(|name| classic[*name] != schemata[*name])
        .map(|name| {
            format!(
                "{name}: classic {} schemata {}",
                classic[name], schemata[name]
            )
        })
        .collect_vec();
    assert!(mismatches.is_empty(), "outcomes differ:\n{mismatches:#?}");
    report
}

#[test]
fn schemata_outcomes_match_classic_in_schemata_tree_with_dropped_mutants_recorded_unviable() {
    // Recording proven-unviable mutants without a build is the default.
    let report =
        assert_schemata_outcomes_match_classic("schemata", &["--minimum-test-timeout=5"], &[]);
    // Tests are replayed directly: the library's unit tests, the integration test
    // target, then the doctests. The integration target runs only an ignored
    // test, so it isn't replayed for each mutant.
    assert_eq!(report["test_exec"], "direct");
    assert_eq!(report["replay_commands"], 3);
    assert_eq!(report["idle_commands_skipped"], 1);
    // Without --jobs, the number of mutants tested at once is measured, starting
    // from one copy of the tests, up to half the CPUs.
    let probes = report["jobs_probe"].as_array().unwrap();
    if std::thread::available_parallelism().unwrap().get() >= 4 {
        assert_eq!(probes[0]["jobs"], 1);
        assert!(probes.iter().any(|p| p["jobs"] == report["test_jobs"]));
    } else {
        assert_eq!(probes.as_slice(), [] as [serde_json::Value; 0]);
        assert_eq!(report["test_jobs"], 1);
    }
    let embedded_genres = report["embedded_by_genre"]
        .as_object()
        .unwrap()
        .keys()
        .collect_vec();
    assert_eq!(
        embedded_genres,
        [
            "BinaryOperator",
            "FnValue",
            "MatchArm",
            "MatchArmGuard",
            "UnaryOperator"
        ]
    );
    let fallback_reasons = report["fallback_by_reason"]
        .as_object()
        .unwrap()
        .keys()
        .collect_vec();
    assert_eq!(
        fallback_reasons,
        [
            "compile_error",
            "const_context",
            "impl_trait_return",
            "let_chain",
            "unsupported_genre"
        ]
    );
    // Recorded unviable without a classic build, and still the same outcome as
    // classic: one from the schema's compile error, one let chain.
    assert_eq!(report["dropped_mutants"], "unviable");
    assert_eq!(report["proven_unviable"], 2);
    let summaries = report["mutant_tests"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["summary"].as_str().unwrap())
        .unique()
        .sorted()
        .collect_vec();
    assert_eq!(summaries, ["CaughtMutant", "MissedMutant", "Timeout"]);
}

#[test]
fn schemata_outcomes_match_classic_in_factorial_tree_with_cargo_test_exec() {
    let report = assert_schemata_outcomes_match_classic(
        "factorial",
        &[],
        &[("CARGO_MUTANTS_SCHEMATA_EXEC", "cargo")],
    );
    assert_eq!(report["fallback"], 0);
    assert_eq!(report["test_exec"], "cargo_test");
    assert_eq!(report["unexpected_rebuilds"], 0);
}

#[test]
fn schemata_outcomes_match_classic_in_well_tested_tree_with_parallel_jobs() {
    let report = assert_schemata_outcomes_match_classic("well_tested", &["-j", "4"], &[]);
    assert_eq!(report["jobs"], 4);
    assert_eq!(report["test_exec"], "direct");
    // --jobs is used as given, without measuring.
    assert_eq!(report["test_jobs"], 4);
    assert_eq!(report["jobs_probe"].as_array().unwrap().len(), 0);
}

/// A missed mutant runs every replayed test command, except those that ran no
/// tests in the baseline, like the `schemata` tree's target whose only test is
/// ignored.
#[test]
fn schemata_in_schemata_tree_skips_test_targets_that_run_no_tests() {
    let tmp = copy_of_testdata("schemata");
    let out = tempdir().unwrap();
    run()
        .args([
            "mutants",
            "--schemata",
            "--test-selection=all",
            "--no-times",
            "-j1",
        ])
        .args(["--re", "is_square -> bool with true", "-d"])
        .arg(tmp.path())
        .arg("-o")
        .arg(out.path())
        .timeout(OUTER_TIMEOUT)
        .assert()
        .code(2);
    let outcomes: serde_json::Value =
        read_to_string(out.path().join("mutants.out").join("outcomes.json"))
            .unwrap()
            .parse()
            .unwrap();
    let mutant = outcomes["outcomes"]
        .as_array()
        .unwrap()
        .iter()
        .find(|o| o["scenario"]["Mutant"].is_object())
        .unwrap();
    assert_eq!(mutant["summary"], "MissedMutant");
    let programs = mutant["phase_results"][0]["argv"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| {
            let path = p.as_str().unwrap();
            path.rsplit(['/', '\\'])
                .next()
                .unwrap()
                .split('-')
                .next()
                .unwrap()
                .to_owned()
        })
        .collect_vec();
    assert_eq!(programs, ["cargo_mutants_testdata_schemata", "rustdoc"]);
}

#[test]
fn schemata_stop_after_build_in_schemata_tree_reports_errors_blamed_for_drops_without_testing() {
    let tmp = copy_of_testdata("schemata");
    let out = tempdir().unwrap();
    run()
        .env("CARGO_MUTANTS_SCHEMATA_STOP_AFTER", "build")
        .args(["mutants", "--schemata", "--no-times", "-d"])
        .arg(tmp.path())
        .arg("-o")
        .arg(out.path())
        .timeout(OUTER_TIMEOUT)
        .assert()
        .success();
    let mutants_out = out.path().join("mutants.out");
    let report: serde_json::Value = read_to_string(mutants_out.join("schemata.json"))
        .unwrap()
        .parse()
        .unwrap();
    assert_eq!(report["mutant_tests"].as_array().unwrap().len(), 0);
    assert!(mutant_summaries(&mutants_out).is_empty());
    let dropped = report["fallback_mutants"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|m| m["reason"] == "compile_error")
        .collect_vec();
    assert_eq!(dropped.len(), 1);
    let started = dropped[0];
    let name = started["name"].as_str().unwrap();
    assert!(
        name.ends_with("replace started -> std::time::Instant with Default::default()"),
        "{name}"
    );
    assert_eq!(started["proven_unviable"], true);
    let blame = &started["blame"][0];
    assert_eq!(blame["code"], "E0277");
    assert_eq!(blame["blamed"], "arm");
    // The schema keeps the source's lines, so the error is on the mutant's line.
    let mutant_line = name.split(':').take(2).join(":");
    assert!(
        blame["location"]
            .as_str()
            .unwrap()
            .starts_with(&format!("{mutant_line}:")),
        "{blame}"
    );
}

/// With `-j2`, the fallback mutants of a `--schemata` run are tested classically in the
/// schema's build dir and one build dir seeded from its `target/`; embedded mutants have
/// only a test phase; and the schema build and the time spent on fallback mutants, by
/// reason, are logged as timing events.
#[test]
fn schemata_fallback_in_schemata_tree_uses_seed_target_and_logs_timing() {
    let tmp = copy_of_testdata("schemata");
    // `double` is a const fn, so its mutants fall back; `weighted_sum`'s are embedded.
    // `auto` test selection collects coverage when the baseline's timings say it pays, and
    // that seeds a second build dir, so the count below would depend on the machine's load.
    let output = run()
        .args([
            "mutants",
            "--schemata",
            "--no-times",
            "-j2",
            "--test-selection=all",
        ])
        .args(["--re", "double|weighted_sum", "-d"])
        .arg(tmp.path())
        .timeout(OUTER_TIMEOUT)
        .output()
        .unwrap();
    let mutants_out = tmp.path().join("mutants.out");
    let debug_log = read_to_string(mutants_out.join("debug.log")).unwrap();
    assert!(
        matches!(output.status.code(), Some(0 | 2)),
        "unexpected exit {:?}; debug log:\n{debug_log}",
        output.status
    );
    let report: serde_json::Value = read_to_string(mutants_out.join("schemata.json"))
        .unwrap()
        .parse()
        .unwrap();
    let names = |key: &str| -> HashSet<String> {
        report[key]
            .as_array()
            .unwrap()
            .iter()
            .map(|t| t["name"].as_str().unwrap().to_owned())
            .collect()
    };
    let embedded = names("mutant_tests");
    let fallback = names("fallback_mutants");
    assert!(!embedded.is_empty());
    assert!(fallback.len() >= 2, "fallback: {fallback:?}");

    let outcomes: serde_json::Value = read_to_string(mutants_out.join("outcomes.json"))
        .unwrap()
        .parse()
        .unwrap();
    for outcome in outcomes["outcomes"].as_array().unwrap() {
        let Some(name) = outcome["scenario"]["Mutant"]["name"].as_str() else {
            continue;
        };
        let phases = outcome["phase_results"]
            .as_array()
            .unwrap()
            .iter()
            .map(|pr| pr["phase"].as_str().unwrap())
            .collect_vec();
        if embedded.contains(name) {
            assert_eq!(phases, ["Test"], "{name}");
        } else {
            assert!(fallback.contains(name), "{name}");
            assert_eq!(phases[0], "Build", "{name}");
        }
    }

    assert_eq!(
        debug_log.matches("Seeded target dir").count(),
        1,
        "expected one seeded build dir for the fallback mutants; debug log:\n{debug_log}"
    );
    assert!(
        debug_log.contains(": timing.schema_build "),
        "debug log:\n{debug_log}"
    );
    assert!(
        debug_log
            .lines()
            .any(|line| line.contains(": timing.schema_fallback reason=ConstContext count=")),
        "debug log:\n{debug_log}"
    );
    let timing_lab = debug_log
        .lines()
        .find(|line| line.contains(": timing.lab "))
        .expect("timing.lab event");
    assert!(timing_lab.contains(" workers=2 "), "{timing_lab}");
}

#[test]
fn schemata_baseline_fails_when_fallback_package_tests_fail_in_schemata_fallback_only_package_tree()
{
    // Every mutant of `const_only` falls back, and its tests fail in the unmutated
    // tree. Its tests are part of the baseline, so no mutants are tested, just as
    // without --schemata.
    let tmp = copy_of_testdata("schemata_fallback_only_package");
    for extra_args in [[].as_slice(), ["--schemata"].as_slice()] {
        let out = tempdir().unwrap();
        run()
            .args(["mutants", "--no-times", "--workspace", "-d"])
            .arg(tmp.path())
            .arg("-o")
            .arg(out.path())
            .args(extra_args)
            .timeout(std::time::Duration::from_secs(600))
            .assert()
            .code(4);
        let summaries = mutant_summaries(&out.path().join("mutants.out"));
        assert!(summaries.is_empty(), "{extra_args:?}: {summaries:?}");
    }
}

#[test]
fn schemata_tests_compile_time_code_classically_in_schemata_compile_time_dependency_tree() {
    // `table` runs in a build script and `words` in a proc macro, where the mutant id
    // can't be seen, so their mutants are tested the classic way.
    let report = assert_schemata_outcomes_match_classic(
        "schemata_compile_time_dependency",
        &["--workspace", "--test-workspace=true"],
        &[],
    );
    let fallbacks = schemata_fallbacks(&report);
    for package in ["table/", "words/", "macros/"] {
        assert!(
            fallbacks.iter().any(|(name, _)| name.starts_with(package)),
            "{package}: {fallbacks:?}"
        );
    }
    for (name, reason) in &fallbacks {
        let expected = if name.starts_with("macros/") {
            "proc_macro_crate"
        } else {
            assert!(
                name.starts_with("table/") || name.starts_with("words/"),
                "{name}"
            );
            "compile_time_dependency"
        };
        assert_eq!(reason, expected, "{name}");
    }
    let tests = schemata_mutant_tests(&report);
    assert_ne!(tests, [] as [(String, String, bool); 0]);
    assert!(
        tests.iter().all(|(name, _, _)| name.starts_with("app/")),
        "{tests:?}"
    );
}

#[test]
fn schemata_is_rejected_with_nextest() {
    let tmp = copy_of_testdata("factorial");
    run()
        .args(["mutants", "--schemata", "--test-tool=nextest", "-d"])
        .arg(tmp.path())
        .assert()
        .code(1)
        .stderr("Error: --schemata can't be used with --test-tool=nextest\n");
}

/// The names of the mutants tested with the schema, from `schemata.json`, with their
/// summaries and whether they were reached.
fn schemata_mutant_tests(report: &serde_json::Value) -> Vec<(String, String, bool)> {
    report["mutant_tests"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| {
            (
                t["name"].as_str().unwrap().to_owned(),
                t["summary"].as_str().unwrap().to_owned(),
                t["reached"].as_bool().unwrap(),
            )
        })
        .collect()
}

/// The names of the fallback mutants, from `schemata.json`, with their reasons.
fn schemata_fallbacks(report: &serde_json::Value) -> Vec<(String, String)> {
    report["fallback_mutants"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| {
            (
                t["name"].as_str().unwrap().to_owned(),
                t["reason"].as_str().unwrap().to_owned(),
            )
        })
        .collect()
}

#[test]
fn schemata_embeds_files_named_in_source_and_retests_their_missed_mutants_in_schemata_reads_own_source_tree()
 {
    // The tests read source files with `include_str!`. Those files are embedded, since
    // their text is the same for every mutant; but mutants in them that the schema
    // misses are tested again the classic way, where the mutated text is read.
    let report =
        assert_schemata_outcomes_match_classic("schemata_reads_own_source", &["--workspace"], &[]);
    let read_files = ["module_reader/src/shapes.rs", "root_reader/src/lib.rs"];
    assert_eq!(report["source_read_files"], json!(read_files));
    let in_read_file = |name: &str| read_files.iter().any(|f| name.starts_with(f));
    // The mutated function, from a name like `f.rs:1:2: replace f -> u32 with 0` or
    // `f.rs:1:2: replace * with + in f`.
    let function = |name: &str| match name.split_once(" -> ") {
        Some((before, _)) => before.rsplit(' ').next().unwrap().to_owned(),
        None => name.rsplit(" in ").next().unwrap().to_owned(),
    };
    // `area` and `sub` are only checked by reading their source.
    let fallbacks = schemata_fallbacks(&report);
    assert_eq!(
        fallbacks
            .iter()
            .map(|(name, _)| function(name))
            .unique()
            .sorted()
            .collect_vec(),
        ["area", "sub"],
        "{fallbacks:?}"
    );
    for (name, reason) in &fallbacks {
        assert_eq!(reason, "source_read_by_tests_missed_retest", "{name}");
    }
    assert_eq!(
        report["fallback_time_by_reason"]["source_read_by_tests_missed_retest"]["count"],
        fallbacks.len()
    );
    // Mutants in read files that the schema catches keep their schema outcome; missed
    // mutants in other files are not tested again.
    let tests = schemata_mutant_tests(&report);
    let (read, unread): (Vec<_>, Vec<_>) =
        tests.iter().partition(|(name, _, _)| in_read_file(name));
    assert_ne!(read, [] as [&(String, String, bool); 0]);
    for (name, summary, _) in &read {
        assert_eq!(summary, "CaughtMutant", "{name}");
    }
    assert_ne!(unread, [] as [&(String, String, bool); 0]);
    for (name, summary, _) in &unread {
        assert_eq!(function(name), "double", "{name}");
        assert_eq!(summary, "MissedMutant", "{name}");
    }
    assert_eq!(report["source_read_mutants"], read.len() + fallbacks.len());
}

#[test]
fn schemata_tests_all_mutants_classically_when_baseline_fails_in_schemata_reads_source_at_runtime_tree()
 {
    // The test reads its source file from `file!()`, which can't be seen beforehand,
    // so it fails with the schema: then every mutant is tested the classic way.
    let report =
        assert_schemata_outcomes_match_classic("schemata_reads_source_at_runtime", &[], &[]);
    assert_eq!(
        report["fallback_by_reason"],
        json!({"schema_changes_behavior": 4})
    );
    assert_eq!(
        report["fallback_time_by_reason"]["schema_changes_behavior"]["count"],
        4
    );
    assert_eq!(report["mutant_tests"], json!([]));
}

#[test]
fn schemata_leaves_files_tests_read_out_of_the_schema_when_its_baseline_fails_in_schemata_golden_source_tree()
 {
    // Tests compare files named by string literals with golden copies, so they fail
    // with the schema. Those files are left out of the schema and its baseline is run
    // again: the other mutants stay embedded.
    let report =
        assert_schemata_outcomes_match_classic("schemata_golden_source", &["--workspace"], &[]);
    let read_files = ["module_golden/src/table.rs", "root_golden/src/lib.rs"];
    assert_eq!(report["source_read_files"], json!(read_files));
    let retry = &report["baseline_retry"];
    assert_eq!(retry["outcome"], "passed", "{retry}");
    assert_eq!(retry["files"], json!(read_files));
    assert_eq!(
        retry["packages"],
        json!(["cargo-mutants-testdata-schemata-root-golden"])
    );
    let tests = schemata_mutant_tests(&report);
    assert_ne!(tests, [] as [(String, String, bool); 0]);
    for (name, _, _) in &tests {
        assert!(name.starts_with("module_golden/src/lib.rs:"), "{name}");
    }
    let fallbacks = schemata_fallbacks(&report);
    assert_eq!(retry["mutants"], fallbacks.len());
    for (name, reason) in &fallbacks {
        let expected = if name.starts_with("root_golden/src/shapes.rs:") {
            // The crate root carries the helper module, so the whole package is left out.
            "crate_root_read_by_tests"
        } else {
            assert!(
                read_files.iter().any(|file| name.starts_with(file)),
                "{name}"
            );
            "source_read_by_tests"
        };
        assert_eq!(reason, expected, "{name}");
    }
    let reasons = fallbacks.iter().map(|(_, reason)| reason).counts();
    assert_eq!(reasons.len(), 2, "{reasons:?}");
    for (reason, count) in reasons {
        assert_eq!(
            report["fallback_time_by_reason"][reason]["count"], count,
            "{reason}"
        );
    }
}

#[test]
fn schemata_tests_missed_mutants_classically_in_schemata_env_cleared_tree() {
    // An integration test runs the binary with a cleared environment, so it runs the
    // unmutated binary whatever the mutant: the binary's mutants look missed with the
    // schema, and are tested again the classic way.
    let report = assert_schemata_outcomes_match_classic("schemata_env_cleared", &[], &[]);
    let executables = report["env_cleared_executables"].as_array().unwrap();
    assert_eq!(executables.len(), 1);
    assert!(
        executables[0]
            .as_str()
            .unwrap()
            .contains("cargo-mutants-testdata-schemata-env-cleared"),
        "{executables:?}"
    );
    let fallbacks = schemata_fallbacks(&report);
    assert_eq!(fallbacks.len(), 3, "{fallbacks:?}");
    for (name, reason) in &fallbacks {
        assert!(name.starts_with("src/main.rs"), "{name}");
        assert_eq!(reason, "environment_cleared");
    }
    assert_eq!(
        report["fallback_time_by_reason"]["environment_cleared"]["count"],
        3
    );
    // The library's mutants run in a child process that inherits the environment,
    // the test binary run again, which sees the mutant id.
    let tests = schemata_mutant_tests(&report);
    assert_eq!(tests.len(), 4);
    for (name, summary, reached) in &tests {
        assert!(name.starts_with("src/lib.rs"), "{name}");
        assert_eq!(summary, "CaughtMutant", "{name}");
        assert!(reached, "{name}");
    }
}

#[test]
fn schemata_detects_interfering_and_flaky_tests_in_schemata_interference_tree() {
    let report = assert_schemata_outcomes_match_classic("schemata_interference", &["-j", "2"], &[]);
    // Two copies of the tests at once in the shared build directory write the same
    // file, so mutants are tested one at a time.
    assert_eq!(report["concurrent_baseline_passed"], false);
    assert_eq!(report["test_jobs"], 1);
    // A test fails once for each mutant. The mutants of `untested` never run, so
    // that failure can't be theirs, and they are tested again, and missed.
    let tests = schemata_mutant_tests(&report);
    for (name, summary, reached) in &tests {
        assert_eq!(*reached, !name.contains("untested"), "{name}");
        assert_eq!(
            summary,
            if *reached {
                "CaughtMutant"
            } else {
                "MissedMutant"
            },
            "{name}"
        );
    }
    assert_eq!(report["retested_unreached"], 4);
}

/// Without `--jobs`, the tests are run as several copies at once to choose how many
/// mutants to test at once; if they interfere, mutants are tested one at a time.
#[test]
fn schemata_without_jobs_in_schemata_interference_tree_tests_one_mutant_at_a_time() {
    if std::thread::available_parallelism().unwrap().get() < 4 {
        // Only one copy is probed with fewer than 4 CPUs, so nothing is learned.
        return;
    }
    let report = assert_schemata_outcomes_match_classic("schemata_interference", &[], &[]);
    let probes = report["jobs_probe"].as_array().unwrap();
    assert_eq!(probes.last().unwrap()["passed"], false);
    assert_eq!(report["concurrent_baseline_passed"], false);
    assert_eq!(report["test_jobs"], 1);
}

#[test]
fn schemata_outcomes_match_classic_in_schemata_proc_macro_attrs_tree() {
    let report = assert_schemata_outcomes_match_classic("schemata_proc_macro_attrs", &[], &[]);
    // A macro that keeps the body's spans lets compile errors be blamed on single
    // mutants, so the mutants in `sum` stay embedded.
    let tests = schemata_mutant_tests(&report);
    assert_eq!(
        tests
            .iter()
            .filter(|(name, _, _)| name.contains(" in sum") || name.contains("replace sum"))
            .count(),
        4,
        "{tests:?}"
    );
    // A macro that gives the body the attribute's span makes errors point outside
    // any mutant, so every mutant in that file falls back; except that replacements
    // of the value of `odds`, which returns `impl Trait`, are never embedded.
    let respanned = schemata_fallbacks(&report)
        .into_iter()
        .filter(|(name, _)| name.starts_with("src/respanned.rs"))
        .collect_vec();
    assert_eq!(respanned.len(), 11, "{respanned:?}");
    assert!(
        respanned.iter().all(|(name, reason)| {
            if name.contains("replace odds ->") {
                reason == "impl_trait_return"
            } else {
                reason == "file_compile_error"
            }
        }),
        "{respanned:?}"
    );
}

#[test]
fn schemata_outcomes_match_classic_in_schemata_no_std_tree() {
    let report = assert_schemata_outcomes_match_classic("schemata_no_std", &[], &[]);
    // Only functions are mutated, not the code in the `macro_rules!` definition.
    assert_eq!(report["mutants"], 8);
    assert_eq!(report["fallback"], 0);
    // Unit tests and doctests.
    assert_eq!(report["replay_commands"], 2);
    for (name, summary, reached) in schemata_mutant_tests(&report) {
        // Code disabled by a feature is never compiled, so its mutants are missed.
        let disabled = name.contains("disabled");
        assert_eq!(reached, !disabled, "{name}");
        assert_eq!(
            summary,
            if disabled {
                "MissedMutant"
            } else {
                "CaughtMutant"
            },
            "{name}"
        );
    }
}

// Experimental `--test-selection=coverage` ==============================================

/// True if `llvm-profdata` and `llvm-cov` can be found as `--test-selection=coverage`
/// looks for them: from `LLVM_PROFDATA` and `LLVM_COV`, or the `llvm-tools` rustup
/// component of the toolchain that builds the testdata trees.
///
/// If not, says on stderr that `test` is skipped, and why. This bypasses the test
/// harness's output capture, and `.config/nextest.toml` shows these tests' output
/// even when they pass, so a skip is never silent.
///
/// In CI, that is when the `CI` environment variable is set, the tools are required,
/// and their absence fails the test, unless
/// `CARGO_MUTANTS_TESTS_ALLOW_MISSING_LLVM_TOOLS` is set, for CI platforms where
/// rustup's llvm-tools aren't available.
fn llvm_tools_available(test: &str) -> bool {
    if env::var_os("LLVM_PROFDATA").is_some() && env::var_os("LLVM_COV").is_some() {
        return true;
    }
    let rustc = |args: &[&str]| {
        let output = std::process::Command::new("rustc")
            .args(args)
            .current_dir("testdata")
            .output()
            .unwrap();
        String::from_utf8(output.stdout).unwrap()
    };
    let version = rustc(&["-vV"]);
    let host = version
        .lines()
        .find_map(|line| line.strip_prefix("host: "))
        .unwrap();
    let bin = Path::new(rustc(&["--print", "sysroot"]).trim())
        .join("lib/rustlib")
        .join(host)
        .join("bin");
    let available = ["llvm-profdata", "llvm-cov"].iter().all(|tool| {
        bin.join(format!("{tool}{}", env::consts::EXE_SUFFIX))
            .is_file()
    });
    if !available {
        let is_set = |name| env::var_os(name).is_some_and(|value| !value.is_empty());
        let reason = format!(
            "llvm-profdata and llvm-cov not found in {}; \
            install them with `rustup component add llvm-tools`, or set LLVM_PROFDATA and LLVM_COV",
            bin.display()
        );
        assert!(
            !is_set("CI") || is_set("CARGO_MUTANTS_TESTS_ALLOW_MISSING_LLVM_TOOLS"),
            "{test} needs llvm-tools in CI: {reason}"
        );
        // Not `eprintln!`, which the test harness captures.
        let message = format!("SKIPPED {test}: {reason}\n");
        std::io::stderr().write_all(message.as_bytes()).unwrap();
    }
    available
}

/// The mutants of each plan in a `schemata.json` report, by plan name.
fn mutants_by_plan(report: &serde_json::Value) -> std::collections::BTreeMap<String, Vec<String>> {
    report["mutant_tests"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| {
            (
                t["selection"]["plan"].as_str().unwrap().to_owned(),
                t["name"].as_str().unwrap().to_owned(),
            )
        })
        .into_group_map()
        .into_iter()
        .collect()
}

/// Arguments of every `coverage_scope_` run: every package's tests for each mutant, in a
/// fixed order, with no timing table.
const COVERAGE_SCOPE_ARGS: &[&str] = &["--test-workspace=true", "--no-shuffle", "--no-times"];

/// Run every mutant of the copy `tree` with coverage, and move the map it writes out of
/// the output directory that the next run replaces. Returns the map's path.
fn coverage_scope_base_map(tree: &Path, extra_args: &[&str]) -> std::path::PathBuf {
    run()
        .args(["mutants", "--test-selection=coverage", "-d"])
        .arg(tree)
        .args(COVERAGE_SCOPE_ARGS)
        .args(extra_args)
        .timeout(std::time::Duration::from_secs(600))
        .assert()
        .code(predicate::in_iter([0, 2, 3]));
    let kept = tree.join("coverage-base.json");
    rename(tree.join("mutants.out/coverage.json"), &kept).unwrap();
    kept
}

/// A JSON file, parsed.
fn coverage_scope_json(path: &Path) -> serde_json::Value {
    serde_json::from_str(&read_to_string(path).unwrap()).unwrap()
}

/// The `schemata.json` of the last run in the copy `tree`.
fn coverage_scope_report(tree: &Path) -> serde_json::Value {
    coverage_scope_json(&tree.join("mutants.out/schemata.json"))
}

/// The names of the tests of a map's selection `index`, in index order.
fn coverage_scope_test_names(map: &serde_json::Value, index: usize) -> Vec<String> {
    map["selections"][index]["tests"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["name"].as_str().unwrap_or("").to_owned())
        .collect()
}

/// The sorted names of the tests that a list of indexes into `names` picks.
fn coverage_scope_named(indexes: &serde_json::Value, names: &[String]) -> Vec<String> {
    indexes
        .as_array()
        .unwrap()
        .iter()
        .map(|i| names[usize::try_from(i.as_u64().unwrap()).unwrap()].clone())
        .sorted()
        .collect()
}

#[test]
fn coverage_scope_map_records_each_test_that_executes_a_function_in_test_selection_coverage_tree() {
    if !llvm_tools_available(
        "coverage_scope_map_records_each_test_that_executes_a_function_in_test_selection_coverage_tree",
    ) {
        return;
    }
    let tmp = copy_of_testdata("test_selection_coverage");
    let map = coverage_scope_json(&coverage_scope_base_map(tmp.path(), &[]));
    assert_eq!(map["version"], 1);
    let commit = &map["cargo_mutants_commit"];
    assert!(
        commit.is_null() || commit.as_str().unwrap().len() == 40,
        "{commit}"
    );
    assert!(map["machine"]["logical_cpus"].as_u64().unwrap() >= 1);
    let lib = read_to_string(tmp.path().join("src/lib.rs")).unwrap();
    assert_eq!(
        map["files"]["src/lib.rs"]["lines"]
            .as_array()
            .unwrap()
            .len(),
        lib.lines().count()
    );
    let names = coverage_scope_test_names(&map, 0);
    let tests_of = |path: &str| {
        let functions = map["selections"][0]["functions"].as_array().unwrap();
        let records = functions.iter().filter(|f| f["path"] == path).collect_vec();
        assert!(!records.is_empty(), "{path} in {functions:#?}");
        records
            .iter()
            .flat_map(|f| coverage_scope_named(&f["tests"], &names))
            .sorted()
            .dedup()
            .collect_vec()
    };
    assert_eq!(
        tests_of("src/lib.rs: add"),
        ["test::add_slowly", "test::add_small_numbers"]
    );
    assert_eq!(tests_of("src/lib.rs: untested"), Vec::<String>::new());
    let add_mutants = map["mutants"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|m| m["description"].as_str().unwrap().contains("add"))
        .collect_vec();
    assert_ne!(add_mutants, [] as [&serde_json::Value; 0]);
    for mutant in add_mutants {
        assert_eq!(
            coverage_scope_named(&mutant["plan"]["tests"], &names),
            ["test::add_slowly", "test::add_small_numbers"],
            "{mutant:#}"
        );
    }
}

#[test]
fn coverage_scope_map_is_not_written_without_coverage_in_test_selection_coverage_tree() {
    let tmp = copy_of_testdata("test_selection_coverage");
    run()
        .args(["mutants", "--test-selection=all", "--no-shuffle", "-d"])
        .arg(tmp.path())
        .timeout(std::time::Duration::from_secs(600))
        .assert()
        .code(predicate::in_iter([0, 2]));
    assert!(tmp.path().join("mutants.out/outcomes.json").is_file());
    assert!(!tmp.path().join("mutants.out/coverage.json").exists());
}

#[test]
fn coverage_scope_map_is_not_written_by_a_run_scoped_to_a_diff_in_test_selection_coverage_tree() {
    if !llvm_tools_available(
        "coverage_scope_map_is_not_written_by_a_run_scoped_to_a_diff_in_test_selection_coverage_tree",
    ) {
        return;
    }
    let tmp = copy_of_testdata("test_selection_coverage");
    let lib = tmp.path().join("src/lib.rs");
    let before = read_to_string(&lib).unwrap();
    let after = before.replacen("a + b", "b + a", 1);
    assert_ne!(after, before);
    write(&lib, &after).unwrap();
    let diff = tmp.path().join("branch.diff");
    let unified = TextDiff::from_lines(&before, &after)
        .unified_diff()
        .header("a/src/lib.rs", "b/src/lib.rs")
        .to_string();
    write(&diff, unified).unwrap();
    run()
        .args(["mutants", "--test-selection=coverage", "--in-diff"])
        .arg(&diff)
        .arg("-d")
        .arg(tmp.path())
        .args(COVERAGE_SCOPE_ARGS)
        .timeout(std::time::Duration::from_secs(600))
        .assert()
        .code(predicate::in_iter([0, 2, 3]));
    // Coverage was collected, so only the scoping keeps the map out.
    let report = coverage_scope_json(&tmp.path().join("mutants.out/schemata.json"));
    assert!(
        report["test_selection"]["collection"].is_object(),
        "{report:#}"
    );
    assert!(!tmp.path().join("mutants.out/coverage.json").exists());
}

#[test]
fn coverage_scope_map_gives_each_caught_fallback_mutant_its_first_failing_test_in_schemata_tree() {
    if !llvm_tools_available(
        "coverage_scope_map_gives_each_caught_fallback_mutant_its_first_failing_test_in_schemata_tree",
    ) {
        return;
    }
    let tmp = copy_of_testdata("schemata");
    let map = coverage_scope_json(&coverage_scope_base_map(tmp.path(), &[]));
    let out = tmp.path().join("mutants.out");
    let report = coverage_scope_json(&out.join("schemata.json"));
    let fallback: HashSet<&str> = report["fallback_mutants"]
        .as_array()
        .unwrap()
        .iter()
        .map(|m| m["name"].as_str().unwrap())
        .collect();
    let outcomes = coverage_scope_json(&out.join("outcomes.json"));
    let caught_fallback = outcomes["outcomes"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|o| o["summary"] == "CaughtMutant")
        .filter(|o| {
            o["scenario"]["Mutant"]["name"]
                .as_str()
                .is_some_and(|name| fallback.contains(name))
        })
        .collect_vec();
    assert!(!caught_fallback.is_empty(), "{report:#}");
    for outcome in caught_fallback {
        let name = outcome["scenario"]["Mutant"]["name"].as_str().unwrap();
        let mutant = map["mutants"]
            .as_array()
            .unwrap()
            .iter()
            .find(|m| {
                let start = &m["span"]["start"];
                format!(
                    "{}:{}:{}: {}",
                    m["file"].as_str().unwrap(),
                    start["line"],
                    start["column"],
                    m["description"].as_str().unwrap()
                ) == name
            })
            .unwrap_or_else(|| panic!("{name} in the map"));
        let selection = usize::try_from(mutant["selection"].as_u64().unwrap()).unwrap();
        let plan = coverage_scope_named(
            &mutant["plan"]["tests"],
            &coverage_scope_test_names(&map, selection),
        );
        assert_eq!(plan.len(), 1, "{mutant:#}");
        // The first failure libtest printed. The stop message is not used: a test process
        // can exit before the watch reads its log, and then there is none.
        let log = read_to_string(out.join(outcome["log_path"].as_str().unwrap())).unwrap();
        let first_failed = log
            .lines()
            .find_map(|line| line.strip_prefix("test ")?.strip_suffix(" ... FAILED"))
            .unwrap_or_else(|| panic!("{name}: no failed test in\n{log}"));
        assert_eq!(first_failed, plan[0], "{name}");
    }
}

#[test]
fn coverage_scope_map_adds_a_confirm_path_killer_to_the_plan_in_test_selection_coverage_killed_child_tree()
 {
    if !llvm_tools_available(
        "coverage_scope_map_adds_a_confirm_path_killer_to_the_plan_in_test_selection_coverage_killed_child_tree",
    ) {
        return;
    }
    let tmp = copy_of_testdata("test_selection_coverage_killed_child");
    let map = coverage_scope_json(&coverage_scope_base_map(tmp.path(), &[]));
    let triple = map["mutants"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|m| m["description"].as_str().unwrap().contains("triple"))
        .collect_vec();
    assert!(!triple.is_empty(), "{map:#}");
    for mutant in triple {
        // No profile shows `triple` running, since the killed server writes none. The
        // integration test caught each mutant when the full suite confirmed it.
        let selection = usize::try_from(mutant["selection"].as_u64().unwrap()).unwrap();
        let plan = coverage_scope_named(
            &mutant["plan"]["tests"],
            &coverage_scope_test_names(&map, selection),
        );
        assert_eq!(plan, ["server_prints_six_then_is_killed"], "{mutant:#}");
        // Coverage did not link the killer to the mutant, so the selection is incomplete.
        assert_eq!(map["selections"][selection]["complete"], false, "{map:#}");
    }
}

#[test]
fn coverage_scope_map_names_no_files_when_a_reached_file_does_not_parse_in_test_selection_coverage_tree()
 {
    if !llvm_tools_available(
        "coverage_scope_map_names_no_files_when_a_reached_file_does_not_parse_in_test_selection_coverage_tree",
    ) {
        return;
    }
    let tmp = copy_of_testdata("test_selection_coverage");
    // The mutation visitor skips a `cfg(test)` module and `rustc` never loads a module
    // whose `cfg` is false, so the run builds and tests. The map's tree ignores `cfg`, so
    // it reaches the file, which `syn` can't parse.
    let lib = tmp.path().join("src/lib.rs");
    let text = read_to_string(&lib).unwrap();
    write(
        &lib,
        format!("{text}\n#[cfg(test)]\n#[cfg(any())]\nmod broken;\n"),
    )
    .unwrap();
    write(tmp.path().join("src/broken.rs"), "fn {\n").unwrap();
    let map = coverage_scope_json(&coverage_scope_base_map(tmp.path(), &[]));
    // A reader then finds every changed line new since the map, and runs every mutant.
    assert_eq!(map["files"], json!({}), "{map:#}");
    let functions = map["selections"][0]["functions"].as_array().unwrap();
    assert_ne!(functions, &Vec::<serde_json::Value>::new(), "{map:#}");
    for function in functions {
        assert_eq!(function["path"], serde_json::Value::Null, "{function:#}");
    }
}

/// Apply `edits`, each `from` replaced once by `to`, to `file` of the copy `tree`, and
/// return the unified diff of the whole change to that file.
fn coverage_scope_edit(tree: &Path, file: &str, edits: &[(&str, &str)]) -> String {
    let path = tree.join(file);
    let before = read_to_string(&path).unwrap();
    let mut after = before.clone();
    for (from, to) in edits {
        assert_eq!(after.matches(from).count(), 1, "{from:?} once in {file}");
        after = after.replacen(from, to, 1);
    }
    write(&path, &after).unwrap();
    TextDiff::from_lines(&before, &after)
        .unified_diff()
        .header(&format!("a/{file}"), &format!("b/{file}"))
        .to_string()
}

/// Write `diffs` to one diff file beside the copy `tree`'s packages, and return its path.
fn coverage_scope_diff(tree: &Path, diffs: &[String]) -> std::path::PathBuf {
    let path = tree.join("branch.diff");
    write(&path, diffs.concat()).unwrap();
    path
}

/// `cargo mutants` on the copy `tree`, scoped by `diff` against `map`.
fn coverage_scope_run(tree: &Path, diff: &Path, map: &Path) -> assert_cmd::Command {
    let mut command = run();
    command
        .args(["mutants", "-d"])
        .arg(tree)
        .args(COVERAGE_SCOPE_ARGS)
        .arg("--in-diff")
        .arg(diff)
        .arg("--base-coverage")
        .arg(map)
        .timeout(std::time::Duration::from_secs(600));
    command
}

#[test]
fn coverage_scope_map_links_a_killer_that_ran_where_coverage_could_not_see_to_its_function_in_schemata_env_cleared_tree()
 {
    if !llvm_tools_available(
        "coverage_scope_map_links_a_killer_that_ran_where_coverage_could_not_see_to_its_function_in_schemata_env_cleared_tree",
    ) {
        return;
    }
    let tmp = copy_of_testdata("schemata_env_cleared");
    let map = coverage_scope_json(&coverage_scope_base_map(tmp.path(), &[]));
    // `greeting` runs only in a child whose environment the test clears, so no profile
    // shows the CLI test executing it. Its kill joins the test to `greeting`'s record, so
    // a body edit of `greeting` marks the test.
    let linked = map["selections"]
        .as_array()
        .unwrap()
        .iter()
        .enumerate()
        .flat_map(|(index, selection)| {
            let names = coverage_scope_test_names(&map, index);
            selection["functions"]
                .as_array()
                .unwrap()
                .iter()
                .filter(|f| f["path"] == "src/main.rs: greeting")
                .flat_map(|f| coverage_scope_named(&f["tests"], &names))
                .collect_vec()
        })
        .collect_vec();
    assert!(
        linked
            .iter()
            .any(|name| name.contains("greets_with_cleared_environment")),
        "{map:#}"
    );
}

#[test]
fn base_coverage_requires_in_diff() {
    let tmp = copy_of_testdata("small_well_tested");
    run()
        .args([
            "mutants",
            "--list",
            "--base-coverage",
            "coverage.json",
            "-d",
        ])
        .arg(tmp.path())
        .assert()
        .failure()
        .stderr(contains("--in-diff"));
}

#[test]
fn base_coverage_refuses_a_map_with_no_version_in_small_well_tested_tree() {
    let tmp = copy_of_testdata("small_well_tested");
    let map = tmp.path().join("coverage-base.json");
    write(&map, r#"{"cargo_mutants_version": "27.1.0"}"#).unwrap();
    let diff = tmp.path().join("branch.diff");
    write(&diff, "").unwrap();
    run()
        .args(["mutants", "--list", "-d"])
        .arg(tmp.path())
        .arg("--in-diff")
        .arg(&diff)
        .arg("--base-coverage")
        .arg(&map)
        .assert()
        .code(1)
        .stderr(contains("coverage map has no numeric version"));
}

#[test]
fn base_coverage_refuses_test_selection_all() {
    let tmp = copy_of_testdata("small_well_tested");
    run()
        .args([
            "mutants",
            "--list",
            "--test-selection=all",
            "--in-diff",
            "branch.diff",
        ])
        .args(["--base-coverage", "coverage.json", "-d"])
        .arg(tmp.path())
        .assert()
        .failure()
        .stderr(contains("--test-selection"));
}

#[test]
fn coverage_scope_list_runs_a_proc_macro_s_package_and_its_dependents_in_schemata_compile_time_dependency_tree()
 {
    if !llvm_tools_available(
        "coverage_scope_list_runs_a_proc_macro_s_package_and_its_dependents_in_schemata_compile_time_dependency_tree",
    ) {
        return;
    }
    let tmp = copy_of_testdata("schemata_compile_time_dependency");
    let map = coverage_scope_base_map(tmp.path(), &[]);
    // `macros` is a proc-macro package. `compile_time_packages` names only its
    // dependencies, so this is the case the scope's own set must add.
    let diff = coverage_scope_diff(
        tmp.path(),
        &[coverage_scope_edit(
            tmp.path(),
            "macros/src/lib.rs",
            &[("words::greeting())", "words::greeting().to_owned())")],
        )],
    );
    let output = coverage_scope_run(tmp.path(), &diff, &map)
        .args(["--list", "--json"])
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let listed: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    let listed = listed.as_array().unwrap();
    assert_ne!(*listed, [] as [serde_json::Value; 0]);
    // The proc-macro's body runs when its dependents build, so its package and every
    // package that depends on it run.
    let packaged = listed
        .iter()
        .filter(|m| m["selection_reason"]["kind"] == "package")
        .collect_vec();
    assert_ne!(packaged, [] as [&serde_json::Value; 0], "{listed:#?}");
    for mutant in packaged {
        let reason = &mutant["selection_reason"];
        assert_eq!(reason["package"], "macros", "{mutant:#}");
        assert_eq!(reason["cause"]["kind"], "compile_time", "{mutant:#}");
    }
    assert!(
        listed
            .iter()
            .all(|m| ["package", "in_diff"]
                .contains(&m["selection_reason"]["kind"].as_str().unwrap())),
        "{listed:#?}"
    );
}

#[test]
fn coverage_scope_list_selects_across_files_and_packages_in_coverage_scope_tree() {
    if !llvm_tools_available(
        "coverage_scope_list_selects_across_files_and_packages_in_coverage_scope_tree",
    ) {
        return;
    }
    let tmp = copy_of_testdata("coverage_scope");
    let map = coverage_scope_base_map(tmp.path(), &[]);
    // Both edits keep the behaviour, so the tests that executed each still pass.
    let diff = coverage_scope_diff(
        tmp.path(),
        &[
            coverage_scope_edit(
                tmp.path(),
                "app/src/pack.rs",
                &[("kind(n) + 10", "10 + kind(n)")],
            ),
            coverage_scope_edit(tmp.path(), "util/src/lib.rs", &[("n * 2", "2 * n")]),
        ],
    );
    let output = coverage_scope_run(tmp.path(), &diff, &map)
        .args(["--list", "--json"])
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let listed: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    let listed = listed.as_array().unwrap();
    // `kind` is in a file the diff doesn't touch. The changed `pack`'s test executed it.
    let kinds = listed
        .iter()
        .filter(|m| m["file"] == "app/src/kinds.rs")
        .collect_vec();
    assert!(!kinds.is_empty(), "{listed:#?}");
    for mutant in kinds {
        let reason = &mutant["selection_reason"];
        assert_eq!(reason["kind"], "test", "{mutant:#}");
        assert_eq!(reason["item"], "app/src/pack.rs: pack", "{mutant:#}");
    }
    // `total`'s test executed `rate`, which changed in another package.
    assert!(
        listed.iter().any(|m| m["file"] == "app/src/lib.rs"
            && m["name"].as_str().unwrap().contains("in total")
            && m["selection_reason"]["item"] == "util/src/lib.rs: rate"),
        "{listed:#?}"
    );
    // `add`'s only test executed neither change.
    assert!(
        listed
            .iter()
            .all(|m| !m["name"].as_str().unwrap().contains("in add")),
        "{listed:#?}"
    );
}

#[test]
fn coverage_scope_run_reports_a_survivor_when_a_test_drops_its_call_and_assertion_in_coverage_scope_tree()
 {
    if !llvm_tools_available(
        "coverage_scope_run_reports_a_survivor_when_a_test_drops_its_call_and_assertion_in_coverage_scope_tree",
    ) {
        return;
    }
    let tmp = copy_of_testdata("coverage_scope");
    let map = coverage_scope_base_map(tmp.path(), &[]);
    // At the head the test no longer executes `add`, so only coverage from the map
    // links them.
    let diff = coverage_scope_diff(
        tmp.path(),
        &[coverage_scope_edit(
            tmp.path(),
            "app/src/lib.rs",
            &[("assert_eq!(add(2, 3), 5);", "")],
        )],
    );
    coverage_scope_run(tmp.path(), &diff, &map).assert().code(2);
    let out = tmp.path().join("mutants.out");
    let missed = read_to_string(out.join("missed.txt")).unwrap();
    assert!(
        missed.lines().any(|line| line.contains(" in add")),
        "{missed}"
    );
    let report = coverage_scope_json(&out.join("schemata.json"));
    assert_eq!(report["scope"]["mode"], "scoped", "{report:#}");
    // No test executes `add` at the head, so no test process runs the schema's code and
    // every mutant falls back to the classic way. Each record holds its reason.
    let records = report["mutant_tests"]
        .as_array()
        .unwrap()
        .iter()
        .chain(report["fallback_mutants"].as_array().unwrap())
        .collect_vec();
    assert_ne!(records, [] as [&serde_json::Value; 0], "{report:#}");
    for record in records {
        assert!(record["selection_reason"]["kind"].is_string(), "{record:#}");
    }
}

#[test]
fn coverage_scope_run_records_why_a_mutant_run_the_classic_way_was_selected_in_coverage_scope_tree()
{
    if !llvm_tools_available(
        "coverage_scope_run_records_why_a_mutant_run_the_classic_way_was_selected_in_coverage_scope_tree",
    ) {
        return;
    }
    let tmp = copy_of_testdata("coverage_scope");
    let map = coverage_scope_base_map(tmp.path(), &[]);
    // `LIMIT`'s mutants, on line 7, each take their own build. Only `zz_limit`'s test
    // catches them, and it executed `under_limit`, which the diff changes.
    let diff = coverage_scope_diff(
        tmp.path(),
        &[coverage_scope_edit(
            tmp.path(),
            "app/src/lib.rs",
            &[("n < LIMIT", "LIMIT > n")],
        )],
    );
    coverage_scope_run(tmp.path(), &diff, &map).assert().code(0);
    let report = coverage_scope_report(tmp.path());
    // `under_limit`'s own mutants are on the changed line, and embedded.
    assert!(
        report["mutant_tests"]
            .as_array()
            .unwrap()
            .iter()
            .any(|t| t["selection_reason"]["kind"] == "in_diff"),
        "{report:#}"
    );
    let limits = report["fallback_mutants"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|m| m["name"].as_str().unwrap().starts_with("app/src/lib.rs:7:"))
        .collect_vec();
    assert_ne!(limits, [] as [&serde_json::Value; 0], "{report:#}");
    for mutant in limits {
        let reason = &mutant["selection_reason"];
        assert_eq!(reason["kind"], "test", "{mutant:#}");
        assert_eq!(reason["item"], "app/src/lib.rs: under_limit", "{mutant:#}");
        assert!(
            reason["test"]
                .as_str()
                .unwrap()
                .contains("nine_is_under_the_limit_and_ten_is_not"),
            "{mutant:#}"
        );
    }
}

#[test]
fn coverage_scope_run_takes_the_concurrent_baseline_verdict_from_the_map_in_coverage_scope_tree() {
    if !llvm_tools_available(
        "coverage_scope_run_takes_the_concurrent_baseline_verdict_from_the_map_in_coverage_scope_tree",
    ) {
        return;
    }
    let tmp = copy_of_testdata("coverage_scope");
    let map = coverage_scope_base_map(tmp.path(), &["-j2"]);
    let diff = coverage_scope_diff(
        tmp.path(),
        &[coverage_scope_edit(
            tmp.path(),
            "app/src/pack.rs",
            &[("kind(n) + 10", "10 + kind(n)")],
        )],
    );
    let mut base = coverage_scope_json(&map);
    let map_jobs = base["test_jobs"].clone();
    assert!(map_jobs.as_u64().unwrap() < 4, "{base:#}");
    // `-j4` asks for more workers than the verdict was measured at, so the map caps it.
    for (verdict, jobs) in [(false, json!(1)), (true, map_jobs.clone())] {
        base["concurrent_baseline_passed"] = json!(verdict);
        write(&map, base.to_string()).unwrap();
        coverage_scope_run(tmp.path(), &diff, &map)
            .arg("-j4")
            .assert()
            .code(0);
        let report = coverage_scope_report(tmp.path());
        assert_eq!(report["test_jobs"], jobs, "{report:#}");
        assert_eq!(report["jobs_probe"], json!([]), "{report:#}");
        assert_eq!(
            report["scope"]["front_half"]["concurrent_baseline"], "from_map",
            "{report:#}"
        );
    }
    // With no `-j`, the run takes the map's workers and probes nothing.
    coverage_scope_run(tmp.path(), &diff, &map).assert().code(0);
    let report = coverage_scope_report(tmp.path());
    assert_eq!(report["test_jobs"], map_jobs, "{report:#}");
    assert_eq!(report["jobs_probe"], json!([]), "{report:#}");
}

#[test]
fn coverage_scope_run_baselines_only_plan_tests_and_times_out_on_the_larger_baseline_in_coverage_scope_tree()
 {
    if !llvm_tools_available(
        "coverage_scope_run_baselines_only_plan_tests_and_times_out_on_the_larger_baseline_in_coverage_scope_tree",
    ) {
        return;
    }
    let tmp = copy_of_testdata("coverage_scope");
    let map = coverage_scope_base_map(tmp.path(), &[]);
    let mut base = coverage_scope_json(&map);
    let all_tests: usize = base["selections"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| s["tests"].as_array().unwrap().len())
        .sum();
    base["baseline_test_seconds"] = json!(100.0);
    write(&map, base.to_string()).unwrap();
    let diff = coverage_scope_diff(
        tmp.path(),
        &[coverage_scope_edit(
            tmp.path(),
            "app/src/pack.rs",
            &[("kind(n) + 10", "10 + kind(n)")],
        )],
    );
    coverage_scope_run(tmp.path(), &diff, &map)
        .arg("--timeout-multiplier=2")
        .assert()
        .code(0);
    let report = coverage_scope_report(tmp.path());
    let narrowed = report["scope"]["front_half"]["baseline_tests"]
        .as_u64()
        .unwrap();
    assert!(
        narrowed >= 1 && usize::try_from(narrowed).unwrap() < all_tests,
        "{narrowed} of {all_tests}"
    );
    // The multiplier is 2, so the map's 100 s baseline gives at least 200 s.
    assert!(
        report["test_timeout_seconds"].as_f64().unwrap() >= 200.0,
        "{report:#}"
    );
}

#[test]
fn coverage_scope_run_refuses_when_a_killer_outside_the_narrowed_baseline_fails_unmutated_in_coverage_scope_tree()
 {
    if !llvm_tools_available(
        "coverage_scope_run_refuses_when_a_killer_outside_the_narrowed_baseline_fails_unmutated_in_coverage_scope_tree",
    ) {
        return;
    }
    let tmp = copy_of_testdata("coverage_scope");
    let map = coverage_scope_base_map(tmp.path(), &[]);
    // `LIMIT`'s mutants are on the changed line, so they have no plan and run the whole
    // suite. `breaks_when_asked` is in no plan, so only the lazy baseline can find it
    // failing with no mutant active.
    let diff = coverage_scope_diff(
        tmp.path(),
        &[coverage_scope_edit(
            tmp.path(),
            "app/src/lib.rs",
            &[("= 5 + 5;", "= 6 + 4;")],
        )],
    );
    coverage_scope_run(tmp.path(), &diff, &map)
        .env("COVERAGE_SCOPE_BREAK", "1")
        .assert()
        .code(4)
        .stderr(contains("breaks_when_asked"));
    coverage_scope_run(tmp.path(), &diff, &map).assert().code(0);
}

#[test]
fn coverage_scope_run_proves_each_killer_s_command_once_in_coverage_scope_tree() {
    if !llvm_tools_available(
        "coverage_scope_run_proves_each_killer_s_command_once_in_coverage_scope_tree",
    ) {
        return;
    }
    let tmp = copy_of_testdata("coverage_scope");
    let map = coverage_scope_base_map(tmp.path(), &[]);
    // `add`'s mutants are on the changed line and embedded. No plan at the map names a
    // test, so the narrowed baseline runs none, and every kill rests on an unproven
    // command.
    let diff = coverage_scope_diff(
        tmp.path(),
        &[coverage_scope_edit(
            tmp.path(),
            "app/src/lib.rs",
            &[("a + b", "b + a")],
        )],
    );
    coverage_scope_run(tmp.path(), &diff, &map).assert().code(0);
    let report = coverage_scope_report(tmp.path());
    assert_eq!(report["test_exec"], "direct", "{report:#}");
    assert_eq!(
        report["scope"]["front_half"]["baseline_tests"], 0,
        "{report:#}"
    );
    let caught = report["mutant_tests"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|t| t["summary"] == "CaughtMutant")
        .count();
    assert!(caught > 1, "{report:#}");
    // Every kill is by `add_small_numbers`, in one command, proven once.
    assert_eq!(
        report["scope"]["front_half"]["lazy_baselines"], 1,
        "{report:#}"
    );
}

#[test]
fn coverage_scope_run_retests_missed_mutants_classically_when_an_env_cleared_executable_appears_in_schemata_env_cleared_tree()
 {
    if !llvm_tools_available(
        "coverage_scope_run_retests_missed_mutants_classically_when_an_env_cleared_executable_appears_in_schemata_env_cleared_tree",
    ) {
        return;
    }
    let tmp = copy_of_testdata("schemata_env_cleared");
    let map = coverage_scope_base_map(tmp.path(), &[]);
    let mut base = coverage_scope_json(&map);
    let executables = base["env_cleared_executables"].as_array().unwrap();
    assert!(!executables.is_empty(), "{base:#}");
    assert!(
        executables
            .iter()
            .all(|exe| Path::new(exe.as_str().unwrap()).is_relative()),
        "{base:#}"
    );
    // A map that doesn't know the executable, so it first appears among the mutants. Its
    // functions in `main.rs` name no test either, as when coverage could not link the
    // killer, so the narrowed baseline runs no test and the sandbox check is skipped.
    base["env_cleared_executables"] = json!([]);
    for function in base["selections"][0]["functions"].as_array_mut().unwrap() {
        if function["path"]
            .as_str()
            .is_some_and(|path| path.starts_with("src/main.rs"))
        {
            function["tests"] = json!([]);
        }
    }
    write(&map, base.to_string()).unwrap();
    let diff = coverage_scope_diff(
        tmp.path(),
        &[coverage_scope_edit(
            tmp.path(),
            "src/main.rs",
            &[(
                "format!(\"Hello, {name}!\")",
                "format!(\"Hello, {}!\", name)",
            )],
        )],
    );
    coverage_scope_run(tmp.path(), &diff, &map).assert().code(0);
    let report = coverage_scope_report(tmp.path());
    assert!(
        report["fallback_mutants"]
            .as_array()
            .unwrap()
            .iter()
            .any(|m| m["reason"] == "environment_cleared_during_mutants"),
        "{report:#}"
    );
}

#[test]
fn coverage_scope_run_collects_coverage_only_for_changed_new_and_marked_tests_in_coverage_scope_tree()
 {
    if !llvm_tools_available(
        "coverage_scope_run_collects_coverage_only_for_changed_new_and_marked_tests_in_coverage_scope_tree",
    ) {
        return;
    }
    let tmp = copy_of_testdata("coverage_scope");
    let map = coverage_scope_base_map(tmp.path(), &[]);
    let diff = coverage_scope_diff(
        tmp.path(),
        &[coverage_scope_edit(
            tmp.path(),
            "app/src/lib.rs",
            // No line endings in the search strings: Windows CI checks testdata out with CRLF.
            &[
                ("a + b", "b + a"),
                (
                    "use super::*;",
                    "use super::*;\n\n    #[test]\n    fn add_large_numbers() {\n        assert_eq!(add(200, 300), 500);\n    }",
                ),
            ],
        )],
    );
    coverage_scope_run(tmp.path(), &diff, &map).assert().code(0);
    let report = coverage_scope_report(tmp.path());
    // `add_small_numbers` executed the changed `add`, and `add_large_numbers` is new.
    assert_eq!(
        report["test_selection"]["collection"]["tests"], 2,
        "{report:#}"
    );
    let add_mutants = report["mutant_tests"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|t| t["name"].as_str().unwrap().contains("add"))
        .collect_vec();
    assert!(!add_mutants.is_empty(), "{report:#}");
    for test in add_mutants {
        // On the changed line, so no plan at the map: the two collected tests run it.
        assert_eq!(test["selection"]["selected_tests"], 2, "{test:#}");
    }
}

#[test]
fn test_selection_coverage_outcomes_match_classic_in_test_selection_coverage_tree() {
    if !llvm_tools_available(
        "test_selection_coverage_outcomes_match_classic_in_test_selection_coverage_tree",
    ) {
        return;
    }
    // Confirming every mutant reported missed, including those no test executes,
    // checks that none of them is actually caught by some test.
    let report = assert_schemata_outcomes_match_classic_with(
        "test_selection_coverage",
        &[],
        &["--test-selection=coverage"],
        &[("CARGO_MUTANTS_COVERAGE_CONFIRM", "all")],
    );
    let selection = &report["test_selection"];
    assert_eq!(selection["confirm"], "all");
    // Three unit tests, one integration test, and the shout binary's unit test
    // binary, which lists no tests and so is run as a whole.
    assert_eq!(selection["collection"]["tests"], 5);
    assert_eq!(selection["verdict_changes"], 0);
    assert_eq!(selection["full_suite_reasons"], serde_json::json!({}));
    let by_plan = mutants_by_plan(&report);
    assert_eq!(by_plan.keys().collect_vec(), ["selected", "uncovered"]);
    assert!(
        by_plan["uncovered"]
            .iter()
            .all(|name| name.contains(" in untested") || name.contains("replace untested")),
        "{by_plan:#?}"
    );
    // The shout binary's code only runs in a child process of an integration test.
    assert!(
        by_plan["selected"]
            .iter()
            .any(|name| name.starts_with("src/bin/shout.rs")),
        "{by_plan:#?}"
    );
    // Of the two tests that execute `add`, only the fast one runs to catch it.
    for test in report["mutant_tests"].as_array().unwrap() {
        if test["name"].as_str().unwrap().contains("in add") {
            assert_eq!(test["selection"]["selected_tests"], 2);
            assert_eq!(test["selection"]["tests_run"], 1);
            assert_eq!(test["summary"], "CaughtMutant");
        }
    }
}

#[test]
fn test_selection_auto_records_its_choice_and_matches_classic_in_test_selection_coverage_tree() {
    if !llvm_tools_available(
        "test_selection_auto_records_its_choice_and_matches_classic_in_test_selection_coverage_tree",
    ) {
        return;
    }
    let report = assert_schemata_outcomes_match_classic_with(
        "test_selection_coverage",
        &[],
        &["--test-selection=auto"],
        &[],
    );
    // On a tree this small both choices take about a second, so which one is made
    // depends on timing; either way it's recorded with the measurements behind it.
    let decision = &report["coverage_decision"];
    let mutant_tests = report["mutant_tests"].as_array().unwrap();
    assert_eq!(decision["mutants"], mutant_tests.len(), "{decision:#}");
    // Three unit tests and one integration test pass in the baseline.
    assert_eq!(decision["tests"], 4, "{decision:#}");
    for field in ["mutant_seconds", "rebuild_seconds", "suite_seconds"] {
        assert!(decision[field].as_f64().unwrap() > 0.0, "{decision:#}");
    }
    let collect = decision["collect"].as_bool().unwrap();
    assert_eq!(
        collect,
        decision["saved_seconds"].as_f64() > decision["collect_seconds"].as_f64(),
        "{decision:#}"
    );
    assert_eq!(
        report["test_selection"]["collection"]["tests"]
            .as_u64()
            .is_some(),
        collect,
        "coverage is collected if and only if that was chosen"
    );
    assert!(
        mutant_tests
            .iter()
            .all(|test| test["selection"].is_null() != collect),
        "tests are selected for every mutant if and only if coverage was collected"
    );
}

#[test]
fn test_selection_coverage_outcomes_match_classic_in_schemata_tree() {
    if !llvm_tools_available("test_selection_coverage_outcomes_match_classic_in_schemata_tree") {
        return;
    }
    let report = assert_schemata_outcomes_match_classic_with(
        "schemata",
        &["--minimum-test-timeout=5"],
        &["--test-selection=coverage"],
        &[],
    );
    let selection = &report["test_selection"];
    assert_eq!(selection["confirm"], "reached");
    assert_eq!(selection["verdict_changes"], 0);
    // `scale` is only tested by a doctest, which isn't instrumented, so it's never
    // reported missed without running the tests.
    assert_eq!(selection["full_suite_reasons"]["doctests"], 4);
    assert!(!mutants_by_plan(&report).contains_key("uncovered"));
}

#[test]
fn test_selection_coverage_instrumented_code_runs_only_while_collecting_coverage() {
    if !llvm_tools_available(
        "test_selection_coverage_instrumented_code_runs_only_while_collecting_coverage",
    ) {
        return;
    }
    // The instrumented build is in a copy of the tree seeded from the schema's build
    // directory, from which fallback build directories are also seeded. Coverage
    // collection gives every process it runs its own LLVM_PROFILE_FILE; any other
    // instrumented process would write its profile to the one inherited from here.
    let tmp = copy_of_testdata("test_selection_coverage");
    let out = tempdir().unwrap();
    let leaked = tempdir().unwrap();
    run()
        .env(
            "LLVM_PROFILE_FILE",
            leaked.path().join("%p.profraw").to_str().unwrap(),
        )
        .args([
            "mutants",
            "--no-times",
            "--schemata",
            "--test-selection=coverage",
            "-j",
            "2",
            "-d",
        ])
        .arg(tmp.path())
        .arg("-o")
        .arg(out.path())
        .timeout(std::time::Duration::from_secs(600))
        .assert()
        .code(2); // Some mutants are missed.
    let report: serde_json::Value = read_to_string(out.path().join("mutants.out/schemata.json"))
        .unwrap()
        .parse()
        .unwrap();
    assert!(
        report["test_selection"]["collection"]["tests"].as_u64() > Some(0),
        "coverage was collected"
    );
    assert!(
        report["fallback"].as_u64() >= Some(2),
        "fallback mutants were built in seeded build directories"
    );
    let profiles = std::fs::read_dir(leaked.path())
        .unwrap()
        .map(|entry| entry.unwrap().file_name())
        .collect_vec();
    assert!(
        profiles.is_empty(),
        "instrumented code ran after coverage collection: {profiles:?}"
    );
}

/// Without llvm-tools for the tree's toolchain, the default coverage-based selection
/// falls back to running all the tests, and says so once.
///
/// The toolchain is made to look as if it lacks llvm-tools by a `RUSTC` wrapper that
/// reports an empty sysroot when asked for only that, as cargo-mutants does to find
/// the tools, and otherwise runs rustc.
#[test]
#[cfg(unix)]
fn test_selection_coverage_default_without_llvm_tools_runs_all_tests_saying_so_once() {
    use std::os::unix::fs::PermissionsExt;
    let tmp = copy_of_testdata("small_well_tested");
    let out = tempdir().unwrap();
    let empty_sysroot = tempdir().unwrap();
    let rustc = out.path().join("rustc-without-llvm-tools");
    write(
        &rustc,
        format!(
            "#!/bin/sh\n\
            if [ $# -eq 2 ] && [ \"$1\" = --print ] && [ \"$2\" = sysroot ]; then\n\
            echo '{}'; exit 0\n\
            fi\n\
            exec rustc \"$@\"\n",
            empty_sysroot.path().display()
        ),
    )
    .unwrap();
    fs::set_permissions(&rustc, fs::Permissions::from_mode(0o755)).unwrap();
    run()
        .env("RUSTC", &rustc)
        .env_remove("LLVM_PROFDATA")
        .env_remove("LLVM_COV")
        .args(["mutants", "--no-times", "-j1", "-d"])
        .arg(tmp.path())
        .arg("-o")
        .arg(out.path())
        .timeout(OUTER_TIMEOUT)
        .assert()
        .success()
        .stderr(
            " INFO Running all tests for each mutant: coverage-based test selection needs \
            llvm-tools for this tree's toolchain (rustup component add llvm-tools)\n",
        );
    let report: serde_json::Value = read_to_string(out.path().join("mutants.out/schemata.json"))
        .unwrap()
        .parse()
        .unwrap();
    assert!(report["test_selection"].is_null(), "{report:#}");
    assert_eq!(report["mutant_tests"].as_array().unwrap().len(), 4);
}

#[test]
fn test_selection_coverage_without_schemata_is_an_error() {
    let tmp = copy_of_testdata("factorial");
    run()
        .args([
            "mutants",
            "--no-schemata",
            "--test-selection=coverage",
            "-d",
        ])
        .arg(tmp.path())
        .assert()
        .code(1)
        .stderr(contains("--test-selection=coverage requires --schemata"));
}

// Coverage-based selection only reports missed what all the tests miss =================

#[test]
fn test_selection_coverage_outcomes_match_classic_in_test_selection_coverage_killed_child_tree() {
    if !llvm_tools_available(
        "test_selection_coverage_outcomes_match_classic_in_test_selection_coverage_killed_child_tree",
    ) {
        return;
    }
    let report = assert_schemata_outcomes_match_classic_with(
        "test_selection_coverage_killed_child",
        &[],
        &["--test-selection=coverage"],
        &[],
    );
    // The killed server writes no coverage, so no test seems to execute `triple`.
    let by_plan = mutants_by_plan(&report);
    assert_eq!(
        by_plan["uncovered"]
            .iter()
            .filter(|name| name.contains("triple"))
            .count(),
        4,
        "{by_plan:#?}"
    );
    // But the schema recorded that `triple` ran in the baseline, so all the tests run
    // for its mutants; `untested` never ran, so all the tests would miss its mutants.
    for test in report["mutant_tests"].as_array().unwrap() {
        let name = test["name"].as_str().unwrap();
        let selection = &test["selection"];
        if name.contains("triple") || name.contains("untested") {
            let ran = name.contains("triple");
            assert_eq!(selection["plan"], "uncovered", "{name}");
            assert_eq!(selection["ran_in_baseline"], ran, "{name}");
            assert_eq!(selection["confirmed"], ran, "{name}");
        }
    }
    assert_eq!(report["test_selection"]["confirm"], "reached");
    assert_eq!(report["test_selection"]["confirmations"], 4);
}

#[test]
fn test_selection_coverage_outcomes_match_classic_in_test_selection_coverage_timeout_tree() {
    if !llvm_tools_available(
        "test_selection_coverage_outcomes_match_classic_in_test_selection_coverage_timeout_tree",
    ) {
        return;
    }
    let report = assert_schemata_outcomes_match_classic_with(
        "test_selection_coverage_timeout",
        &["--timeout=5"],
        &["--test-selection=coverage"],
        &[],
    );
    let step_0 = report["mutant_tests"]
        .as_array()
        .unwrap()
        .iter()
        .find(|t| t["name"] == "src/lib.rs:4:5: replace step -> u32 with 0")
        .expect("mutant tested with the schema");
    // The fastest selected test hangs alone; then the slower one, which the full suite
    // runs at the same time, runs and fails.
    assert_eq!(step_0["summary"], "CaughtMutant");
    assert_eq!(step_0["selection"]["selected_tests"], 2);
    assert_eq!(step_0["selection"]["tests_run"], 2);
}

#[test]
fn shuffle_makes_schemata_test_nested_mod_mutants_in_random_order() {
    let tmp = copy_of_testdata("nested_mod");
    let listed = run()
        .args(["mutants", "--list", "-d"])
        .arg(tmp.path())
        .assert()
        .success()
        .get_output()
        .stdout
        .clone();
    let listed = String::from_utf8(listed)
        .unwrap()
        .lines()
        .map(str::to_owned)
        .collect_vec();
    let out = tempdir().unwrap();
    run()
        .args([
            "mutants",
            "--no-times",
            "--schemata",
            "--test-selection=all",
            "--shuffle",
            "-j1",
            "-d",
        ])
        .arg(tmp.path())
        .arg("-o")
        .arg(out.path())
        .timeout(OUTER_TIMEOUT)
        .output()
        .unwrap();
    let outcomes: serde_json::Value = read_to_string(out.path().join("mutants.out/outcomes.json"))
        .unwrap()
        .parse()
        .unwrap();
    let tested = outcomes["outcomes"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|outcome| outcome["scenario"]["Mutant"]["name"].as_str())
        .map(str::to_owned)
        .collect_vec();
    // With 19 mutants, a shuffle keeps their order once in 19! runs.
    assert_eq!(listed.len(), 19);
    assert_eq!(
        tested.iter().sorted().collect_vec(),
        listed.iter().sorted().collect_vec()
    );
    assert_ne!(tested, listed);
}

#[test]
fn schemata_records_no_unviable_mutants_when_struct_with_no_default_tree_fails_its_tests() {
    // Its mutant that returns `Default::default()` is proven unviable by the schema's
    // compile errors, but like the classic way, nothing is recorded for any mutant
    // if the tests fail in the unmutated tree: whether other mutants are embedded in
    // the schema, or none are.
    for embedded in ["pub fn two() -> u32 {\n    2\n}\n", ""] {
        let tmp = copy_of_testdata("struct_with_no_default");
        let lib = tmp.path().join("src/lib.rs");
        let mut code = read_to_string(&lib).unwrap();
        code.push_str("\n#[test]\nfn fails_unmutated() {\n    panic!(\"fails\");\n}\n");
        code.push_str(embedded);
        write(&lib, code).unwrap();
        let out = tempdir().unwrap();
        run()
            .args(["mutants", "--no-times", "--schemata", "-d"])
            .arg(tmp.path())
            .arg("-o")
            .arg(out.path())
            .timeout(OUTER_TIMEOUT)
            .assert()
            .code(4);
        let mutants_out = out.path().join("mutants.out");
        let report: serde_json::Value = read_to_string(mutants_out.join("schemata.json"))
            .unwrap()
            .parse()
            .unwrap();
        assert_eq!(report["proven_unviable"], 1, "{report:#}");
        assert_eq!(
            mutant_summaries(&mutants_out),
            std::collections::BTreeMap::new(),
            "{embedded:?}"
        );
    }
}

/// A test runner that runs each test binary as a sandbox might, without the mutant
/// id in its environment and unable to write to the schema's marker directory,
/// which is in `$TMPDIR`.
#[cfg(unix)]
const SANDBOX_RUNNER: &str = "#!/bin/sh\n\
    chmod a-w \"$TMPDIR\"/cargo-mutants-schemata-markers-* 2>/dev/null\n\
    unset CARGO_MUTANTS_SCHEMATA_ID\n\
    exec \"$@\"\n";

#[test]
#[cfg(unix)]
fn schemata_outcomes_match_classic_in_small_well_tested_tree_when_test_runner_hides_mutant_id_and_markers()
 {
    use std::os::unix::fs::PermissionsExt;
    let dir = tempdir().unwrap();
    let runner = dir.path().join("sandbox-runner");
    write(&runner, SANDBOX_RUNNER).unwrap();
    fs::set_permissions(&runner, fs::Permissions::from_mode(0o755)).unwrap();
    let version = std::process::Command::new("rustc")
        .arg("-vV")
        .current_dir("testdata")
        .output()
        .unwrap()
        .stdout;
    let host = String::from_utf8(version)
        .unwrap()
        .lines()
        .find_map(|line| line.strip_prefix("host: ").map(str::to_owned))
        .unwrap();
    let runner_var = format!(
        "CARGO_TARGET_{}_RUNNER",
        host.to_uppercase().replace(['-', '.'], "_")
    );
    // The marker directory is made in $TMPDIR, so this run gets its own.
    let tmpdir = dir.path().join("tmp");
    fs::create_dir(&tmpdir).unwrap();
    let report = assert_schemata_outcomes_match_classic(
        "small_well_tested",
        &[],
        &[
            (runner_var.as_str(), runner.to_str().unwrap()),
            ("TMPDIR", tmpdir.to_str().unwrap()),
        ],
    );
    // No test process recorded that it saw the mutant id, so every mutant is tested
    // the classic way.
    assert_eq!(
        report["mutant_tests"].as_array().unwrap().as_slice(),
        [] as [serde_json::Value; 0]
    );
    assert_eq!(
        report["fallback_by_reason"],
        serde_json::json!({"markers_not_recorded": report["mutants"]})
    );
}

#[test]
fn test_selection_coverage_outcomes_match_classic_in_test_selection_coverage_fails_alone_tree() {
    if !llvm_tools_available(
        "test_selection_coverage_outcomes_match_classic_in_test_selection_coverage_fails_alone_tree",
    ) {
        return;
    }
    let report = assert_schemata_outcomes_match_classic_with(
        "test_selection_coverage_fails_alone",
        &[],
        &["--test-selection=coverage"],
        &[],
    );
    let selection = &report["test_selection"];
    assert_eq!(
        selection["collection"]["isolated_results"],
        serde_json::json!({"passed": 1, "failed": 1})
    );
    // The test that fails alone stops before it executes `quadruple`, so its profile
    // can't show that `quadruple` is unexecuted: all the tests run for its mutants.
    assert_eq!(
        selection["full_suite_reasons"],
        serde_json::json!({"incomplete_profiles": 4})
    );
    assert!(!mutants_by_plan(&report).contains_key("uncovered"));
}

// Stopping tests at the first failure ================================================

/// Run cargo-mutants on a copy of the `fail_fast` tree, testing only the mutant that
/// makes the fast test fail and the slow test sleep, and return its log.
fn fail_fast_mutant_log(args: &[&str], env: &[(&str, &str)]) -> String {
    let tmp = copy_of_testdata("fail_fast");
    let out = tempdir().unwrap();
    run()
        .envs(env.iter().copied())
        .args(["mutants", "--no-times", "--no-shuffle", "-d"])
        .arg(tmp.path())
        .arg("-o")
        .arg(out.path())
        .args(["--re", "is_answer -> bool with false"])
        .args(args)
        .timeout(std::time::Duration::from_secs(300))
        .assert()
        .success();
    let mutants_out = out.path().join("mutants.out");
    assert_eq!(
        mutant_summaries(&mutants_out).into_values().collect_vec(),
        ["CaughtMutant"]
    );
    let outcomes: serde_json::Value = read_to_string(mutants_out.join("outcomes.json"))
        .unwrap()
        .parse()
        .unwrap();
    let log_path = outcomes["outcomes"]
        .as_array()
        .unwrap()
        .iter()
        .find(|outcome| outcome["scenario"] != "Baseline")
        .expect("mutant outcome")["log_path"]
        .as_str()
        .unwrap()
        .to_owned();
    let log = read_to_string(mutants_out.join(log_path))
        .unwrap()
        .replace('\r', "");
    println!("mutant log:\n{log}");
    log
}

/// The log shows the first failure stopped the tests before the slow test finished,
/// and gives a command that reruns just that mutant without stopping its tests.
fn assert_fail_fast_log_stopped_at_first_failure(log: &str) {
    assert!(log.contains("test test::fast_test_fails_when_mutated ... FAILED"));
    assert!(!log.contains("test test::slow_test_passes_when_mutated ... ok"));
    let stopped = log
        .lines()
        .find(|line| line.starts_with("*** stopped tests: "))
        .expect("stopped tests line");
    let command = stopped
        .strip_prefix(
            "*** stopped tests: test::fast_test_fails_when_mutated failed; \
            rerun this mutant with complete output: ",
        )
        .unwrap_or_else(|| panic!("unexpected stopped tests line: {stopped}"));
    // The fail_fast tree's mutant names need no shell escaping beyond the quotes.
    let (name_re, rest) = command
        .strip_prefix("cargo mutants --re '")
        .and_then(|re| re.split_once("' "))
        .unwrap_or_else(|| panic!("command starts with a quoted --re: {command}"));
    assert!(
        rest.starts_with("--stop-tests-on-failure=false -o "),
        "{command}"
    );
    assert!(
        rest.contains(" --dir="),
        "the run was given -d, so the rerun is too: {command}"
    );
    let tmp = copy_of_testdata("fail_fast");
    let listed = run()
        .args(["mutants", "--list", "--re", name_re, "-d"])
        .arg(tmp.path())
        .assert()
        .success()
        .get_output()
        .stdout
        .clone();
    assert_eq!(
        String::from_utf8(listed).unwrap(),
        "src/lib.rs:9:5: replace is_answer -> bool with false\n"
    );
}

#[test]
fn stop_tests_on_failure_stops_cargo_test_of_fail_fast_before_slow_test_passes() {
    let log = fail_fast_mutant_log(&["--no-schemata"], &[]);
    if cfg!(windows) {
        // Killing cargo on Windows would leave the test binary running, so tests aren't stopped.
        assert!(log.contains("test test::slow_test_passes_when_mutated ... ok"));
    } else {
        assert_fail_fast_log_stopped_at_first_failure(&log);
    }
}

#[test]
fn stop_tests_on_failure_stops_schemata_replay_of_fail_fast_before_slow_test_passes() {
    // Coverage-based selection would run the fast test alone, which exits by itself.
    let log = fail_fast_mutant_log(&["--schemata", "--test-selection=all"], &[]);
    assert_fail_fast_log_stopped_at_first_failure(&log);
}

#[test]
fn stop_tests_on_failure_false_lets_fail_fast_slow_test_finish() {
    let log = fail_fast_mutant_log(
        &["--stop-tests-on-failure=false", "--test-selection=all"],
        &[],
    );
    assert!(log.contains("test test::slow_test_passes_when_mutated ... ok"));
    assert!(log.contains("---- test::fast_test_fails_when_mutated stdout ----"));
    assert!(!log.contains("*** stopped tests"));
}

#[test]
#[cfg(unix)] // Killing cargo on Windows would leave the test binary running, so tests aren't stopped.
fn stop_tests_on_failure_stops_schemata_cargo_test_of_fail_fast_before_slow_test_passes() {
    let log = fail_fast_mutant_log(&["--schemata"], &[("CARGO_MUTANTS_SCHEMATA_EXEC", "cargo")]);
    assert_fail_fast_log_stopped_at_first_failure(&log);
}

// Rerunning a stopped mutant, validating options, and build dirs =======================

/// The command that the log of a stopped mutant gives to rerun it, which the test can
/// run with a POSIX shell once `cargo mutants` is replaced by the binary under test.
#[cfg(unix)]
fn rerun_command_in_log(log: &str) -> String {
    let (_, command) = log
        .lines()
        .find_map(|line| line.split_once("rerun this mutant with complete output: "))
        .expect("rerun command in log");
    let rest = command
        .strip_prefix("cargo mutants ")
        .unwrap_or_else(|| panic!("command runs cargo mutants: {command}"));
    format!(
        "'{}' mutants {rest}",
        integration_util::main_binary().display()
    )
}

/// The rerun command in a stopped mutant's log repeats the run's options, including
/// cargo and test arguments, tests only that mutant with its tests not stopped, and
/// writes its output without rotating the run's `mutants.out`.
#[test]
#[cfg(unix)] // Killing cargo on Windows would leave the test binary running, so tests aren't stopped.
fn stop_tests_on_failure_rerun_command_repeats_options_and_keeps_the_run_output() {
    let tmp = copy_of_testdata("fail_fast");
    let out = tempdir().unwrap();
    let options = [
        "--no-schemata",
        "--cargo-test-arg=--lib",
        "--timeout=300",
        "--",
        "--",
        "--test-threads=1",
    ];
    run()
        .args(["mutants", "--no-times", "-j2", "-d"])
        .arg(tmp.path())
        .arg("-o")
        .arg(out.path())
        .args(["--re", "is_answer -> bool with false"])
        .args(options)
        .timeout(OUTER_TIMEOUT)
        .assert()
        .success();
    let mutants_out = out.path().join("mutants.out");
    let run_outcomes = read_to_string(mutants_out.join("outcomes.json")).unwrap();
    let (_, log_path) = outcome_log_paths(&mutants_out)
        .into_iter()
        .find(|(name, _)| name != "baseline")
        .expect("mutant log");
    let log = read_to_string(mutants_out.join(log_path)).unwrap();
    assert!(log.contains("*** stopped tests: "), "{log}");

    let command = rerun_command_in_log(&log);
    println!("rerun: {command}");
    let mut shell = assert_cmd::Command::new("sh");
    for (name, _) in env::vars().filter(|(name, _)| name.starts_with("CARGO_MUTANTS_")) {
        shell.env_remove(name);
    }
    shell
        .args(["-c", &command])
        .timeout(OUTER_TIMEOUT)
        .assert()
        .success();

    assert_eq!(
        read_to_string(mutants_out.join("outcomes.json")).unwrap(),
        run_outcomes
    );
    assert!(!out.path().join("mutants.out.old").exists());
    let rerun_out = mutants_out.join("rerun/mutants.out");
    assert_eq!(
        mutant_summaries(&rerun_out).into_values().collect_vec(),
        ["CaughtMutant"]
    );
    let (_, rerun_log_path) = outcome_log_paths(&rerun_out)
        .into_iter()
        .find(|(name, _)| name != "baseline")
        .expect("rerun mutant log");
    let rerun_log = read_to_string(rerun_out.join(rerun_log_path)).unwrap();
    assert!(!rerun_log.contains("*** stopped tests"), "{rerun_log}");
    assert!(rerun_log.contains("test test::slow_test_passes_when_mutated ... ok"));
    let cargo_test = rerun_log
        .lines()
        .find(|line| {
            line.starts_with("*** ") && line.contains(" test ") && !line.contains("--no-run")
        })
        .expect("cargo test command");
    assert!(
        cargo_test.ends_with(" --lib -- --test-threads=1"),
        "{cargo_test}"
    );
}

/// The name and log path of each outcome in `mutants_out/outcomes.json`, with the
/// baseline named `baseline`.
#[cfg(unix)]
fn outcome_log_paths(mutants_out: &Path) -> Vec<(String, String)> {
    let outcomes: serde_json::Value = read_to_string(mutants_out.join("outcomes.json"))
        .unwrap()
        .parse()
        .unwrap();
    outcomes["outcomes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|outcome| {
            let name = outcome["scenario"]["Mutant"]["name"]
                .as_str()
                .unwrap_or("baseline");
            (
                name.to_owned(),
                outcome["log_path"].as_str().unwrap().to_owned(),
            )
        })
        .collect()
}

/// Run cargo-mutants on a copy of `factorial` that has a `mutants.out` from an earlier
/// run, with `args` that it rejects, and check that the earlier `mutants.out` is left
/// where it was, as it was.
fn assert_rejected_args_leave_mutants_out_untouched(
    args: &[&str],
    env: &[(&str, &Path)],
    error: &str,
) {
    let tmp = copy_of_testdata("factorial");
    let earlier = tmp.path().join("mutants.out");
    create_dir(&earlier).unwrap();
    write(earlier.join("outcomes.json"), "earlier").unwrap();
    run()
        .envs(env.iter().copied())
        .args(["mutants", "-d"])
        .arg(tmp.path())
        .args(args)
        .timeout(OUTER_TIMEOUT)
        .assert()
        .code(1)
        .stderr(contains(error));
    assert_eq!(
        read_to_string(earlier.join("outcomes.json")).unwrap(),
        "earlier"
    );
    assert!(!tmp.path().join("mutants.out.old").exists());
}

#[test]
fn schemata_with_in_place_is_rejected_before_rotating_mutants_out() {
    assert_rejected_args_leave_mutants_out_untouched(
        &["--schemata", "--in-place"],
        &[],
        "--schemata can't be used with --in-place",
    );
}

#[test]
fn test_selection_coverage_with_no_schemata_is_rejected_before_rotating_mutants_out() {
    assert_rejected_args_leave_mutants_out_untouched(
        &["--no-schemata", "--test-selection=coverage"],
        &[],
        "--test-selection=coverage requires --schemata",
    );
}

/// The toolchain is made to look as if it lacks llvm-tools as in
/// `test_selection_coverage_default_without_llvm_tools_runs_all_tests_saying_so_once`.
#[test]
#[cfg(unix)]
fn test_selection_coverage_without_llvm_tools_is_rejected_before_rotating_mutants_out() {
    use std::os::unix::fs::PermissionsExt;
    let bin = tempdir().unwrap();
    let rustc = bin.path().join("rustc-without-llvm-tools");
    write(
        &rustc,
        format!(
            "#!/bin/sh\n\
            if [ $# -eq 2 ] && [ \"$1\" = --print ] && [ \"$2\" = sysroot ]; then\n\
            echo '{}'; exit 0\n\
            fi\n\
            exec rustc \"$@\"\n",
            bin.path().display()
        ),
    )
    .unwrap();
    fs::set_permissions(&rustc, fs::Permissions::from_mode(0o755)).unwrap();
    assert_rejected_args_leave_mutants_out_untouched(
        &["--test-selection=coverage"],
        &[("RUSTC", &rustc)],
        "--test-selection=coverage needs llvm-profdata and llvm-cov",
    );
}

/// With `CARGO_TARGET_DIR` set in the environment, as a user might set it to share one
/// target dir between projects, each build dir still builds into its own `target/`, so
/// that concurrent jobs don't use each other's mutated build products.
#[test]
fn cargo_target_dir_from_environment_is_not_shared_by_build_dirs() {
    let shared_target = tempdir().unwrap();
    let summaries = |cargo_target_dir: Option<&Path>| {
        let tmp = copy_of_testdata("small_well_tested");
        let out = tempdir().unwrap();
        let mut command = run();
        match cargo_target_dir {
            Some(dir) => command.env("CARGO_TARGET_DIR", dir),
            None => command.env_remove("CARGO_TARGET_DIR"),
        };
        command
            .args(["mutants", "--no-times", "--no-schemata", "-j2", "-d"])
            .arg(tmp.path())
            .arg("-o")
            .arg(out.path())
            .timeout(OUTER_TIMEOUT)
            .assert()
            .success();
        mutant_summaries(&out.path().join("mutants.out"))
    };
    let expected = summaries(None);
    assert!(expected.len() > 1, "{expected:?}");
    assert_eq!(summaries(Some(shared_target.path())), expected);
    assert_eq!(
        read_dir(shared_target.path()).unwrap().count(),
        0,
        "nothing is built in the shared target dir"
    );
}

#[test]
fn cargo_target_dir_from_environment_is_not_used_by_schemata_build() {
    let shared_target = tempdir().unwrap();
    let tmp = copy_of_testdata("small_well_tested");
    let out = tempdir().unwrap();
    run()
        .env("CARGO_TARGET_DIR", shared_target.path())
        .args(["mutants", "--no-times", "--schemata", "-d"])
        .arg(tmp.path())
        .arg("-o")
        .arg(out.path())
        .timeout(OUTER_TIMEOUT)
        .assert()
        .success();
    assert_eq!(
        read_dir(shared_target.path()).unwrap().count(),
        0,
        "nothing is built in the shared target dir"
    );
}

/// The rustc command lines in a log that compile `crate_name`.
fn rustc_lines<'a>(log: &'a str, crate_name: &str) -> Vec<&'a str> {
    let flag = format!("--crate-name {crate_name} ");
    log.lines()
        .filter(|line| line.contains("Running `") && line.contains(&flag))
        .collect()
}

/// The text of every mutant's log in `mutants_out`: every log but the baseline's.
fn mutant_logs(mutants_out: &Path) -> Vec<String> {
    read_dir(mutants_out.join("log"))
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|path| {
            !path
                .file_name()
                .unwrap()
                .to_string_lossy()
                .starts_with("baseline")
        })
        .map(|path| read_to_string(path).unwrap())
        .collect()
}

/// With incremental compilation turned off in the environment, as a CI job or a shell
/// might turn it off to save disk, each scratch build dir still builds incrementally:
/// it rebuilds the mutated package once per mutant. With `-j2` the second build dir is
/// seeded from the first, so the seeded copy is covered too.
#[test]
fn incremental_switches_from_environment_are_not_inherited_by_build_dirs() {
    let tmp = copy_of_testdata("small_well_tested");
    let out = tempdir().unwrap();
    run()
        .env("CARGO_INCREMENTAL", "0")
        .env("CARGO_BUILD_INCREMENTAL", "false")
        .args(["mutants", "--no-times", "--no-schemata", "-j2", "-d"])
        .arg(tmp.path())
        .arg("-o")
        .arg(out.path())
        .timeout(OUTER_TIMEOUT)
        .assert()
        .success();
    let logs = mutant_logs(&out.path().join("mutants.out"));
    assert!(logs.len() > 1, "{logs:?}");
    for log in &logs {
        let lines = rustc_lines(log, "cargo_mutants_testdata_small_well_tested");
        assert!(!lines.is_empty(), "the mutant was built: {log}");
        assert!(
            lines.iter().all(|line| line.contains("-C incremental=")),
            "{lines:?}"
        );
    }
}

#[test]
fn incremental_switches_from_environment_are_not_inherited_by_schemata_build() {
    let tmp = copy_of_testdata("small_well_tested");
    let out = tempdir().unwrap();
    let assert = run()
        .env("CARGO_INCREMENTAL", "0")
        .env("CARGO_BUILD_INCREMENTAL", "false")
        .args(["mutants", "--no-times", "--schemata", "-d"])
        .arg(tmp.path())
        .arg("-o")
        .arg(out.path())
        .timeout(OUTER_TIMEOUT)
        .assert()
        .success();
    let log = read_to_string(out.path().join("mutants.out/log/schemata-build-1.log")).unwrap();
    let lines = rustc_lines(&log, "cargo_mutants_testdata_small_well_tested");
    assert!(!lines.is_empty(), "the schema was built: {log}");
    assert!(
        lines.iter().all(|line| line.contains("-C incremental=")),
        "{lines:?}"
    );
    let report: serde_json::Value = read_to_string(out.path().join("mutants.out/schemata.json"))
        .unwrap()
        .parse()
        .unwrap();
    assert_eq!(
        report["removed_env"],
        json!({"CARGO_BUILD_INCREMENTAL": "false", "CARGO_INCREMENTAL": "0"})
    );
    let output = String::from_utf8_lossy(&assert.get_output().stdout).into_owned()
        + &String::from_utf8_lossy(&assert.get_output().stderr);
    assert!(output.contains("CARGO_INCREMENTAL=0"), "{output}");
}

/// Turning incremental compilation off for the profile, rather than for everything, is a
/// decision about the build, so it holds in scratch build dirs too.
#[test]
fn incremental_off_in_the_profile_is_honoured_by_build_dirs() {
    let tmp = copy_of_testdata("small_well_tested");
    let out = tempdir().unwrap();
    run()
        .env("CARGO_INCREMENTAL", "0")
        .env("CARGO_PROFILE_DEV_INCREMENTAL", "false")
        .env("CARGO_PROFILE_TEST_INCREMENTAL", "false")
        .args(["mutants", "--no-times", "--no-schemata", "-d"])
        .arg(tmp.path())
        .arg("-o")
        .arg(out.path())
        .timeout(OUTER_TIMEOUT)
        .assert()
        .success();
    let logs = mutant_logs(&out.path().join("mutants.out"));
    assert!(logs.len() > 1, "{logs:?}");
    for log in &logs {
        let lines = rustc_lines(log, "cargo_mutants_testdata_small_well_tested");
        assert!(!lines.is_empty(), "the mutant was built: {log}");
        assert!(
            lines.iter().all(|line| !line.contains("-C incremental=")),
            "{lines:?}"
        );
    }
}

/// The coverage build runs once per run, so incremental compilation gains it nothing and
/// only adds a cache: it stays off there, while the schema's own build is incremental.
#[test]
fn coverage_build_is_not_incremental_in_test_selection_coverage_tree() {
    if !llvm_tools_available("coverage_build_is_not_incremental_in_test_selection_coverage_tree") {
        return;
    }
    let tmp = copy_of_testdata("test_selection_coverage");
    let out = tempdir().unwrap();
    run()
        .env_remove("CARGO_INCREMENTAL")
        .env_remove("CARGO_BUILD_INCREMENTAL")
        .args([
            "mutants",
            "--no-times",
            "--schemata",
            "--test-selection=coverage",
            "-d",
        ])
        .arg(tmp.path())
        .arg("-o")
        .arg(out.path())
        .timeout(std::time::Duration::from_secs(600))
        .assert()
        .code(2); // Some mutants are missed.
    let log = |name: &str| read_to_string(out.path().join("mutants.out/log").join(name)).unwrap();
    let crate_name = "cargo_mutants_testdata_test_selection_coverage";
    let schema_build = log("schemata-build-1.log");
    let schema_lines = rustc_lines(&schema_build, crate_name);
    assert!(!schema_lines.is_empty(), "{schema_build}");
    assert!(
        schema_lines
            .iter()
            .all(|line| line.contains("-C incremental=")),
        "{schema_lines:?}"
    );
    let coverage_build = log("schemata-coverage-list.log");
    let coverage_lines = rustc_lines(&coverage_build, crate_name);
    assert!(!coverage_lines.is_empty(), "{coverage_build}");
    assert!(
        coverage_lines
            .iter()
            .all(|line| !line.contains("-C incremental=")),
        "{coverage_lines:?}"
    );
}

/// A build that fails because the disk is full stops the run with an error, rather than
/// recording the mutant as unviable: a full disk must not hide a missed mutant.
fn assert_disk_full_stops_the_run(args: &[&str]) -> TempDir {
    let tmp = copy_of_testdata("disk_full_build");
    let out = tempdir().unwrap();
    let assert = run()
        .args(["mutants", "--no-times"])
        .args(args)
        .arg("-d")
        .arg(tmp.path())
        .arg("-o")
        .arg(out.path())
        .timeout(OUTER_TIMEOUT)
        .assert()
        .failure();
    let output = String::from_utf8_lossy(&assert.get_output().stdout).into_owned()
        + &String::from_utf8_lossy(&assert.get_output().stderr);
    assert!(output.contains("the disk is full"), "{output}");
    let unviable = read_to_string(out.path().join("mutants.out/unviable.txt")).unwrap_or_default();
    assert_eq!(unviable, "");
    out
}

/// With two jobs, the worker that hits a full disk stops the other one too: the run
/// doesn't test every remaining mutant before it fails.
#[test]
fn a_build_that_runs_out_of_disk_stops_the_run_in_disk_full_build_tree_without_schemata() {
    let out = assert_disk_full_stops_the_run(&["--no-schemata", "-j2", "--no-shuffle"]);
    let started = mutant_logs(&out.path().join("mutants.out")).len();
    assert!(
        (1..=4).contains(&started),
        "the second worker stopped after the mutant it held: {started} mutants started"
    );
}

#[test]
fn a_build_that_runs_out_of_disk_stops_the_run_in_disk_full_build_tree_with_schemata() {
    assert_disk_full_stops_the_run(&["--schemata"]);
}

/// Source that holds a full disk's message as text is quoted in compile errors and
/// warnings. That's not the disk, so the run goes on. A mutant's log also holds the text
/// unquoted, in the diff written before the build, so only the build's own output is read.
#[test]
fn source_holding_the_disk_full_message_does_not_stop_the_run_in_disk_full_literal_tree() {
    for schemata in ["--no-schemata", "--schemata"] {
        let tmp = copy_of_testdata("disk_full_literal");
        let out = tempdir().unwrap();
        run()
            .args(["mutants", "--no-times", schemata, "-d"])
            .arg(tmp.path())
            .arg("-o")
            .arg(out.path())
            .timeout(OUTER_TIMEOUT)
            .assert()
            .success();
        let unviable = read_to_string(out.path().join("mutants.out/unviable.txt")).unwrap();
        assert_eq!(unviable.lines().count(), 2, "{schemata}: {unviable}");
    }
}
