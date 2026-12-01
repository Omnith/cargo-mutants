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
#[cfg(test)]
mod test_util;
pub(crate) mod tree;

/// An input the selection rules can't resolve, so every mutant runs. It is recorded as
/// the `full` reason's `input`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum FullInput {
    /// An indexed file that `syn` can't parse.
    Parse { file: String },
    /// A file whose base text the diff can't rebuild: a `.rs` patch with no hunks, or a
    /// hunk whose head lines differ from the tree at its stated range.
    BaseText { file: String },
}

impl FullInput {
    /// The `kind` it serializes as.
    pub(crate) fn kind(&self) -> &'static str {
        match self {
            FullInput::Parse { .. } => "parse",
            FullInput::BaseText { .. } => "base_text",
        }
    }
}
