//! The method names that code outside the workspace defines.

use std::collections::HashSet;
use std::sync::OnceLock;

use camino::{Utf8Path, Utf8PathBuf};
use regex::Regex;
use serde::Serialize;
use tracing::info;

/// Method names that code outside the workspace also defines, so a call by that name
/// may reach that code rather than the workspace's.
///
/// Read from a word-bounded `fn <name>` in any dependency's source, or in the standard
/// library's source under `<sysroot>/lib/rustlib/src/rust/library`, which `rust-src`
/// installs. Without that directory every name is ambiguous (design, Part 1, probe (c)).
#[derive(Debug)]
pub(crate) struct ForeignNames {
    /// The directories whose `.rs` files are read on the first query.
    dirs: Vec<Utf8PathBuf>,
    /// Why method callers are not resolved, when every name is ambiguous.
    unresolved: Option<String>,
    /// The names read from `dirs`.
    names: OnceLock<HashSet<String>>,
}

/// Whether method callers resolve, as `scope.method_callers` records it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub(crate) struct MethodCallers {
    pub resolved: bool,
    /// Why not, naming the directory that was looked for.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
}

impl ForeignNames {
    /// The names that `dependency_dirs` and the standard library's source under
    /// `sysroot` define, read on the first query.
    ///
    /// Without the standard library's source, or with no sysroot, every name is ambiguous,
    /// and the run says so once, here.
    pub(crate) fn scan(
        mut dependency_dirs: Vec<Utf8PathBuf>,
        sysroot: Option<&Utf8Path>,
    ) -> ForeignNames {
        let unresolved = match sysroot {
            None => {
                Some("the sysroot is unknown, so rust-src's library was not looked for".to_owned())
            }
            Some(sysroot) => {
                let library = sysroot.join(LIBRARY);
                if library.is_dir() {
                    dependency_dirs.push(library);
                    None
                } else {
                    Some(format!(
                        "{library} does not exist: install the rust-src component"
                    ))
                }
            }
        };
        if let Some(reason) = &unresolved {
            info!("Method callers are not resolved: {reason}");
        }
        ForeignNames {
            dirs: dependency_dirs,
            unresolved,
            names: OnceLock::new(),
        }
    }

    /// Foreign names already known, for tests and for a caller that has read them.
    pub(crate) fn from_names<const N: usize>(names: [&str; N]) -> ForeignNames {
        ForeignNames {
            dirs: Vec::new(),
            unresolved: None,
            names: OnceLock::from(names.into_iter().map(str::to_owned).collect::<HashSet<_>>()),
        }
    }

    /// No source was read, so every method name is ambiguous.
    pub(crate) fn unknown() -> ForeignNames {
        ForeignNames {
            dirs: Vec::new(),
            unresolved: Some("no foreign method names were read".to_owned()),
            names: OnceLock::new(),
        }
    }

    /// Whether a method call by `name` may reach code outside the workspace.
    pub(crate) fn is_ambiguous(&self, name: &str) -> bool {
        self.unresolved.is_some()
            || self
                .names
                .get_or_init(|| read_names(&self.dirs))
                .contains(name)
    }

    /// Whether method callers resolve, and why not.
    pub(crate) fn method_callers(&self) -> MethodCallers {
        MethodCallers {
            resolved: self.unresolved.is_none(),
            reason: self.unresolved.clone(),
        }
    }
}

/// Where `rust-src` puts the standard library's source under a sysroot.
const LIBRARY: &str = "lib/rustlib/src/rust/library";

/// Every name a word-bounded `fn <name>` defines in a `.rs` file under `dirs`. A file or
/// directory that can't be read is skipped.
fn read_names(dirs: &[Utf8PathBuf]) -> HashSet<String> {
    let pattern = Regex::new(r"\bfn\s+([A-Za-z_][A-Za-z0-9_]*)").expect("the pattern is valid");
    let mut names = HashSet::new();
    let mut pending = dirs
        .iter()
        .map(|dir| dir.as_std_path().to_owned())
        .collect::<Vec<_>>();
    while let Some(dir) = pending.pop() {
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            let Ok(file_type) = entry.file_type() else {
                continue;
            };
            if file_type.is_dir() {
                pending.push(path);
            } else if path.extension().is_some_and(|ext| ext == "rs")
                && let Ok(text) = std::fs::read_to_string(&path)
            {
                names.extend(pattern.captures_iter(&text).map(|c| c[1].to_owned()));
            }
        }
    }
    names
}

#[cfg(test)]
mod test {
    use camino::{Utf8Path, Utf8PathBuf};

    use super::{ForeignNames, MethodCallers};

    /// Write a sysroot under `dir` whose `rust-src` library defines `len`, `write` and `push`,
    /// as the real one does, and return its path.
    fn sysroot_with_library(dir: &Utf8Path) -> Utf8PathBuf {
        let sysroot = dir.join("sysroot");
        let library = sysroot.join("lib/rustlib/src/rust/library");
        for (file, text) in [
            (
                "core/src/slice/mod.rs",
                "impl<T> [T] {\n    pub const fn len(&self) -> usize { 0 }\n}\n",
            ),
            (
                "std/src/io/mod.rs",
                "pub trait Write {\n    fn write(&mut self, buf: &[u8]) -> usize;\n}\n",
            ),
            (
                "alloc/src/vec/mod.rs",
                "impl<T> Vec<T> {\n    pub fn push(&mut self, value: T) {}\n}\n",
            ),
        ] {
            let path = library.join(file);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, text).unwrap();
        }
        sysroot
    }

    #[test]
    fn with_rust_src_the_standard_library_s_method_names_are_ambiguous_and_others_are_not() {
        let dir = tempfile::tempdir().unwrap();
        let root = Utf8Path::from_path(dir.path()).unwrap();
        let sysroot = sysroot_with_library(root);
        let dep = root.join("dep");
        std::fs::create_dir_all(dep.join("src")).unwrap();
        std::fs::write(
            dep.join("src/lib.rs"),
            "impl Meter {\n    pub fn frobnicate(&self) {}\n}\n",
        )
        .unwrap();
        let foreign = ForeignNames::scan(vec![dep], Some(sysroot.as_path()));
        for name in ["len", "write", "push", "frobnicate"] {
            assert!(foreign.is_ambiguous(name), "{name}");
        }
        assert!(!foreign.is_ambiguous("frob"));
        assert!(!foreign.is_ambiguous("reading"));
        assert_eq!(
            foreign.method_callers(),
            MethodCallers {
                resolved: true,
                reason: None
            }
        );
    }

    #[test]
    fn without_rust_src_every_method_name_is_ambiguous_and_the_record_says_where_it_looked() {
        let dir = tempfile::tempdir().unwrap();
        let sysroot = Utf8Path::from_path(dir.path()).unwrap().join("sysroot");
        std::fs::create_dir_all(&sysroot).unwrap();
        let foreign = ForeignNames::scan(Vec::new(), Some(sysroot.as_path()));
        assert!(foreign.is_ambiguous("reading"));
        let callers = foreign.method_callers();
        assert!(!callers.resolved);
        let reason = callers.reason.unwrap();
        assert!(
            reason.contains("rust-src") && reason.contains(sysroot.as_str()),
            "{reason}"
        );
    }
}
