//! What each changed line of a diff marks.
//!
//! A line wholly inside the body of a production function marks that function. A line
//! of test-only code marks each test target that compiles it. Any other line of a Rust
//! file marks its package. A build input, or a file no crate root reaches, is an input
//! no rule resolves (design, Part 2).

use std::ops::RangeInclusive;

use camino::Utf8PathBuf;

use super::{Cause, FullInput};

/// One thing a changed line marks.
#[derive(Debug, Clone, PartialEq, Eq)]
#[allow(
    dead_code,
    reason = "coverage-scope bridge: Task 25's resolver builds it"
)]
pub(crate) enum Mark {
    /// A line wholly inside the body of the production function at `path` of `file`
    /// changed. The tests that executed the function at the map are marked.
    Body {
        file: Utf8PathBuf,
        path: String,
        /// The function's lines at the base, which are its lines at the map, its
        /// attributes and doc comments included.
        lines: RangeInclusive<usize>,
        /// The first changed line that marked it, for a cause that names it.
        line: usize,
        /// The function is test support (`FnItem::support`).
        support: bool,
    },
    /// A change in production code of the package at `package_dir` that the body rule
    /// does not hold. Every mutant of that package and of its dependents runs, and every
    /// mutant a test of those packages executed at the map.
    Package {
        package_dir: Utf8PathBuf,
        cause: Cause,
    },
    /// A change in test-only code that the test target whose crate root is `source`, in
    /// the package at `package_dir`, compiles. Every mutant a test of that target
    /// executed at the map runs, and, for a library's or a binary's own unit tests,
    /// every `none`-plan mutant of that crate.
    Target {
        package_dir: Utf8PathBuf,
        source: Utf8PathBuf,
        cause: Cause,
    },
}

/// What a diff marks, or the input that makes every mutant run.
#[derive(Debug, Clone, PartialEq, Eq)]
#[allow(
    dead_code,
    reason = "coverage-scope bridge: Task 25's resolver builds it"
)]
pub(crate) enum Resolution {
    /// Every mark: at most one per function, one per package and one per test target.
    Marked(Vec<Mark>),
    /// An input no rule resolves, so every mutant runs.
    Unresolved(FullInput),
}
