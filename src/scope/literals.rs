//! Resolve a changed file that isn't Rust to the code that names it in a string literal,
//! such as `include_str!("../data/x.txt")` or `concat!(env!("CARGO_MANIFEST_DIR"),
//! "/tests/fixture")`.
//!
//! A test may build a path from pieces no literal shows. So a changed file inside a
//! package that no literal names runs every mutant, and one outside every package marks
//! nothing, unless the build reads it. A file a build script names runs every mutant,
//! because the script's output reaches every test.

use std::str::FromStr;

use camino::{Utf8Path, Utf8PathBuf};
use proc_macro2::TokenStream;

use super::tree::Tree;
use crate::schemata::reads::{normalize, string_literals};

/// A string literal of an indexed file, at its line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Literal {
    pub file: Utf8PathBuf,
    pub line: usize,
    /// The paths it can name, joined to its file's directory, to its package's
    /// directory and to the tree root, without those that name one of those three.
    paths: Vec<Utf8PathBuf>,
    /// The directory of its package, below which a directory it names must be.
    package_dir: Utf8PathBuf,
}

impl Literal {
    /// Whether the literal names `changed`, or a directory strictly below its package's
    /// directory that holds it.
    pub(crate) fn names(&self, changed: &Utf8Path) -> bool {
        self.paths.iter().any(|path| {
            path == changed
                || (changed.starts_with(path)
                    && path.starts_with(&self.package_dir)
                    && *path != self.package_dir)
        })
    }
}

/// Every string literal of every file `tree` indexes, with the paths each can name.
/// A file that does not tokenize holds none.
pub(crate) fn literals(tree: &Tree) -> Vec<Literal> {
    let mut found = Vec::new();
    for (file, text) in tree.files() {
        let Ok(tokens) = TokenStream::from_str(text) else {
            continue;
        };
        let file_dir = file.parent().unwrap_or(Utf8Path::new(""));
        let package_dir = tree.package_of(file).unwrap_or(Utf8Path::new(""));
        let mut values = Vec::new();
        string_literals(tokens, &mut values);
        for (value, line) in values {
            let relative = value.trim_start_matches('/');
            let mut paths = Vec::new();
            for base in [file_dir, package_dir, Utf8Path::new("")] {
                let Some(joined) = normalize(&format!("{base}/{relative}")) else {
                    continue;
                };
                let joined = Utf8PathBuf::from(joined);
                // One that names the root, the package or the literal's own directory
                // names every path in it.
                if joined.as_str().is_empty() || joined == package_dir || joined == file_dir {
                    continue;
                }
                if !paths.contains(&joined) {
                    paths.push(joined);
                }
            }
            if !paths.is_empty() {
                found.push(Literal {
                    file: file.to_owned(),
                    line,
                    paths,
                    package_dir: package_dir.to_owned(),
                });
            }
        }
    }
    found
}

/// Whether a change to `path` changes how crates build or how their tests run:
/// `Cargo.lock`, any `Cargo.toml`, `rust-toolchain` or `rust-toolchain.toml`, a file under
/// `.cargo/` whose name starts with `config`, or `.config/nextest.toml`.
pub(crate) fn is_build_input(path: &Utf8Path) -> bool {
    let Some(name) = path.file_name() else {
        return false;
    };
    let parent = path.parent().and_then(Utf8Path::file_name);
    matches!(
        name,
        "Cargo.lock" | "Cargo.toml" | "rust-toolchain" | "rust-toolchain.toml"
    ) || (name.starts_with("config") && parent == Some(".cargo"))
        || (name == "nextest.toml" && parent == Some(".config"))
}
