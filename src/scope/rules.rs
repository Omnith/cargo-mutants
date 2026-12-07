//! What each changed line of a diff marks.
//!
//! A line of test-only code marks each test target that compiles it. Any other line of a
//! Rust file that holds a token marks its package. A line that holds no token marks
//! nothing. A build input, or a file no crate root reaches, is an input no rule resolves
//! (design, Part 2).

use std::collections::BTreeMap;

use camino::{Utf8Path, Utf8PathBuf};

use super::diff::{Changes, FileChange};
use super::literals;
use super::tree::{CrateRoot, Place, Tree};
use super::{Cause, FullInput};

/// One thing a changed line marks.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Mark {
    /// A change in production code of the package at `package_dir`. Every mutant of that
    /// package and of its dependents runs, and every mutant a test of those packages
    /// executed at the map.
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
pub(crate) enum Resolution {
    /// Every mark: one per package and one per test target.
    Marked(Vec<Mark>),
    /// An input no rule resolves, so every mutant runs.
    Unresolved(FullInput),
}

/// Resolve every changed line to marks.
///
/// Each line is read in the tree of its side: a deleted base line at the base, and an
/// inserted head line at the head. A build input, a file no crate root reaches, or a
/// `.rs` patch with no hunks is an input no rule resolves, and the first one stops the
/// resolution. A line that holds no token marks nothing. A line of test-only code marks
/// each test target that compiles it. Any other line marks its package (design, Part 2).
pub(crate) fn resolve(base: &Tree, head: &Tree, changes: &Changes) -> Resolution {
    let rules = Rules { base, head };
    let mut marks = Marks::default();
    match changes
        .files
        .iter()
        .try_for_each(|change| rules.file(change, &mut marks))
    {
        Ok(()) => Resolution::Marked(marks.into_vec()),
        Err(input) => Resolution::Unresolved(input),
    }
}

/// The side of the diff a changed line is read on.
#[derive(Debug, Clone, Copy)]
enum Side {
    Base,
    Head,
}

/// What a resolution reads: both trees.
struct Rules<'t> {
    base: &'t Tree,
    head: &'t Tree,
}

impl Rules<'_> {
    fn tree(&self, side: Side) -> &Tree {
        match side {
            Side::Base => self.base,
            Side::Head => self.head,
        }
    }

    /// Mark what one changed file's lines reach, or give the input no rule resolves.
    fn file(&self, change: &FileChange, marks: &mut Marks) -> Result<(), FullInput> {
        let path = &change.path;
        let base_path = change.base_path.as_ref().unwrap_or(path);
        if let Some(input) = [path, base_path]
            .into_iter()
            .find(|named| literals::is_build_input(named))
        {
            return Err(FullInput::BuildInput {
                file: input.to_string(),
            });
        }
        if path.extension() != Some("rs") {
            return Err(FullInput::UnreachedFile {
                file: path.to_string(),
            });
        }
        if change.whole_file {
            return Err(FullInput::BaseText {
                file: path.to_string(),
            });
        }
        if base_path == path {
            for &line in &change.base_lines {
                self.line(Side::Base, base_path, line, marks)?;
            }
            for &line in &change.head_lines {
                self.line(Side::Head, path, line, marks)?;
            }
        } else {
            self.renamed(path, base_path, marks)?;
        }
        self.included(change, base_path, marks);
        Ok(())
    }

    /// A renamed file takes the package rule for each root that reaches either of its
    /// paths. No line of it is read.
    fn renamed(
        &self,
        path: &Utf8Path,
        base_path: &Utf8Path,
        marks: &mut Marks,
    ) -> Result<(), FullInput> {
        let roots = self
            .base
            .roots_of(base_path)
            .into_iter()
            .chain(self.head.roots_of(path))
            .collect::<Vec<_>>();
        if roots.is_empty() {
            return Err(FullInput::UnreachedFile {
                file: path.to_string(),
            });
        }
        marks.packages(&roots, || Cause::RenamedFile {
            file: path.to_string(),
            base_path: base_path.to_string(),
        });
        Ok(())
    }

    /// A file that a crate names in an `include_str!`, `include_bytes!` or `include!`,
    /// and does not otherwise reach, is that crate's data: its package takes the package
    /// rule, at the file's first changed line.
    fn included(&self, change: &FileChange, base_path: &Utf8Path, marks: &mut Marks) {
        let Some(&line) = change
            .base_lines
            .first()
            .or_else(|| change.head_lines.first())
        else {
            return;
        };
        for (tree, file) in [(self.base, base_path), (self.head, &change.path)] {
            marks.packages(&tree.includers(file), || Cause::IncludedFile {
                file: file.to_string(),
                line,
            });
        }
    }

    /// Mark what `line` of `file`, read on `side`, reaches.
    fn line(
        &self,
        side: Side,
        file: &Utf8Path,
        line: usize,
        marks: &mut Marks,
    ) -> Result<(), FullInput> {
        let tree = self.tree(side);
        let Some(place) = tree.place(file, line) else {
            return Err(FullInput::UnreachedFile {
                file: file.to_string(),
            });
        };
        let roots = tree.roots_of(file);
        let file_name = || file.to_string();
        match place {
            Place::NoToken => (),
            Place::TestOnly => {
                for root in roots.iter().filter(|root| !root.build_script) {
                    marks.target(root, || Cause::TestOnly {
                        file: file_name(),
                        line,
                    });
                }
            }
            Place::Production => marks.packages(&roots, || Cause::Production {
                file: file_name(),
                line,
            }),
        }
        Ok(())
    }
}

/// The marks found so far: one per package and one per test target, each as its first
/// changed line made it.
#[derive(Debug, Default)]
struct Marks {
    packages: BTreeMap<Utf8PathBuf, Mark>,
    /// By package directory and crate root.
    targets: BTreeMap<(Utf8PathBuf, Utf8PathBuf), Mark>,
}

impl Marks {
    /// Mark the package of each of `roots`, with `cause`.
    fn packages(&mut self, roots: &[&CrateRoot], cause: impl Fn() -> Cause) {
        for root in roots {
            self.packages
                .entry(root.package_dir.clone())
                .or_insert_with(|| Mark::Package {
                    package_dir: root.package_dir.clone(),
                    cause: cause(),
                });
        }
    }

    /// Mark the test target whose crate root is `root`, with `cause`.
    fn target(&mut self, root: &CrateRoot, cause: impl FnOnce() -> Cause) {
        let source = root
            .root
            .strip_prefix(&root.package_dir)
            .unwrap_or(&root.root)
            .to_owned();
        self.targets
            .entry((root.package_dir.clone(), source.clone()))
            .or_insert_with(|| Mark::Target {
                package_dir: root.package_dir.clone(),
                source,
                cause: cause(),
            });
    }

    fn into_vec(self) -> Vec<Mark> {
        self.packages
            .into_values()
            .chain(self.targets.into_values())
            .collect()
    }
}

#[cfg(test)]
impl Mark {
    /// The mark as `package <dir> <cause kind>` or `target <dir> <source> <cause kind>`,
    /// with `.` for the root package.
    fn rendered(&self) -> String {
        match self {
            Mark::Package { package_dir, cause } => {
                format!(
                    "package {} {}",
                    super::display_dir(package_dir),
                    super::test_util::kind_of(cause)
                )
            }
            Mark::Target {
                package_dir,
                source,
                cause,
            } => format!(
                "target {} {source} {}",
                super::display_dir(package_dir),
                super::test_util::kind_of(cause)
            ),
        }
    }
}

#[cfg(test)]
impl Resolution {
    /// Each mark, rendered, or the one string `full <kind>` when an input is unresolved,
    /// so that an expected empty set fails on it.
    fn marked(&self) -> std::collections::BTreeSet<String> {
        match self {
            Resolution::Marked(marks) => marks.iter().map(Mark::rendered).collect(),
            Resolution::Unresolved(input) => [format!("full {}", input.kind())].into(),
        }
    }
}

#[cfg(test)]
mod test {
    use std::collections::BTreeSet;

    use indoc::indoc;

    use super::*;
    use crate::scope::test_util::{as_refs, diff_of, edited, set, tree};

    /// The marks of the change from the files `base` to the files `head`, rendered.
    fn marked(base: &[(&str, &str)], head: &[(&str, &str)]) -> BTreeSet<String> {
        resolve(&tree(base), &tree(head), &diff_of(base, head)).marked()
    }

    /// Each changed line marks its package, or the test targets that compile it, or
    /// nothing when it holds no token. A doc comment holds a token.
    #[test]
    fn a_changed_line_marks_its_package_or_its_test_targets() {
        let lib = indoc! {"
            //! Rows.
            macro_rules! twice {
                ($e:expr) => {
                    $e * 2
                };
            }
            pub fn f(n: u32) -> u32 {
                let m = n + 1;
                twice!(m)
            }
            pub const fn k(n: u32) -> u32 {
                n + 3
            }
            // a note
            /// Two.
            pub fn h() -> u32 {
                2
            }
            #[cfg(test)]
            mod tests {
                #[test]
                fn t() {
                    assert_eq!(super::h(), 2);
                }
            }
        "};
        let build = "fn main() {\n    let _ = 1;\n}\n";
        let common = "pub fn setup() -> u32 {\n    7\n}\n";
        let a = "mod common;\n#[test]\nfn a() {\n    assert_eq!(common::setup(), 7);\n}\n";
        let b = "mod common;\n#[test]\nfn b() {\n    assert_eq!(common::setup(), 7);\n}\n";
        let base = [
            ("src/lib.rs", lib),
            ("build.rs", build),
            ("tests/a.rs", a),
            ("tests/b.rs", b),
            ("tests/common/mod.rs", common),
        ];
        let production: &[&str] = &["package . production"];
        let rows: [(&str, &str, &str, &[&str]); 14] = [
            // Any production line that holds a token, in a body or not.
            ("src/lib.rs", "let m = n + 1;", "let m = n + 2;", production),
            // A deleted line is read at the base, and an inserted one at the head.
            ("src/lib.rs", "    let m = n + 1;\n", "", production),
            (
                "src/lib.rs",
                "    let m = n + 1;\n",
                "    let m = n + 1;\n    let _ = m;\n",
                production,
            ),
            ("src/lib.rs", "twice!(m)", "twice!(m + 0)", production),
            ("src/lib.rs", "$e * 2", "$e * 3", production),
            ("src/lib.rs", "n + 3", "n + 4", production),
            ("build.rs", "= 1", "= 2", production),
            (
                "src/lib.rs",
                "pub fn h() -> u32 {",
                "pub fn h() -> u64 {",
                production,
            ),
            // A doc comment is an attribute, which a doctest or a macro can read.
            ("src/lib.rs", "/// Two.", "/// Two, always.", production),
            ("src/lib.rs", "//! Rows.", "//! The rows.", production),
            // A comment holds no token, edited or reflowed.
            ("src/lib.rs", "// a note", "// another note", &[]),
            ("src/lib.rs", "// a note", "// a\n// note", &[]),
            // Test-only code marks each test target that compiles it.
            (
                "src/lib.rs",
                "super::h(), 2",
                "super::h(), 3",
                &["target . src/lib.rs test_only"],
            ),
            (
                "tests/common/mod.rs",
                "    7\n",
                "    8\n",
                &[
                    "target . tests/a.rs test_only",
                    "target . tests/b.rs test_only",
                ],
            ),
        ];
        for (file, from, to, expected) in rows {
            let head = base.map(|(path, text)| {
                let text = if path == file {
                    edited(text, from, to)
                } else {
                    text.to_owned()
                };
                (path, text)
            });
            assert_eq!(
                marked(&base, &as_refs(&head)),
                expected
                    .iter()
                    .map(|m| (*m).to_owned())
                    .collect::<BTreeSet<_>>(),
                "{file}: {from}"
            );
        }
        // A renamed file runs the packages of both its paths. Without that, a rename that
        // only inserts lines would lose the old test target's kills.
        let renamed = indoc! {"
            diff --git a/tests/old.rs b/tests/new.rs
            similarity index 80%
            rename from tests/old.rs
            rename to tests/new.rs
            --- a/tests/old.rs
            +++ b/tests/new.rs
            @@ -3,0 +4 @@ fn o() {
            +    assert!(!false);
        "};
        let old = "#[test]\nfn o() {\n    assert!(true);\n}\n";
        let new = "#[test]\nfn o() {\n    assert!(true);\n    assert!(!false);\n}\n";
        let resolution = resolve(
            &tree(&[("src/lib.rs", lib), ("tests/old.rs", old)]),
            &tree(&[("src/lib.rs", lib), ("tests/new.rs", new)]),
            &Changes::parse(renamed).unwrap(),
        );
        assert_eq!(resolution.marked(), set(["package . renamed_file"]));
    }

    /// A `.rs` file that another crate names in an `include_str!` is that crate's data, so
    /// a change to it marks that crate's package as well.
    #[test]
    fn a_rust_file_that_another_crate_includes_marks_that_crate_s_package() {
        let generated = "pub fn g() -> u32 {\n    1\n}\n";
        let base = [
            ("src/lib.rs", "mod generated;\n"),
            ("src/generated.rs", generated),
            (
                "checker/src/lib.rs",
                "pub const SRC: &str = include_str!(\"../../src/generated.rs\");\n",
            ),
        ];
        let changed = edited(generated, "1", "2");
        let head = [base[0], ("src/generated.rs", changed.as_str()), base[2]];
        assert_eq!(
            marked(&base, &head),
            set(["package . production", "package checker included_file"])
        );
    }
}
