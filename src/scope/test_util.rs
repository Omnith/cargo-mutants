//! Builders for the scope module's tests.

use std::collections::BTreeSet;

use camino::{Utf8Path, Utf8PathBuf};
use similar::TextDiff;

use super::diff::Changes;
use super::resolve::{Resolution, resolve};
use super::tree::{CrateRoot, Tree};
use super::{ForeignNames, FullInput, Probed};

/// A tree of `files`, path and text. Each `src/lib.rs` is the root of a library crate
/// named for its package directory, or `p` at the top, each `tests/<name>.rs` the root
/// of a test crate `<name>`, and each `build.rs` the root of a build script. Files that
/// aren't Rust are left out.
pub(crate) fn tree(files: &[(&str, &str)]) -> Tree {
    try_tree(files).unwrap()
}

/// The same, without unwrapping.
pub(crate) fn try_tree(files: &[(&str, &str)]) -> Result<Tree, FullInput> {
    let sources = files
        .iter()
        .filter(|(path, _)| Utf8Path::new(path).extension() == Some("rs"))
        .map(|(path, text)| (Utf8PathBuf::from(*path), (*text).to_owned()))
        .collect::<Vec<_>>();
    let crates = sources
        .iter()
        .filter_map(|(path, _)| crate_root(path))
        .collect::<Vec<_>>();
    Tree::parse(sources, &crates, &BTreeSet::new())
}

/// The crate `path` is the root of, by the layout [`tree`] describes.
fn crate_root(path: &Utf8Path) -> Option<CrateRoot> {
    let file_name = path.file_name()?;
    let parent = path.parent()?;
    let (package_dir, name, build_script, test_only) = if file_name == "build.rs" {
        (
            parent.to_owned(),
            "build_script_build".to_owned(),
            true,
            false,
        )
    } else if file_name == "lib.rs" && parent.file_name() == Some("src") {
        let package_dir = parent.parent()?.to_owned();
        let name = package_dir.file_name().unwrap_or("p").replace('-', "_");
        (package_dir, name, false, false)
    } else if parent.file_name() == Some("tests") {
        let package_dir = parent.parent()?.to_owned();
        let name = path.file_stem()?.replace('-', "_");
        (package_dir, name, false, true)
    } else {
        return None;
    };
    Some(CrateRoot {
        name,
        root: path.to_owned(),
        package_dir,
        build_script,
        proc_macro: false,
        test_only,
    })
}

/// A set of owned strings, for comparing with a resolution's marks.
pub(crate) fn set<const N: usize>(items: [&str; N]) -> BTreeSet<String> {
    items.into_iter().map(str::to_owned).collect()
}

/// The unified diff from `base` to `head` of one file at `path`, with `a/` and `b/`
/// prefixes, as `git diff` writes it.
pub(crate) fn unified(path: &str, base: &str, head: &str) -> String {
    TextDiff::from_lines(base, head)
        .unified_diff()
        .header(&format!("a/{path}"), &format!("b/{path}"))
        .to_string()
}

/// The head of `base` with `from` replaced once by `to`. A `from` that `base` does not
/// hold would leave the head equal to the base, so it panics.
pub(crate) fn edited(base: &str, from: &str, to: &str) -> String {
    assert!(base.contains(from), "{from:?} is not in the base");
    base.replacen(from, to, 1)
}

/// Owned files as the selection helpers take them.
pub(crate) fn as_refs<'f>(files: &'f [(&'f str, String)]) -> Vec<(&'f str, &'f str)> {
    files
        .iter()
        .map(|(path, text)| (*path, text.as_str()))
        .collect()
}

/// The change from the files `base` to the files `head`: every path either one names,
/// diffed as `git diff` writes it.
pub(crate) fn diff_of(base: &[(&str, &str)], head: &[(&str, &str)]) -> Changes {
    let text_of = |files: &[(&str, &str)], path: &str| {
        files
            .iter()
            .find(|(p, _)| *p == path)
            .map_or("", |(_, text)| *text)
            .to_owned()
    };
    let paths = base
        .iter()
        .chain(head)
        .map(|(path, _)| *path)
        .collect::<BTreeSet<_>>();
    let diff = paths
        .iter()
        .map(|path| unified(path, &text_of(base, path), &text_of(head, path)))
        .collect::<String>();
    Changes::parse(&diff).unwrap()
}

/// Resolve the change from the tree `base` to the tree `head`, with the method names of
/// a typical `std` as foreign, and no macro coverage probed.
pub(crate) fn resolved(base: &[(&str, &str)], head: &[(&str, &str)]) -> Resolution {
    resolved_with(base, head, &default_foreign())
}

/// The same, with the foreign method names given.
pub(crate) fn resolved_with(
    base: &[(&str, &str)],
    head: &[(&str, &str)],
    foreign: &ForeignNames,
) -> Resolution {
    resolve_both(base, head, foreign, NOT_PROBED)
}

/// The same, with the macro coverage given.
#[expect(
    clippy::trivially_copy_pass_by_ref,
    reason = "the plan's macro tests pass `&Probed`"
)]
pub(crate) fn resolved_probed(
    base: &[(&str, &str)],
    head: &[(&str, &str)],
    probed: &Probed,
) -> Resolution {
    resolve_both(base, head, &default_foreign(), *probed)
}

/// Neither place a probe could find macro coverage.
const NOT_PROBED: Probed = Probed {
    macro_at_invocation: false,
    macro_at_definition: false,
};

fn default_foreign() -> ForeignNames {
    ForeignNames::from_names(["len", "clone", "to_string", "fmt", "drop"])
}

/// Build both trees, diff every path either one names, and resolve the diff.
fn resolve_both(
    base: &[(&str, &str)],
    head: &[(&str, &str)],
    foreign: &ForeignNames,
    probed: Probed,
) -> Resolution {
    resolve(
        &tree(base),
        &tree(head),
        &diff_of(base, head),
        foreign,
        &probed,
    )
}
