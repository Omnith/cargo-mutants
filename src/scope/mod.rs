//! Select the mutants a diff can affect, from a coverage map of an earlier run.
//!
//! The diff's base side is read at the base B, rebuilt from the tree with the diff
//! reversed. Its head side is read at the head H, the tree being tested. Each changed
//! line resolves to marks: functions, or line ranges whose functions the map knows by
//! extent. The tests the map says executed a mark select the mutants whose plans hold
//! them. An input no rule resolves selects every mutant, and says which input.
//!
//! See `docs/work/coverage-scope/design.md`.

pub(crate) mod callers;
pub(crate) mod diff;
pub(crate) mod displace;
pub(crate) mod foreign;
pub(crate) mod lines;
pub(crate) mod literals;
pub(crate) mod paths;
pub(crate) mod resolve;
pub(crate) mod select;
#[cfg(test)]
mod test_util;
pub(crate) mod tree;
pub(crate) mod typename;

pub(crate) use foreign::ForeignNames;

use std::collections::{BTreeMap, BTreeSet};

use camino::Utf8PathBuf;
use serde::Serialize;

/// Why a mutant was selected: `selection_reason` on each mutant's record in
/// `schemata.json`, and in `--list --json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub(crate) enum Reason {
    /// It is on a line the diff changed.
    InDiff,
    /// It is on a line that differs between the map's tree and the base.
    ChangedSinceMap,
    /// A test in its plan executed `item`, which the diff marked.
    Test {
        test: String,
        item: String,
        because: Because,
    },
    /// A new item takes over `target`, which `test` executed. `shape` is 1 to 3.
    Displaced {
        shape: u8,
        target: String,
        test: String,
    },
    /// Its plan is `all`, and the diff marked `item` in its selection.
    Unplanned { item: String },
    /// Its plan is `none`, and `item` is a new impl or an added derive in its package.
    NewlyViable { item: String },
    /// Every mutant runs, because of `input`.
    Full { input: FullInput },
}

/// Which rule marked the item a test executed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Because {
    Changed,
    Names,
    Module,
    Literal,
    Macro,
    Derived,
    Calls,
}

/// Where a change reaches every test through the build, read from `cargo metadata`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Packages {
    /// Proc-macro packages, and the workspace packages that a build script or a
    /// proc-macro depends on, by directory from the tree root.
    pub compile_time: BTreeSet<Utf8PathBuf>,
    /// The workspace packages the invocation's packages depend on, dev and build
    /// dependencies included, by directory from the tree root.
    pub depended_on: BTreeSet<Utf8PathBuf>,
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
    /// A changed `cfg` or `cfg_attr` attribute line, which turns items on or off with no
    /// item changing.
    CfgChanged { file: String, line: usize },
    /// A changed line that is not blank and not a comment, which no item holds.
    UnheldLine { file: String, line: usize },
    /// A renamed `.rs` file, whose base side the head's path can't resolve.
    RenamedFile {
        file: String,
        base_path: Utf8PathBuf,
    },
    /// A new `impl Drop` for a type the base has, which changes what every value of the
    /// type does when it goes out of scope, wherever that is.
    NewDropImpl {
        file: String,
        line: usize,
        item: String,
    },
    /// A changed item-position macro invocation, or one a changed `macro_rules!` reaches,
    /// whose generated code [`PROBED`] cannot place.
    ItemMacro { file: String, line: usize },
    /// A changed line holding `derive(` that no parsed type holds, such as one inside a
    /// macro invocation, so the type it derives for is unknown.
    UnattributedDerive { file: String, line: usize },
    /// A change to a type that carries an attribute macro outside
    /// [`typename::COMPANIONS`], which can generate types from the type's fields.
    UnknownGenerator {
        file: String,
        line: usize,
        item: String,
        generator: String,
    },
    /// A change that reaches a `macro_rules!` whose transcriber emits a derived type under
    /// a name the fork can't read.
    MacroDerivedType {
        file: String,
        line: usize,
        macro_name: String,
    },
    /// Another cargo-mutants version, or another map version, wrote the map: `map` is
    /// its cargo-mutants version.
    VersionDiffers { map: String },
    /// The map's arguments or packages differ from this run's: `map` is its arguments.
    ArgumentsDiffer { map: Vec<String> },
    /// The map's configuration file differs from this run's.
    ConfigDiffers,
    /// A marked function or test whose lines at the base hold `line`, which changed since
    /// the map. A change since the map may have strengthened it, and the branch may undo
    /// that.
    LaggedSpan {
        file: String,
        line: usize,
        item: String,
    },
    /// A test the marks reach that the base tree does not hold, such as one a macro
    /// generates.
    TestNotInTree { test: String },
    /// A mark that no test executed, in a selection whose coverage is incomplete.
    UnobservedChange { item: String },
    /// A mutant whose position and description match no mutant of the map.
    MutantNotInMap { mutant: String },
    /// A changed file inside a package that no string literal names.
    UnnamedPackageFile { file: String },
    /// A changed file in a package the invocation depends on, whose code no test of the
    /// map executed.
    UnmappedPackage { file: String, package: String },
    /// A changed file in a package whose code runs at compile time: a proc-macro, or a
    /// dependency of a build script or a proc-macro.
    CompileTimePackage { file: String, package: String },
    /// A changed file in a build script's target, or one a build script names.
    BuildScript { file: String },
    /// A changed file that changes how crates build, such as `Cargo.lock`.
    BuildInput { file: String },
}

impl FullInput {
    /// The `kind` it serializes as.
    pub(crate) fn kind(&self) -> &'static str {
        match self {
            FullInput::Parse { .. } => "parse",
            FullInput::BaseText { .. } => "base_text",
            FullInput::CfgChanged { .. } => "cfg_changed",
            FullInput::UnheldLine { .. } => "unheld_line",
            FullInput::RenamedFile { .. } => "renamed_file",
            FullInput::NewDropImpl { .. } => "new_drop_impl",
            FullInput::ItemMacro { .. } => "item_macro",
            FullInput::UnattributedDerive { .. } => "unattributed_derive",
            FullInput::UnknownGenerator { .. } => "unknown_generator",
            FullInput::MacroDerivedType { .. } => "macro_derived_type",
            FullInput::VersionDiffers { .. } => "version_differs",
            FullInput::ArgumentsDiffer { .. } => "arguments_differ",
            FullInput::ConfigDiffers => "config_differs",
            FullInput::LaggedSpan { .. } => "lagged_span",
            FullInput::TestNotInTree { .. } => "test_not_in_tree",
            FullInput::UnobservedChange { .. } => "unobserved_change",
            FullInput::MutantNotInMap { .. } => "mutant_not_in_map",
            FullInput::UnnamedPackageFile { .. } => "unnamed_package_file",
            FullInput::UnmappedPackage { .. } => "unmapped_package",
            FullInput::CompileTimePackage { .. } => "compile_time_package",
            FullInput::BuildScript { .. } => "build_script",
            FullInput::BuildInput { .. } => "build_input",
        }
    }
}

/// What the compiled probe measured about where coverage lands for code a
/// `macro_rules!` invocation generates (`docs/work/coverage-scope/design.md`, Measured 16).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Probed {
    /// A `macro_rules!`-generated function's coverage overlaps its invocation.
    pub macro_at_invocation: bool,
    /// It lies inside the `macro_rules!` definition.
    pub macro_at_definition: bool,
}

/// Where coverage lands for the code a `macro_rules!` invocation generates, measured in
/// `docs/work/coverage-scope/design.md`, Measured 16: an item-position invocation's
/// functions have their regions in the definition, none at the invocation. Run that probe
/// again before changing this.
pub(crate) const PROBED: Probed = Probed {
    macro_at_invocation: false,
    macro_at_definition: true,
};

#[cfg(test)]
impl Reason {
    /// The reason as `in_diff`, `test <test> <item>` and so on, as the selection tests
    /// compare it.
    pub(crate) fn rendered(&self) -> String {
        match self {
            Reason::InDiff => "in_diff".to_owned(),
            Reason::ChangedSinceMap => "changed_since_map".to_owned(),
            Reason::Test { test, item, .. } => format!("test {test} {item}"),
            Reason::Displaced {
                shape,
                target,
                test,
            } => format!("displaced {shape} {target} {test}"),
            Reason::Unplanned { item } => format!("unplanned {item}"),
            Reason::NewlyViable { item } => format!("newly_viable {item}"),
            Reason::Full { input } => format!("full {}", input.kind()),
        }
    }
}
