// Copyright 2026 Martin Pool

//! Build the coverage map (see `crate::coverage_map`) at the end of a full run that
//! collected coverage, and the arguments that decide which runs a map applies to.

#![warn(clippy::pedantic)]

use std::collections::HashMap;

use camino::{Utf8Path, Utf8PathBuf};
use clap::ArgMatches;

use super::collect::Collected;
use super::{FullSuiteReason, Isolated, Plan, binary_identity};
use crate::coverage_map::{
    CoverageMap, MAP_VERSION, Machine, MapExtent, MapFunction, MapMutant, MapPlan, MapSelection,
    MapTest, MappedFile, OutcomeCounts, description, line_hashes,
};
use crate::outcome::{FailedTest, LabOutcome, SummaryOutcome};
use crate::schemata::replay::ReplayCommand;
use crate::scope::tree::Tree;
use crate::span::Span;
use crate::{Mutant, Options};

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
mod test {
    use camino::Utf8Path;
    use clap::{ArgMatches, CommandFactory};

    use super::*;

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
