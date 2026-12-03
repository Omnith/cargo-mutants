// Copyright 2026 Martin Pool

//! The coverage map: what a run that collected coverage learned, kept on disk so that a
//! later run given a diff can select the mutants the diff can affect (see `crate::scope`).
//!
//! The map holds a hash of each line of each file it names, so a reader maps the map's
//! lines onto its own tree without the commit the map came from.

#![warn(clippy::pedantic)]

use std::collections::{BTreeMap, HashMap};
use std::fmt;

use camino::{Utf8Path, Utf8PathBuf};
use clap::ArgMatches;
use serde::{Deserialize, Serialize};

use super::collect::Collected;
use super::{FullSuiteReason, Isolated, Plan, binary_identity};
use crate::outcome::{FailedTest, LabOutcome, SummaryOutcome};
use crate::schemata::replay::ReplayCommand;
use crate::scope::tree::Tree;
use crate::span::Span;
use crate::{Mutant, Options, Result};

/// The map version this cargo-mutants writes. A change to any field of the map's types
/// bumps it. A reader runs every mutant on a map of another version.
pub(crate) const MAP_VERSION: u32 = 1;

/// The map's file name in `mutants.out`.
pub(crate) const COVERAGE_JSON: &str = "coverage.json";

/// What one run that collected coverage learned, written to `mutants.out/coverage.json`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct CoverageMap {
    /// [`MAP_VERSION`] when written. A reader refuses any other.
    pub version: u32,
    pub cargo_mutants_version: String,
    /// The commit cargo-mutants was built from, if its source had `.git`.
    pub cargo_mutants_commit: Option<String>,
    /// The arguments that shape the mutants and the tests, one form each, package
    /// selection excluded (see [`shaping_arguments`]).
    pub arguments: Vec<String>,
    /// The names of the packages the run resolved, sorted. Two spellings of one package
    /// set compare equal.
    pub packages: Vec<String>,
    /// FNV-1a 64 of the configuration file the run loaded, as 16 hex digits.
    pub config_hash: Option<String>,
    pub machine: Machine,
    pub baseline_test_seconds: f64,
    pub test_timeout_seconds: Option<f64>,
    pub test_jobs: usize,
    pub concurrent_baseline_passed: Option<bool>,
    /// Executables that ran schema code without the mutant id, relative to the scratch
    /// target directory when they are under it, so that they compare across runs.
    pub env_cleared_executables: Vec<String>,
    pub outcomes: OutcomeCounts,
    /// For every file the tree indexes (`crate::scope::Tree`), by its path from the tree
    /// root with `/` separators.
    pub files: BTreeMap<String, MappedFile>,
    pub selections: Vec<MapSelection>,
    pub mutants: Vec<MapMutant>,
}

/// The machine a map was collected on, so that a reader can say when its own differs.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Machine {
    pub os: String,
    pub arch: String,
    pub logical_cpus: usize,
}

/// How many mutants of the run had each outcome.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct OutcomeCounts {
    pub caught: usize,
    pub missed: usize,
    pub timeout: usize,
    pub unviable: usize,
    pub success: usize,
}

/// One file as the map saw it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct MappedFile {
    /// [`line_hashes`] of its text.
    pub lines: Vec<String>,
}

/// The tests of one package selection, and the functions they executed.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct MapSelection {
    /// The selection's `cargo test` argv, which identifies it.
    pub key: Vec<String>,
    /// Coverage saw every test that could reach a function: no doctest ran, every test
    /// left a profile, every mutant's file was observed, and every confirm-path killer was
    /// among the tests coverage linked to the mutant it killed. A mark that reaches no test
    /// of an incomplete selection runs every mutant.
    pub complete: bool,
    pub tests: Vec<MapTest>,
    pub functions: Vec<MapFunction>,
}

/// One test, identified so that it is the same test in another build.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct MapTest {
    /// Its package's directory from the tree root, if the test command named one.
    pub package_dir: Option<String>,
    /// Its test binary's file name without the hash.
    pub target: String,
    /// The source path of the binary's target from its package's directory, as cargo's
    /// artifact messages give it, such as `src/lib.rs` or `tests/it.rs`. A library's and
    /// a binary's unit tests have one binary name, so this tells them apart. It also
    /// gives the target's kind.
    pub source: Option<String>,
    /// Its full name, or `None` for a binary that lists no tests and runs as a whole.
    pub name: Option<String>,
    pub seconds: f64,
    pub result: Isolated,
}

/// What identifies a test across builds: [`MapTest`] without its run.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub(crate) struct TestKey {
    pub package_dir: Option<String>,
    pub target: String,
    pub source: Option<String>,
    pub name: Option<String>,
}

impl TestKey {
    /// The test `name` of `command`, whose binary's target has `source`, in a tree named
    /// by `roots` (see `tree_roots`).
    pub(crate) fn of_case(
        command: &ReplayCommand,
        roots: &[Utf8PathBuf],
        source: Option<&Utf8Path>,
        name: Option<&str>,
    ) -> TestKey {
        let (package_dir, target) = binary_identity(command, roots);
        let source = source.map(|source| {
            let package_root = command
                .env
                .iter()
                .find(|(key, _)| key == "CARGO_MANIFEST_DIR")
                .map(|(_, dir)| Utf8Path::new(dir));
            package_root
                .and_then(|root| source.strip_prefix(root).ok())
                .unwrap_or(source)
                .as_str()
                .replace('\\', "/")
        });
        TestKey {
            package_dir: package_dir.map(str::to_owned),
            target: target.to_owned(),
            source,
            name: name.map(str::to_owned),
        }
    }

    /// The key of a map's test.
    pub(crate) fn of_map(test: &MapTest) -> TestKey {
        TestKey {
            package_dir: test.package_dir.clone(),
            target: test.target.clone(),
            source: test.source.clone(),
            name: test.name.clone(),
        }
    }
}

/// One instrumented function, where its code is, and which tests executed it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct MapFunction {
    /// One mangled name of it, as in profiles. Monomorphizations with one path and one
    /// set of extents share a record.
    pub name: String,
    pub extents: Vec<MapExtent>,
    /// `<file>: <path in file>` of the innermost `syn` function that holds its first
    /// extent, or `None` for code no `syn` function holds, such as a macro's.
    pub path: Option<String>,
    /// Indexes into the selection's tests.
    pub tests: Vec<u32>,
}

/// The extent of a function's code in one file: from its first region's start to its
/// last region's end.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct MapExtent {
    pub file: String,
    pub span: Span,
}

/// One mutant, found again by its file, its position and its description.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct MapMutant {
    pub file: String,
    pub span: Span,
    /// Its name without the file and position, such as `replace + with - in add`.
    pub description: String,
    /// Index of its package selection, if the run collected coverage for it.
    pub selection: Option<usize>,
    pub plan: MapPlan,
}

/// Which tests a mutant's outcome rests on.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum MapPlan {
    /// These tests, as indexes into its selection's tests: those that executed its code,
    /// or the test that first failed for it, and any test that caught it when the full
    /// suite confirmed it.
    Tests(Vec<u32>),
    /// Any test might reach it: a mutant that ran the full suite and that no test is known
    /// to have caught.
    All,
    /// No test is known to reach it: a mutant proven unviable, or one whose code no test
    /// executed.
    None,
}

/// Why a map can't be read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum MapError {
    Read(String),
    Json(String),
    /// The map has no numeric `version`, so nothing says how to read it.
    NoVersion,
}

/// What reading a map found.
#[derive(Debug, Clone, PartialEq)]
#[expect(
    clippy::large_enum_variant,
    reason = "a run reads one map, once, so a box saves nothing"
)]
pub(crate) enum MapRead {
    /// A map that this cargo-mutants version wrote.
    Map(CoverageMap),
    /// A map of another map version, or one that another cargo-mutants version wrote.
    /// Its other fields are not read, because they may not parse. A scoped run on it runs
    /// every mutant (`version_differs`).
    OtherVersion {
        version: u64,
        cargo_mutants_version: Option<String>,
    },
}

impl fmt::Display for MapError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            MapError::Read(err) => write!(f, "can't read coverage map: {err}"),
            MapError::Json(err) => write!(f, "can't parse coverage map: {err}"),
            MapError::NoVersion => {
                f.write_str("coverage map has no numeric version, so it can't be read")
            }
        }
    }
}

impl std::error::Error for MapError {}

/// The FNV-1a 64 offset basis, from the FNV specification
/// (<https://datatracker.ietf.org/doc/draft-eastlake-fnv/>).
const FNV64_OFFSET_BASIS: u64 = 0xcbf2_9ce4_8422_2325;

/// The FNV 64 prime, 2^40 + 2^8 + 0xb3, from the same specification.
const FNV64_PRIME: u64 = 0x0000_0100_0000_01b3;

/// FNV-1a 64 of `bytes`.
///
/// A fixed, published hash, so a map's line hashes compare across builds, platforms and
/// Rust versions, which `std`'s hasher does not promise.
pub(crate) fn fnv1a64(bytes: &[u8]) -> u64 {
    bytes.iter().fold(FNV64_OFFSET_BASIS, |hash, &byte| {
        (hash ^ u64::from(byte)).wrapping_mul(FNV64_PRIME)
    })
}

/// One hash per line of `text`, as 16 lowercase hex digits of [`fnv1a64`] of the line
/// without its line ending, so a file checked out with CRLF hashes as with LF.
pub(crate) fn line_hashes(text: &str) -> Vec<String> {
    text.lines()
        .map(|line| format!("{:016x}", fnv1a64(line.as_bytes())))
        .collect()
}

/// Read a map. Its `version` and `cargo_mutants_version` are read first, and a map where
/// either differs from this build's is returned unread. Only unreadable JSON or a missing
/// `version` is an error.
pub(crate) fn read_map(path: &Utf8Path) -> Result<MapRead, MapError> {
    let text =
        std::fs::read_to_string(path).map_err(|err| MapError::Read(format!("{path}: {err}")))?;
    let value: serde_json::Value =
        serde_json::from_str(&text).map_err(|err| MapError::Json(format!("{path}: {err}")))?;
    let version = value
        .get("version")
        .and_then(serde_json::Value::as_u64)
        .ok_or(MapError::NoVersion)?;
    let cargo_mutants_version = value
        .get("cargo_mutants_version")
        .and_then(serde_json::Value::as_str);
    if version != u64::from(MAP_VERSION) || cargo_mutants_version != Some(crate::VERSION) {
        return Ok(MapRead::OtherVersion {
            version,
            cargo_mutants_version: cargo_mutants_version.map(str::to_owned),
        });
    }
    serde_json::from_value(value)
        .map(MapRead::Map)
        .map_err(|err| MapError::Json(format!("{path}: {err}")))
}

/// Write a map atomically, so a reader never sees half of one.
pub(crate) fn write_map(dir: &Utf8Path, map: &CoverageMap) -> Result<()> {
    crate::output::replace_json_file(dir, COVERAGE_JSON, map)
}

/// The state of a full run that collected coverage, which [`build_map`] writes down.
pub(crate) struct MapInputs<'a> {
    /// The coverage collected for each package selection.
    pub selections: &'a [Collected],
    /// Every mutant the run tested.
    pub mutants: Vec<MutantInput<'a>>,
    pub baseline_test_seconds: f64,
    pub test_timeout_seconds: Option<f64>,
    pub test_jobs: usize,
    pub concurrent_baseline_passed: Option<bool>,
    /// Executables that ran schema code without the mutant id, as absolute paths.
    pub env_cleared_executables: &'a [String],
    pub lab_outcome: &'a LabOutcome,
    /// The run's options, which hold its shaping arguments, its packages and the hash
    /// of its configuration file.
    pub options: &'a Options,
    /// The paths of the scratch target directory the tests ran from (see
    /// `tree_roots`), which env-cleared executables are recorded relative to.
    pub scratch_target_dirs: &'a [Utf8PathBuf],
    /// The tree's unmutated sources.
    pub tree: &'a Tree,
}

/// One mutant the run tested, as [`build_map`] needs it.
pub(crate) struct MutantInput<'a> {
    pub mutant: &'a Mutant,
    /// The `cargo test` argv of its package selection.
    pub key: Vec<String>,
    pub tested: TestedBy<'a>,
}

/// How a mutant was tested, which decides which tests its outcome rests on.
pub(crate) enum TestedBy<'a> {
    /// Embedded in the schema and tested by its coverage plan.
    Plan {
        plan: &'a Plan,
        /// The test that failed first when the full suite confirmed the mutant, if
        /// the confirmation caught it.
        confirm_killer: Option<&'a FailedTest>,
    },
    /// Tested the classic way, with the full suite.
    Classic {
        summary: SummaryOutcome,
        /// The test that failed first, if one did and the log names it.
        failed_test: Option<&'a FailedTest>,
    },
}

/// The map of a full run that collected coverage.
pub(crate) fn build_map(inputs: &MapInputs<'_>) -> CoverageMap {
    let MapInputs {
        selections,
        mutants,
        baseline_test_seconds,
        test_timeout_seconds,
        test_jobs,
        concurrent_baseline_passed,
        env_cleared_executables,
        lab_outcome,
        options,
        scratch_target_dirs,
        tree,
    } = inputs;
    let files = tree
        .files()
        .map(|(path, text)| {
            (
                path.as_str().to_owned(),
                MappedFile {
                    lines: line_hashes(text),
                },
            )
        })
        .collect();
    let mut map_selections = selections
        .iter()
        .map(|selection| map_selection(selection, tree))
        .collect::<Vec<_>>();
    let mutants = mutants
        .iter()
        .map(|input| {
            let mutant = input.mutant;
            let selection = selections.iter().position(|s| s.key == input.key);
            let plan = map_plan(&input.tested, selection.map(|i| &mut map_selections[i]));
            let mutant = MapMutant {
                file: mutant.source_file.tree_relative_slashes(),
                span: mutant.span,
                description: description(mutant),
                selection,
                plan,
            };
            if let (Some(selection), MapPlan::Tests(tests)) = (selection, &mutant.plan) {
                link_plan_tests(&mut map_selections[selection], &mutant, tests);
            }
            mutant
        })
        .collect();
    CoverageMap {
        version: MAP_VERSION,
        cargo_mutants_version: crate::VERSION.to_owned(),
        cargo_mutants_commit: option_env!("CARGO_MUTANTS_COMMIT").map(str::to_owned),
        arguments: options.shaping_arguments.clone(),
        packages: options.packages.clone(),
        config_hash: options.config_hash.clone(),
        machine: Machine {
            os: std::env::consts::OS.to_owned(),
            arch: std::env::consts::ARCH.to_owned(),
            logical_cpus: num_cpus::get(),
        },
        baseline_test_seconds: *baseline_test_seconds,
        test_timeout_seconds: *test_timeout_seconds,
        test_jobs: *test_jobs,
        concurrent_baseline_passed: *concurrent_baseline_passed,
        env_cleared_executables: env_cleared_executables
            .iter()
            .map(|exe| relative_to_any(exe, scratch_target_dirs))
            .collect(),
        outcomes: OutcomeCounts {
            caught: lab_outcome.caught,
            missed: lab_outcome.missed,
            timeout: lab_outcome.timeout,
            unviable: lab_outcome.unviable,
            success: lab_outcome.success,
        },
        files,
        selections: map_selections,
        mutants,
    }
}

/// The tests a mutant's outcome rests on, as indexes into the tests of `selection`, its
/// package selection if coverage was collected for it. A plan that coverage did not
/// fully see marks `selection` incomplete.
fn map_plan(tested: &TestedBy<'_>, mut selection: Option<&mut MapSelection>) -> MapPlan {
    let index_of = |selection: &Option<&mut MapSelection>, failed: &FailedTest| {
        selection
            .as_ref()
            .and_then(|selection| test_index(&selection.tests, failed))
    };
    match tested {
        TestedBy::Plan {
            plan,
            confirm_killer,
        } => {
            if matches!(plan, Plan::FullSuite(FullSuiteReason::FileNotObserved))
                && let Some(selection) = selection.as_mut()
            {
                selection.complete = false;
            }
            let mut tests = match plan {
                Plan::Selected(tests) => tests
                    .iter()
                    .map(|i| u32::try_from(*i).expect("test count fits in u32"))
                    .collect::<Vec<_>>(),
                Plan::Uncovered => Vec::new(),
                Plan::FullSuite(_) => return MapPlan::All,
            };
            if let Some(killer) = confirm_killer {
                let index = index_of(&selection, killer);
                if index.is_none_or(|index| !tests.contains(&index)) {
                    // Coverage didn't link the killer to the mutant it killed.
                    if let Some(selection) = selection.as_mut() {
                        selection.complete = false;
                    }
                }
                match index {
                    Some(index) if !tests.contains(&index) => tests.push(index),
                    Some(_) => {}
                    // The outcome rests on a test the map can't name.
                    None => return MapPlan::All,
                }
            }
            if tests.is_empty() {
                MapPlan::None
            } else {
                MapPlan::Tests(tests)
            }
        }
        TestedBy::Classic {
            summary,
            failed_test,
        } => match summary {
            SummaryOutcome::Unviable => MapPlan::None,
            SummaryOutcome::CaughtMutant => failed_test
                .and_then(|failed| index_of(&selection, failed))
                .map_or(MapPlan::All, |index| MapPlan::Tests(vec![index])),
            _ => MapPlan::All,
        },
    }
}

/// Add `tests`, a plan of `mutant`, to each function of `selection` whose extents overlap
/// the mutant's lines.
///
/// A plan's test executed the mutant's code, even where coverage could not see it, such
/// as a killer that ran the code in a child process whose environment it cleared. A
/// change elsewhere in the function must still reach that test.
fn link_plan_tests(selection: &mut MapSelection, mutant: &MapMutant, tests: &[u32]) {
    let overlaps = |extent: &MapExtent| {
        extent.file == mutant.file
            && extent.span.start.line <= mutant.span.end.line
            && extent.span.end.line >= mutant.span.start.line
    };
    for function in &mut selection.functions {
        if function.extents.iter().any(overlaps) {
            function.tests.extend_from_slice(tests);
            function.tests.sort_unstable();
            function.tests.dedup();
        }
    }
}

/// The index of the one test of `tests` that `failed` names: by target and name, and
/// by source when `failed` knows it.
fn test_index(tests: &[MapTest], failed: &FailedTest) -> Option<u32> {
    let mut matching = tests.iter().enumerate().filter(|(_, test)| {
        test.target == failed.target
            && test.name.as_deref() == Some(failed.name.as_str())
            && (failed.source.is_none() || test.source == failed.source)
    });
    match (matching.next(), matching.next()) {
        (Some((index, _)), None) => Some(u32::try_from(index).expect("test count fits in u32")),
        _ => None,
    }
}

/// One selection's tests and functions as the map records them.
fn map_selection(selection: &Collected, tree: &Tree) -> MapSelection {
    let tests = selection
        .coverage
        .tests()
        .iter()
        .map(|run| {
            let command = &selection.commands[run.case.command];
            let key = TestKey::of_case(
                command,
                &selection.roots,
                selection.sources[run.case.command].as_deref(),
                run.case.name.as_deref(),
            );
            MapTest {
                package_dir: key.package_dir,
                target: key.target,
                source: key.source,
                name: key.name,
                seconds: run.seconds,
                result: run.result,
            }
        })
        .collect();
    // Monomorphizations of one function have one path and one set of extents, and
    // become one record.
    let mut functions: Vec<MapFunction> = Vec::new();
    let mut by_place: HashMap<(Option<String>, Vec<Place>), usize> = HashMap::new();
    for (name, extents, executed_by) in selection.coverage.functions() {
        let Some((first_file, first_span)) = extents.first() else {
            continue;
        };
        let path = tree
            .function_at(first_file, first_span.start.line)
            .map(|function| format!("{}: {}", function.file, function.path));
        let extents = extents
            .iter()
            .map(|(file, span)| MapExtent {
                file: file.as_str().to_owned(),
                span: *span,
            })
            .collect::<Vec<_>>();
        let place = extents
            .iter()
            .map(|extent| {
                let Span { start, end } = extent.span;
                (
                    extent.file.clone(),
                    (start.line, start.column),
                    (end.line, end.column),
                )
            })
            .collect();
        let index = *by_place.entry((path.clone(), place)).or_insert_with(|| {
            functions.push(MapFunction {
                name: name.to_owned(),
                extents,
                path,
                tests: Vec::new(),
            });
            functions.len() - 1
        });
        functions[index].tests.extend_from_slice(executed_by);
    }
    for function in &mut functions {
        function.tests.sort_unstable();
        function.tests.dedup();
    }
    // Doctests aren't instrumented, and a test without a profile executed functions
    // nobody saw. The mutants' plans can mark it incomplete too (see `map_plan`).
    let complete = selection.coverage.doctests() == 0
        && selection
            .coverage
            .tests()
            .iter()
            .all(|run| run.result != Isolated::NoProfile);
    MapSelection {
        key: selection.key.clone(),
        complete,
        tests,
        functions,
    }
}

/// A mutant's name without its file and position, such as `replace + with - in add`, as
/// the map records it and a scoped run finds it again.
pub(crate) fn description(mutant: &Mutant) -> String {
    let full_name = mutant.name(true);
    let prefix = format!(
        "{}:{}:{}: ",
        mutant.source_file.tree_relative_slashes(),
        mutant.span.start.line,
        mutant.span.start.column
    );
    full_name
        .strip_prefix(&prefix)
        .unwrap_or(&full_name)
        .to_owned()
}

/// Where an extent is, as a key: its file, and its start and end as line and column.
type Place = (String, (usize, usize), (usize, usize));

/// `path` relative to the first of `dirs` it is under, with `/` separators, or `path`
/// as given.
pub(crate) fn relative_to_any(path: &str, dirs: &[Utf8PathBuf]) -> String {
    dirs.iter()
        .find_map(|dir| Utf8Path::new(path).strip_prefix(dir).ok())
        .map_or_else(
            || path.to_owned(),
            |relative| {
                relative
                    .components()
                    .map(|c| c.as_str())
                    .collect::<Vec<_>>()
                    .join("/")
            },
        )
}

/// The ids of the arguments that don't shape which mutants exist or which tests run.
///
/// Package selection is left out because its resolved result is the map's `packages`.
/// `config` is left out because the map's `config_hash` records the file's content.
/// The rest only change output, speed, timeouts or the output directory, or scope the
/// run to a diff, a shard or the mutants an earlier run left.
const NOT_SHAPING: &[&str] = &[
    // Package selection.
    "package",
    "workspace",
    // Configuration, recorded by its hash.
    "config",
    // Output.
    "all_logs",
    "annotations",
    "caught",
    "colors",
    "emit_diffs",
    "json",
    "leak_dirs",
    "level",
    "line_col",
    "list",
    "list_files",
    "no_times",
    "output",
    "unviable",
    // Speed and order.
    "jobs",
    "jobserver",
    "jobserver_tasks",
    "no_schemata",
    "no_shuffle",
    "schemata",
    "seed_target",
    "shuffle",
    "stop_tests_on_failure",
    "test_selection",
    // Timeouts.
    "build_timeout",
    "build_timeout_multiplier",
    "minimum_test_timeout",
    "timeout",
    "timeout_multiplier",
    // Where the tree is, which `manifest_path` records relative to the tree.
    "dir",
    // Scoping to a diff, a map, a shard or an earlier run.
    "base_coverage",
    "in_diff",
    "iterate",
    "shard",
    "sharding",
];

/// The arguments given on the command line that shape which mutants exist and which
/// tests run, one form each. A map applies only to a run with the same ones.
///
/// They are read from the parsed `matches`, so the binary's path is not among them and
/// `--x v` equals `--x=v`. Arguments that only change output, speed, timeouts, the
/// output directory, scoping to a diff, sharding or iteration are dropped. So is
/// `--config`, whose content the map's `config_hash` records. `--manifest-path` is kept
/// relative to `workspace_root`. Any argument not known to be droppable is kept, so a
/// new option makes maps from before it apply to nothing.
pub(crate) fn shaping_arguments(matches: &ArgMatches, workspace_root: &Utf8Path) -> Vec<String> {
    let mut options: Vec<(String, Vec<String>)> = Vec::new();
    let mut cargo_test_args = Vec::new();
    for arg in crate::fail_fast::given_arguments(matches) {
        if NOT_SHAPING.contains(&arg.id.as_str()) {
            continue;
        }
        if arg.after_dashes {
            cargo_test_args.extend(arg.values);
            continue;
        }
        let values = if arg.id == "manifest_path" {
            arg.values
                .iter()
                .map(|value| relative_to(value, workspace_root))
                .collect()
        } else {
            arg.values.clone()
        };
        // An argument with no long name is still kept, written by its id.
        let words = arg.written(&values).unwrap_or_else(|| {
            if values.is_empty() {
                vec![format!("--{}", arg.id)]
            } else {
                values
                    .iter()
                    .map(|value| format!("--{}={value}", arg.id))
                    .collect()
            }
        });
        options.push((arg.id, words));
    }
    options.sort_by(|(a, _), (b, _)| a.cmp(b));
    let mut shaping = options
        .into_iter()
        .flat_map(|(_, words)| words)
        .collect::<Vec<_>>();
    if !cargo_test_args.is_empty() {
        shaping.push("--".to_owned());
        shaping.extend(cargo_test_args);
    }
    shaping
}

/// `path` from `root` with `/` separators, when it resolves to a file under `root`, so
/// that it compares across checkouts. Otherwise `path` as given.
fn relative_to(path: &str, root: &Utf8Path) -> String {
    let resolved = Utf8Path::new(path).canonicalize_utf8();
    let root = root.canonicalize_utf8();
    match (resolved, root) {
        (Ok(resolved), Ok(root)) => match resolved.strip_prefix(&root) {
            Ok(relative) => relative
                .components()
                .map(|c| c.as_str())
                .collect::<Vec<_>>()
                .join("/"),
            Err(_) => path.to_owned(),
        },
        _ => path.to_owned(),
    }
}

#[cfg(test)]
impl CoverageMap {
    /// A map of this build's version with nothing in it, for tests to fill.
    pub(crate) fn empty() -> CoverageMap {
        CoverageMap {
            version: MAP_VERSION,
            cargo_mutants_version: crate::VERSION.to_owned(),
            cargo_mutants_commit: None,
            arguments: Vec::new(),
            packages: Vec::new(),
            config_hash: None,
            machine: Machine {
                os: String::new(),
                arch: String::new(),
                logical_cpus: 1,
            },
            baseline_test_seconds: 0.0,
            test_timeout_seconds: None,
            test_jobs: 0,
            concurrent_baseline_passed: None,
            env_cleared_executables: Vec::new(),
            outcomes: OutcomeCounts::default(),
            files: BTreeMap::new(),
            selections: Vec::new(),
            mutants: Vec::new(),
        }
    }
}

#[cfg(test)]
mod test {
    use camino::Utf8Path;
    use clap::{ArgMatches, CommandFactory};

    use super::*;

    #[test]
    fn fnv1a64_matches_published_test_vectors() {
        assert_eq!(fnv1a64(b""), 0xcbf2_9ce4_8422_2325);
        assert_eq!(fnv1a64(b"a"), 0xaf63_dc4c_8601_ec8c);
        assert_eq!(fnv1a64(b"foobar"), 0x8594_4171_f739_67e8);
    }

    #[test]
    fn line_hashes_give_equal_lines_equal_hashes_whatever_the_line_ending() {
        let unix = line_hashes("fn a() {}\n\nfn a() {}\n");
        let windows = line_hashes("fn a() {}\r\n\r\nfn a() {}\r\n");
        assert_eq!(unix.len(), 3);
        assert_eq!(unix, windows);
        assert_eq!(unix[0], unix[2]);
        assert_ne!(unix[0], unix[1]);
        assert_eq!(unix[0], format!("{:016x}", fnv1a64(b"fn a() {}")));
    }

    #[test]
    fn read_map_reads_a_map_that_write_map_wrote() {
        let dir = tempfile::tempdir().unwrap();
        let dir = Utf8Path::from_path(dir.path()).unwrap();
        let mut map = CoverageMap::empty();
        map.files.insert(
            "src/lib.rs".to_owned(),
            MappedFile {
                lines: line_hashes("pub fn a() {}\n"),
            },
        );
        write_map(dir, &map).unwrap();
        assert_eq!(
            read_map(&dir.join(COVERAGE_JSON)).unwrap(),
            MapRead::Map(map)
        );
    }

    #[test]
    fn read_map_leaves_a_map_of_another_map_or_cargo_mutants_version_unread() {
        let dir = tempfile::tempdir().unwrap();
        let path = Utf8Path::from_path(dir.path()).unwrap().join(COVERAGE_JSON);
        let cases = [
            (
                r#"{"version": 2, "shape": "unknown"}"#,
                MapRead::OtherVersion {
                    version: 2,
                    cargo_mutants_version: None,
                },
            ),
            (
                r#"{"version": 1, "cargo_mutants_version": "0.0.0-other", "shape": "unknown"}"#,
                MapRead::OtherVersion {
                    version: 1,
                    cargo_mutants_version: Some("0.0.0-other".to_owned()),
                },
            ),
        ];
        for (json, expected) in cases {
            std::fs::write(&path, json).unwrap();
            assert_eq!(read_map(&path).unwrap(), expected, "{json}");
        }
    }

    #[test]
    fn read_map_refuses_only_a_map_with_no_version() {
        let dir = tempfile::tempdir().unwrap();
        let path = Utf8Path::from_path(dir.path()).unwrap().join(COVERAGE_JSON);
        std::fs::write(&path, r#"{"cargo_mutants_version": "27.1.0"}"#).unwrap();
        assert_eq!(read_map(&path).unwrap_err(), MapError::NoVersion);
    }

    /// The `mutants` subcommand's matches for `argv`, parsed as `main` parses them.
    fn mutants_matches(argv: &[&str]) -> ArgMatches {
        crate::Cargo::command()
            .try_get_matches_from(argv)
            .unwrap()
            .subcommand_matches("mutants")
            .unwrap()
            .clone()
    }

    #[test]
    fn shaping_arguments_ignore_the_binary_path_and_the_spelling_and_keep_what_shapes_the_run() {
        let root = Utf8Path::new("/work/tree");
        let shaping = |argv: &[&str]| shaping_arguments(&mutants_matches(argv), root);
        let base = shaping(&[
            "/usr/local/bin/cargo-mutants",
            "mutants",
            "-p",
            "app",
            "--features",
            "f",
            "--test-workspace=true",
            "--",
            "--include-ignored",
        ]);
        assert_ne!(base, Vec::<String>::new());
        let respelled_with_droppable_flags = shaping(&[
            "/home/ci/.cargo/bin/cargo-mutants",
            "mutants",
            "--package=app",
            "--features=f",
            "--test-workspace",
            "true",
            "-j2",
            "--output",
            "out",
            "--in-diff",
            "d.diff",
            "--no-shuffle",
            "-vV",
            "--timeout=500",
            "--list",
            "--json",
            "--test-selection=coverage",
            "--base-coverage",
            "m.json",
            "--",
            "--include-ignored",
        ]);
        assert_eq!(respelled_with_droppable_flags, base);
        let other_features = [
            "cargo-mutants",
            "mutants",
            "-p",
            "app",
            "--features",
            "g",
            "--test-workspace=true",
            "--",
            "--include-ignored",
        ];
        let no_test_args = [
            "cargo-mutants",
            "mutants",
            "-p",
            "app",
            "--features",
            "f",
            "--test-workspace=true",
        ];
        let excluding = [
            "cargo-mutants",
            "mutants",
            "-p",
            "app",
            "--features",
            "f",
            "--test-workspace=true",
            "--exclude",
            "x.rs",
            "--",
            "--include-ignored",
        ];
        for differs in [&other_features[..], &no_test_args[..], &excluding[..]] {
            assert_ne!(shaping(differs), base, "{differs:?}");
        }
    }

    /// A misspelled id drops nothing, and every map then applies only to runs that
    /// spell that argument the same way.
    #[test]
    fn every_argument_shaping_arguments_drops_is_an_argument() {
        let ids = crate::Args::command()
            .get_arguments()
            .map(|arg| arg.get_id().to_string())
            .collect::<Vec<_>>();
        for id in NOT_SHAPING {
            assert!(ids.iter().any(|i| i == id), "{id} is not an argument");
        }
    }
}
