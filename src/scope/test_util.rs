//! Builders for the scope module's tests.

use std::collections::BTreeSet;

use camino::{Utf8Path, Utf8PathBuf};
use similar::TextDiff;

use super::FullInput;
use super::tree::{CrateRoot, Tree};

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
    let (package_dir, name, build_script) = if file_name == "build.rs" {
        (parent.to_owned(), "build_script_build".to_owned(), true)
    } else if file_name == "lib.rs" && parent.file_name() == Some("src") {
        let package_dir = parent.parent()?.to_owned();
        let name = package_dir.file_name().unwrap_or("p").replace('-', "_");
        (package_dir, name, false)
    } else if parent.file_name() == Some("tests") {
        let package_dir = parent.parent()?.to_owned();
        let name = path.file_stem()?.replace('-', "_");
        (package_dir, name, false)
    } else {
        return None;
    };
    Some(CrateRoot {
        name,
        root: path.to_owned(),
        package_dir,
        build_script,
        proc_macro: false,
    })
}

/// A set of owned strings, for comparing with a resolution's marks.
#[expect(dead_code, reason = "the resolution tests of later tasks use it")]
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
