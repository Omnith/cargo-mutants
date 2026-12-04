//! What each changed line of a diff marks.
//!
//! A line wholly inside the body of a production function marks that function. A line
//! of test-only code marks each test target that compiles it. Any other line of a Rust
//! file marks its package. A build input, or a file no crate root reaches, is an input
//! no rule resolves (design, Part 2).

use std::collections::{BTreeMap, BTreeSet};
use std::ops::RangeInclusive;

use camino::{Utf8Path, Utf8PathBuf};

use super::diff::{Changes, FileChange};
use super::literals;
use super::tree::{CrateRoot, FnItem, Place, Tree};
use super::{Cause, FullInput, Packages};

/// One thing a changed line marks.
#[derive(Debug, Clone, PartialEq, Eq)]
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
pub(crate) enum Resolution {
    /// Every mark: at most one per function, one per package and one per test target.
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
/// each test target that compiles it. A line wholly inside the body of a production
/// function that runs only when a test runs it marks that function. Any other line marks
/// its package (design, Part 2).
#[allow(
    dead_code,
    reason = "coverage-scope bridge: Task 26's `scope_mutants` calls it"
)]
pub(crate) fn resolve(
    base: &Tree,
    head: &Tree,
    changes: &Changes,
    packages: &Packages,
) -> Resolution {
    let rules = Rules {
        base,
        head,
        changes,
        packages,
        macros: base.macro_names() | head.macro_names(),
    };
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

/// Whether the map's verdict on tests run at once holds for this change: every mark is a
/// body edit of production code that is not test support. A change to a test, to a test
/// helper, or outside a body may change what the tests share, and the map's run never ran
/// that alongside its copies.
#[allow(
    dead_code,
    reason = "coverage-scope bridge: Task 26's `scope_mutants` calls it"
)]
pub(crate) fn verdict_holds(resolution: &Resolution) -> bool {
    match resolution {
        Resolution::Marked(marks) => marks
            .iter()
            .all(|mark| matches!(mark, Mark::Body { support: false, .. })),
        Resolution::Unresolved(_) => false,
    }
}

/// The side of the diff a changed line is read on.
#[derive(Debug, Clone, Copy)]
enum Side {
    Base,
    Head,
}

/// What a resolution reads: both trees, the diff, the packages, and the names a
/// `macro_rules!` of either tree defines.
struct Rules<'t> {
    base: &'t Tree,
    head: &'t Tree,
    changes: &'t Changes,
    packages: &'t Packages,
    macros: BTreeSet<String>,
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
        let Some(place) = tree.place(file, line, &self.macros) else {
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
            Place::InBodyItem => marks.packages(&roots, || Cause::ItemInBody {
                file: file_name(),
                line,
            }),
            Place::OutsideBody => marks.packages(&roots, || Cause::OutsideBody {
                file: file_name(),
                line,
            }),
            Place::Body(function) => self.body(side, file, line, function, &roots, marks),
        }
        Ok(())
    }

    /// Mark what a line wholly inside the body of `function` reaches: the base function,
    /// or the package rule for code that runs when a crate builds, or for a head function
    /// that maps to no base function.
    fn body(
        &self,
        side: Side,
        file: &Utf8Path,
        line: usize,
        function: &FnItem,
        roots: &[&CrateRoot],
        marks: &mut Marks,
    ) {
        let compile_time = function.const_fn
            || roots.iter().any(|root| {
                root.build_script || self.packages.compile_time.contains(&root.package_dir)
            });
        if compile_time {
            marks.packages(roots, || Cause::CompileTime {
                file: file.to_string(),
                line,
            });
            return;
        }
        let at_base = match side {
            Side::Base => Some(function),
            Side::Head => self.base_function(file, function),
        };
        match at_base {
            Some(function) => marks.body(function, line),
            None => marks.packages(roots, || Cause::UnknownFunction {
                file: file.to_string(),
                line,
                item: format!("{file}: {}", function.path),
            }),
        }
    }

    /// The base function of the head function `function` of `file`: the one with its
    /// path whose body opens on the base line of the head line that opens its body.
    fn base_function(&self, file: &Utf8Path, function: &FnItem) -> Option<&FnItem> {
        let brace = function.body.as_ref()?.start() - 1;
        let base_brace = self.changes.base_line(file, brace)?;
        self.base.functions_in(file, "").find(|base| {
            base.path == function.path
                && base.body.as_ref().map(|body| *body.start()) == Some(base_brace + 1)
        })
    }
}

/// The marks found so far: one per function, one per package and one per test target,
/// each as its first changed line made it.
#[derive(Debug, Default)]
struct Marks {
    /// By file, path and lines at the base: two functions with one path in one file are
    /// two marks.
    bodies: BTreeMap<(Utf8PathBuf, String, usize, usize), Mark>,
    packages: BTreeMap<Utf8PathBuf, Mark>,
    /// By package directory and crate root.
    targets: BTreeMap<(Utf8PathBuf, Utf8PathBuf), Mark>,
}

impl Marks {
    /// Mark the base function `function` from `line`.
    fn body(&mut self, function: &FnItem, line: usize) {
        let key = (
            function.file.clone(),
            function.path.clone(),
            *function.lines.start(),
            *function.lines.end(),
        );
        self.bodies.entry(key).or_insert_with(|| Mark::Body {
            file: function.file.clone(),
            path: function.path.clone(),
            lines: function.lines.clone(),
            line,
            support: function.support,
        });
    }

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
        self.bodies
            .into_values()
            .chain(self.packages.into_values())
            .chain(self.targets.into_values())
            .collect()
    }
}

#[cfg(test)]
impl Mark {
    /// The mark as `body <file>: <path>`, `package <dir> <cause kind>` or
    /// `target <dir> <source> <cause kind>`, with `.` for the root package.
    fn rendered(&self) -> String {
        match self {
            Mark::Body { file, path, .. } => format!("body {file}: {path}"),
            Mark::Package { package_dir, cause } => {
                format!(
                    "package {} {}",
                    super::display_dir(package_dir),
                    cause.kind()
                )
            }
            Mark::Target {
                package_dir,
                source,
                cause,
            } => format!(
                "target {} {source} {}",
                super::display_dir(package_dir),
                cause.kind()
            ),
        }
    }
}

#[cfg(test)]
impl Resolution {
    /// Each mark, rendered, or none when an input is unresolved.
    pub(crate) fn marked(&self) -> BTreeSet<String> {
        match self {
            Resolution::Marked(marks) => marks.iter().map(Mark::rendered).collect(),
            Resolution::Unresolved(_) => BTreeSet::new(),
        }
    }
}

#[cfg(test)]
mod test {
    use std::collections::BTreeSet;

    use camino::Utf8PathBuf;
    use indoc::indoc;

    use super::*;
    use crate::scope::test_util::{as_refs, diff_of, edited, set, tree};

    /// The marks of the change from the files `base` to the files `head`, rendered.
    fn marked(
        base: &[(&str, &str)],
        head: &[(&str, &str)],
        packages: &Packages,
    ) -> BTreeSet<String> {
        resolve(&tree(base), &tree(head), &diff_of(base, head), packages).marked()
    }

    #[test]
    fn a_changed_line_marks_its_function_its_package_or_its_test_targets() {
        let lib = indoc! {"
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
        let rows: [(&str, &str, &str, &[&str]); 11] = [
            (
                "src/lib.rs",
                "let m = n + 1;",
                "let m = n + 2;",
                &["body src/lib.rs: f"],
            ),
            // A deleted line is read at the base, and an inserted one at the head.
            (
                "src/lib.rs",
                "    let m = n + 1;\n",
                "",
                &["body src/lib.rs: f"],
            ),
            (
                "src/lib.rs",
                "    let m = n + 1;\n",
                "    let m = n + 1;\n    let _ = m;\n",
                &["body src/lib.rs: f"],
            ),
            (
                "src/lib.rs",
                "twice!(m)",
                "twice!(m + 0)",
                &["package . item_in_body"],
            ),
            // Code that runs when a crate builds is not run by a test coverage sees.
            ("src/lib.rs", "n + 3", "n + 4", &["package . compile_time"]),
            ("build.rs", "= 1", "= 2", &["package . compile_time"]),
            (
                "src/lib.rs",
                "pub fn h() -> u32 {",
                "pub fn h() -> u64 {",
                &["package . outside_body"],
            ),
            (
                "src/lib.rs",
                "$e * 2",
                "$e * 3",
                &["package . outside_body"],
            ),
            ("src/lib.rs", "// a note", "// another note", &[]),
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
                marked(&base, &as_refs(&head), &Packages::default()),
                expected
                    .iter()
                    .map(|m| (*m).to_owned())
                    .collect::<BTreeSet<_>>(),
                "{file}: {from}"
            );
        }
        // A package whose code runs when another package builds.
        let compile_time = Packages {
            compile_time: BTreeSet::from([Utf8PathBuf::new()]),
            ..Packages::default()
        };
        let head = [("src/lib.rs", edited(lib, "n + 1", "n + 2"))];
        assert_eq!(
            marked(&base[..1], &as_refs(&head), &compile_time),
            set(["package . compile_time"])
        );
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
            &Packages::default(),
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
            marked(&base, &head, &Packages::default()),
            set(["body src/generated.rs: g", "package checker included_file"])
        );
    }

    /// Two functions with one path in one file, such as `cfg` twins, are two functions at
    /// the map. An inserted line marks the one whose body holds it.
    #[test]
    fn an_inserted_line_marks_its_own_function_of_two_with_one_path() {
        let lib = indoc! {"
            #[cfg(unix)]
            pub fn p() -> u32 {
                1
            }
            #[cfg(not(unix))]
            pub fn p() -> u32 {
                2
            }
        "};
        let base = [("src/lib.rs", lib)];
        let head = edited(lib, "    2\n", "    let _ = 0;\n    2\n");
        let head = [("src/lib.rs", head.as_str())];
        let Resolution::Marked(marks) = resolve(
            &tree(&base),
            &tree(&head),
            &diff_of(&base, &head),
            &Packages::default(),
        ) else {
            panic!("the change is unresolved");
        };
        let bodies = marks
            .iter()
            .map(|mark| match mark {
                Mark::Body { path, lines, .. } => (path.as_str(), lines.clone()),
                other => panic!("{other:?}"),
            })
            .collect::<Vec<_>>();
        assert_eq!(bodies, [("p", 5..=8)]);
    }

    #[test]
    fn the_map_s_concurrency_verdict_holds_only_for_edits_inside_production_function_bodies() {
        let lib = indoc! {r#"
            pub fn a() -> u32 {
                11
            }
            #[cfg(any(test, feature = "testing"))]
            pub mod testing {
                pub fn seed() -> u32 {
                    3
                }
            }
            #[cfg(test)]
            mod tests {
                #[test]
                fn t() {
                    assert_eq!(super::a(), 11);
                }
            }
        "#};
        let holds = |from: &str, to: &str| {
            let base = [("src/lib.rs", lib)];
            let head = [("src/lib.rs", edited(lib, from, to))];
            let head = as_refs(&head);
            verdict_holds(&resolve(
                &tree(&base),
                &tree(&head),
                &diff_of(&base, &head),
                &Packages::default(),
            ))
        };
        assert!(holds("    11\n", "    12\n"));
        // A shared helper under `cfg(any(test, …))` is production code to the selection,
        // and test support to the verdict.
        assert!(!holds("        3\n", "        4\n"));
        // A test added or changed may interfere with its copies.
        assert!(!holds(
            "    #[test]\n    fn t() {",
            "    #[test]\n    fn t2() {}\n    #[test]\n    fn t() {"
        ));
        assert!(!holds("super::a(), 11", "super::a(), 12"));
        assert!(!holds("pub fn a() -> u32 {", "pub fn a() -> u64 {"));
    }
}
