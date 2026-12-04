//! Select the mutants a diff can affect, from a coverage map of an earlier run.
//!
//! The diff's base side is read at the map's tree, rebuilt from the tree with the diff
//! reversed. Its head side is read at the head H, the tree being tested. Each changed
//! line marks the production function whose body holds it, the test targets that compile
//! it, or its package (`rules`). The tests the map says executed a marked function, the
//! marked targets' tests and the marked packages select the mutants (`select`). An input
//! no rule resolves selects every mutant, and says which input.
//!
//! See `docs/work/coverage-scope/design.md`.

pub(crate) mod diff;
pub(crate) mod literals;
mod rules;
pub(crate) mod select;
#[cfg(test)]
mod test_util;
pub(crate) mod tree;

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fmt;
use std::time::Instant;

use camino::{Utf8Path, Utf8PathBuf};
use cargo_metadata::TargetKind;
use itertools::Itertools;
use serde::Serialize;
use tracing::{debug, trace, warn};

use self::diff::Changes;
use self::rules::Resolution;
use self::select::{Candidate, Selection, select_located};
use self::tree::{CrateRoot, Tree};
use crate::coverage_map::{CoverageMap, MapError, MapRead, description, read_map};
use crate::exit_code::ExitCode;
use crate::in_diff::DiffFilterError;
use crate::mutant::Mutant;
use crate::options::Options;
use crate::path::Utf8PathSlashes;
use crate::workspace::{Workspace, compile_time_packages, rust_sources};

/// Why a mutant was selected: `selection_reason` on each mutant's record in
/// `schemata.json`, and in `--list --json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub(crate) enum Reason {
    /// It is on a line the diff changed.
    InDiff,
    /// The diff changed production code of `package` in a way the body rule does not
    /// hold, for `cause`. The mutant is in that package or one that depends on it, or a
    /// test of those packages executed it at the map. `package` is the directory from the
    /// tree root, `.` for the root.
    Package { package: String, cause: Cause },
    /// The diff changed test-only code of the test target whose crate root is `source` in
    /// `package`, for `cause`. A test of that target executed the mutant at the map, or
    /// the mutant is a `none`-plan mutant of that crate.
    Target {
        package: String,
        source: String,
        cause: Cause,
    },
    /// A test in its plan executed `item`, a function whose body the diff changed.
    Test { test: String, item: String },
    /// Its plan is `all`, and the diff marked `item` in its selection.
    Unplanned { item: String },
    /// Its plan is `none`, and the diff marked `item`, which holds it. A change there can
    /// make a mutant no test reached reachable, or one that did not compile viable.
    Unreached { item: String },
    /// Every mutant runs, because of `input`.
    Full { input: FullInput },
}

/// Why a change takes the package rule or the target rule: `cause` on a `package` or a
/// `target` reason.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub(crate) enum Cause {
    /// A line that holds a token outside every function body: a signature, an attribute
    /// or a doc comment, an item, a field, a `use`, a `mod`, or a macro's definition or
    /// invocation outside a body.
    OutsideBody { file: String, line: usize },
    /// A line inside a body, in an item nested in the body or in an invocation of a macro
    /// the trees define. Either can emit an item, such as an impl, that reaches past the
    /// function.
    ItemInBody { file: String, line: usize },
    /// A line inside a body whose code runs when a crate builds: a `const fn`, a build
    /// script, a proc-macro, or a package a build script or a proc-macro depends on. No
    /// test's coverage sees it run.
    CompileTime { file: String, line: usize },
    /// A line inside the body of a function the map holds no record of by its path, such
    /// as one new since the map.
    UnknownFunction {
        file: String,
        line: usize,
        item: String,
    },
    /// A renamed `.rs` file. The packages of both of its paths run.
    RenamedFile { file: String, base_path: String },
    /// A changed `.rs` file that an `include_str!`, `include_bytes!` or `include!` with a
    /// literal path names, in a crate that does not otherwise reach it. The text is that
    /// crate's data.
    IncludedFile { file: String, line: usize },
    /// A line of test-only code. Only the test targets that compile it can see it.
    TestOnly { file: String, line: usize },
}

/// Where a change reaches every test through the build, read from `cargo metadata`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Packages {
    /// Proc-macro packages, and the workspace packages that a build script or a
    /// proc-macro depends on, by directory from the tree root.
    pub compile_time: BTreeSet<Utf8PathBuf>,
    /// For each workspace package, the workspace packages that depend on it, directly or
    /// not, by directory. A new impl in one can make a mutant in another compile.
    pub dependents: BTreeMap<Utf8PathBuf, BTreeSet<Utf8PathBuf>>,
}

/// An input the selection rules can't resolve, so every mutant runs. It is recorded as
/// the `full` reason's `input`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub(crate) enum FullInput {
    /// An indexed file that `syn` can't parse.
    Parse { file: String },
    /// A file whose base text the diff can't rebuild: a `.rs` patch with no hunks, or a
    /// hunk whose head lines differ from the tree at its stated range.
    BaseText { file: String },
    /// Another cargo-mutants version, or another map version, wrote the map: `map` is
    /// its cargo-mutants version.
    VersionDiffers { map: String },
    /// The map's arguments or packages differ from this run's: `map` is its arguments.
    ArgumentsDiffer { map: Vec<String> },
    /// The map's configuration file differs from this run's.
    ConfigDiffers,
    /// The map was collected on another operating system or architecture.
    MachineDiffers { map_os: String, map_arch: String },
    /// A mark that no test executed, in a selection whose coverage is incomplete.
    UnobservedChange { item: String },
    /// A mutant whose position and description match no mutant of the map.
    MutantNotInMap { mutant: String },
    /// A changed file that changes how crates build or how their tests run, such as
    /// `Cargo.lock` or `.config/nextest.toml`.
    BuildInput { file: String },
    /// A changed file that is not a build input, and that no crate root of a workspace
    /// member reaches: a file that is not Rust, a `.rs` fixture, or a file of a package
    /// outside the workspace. A test can build its path at run time.
    UnreachedFile { file: String },
    /// The diff's base side is not the map's tree at `line` of `file`: a line whose hash
    /// differs, or a file the trees index that the map does not name (`line` 0). The diff
    /// must start at the tree the map was collected on.
    BaseDiffers { file: String, line: usize },
}

impl FullInput {
    /// The `kind` it serializes as.
    pub(crate) fn kind(&self) -> &'static str {
        match self {
            FullInput::Parse { .. } => "parse",
            FullInput::BaseText { .. } => "base_text",
            FullInput::VersionDiffers { .. } => "version_differs",
            FullInput::ArgumentsDiffer { .. } => "arguments_differ",
            FullInput::ConfigDiffers => "config_differs",
            FullInput::MachineDiffers { .. } => "machine_differs",
            FullInput::UnobservedChange { .. } => "unobserved_change",
            FullInput::MutantNotInMap { .. } => "mutant_not_in_map",
            FullInput::BuildInput { .. } => "build_input",
            FullInput::UnreachedFile { .. } => "unreached_file",
            FullInput::BaseDiffers { .. } => "base_differs",
        }
    }
}

/// What this run would write in the map's fields that shape a plan.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Today {
    pub cargo_mutants_version: String,
    /// The commit this cargo-mutants was built from, if its source had `.git`.
    pub cargo_mutants_commit: Option<String>,
    pub arguments: Vec<String>,
    pub packages: Vec<String>,
    pub config_hash: Option<String>,
    pub os: String,
    pub arch: String,
}

impl Today {
    /// What `options` would write.
    pub(crate) fn of(options: &Options) -> Today {
        Today {
            cargo_mutants_version: crate::VERSION.to_owned(),
            cargo_mutants_commit: option_env!("CARGO_MUTANTS_COMMIT").map(str::to_owned),
            arguments: options.shaping_arguments.clone(),
            packages: options.packages.clone(),
            config_hash: options.config_hash.clone(),
            os: std::env::consts::OS.to_owned(),
            arch: std::env::consts::ARCH.to_owned(),
        }
    }

    /// What `map` holds in those fields.
    #[cfg(test)]
    pub(crate) fn from_map(map: &CoverageMap) -> Today {
        Today {
            cargo_mutants_version: map.cargo_mutants_version.clone(),
            cargo_mutants_commit: map.cargo_mutants_commit.clone(),
            arguments: map.arguments.clone(),
            packages: map.packages.clone(),
            config_hash: map.config_hash.clone(),
            os: map.machine.os.clone(),
            arch: map.machine.arch.clone(),
        }
    }
}

/// What makes a map's plans differ from this run's, checked in this order: the
/// cargo-mutants version, or its commit when both builds know theirs, the arguments and
/// packages, the configuration, then the target it ran on. Another host of the same
/// target scopes a run.
pub(crate) fn map_differs(map: &CoverageMap, today: &Today) -> Option<FullInput> {
    let commits_differ = match (&map.cargo_mutants_commit, &today.cargo_mutants_commit) {
        (Some(map), Some(today)) => map != today,
        _ => false,
    };
    if map.cargo_mutants_version != today.cargo_mutants_version {
        Some(FullInput::VersionDiffers {
            map: map.cargo_mutants_version.clone(),
        })
    } else if commits_differ {
        Some(FullInput::VersionDiffers {
            map: format!(
                "{} at {}",
                map.cargo_mutants_version,
                map.cargo_mutants_commit.as_deref().unwrap_or_default()
            ),
        })
    } else if map.arguments != today.arguments || map.packages != today.packages {
        Some(FullInput::ArgumentsDiffer {
            map: map.arguments.clone(),
        })
    } else if map.config_hash != today.config_hash {
        Some(FullInput::ConfigDiffers)
    } else if map.machine.os != today.os || map.machine.arch != today.arch {
        Some(FullInput::MachineDiffers {
            map_os: map.machine.os.clone(),
            map_arch: map.machine.arch.clone(),
        })
    } else {
        None
    }
}

/// What a scoped run selected and why, for `schemata.json` and `--list --json`.
#[derive(Debug, Clone)]
pub(crate) struct ScopeRecord {
    /// The map's path, as given.
    pub map: Utf8PathBuf,
    /// The input that ran every mutant, if one did.
    pub full_input: Option<FullInput>,
    /// Each selected mutant's reason, by its name with its line and column.
    pub reasons: HashMap<String, Reason>,
    /// The map, when its version, arguments, configuration and target match this run's.
    /// The front half of the run reads it.
    pub base: Option<CoverageMap>,
    /// Each mutant's index in the map's `mutants`, by its name with its line and column,
    /// for those the map holds at the same position and with the same description.
    pub at_map: HashMap<String, usize>,
    /// The map's tests a body mark reached, by their selection's index and their index there.
    pub marked_tests: BTreeSet<(usize, u32)>,
    /// Every mark is a body edit of production code that is not test support, so the
    /// map's verdict on tests run at once holds (`rules::verdict_holds`).
    pub verdict_holds: bool,
}

/// The record of a scoped run, as `schemata.json` → `scope` holds it.
#[derive(Debug, Clone, Serialize)]
pub(crate) struct ScopeReport {
    map: String,
    /// `scoped` or `full`.
    mode: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    full_input: Option<FullInput>,
    /// The number of selected mutants of each reason's kind.
    selected_by_reason: BTreeMap<&'static str, usize>,
    /// Which front-half steps the map answered, filled in as the run goes.
    pub front_half: FrontHalf,
}

/// The front half of a scoped run: what the map answered, and what ran.
#[derive(Debug, Clone, Default, Serialize)]
pub(crate) struct FrontHalf {
    /// Where the verdict on tests run at once came from, step (a).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub concurrent_baseline: Option<Source>,
    /// Step (b): the tests the narrowed baseline ran, and its seconds.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub baseline_tests: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub baseline_seconds: Option<f64>,
    /// Step (b): the commands run with no mutant active to prove a killer, and their
    /// seconds.
    pub lazy_baselines: usize,
    pub lazy_baseline_seconds: f64,
    /// Step (c): the tests coverage was collected for.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub collected_tests: Option<usize>,
}

/// Where a front-half answer came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Source {
    /// The map held it, so nothing ran.
    FromMap,
    /// This run measured it, as an unscoped run does.
    Run,
}

impl ScopeRecord {
    /// `full` when every mutant runs, else `scoped`.
    pub(crate) fn mode(&self) -> &'static str {
        if self.full_input.is_some() {
            "full"
        } else {
            "scoped"
        }
    }

    /// Why `mutant` was selected.
    pub(crate) fn reason(&self, mutant: &Mutant) -> Option<&Reason> {
        self.reasons.get(&mutant.name(true))
    }

    /// The count of selected mutants by reason kind.
    fn by_reason(&self) -> BTreeMap<&'static str, usize> {
        self.reasons
            .values()
            .map(Reason::kind)
            .counts()
            .into_iter()
            .collect()
    }

    /// The record as `schemata.json` holds it.
    pub(crate) fn report(&self) -> ScopeReport {
        ScopeReport {
            map: self.map.to_string(),
            mode: self.mode(),
            full_input: self.full_input.clone(),
            selected_by_reason: self.by_reason(),
            front_half: FrontHalf::default(),
        }
    }
}

/// Why a scoped run can't start.
#[derive(Debug)]
pub(crate) enum ScopeError {
    /// The map can't be read.
    Map(MapError),
    /// The diff can't be read, or does not match the tree, as for `--in-diff`.
    Diff(DiffFilterError),
    /// The workspace's sources can't be read.
    Read(anyhow::Error),
}

impl ScopeError {
    pub(crate) fn exit_code(&self) -> ExitCode {
        match self {
            ScopeError::Map(_) => ExitCode::Usage,
            ScopeError::Diff(err) => err.exit_code(),
            ScopeError::Read(_) => ExitCode::Software,
        }
    }
}

impl fmt::Display for ScopeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ScopeError::Map(err) => err.fmt(f),
            ScopeError::Diff(err) => err.fmt(f),
            ScopeError::Read(err) => write!(f, "{err:#}"),
        }
    }
}

/// Select the mutants the diff at `diff_path` can affect, from the coverage map at
/// `map_path`, in place of the `--in-diff` filter.
///
/// The map is read first. Then the diff is checked against the tree, as `--in-diff`
/// checks it, on every file it names. A map another cargo-mutants wrote, or one whose
/// arguments, packages, configuration or target differ from this run's, runs every
/// mutant. Otherwise every workspace member is parsed at the base and at the head, and
/// each changed line resolves to the body, target or package rule against them.
///
/// # Errors
///
/// [`ScopeError`] for a map that can't be read, a diff that can't be read or that does
/// not match the tree, and sources that can't be read.
pub(crate) fn scope_mutants(
    mutants: Vec<Mutant>,
    diff_path: &Utf8Path,
    map_path: &Utf8Path,
    workspace: &Workspace,
    options: &Options,
) -> Result<(Vec<Mutant>, ScopeRecord), ScopeError> {
    let start = Instant::now();
    let read = read_map(map_path).map_err(ScopeError::Map)?;
    let diff_bytes = std::fs::read(diff_path)
        .map_err(|err| ScopeError::Diff(DiffFilterError::File(err.to_string())))?;
    let changes =
        Changes::parse(&String::from_utf8_lossy(&diff_bytes)).map_err(ScopeError::Diff)?;
    if changes.files.is_empty() {
        return Err(ScopeError::Diff(DiffFilterError::EmptyDiff));
    }
    let root = workspace.root();
    changes
        .check_head(|path| std::fs::read_to_string(root.join(path)).ok())
        .map_err(ScopeError::Diff)?;
    let mut record = ScopeRecord {
        map: map_path.to_owned(),
        full_input: None,
        reasons: HashMap::new(),
        base: None,
        at_map: HashMap::new(),
        marked_tests: BTreeSet::new(),
        verdict_holds: false,
    };
    let mut marks = 0;
    let map = match read {
        MapRead::OtherVersion {
            version,
            cargo_mutants_version,
        } => Err(FullInput::VersionDiffers {
            map: cargo_mutants_version.unwrap_or_else(|| format!("map version {version}")),
        }),
        MapRead::Map(map) => match map_differs(&map, &Today::of(options)) {
            Some(input) => Err(input),
            None => Ok(map),
        },
    };
    let selection = match map {
        Err(input) => Selection::Full(input),
        Ok(map) => {
            let workspace_packages = WorkspacePackages::read(workspace.metadata());
            let selection = match Trees::read(&workspace_packages, &map, &changes, root) {
                Err(err) => return Err(ScopeError::Read(err)),
                Ok(Err(input)) => Selection::Full(input),
                Ok(Ok(trees)) => {
                    let packages = workspace_packages.packages();
                    let resolution = rules::resolve(&trees.base, &trees.head, &changes, &packages);
                    record.verdict_holds = rules::verdict_holds(&resolution);
                    if let Resolution::Marked(found) = &resolution {
                        marks = found.len();
                    }
                    let candidates = mutants.iter().map(candidate).collect::<Vec<_>>();
                    let located = select_located(
                        &candidates,
                        &resolution,
                        &changes,
                        &map,
                        &trees.base,
                        &packages,
                    );
                    record.at_map = mutants
                        .iter()
                        .zip(located.at_map)
                        .filter_map(|(mutant, index)| Some((mutant.name(true), index?)))
                        .collect();
                    record.marked_tests = located.marked_tests;
                    located.selection
                }
            };
            record.base = Some(map);
            selection
        }
    };
    let selected = match selection {
        Selection::Full(input) => {
            warn!(
                input = input.kind(),
                "The coverage map can't scope this change, so every mutant runs: {}",
                input.kind()
            );
            for mutant in &mutants {
                record.reasons.insert(
                    mutant.name(true),
                    Reason::Full {
                        input: input.clone(),
                    },
                );
            }
            record.full_input = Some(input);
            record.verdict_holds = false;
            mutants
        }
        Selection::Scoped(reasons) => mutants
            .into_iter()
            .zip(reasons)
            .filter_map(|(mutant, reason)| {
                record.reasons.insert(mutant.name(true), reason?);
                Some(mutant)
            })
            .collect(),
    };
    for mutant in &selected {
        trace!(
            name = mutant.name(true),
            reason = ?record.reason(mutant),
            "scope.selected"
        );
    }
    debug!(
        mode = record.mode(),
        by_reason = ?record.by_reason(),
        marks,
        selected = selected.len(),
        seconds = start.elapsed().as_secs_f64(),
        "scope.select.done"
    );
    Ok((selected, record))
}

/// A mutant as selection sees it.
fn candidate(mutant: &Mutant) -> Candidate {
    Candidate {
        file: Utf8PathBuf::from(mutant.source_file.tree_relative_slashes()),
        span: mutant.span,
        description: description(mutant),
    }
}

/// The workspace's packages, as `cargo metadata` gives them, by directory from the tree
/// root.
#[derive(Debug)]
struct WorkspacePackages {
    /// Each package's directory, by name.
    dirs: BTreeMap<String, Utf8PathBuf>,
    /// The workspace packages each depends on directly, any kind, by name.
    depends_on: BTreeMap<String, BTreeSet<String>>,
    crates: Vec<CrateRoot>,
    /// See [`Packages::compile_time`].
    compile_time: BTreeSet<Utf8PathBuf>,
}

impl WorkspacePackages {
    fn read(metadata: &cargo_metadata::Metadata) -> WorkspacePackages {
        let root = &metadata.workspace_root;
        let relative = |manifest: &Utf8Path| {
            let dir = manifest
                .parent()
                .expect("a manifest has a parent directory");
            Utf8PathBuf::from(dir.strip_prefix(root).unwrap_or(dir).to_slash_path())
        };
        let workspace = metadata.workspace_packages();
        let names = workspace
            .iter()
            .map(|package| package.name.to_string())
            .collect::<BTreeSet<_>>();
        let mut packages = WorkspacePackages {
            dirs: BTreeMap::new(),
            depends_on: BTreeMap::new(),
            crates: Vec::new(),
            compile_time: BTreeSet::new(),
        };
        let compile_time_names = compile_time_packages(metadata);
        for package in &workspace {
            let name = package.name.to_string();
            let dir = relative(&package.manifest_path);
            packages.depends_on.insert(
                name.clone(),
                package
                    .dependencies
                    .iter()
                    .map(|dep| dep.name.clone())
                    .filter(|dep| names.contains(dep))
                    .collect(),
            );
            let mut proc_macro = false;
            for target in &package.targets {
                let Ok(crate_root) = target.src_path.strip_prefix(root) else {
                    continue;
                };
                proc_macro |= target.kind.contains(&TargetKind::ProcMacro);
                packages.crates.push(CrateRoot {
                    name: target.name.replace('-', "_"),
                    root: Utf8PathBuf::from(crate_root.to_slash_path()),
                    package_dir: dir.clone(),
                    build_script: target.kind.contains(&TargetKind::CustomBuild),
                    proc_macro: target.kind.contains(&TargetKind::ProcMacro),
                    test_only: is_test_only(&target.kind),
                });
            }
            // `compile_time_packages` leaves out the proc-macro package itself.
            if proc_macro || compile_time_names.contains(&name) {
                packages.compile_time.insert(dir.clone());
            }
            packages.dirs.insert(name, dir);
        }
        packages
    }

    /// `name` and every workspace package it depends on, directly or not.
    fn with_dependencies(&self, name: &str) -> BTreeSet<String> {
        let mut found = BTreeSet::new();
        let mut queue = vec![name.to_owned()];
        while let Some(name) = queue.pop() {
            if found.insert(name.clone()) {
                queue.extend(self.depends_on.get(&name).into_iter().flatten().cloned());
            }
        }
        found
    }

    /// The directory of each name.
    fn dirs_of(&self, names: &BTreeSet<String>) -> BTreeSet<Utf8PathBuf> {
        names
            .iter()
            .filter_map(|name| self.dirs.get(name))
            .cloned()
            .collect()
    }

    /// Where a change reaches every test through the build.
    fn packages(&self) -> Packages {
        let mut dependents: BTreeMap<Utf8PathBuf, BTreeSet<Utf8PathBuf>> = BTreeMap::new();
        for name in self.dirs.keys() {
            let mut dependencies = self.with_dependencies(name);
            dependencies.remove(name);
            for dependency in self.dirs_of(&dependencies) {
                dependents
                    .entry(dependency)
                    .or_default()
                    .insert(self.dirs[name].clone());
            }
        }
        Packages {
            compile_time: self.compile_time.clone(),
            dependents,
        }
    }
}

/// Whether a target of `kinds` is a test, a bench or an example, whose code Cargo
/// compiles only into that target.
pub(crate) fn is_test_only(kinds: &[TargetKind]) -> bool {
    kinds.iter().any(|kind| {
        matches!(
            kind,
            TargetKind::Test | TargetKind::Bench | TargetKind::Example
        )
    })
}

/// The base and head trees of a scoped run.
struct Trees {
    base: Tree,
    head: Tree,
}

impl Trees {
    /// Parse every workspace member's crates: at the head from the tree under `root`, and
    /// at the base with the diff reversed. A change in a member no other member depends on
    /// then sits in its own package.
    ///
    /// The outer error is a source that can't be read. The inner one is an input that
    /// runs every mutant: a file `syn` can't parse, or one whose base the diff can't
    /// rebuild.
    fn read(
        workspace: &WorkspacePackages,
        map: &CoverageMap,
        changes: &Changes,
        root: &Utf8Path,
    ) -> anyhow::Result<Result<Trees, FullInput>> {
        let parsed = workspace.dirs.values().cloned().collect::<BTreeSet<_>>();
        let crates = workspace
            .crates
            .iter()
            .filter(|krate| parsed.contains(&krate.package_dir))
            .cloned()
            .collect::<Vec<_>>();
        let mut head_sources = BTreeMap::new();
        for dir in &parsed {
            for (path, text) in rust_sources(&root.join(dir), root)? {
                head_sources.insert(Utf8PathBuf::from(path), text);
            }
        }
        let mut base_sources = BTreeMap::new();
        for (path, text) in &head_sources {
            let change = changes.files.iter().find(|change| change.path == *path);
            // A file the diff adds is not at the base.
            if change.is_some_and(|change| change.base_path.is_none()) {
                continue;
            }
            let base_path = change
                .and_then(|change| change.base_path.clone())
                .unwrap_or_else(|| path.clone());
            match changes.base_text(path, Some(text)) {
                Ok(base) => base_sources.insert(base_path, base),
                Err(input) => return Ok(Err(input)),
            };
        }
        // A `.rs` file the diff deletes, in a parsed package.
        for change in &changes.files {
            let deleted = !root.join(&change.path).exists()
                && change.path.extension() == Some("rs")
                && parsed.iter().any(|dir| change.path.starts_with(dir));
            if deleted {
                match changes.base_text(&change.path, None) {
                    Ok(base) => base_sources.insert(change.path.clone(), base),
                    Err(input) => return Ok(Err(input)),
                };
            }
        }
        let also = |sources: &BTreeMap<Utf8PathBuf, String>| {
            map.files
                .keys()
                .map(Utf8PathBuf::from)
                .filter(|file| sources.contains_key(file))
                .collect::<BTreeSet<_>>()
        };
        let (also_base, also_head) = (also(&base_sources), also(&head_sources));
        let trees =
            Tree::parse(base_sources.into_iter().collect(), &crates, &also_base).and_then(|base| {
                Tree::parse(head_sources.into_iter().collect(), &crates, &also_head)
                    .map(|head| Trees { base, head })
            });
        Ok(trees)
    }
}

/// A package directory from the tree root as a reason names it, with `.` for the root
/// package's empty directory.
fn display_dir(dir: &Utf8Path) -> String {
    if dir.as_str().is_empty() {
        ".".to_owned()
    } else {
        dir.to_string()
    }
}

#[cfg(test)]
impl Cause {
    /// The `kind` it serializes as, as the selection tests compare it.
    pub(crate) fn kind(&self) -> &'static str {
        match self {
            Cause::OutsideBody { .. } => "outside_body",
            Cause::ItemInBody { .. } => "item_in_body",
            Cause::CompileTime { .. } => "compile_time",
            Cause::UnknownFunction { .. } => "unknown_function",
            Cause::RenamedFile { .. } => "renamed_file",
            Cause::IncludedFile { .. } => "included_file",
            Cause::TestOnly { .. } => "test_only",
        }
    }
}

impl Reason {
    /// The `kind` it serializes as.
    pub(crate) fn kind(&self) -> &'static str {
        match self {
            Reason::InDiff => "in_diff",
            Reason::Package { .. } => "package",
            Reason::Target { .. } => "target",
            Reason::Test { .. } => "test",
            Reason::Unplanned { .. } => "unplanned",
            Reason::Unreached { .. } => "unreached",
            Reason::Full { .. } => "full",
        }
    }
}

#[cfg(test)]
impl Reason {
    /// The reason as `in_diff`, `test <test> <item>` and so on, as the selection tests
    /// compare it.
    pub(crate) fn rendered(&self) -> String {
        match self {
            Reason::InDiff => "in_diff".to_owned(),
            Reason::Package { package, cause } => format!("package {package} {}", cause.kind()),
            Reason::Target {
                package,
                source,
                cause,
            } => format!("target {package} {source} {}", cause.kind()),
            Reason::Test { test, item } => format!("test {test} {item}"),
            Reason::Unplanned { item } => format!("unplanned {item}"),
            Reason::Unreached { item } => format!("unreached {item}"),
            Reason::Full { input } => format!("full {}", input.kind()),
        }
    }
}

#[cfg(test)]
mod test {
    use super::*;

    /// A test, bench or example root compiles only into its own target. A library, a
    /// binary or a build script compiles into the package.
    #[test]
    fn only_a_test_bench_or_example_root_is_test_only() {
        let tmp = tempfile::tempdir().unwrap();
        let root = Utf8Path::from_path(tmp.path()).unwrap();
        let files = [
            "Cargo.toml",
            "build.rs",
            "src/lib.rs",
            "src/main.rs",
            "tests/it.rs",
            "benches/b.rs",
            "examples/e.rs",
        ];
        for file in files {
            let path = root.join(file);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            let text = if file == "Cargo.toml" {
                "[package]\nname = \"p\"\nversion = \"0.0.0\"\nedition = \"2021\"\n"
            } else {
                "fn main() {}\n"
            };
            std::fs::write(path, text).unwrap();
        }
        let workspace = Workspace::open(root).unwrap();
        let read = WorkspacePackages::read(workspace.metadata());
        let test_only = read
            .crates
            .iter()
            .map(|c| (c.root.as_str(), c.test_only))
            .collect::<BTreeMap<_, _>>();
        assert_eq!(
            test_only,
            BTreeMap::from([
                ("benches/b.rs", true),
                ("build.rs", false),
                ("examples/e.rs", true),
                ("src/lib.rs", false),
                ("src/main.rs", false),
                ("tests/it.rs", true),
            ])
        );
    }

    #[test]
    fn every_member_that_depends_on_a_package_directly_or_not_is_its_dependent() {
        let tmp = tempfile::tempdir().unwrap();
        let root = Utf8Path::from_path(tmp.path()).unwrap();
        let write = |path: &str, text: &str| {
            let path = root.join(path);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, text).unwrap();
        };
        write(
            "Cargo.toml",
            "[workspace]\nmembers = [\"top\", \"mid\", \"leaf\", \"alone\"]\n",
        );
        for (name, dependency) in [
            ("top", Some("mid")),
            ("mid", Some("leaf")),
            ("leaf", None),
            ("alone", None),
        ] {
            let dependencies = dependency.map_or(String::new(), |dep| {
                format!("\n[dependencies]\n{dep} = {{ path = \"../{dep}\" }}\n")
            });
            write(
                &format!("{name}/Cargo.toml"),
                &format!(
                    "[package]\nname = \"{name}\"\nversion = \"0.0.0\"\nedition = \"2021\"\n{dependencies}"
                ),
            );
            write(&format!("{name}/src/lib.rs"), "");
        }
        let workspace = Workspace::open(root).unwrap();
        let packages = WorkspacePackages::read(workspace.metadata()).packages();
        let dirs = |names: &[&str]| names.iter().map(Utf8PathBuf::from).collect::<BTreeSet<_>>();
        assert_eq!(
            packages.dependents.get(Utf8Path::new("leaf")),
            Some(&dirs(&["mid", "top"]))
        );
        assert_eq!(
            packages.dependents.get(Utf8Path::new("mid")),
            Some(&dirs(&["top"]))
        );
        assert_eq!(packages.dependents.get(Utf8Path::new("alone")), None);
    }

    /// `schemata.json`'s `scope.selected_by_reason` counts the selected mutants under the
    /// `kind` each reason serializes as.
    #[test]
    fn the_report_counts_selected_mutants_by_the_kind_each_reason_serializes_as() {
        let cause = Cause::OutsideBody {
            file: "src/lib.rs".to_owned(),
            line: 1,
        };
        let reasons = [
            Reason::InDiff,
            Reason::InDiff,
            Reason::Package {
                package: ".".to_owned(),
                cause: cause.clone(),
            },
            Reason::Target {
                package: ".".to_owned(),
                source: "tests/it.rs".to_owned(),
                cause,
            },
            Reason::Test {
                test: "t".to_owned(),
                item: "src/lib.rs: f".to_owned(),
            },
            Reason::Unplanned {
                item: "src/lib.rs: f".to_owned(),
            },
            Reason::Unreached {
                item: "src/lib.rs: f".to_owned(),
            },
            Reason::Full {
                input: FullInput::ConfigDiffers,
            },
        ];
        let record = ScopeRecord {
            map: "map.json".into(),
            full_input: None,
            reasons: reasons
                .iter()
                .enumerate()
                .map(|(index, reason)| (format!("m{index}"), reason.clone()))
                .collect(),
            base: None,
            at_map: HashMap::new(),
            marked_tests: BTreeSet::new(),
            verdict_holds: false,
        };
        let mut expected = serde_json::Map::new();
        for reason in &reasons {
            let kind = serde_json::to_value(reason).unwrap()["kind"]
                .as_str()
                .unwrap()
                .to_owned();
            let count = expected.get(&kind).and_then(serde_json::Value::as_u64);
            expected.insert(kind, (count.unwrap_or(0) + 1).into());
        }
        let report = serde_json::to_value(record.report()).unwrap();
        assert_eq!(
            report["selected_by_reason"],
            serde_json::Value::Object(expected)
        );
        assert_eq!(report["selected_by_reason"]["in_diff"], 2);
    }

    #[test]
    #[expect(
        clippy::type_complexity,
        clippy::semicolon_if_nothing_returned,
        reason = "the plan's verbatim test, as rustfmt lays it out"
    )]
    fn a_map_that_differs_from_this_run_in_what_shapes_a_plan_runs_full() {
        let mut map = CoverageMap::empty();
        map.machine.os = std::env::consts::OS.to_owned();
        map.machine.arch = std::env::consts::ARCH.to_owned();
        map.cargo_mutants_commit = Some("1111111".to_owned());
        let today = Today::from_map(&map);
        assert_eq!(map_differs(&map, &today), None);
        // Another host of the same target scopes a run, and so does a build that knows
        // no commit, such as one from crates.io.
        let mut bigger = map.clone();
        bigger.machine.logical_cpus = 64;
        assert_eq!(map_differs(&bigger, &today), None);
        let mut uncommitted = map.clone();
        uncommitted.cargo_mutants_commit = None;
        assert_eq!(map_differs(&uncommitted, &today), None);
        let cases: [(&str, fn(&mut CoverageMap)); 7] = [
            ("version_differs", |m| {
                m.cargo_mutants_version = "0.0.0-other".to_owned()
            }),
            ("version_differs", |m| {
                m.cargo_mutants_commit = Some("2222222".to_owned())
            }),
            ("arguments_differ", |m| {
                m.arguments.push("--features=f".to_owned())
            }),
            ("arguments_differ", |m| m.packages.push("other".to_owned())),
            ("config_differs", |m| {
                m.config_hash = Some("0123456789abcdef".to_owned())
            }),
            ("machine_differs", |m| m.machine.os = "plan9".to_owned()),
            ("machine_differs", |m| m.machine.arch = "sparc".to_owned()),
        ];
        for (kind, change) in cases {
            let mut other = map.clone();
            change(&mut other);
            assert_eq!(
                map_differs(&other, &today).map(|f| f.kind()),
                Some(kind),
                "{kind}"
            );
        }
    }
}
