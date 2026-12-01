//! Resolve each line a diff changes to the functions whose tests it marks.

use std::collections::BTreeSet;
use std::mem::discriminant;

use camino::{Utf8Path, Utf8PathBuf};

use super::diff::{Changes, FileChange};
use super::tree::{Item, ItemKind, Refers, Tree};
use super::{ForeignNames, FullInput, Probed};

/// What a diff marks, read at the base and at the head.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Resolution {
    /// The functions and line ranges whose tests are marked, each with why.
    Marked(Vec<Mark>),
    /// An input no rule resolves, so every mutant runs.
    Unresolved(FullInput),
}

/// One thing at the base whose tests are marked.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Mark {
    pub target: Target,
    pub why: Why,
}

/// What a mark names at the base.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Target {
    /// A function, by its file and its path in the file.
    Function { file: Utf8PathBuf, path: String },
    /// Lines whose function extents in the map are marked: a `macro_rules!` definition
    /// or invocation.
    Lines {
        file: Utf8PathBuf,
        first: usize,
        last: usize,
    },
}

/// Which rule made a mark, and the item that made it.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Why {
    /// The function's own lines changed.
    Changed,
    /// It names a changed item, perhaps through consts and statics that name it, a
    /// `use … as` rename or a `type` alias. A changed `macro_rules!` is named `<name>!`.
    Names(String),
    /// A module-level item changed in its module: a `use`, an inner attribute, an `impl`
    /// header or an unnamed item.
    Module(String),
    /// It calls a changed function, by a path or method name that resolves to it.
    Calls(String),
    /// A changed `macro_rules!` item or invocation, found by extent.
    Macro(String),
    /// It holds a string literal that names a changed file.
    Literal(String),
    /// A new item takes it over, by the shape given (design, Interfaces).
    Displaced(u8),
}

/// Resolve every changed line to marks.
///
/// A deleted or replaced base line resolves at the base. An inserted head line resolves
/// at the head, to the item that holds it there, which then maps to the base by its path.
/// A whole new item marks nothing, except through the displacement shapes. A blank line or
/// a comment between items marks nothing: attributes and doc comments belong to their
/// item. Any other line that no item holds runs every mutant.
///
/// The first input no rule resolves stops the resolution, and is returned.
#[expect(
    clippy::trivially_copy_pass_by_ref,
    reason = "the plan's tests pass `&Probed`, as later rules will pass the shared `PROBED`"
)]
pub(crate) fn resolve(
    base: &Tree,
    head: &Tree,
    changes: &Changes,
    foreign: &ForeignNames,
    probed: &Probed,
) -> Resolution {
    let mut resolver = Resolver {
        base,
        head,
        foreign,
        probed,
        marks: BTreeSet::new(),
        resolved: BTreeSet::new(),
    };
    for change in &changes.files {
        if let Err(input) = resolver.file(change) {
            return Resolution::Unresolved(input);
        }
    }
    Resolution::Marked(
        resolver
            .marks
            .into_iter()
            .map(|(target, why)| Mark { target, why })
            .collect(),
    )
}

/// Which tree a changed line is read in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Side {
    Base,
    Head,
}

/// The state of one resolution.
struct Resolver<'a> {
    base: &'a Tree,
    head: &'a Tree,
    /// Read by the caller rule.
    foreign: &'a ForeignNames,
    /// Read by the macro rules.
    probed: &'a Probed,
    marks: BTreeSet<(Target, Why)>,
    /// Each base item, as its file, its kind and its path, or each module, as its file
    /// and its path, whose marks are made, so a change of many lines makes them once.
    resolved: BTreeSet<(Utf8PathBuf, &'static str, String)>,
}

impl Resolver<'_> {
    /// Resolve the lines one file's diff changes.
    fn file(&mut self, change: &FileChange) -> Result<(), FullInput> {
        // Only Rust files resolve here. Task 14 adds the others.
        if change.path.extension() != Some("rs") {
            return Ok(());
        }
        if let Some(base_path) = &change.base_path
            && *base_path != change.path
        {
            return Err(FullInput::RenamedFile {
                file: change.path.to_string(),
                base_path: base_path.clone(),
            });
        }
        if change.whole_file {
            return Err(FullInput::BaseText {
                file: change.path.to_string(),
            });
        }
        for &line in &change.base_lines {
            self.line(Side::Base, &change.path, line)?;
        }
        for &line in &change.head_lines {
            self.line(Side::Head, &change.path, line)?;
        }
        Ok(())
    }

    /// Resolve one changed line of `file`, read on `side`.
    fn line(&mut self, side: Side, file: &Utf8Path, line: usize) -> Result<(), FullInput> {
        let tree = match side {
            Side::Base => self.base,
            Side::Head => self.head,
        };
        // A file no crate root reaches is not code.
        if !tree.reaches(file) {
            return Ok(());
        }
        if tree.in_cfg(file, line) {
            return Err(FullInput::CfgChanged {
                file: file.to_string(),
                line,
            });
        }
        let Some(item) = tree.item_at(file, line) else {
            let text = tree.line(file, line).unwrap_or_default().trim_start();
            return if text.is_empty() || is_comment(text) {
                Ok(())
            } else {
                Err(FullInput::UnheldLine {
                    file: file.to_string(),
                    line,
                })
            };
        };
        match &item.kind {
            ItemKind::Function { .. } | ItemKind::Named { .. } => {
                let at_base = match side {
                    Side::Base => Some(item),
                    Side::Head => self.base.item_by_path(file, &item.path, |kind| {
                        discriminant(kind) == discriminant(&item.kind)
                    }),
                };
                // An item path the base does not have is a new item.
                if let Some(at_base) = at_base {
                    self.item(file, at_base);
                }
                Ok(())
            }
            ItemKind::Use { .. } => {
                self.module(file, &item.module, "use");
                Ok(())
            }
            ItemKind::Module(what) => {
                self.module(file, &item.module, what);
                Ok(())
            }
            // Task 9 resolves item-position macros.
            ItemKind::Macro | ItemKind::Verbatim => Err(FullInput::UnheldLine {
                file: file.to_string(),
                line,
            }),
        }
    }

    /// Mark what a change to `item` of the base reaches.
    fn item(&mut self, file: &Utf8Path, item: &Item) {
        let class = match item.kind {
            ItemKind::Function { .. } => "function",
            _ => "named",
        };
        if !self
            .resolved
            .insert((file.to_owned(), class, item.path.clone()))
        {
            return;
        }
        match &item.kind {
            ItemKind::Function { name, const_fn, .. } => {
                self.marks.insert((
                    Target::Function {
                        file: file.to_owned(),
                        path: item.path.clone(),
                    },
                    Why::Changed,
                ));
                if *const_fn {
                    // A const fn's callers are the caller rule's. Here it reaches only
                    // the consts and statics computed from it.
                    let mut names = self.names_from(name, true);
                    names.remove(name);
                    self.mark_naming(&names, name);
                }
            }
            ItemKind::Named { name, refers } => {
                let names = self.names_from(name, matches!(refers, Refers::Value(_)));
                self.mark_naming(&names, name);
            }
            ItemKind::Use { .. } | ItemKind::Module(_) | ItemKind::Macro | ItemKind::Verbatim => {}
        }
    }

    /// Mark every base function of `file` in `module`, for a change to a module-level
    /// item of kind `what`.
    fn module(&mut self, file: &Utf8Path, module: &str, what: &str) {
        if !self
            .resolved
            .insert((file.to_owned(), "module", module.to_owned()))
        {
            return;
        }
        for function in self.base.functions_in(file, module) {
            self.marks.insert((
                Target::Function {
                    file: file.to_owned(),
                    path: function.path.clone(),
                },
                Why::Module(what.to_owned()),
            ));
        }
    }

    /// `name` and the names that derive from it at the base, to a fixed point: each
    /// `use … as` rename and `type` alias of one, and with `through_values`, each `const`
    /// and `static` whose initializer names one.
    fn names_from(&self, name: &str, through_values: bool) -> BTreeSet<String> {
        let mut names = BTreeSet::from([name.to_owned()]);
        loop {
            let before = names.len();
            for (_, item) in self.base.items() {
                match &item.kind {
                    ItemKind::Use { renames } => {
                        for (from, to) in renames {
                            if names.contains(from) {
                                names.insert(to.clone());
                            }
                        }
                    }
                    ItemKind::Named {
                        name,
                        refers: Refers::Alias(idents),
                    } if !idents.is_disjoint(&names) => {
                        names.insert(name.clone());
                    }
                    ItemKind::Named {
                        name,
                        refers: Refers::Value(idents),
                    } if through_values && !idents.is_disjoint(&names) => {
                        names.insert(name.clone());
                    }
                    _ => {}
                }
            }
            if names.len() == before {
                return names;
            }
        }
    }

    /// Mark every base function whose tokens hold one of `names`, why `names <changed>`.
    fn mark_naming(&mut self, names: &BTreeSet<String>, changed: &str) {
        for (file, item) in self.base.items() {
            if let ItemKind::Function { idents, .. } = &item.kind
                && !idents.is_disjoint(names)
            {
                self.marks.insert((
                    Target::Function {
                        file: file.to_owned(),
                        path: item.path.clone(),
                    },
                    Why::Names(changed.to_owned()),
                ));
            }
        }
    }
}

/// Whether a line, without its indent, is a comment or a line inside a block comment.
fn is_comment(text: &str) -> bool {
    text.starts_with("//") || text.starts_with("/*") || text.starts_with('*')
}

#[cfg(test)]
impl Target {
    /// The target as `file: path` or `file:first-last`.
    fn rendered(&self) -> String {
        match self {
            Target::Function { file, path } => format!("{file}: {path}"),
            Target::Lines { file, first, last } => format!("{file}:{first}-{last}"),
        }
    }
}

#[cfg(test)]
impl Why {
    /// The rule as `changed`, `names LIMIT`, `module use` and so on.
    fn rendered(&self) -> String {
        match self {
            Why::Changed => "changed".to_owned(),
            Why::Names(item) => format!("names {item}"),
            Why::Module(item) => format!("module {item}"),
            Why::Calls(item) => format!("calls {item}"),
            Why::Macro(item) => format!("macro {item}"),
            Why::Literal(item) => format!("literal {item}"),
            Why::Displaced(shape) => format!("displaced {shape}"),
        }
    }
}

#[cfg(test)]
impl Resolution {
    /// Each marked target, as `file: path` or `file:first-last`. Empty when unresolved.
    pub(crate) fn marked(&self) -> std::collections::BTreeSet<String> {
        match self {
            Resolution::Marked(marks) => marks.iter().map(|m| m.target.rendered()).collect(),
            Resolution::Unresolved(_) => std::collections::BTreeSet::new(),
        }
    }

    /// Why `target` is marked, one entry per rule that marked it, sorted: `changed`,
    /// `names LIMIT`, `module use`, `calls src/lib.rs: rate`, `macro getter`, `derived Point`,
    /// `newly_viable Default for Unit`, `literal data/greeting.txt` or `displaced 1`.
    pub(crate) fn why(&self, target: &str) -> Vec<String> {
        let Resolution::Marked(marks) = self else {
            return Vec::new();
        };
        let mut whys = marks
            .iter()
            .filter(|m| m.target.rendered() == target)
            .map(|m| &m.why)
            .collect::<Vec<_>>();
        whys.sort();
        whys.dedup();
        whys.into_iter().map(Why::rendered).collect()
    }

    /// The kind of the full input, as in `schemata.json`, if the resolution is one.
    pub(crate) fn full(&self) -> Option<&'static str> {
        match self {
            Resolution::Marked(_) => None,
            Resolution::Unresolved(input) => Some(input.kind()),
        }
    }
}

#[cfg(test)]
mod test {
    use std::collections::BTreeSet;

    use indoc::indoc;

    use super::*;
    use crate::scope::test_util::{resolved, set, tree, unified};

    #[test]
    fn a_changed_function_body_marks_that_function_only() {
        let base = "pub fn a() -> u32 { 1 }\npub fn b() -> u32 { 2 }\n";
        let head = "pub fn a() -> u32 { 3 }\npub fn b() -> u32 { 2 }\n";
        let resolution = resolved(&[("src/lib.rs", base)], &[("src/lib.rs", head)]);
        assert_eq!(resolution.marked(), set(["src/lib.rs: a"]));
        assert_eq!(resolution.why("src/lib.rs: a"), ["changed"]);
    }

    #[test]
    fn an_added_ignore_attribute_marks_its_test() {
        let base = indoc! {"
            pub fn a() -> u32 { 1 }
            #[cfg(test)]
            mod tests {
                #[test]
                fn a_is_one() { assert_eq!(super::a(), 1); }
            }
        "};
        let head = base.replace("    #[test]\n", "    #[test]\n    #[ignore]\n");
        let resolution = resolved(&[("src/lib.rs", base)], &[("src/lib.rs", &head)]);
        assert_eq!(resolution.marked(), set(["src/lib.rs: tests::a_is_one"]));
    }

    #[test]
    fn a_changed_const_marks_every_function_that_names_it_macro_bodies_included() {
        let base = indoc! {"
            pub const LIMIT: u32 = 10;
            pub fn under(n: u32) -> bool { n < LIMIT }
            pub fn unrelated() -> u32 { 7 }
            #[cfg(test)]
            mod tests {
                use super::*;
                #[test]
                fn limit_is_ten() { assert_eq!(LIMIT, 10); }
            }
        "};
        let head = base.replace("= 10;", "= 11;");
        let resolution = resolved(&[("src/lib.rs", base)], &[("src/lib.rs", &head)]);
        assert_eq!(
            resolution.marked(),
            set(["src/lib.rs: tests::limit_is_ten", "src/lib.rs: under"])
        );
        assert_eq!(resolution.why("src/lib.rs: under"), ["names LIMIT"]);
    }

    #[test]
    fn a_changed_const_static_or_const_fn_reaches_the_functions_that_name_what_derives_from_it() {
        let base = indoc! {"
            pub const LINE_MAX: usize = 4096;
            pub const PATHS_MAX: usize = LINE_MAX - 1_024;
            pub static BUDGET: usize = PATHS_MAX / 2;
            pub const fn half(n: usize) -> usize { n / 2 }
            pub const HALF_LINE: usize = half(LINE_MAX);
            pub use self::PATHS_MAX as P;
            pub fn paths() -> usize { PATHS_MAX }
            pub fn budget() -> usize { BUDGET }
            pub fn halved() -> usize { HALF_LINE }
            pub fn aliased() -> usize { P }
            pub fn untouched() -> usize { 3 }
        "};
        let line_max = base.replace("= 4096;", "= 8192;");
        assert_eq!(
            resolved(&[("src/lib.rs", base)], &[("src/lib.rs", &line_max)]).marked(),
            set([
                "src/lib.rs: aliased",
                "src/lib.rs: budget",
                "src/lib.rs: halved",
                "src/lib.rs: paths",
            ])
        );
        let half = base.replace("{ n / 2 }", "{ n / 4 }");
        assert_eq!(
            resolved(&[("src/lib.rs", base)], &[("src/lib.rs", &half)]).marked(),
            set(["src/lib.rs: half", "src/lib.rs: halved"])
        );
    }

    #[test]
    fn a_use_an_inner_attribute_or_an_impl_header_marks_every_function_in_its_module() {
        let base = indoc! {"
            pub mod a {
                use std::fmt::Write;
                pub fn one() -> u32 { 1 }
                pub fn two() -> u32 { 2 }
            }
            pub mod b {
                pub struct Cup;
                impl Cup {
                    pub fn size(&self) -> u32 { 3 }
                }
                pub fn other() -> u32 { 4 }
            }
            #[cfg(test)]
            mod tests {
                #[test]
                fn t() {}
            }
        "};
        let cases = [
            (
                "    use std::fmt::Write;\n",
                "    use std::fmt::Write as _;\n",
                set(["src/lib.rs: a::one", "src/lib.rs: a::two"]),
            ),
            (
                "    impl Cup {\n",
                "    impl self::Cup {\n",
                set(["src/lib.rs: b::Cup::size", "src/lib.rs: b::other"]),
            ),
            (
                "mod tests {\n",
                "mod tests {\n    #![allow(unused)]\n",
                set(["src/lib.rs: tests::t"]),
            ),
        ];
        for (from, to, expected) in cases {
            let head = base.replacen(from, to, 1);
            assert_ne!(head, base, "{from:?} is in the base");
            let resolution = resolved(&[("src/lib.rs", base)], &[("src/lib.rs", &head)]);
            assert_eq!(resolution.marked(), expected, "{to:?}");
        }
    }

    #[test]
    fn a_new_function_or_comment_marks_nothing_and_a_line_added_to_a_function_marks_it() {
        let base = "pub fn a() -> u32 {\n    1\n}\n";
        let new_item = format!("{base}pub fn b() -> u32 {{ 2 }}\n");
        let resolution = resolved(&[("src/lib.rs", base)], &[("src/lib.rs", &new_item)]);
        assert_eq!(resolution.marked(), BTreeSet::new());
        assert_eq!(resolution.full(), None);
        let comment = format!("// a note\n{base}");
        let resolution = resolved(&[("src/lib.rs", base)], &[("src/lib.rs", &comment)]);
        assert_eq!(resolution.marked(), BTreeSet::new());
        let added_line = "pub fn a() -> u32 {\n    let _ = 0;\n    1\n}\n";
        let resolution = resolved(&[("src/lib.rs", base)], &[("src/lib.rs", added_line)]);
        assert_eq!(resolution.marked(), set(["src/lib.rs: a"]));
    }

    #[test]
    fn a_changed_associated_const_marks_the_functions_that_name_it() {
        let base = indoc! {"
            pub struct Meter { n: u32 }
            impl Meter {
                pub const SCALE: u32 = 2;
                pub fn scaled(&self) -> u32 { self.n * Self::SCALE }
                pub fn raw(&self) -> u32 { self.n }
            }
        "};
        let head = base.replace("= 2;", "= 3;");
        let resolution = resolved(&[("src/lib.rs", base)], &[("src/lib.rs", &head)]);
        assert_eq!(resolution.marked(), set(["src/lib.rs: Meter::scaled"]));
        assert_eq!(resolution.why("src/lib.rs: Meter::scaled"), ["names SCALE"]);
    }

    #[test]
    fn a_changed_item_marks_the_functions_that_name_its_type_alias() {
        let base = indoc! {"
            pub struct Plain { pub n: u32 }
            pub type Maybe = Option<Plain>;
            pub fn through_alias() -> Maybe { None }
            pub fn unrelated() -> u32 { 1 }
        "};
        let head = base.replace("pub n: u32", "pub n: u64");
        let resolution = resolved(&[("src/lib.rs", base)], &[("src/lib.rs", &head)]);
        assert_eq!(resolution.marked(), set(["src/lib.rs: through_alias"]));
        assert_eq!(resolution.why("src/lib.rs: through_alias"), ["names Plain"]);
    }

    #[test]
    fn a_changed_cfg_or_cfg_attr_line_runs_full() {
        let base = indoc! {r#"
            #[cfg(feature = "fast")]
            pub fn speed() -> u32 { 2 }
            #[cfg_attr(test, derive(Debug))]
            pub struct Gauge;
        "#};
        for (from, to) in [
            (r#"feature = "fast""#, r#"feature = "slow""#),
            ("derive(Debug)", "derive(Debug, Clone)"),
        ] {
            let head = base.replacen(from, to, 1);
            assert_ne!(head, base, "{from:?}");
            let resolution = resolved(&[("src/lib.rs", base)], &[("src/lib.rs", &head)]);
            assert_eq!(resolution.full(), Some("cfg_changed"), "{to:?}");
        }
    }

    #[test]
    fn a_renamed_rust_file_runs_full() {
        let base = tree(&[
            ("src/lib.rs", "mod old;\n"),
            ("src/old.rs", "pub fn a() {}\npub fn b() {}\n"),
        ]);
        let head = tree(&[
            ("src/lib.rs", "mod new;\n"),
            ("src/new.rs", "pub fn a() {}\npub fn b2() {}\n"),
        ]);
        let diff = format!(
            "{}{}",
            unified("src/lib.rs", "mod old;\n", "mod new;\n"),
            indoc! {"
                diff --git a/src/old.rs b/src/new.rs
                similarity index 50%
                rename from src/old.rs
                rename to src/new.rs
                --- a/src/old.rs
                +++ b/src/new.rs
                @@ -1,2 +1,2 @@
                 pub fn a() {}
                -pub fn b() {}
                +pub fn b2() {}
            "},
        );
        let changes = Changes::parse(&diff).unwrap();
        let probed = Probed {
            macro_at_invocation: false,
            macro_at_definition: false,
        };
        let resolution = resolve(&base, &head, &changes, &ForeignNames::unknown(), &probed);
        assert_eq!(resolution.full(), Some("renamed_file"));
    }
}
