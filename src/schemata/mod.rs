// Copyright 2026 Martin Pool

//! Experimental mutant schemata (`--schemata`): build once, select mutants at runtime.
//!
//! Instead of rewriting the source and rebuilding for every mutant, this embeds all
//! supported mutants into one program (the *schema*), each guarded by a check of a
//! mutant id read from the `CARGO_MUTANTS_SCHEMATA_ID` environment variable at
//! runtime. The schema is built once, and each mutant is tested by running the same
//! tests as the classic path with a different id.
//!
//! The stages are:
//!
//! 1. Plan: decide which mutants can be embedded (see [`plan`]); the rest *fall back*.
//! 2. Check: `cargo check --tests` the schema, dropping mutants blamed for compile
//!    errors and repeating until it's clean, at most [`MAX_CHECK_ITERATIONS`] times.
//! 3. Build: `cargo test --no-run`, with the same dropping if it fails.
//! 4. Baseline: run `cargo test -vv` with no mutant active; it must pass. If it fails
//!    only with the schema, files that tests might read are left out of the schema,
//!    which is built again, and the baseline run again. Then replay the test commands
//!    it printed (see [`replay`]), except those that ran no tests, which must also
//!    pass.
//! 5. Choose how many mutants to test at once: `--jobs`, or else by timing concurrent
//!    runs of the tests (see [`jobs`]). Either way, check that concurrent runs pass.
//! 6. With `--test-selection=coverage`, or `auto` if the measured costs so far say
//!    it will save time (see [`coverage::decision`]), collect coverage of the
//!    unmutated tree in a copy of it seeded from the build directory, to select each
//!    mutant's tests (see [`coverage`]).
//! 7. Test each embedded mutant, in parallel, all in the same build directory, by
//!    replaying those commands with the mutant's id, or if they couldn't be replayed,
//!    by running `cargo test`. Missed mutants whose outcome might differ the classic
//!    way, because tests might read their file's text or ran code without the id,
//!    become fallback mutants.
//! 8. Restore the original source and test the fallback mutants the classic way.
//!
//! Timing and counts are written to `mutants.out/schemata.json`.

pub(crate) mod coverage;
mod diagnostics;
mod embed;
mod generate;
mod jobs;
mod markers;
mod plan;
pub(crate) mod reads;
pub(crate) mod replay;
mod run;

use std::cmp::max;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::fs::read_to_string;
use std::io::Write;
use std::sync::{Mutex, RwLock};
use std::time::{Duration, Instant};

use anyhow::{Context, bail};
use camino::{Utf8Path, Utf8PathBuf};
use cargo_metadata::{DependencyKind, TargetKind};
use itertools::Itertools;
use jiff::Timestamp;
use serde::Serialize;
use tracing::{debug, error, info, warn};

use self::coverage::collect::{
    Collected, CollectionReport, LlvmTools, Wanted, collect, isolated_workers,
};
use self::coverage::decision::{CostInputs, Decision, decide, mutant_seconds, rebuild_seconds};
use self::coverage::map::{
    COVERAGE_JSON, CoverageMap, MapInputs, MapPlan, MutantInput, TestKey, TestedBy, build_map,
    relative_to_any, write_map,
};
use self::coverage::{
    Confirm, FullSuiteReason, Isolated, Plan, UnobservedFiles, binary_identity, same_test_binaries,
    tree_roots,
};
use self::embed::{Blame, Embedding, LeaveOut, proven_unviable};
use self::generate::MutantId;
use self::jobs::Probe;
use self::markers::Markers;
use self::plan::FallbackReason;
use self::reads::named_files;
use self::replay::ReplayCommand;
use self::run::{
    Baseline, MutantTest, Pass, Runner, ScopedChecks, Selector, TestExec, Tested, Work,
    without_test_args,
};
use crate::build_dir::BuildDir;
use crate::console::Console;
use crate::fail_fast::{KnownTestsBySelection, passed_tests_by_binary};
use crate::lab::{ScopedClassic, TestsForMutant, make_jobserver, test_mutants_after_baseline};
use crate::lazy_baseline::LazyBaselines;
use crate::mutant::{Genre, Mutant};
use crate::options::{Choice, Options, TestSelection, TestTool};
use crate::outcome::{FailedTest, LabOutcome, Phase, PhaseResult, ScenarioOutcome};
use crate::output::{OutputDir, replace_json_file};
use crate::package::PackageSelection;
use crate::path::Utf8PathSlashes;
use crate::scenario::Scenario;
use crate::scope::tree::{CrateRoot, Tree};
use crate::scope::{Reason, ScopeRecord, ScopeReport, Source};
use crate::timeouts::Timeouts;
use crate::workspace::Workspace;
use crate::{BaselineStrategy, Result};

/// Maximum number of `cargo check` passes that drop mutants from the schema.
///
/// Each failing pass drops at least one mutant (or everything), so the loop always
/// makes progress; the cap bounds the time spent on pathological cases, after which
/// every remaining mutant falls back to the classic path.
pub(crate) const MAX_CHECK_ITERATIONS: usize = 8;

/// Maximum number of `cargo test --no-run` passes, for errors that only appear when
/// building, like post-monomorphization errors.
pub(crate) const MAX_BUILD_ITERATIONS: usize = 3;

/// Environment variable choosing the phase used for the check-and-drop loop:
/// `build` (the default), which reuses the loop's output as the build, or `check`.
///
/// `build` compiles dependencies once, where `check` followed by a build compiles
/// them twice (metadata-only, then with codegen): on backend-core it cut the fixed
/// cost by 12-17 s. `check` may be faster when many drop passes are needed, since
/// each extra pass is then a check rather than a build.
const CHECK_PHASE_ENV: &str = "CARGO_MUTANTS_SCHEMATA_CHECK_PHASE";

/// Environment variable choosing how each mutant's tests run: `direct` (the
/// default) replays the test commands captured from the baseline `cargo test`
/// without running cargo; `cargo` runs `cargo test` for each mutant.
///
/// Concurrent `cargo test` runs in one build directory wait for each other on
/// cargo's locks while cargo checks freshness, which direct replay avoids.
const EXEC_ENV: &str = "CARGO_MUTANTS_SCHEMATA_EXEC";

/// Environment variable choosing what happens to mutants dropped from the schema
/// for compile errors that prove them unviable (see [`embed::proven_unviable`]):
/// `unviable` (the default) records them as unviable without building them again;
/// `classic` tests them the classic way like other fallback mutants.
///
/// On one crate, all 458 mutants recorded unviable this way were also unviable when
/// built the classic way.
const DROPPED_ENV: &str = "CARGO_MUTANTS_SCHEMATA_DROPPED";

/// Environment variable that, set to `build`, stops after the schema's check and
/// build passes, without testing any mutants, for diagnosing why mutants drop.
const STOP_AFTER_ENV: &str = "CARGO_MUTANTS_SCHEMATA_STOP_AFTER";

/// Said when coverage-based test selection is the default, but can't be used.
const LLVM_TOOLS_NOT_FOUND: &str = "Running all tests for each mutant: coverage-based test selection \
    needs llvm-tools for this tree's toolchain (rustup component add llvm-tools)";

/// Name of the file in `mutants.out` holding the [`Report`].
const SCHEMATA_JSON: &str = "schemata.json";

/// Settings for schemata that come from environment variables: advanced knobs for
/// troubleshooting and experiments, listed in the book, not command-line options.
///
/// Every such variable is parsed here, once per run.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct EnvSettings {
    /// The phase used for the check-and-drop loop, from [`CHECK_PHASE_ENV`].
    check_phase: Phase,
    /// Whether to replay the baseline's test commands rather than run `cargo test` for
    /// each mutant, from [`EXEC_ENV`].
    direct: bool,
    /// What happens to mutants proven unviable, from [`DROPPED_ENV`].
    dropped: Dropped,
    /// Whether to stop after the schema is built, from [`STOP_AFTER_ENV`].
    stop_after_build: bool,
    /// Which mutants coverage-based selection confirms with all the tests, from
    /// [`coverage::CONFIRM_ENV`].
    confirm: Confirm,
    /// How coverage-based selection tests mutants in files where no code ran, from
    /// [`coverage::UNOBSERVED_FILES_ENV`].
    unobserved_files: UnobservedFiles,
}

/// What happens to fallback mutants whose compile errors prove them unviable.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Dropped {
    /// Test them the classic way, like other fallback mutants.
    Classic,
    /// Record them as unviable without building them again.
    Unviable,
}

impl Dropped {
    fn name(self) -> &'static str {
        match self {
            Dropped::Classic => "classic",
            Dropped::Unviable => "unviable",
        }
    }
}

impl EnvSettings {
    fn from_env() -> EnvSettings {
        EnvSettings::parse(|name| std::env::var(name).ok())
    }

    /// Parse the settings from the environment variables that `var` looks up, using
    /// the default for any that's unset or not recognized.
    fn parse(var: impl Fn(&str) -> Option<String>) -> EnvSettings {
        let check_phase = match var(CHECK_PHASE_ENV).as_deref() {
            None | Some("build") => Phase::Build,
            Some("check") => Phase::Check,
            Some(other) => {
                warn!("Unknown {CHECK_PHASE_ENV}={other:?}: expected check or build; using build");
                Phase::Build
            }
        };
        let direct = match var(EXEC_ENV).as_deref() {
            None | Some("direct") => true,
            Some("cargo") => false,
            Some(other) => {
                warn!("Unknown {EXEC_ENV}={other:?}: expected direct or cargo; using direct");
                true
            }
        };
        let dropped = match var(DROPPED_ENV).as_deref() {
            None | Some("unviable") => Dropped::Unviable,
            Some("classic") => Dropped::Classic,
            Some(other) => {
                warn!(
                    "Unknown {DROPPED_ENV}={other:?}: expected unviable or classic; using unviable"
                );
                Dropped::Unviable
            }
        };
        let stop_after_build = match var(STOP_AFTER_ENV).as_deref() {
            None => false,
            Some("build") => true,
            Some(other) => {
                warn!("Unknown {STOP_AFTER_ENV}={other:?}: expected build; not stopping early");
                false
            }
        };
        EnvSettings {
            check_phase,
            direct,
            dropped,
            stop_after_build,
            confirm: Confirm::parse(var(coverage::CONFIRM_ENV).as_deref()),
            unobserved_files: UnobservedFiles::parse(
                var(coverage::UNOBSERVED_FILES_ENV).as_deref(),
            ),
        }
    }
}

/// The option in effect that schemata don't support, as it's given on the command
/// line, if there is one.
pub(crate) fn unsupported_option(options: &Options) -> Option<&'static str> {
    if options.test_tool() != TestTool::Cargo {
        Some("--test-tool=nextest")
    } else if options.in_place {
        Some("--in-place")
    } else if options.check_only {
        Some("--check")
    } else if options.baseline != BaselineStrategy::Run {
        Some("--baseline=skip")
    } else {
        None
    }
}

/// Decide whether to test mutants with a schema.
///
/// Schemata are used unless they're turned off, or an option they don't support is
/// in effect, in which case this logs one line saying so.
///
/// # Errors
///
/// If `--schemata`, or `--test-selection=coverage`, which needs schemata, is given on
/// the command line when schemata can't be used.
pub(crate) fn enabled(options: &Options) -> Result<bool> {
    let unsupported = unsupported_option(options);
    let enabled = match (options.schemata, unsupported) {
        (Choice { value: false, .. }, _) => false,
        (_, None) => true,
        (
            Choice {
                on_command_line: true,
                ..
            },
            Some(option),
        ) => bail!("--schemata can't be used with {option}"),
        (_, Some(option)) => {
            info!("Not using schemata, since they don't support {option}");
            false
        }
    };
    let coverage_on_command_line = Choice {
        value: TestSelection::Coverage,
        on_command_line: true,
    };
    if !enabled && options.test_selection == coverage_on_command_line {
        match unsupported.filter(|_| options.schemata.value) {
            Some(option) => bail!(
                "--test-selection=coverage requires --schemata, which can't be used with {option}"
            ),
            None => bail!("--test-selection=coverage requires --schemata"),
        }
    }
    Ok(enabled)
}

/// Counts and timings written to `mutants.out/schemata.json`.
#[derive(Debug, Default, Serialize)]
struct Report {
    cargo_mutants_version: String,
    start_time: Option<Timestamp>,
    mutants: usize,
    embedded: usize,
    fallback: usize,
    embedded_by_genre: BTreeMap<String, usize>,
    fallback_by_genre: BTreeMap<String, usize>,
    fallback_by_reason: BTreeMap<FallbackReason, usize>,
    /// Embedded mutants before any were dropped for compile errors.
    initially_embedded: usize,
    check_phase: String,
    check_passes: Vec<Pass>,
    check_seconds: f64,
    build_passes: Vec<Pass>,
    build_seconds: f64,
    /// Duration of the baseline `cargo test`.
    baseline_test_seconds: f64,
    /// Duration of replaying the baseline's test commands directly, if done.
    direct_baseline_test_seconds: Option<f64>,
    test_timeout_seconds: Option<f64>,
    jobs: usize,
    /// Variables inherited from cargo-mutants' environment that the build dirs removed,
    /// with the values they had, such as `CARGO_INCREMENTAL`. Empty in place.
    removed_env: BTreeMap<String, String>,
    /// How each mutant's tests are run: `direct` or `cargo_test`.
    test_exec: String,
    /// Number of test commands captured from the baseline, in direct mode.
    replay_commands: usize,
    /// Number of captured test commands that ran no tests in the baseline, and so
    /// are not replayed for each mutant.
    idle_commands_skipped: usize,
    mutant_tests: Vec<MutantTest>,
    mutant_tests_wall_seconds: f64,
    /// For each lock cargo reported waiting for (like "build directory" or "package
    /// cache"), the number of mutant tests that waited for it.
    lock_waits: BTreeMap<String, usize>,
    /// Number of mutant tests where cargo recompiled something.
    unexpected_rebuilds: usize,
    fallback_mutants: Vec<FallbackMutant>,
    /// Fallback mutants whose compile errors prove them unviable.
    proven_unviable: usize,
    /// What happened to proven-unviable mutants: `classic` or `unviable`.
    dropped_mutants: &'static str,
    /// For each reason that mutants fell back, how many were tested the classic way,
    /// and the time spent on them.
    fallback_time_by_reason: BTreeMap<FallbackReason, FallbackTime>,
    fallback_wall_seconds: f64,
    wall_seconds: f64,
    /// Files that string literals in their package name, so that tests might read
    /// them: their mutants are tested again the classic way if the schema misses them.
    source_read_files: Vec<String>,
    /// Number of mutants embedded in `source_read_files` after the schema was built.
    source_read_mutants: usize,
    /// If tests failed with the schema and no mutant active, and some files are in
    /// `source_read_files`: what was left out of the schema before the baseline was run
    /// again, what that cost, and how it ended.
    #[serde(skip_serializing_if = "Option::is_none")]
    baseline_retry: Option<BaselineRetry>,
    /// What `--base-coverage` selected and why, if given.
    #[serde(skip_serializing_if = "Option::is_none")]
    scope: Option<ScopeReport>,
    /// Each selected mutant's reason, by its name, from `--base-coverage`.
    #[serde(skip)]
    selection_reasons: HashMap<String, Reason>,
    /// Number of mutants tested at once: `--jobs` if given, or else chosen by
    /// `jobs_probe`.
    test_jobs: usize,
    /// Without `--jobs`, timings of increasing numbers of concurrent test runs with no
    /// mutant active, used to choose `test_jobs`.
    jobs_probe: Vec<Probe>,
    /// Whether the tests pass when several copies run at once with no mutant active:
    /// `--jobs` copies, or every number probed; if not, mutants are tested one at a
    /// time. Not checked if only one job was run.
    concurrent_baseline_passed: Option<bool>,
    /// Executables that ran schema code without the mutant id, by the end of the
    /// baseline. If there are any, missed mutants are tested the classic way.
    env_cleared_executables: Vec<String>,
    /// Executables that first ran schema code without the mutant id while mutants
    /// were tested.
    env_cleared_executables_during_mutants: Vec<String>,
    /// Mutants whose tests failed although their code never ran, so were tested
    /// again with nothing else running.
    retested_unreached: usize,
    /// Number of test processes that recorded running schema code with the mutant id
    /// set to 0, in the baseline. If there are none, it's not shown that tests see
    /// the id, and every mutant is tested the classic way.
    baseline_processes: usize,
    /// Embedded mutants whose code the schema recorded running in the baseline.
    ran_in_baseline_mutants: usize,
    /// With `--test-selection=auto` and llvm-tools, the estimated costs that decided
    /// whether to collect coverage.
    #[serde(skip_serializing_if = "Option::is_none")]
    coverage_decision: Option<Decision>,
    /// If coverage was collected, or its collection was attempted, how tests were
    /// selected.
    #[serde(skip_serializing_if = "Option::is_none")]
    test_selection: Option<SelectionSummary>,
}

/// Summary of coverage-based test selection, in `schemata.json`.
#[derive(Debug, Serialize)]
struct SelectionSummary {
    confirm: Confirm,
    unobserved_files: UnobservedFiles,
    #[serde(skip_serializing_if = "Option::is_none")]
    collection: Option<CollectionReport>,
    /// Why coverage couldn't be collected, if it couldn't.
    #[serde(skip_serializing_if = "Option::is_none")]
    collection_error: Option<String>,
    /// Package selections whose coverage matches their test commands, and those
    /// without usable coverage.
    selections_with_coverage: usize,
    selections_without_coverage: usize,
    /// Embedded mutants by plan: `selected`, `uncovered`, or `full_suite`.
    plans: BTreeMap<&'static str, usize>,
    full_suite_reasons: BTreeMap<FullSuiteReason, usize>,
    /// Means over mutants with selected tests.
    mean_selected_tests: f64,
    mean_total_tests: f64,
    mean_tests_run: f64,
    selected_seconds: f64,
    confirmations: usize,
    confirm_seconds: f64,
    /// Confirmations whose verdict differs from the selected tests' (or from
    /// "uncovered").
    verdict_changes: usize,
    verdict_changed_mutants: Vec<String>,
    /// Uncovered mutants whose code the schema recorded running in the baseline: no
    /// test's coverage showed it, perhaps because the process that ran it was killed.
    uncovered_ran_in_baseline: usize,
}

impl SelectionSummary {
    fn new(confirm: Confirm, unobserved_files: UnobservedFiles) -> SelectionSummary {
        SelectionSummary {
            confirm,
            unobserved_files,
            collection: None,
            collection_error: None,
            selections_with_coverage: 0,
            selections_without_coverage: 0,
            plans: BTreeMap::new(),
            full_suite_reasons: BTreeMap::new(),
            mean_selected_tests: 0.0,
            mean_total_tests: 0.0,
            mean_tests_run: 0.0,
            selected_seconds: 0.0,
            confirmations: 0,
            confirm_seconds: 0.0,
            verdict_changes: 0,
            verdict_changed_mutants: Vec::new(),
            uncovered_ran_in_baseline: 0,
        }
    }

    /// Summarize how each mutant's tests were selected.
    #[allow(clippy::cast_precision_loss)] // counts are far below 2^52
    fn add_mutant_tests(&mut self, mutant_tests: &[MutantTest]) {
        let records = mutant_tests
            .iter()
            .filter_map(|t| Some((t, t.selection.as_ref()?)))
            .collect_vec();
        self.plans = records
            .iter()
            .map(|(_, r)| r.plan)
            .counts()
            .into_iter()
            .collect();
        self.full_suite_reasons = records
            .iter()
            .filter_map(|(_, r)| r.full_suite_reason)
            .counts()
            .into_iter()
            .collect();
        let selected = records
            .iter()
            .filter(|(_, r)| r.plan == "selected")
            .map(|(_, r)| r)
            .collect_vec();
        let mean = |f: &dyn Fn(&run::MutantSelection) -> usize| {
            if selected.is_empty() {
                0.0
            } else {
                selected.iter().map(|r| f(r)).sum::<usize>() as f64 / selected.len() as f64
            }
        };
        self.mean_selected_tests = mean(&|r| r.selected_tests);
        self.mean_total_tests = mean(&|r| r.total_tests);
        self.mean_tests_run = mean(&|r| r.tests_run);
        self.selected_seconds = records.iter().map(|(_, r)| r.selected_seconds).sum();
        self.confirmations = records.iter().filter(|(_, r)| r.confirmed).count();
        self.confirm_seconds = records.iter().map(|(_, r)| r.confirm_seconds).sum();
        self.verdict_changed_mutants = records
            .iter()
            .filter(|(_, r)| r.verdict_changed)
            .map(|(t, _)| t.name.clone())
            .collect();
        self.verdict_changes = self.verdict_changed_mutants.len();
        self.uncovered_ran_in_baseline = records
            .iter()
            .filter(|(_, r)| r.ran_in_baseline == Some(true))
            .count();
    }
}

/// How running the schema baseline again, with files that tests might read left out
/// of the schema, ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
enum RetryOutcome {
    /// The tests passed: the mutants still embedded are tested with the schema.
    Passed,
    /// No embedded mutant was in the files, so the schema would be the same, and the
    /// baseline wasn't run again.
    NothingLeftOut,
    /// No mutant was left embedded, so the baseline wasn't run again.
    NothingEmbedded,
    /// The tests failed again with the schema, but passed on the unmutated tree.
    SchemaChangesBehavior,
    /// The tests failed on the unmutated tree too.
    Failed,
}

/// The schema baseline run again with files that tests might read left out of the
/// schema, in `schemata.json`.
#[derive(Debug, Serialize)]
struct BaselineRetry {
    /// Files that tests might read, left out of the schema.
    files: Vec<String>,
    /// Packages all of whose mutants were left out, since tests might read one of
    /// their crate roots.
    packages: Vec<String>,
    /// Embedded mutants that fell back because they were left out.
    mutants: usize,
    /// Duration of the baseline that failed, including testing the unmutated tree.
    failed_baseline_seconds: f64,
    /// Passes rebuilding the schema without the files.
    build_passes: Vec<Pass>,
    build_seconds: f64,
    /// Duration of the baseline run again.
    baseline_seconds: f64,
    outcome: RetryOutcome,
}

#[derive(Debug, Serialize)]
struct FallbackMutant {
    name: String,
    genre: Genre,
    reason: FallbackReason,
    /// The distinct compile errors that dropped this mutant from the schema.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    blame: Vec<Blame>,
    /// The errors prove the mutant unviable, without building it classically.
    proven_unviable: bool,
    /// Why `--base-coverage` selected the mutant.
    #[serde(skip_serializing_if = "Option::is_none")]
    selection_reason: Option<Reason>,
}

/// The fallback mutants with one reason that were tested the classic way.
#[derive(Debug, Default, Clone, Copy, Serialize)]
struct FallbackTime {
    count: usize,
    /// Sum of the durations of all their phases.
    seconds: f64,
}

impl Report {
    /// Record in `scope.front_half` the commands run with no mutant active to prove a
    /// killer, in a scoped run.
    fn record_lazy_baselines(&mut self, lazy: Option<&LazyBaselines>) {
        if let (Some(lazy), Some(scope)) = (lazy, self.scope.as_mut()) {
            (
                scope.front_half.lazy_baselines,
                scope.front_half.lazy_baseline_seconds,
            ) = lazy.runs();
        }
    }

    /// Update the counts of embedded and fallback mutants.
    fn count(&mut self, embedding: &Embedding) {
        let genre_name = |m: &Mutant| format!("{:?}", m.genre);
        self.embedded_by_genre = embedding
            .embedded()
            .map(|(_, m)| genre_name(m))
            .counts()
            .into_iter()
            .collect();
        self.fallback_by_genre = embedding
            .fallback()
            .map(|(m, _)| genre_name(m))
            .counts()
            .into_iter()
            .collect();
        self.fallback_by_reason = embedding
            .fallback()
            .map(|(_, reason)| reason)
            .counts()
            .into_iter()
            .collect();
        self.embedded = embedding.embedded().count();
        self.fallback = embedding.fallback().count();
        self.fallback_mutants = embedding
            .fallback_blamed()
            .map(|(m, reason, blame)| FallbackMutant {
                name: m.name(true),
                genre: m.genre.clone(),
                reason,
                blame: blame.to_vec(),
                proven_unviable: proven_unviable(reason, blame),
                selection_reason: self.selection_reasons.get(&m.name(true)).cloned(),
            })
            .collect();
        self.proven_unviable = self
            .fallback_mutants
            .iter()
            .filter(|m| m.proven_unviable)
            .count();
    }

    /// Write `schemata.json`, atomically replacing the previous version.
    ///
    /// It's only a report, so failing to write it is a warning, not a reason to stop
    /// testing or to lose the mutants' outcomes.
    fn write(&self, output_dir: &Utf8Path) {
        if let Err(err) = replace_json_file(output_dir, SCHEMATA_JSON, self) {
            warn!("Failed to write {SCHEMATA_JSON}: {err:#}");
        }
    }

    /// Emit the one-off cost of checking and building the schema as a structured event.
    ///
    /// This is a fixed cost shared by all the embedded mutants, which have only a test
    /// phase, so it's emitted just before the other `timing.*` events in `debug.log`.
    fn trace_schema_build(&self) {
        let retry_build_secs = self
            .baseline_retry
            .as_ref()
            .map_or(0.0, |retry| retry.build_seconds);
        debug!(
            check_secs = self.check_seconds,
            check_passes = self.check_passes.len(),
            build_secs = self.build_seconds,
            build_passes = self.build_passes.len(),
            retry_build_secs,
            total_secs = self.check_seconds + self.build_seconds + retry_build_secs,
            "timing.schema_build"
        );
    }

    /// Record the time spent testing fallback mutants the classic way, by reason, and
    /// emit it as `timing.schema_fallback` events with `reason`, `count`, and
    /// `total_secs`, one for each reason.
    fn record_fallback_time(&mut self, embedding: &Embedding, lab_outcome: &LabOutcome) {
        self.fallback_time_by_reason = fallback_time_by_reason(embedding, lab_outcome);
        for (reason, time) in &self.fallback_time_by_reason {
            debug!(
                ?reason,
                count = time.count,
                total_secs = time.seconds,
                "timing.schema_fallback"
            );
        }
    }
}

/// Sum the time spent testing each fallback mutant the classic way, by reason.
///
/// Only mutants with an outcome in `lab_outcome` are counted, so those not tested
/// because the run was interrupted are left out.
fn fallback_time_by_reason(
    embedding: &Embedding,
    lab_outcome: &LabOutcome,
) -> BTreeMap<FallbackReason, FallbackTime> {
    let reasons: HashMap<String, FallbackReason> = embedding
        .fallback()
        .map(|(mutant, reason)| (mutant.name(true), reason))
        .collect();
    let mut times = BTreeMap::<FallbackReason, FallbackTime>::new();
    for scenario_outcome in &lab_outcome.outcomes {
        let Some(reason) = scenario_outcome
            .scenario
            .mutant()
            .and_then(|mutant| reasons.get(&mutant.name(true)))
        else {
            continue;
        };
        let time = times.entry(*reason).or_default();
        time.count += 1;
        time.seconds += scenario_outcome
            .phase_results()
            .iter()
            .map(|pr| pr.duration.as_secs_f64())
            .sum::<f64>();
    }
    times
}

/// The concurrent verdict a scoped run takes from its map, with the workers it was
/// measured at. A change that touches a test takes none: the map's run never ran that
/// test alongside its copies.
fn map_verdict(scope: Option<&ScopeRecord>) -> Option<(bool, usize)> {
    scope
        .filter(|scope| !scope.tests_changed)
        .and_then(|scope| scope.base.as_ref())
        .and_then(|map| {
            map.concurrent_baseline_passed
                .map(|passed| (passed, map.test_jobs))
        })
}

/// Test mutants using a schema, falling back to the classic path for mutants that
/// can't be embedded.
///
/// `removed_env` is what the build dirs remove from cargo-mutants' environment, as
/// `main` reported it. It goes into `schemata.json`, as does `scope`, what
/// `--base-coverage` selected and why.
pub(crate) fn test_mutants(
    mut mutants: Vec<Mutant>,
    workspace: &Workspace,
    output_dir: OutputDir,
    options: &Options,
    console: &Console,
    removed_env: BTreeMap<String, String>,
    scope: Option<&ScopeRecord>,
) -> Result<LabOutcome> {
    let start_time = Instant::now();
    if let Some(option) = unsupported_option(options) {
        bail!("--schemata can't be used with {option}");
    }
    let env_settings = EnvSettings::from_env();
    let test_selection = options.test_selection;
    let llvm_tools = match test_selection.value {
        TestSelection::All => None,
        TestSelection::Coverage | TestSelection::Auto => match LlvmTools::find(workspace.root()) {
            Ok(tools) => Some(tools),
            Err(err)
                if test_selection.on_command_line
                    && test_selection.value == TestSelection::Coverage =>
            {
                return Err(err);
            }
            Err(err) => {
                debug!("LLVM tools not found: {err:#}");
                info!("{LLVM_TOOLS_NOT_FOUND}");
                None
            }
        },
    };
    let EnvSettings {
        confirm,
        unobserved_files,
        ..
    } = env_settings;
    // As the classic way does. Embedded mutants are numbered, and so tested, in this
    // order, and fallback mutants are tested in it too.
    if options.shuffle {
        fastrand::shuffle(&mut mutants);
    }
    output_dir.write_mutants_list(&mutants)?;
    console.discovered_mutants(&mutants);
    if mutants.is_empty() {
        warn!("No mutants found under the active filters");
        return Ok(LabOutcome::new(Timestamp::now()));
    }
    let output_path = output_dir.path().to_owned();
    let mut report = Report {
        cargo_mutants_version: crate::VERSION.to_owned(),
        start_time: Some(Timestamp::now()),
        mutants: mutants.len(),
        jobs: options.jobs.unwrap_or(1),
        removed_env,
        scope: scope.map(ScopeRecord::report),
        selection_reasons: scope.map(|scope| scope.reasons.clone()).unwrap_or_default(),
        ..Report::default()
    };
    let tests_for_mutant = TestsForMutant::new(options, workspace);
    let markers = Markers::new()?;
    let packages = plan_packages(workspace, &mutants)?;
    let mut embedding =
        Embedding::new(mutants, packages.roots, &packages.fallbacks, markers.path())?;
    report.source_read_files = packages.read_files.iter().cloned().collect();
    if !report.source_read_files.is_empty() {
        debug!(
            files = ?report.source_read_files,
            "schemata.source_read_by_tests"
        );
    }
    report.count(&embedding);
    report.initially_embedded = report.embedded;
    debug!(
        mutants = report.mutants,
        embedded = report.embedded,
        fallback = report.fallback,
        "schemata.plan.done"
    );
    report.write(&output_path);

    let build_dir = BuildDir::copy_from(workspace.root(), options, console)?;
    let output_mutex = Mutex::new(output_dir);
    let jobserver = make_jobserver(options)?;
    let runner = Runner {
        build_dir: &build_dir,
        jobserver: jobserver.as_ref(),
        output: &output_mutex,
        options,
        console,
        markers: &markers,
        exclusive: RwLock::new(()),
    };
    let embedded_packages = PackageSelection::Explicit(
        embedding
            .embedded()
            .map(|(_, m)| m.source_file.package.clone())
            .unique_by(|p| p.name.clone())
            .collect(),
    );
    let check_phase = env_settings.check_phase;
    report.check_phase = check_phase.to_string();
    report.check_passes = runner.drop_until_clean(
        &mut embedding,
        check_phase,
        &[embedded_packages],
        MAX_CHECK_ITERATIONS,
    )?;
    report.check_seconds = report.check_passes.iter().map(|p| p.seconds).sum();
    report.count(&embedding);
    report.write(&output_path);

    // Build each distinct test selection separately, so that each later `cargo test`
    // finds its own feature-unified build up to date.
    let selections = distinct_selections(&embedding, &tests_for_mutant, options);
    report.build_passes = runner.drop_until_clean(
        &mut embedding,
        Phase::Build,
        &selections,
        MAX_BUILD_ITERATIONS,
    )?;
    report.build_seconds = report.build_passes.iter().map(|p| p.seconds).sum();
    report.count(&embedding);
    report.write(&output_path);
    debug!(
        check_seconds = report.check_seconds,
        build_seconds = report.build_seconds,
        embedded = report.embedded,
        fallback = report.fallback,
        proven_unviable = report.proven_unviable,
        "schemata.build.done"
    );

    report.dropped_mutants = env_settings.dropped.name();
    let originals = embedding.originals();
    if env_settings.stop_after_build {
        info!("Stopped after building the schema, as {STOP_AFTER_ENV}=build requested");
        runner.write_files(&originals)?;
        report.wall_seconds = start_time.elapsed().as_secs_f64();
        report.write(&output_path);
        return output_mutex
            .into_inner()
            .expect("unlock output dir")
            .finish();
    }
    report.write(&output_path);
    if embedding.embedded().next().is_none() {
        warn!("No mutants could be embedded in the schema; testing all of them the classic way");
        runner.write_files(&originals)?;
        drop(build_dir);
        // A scoped run runs no baseline for them, and proves each killer instead.
        let lazy = LazyBaselines::default();
        let scoped = scope
            .and_then(|scope| scope.base.as_ref())
            .map(|map| ScopedClassic {
                lazy: &lazy,
                test_baseline: Duration::from_secs_f64(map.baseline_test_seconds),
                known_tests: map_known_tests(map, &selections, options),
            });
        return test_all_classically(
            &embedding,
            workspace,
            output_mutex,
            options,
            console,
            &mut report,
            start_time,
            scoped,
        );
    }

    let want_direct = env_settings.direct;
    // The schema's check and build are the baseline's build phase.
    let build_phase_result = PhaseResult {
        phase: Phase::Build,
        duration: std::time::Duration::from_secs_f64(report.check_seconds + report.build_seconds),
        process_status: crate::process::Exit::Success,
        argv: Vec::new(),
        failed_test: None,
        failed_command: None,
    };
    let base_map = scope.and_then(|scope| scope.base.as_ref());
    let narrowing = scope.zip(base_map).map(|(scope, map)| {
        Narrowing::new(
            map,
            scope,
            &embedding,
            &selections,
            &tests_for_mutant,
            options,
        )
    });
    let filters = narrowing.as_ref().map_or(&[][..], |n| n.filters.as_slice());
    let baseline_start = Instant::now();
    let mut baseline_result = runner.baseline(&selections, &originals, want_direct, filters)?;
    // If tests might read files that the schema rewrites, perhaps that's why they fail:
    // then those files are left out, and the rest tested with the schema if it passes.
    if matches!(baseline_result, Baseline::SchemaChangesBehavior(_))
        && !packages.read_files.is_empty()
    {
        if let Some(retried) = retry_baseline_without_read_files(
            &runner,
            &mut embedding,
            &LeaveOut::new(&packages.read_files, &packages.root_packages),
            &selections,
            &originals,
            want_direct,
            filters,
            baseline_start.elapsed().as_secs_f64(),
            &mut report,
        )? {
            baseline_result = retried;
        }
        report.write(&output_path);
    }
    let (baseline, captured, known_tests, baseline_logs) = match baseline_result {
        Baseline::Passed {
            result,
            commands,
            known_tests,
            logs,
        } => (result, commands, known_tests, logs),
        Baseline::Failed(original, log_path) => {
            let mut output_dir = output_mutex.into_inner().expect("unlock output dir");
            let outcome = record_baseline(
                &mut output_dir,
                [build_phase_result, original],
                baseline_build_logs(&report),
                &[log_path],
            )?;
            console.scenario_finished(build_dir.path(), &Scenario::Baseline, &outcome, options);
            error!("cargo test failed in an unmutated tree, so no mutants were tested");
            drop(build_dir);
            report.trace_schema_build();
            report.wall_seconds = start_time.elapsed().as_secs_f64();
            report.write(&output_path);
            return output_dir.finish();
        }
        Baseline::SchemaChangesBehavior(log_path) => {
            warn!(
                %log_path,
                "Tests fail with the schema and no mutant active, but pass on the unmutated tree, \
                perhaps because they read the source files; testing all mutants the classic way"
            );
            embedding.fall_back_all(FallbackReason::SchemaChangesBehavior);
            report.count(&embedding);
            drop(build_dir);
            return test_all_classically(
                &embedding,
                workspace,
                output_mutex,
                options,
                console,
                &mut report,
                start_time,
                None,
            );
        }
    };
    report.baseline_test_seconds = baseline.duration.as_secs_f64();
    let mut known_tests = known_tests;
    let lazy = narrowing.as_ref().map(|narrowing| {
        let passed = baseline_logs
            .iter()
            .filter_map(|log| read_to_string(log).ok())
            .flat_map(|log| passed_tests_by_binary(&log))
            .collect_vec();
        if let Some(front_half) = report.scope.as_mut().map(|scope| &mut scope.front_half) {
            front_half.baseline_tests = Some(passed.len());
            front_half.baseline_seconds = Some(report.baseline_test_seconds);
        }
        narrowing.add_known_tests(&mut known_tests, &selections, options);
        LazyBaselines::new(passed)
    });
    // The narrowed baseline replays its own filtered commands. Each mutant's tests run
    // the same commands without the filters.
    let mutant_commands = |commands: &[Vec<ReplayCommand>]| match &narrowing {
        Some(narrowing) => narrowing.unfiltered(commands, &build_dir),
        None => Some(commands.to_vec()),
    };
    let exec = match captured {
        Some(commands) => {
            report.replay_commands = commands.iter().map(Vec::len).sum();
            report.idle_commands_skipped = commands.iter().flatten().filter(|c| c.idle).count();
            match mutant_commands(&commands) {
                None => {
                    warn!(
                        "Could not take the narrowed baseline's test filters off its commands; \
                        running cargo test for each mutant instead"
                    );
                    TestExec::CargoTest
                }
                Some(unfiltered) => {
                    report.idle_commands_skipped =
                        unfiltered.iter().flatten().filter(|c| c.idle).count();
                    if let Some(duration) = runner.replay_baseline(&commands)? {
                        report.direct_baseline_test_seconds = Some(duration.as_secs_f64());
                        TestExec::Direct(unfiltered)
                    } else {
                        warn!(
                            "Replayed tests fail with no mutant active; running cargo test for each mutant instead"
                        );
                        TestExec::CargoTest
                    }
                }
            }
        }
        None if want_direct => {
            warn!("Could not capture test commands; running cargo test for each mutant instead");
            TestExec::CargoTest
        }
        None => TestExec::CargoTest,
    };
    exec.name().clone_into(&mut report.test_exec);
    let baseline_outcome = record_baseline(
        &mut output_mutex.lock().expect("lock output dir"),
        [build_phase_result, baseline],
        baseline_build_logs(&report),
        &baseline_logs,
    )?;
    console.scenario_finished(
        build_dir.path(),
        &Scenario::Baseline,
        &baseline_outcome,
        options,
    );
    // Like other mutants, those proven unviable only get outcomes once the baseline
    // passes. If it isn't run here, the classic way tests them.
    if env_settings.dropped == Dropped::Unviable {
        for (mutant, blame) in embedding.take_proven_unviable() {
            runner.record_unviable(&mutant, check_phase, &blame)?;
        }
    }
    let timeouts = match base_map {
        // The narrowed baseline ran only some tests, so the map's full one bounds them.
        Some(map) => {
            if map.machine.logical_cpus != num_cpus::get() {
                info!(
                    map_cpus = map.machine.logical_cpus,
                    cpus = num_cpus::get(),
                    "The coverage map's baseline ran on a machine with another number of CPUs, \
                    so the test timeout it sets may not fit this one"
                );
            }
            Timeouts::from_baseline_at_least(
                &baseline_outcome,
                Duration::from_secs_f64(map.baseline_test_seconds),
                options,
            )
        }
        None => Timeouts::from_baseline(&baseline_outcome, options),
    };
    report.test_timeout_seconds = timeouts.test.map(|t| t.as_secs_f64());
    debug!(
        seconds = report.baseline_test_seconds,
        direct_seconds = report.direct_baseline_test_seconds,
        timeout = report.test_timeout_seconds,
        test_exec = report.test_exec,
        "schemata.baseline.done"
    );
    // Each test process that runs schema code records that it saw the mutant id. If
    // none did, the tests might not see it, as in a sandbox, and then every mutant
    // would look missed.
    report.baseline_processes = markers.ran_in_baseline()?.processes;
    debug!(
        processes = report.baseline_processes,
        "schemata.baseline.markers"
    );
    // A narrowed baseline that ran no test can't say whether tests see the id. The
    // map's run, with the same arguments on the same target, did.
    let ran_no_test = lazy.as_ref().is_some_and(LazyBaselines::passed_none);
    if report.baseline_processes == 0 && ran_no_test {
        debug!("schemata.baseline.markers.unchecked");
    } else if report.baseline_processes == 0 {
        warn!(
            "No test process recorded running the tree's code with the mutant id, perhaps \
            because the tests run in a sandbox; testing all mutants the classic way"
        );
        embedding.fall_back_all(FallbackReason::MarkersNotRecorded);
        report.count(&embedding);
    }

    let selection_keys = selections
        .iter()
        .map(|s| crate::cargo::cargo_argv(s, Phase::Test, options))
        .collect_vec();
    // Tests might read the text of these files: with the schema it's the same for
    // every mutant, so a caught mutant was caught by its behavior, as it would be the
    // classic way; but the classic way the mutated text is read, which might make
    // tests fail, so a missed mutant is tested again that way.
    let mut work = embedding
        .embedded()
        .map(|(id, mutant)| {
            let key =
                crate::cargo::cargo_argv(&tests_for_mutant.selection(mutant), Phase::Test, options);
            let selection = selection_keys
                .iter()
                .position(|k| *k == key)
                .expect("mutant's selection was built");
            let classic_if_missed = packages
                .read_files
                .contains(&mutant.source_file.tree_relative_path.to_slash_path())
                .then_some(FallbackReason::SourceReadByTestsMissedRetest);
            Work {
                id,
                mutant: mutant.clone(),
                selection,
                classic_if_missed,
                // Known once coverage is collected, if it is.
                plan: None,
                // Known once the baseline's runs are finished.
                ran_in_baseline: false,
            }
        })
        .collect_vec();
    report.source_read_mutants = work
        .iter()
        .filter(|w| w.classic_if_missed.is_some())
        .count();
    if report.source_read_mutants > 0 {
        debug!(
            mutants = report.source_read_mutants,
            "schemata.source_read_by_tests.embedded"
        );
    }
    // The selections come first for embedded mutants, so this many cover all of theirs.
    let embedded_selections = work.iter().map(|w| w.selection + 1).max().unwrap_or(0);

    // All jobs share the build directory, so check that the tests pass when that
    // many run at once, before relying on it. Without --jobs, the number is chosen by
    // running increasing numbers of copies at once, which checks the same.
    let embedded_selections = &selections[..embedded_selections];
    // A timed run of the tests in as many copies at once as `--jobs` says.
    let mut jobs_run = None;
    // A scoped run takes the verdict from its map. The verdict holds only at the number
    // of copies it was measured at, so that number caps the workers.
    let map_verdict = map_verdict(scope);
    if let Some(scope) = report.scope.as_mut() {
        scope.front_half.concurrent_baseline = Some(if map_verdict.is_some() {
            Source::FromMap
        } else {
            Source::Run
        });
    }
    let concurrent_passed = if let Some((passed, map_jobs)) = map_verdict {
        let jobs = options.jobs.map_or(map_jobs, |jobs| jobs.min(map_jobs));
        report.test_jobs = jobs.clamp(1, work.len().max(1));
        Some(passed)
    } else if let Some(jobs) = options.jobs {
        report.test_jobs = jobs.clamp(1, work.len().max(1));
        if report.test_jobs > 1 {
            let start = Instant::now();
            let passed = runner.concurrent_baseline(
                embedded_selections,
                &exec,
                report.test_jobs,
                timeouts.test,
            )?;
            jobs_run = Some(Probe {
                jobs: report.test_jobs,
                seconds: start.elapsed().as_secs_f64(),
                passed,
            });
            Some(passed)
        } else {
            None
        }
    } else {
        let max_jobs = jobs::max_jobs(num_cpus::get(), work.len());
        if max_jobs > 1 {
            report.jobs_probe =
                runner.probe_jobs(embedded_selections, &exec, max_jobs, timeouts.test)?;
        }
        report.test_jobs = jobs::chosen(&report.jobs_probe);
        report
            .jobs_probe
            .iter()
            .any(|probe| probe.jobs > 1)
            .then(|| report.jobs_probe.iter().all(|probe| probe.passed))
    };
    report.concurrent_baseline_passed = concurrent_passed;
    if concurrent_passed == Some(false) {
        warn!(
            jobs = report
                .jobs_probe
                .last()
                .map_or(report.test_jobs, |p| p.jobs),
            "Tests fail when several copies run at once in the shared build directory, \
            so they may interfere with each other; testing mutants one at a time"
        );
        report.test_jobs = 1;
    }
    debug!(
        test_jobs = report.test_jobs,
        probed = !report.jobs_probe.is_empty(),
        from_map = map_verdict.is_some(),
        "schemata.jobs.chosen"
    );

    // Processes that ran schema code without the id, like a binary run by a test that
    // cleared its environment, or a build script, ran the unmutated code; so a mutant
    // that's missed might have been caught by them. Those are tested the classic way.
    // A scoped run's narrowed baseline may not run the test that does it, so the map's
    // executables count too, in this run's scratch target directory.
    let scratch_target_dirs = tree_roots(build_dir.path())
        .iter()
        .map(|root| root.join("target"))
        .collect_vec();
    let mut env_cleared = markers.env_cleared_executables()?;
    if let Some(map) = base_map {
        env_cleared.extend(
            map.env_cleared_executables
                .iter()
                .map(|exe| scratch_target_dirs[0].join(exe).to_string()),
        );
    }
    report.env_cleared_executables = env_cleared.into_iter().collect();
    if !report.env_cleared_executables.is_empty() {
        warn!(
            executables = ?report.env_cleared_executables,
            "Some tests run code of the tree without the mutant id, perhaps by clearing the environment; \
            missed mutants will be tested the classic way"
        );
        for item in &mut work {
            item.classic_if_missed
                .get_or_insert(FallbackReason::EnvironmentCleared);
        }
    }

    // Every run so far had no mutant active, including those that chose the jobs.
    let baseline_runs = markers.ran_in_baseline()?;
    for item in &mut work {
        item.ran_in_baseline = baseline_runs.ran.contains(&item.id);
    }
    report.ran_in_baseline_mutants = work.iter().filter(|w| w.ran_in_baseline).count();
    debug!(
        processes = baseline_runs.processes,
        mutants = report.ran_in_baseline_mutants,
        "schemata.baseline.ran"
    );

    // Coverage is collected only now, once the costs it's weighed against are known:
    // how long the tests and the build take, and how many mutants there are.
    let replay_commands = match &exec {
        TestExec::Direct(commands) => Some(commands),
        TestExec::CargoTest => None,
    };
    let collect_coverage = match (&llvm_tools, replay_commands, test_selection.value) {
        (None, _, _) | (_, _, TestSelection::All) => false,
        (Some(_), None, _) => {
            warn!("Coverage-based test selection needs replayed test commands; running all tests");
            false
        }
        (Some(_), Some(_), TestSelection::Coverage) => true,
        // The scoped run's plans need coverage, whatever it costs.
        (Some(_), Some(_), TestSelection::Auto) if options.base_coverage.is_some() => true,
        (Some(_), Some(_), TestSelection::Auto) => {
            let decision = decide(cost_inputs(
                &report,
                work.len(),
                jobs_run.as_ref(),
                embedded_selections.len(),
                &baseline_logs,
            )?);
            decision.trace();
            report.coverage_decision = Some(decision);
            decision.collect
        }
    };
    let collected = match (&llvm_tools, collect_coverage) {
        (Some(tools), true) => {
            let mut summary = SelectionSummary::new(confirm, unobserved_files);
            // Step (c): a scoped run collects only the tests the map can't answer for.
            let wanted = scope.zip(base_map).map(|(scope, map)| {
                move |key: &[String], test: &TestKey| {
                    wanted_test(map, &scope.marked_tests, key, test)
                }
            });
            let collected = collect_in_copy(
                &runner,
                workspace,
                embedded_selections,
                tools,
                &mut summary,
                unobserved_files,
                wanted.as_ref().map(|wanted| wanted as &Wanted),
            )?;
            if let (Some(front_half), Some(collection)) = (
                report.scope.as_mut().map(|scope| &mut scope.front_half),
                summary.collection.as_ref(),
            ) {
                front_half.collected_tests = Some(collection.tests);
            }
            report.test_selection = Some(summary);
            Some(collected)
        }
        _ => None,
    };
    report.write(&output_path);
    let build_roots = tree_roots(build_dir.path());
    let selector = collected
        .as_ref()
        .zip(replay_commands)
        .map(|(collected, commands)| Selector {
            coverage: selection_keys
                .iter()
                .zip(commands)
                .map(|(key, commands)| usable_coverage(collected, key, commands, &build_roots))
                .collect(),
            confirm,
        });
    if let Some(selector) = &selector {
        for item in &mut work {
            let collected_plan = match selector.coverage[item.selection] {
                Some(coverage) => coverage.plan(
                    &item.mutant.source_file.tree_relative_path,
                    item.mutant.span,
                ),
                None => Plan::FullSuite(FullSuiteReason::NoCoverage),
            };
            item.plan = Some(match scope.zip(base_map) {
                Some((scope, map)) => scoped_plan(
                    collected_plan,
                    map,
                    scope.at_map.get(&item.mutant.name(true)).copied(),
                    // Only coverage this run can use names the tests.
                    selector.coverage[item.selection].and(collected.as_deref().and_then(
                        |collected| {
                            collected
                                .iter()
                                .find(|c| c.key == selection_keys[item.selection])
                        },
                    )),
                ),
                None => collected_plan,
            });
        }
        if let Some(summary) = report.test_selection.as_mut() {
            summary.selections_with_coverage = selector.coverage.iter().flatten().count();
            summary.selections_without_coverage =
                selector.coverage.len() - summary.selections_with_coverage;
        }
    }

    if selector.is_some() {
        let plans = work
            .iter()
            .filter_map(|w| w.plan.as_ref())
            .map(|plan| match plan {
                Plan::Selected(_) => "selected",
                Plan::Uncovered => "uncovered",
                Plan::FullSuite(_) => "full_suite",
            })
            .counts();
        debug!(?plans, "schemata.coverage.plan.done");
    }

    // Only a full run that collected coverage writes a map: a cut run's map would look
    // full to its reader.
    let writes_map = options.full_run && collected.as_ref().is_some_and(|c| !c.is_empty());
    // The work is consumed by testing, so each embedded mutant's plan is kept for the
    // map. A mutant that falls back to the classic way leaves it.
    let mut embedded_plans: HashMap<MutantId, (String, Option<Plan>)> = if writes_map {
        work.iter()
            .map(|w| (w.id, (w.mutant.name(true), w.plan.clone())))
            .collect()
    } else {
        HashMap::new()
    };

    console.start_testing_mutants(work.len());
    let tests_start = Instant::now();
    let tested_all = runner.test_embedded(
        work,
        &selections,
        &exec,
        selector.as_ref(),
        timeouts,
        report.test_jobs,
        &known_tests,
        lazy.as_ref().map(|lazy| ScopedChecks { lazy }),
    )?;
    // Every mutant has run, so an executable that ran the tree's code without the id
    // and that the baseline and the map didn't know ran during the mutants.
    report.env_cleared_executables_during_mutants = new_env_cleared(
        &markers,
        &report.env_cleared_executables,
        &scratch_target_dirs,
    )?;
    let mut red_tree = None;
    for tested in tested_all {
        let tested = match tested {
            // In a scoped run a missed mutant waited for that, to go the classic way
            // instead if such an executable appeared.
            Tested::Missed(missed) => runner.finish_missed(
                *missed,
                (!report.env_cleared_executables_during_mutants.is_empty())
                    .then_some(FallbackReason::EnvironmentClearedDuringMutants),
            )?,
            tested => tested,
        };
        match tested {
            Tested::Recorded(mut test) => {
                test.selection_reason = report.selection_reasons.get(&test.name).cloned();
                report.mutant_tests.push(*test);
            }
            Tested::NeedsClassic(id, reason) => {
                embedded_plans.remove(&id);
                embedding.fall_back(id, reason);
            }
            Tested::Red(red) => red_tree = Some(red),
            Tested::Missed(_) => unreachable!("a missed mutant was finished above"),
        }
    }
    if let Some(red) = red_tree {
        red.report();
        runner.write_files(&originals)?;
        drop(build_dir);
        report.record_lazy_baselines(lazy.as_ref());
        report.wall_seconds = start_time.elapsed().as_secs_f64();
        report.write(&output_path);
        return output_mutex
            .into_inner()
            .expect("unlock output dir")
            .finish();
    }
    report.mutant_tests_wall_seconds = tests_start.elapsed().as_secs_f64();
    report.count(&embedding);
    report.lock_waits = report
        .mutant_tests
        .iter()
        .flat_map(|t| t.lock_waits.iter().cloned())
        .counts()
        .into_iter()
        .collect();
    report.unexpected_rebuilds = report.mutant_tests.iter().filter(|t| t.rebuilt).count();
    report.retested_unreached = report.mutant_tests.iter().filter(|t| t.retested).count();
    if let Some(summary) = report.test_selection.as_mut() {
        summary.add_mutant_tests(&report.mutant_tests);
        debug!(
            plans = ?summary.plans,
            full_suite_reasons = ?summary.full_suite_reasons,
            mean_selected_tests = summary.mean_selected_tests,
            mean_total_tests = summary.mean_total_tests,
            confirmations = summary.confirmations,
            verdict_changes = summary.verdict_changes,
            "schemata.coverage.done"
        );
        write_uncovered_list(&output_path, &report.mutant_tests)?;
    }
    if !report.env_cleared_executables_during_mutants.is_empty() {
        warn!(
            executables = ?report.env_cleared_executables_during_mutants,
            "While mutants were tested, some tests ran code of the tree without the mutant id, \
            so some outcomes might be wrong"
        );
    }
    debug!(
        mutants = report.mutant_tests.len(),
        wall_seconds = report.mutant_tests_wall_seconds,
        lock_waits = ?report.lock_waits,
        unexpected_rebuilds = report.unexpected_rebuilds,
        retested_unreached = report.retested_unreached,
        "schemata.mutants.done"
    );
    report.write(&output_path);

    runner.write_files(&originals)?;
    // The build dir holds the unmutated sources now, and the fallback mutants take it.
    let map_tree = if writes_map {
        Some(unmutated_tree(workspace, build_dir.path())?)
    } else {
        None
    };
    let scratch_target_dirs = build_roots
        .iter()
        .map(|root| root.join("target"))
        .collect_vec();
    let fallback = embedding.classic_fallback().cloned().collect_vec();
    let mut output_dir = output_mutex.into_inner().expect("unlock output dir");
    // Embedded mutants were tested with `test_jobs` workers, which might be fewer than
    // `--jobs` if tests interfere with each other.
    let mut workers = report.test_jobs;
    if !fallback.is_empty() {
        debug!(mutants = fallback.len(), "schemata.fallback.start");
        let fallback_start = Instant::now();
        let fallback_workers;
        (output_dir, fallback_workers) = test_mutants_after_baseline(
            fallback,
            workspace,
            output_dir,
            build_dir,
            timeouts,
            &known_tests,
            lazy.as_ref(),
            options,
            console,
        )?;
        workers = max(workers, fallback_workers);
        report.fallback_wall_seconds = fallback_start.elapsed().as_secs_f64();
        debug!(
            wall_seconds = report.fallback_wall_seconds,
            "schemata.fallback.done"
        );
    }
    report.trace_schema_build();
    report.record_lazy_baselines(lazy.as_ref());
    report.record_fallback_time(&embedding, &output_dir.lab_outcome);
    if let (Some(tree), Some(collected)) = (&map_tree, &collected) {
        let confirm_killers: HashMap<MutantId, &FailedTest> = report
            .mutant_tests
            .iter()
            .filter_map(|test| Some((test.id, test.confirm_killer.as_ref()?)))
            .collect();
        let plans: HashMap<&str, (MutantId, &Plan)> = embedded_plans
            .iter()
            .filter_map(|(id, (name, plan))| Some((name.as_str(), (*id, plan.as_ref()?))))
            .collect();
        let mutants = output_dir
            .lab_outcome
            .outcomes
            .iter()
            .filter_map(|outcome| match &outcome.scenario {
                Scenario::Mutant(mutant) => Some((mutant, outcome)),
                Scenario::Baseline => None,
            })
            .map(|(mutant, outcome)| MutantInput {
                mutant,
                key: crate::cargo::cargo_argv(
                    &tests_for_mutant.selection(mutant),
                    Phase::Test,
                    options,
                ),
                tested: match plans.get(mutant.name(true).as_str()) {
                    Some((id, plan)) => TestedBy::Plan {
                        plan,
                        confirm_killer: confirm_killers.get(id).copied(),
                    },
                    None => TestedBy::Classic {
                        summary: outcome.summary(),
                        failed_test: outcome
                            .phase_result(Phase::Test)
                            .and_then(|phase| phase.failed_test.as_ref()),
                    },
                },
            })
            .collect();
        let map = build_map(&MapInputs {
            selections: collected,
            mutants,
            baseline_test_seconds: report.baseline_test_seconds,
            test_timeout_seconds: report.test_timeout_seconds,
            test_jobs: report.test_jobs,
            concurrent_baseline_passed: report.concurrent_baseline_passed,
            env_cleared_executables: &report.env_cleared_executables,
            lab_outcome: &output_dir.lab_outcome,
            options,
            scratch_target_dirs: &scratch_target_dirs,
            tree,
        });
        write_map(&output_path, &map)?;
        let path = output_path.join(COVERAGE_JSON);
        debug!(
            %path,
            selections = map.selections.len(),
            tests = map.selections.iter().map(|s| s.tests.len()).sum::<usize>(),
            functions = map.selections.iter().map(|s| s.functions.len()).sum::<usize>(),
            mutants = map.mutants.len(),
            files = map.files.len(),
            bytes = std::fs::metadata(&path).map_or(0, |m| m.len()),
            "schemata.coverage.map.written"
        );
    }
    report.wall_seconds = start_time.elapsed().as_secs_f64();
    report.write(&output_path);
    debug!(wall_seconds = report.wall_seconds, "schemata.done");
    console.lab_finished(&output_dir.lab_outcome, start_time, workers, options);
    output_dir.finish()
}

/// Test every mutant the classic way, when none are embedded in the schema, through
/// the lab, which runs its own baseline.
///
/// The build directory must already have been restored and dropped.
#[allow(clippy::too_many_arguments)]
fn test_all_classically(
    embedding: &Embedding,
    workspace: &Workspace,
    output_mutex: Mutex<OutputDir>,
    options: &Options,
    console: &Console,
    report: &mut Report,
    start_time: Instant,
    scoped: Option<ScopedClassic>,
) -> Result<LabOutcome> {
    let output_dir = output_mutex.into_inner().expect("unlock output dir");
    let output_path = output_dir.path().to_owned();
    let fallback = embedding.classic_fallback().cloned().collect_vec();
    report.trace_schema_build();
    let lazy = scoped.as_ref().map(|scoped| scoped.lazy);
    let outcome =
        crate::lab::test_mutants(fallback, workspace, output_dir, options, console, scoped);
    report.record_lazy_baselines(lazy);
    if let Ok(lab_outcome) = &outcome {
        report.record_fallback_time(embedding, lab_outcome);
    }
    report.wall_seconds = start_time.elapsed().as_secs_f64();
    report.write(&output_path);
    outcome
}

/// Collect coverage of the unmutated tree for `selections`, recording how it went in
/// `summary`.
///
/// It's collected in a copy of the source tree whose target directory is seeded from
/// the schema's build directory, unless `--seed-target=false`, so that the
/// dependencies are reused and the schema's build is left as it is.
///
/// If coverage can't be collected, this warns and returns none, so that every
/// mutant runs all the tests.
fn collect_in_copy(
    runner: &Runner,
    workspace: &Workspace,
    selections: &[PackageSelection],
    tools: &LlvmTools,
    summary: &mut SelectionSummary,
    unobserved_files: UnobservedFiles,
    wanted: Option<&Wanted>,
) -> Result<Vec<Collected>> {
    debug!(
        selections = selections.len(),
        "schemata.coverage.collect.start"
    );
    let copy_and_collect = || -> Result<(Vec<Collected>, CollectionReport)> {
        let start = Instant::now();
        let options = runner.options;
        let seed = runner
            .build_dir
            .target_dir_for_seeding()
            .filter(|_| options.seed_target);
        let build_dir = match seed {
            Some(seed) => BuildDir::copy_seeded(workspace.root(), &seed, options, runner.console)?,
            None => BuildDir::copy_from(workspace.root(), options, runner.console)?,
        };
        let copy_seconds = start.elapsed().as_secs_f64();
        let coverage_runner = Runner {
            build_dir: &build_dir,
            exclusive: RwLock::new(()),
            ..*runner
        };
        let (collected, mut collection) = collect(
            &coverage_runner,
            selections,
            tools,
            unobserved_files,
            wanted,
        )?;
        collection.copy_seconds = copy_seconds;
        collection.total_seconds += copy_seconds;
        Ok((collected, collection))
    };
    match copy_and_collect() {
        Ok((collected, collection)) => {
            summary.collection = Some(collection);
            Ok(collected)
        }
        Err(err) => {
            crate::interrupt::check_interrupted()?;
            warn!("Could not collect coverage; running all tests for every mutant: {err:#}");
            summary.collection_error = Some(format!("{err:#}"));
            Ok(Vec::new())
        }
    }
}

/// The measured costs that decide whether to collect coverage for `mutants`
/// embedded mutants, once the baseline, which wrote `baseline_logs`, has passed and
/// the number of mutants to test at once is chosen: by probing, or with `--jobs`,
/// timed in `jobs_run`.
fn cost_inputs(
    report: &Report,
    mutants: usize,
    jobs_run: Option<&Probe>,
    selections: usize,
    baseline_logs: &[Utf8PathBuf],
) -> Result<CostInputs> {
    let suite_seconds = report
        .direct_baseline_test_seconds
        .unwrap_or(report.baseline_test_seconds);
    let concurrent = report
        .jobs_probe
        .iter()
        .chain(jobs_run)
        .find(|run| run.jobs == report.test_jobs && run.passed);
    let tests = baseline_logs.iter().try_fold(0, |sum, log| {
        let text = read_to_string(log).with_context(|| format!("read {log}"))?;
        anyhow::Ok(sum + crate::fail_fast::passed_tests(&text))
    })?;
    Ok(CostInputs {
        mutants,
        mutant_seconds: mutant_seconds(concurrent, suite_seconds, selections),
        rebuild_seconds: rebuild_seconds(&report.check_passes, &report.build_passes),
        tests,
        suite_seconds,
        workers: isolated_workers(),
    })
}

/// The coverage collected for the selection with cargo test command line `key`, if
/// its test binaries match `commands`, those replayed for the schema, in the tree
/// named by `roots`.
fn usable_coverage<'a>(
    collected: &'a [Collected],
    key: &[String],
    commands: &[ReplayCommand],
    roots: &[Utf8PathBuf],
) -> Option<&'a coverage::SelectionCoverage> {
    let found = collected.iter().find(|c| c.key == key)?;
    if same_test_binaries(&found.commands, &found.roots, commands, roots) {
        Some(&found.coverage)
    } else {
        warn!(
            ?key,
            "The instrumented build has different test binaries from the schema; running all tests"
        );
        None
    }
}

/// Write `uncovered.txt`, listing the mutants reported missed because no test
/// executes their code, without running tests.
fn write_uncovered_list(output_dir: &Utf8Path, mutant_tests: &[MutantTest]) -> Result<()> {
    let path = output_dir.join("uncovered.txt");
    let mut text = String::new();
    for test in mutant_tests.iter().filter(|t| {
        t.selection.as_ref().is_some_and(|s| s.plan == "uncovered")
            && t.summary == crate::outcome::SummaryOutcome::MissedMutant
    }) {
        text.push_str(&test.name);
        text.push('\n');
    }
    std::fs::write(&path, text).with_context(|| format!("write {path}"))
}

/// The logs of the schema build that was the baseline's build phase.
fn baseline_build_logs(report: &Report) -> &[Utf8PathBuf] {
    report
        .baseline_retry
        .as_ref()
        .and_then(|retry| retry.build_passes.last())
        .or(report.build_passes.last())
        .or(report.check_passes.last())
        .map_or(&[], |pass| &pass.logs)
}

/// After the schema baseline failed with [`Baseline::SchemaChangesBehavior`], leave
/// the files that tests might read (see [`LeaveOut`]) out of the schema, rebuild it,
/// and run the baseline again, recording the retry in `report`.
///
/// Tests read the files' original text then, as they do the classic way, where their
/// mutants are tested. The mutants' ids don't change.
///
/// Returns the new baseline, or `None` if it wasn't run again, because no embedded
/// mutant was left out or none was left embedded.
#[allow(clippy::too_many_arguments)]
fn retry_baseline_without_read_files(
    runner: &Runner,
    embedding: &mut Embedding,
    leave_out: &LeaveOut,
    selections: &[PackageSelection],
    originals: &[(Utf8PathBuf, String)],
    want_direct: bool,
    filters: &[Option<Vec<String>>],
    failed_baseline_seconds: f64,
    report: &mut Report,
) -> Result<Option<Baseline>> {
    let mutants = embedding.leave_out(leave_out);
    report.count(embedding);
    let mut retry = BaselineRetry {
        files: leave_out.files.iter().cloned().collect(),
        packages: leave_out.packages.iter().cloned().collect(),
        mutants,
        failed_baseline_seconds,
        build_passes: Vec::new(),
        build_seconds: 0.0,
        baseline_seconds: 0.0,
        outcome: RetryOutcome::NothingLeftOut,
    };
    let baseline = if mutants == 0 && leave_out.roots.is_empty() {
        None
    } else {
        info!("{}", left_out_message(&retry));
        if embedding.embedded().next().is_some() {
            retry.build_passes = runner.drop_until_clean(
                embedding,
                Phase::Build,
                selections,
                MAX_BUILD_ITERATIONS,
            )?;
            retry.build_seconds = retry.build_passes.iter().map(|p| p.seconds).sum();
            report.count(embedding);
        }
        if embedding.embedded().next().is_none() {
            retry.outcome = RetryOutcome::NothingEmbedded;
            None
        } else {
            // Only the processes of this run say which sites run with no mutant active.
            runner.markers.clear_baseline_runs()?;
            let start = Instant::now();
            let baseline = runner.baseline(selections, originals, want_direct, filters)?;
            retry.baseline_seconds = start.elapsed().as_secs_f64();
            retry.outcome = match &baseline {
                Baseline::Passed { .. } => RetryOutcome::Passed,
                Baseline::SchemaChangesBehavior(_) => RetryOutcome::SchemaChangesBehavior,
                Baseline::Failed(..) => RetryOutcome::Failed,
            };
            Some(baseline)
        }
    };
    debug!(
        files = retry.files.len(),
        packages = ?retry.packages,
        mutants = retry.mutants,
        failed_baseline_secs = retry.failed_baseline_seconds,
        build_secs = retry.build_seconds,
        baseline_secs = retry.baseline_seconds,
        outcome = ?retry.outcome,
        "schemata.baseline.retry"
    );
    report.baseline_retry = Some(retry);
    Ok(baseline)
}

/// Say, in one line, which files are left out of the schema and why.
fn left_out_message(retry: &BaselineRetry) -> String {
    /// Files named in full; the rest are counted.
    const MAX_NAMED: usize = 3;
    let named = retry.files.iter().take(MAX_NAMED).join(", ");
    let files = match retry.files.len().checked_sub(MAX_NAMED) {
        Some(more) if more > 0 => format!("{named} and {more} more"),
        _ => named,
    };
    let packages = if retry.packages.is_empty() {
        String::new()
    } else {
        format!(
            " and in {}, whose crate roots they read,",
            retry.packages.join(", ")
        )
    };
    format!(
        "Tests fail with the schema, perhaps because they read {files}: testing the {mutants} \
        mutants in them{packages} the classic way",
        mutants = retry.mutants,
    )
}

/// Record the outcome of the baseline, made of `phase_results`, in `output_dir`.
///
/// Like the classic baseline's log, its log shows how it was built, with the commands
/// and results from `build_logs` (but not the compiler's messages, which are JSON),
/// and all that the tests printed, from `test_logs`.
fn record_baseline(
    output_dir: &mut OutputDir,
    phase_results: [PhaseResult; 2],
    build_logs: &[Utf8PathBuf],
    test_logs: &[Utf8PathBuf],
) -> Result<ScenarioOutcome> {
    let mut scenario_output = output_dir.start_scenario(&Scenario::Baseline)?;
    for build_log in build_logs {
        let text = read_to_string(build_log).with_context(|| format!("read {build_log}"))?;
        for line in text.lines().filter(|line| line.starts_with("*** ")) {
            writeln!(scenario_output.log_file, "{line}").context("write baseline log")?;
        }
    }
    for test_log in test_logs {
        let text = std::fs::read(test_log).with_context(|| format!("read {test_log}"))?;
        scenario_output
            .log_file
            .write_all(&text)
            .context("write baseline log")?;
    }
    let mut outcome = ScenarioOutcome::new(&scenario_output, Scenario::Baseline);
    for phase_result in phase_results {
        outcome.add_phase_result(phase_result);
    }
    output_dir.add_scenario_outcome(&outcome)?;
    Ok(outcome)
}

/// The distinct package selections that the tests of all the mutants use, those of
/// embedded mutants first.
///
/// The baseline builds and tests all of them, so that the tests of fallback mutants
/// are also known to pass in the unmutated tree, and the timeouts allow for them.
fn distinct_selections(
    embedding: &Embedding,
    tests_for_mutant: &TestsForMutant,
    options: &Options,
) -> Vec<PackageSelection> {
    embedding
        .embedded()
        .map(|(_, m)| m)
        .chain(embedding.fallback().map(|(m, _)| m))
        .map(|m| tests_for_mutant.selection(m))
        .unique_by(|selection| crate::cargo::cargo_argv(selection, Phase::Test, options))
        .collect()
}

/// In a scoped run, the baseline runs only the selected mutants' plan tests, captured
/// and replayed as a full baseline is. A test outside that set that fails for a mutant
/// counts as a kill only once the command it failed in passes with no mutant active:
/// the same replayed command, with the same test filters, so a test that fails only
/// beside another one is caught. That run happens on the command's first such kill
/// and is kept for the rest of the run. If it fails, the tree is red, and the run refuses
/// as a red baseline does.
struct Narrowing<'m> {
    map: &'m CoverageMap,
    /// For each selection, its baseline's test filters, or `None` for a selection the map
    /// has none with the same `cargo test` arguments, whose baseline runs every test.
    filters: Vec<Option<Vec<String>>>,
    /// For each selection, the index of the map's selection with the same arguments.
    map_selections: Vec<Option<usize>>,
}

/// The filter of a narrowed baseline with no plan test: it names no test, so the
/// baseline still captures every test command and runs no test.
const NO_PLAN_TEST: &str = "cargo_mutants::the_narrowed_baseline_names_no_test";

impl<'m> Narrowing<'m> {
    fn new(
        map: &'m CoverageMap,
        scope: &ScopeRecord,
        embedding: &Embedding,
        selections: &[PackageSelection],
        tests_for_mutant: &TestsForMutant,
        options: &Options,
    ) -> Narrowing<'m> {
        let keys = selections
            .iter()
            .map(|s| crate::cargo::cargo_argv(s, Phase::Test, options))
            .collect_vec();
        let map_selections = keys
            .iter()
            .map(|key| map.selections.iter().position(|s| s.key == *key))
            .collect_vec();
        let mut names = vec![BTreeSet::new(); selections.len()];
        let mutants = embedding
            .embedded()
            .map(|(_, m)| m)
            .chain(embedding.fallback().map(|(m, _)| m));
        for mutant in mutants {
            let key =
                crate::cargo::cargo_argv(&tests_for_mutant.selection(mutant), Phase::Test, options);
            let (Some(i), Some(&at_map)) = (
                keys.iter().position(|k| *k == key),
                scope.at_map.get(&mutant.name(true)),
            ) else {
                continue;
            };
            let at_map = &map.mutants[at_map];
            if let (MapPlan::Tests(plan), Some(selection)) = (&at_map.plan, at_map.selection)
                && map_selections[i] == Some(selection)
            {
                let tests = &map.selections[selection].tests;
                names[i].extend(
                    plan.iter()
                        .filter_map(|&test| tests.get(test as usize)?.name.clone()),
                );
            }
        }
        let filters = map_selections
            .iter()
            .zip(names)
            .map(|(map_selection, names)| {
                map_selection.map(|_| {
                    let names = if names.is_empty() {
                        vec![NO_PLAN_TEST.to_owned()]
                    } else {
                        names.into_iter().collect()
                    };
                    std::iter::once("--exact".to_owned()).chain(names).collect()
                })
            })
            .collect();
        Narrowing {
            map,
            filters,
            map_selections,
        }
    }

    /// Each selection's captured `commands` as each mutant runs them: without the
    /// baseline's filters, and idle only when the map lists no test of the command's
    /// binary, because the narrowed baseline runs no test in most binaries. `None` if a
    /// command does not end with its filters.
    fn unfiltered(
        &self,
        commands: &[Vec<ReplayCommand>],
        build_dir: &BuildDir,
    ) -> Option<Vec<Vec<ReplayCommand>>> {
        let roots = tree_roots(build_dir.path());
        commands
            .iter()
            .zip(self.filters.iter().zip(&self.map_selections))
            .map(|(commands, (filters, map_selection))| {
                let (Some(filters), Some(map_selection)) = (filters, map_selection) else {
                    return Some(commands.clone());
                };
                let tests = &self.map.selections[*map_selection].tests;
                commands
                    .iter()
                    .map(|command| {
                        let (package_dir, target) = binary_identity(command, &roots);
                        Some(ReplayCommand {
                            argv: without_test_args(&command.argv, filters)?,
                            idle: !tests.iter().any(|test| {
                                test.package_dir.as_deref() == package_dir && test.target == target
                            }),
                            ..command.clone()
                        })
                    })
                    .collect()
            })
            .collect()
    }

    /// Add to `known_tests` the map's tests that passed alone, for each selection the map
    /// has.
    fn add_known_tests(
        &self,
        known_tests: &mut KnownTestsBySelection,
        selections: &[PackageSelection],
        options: &Options,
    ) {
        add_map_known_tests(known_tests, self.map, selections, options);
    }
}

/// The map's tests that passed alone, as the known tests of each of `selections` the map
/// has.
fn map_known_tests(
    map: &CoverageMap,
    selections: &[PackageSelection],
    options: &Options,
) -> KnownTestsBySelection {
    let mut known_tests = KnownTestsBySelection::default();
    add_map_known_tests(&mut known_tests, map, selections, options);
    known_tests
}

/// Add the map's tests that passed alone to `known_tests`, for each of `selections` the
/// map has.
fn add_map_known_tests(
    known_tests: &mut KnownTestsBySelection,
    map: &CoverageMap,
    selections: &[PackageSelection],
    options: &Options,
) {
    for selection in selections {
        let key = crate::cargo::cargo_argv(selection, Phase::Test, options);
        if let Some(at_map) = map.selections.iter().find(|s| s.key == key) {
            let passed = at_map
                .tests
                .iter()
                .filter(|test| test.result == Isolated::Passed)
                .filter_map(|test| test.name.clone());
            known_tests.add_names(options, key, passed);
        }
    }
}

/// True if coverage is collected for `test` of the selection run by `key`, in a scoped
/// run: a test the map does not list, or one a mark reached. The map answers for the rest.
fn wanted_test(
    map: &CoverageMap,
    marked_tests: &BTreeSet<(usize, u32)>,
    key: &[String],
    test: &TestKey,
) -> bool {
    let Some(selection) = map.selections.iter().position(|s| s.key == key) else {
        return true;
    };
    match map.selections[selection]
        .tests
        .iter()
        .position(|at_map| TestKey::of_map(at_map) == *test)
    {
        None => true,
        Some(index) => {
            u32::try_from(index).is_ok_and(|index| marked_tests.contains(&(selection, index)))
        }
    }
}

/// A scoped run's plan for a mutant: its plan in the map, at index `at_map` of the map's
/// mutants, plus the tests whose coverage, collected in this run, executes it.
///
/// A mutant with no plan in the map, or an `all` plan, and no collected test that
/// executes it runs every test, because a test this run did not collect may reach it.
fn scoped_plan(
    collected_plan: Plan,
    map: &CoverageMap,
    at_map: Option<usize>,
    collected: Option<&Collected>,
) -> Plan {
    let at_map = at_map.map(|index| &map.mutants[index]);
    let from_map = match (at_map.map(|m| (&m.plan, m.selection)), collected) {
        (Some((MapPlan::Tests(tests), Some(selection))), Some(collected)) => {
            let tests = tests
                .iter()
                .filter_map(|&test| map.selections[selection].tests.get(test as usize))
                .filter(|test| test.result == Isolated::Passed)
                .map(TestKey::of_map)
                .collect::<HashSet<_>>();
            Some(
                collected
                    .coverage
                    .tests()
                    .iter()
                    .enumerate()
                    .filter(|(_, run)| {
                        tests.contains(&TestKey::of_case(
                            &collected.commands[run.case.command],
                            &collected.roots,
                            collected.sources[run.case.command].as_deref(),
                            run.case.name.as_deref(),
                        ))
                    })
                    .map(|(index, _)| index)
                    .collect_vec(),
            )
        }
        _ => None,
    };
    match (collected_plan, from_map) {
        (Plan::Selected(selected), Some(from_map)) => {
            Plan::Selected(selected.into_iter().chain(from_map).unique().collect())
        }
        (_, Some(from_map)) if !from_map.is_empty() => Plan::Selected(from_map),
        (Plan::Selected(selected), None) => Plan::Selected(selected),
        // The map's `none`: no test reached it there, and no collected test does here.
        (plan, None) if at_map.is_some_and(|m| m.plan == MapPlan::None) => plan,
        _ => Plan::FullSuite(FullSuiteReason::NoCoverage),
    }
}

/// The executables that ran the tree's code without the mutant id and that none of
/// `known` names, compared relative to the scratch target directories.
fn new_env_cleared(
    markers: &Markers,
    known: &[String],
    scratch_target_dirs: &[Utf8PathBuf],
) -> Result<Vec<String>> {
    let known = known
        .iter()
        .map(|exe| relative_to_any(exe, scratch_target_dirs))
        .collect::<HashSet<_>>();
    Ok(markers
        .env_cleared_executables()?
        .into_iter()
        .filter(|exe| !known.contains(&relative_to_any(exe, scratch_target_dirs)))
        .collect())
}

/// What the schema does with each mutated package.
#[derive(Debug, Default)]
struct PackagePlan {
    /// Crate roots that get the helper module, with their text, by tree-relative path.
    roots: BTreeMap<Utf8PathBuf, String>,
    /// The package of each crate root in `roots`.
    root_packages: BTreeMap<Utf8PathBuf, String>,
    /// Packages none of whose mutants can be embedded, and why.
    fallbacks: HashMap<String, FallbackReason>,
    /// Tree-relative paths, with `/` separators, of files that string literals in
    /// their package name, so that tests might read them as text.
    read_files: BTreeSet<String>,
}

/// Find the crate roots of the mutated packages, the packages that can't have
/// embedded mutants, and the files that tests might read.
///
/// Every target except build scripts gets the helper module, because a mutated file
/// might be included in any of them. Proc-macro packages, and the packages they or
/// build scripts depend on, run at compile time, so can't have embedded mutants.
///
/// Files that tests might read, including crate roots, are embedded like any other,
/// since tests read the same schema text whichever mutant is active; the baseline
/// checks that they pass with it. If they don't, those files are left out of the
/// schema (see [`retry_baseline_without_read_files`]).
fn plan_packages(workspace: &Workspace, mutants: &[Mutant]) -> Result<PackagePlan> {
    let mutated: HashSet<&str> = mutants
        .iter()
        .map(|m| m.source_file.package.name.as_str())
        .collect();
    let mut plan = PackagePlan::default();
    let metadata = workspace.metadata();
    let workspace_root = &metadata.workspace_root;
    let compile_time = compile_time_packages(metadata);
    // The directory of each package that can have embedded mutants.
    let mut package_dirs = Vec::new();
    for package in metadata.workspace_packages() {
        if !mutated.contains(package.name.as_str()) {
            continue;
        }
        if package
            .targets
            .iter()
            .any(|t| t.kind.contains(&TargetKind::ProcMacro))
        {
            plan.fallbacks
                .insert(package.name.to_string(), FallbackReason::ProcMacroCrate);
            continue;
        }
        if compile_time.contains(package.name.as_str()) {
            plan.fallbacks.insert(
                package.name.to_string(),
                FallbackReason::CompileTimeDependency,
            );
            continue;
        }
        for target in &package.targets {
            if target.kind.contains(&TargetKind::CustomBuild) {
                continue;
            }
            let Ok(relative) = target.src_path.strip_prefix(workspace_root) else {
                continue;
            };
            let text = read_to_string(&target.src_path)
                .with_context(|| format!("read crate root {}", target.src_path))?;
            plan.roots.insert(relative.to_owned(), text);
            plan.root_packages
                .insert(relative.to_owned(), package.name.to_string());
        }
        package_dirs.push(
            package
                .manifest_path
                .parent()
                .expect("manifest has a parent directory"),
        );
    }
    // A test in one package might read the source of another. Crate roots without
    // mutants are listed too, since they get the helper module.
    let candidates: BTreeSet<String> = mutants
        .iter()
        .map(|m| m.source_file.tree_relative_path.to_slash_path())
        .chain(plan.roots.keys().map(|root| root.to_slash_path()))
        .collect();
    for package_dir in package_dirs {
        let relative_dir = package_dir
            .strip_prefix(workspace_root)
            .unwrap_or(package_dir)
            .to_slash_path();
        plan.read_files.extend(named_files(
            &rust_sources(package_dir, workspace_root)?,
            &relative_dir,
            &candidates,
        ));
    }
    Ok(plan)
}

/// Names of the workspace packages whose code can run at compile time, where the
/// schema's mutant id can't be seen: the dependencies of build scripts and of
/// proc-macros in the workspace, and their dependencies in turn.
///
/// This uses the dependencies declared by workspace packages, since the metadata is
/// read without the resolved graph; a workspace package can't be reached through a
/// package from outside the workspace.
pub(crate) fn compile_time_packages(metadata: &cargo_metadata::Metadata) -> HashSet<String> {
    let packages: HashMap<&str, &cargo_metadata::Package> = metadata
        .workspace_packages()
        .into_iter()
        .map(|package| (package.name.as_str(), package))
        .collect();
    let mut queue = Vec::new();
    for package in packages.values() {
        let proc_macro = package
            .targets
            .iter()
            .any(|t| t.kind.contains(&TargetKind::ProcMacro));
        queue.extend(
            package
                .dependencies
                .iter()
                .filter(|dep| {
                    dep.kind == DependencyKind::Build
                        || (proc_macro && dep.kind == DependencyKind::Normal)
                })
                .map(|dep| dep.name.as_str()),
        );
    }
    let mut found = HashSet::new();
    while let Some(name) = queue.pop() {
        let Some(package) = packages.get(name) else {
            continue; // Not in the workspace, so not mutated.
        };
        if found.insert(name.to_owned()) {
            queue.extend(
                package
                    .dependencies
                    .iter()
                    .filter(|dep| dep.kind != DependencyKind::Development)
                    .map(|dep| dep.name.as_str()),
            );
        }
    }
    found
}

/// The tree of the workspace packages' crate roots, read from `build_dir`, a copy of the
/// workspace that holds its unmutated sources.
///
/// A file `syn` can't parse leaves the map without paths or files rather than failing a
/// run whose mutants are all tested: a reader then runs every mutant.
fn unmutated_tree(workspace: &Workspace, build_dir: &Utf8Path) -> Result<Tree> {
    let metadata = workspace.metadata();
    let workspace_root = &metadata.workspace_root;
    let mut sources = BTreeMap::new();
    let mut crates = Vec::new();
    for package in metadata.workspace_packages() {
        let package_dir = package
            .manifest_path
            .parent()
            .expect("manifest has a parent directory");
        let Ok(relative_dir) = package_dir.strip_prefix(workspace_root) else {
            continue;
        };
        for (path, text) in rust_sources(&build_dir.join(relative_dir), build_dir)? {
            sources.insert(Utf8PathBuf::from(path), text);
        }
        for target in &package.targets {
            let Ok(root) = target.src_path.strip_prefix(workspace_root) else {
                continue;
            };
            crates.push(CrateRoot {
                name: target.name.replace('-', "_"),
                root: Utf8PathBuf::from(root.to_slash_path()),
                package_dir: Utf8PathBuf::from(relative_dir.to_slash_path()),
                build_script: target.kind.contains(&TargetKind::CustomBuild),
                proc_macro: target.kind.contains(&TargetKind::ProcMacro),
            });
        }
    }
    match Tree::parse(sources.into_iter().collect(), &crates, &BTreeSet::new()) {
        Ok(tree) => Ok(tree),
        Err(input) => {
            warn!(
                ?input,
                "A source file can't be parsed, so the coverage map names no files or paths"
            );
            Ok(Tree::parse(Vec::new(), &[], &BTreeSet::new()).expect("an empty tree parses"))
        }
    }
}

/// Read the Rust source files under `dir`, skipping hidden and `target` directories,
/// returning their paths relative to `root`, with `/` separators, and their text.
pub(crate) fn rust_sources(dir: &Utf8Path, root: &Utf8Path) -> Result<Vec<(String, String)>> {
    let mut sources = Vec::new();
    let walk = ignore::WalkBuilder::new(dir)
        .standard_filters(false)
        .hidden(true)
        .filter_entry(|entry| entry.file_name() != "target")
        .build();
    for entry in walk {
        let entry = entry?;
        let Some(path) = Utf8Path::from_path(entry.path()) else {
            continue;
        };
        if path.extension() != Some("rs") || !entry.file_type().is_some_and(|t| t.is_file()) {
            continue;
        }
        // Files that aren't UTF-8 can't be Rust source.
        if let Ok(text) = read_to_string(path) {
            let relative = path.strip_prefix(root).unwrap_or(path);
            sources.push((relative.to_slash_path(), text));
        }
    }
    Ok(sources)
}

#[cfg(test)]
mod test {
    use clap::CommandFactory;

    use super::*;
    use crate::Args;

    #[test]
    fn schemata_and_test_selection_options_are_shown_in_help() {
        let command = Args::command();
        for id in ["schemata", "no_schemata", "test_selection"] {
            let arg = command
                .get_arguments()
                .find(|arg| arg.get_id() == id)
                .expect("argument exists");
            assert!(!arg.is_hide_set(), "{id} is hidden");
        }
    }

    #[test]
    fn enabled_is_true_by_default() {
        assert!(enabled(&Options::from_arg_strs(["mutants"])).unwrap());
    }

    #[test]
    fn enabled_is_false_with_no_schemata() {
        assert!(!enabled(&Options::from_arg_strs(["mutants", "--no-schemata"])).unwrap());
        assert!(
            !enabled(&Options::from_arg_strs_and_config(
                ["mutants"],
                "schemata = false"
            ))
            .unwrap()
        );
    }

    /// Every option that schemata don't support, as given on the command line.
    const UNSUPPORTED_OPTIONS: [&str; 4] = [
        "--test-tool=nextest",
        "--in-place",
        "--check",
        "--baseline=skip",
    ];

    #[test]
    fn enabled_is_false_without_error_for_unsupported_options_by_default() {
        for option in UNSUPPORTED_OPTIONS {
            let options = Options::from_arg_strs(["mutants", option]);
            assert_eq!(unsupported_option(&options), Some(option));
            assert!(!enabled(&options).unwrap(), "{option}");
            let options = Options::from_arg_strs_and_config(["mutants", option], "schemata = true");
            assert!(
                !enabled(&options).unwrap(),
                "{option} with schemata in config"
            );
        }
    }

    #[test]
    fn enabled_is_an_error_for_schemata_on_command_line_with_unsupported_options() {
        for option in UNSUPPORTED_OPTIONS {
            let err = enabled(&Options::from_arg_strs(["mutants", "--schemata", option]))
                .unwrap_err()
                .to_string();
            assert_eq!(err, format!("--schemata can't be used with {option}"));
        }
    }

    #[test]
    fn enabled_is_an_error_for_test_selection_coverage_on_command_line_without_schemata() {
        let err = enabled(&Options::from_arg_strs([
            "mutants",
            "--no-schemata",
            "--test-selection=coverage",
        ]))
        .unwrap_err();
        assert_eq!(
            err.to_string(),
            "--test-selection=coverage requires --schemata"
        );
        let err = enabled(&Options::from_arg_strs([
            "mutants",
            "--in-place",
            "--test-selection=coverage",
        ]))
        .unwrap_err();
        assert_eq!(
            err.to_string(),
            "--test-selection=coverage requires --schemata, which can't be used with --in-place"
        );
        // A default or configured selection doesn't stop classic testing.
        for options in [
            Options::from_arg_strs(["mutants", "--no-schemata"]),
            Options::from_arg_strs_and_config(
                ["mutants", "--no-schemata"],
                r#"test_selection = "coverage""#,
            ),
        ] {
            assert!(!enabled(&options).unwrap());
        }
    }

    #[test]
    fn left_out_message_names_three_files_and_the_packages_whose_crate_roots_are_read() {
        let retry = BaselineRetry {
            files: ["a.rs", "b.rs", "c.rs", "d.rs", "e.rs"]
                .map(String::from)
                .into(),
            packages: vec!["p".to_owned()],
            mutants: 12,
            failed_baseline_seconds: 0.0,
            build_passes: Vec::new(),
            build_seconds: 0.0,
            baseline_seconds: 0.0,
            outcome: RetryOutcome::Passed,
        };
        assert_eq!(
            left_out_message(&retry),
            "Tests fail with the schema, perhaps because they read a.rs, b.rs, c.rs and 2 more: \
            testing the 12 mutants in them and in p, whose crate roots they read, the classic way"
        );
    }

    /// Look up environment variables in `vars`.
    fn env_vars<'a>(vars: &'a [(&'a str, &'a str)]) -> impl Fn(&str) -> Option<String> + 'a {
        move |name| {
            vars.iter()
                .find(|(n, _)| *n == name)
                .map(|(_, v)| (*v).to_owned())
        }
    }

    const DEFAULT_ENV_SETTINGS: EnvSettings = EnvSettings {
        check_phase: Phase::Build,
        direct: true,
        dropped: Dropped::Unviable,
        stop_after_build: false,
        confirm: Confirm::Reached,
        unobserved_files: UnobservedFiles::FullSuite,
    };

    #[test]
    fn env_settings_parse_defaults_to_build_phase_direct_replay_unviable_dropped_and_no_stop() {
        assert_eq!(EnvSettings::parse(env_vars(&[])), DEFAULT_ENV_SETTINGS);
        assert_eq!(
            EnvSettings::parse(env_vars(&[
                (CHECK_PHASE_ENV, "build"),
                (EXEC_ENV, "direct"),
                (DROPPED_ENV, "unviable"),
            ])),
            DEFAULT_ENV_SETTINGS
        );
        assert_eq!(
            EnvSettings::parse(env_vars(&[
                (CHECK_PHASE_ENV, "bogus"),
                (EXEC_ENV, "bogus"),
                (DROPPED_ENV, "bogus"),
                (STOP_AFTER_ENV, "bogus"),
                (coverage::CONFIRM_ENV, "bogus"),
                (coverage::UNOBSERVED_FILES_ENV, "bogus"),
            ])),
            DEFAULT_ENV_SETTINGS
        );
    }

    #[test]
    fn env_settings_parse_accepts_every_non_default_value() {
        assert_eq!(
            EnvSettings::parse(env_vars(&[
                (CHECK_PHASE_ENV, "check"),
                (EXEC_ENV, "cargo"),
                (DROPPED_ENV, "classic"),
                (STOP_AFTER_ENV, "build"),
                (coverage::CONFIRM_ENV, "passed"),
                (coverage::UNOBSERVED_FILES_ENV, "uncovered"),
            ])),
            EnvSettings {
                check_phase: Phase::Check,
                direct: false,
                dropped: Dropped::Classic,
                stop_after_build: true,
                confirm: Confirm::Passed,
                unobserved_files: UnobservedFiles::Uncovered,
            }
        );
    }

    #[test]
    fn a_scoped_run_takes_the_map_s_concurrent_verdict_only_when_no_test_changed() {
        let mut map = CoverageMap::empty();
        map.concurrent_baseline_passed = Some(true);
        map.test_jobs = 4;
        let record = |tests_changed: bool| ScopeRecord {
            map: "coverage.json".into(),
            full_input: None,
            reasons: HashMap::new(),
            method_callers: None,
            base: Some(map.clone()),
            at_map: HashMap::new(),
            marked_tests: BTreeSet::new(),
            tests_changed,
        };
        assert_eq!(map_verdict(Some(&record(false))), Some((true, 4)));
        // A test the map's run never ran may interfere with its own copies.
        assert_eq!(map_verdict(Some(&record(true))), None);
        assert_eq!(map_verdict(None), None);
    }

    // the integration test of this count reaches it through a child process that the
    // mutant id does not reach, so only an in-process test catches its mutant quickly
    #[test]
    fn a_scoped_report_counts_the_commands_run_to_prove_a_killer() {
        let record = ScopeRecord {
            map: "coverage.json".into(),
            full_input: None,
            reasons: HashMap::new(),
            method_callers: None,
            base: None,
            at_map: HashMap::new(),
            marked_tests: BTreeSet::new(),
            tests_changed: true,
        };
        let mut report = Report {
            scope: Some(record.report()),
            ..Report::default()
        };
        let lazy = LazyBaselines::new([]);
        let command = ["cargo".to_owned(), "test".to_owned()];
        lazy.prove(None, &command, || Ok(true)).unwrap();
        report.record_lazy_baselines(Some(&lazy));
        assert_eq!(report.scope.unwrap().front_half.lazy_baselines, 1);
    }
}
