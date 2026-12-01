//! Select the mutants a diff can affect, from a coverage map of an earlier run.
//!
//! The diff's base side is read at the base B, rebuilt from the tree with the diff
//! reversed. Its head side is read at the head H, the tree being tested. Each changed
//! line resolves to marks: functions, or line ranges whose functions the map knows by
//! extent. The tests the map says executed a mark select the mutants whose plans hold
//! them. An input no rule resolves selects every mutant, and says which input.
//!
//! See `docs/work/coverage-scope/design.md`.

pub(crate) mod diff;
pub(crate) mod lines;
pub(crate) mod paths;
pub(crate) mod resolve;
#[cfg(test)]
mod test_util;
pub(crate) mod tree;
pub(crate) mod typename;

use std::collections::BTreeSet;

use camino::Utf8PathBuf;

/// An input the selection rules can't resolve, so every mutant runs. It is recorded as
/// the `full` reason's `input`.
#[derive(Debug, Clone, PartialEq, Eq)]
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

/// Method names that code outside the workspace also defines, so a call by that name
/// may reach that code rather than the workspace's.
///
/// Read from a word-bounded `fn <name>` in any dependency's source, or in the standard
/// library's source under `<sysroot>/lib/rustlib/src/rust/library`, which `rust-src`
/// installs. Without that directory every name is ambiguous (design, Part 1, probe (c)).
///
/// The caller rule reads it. Until that rule is built, this holds the names it is given.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ForeignNames {
    /// The names, or `None` when no source was read and every name is ambiguous.
    names: Option<BTreeSet<String>>,
}

impl ForeignNames {
    /// Foreign names already known, for tests and for a caller that has read them.
    pub(crate) fn from_names<const N: usize>(names: [&str; N]) -> ForeignNames {
        ForeignNames {
            names: Some(names.into_iter().map(str::to_owned).collect()),
        }
    }

    /// No source was read, so every method name is ambiguous.
    pub(crate) fn unknown() -> ForeignNames {
        ForeignNames { names: None }
    }
}
