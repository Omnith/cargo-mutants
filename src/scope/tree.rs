//! The Rust items of a tree, parsed with `syn`.

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::ops::RangeInclusive;

use camino::{Utf8Component, Utf8Path, Utf8PathBuf};
use quote::ToTokens;
use syn::spanned::Spanned;
use syn::visit::Visit;
use syn::{Attribute, ImplItemFn, ItemFn, ItemImpl, ItemMacro, ItemMod, ItemTrait, TraitItemFn};
use tracing::trace;

use super::FullInput;
use crate::visit::find_path_attribute;

/// The Rust items of a tree, parsed with `syn`: every file a crate root reaches through
/// `mod` items, whatever their `cfg`, and every file a coverage map names. A `.rs` file
/// no root reaches is not code, such as a test fixture.
#[derive(Debug)]
pub(crate) struct Tree {
    /// Every indexed file, with its text and its functions ordered by first line, then
    /// path.
    files: BTreeMap<Utf8PathBuf, IndexedFile>,
    crates: Vec<CrateRoot>,
}

/// One indexed file.
#[derive(Debug)]
struct IndexedFile {
    text: String,
    functions: Vec<FnItem>,
}

/// A crate root, from a target of a package's manifest.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct CrateRoot {
    /// The crate name, as code names it: the target name with `-` as `_`.
    pub name: String,
    pub root: Utf8PathBuf,
    pub package_dir: Utf8PathBuf,
    /// The target is a build script, whose code runs at build time.
    pub build_script: bool,
    /// The target is a proc-macro, whose code runs at build time.
    pub proc_macro: bool,
}

/// A function: free, in an impl, a trait's default, nested in another, or a test.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct FnItem {
    pub file: Utf8PathBuf,
    /// Its path within its file, such as `shapes::<Square as Shape>::sides`.
    pub path: String,
    /// Its path within its crate, if a crate root reaches its file through `mod` items.
    pub crate_path: Option<String>,
    /// Its lines, its attributes and doc comments included.
    pub lines: RangeInclusive<usize>,
}

impl Tree {
    /// Index each source that a crate root in `crates` reaches through `mod` items, and
    /// each source in `also`.
    ///
    /// # Errors
    ///
    /// [`FullInput::Parse`] for an indexed file `syn` can't parse. Another source is
    /// skipped, parsed or not.
    pub(crate) fn parse(
        sources: Vec<(Utf8PathBuf, String)>,
        crates: &[CrateRoot],
        also: &BTreeSet<Utf8PathBuf>,
    ) -> Result<Tree, FullInput> {
        let mut texts: BTreeMap<Utf8PathBuf, String> = sources.into_iter().collect();
        let mut files = BTreeMap::new();
        let mut queue: VecDeque<Reach> = crates
            .iter()
            .map(|krate| Reach {
                file: krate.root.clone(),
                module: Some(Vec::new()),
                mod_dir: parent_dir(&krate.root),
            })
            .collect();
        queue.extend(also.iter().map(|file| Reach {
            file: file.clone(),
            module: None,
            mod_dir: parent_dir(file),
        }));
        while let Some(reach) = queue.pop_front() {
            if files.contains_key(&reach.file) {
                continue;
            }
            let Some(text) = texts.get(&reach.file) else {
                trace!(file = %reach.file, "reached file is not among the sources");
                continue;
            };
            let syntax = syn::parse_file(text).map_err(|_| FullInput::Parse {
                file: reach.file.to_string(),
            })?;
            let mut indexer = Indexer::new(&reach, &texts);
            indexer.visit_file(&syntax);
            let Indexer {
                mut functions,
                reached,
                ..
            } = indexer;
            functions.sort_by(|a, b| (a.lines.start(), &a.path).cmp(&(b.lines.start(), &b.path)));
            // A file only `also` names is indexed, but nothing it declares is followed:
            // no crate root reaches what it reaches.
            if reach.module.is_some() {
                queue.extend(reached);
            }
            files.insert(reach.file, functions);
        }
        // Take each indexed file's text only once the walk, which looks files up by
        // path, is done.
        let files = files
            .into_iter()
            .map(|(file, functions)| {
                let text = texts.remove(&file).expect("an indexed file has a text");
                (file, IndexedFile { text, functions })
            })
            .collect();
        Ok(Tree {
            files,
            crates: crates.to_vec(),
        })
    }

    /// Whether `file` is indexed.
    pub(crate) fn reaches(&self, file: &Utf8Path) -> bool {
        self.files.contains_key(file)
    }

    /// Every function, ordered by file, then first line, then path.
    pub(crate) fn functions(&self) -> impl Iterator<Item = &FnItem> {
        self.files.values().flat_map(|file| &file.functions)
    }

    /// Every indexed file, with its text, ordered by path.
    pub(crate) fn files(&self) -> impl Iterator<Item = (&Utf8Path, &str)> {
        self.files
            .iter()
            .map(|(path, file)| (path.as_path(), file.text.as_str()))
    }

    /// The innermost function of `file` whose lines hold `line`, from 1.
    pub(crate) fn function_at(&self, file: &Utf8Path, line: usize) -> Option<&FnItem> {
        self.files
            .get(file)?
            .functions
            .iter()
            .filter(|function| function.lines.contains(&line))
            // Of two on the same lines, such as a function and one nested on its
            // line, the nested one has the longer path.
            .min_by_key(|function| {
                (
                    function.lines.end() - function.lines.start(),
                    std::cmp::Reverse(function.path.len()),
                )
            })
    }

    /// The package directory of the crate root with the longest prefix of `file`.
    pub(crate) fn package_of(&self, file: &Utf8Path) -> Option<&Utf8Path> {
        self.crates
            .iter()
            .map(|c| c.package_dir.as_path())
            .filter(|dir| file.starts_with(dir))
            .max_by_key(|dir| dir.components().count())
    }
}

/// A file the walk reached, and where it sits.
#[derive(Debug)]
struct Reach {
    file: Utf8PathBuf,
    /// The module path of the file's top level within its crate, or `None` for a file
    /// only a map names.
    module: Option<Vec<String>>,
    /// The directory in which an unattributed `mod foo;` at the file's top level looks
    /// for `foo.rs` or `foo/mod.rs`.
    mod_dir: Utf8PathBuf,
}

/// Collects one file's functions and the files its `mod` and `include!` items reach.
struct Indexer<'a> {
    reach: &'a Reach,
    texts: &'a BTreeMap<Utf8PathBuf, String>,
    /// The namespace within the file: modules, impls, traits and functions.
    namespace: Vec<String>,
    /// The module names within the file, which a `mod foo;` inside them extends.
    modules: Vec<String>,
    /// The `mod` directory of each enclosing inline module, innermost last.
    mod_dirs: Vec<Utf8PathBuf>,
    functions: Vec<FnItem>,
    reached: Vec<Reach>,
}

impl<'a> Indexer<'a> {
    fn new(reach: &'a Reach, texts: &'a BTreeMap<Utf8PathBuf, String>) -> Self {
        Indexer {
            reach,
            texts,
            namespace: Vec::new(),
            modules: Vec::new(),
            mod_dirs: vec![reach.mod_dir.clone()],
            functions: Vec::new(),
            reached: Vec::new(),
        }
    }

    fn mod_dir(&self) -> &Utf8Path {
        self.mod_dirs
            .last()
            .expect("the file's own mod dir is never popped")
    }

    /// The module path within the crate of a module named `name` declared here.
    fn child_module(&self, name: &str) -> Option<Vec<String>> {
        let mut module = self.reach.module.clone()?;
        module.extend(self.modules.iter().cloned());
        module.push(name.to_owned());
        Some(module)
    }

    /// Record a function named `name` whose item spans `span`, then visit its body
    /// under its name.
    fn function(
        &mut self,
        name: String,
        attrs: &[Attribute],
        span: proc_macro2::Span,
        visit: impl FnOnce(&mut Self),
    ) {
        let first = attrs
            .iter()
            .map(|attr| attr.span().start().line)
            .chain([span.start().line])
            .min()
            .expect("the chain holds the item's own line");
        self.namespace.push(name);
        let path = self.namespace.join("::");
        let crate_path = self.reach.module.as_ref().map(|module| {
            module
                .iter()
                .chain(&self.namespace)
                .map(String::as_str)
                .collect::<Vec<_>>()
                .join("::")
        });
        self.functions.push(FnItem {
            file: self.reach.file.clone(),
            path,
            crate_path,
            lines: first..=span.end().line,
        });
        visit(self);
        self.namespace.pop();
    }

    /// Visit an item under one more namespace segment.
    fn within(&mut self, segment: String, visit: impl FnOnce(&mut Self)) {
        self.namespace.push(segment);
        visit(self);
        self.namespace.pop();
    }
}

impl<'ast> Visit<'ast> for Indexer<'_> {
    fn visit_item_fn(&mut self, node: &'ast ItemFn) {
        self.function(
            node.sig.ident.to_string(),
            &node.attrs,
            node.span(),
            |this| {
                syn::visit::visit_item_fn(this, node);
            },
        );
    }

    fn visit_impl_item_fn(&mut self, node: &'ast ImplItemFn) {
        self.function(
            node.sig.ident.to_string(),
            &node.attrs,
            node.span(),
            |this| {
                syn::visit::visit_impl_item_fn(this, node);
            },
        );
    }

    fn visit_trait_item_fn(&mut self, node: &'ast TraitItemFn) {
        if node.default.is_some() {
            self.function(
                node.sig.ident.to_string(),
                &node.attrs,
                node.span(),
                |this| {
                    syn::visit::visit_trait_item_fn(this, node);
                },
            );
        } else {
            syn::visit::visit_trait_item_fn(self, node);
        }
    }

    fn visit_item_impl(&mut self, node: &'ast ItemImpl) {
        let self_type = type_name(&node.self_ty);
        let segment = match &node.trait_ {
            Some((_, trait_path, _)) => {
                let trait_name = trait_path.segments.last().map_or_else(
                    || trait_path.to_token_stream().to_string(),
                    |s| s.ident.to_string(),
                );
                format!("<{self_type} as {trait_name}>")
            }
            None => self_type,
        };
        self.within(segment, |this| syn::visit::visit_item_impl(this, node));
    }

    fn visit_item_trait(&mut self, node: &'ast ItemTrait) {
        self.within(node.ident.to_string(), |this| {
            syn::visit::visit_item_trait(this, node);
        });
    }

    fn visit_item_mod(&mut self, node: &'ast ItemMod) {
        let name = node.ident.to_string();
        // An absolute `#[path]` is refused, as the mutation visitor refuses it.
        let path_attribute = find_path_attribute(&node.attrs).ok().flatten();
        if node.content.is_some() {
            let dir = normalize(
                &self
                    .mod_dir()
                    .join(path_attribute.as_deref().unwrap_or(Utf8Path::new(&name))),
            );
            self.mod_dirs.push(dir);
            self.modules.push(name.clone());
            self.within(name, |this| syn::visit::visit_item_mod(this, node));
            self.modules.pop();
            self.mod_dirs.pop();
            return;
        }
        let (file, mod_dir) = if let Some(path) = path_attribute {
            // At a file's top level `#[path]` is relative to the file's directory;
            // inside an inline module, to that module's directory.
            let base = if self.mod_dirs.len() == 1 {
                parent_dir(&self.reach.file)
            } else {
                self.mod_dir().to_owned()
            };
            let file = normalize(&base.join(path));
            // A file loaded by `#[path]` declares its own modules beside it, as a
            // `mod.rs` does.
            let mod_dir = parent_dir(&file);
            (file, mod_dir)
        } else {
            let dir = self.mod_dir().join(&name);
            let candidates = [
                normalize(&self.mod_dir().join(format!("{name}.rs"))),
                normalize(&dir.join("mod.rs")),
            ];
            let Some(file) = candidates.into_iter().find(|c| self.texts.contains_key(c)) else {
                trace!(module = %name, dir = %self.mod_dir(), "no file for mod");
                return;
            };
            (file, normalize(&dir))
        };
        self.reached.push(Reach {
            file,
            module: self.child_module(&name),
            mod_dir,
        });
    }

    fn visit_item_macro(&mut self, node: &'ast ItemMacro) {
        // `include!` reads its file relative to the file it is written in, and the
        // file's items join the module the invocation is in.
        if node.mac.path.is_ident("include")
            && let Ok(literal) = node.mac.parse_body::<syn::LitStr>()
        {
            let file = normalize(&parent_dir(&self.reach.file).join(literal.value()));
            let module = self
                .reach
                .module
                .as_ref()
                .map(|module| module.iter().chain(&self.modules).cloned().collect());
            self.reached.push(Reach {
                file,
                module,
                mod_dir: self.mod_dir().to_owned(),
            });
        }
        syn::visit::visit_item_macro(self, node);
    }
}

/// The name an impl's self type has in a function's path: the last segment of a path,
/// generics dropped, or the type's tokens for any other type.
fn type_name(ty: &syn::Type) -> String {
    match ty {
        syn::Type::Path(type_path) => type_path
            .path
            .segments
            .last()
            .map_or_else(|| ty.to_token_stream().to_string(), |s| s.ident.to_string()),
        syn::Type::Reference(reference) => type_name(&reference.elem),
        syn::Type::Paren(paren) => type_name(&paren.elem),
        syn::Type::Group(group) => type_name(&group.elem),
        _ => ty.to_token_stream().to_string(),
    }
}

/// The directory holding `file`, or the empty path at the tree root.
fn parent_dir(file: &Utf8Path) -> Utf8PathBuf {
    file.parent().map(Utf8Path::to_owned).unwrap_or_default()
}

/// `path` with each `.` dropped and each `..` taken out with the component before it,
/// so that it compares equal to a source's path.
fn normalize(path: &Utf8Path) -> Utf8PathBuf {
    let mut normal = Utf8PathBuf::new();
    for component in path.components() {
        match component {
            Utf8Component::CurDir => {}
            Utf8Component::ParentDir => {
                if !normal.pop() {
                    normal.push("..");
                }
            }
            other => normal.push(other.as_str()),
        }
    }
    normal
}

#[cfg(test)]
mod test {
    use indoc::indoc;
    use itertools::Itertools;

    use super::*;
    use crate::scope::test_util::{tree, try_tree};

    #[test]
    fn every_function_is_indexed_with_its_attributes_in_every_module() {
        let tree = tree(&[
            (
                "src/lib.rs",
                indoc! {r#"
                    #[cfg(test)]
                    mod helpers;

                    pub struct Circle;

                    impl Circle {
                        /// The area.
                        pub fn area(&self) -> f64 { 3.0 }
                    }

                    pub trait Shape {
                        fn sides(&self) -> u32 { 0 }
                    }

                    impl Shape for Circle {}

                    #[cfg(test)]
                    mod tests {
                        #[test]
                        #[ignore]
                        fn area_is_three() {}
                    }
                "#},
            ),
            ("src/helpers.rs", "pub fn fixture() -> u32 { 1 }\n"),
        ]);
        let functions = tree
            .functions()
            .map(|f| {
                (
                    f.file.as_str(),
                    f.path.as_str(),
                    f.crate_path.as_deref(),
                    f.lines.clone(),
                )
            })
            .collect_vec();
        assert_eq!(
            functions,
            [
                ("src/helpers.rs", "fixture", Some("helpers::fixture"), 1..=1),
                ("src/lib.rs", "Circle::area", Some("Circle::area"), 7..=8),
                ("src/lib.rs", "Shape::sides", Some("Shape::sides"), 12..=12),
                (
                    "src/lib.rs",
                    "tests::area_is_three",
                    Some("tests::area_is_three"),
                    19..=21
                ),
            ]
        );
    }

    #[test]
    fn syntactic_paths_name_trait_methods_by_their_type_and_trait() {
        let tree = tree(&[(
            "src/lib.rs",
            indoc! {"
                pub mod shapes {
                    pub struct Square;
                    pub trait Shape { fn sides(&self) -> u32; }
                    impl Shape for Square { fn sides(&self) -> u32 { 4 } }
                    impl Square { pub fn new() -> Square { Square } }
                }
                pub fn outer() { fn inner() {} inner() }
            "},
        )]);
        let paths = tree.functions().map(|f| f.path.as_str()).collect_vec();
        assert_eq!(
            paths,
            [
                "shapes::<Square as Shape>::sides",
                "shapes::Square::new",
                "outer",
                "outer::inner",
            ]
        );
    }

    #[test]
    fn only_files_a_crate_root_reaches_are_indexed_and_an_unreachable_one_may_fail_to_parse() {
        let tree = tree(&[
            (
                "src/lib.rs",
                "mod inner;\nmod nested;\nmod outer { mod deep; }\ninclude!(\"generated.rs\");\npub fn a() {}\n",
            ),
            ("src/inner.rs", "pub fn b() {}\n"),
            ("src/nested.rs", "mod leaf;\n"),
            ("src/nested/leaf.rs", "pub fn d() {}\n"),
            ("src/outer/deep.rs", "pub fn e() {}\n"),
            ("src/generated.rs", "pub fn g() {}\n"),
            ("src/leaf.rs", "pub fn wrong() {}\n"),
            ("src/orphan.rs", "pub fn c() {}\n"),
            ("testdata/broken.rs", "fn {\n"),
        ]);
        let functions = tree
            .functions()
            .map(|f| (f.file.as_str(), f.path.as_str()))
            .collect_vec();
        assert_eq!(
            functions,
            [
                ("src/generated.rs", "g"),
                ("src/inner.rs", "b"),
                ("src/lib.rs", "a"),
                ("src/nested/leaf.rs", "d"),
                ("src/outer/deep.rs", "e"),
            ]
        );
        assert!(!tree.reaches(Utf8Path::new("src/orphan.rs")));
        assert!(matches!(
            try_tree(&[("src/lib.rs", "mod inner;\n"), ("src/inner.rs", "fn {\n")]),
            Err(FullInput::Parse { .. })
        ));
    }
}
