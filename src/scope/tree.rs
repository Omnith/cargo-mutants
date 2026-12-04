//! The Rust items of a tree, parsed with `syn`.

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::ops::RangeInclusive;
use std::str::FromStr;

use camino::{Utf8Component, Utf8Path, Utf8PathBuf};
use proc_macro2::{TokenStream, TokenTree};
use quote::ToTokens;
use syn::spanned::Spanned;
use syn::visit::Visit;
use syn::{
    Attribute, ForeignItem, ImplItem, ImplItemFn, ItemFn, ItemImpl, ItemMacro, ItemMod, ItemTrait,
    TraitItem, TraitItemFn,
};
use tracing::trace;

use super::FullInput;
use super::literals;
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
    /// The names that a `macro_rules!` in an indexed file defines.
    macro_names: BTreeSet<String>,
}

/// Where a line of a file sits, as the scope rules read it (design, Part 2).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Place<'t> {
    /// The line holds no token: it is blank, or holds only a comment that is not a doc
    /// comment.
    NoToken,
    /// Test-only code. Only the test targets whose crate roots reach the file compile it.
    TestOnly,
    /// Production code wholly inside the body of `function`, in no item nested in the
    /// body and in no invocation of a macro the trees define.
    Body(&'t FnItem),
    /// Production code inside a function's body, in an item nested in the body or in an
    /// invocation of a macro the trees define. Either can emit an item that reaches past
    /// the function.
    InBodyItem,
    /// Production code outside every function body.
    OutsideBody,
}

/// One indexed file.
#[derive(Debug)]
struct IndexedFile {
    text: String,
    functions: Vec<FnItem>,
    /// Each way a crate root reached it, the first first. Empty for a file only a map
    /// names.
    reaches: Vec<Reached>,
    /// What its `mod` and `include!` items reach, as the walk follows them from each
    /// way the file is reached.
    children: Vec<Reach>,
    /// It is test-only: every way a crate root reaches it is through a `#[cfg(test)]`
    /// module, or from a test, bench or example root.
    test_only: bool,
    /// The lines that hold a token, walked into every group with both of its delimiters,
    /// or `None` for a text that does not tokenize, whose every line holds one.
    token_lines: Option<BTreeSet<usize>>,
    /// The lines of each item that is test code: under `#[cfg(test)]` or
    /// `cfg(all(…, test, …))`, or with an attribute whose path ends in `test`, its
    /// attributes and doc comments included.
    test_items: Vec<RangeInclusive<usize>>,
    /// The files that an `include_str!`, `include_bytes!` or `include!` with a literal
    /// path names, anywhere in the file.
    includes: Vec<Utf8PathBuf>,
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
    /// The target is a test, a bench or an example. Cargo compiles its code only into
    /// that target, never into a package's library or binaries.
    pub test_only: bool,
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
    /// The lines strictly between its body's braces, or `None` for a function with no
    /// body, or one whose braces are on one line or on adjacent lines. A line that holds a
    /// brace holds part of the signature or nothing, so it is never in the body.
    pub body: Option<RangeInclusive<usize>>,
    /// It is a `const fn`, whose body a constant can evaluate when the crate builds.
    pub const_fn: bool,
    /// It is test support: test-only code, or code under a `cfg` whose predicate names
    /// `test` other than inside `not(…)`, such as `cfg(any(test, feature = "testing"))`.
    pub support: bool,
    /// The lines inside its body that an item nested in the body holds, and the lines of
    /// each macro invocation inside the body with the last segment of the macro's path.
    /// An item's entry has no path. A line in one may reach past the function.
    pub opaque: Vec<(RangeInclusive<usize>, Option<String>)>,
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
        let mut files: BTreeMap<Utf8PathBuf, IndexedFile> = BTreeMap::new();
        let mut queue: VecDeque<Reach> = crates
            .iter()
            .enumerate()
            .map(|(index, krate)| Reach {
                file: krate.root.clone(),
                module: Some(Vec::new()),
                krate: Some(index),
                mod_dir: parent_dir(&krate.root),
                test: false,
                support: false,
            })
            .collect();
        // A file only `also` names is taken once the crate roots reach nothing more, so a
        // file both name keeps the module and the crate its root gives it.
        let mut also: VecDeque<Reach> = also
            .iter()
            .map(|file| Reach {
                file: file.clone(),
                module: None,
                krate: None,
                mod_dir: parent_dir(file),
                test: false,
                support: false,
            })
            .collect();
        let mut macro_names = BTreeSet::new();
        while let Some(reach) = queue.pop_front().or_else(|| also.pop_front()) {
            if let Some(indexed) = files.get_mut(&reach.file) {
                // Another root, or another `mod` of one root, reaches a file already
                // indexed. What the file reaches is reached that way too.
                if let Some(by) = Reached::of(&reach)
                    && !indexed.reaches.contains(&by)
                {
                    indexed.reaches.push(by);
                    queue.extend(indexed.children.iter().map(|child| child.under(&reach)));
                }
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
                test_items,
                macro_names: defined,
                includes,
                ..
            } = indexer;
            functions.sort_by(|a, b| (a.lines.start(), &a.path).cmp(&(b.lines.start(), &b.path)));
            macro_names.extend(defined);
            // A file only `also` names is indexed, but nothing it declares is followed:
            // no crate root reaches what it reaches.
            let children = if reach.module.is_some() {
                reached
            } else {
                Vec::new()
            };
            queue.extend(children.iter().map(|child| child.under(&reach)));
            let entry = IndexedFile {
                text: String::new(),
                functions,
                reaches: Reached::of(&reach).into_iter().collect(),
                children,
                test_only: false,
                token_lines: token_lines(text),
                test_items,
                includes,
            };
            files.insert(reach.file, entry);
        }
        // Whether a file is test code is known only once every way a root reaches it is.
        for indexed in files.values_mut() {
            indexed.test_only = !indexed.reaches.is_empty()
                && indexed
                    .reaches
                    .iter()
                    .all(|by| by.test || crates[by.krate].test_only);
            if indexed.test_only || indexed.reaches.iter().any(|by| by.support) {
                for function in &mut indexed.functions {
                    function.support = true;
                }
            }
        }
        // Take each indexed file's text only once the walk, which looks files up by
        // path, is done.
        let files = files
            .into_iter()
            .map(|(file, mut indexed): (Utf8PathBuf, IndexedFile)| {
                indexed.text = texts.remove(&file).expect("an indexed file has a text");
                (file, indexed)
            })
            .collect();
        Ok(Tree {
            files,
            crates: crates.to_vec(),
            macro_names,
        })
    }

    /// Where `line` of `file`, from 1, sits, or `None` for a file no crate root reaches.
    /// `macros` are the names a `macro_rules!` defines, in either tree.
    pub(crate) fn place(
        &self,
        file: &Utf8Path,
        line: usize,
        macros: &BTreeSet<String>,
    ) -> Option<Place<'_>> {
        let indexed = self.files.get(file)?;
        if indexed.reaches.is_empty() {
            return None;
        }
        if indexed
            .token_lines
            .as_ref()
            .is_some_and(|lines| !lines.contains(&line))
        {
            return Some(Place::NoToken);
        }
        if indexed.test_only || indexed.test_items.iter().any(|item| item.contains(&line)) {
            return Some(Place::TestOnly);
        }
        // Bodies that hold one line nest, so the outermost one starts first.
        let Some(function) = indexed
            .functions
            .iter()
            .filter(|function| {
                function
                    .body
                    .as_ref()
                    .is_some_and(|body| body.contains(&line))
            })
            .min_by_key(|function| function.body.as_ref().map(|body| *body.start()))
        else {
            return Some(Place::OutsideBody);
        };
        let opaque = function.opaque.iter().any(|(lines, name)| {
            lines.contains(&line) && name.as_ref().is_none_or(|name| macros.contains(name))
        });
        Some(if opaque {
            Place::InBodyItem
        } else {
            Place::Body(function)
        })
    }

    /// The names that a `macro_rules!` anywhere in the tree defines, in a body or not.
    pub(crate) fn macro_names(&self) -> &BTreeSet<String> {
        &self.macro_names
    }

    /// Every crate root that reaches `file`.
    pub(crate) fn roots_of(&self, file: &Utf8Path) -> Vec<&CrateRoot> {
        self.files
            .get(file)
            .map(|indexed| self.roots(indexed.krates()))
            .unwrap_or_default()
    }

    /// The crate roots whose code names `file` in an `include_str!`, `include_bytes!` or
    /// `include!` with a literal path, and that do not otherwise reach it.
    pub(crate) fn includers(&self, file: &Utf8Path) -> Vec<&CrateRoot> {
        let reaching = self
            .files
            .get(file)
            .map(IndexedFile::krates)
            .unwrap_or_default();
        let including = self
            .files
            .values()
            .filter(|indexed| indexed.includes.iter().any(|named| named == file))
            .flat_map(IndexedFile::krates)
            .collect::<BTreeSet<_>>();
        self.roots(including.difference(&reaching).copied())
    }

    /// The crate roots at `krates`, indexes into [`Tree::crates`].
    fn roots(&self, krates: impl IntoIterator<Item = usize>) -> Vec<&CrateRoot> {
        krates
            .into_iter()
            .map(|krate| &self.crates[krate])
            .collect()
    }

    /// Every function, ordered by file, then first line, then path.
    #[cfg(test)]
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

    /// The functions of `file`, ordered by first line, then path.
    pub(crate) fn functions_in(&self, file: &Utf8Path) -> impl Iterator<Item = &FnItem> {
        self.files
            .get(file)
            .into_iter()
            .flat_map(|file| &file.functions)
    }

    /// The crate roots the tree was parsed from.
    pub(crate) fn crates(&self) -> &[CrateRoot] {
        &self.crates
    }
}

impl IndexedFile {
    /// The index in [`Tree::crates`] of each crate root that reached it.
    fn krates(&self) -> BTreeSet<usize> {
        self.reaches.iter().map(|by| by.krate).collect()
    }
}

/// One way a crate root reached a file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Reached {
    /// The index in [`Tree::crates`] of the root.
    krate: usize,
    /// A `#[cfg(test)]` module on the way declared it.
    test: bool,
    /// A `cfg` that names `test` was on an item or module on the way.
    support: bool,
}

impl Reached {
    /// How `reach` reached its file, or `None` for a file only a map names.
    fn of(reach: &Reach) -> Option<Reached> {
        Some(Reached {
            krate: reach.krate?,
            test: reach.test,
            support: reach.support,
        })
    }
}

/// A file the walk reached, and where it sits.
#[derive(Debug, Clone)]
struct Reach {
    file: Utf8PathBuf,
    /// The module path of the file's top level within its crate, or `None` for a file
    /// only a map names.
    module: Option<Vec<String>>,
    /// The index of the crate root that reached it, or `None` for a file only a map
    /// names. An indexer records a file a `mod` or `include!` reaches with `None`, and
    /// the walk places it under the root that reached the declaring file.
    krate: Option<usize>,
    /// The directory in which an unattributed `mod foo;` at the file's top level looks
    /// for `foo.rs` or `foo/mod.rs`.
    mod_dir: Utf8PathBuf,
    /// A `#[cfg(test)]` module declared it, so its functions are test code.
    test: bool,
    /// A `cfg` that names `test` other than inside `not(…)` is on an item or module that
    /// declared it, so its functions are test support.
    support: bool,
}

impl Reach {
    /// This file, which a file reached as `parent` declares, as reached that way. An
    /// indexer records it with only what the declaring file says.
    fn under(&self, parent: &Reach) -> Reach {
        Reach {
            krate: parent.krate,
            test: self.test || parent.test,
            support: self.support || parent.support,
            ..self.clone()
        }
    }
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
    /// How many `#[cfg(test)]` modules enclose the item being visited.
    test_depth: usize,
    /// The lines of each item that is test code, its attributes included.
    test_items: Vec<RangeInclusive<usize>>,
    /// How many items that are test code enclose the item being visited, itself
    /// included.
    test_item_depth: usize,
    /// How many items under a `cfg` that names `test` enclose the item being visited,
    /// itself included.
    support_depth: usize,
    /// The names its `macro_rules!` items define, at any depth.
    macro_names: BTreeSet<String>,
    /// The files its `include_str!`, `include_bytes!` and `include!` invocations name.
    includes: Vec<Utf8PathBuf>,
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
            test_depth: 0,
            test_items: Vec::new(),
            test_item_depth: 0,
            support_depth: 0,
            macro_names: BTreeSet::new(),
            includes: Vec::new(),
        }
    }

    /// Visit an item with outer and inner attributes `attrs` that spans `span`, counting
    /// it as test code or as test support by those attributes.
    fn attributed(
        &mut self,
        attrs: &[Attribute],
        span: proc_macro2::Span,
        visit: impl FnOnce(&mut Self),
    ) {
        let test = attrs.iter().any(is_test_attribute);
        let support = attrs.iter().any(is_cfg_support);
        if test {
            self.test_items
                .push(first_line(attrs, span)..=span.end().line);
        }
        self.test_item_depth += usize::from(test);
        self.support_depth += usize::from(support);
        visit(self);
        self.support_depth -= usize::from(support);
        self.test_item_depth -= usize::from(test);
    }

    /// Whether the item being visited is test support by the items around it in this
    /// file.
    fn in_support(&self) -> bool {
        self.test_item_depth > 0 || self.support_depth > 0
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

    /// Record a function named `name` whose item is `node`, then visit its body under its
    /// name.
    fn function(
        &mut self,
        name: String,
        const_fn: bool,
        attrs: &[Attribute],
        node: &impl ToTokens,
        body: &syn::Block,
        visit: impl FnOnce(&mut Self),
    ) {
        let span = node.span();
        let first = first_line(attrs, span);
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
        let inside = body.brace_token.span.open().start().line + 1
            ..=body.brace_token.span.close().start().line - 1;
        let mut opaque = Opaque::default();
        opaque.visit_block(body);
        self.functions.push(FnItem {
            file: self.reach.file.clone(),
            path,
            crate_path,
            lines: first..=span.end().line,
            body: (!inside.is_empty()).then_some(inside),
            const_fn,
            support: self.in_support(),
            opaque: opaque.0,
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
    fn visit_item(&mut self, node: &'ast syn::Item) {
        self.attributed(item_attributes(node), node.span(), |this| {
            syn::visit::visit_item(this, node);
        });
    }

    fn visit_impl_item(&mut self, node: &'ast ImplItem) {
        let attrs: &[Attribute] = match node {
            ImplItem::Const(item) => &item.attrs,
            ImplItem::Fn(item) => &item.attrs,
            ImplItem::Type(item) => &item.attrs,
            ImplItem::Macro(item) => &item.attrs,
            _ => &[],
        };
        self.attributed(attrs, node.span(), |this| {
            syn::visit::visit_impl_item(this, node);
        });
    }

    fn visit_trait_item(&mut self, node: &'ast TraitItem) {
        let attrs: &[Attribute] = match node {
            TraitItem::Const(item) => &item.attrs,
            TraitItem::Fn(item) => &item.attrs,
            TraitItem::Type(item) => &item.attrs,
            TraitItem::Macro(item) => &item.attrs,
            _ => &[],
        };
        self.attributed(attrs, node.span(), |this| {
            syn::visit::visit_trait_item(this, node);
        });
    }

    fn visit_foreign_item(&mut self, node: &'ast ForeignItem) {
        let attrs: &[Attribute] = match node {
            ForeignItem::Fn(item) => &item.attrs,
            ForeignItem::Static(item) => &item.attrs,
            ForeignItem::Type(item) => &item.attrs,
            ForeignItem::Macro(item) => &item.attrs,
            _ => &[],
        };
        self.attributed(attrs, node.span(), |this| {
            syn::visit::visit_foreign_item(this, node);
        });
    }

    fn visit_macro(&mut self, node: &'ast syn::Macro) {
        let includes = node.path.segments.last().is_some_and(|segment| {
            segment.ident == "include"
                || segment.ident == "include_str"
                || segment.ident == "include_bytes"
        });
        if includes
            && let Some(TokenTree::Literal(literal)) = node.tokens.clone().into_iter().next()
            && let Ok(literal) = syn::parse2::<syn::LitStr>(TokenTree::Literal(literal).into())
            && let Some(file) = literals::normalize(&format!(
                "{}/{}",
                parent_dir(&self.reach.file),
                literal.value()
            ))
        {
            self.includes.push(Utf8PathBuf::from(file));
        }
        syn::visit::visit_macro(self, node);
    }

    fn visit_item_fn(&mut self, node: &'ast ItemFn) {
        self.function(
            node.sig.ident.to_string(),
            node.sig.constness.is_some(),
            &node.attrs,
            node,
            &node.block,
            |this| {
                syn::visit::visit_item_fn(this, node);
            },
        );
    }

    fn visit_impl_item_fn(&mut self, node: &'ast ImplItemFn) {
        self.function(
            node.sig.ident.to_string(),
            node.sig.constness.is_some(),
            &node.attrs,
            node,
            &node.block,
            |this| {
                syn::visit::visit_impl_item_fn(this, node);
            },
        );
    }

    fn visit_trait_item_fn(&mut self, node: &'ast TraitItemFn) {
        if let Some(body) = &node.default {
            self.function(
                node.sig.ident.to_string(),
                node.sig.constness.is_some(),
                &node.attrs,
                node,
                body,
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
        let trait_name = node.trait_.as_ref().map(|(_, trait_path, _)| {
            trait_path.segments.last().map_or_else(
                || trait_path.to_token_stream().to_string(),
                |s| s.ident.to_string(),
            )
        });
        let segment = match &trait_name {
            Some(trait_name) => format!("<{self_type} as {trait_name}>"),
            None => self_type,
        };
        self.within(segment, |this| {
            syn::visit::visit_item_impl(this, node);
        });
    }

    fn visit_item_trait(&mut self, node: &'ast ItemTrait) {
        self.within(node.ident.to_string(), |this| {
            syn::visit::visit_item_trait(this, node);
        });
    }

    fn visit_item_mod(&mut self, node: &'ast ItemMod) {
        let name = node.ident.to_string();
        let test = node.attrs.iter().any(is_cfg_test);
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
            self.test_depth += usize::from(test);
            self.within(name, |this| {
                syn::visit::visit_item_mod(this, node);
            });
            self.test_depth -= usize::from(test);
            self.modules.pop();
            self.mod_dirs.pop();
            return;
        }
        syn::visit::visit_item_mod(self, node);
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
            krate: None,
            mod_dir,
            test: test || self.test_depth > 0,
            support: self.in_support(),
        });
    }

    fn visit_item_macro(&mut self, node: &'ast ItemMacro) {
        if let Some(ident) = &node.ident
            && node.mac.path.is_ident("macro_rules")
        {
            self.macro_names.insert(ident.to_string());
        }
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
                krate: None,
                mod_dir: self.mod_dir().to_owned(),
                test: self.test_depth > 0,
                support: self.in_support(),
            });
        }
        syn::visit::visit_item_macro(self, node);
    }
}

/// The first line of an item spanning `span`: its first attribute's or doc comment's,
/// since `syn` spans start at the item's first token after its attributes.
fn first_line(attrs: &[Attribute], span: proc_macro2::Span) -> usize {
    attrs
        .iter()
        .map(|attr| attr.span().start().line)
        .chain([span.start().line])
        .min()
        .expect("the chain holds the item's own line")
}

/// Whether `attr` is `#[cfg(test)]`, or a `cfg(all(…))` that requires `test`.
fn is_cfg_test(attr: &Attribute) -> bool {
    if !attr.path().is_ident("cfg") {
        return false;
    }
    let syn::Meta::List(list) = &attr.meta else {
        return false;
    };
    let tokens = list.tokens.clone().into_iter().collect::<Vec<_>>();
    match tokens.as_slice() {
        [TokenTree::Ident(ident)] => ident == "test",
        [TokenTree::Ident(all), TokenTree::Group(group)] if all == "all" => group
            .stream()
            .into_iter()
            .any(|tree| matches!(tree, TokenTree::Ident(ident) if ident == "test")),
        _ => false,
    }
}

/// Whether `attr` makes its item test code: `#[cfg(test)]`, a `cfg(all(…))` that
/// requires `test`, or an attribute whose path ends in `test`, such as `#[tokio::test]`.
fn is_test_attribute(attr: &Attribute) -> bool {
    is_cfg_test(attr)
        || attr
            .path()
            .segments
            .last()
            .is_some_and(|s| s.ident == "test")
}

/// Whether `attr` is a `cfg` whose predicate names `test` other than inside `not(…)`,
/// such as `cfg(any(test, feature = "testing"))`.
fn is_cfg_support(attr: &Attribute) -> bool {
    /// Whether `tokens` name `test` outside every `not(…)` group.
    fn names_test(tokens: TokenStream) -> bool {
        let mut tokens = tokens.into_iter().peekable();
        while let Some(token) = tokens.next() {
            match token {
                TokenTree::Ident(ident) if ident == "test" => return true,
                TokenTree::Ident(ident) if ident == "not" => {
                    tokens.next_if(|next| matches!(next, TokenTree::Group(_)));
                }
                TokenTree::Group(group) if names_test(group.stream()) => return true,
                _ => {}
            }
        }
        false
    }
    if !attr.path().is_ident("cfg") {
        return false;
    }
    let syn::Meta::List(list) = &attr.meta else {
        return false;
    };
    names_test(list.tokens.clone())
}

/// The attributes of `item`, outer and inner, or none for tokens `syn` keeps whole.
fn item_attributes(item: &syn::Item) -> &[Attribute] {
    match item {
        syn::Item::Const(item) => &item.attrs,
        syn::Item::Enum(item) => &item.attrs,
        syn::Item::ExternCrate(item) => &item.attrs,
        syn::Item::Fn(item) => &item.attrs,
        syn::Item::ForeignMod(item) => &item.attrs,
        syn::Item::Impl(item) => &item.attrs,
        syn::Item::Macro(item) => &item.attrs,
        syn::Item::Mod(item) => &item.attrs,
        syn::Item::Static(item) => &item.attrs,
        syn::Item::Struct(item) => &item.attrs,
        syn::Item::Trait(item) => &item.attrs,
        syn::Item::TraitAlias(item) => &item.attrs,
        syn::Item::Type(item) => &item.attrs,
        syn::Item::Union(item) => &item.attrs,
        syn::Item::Use(item) => &item.attrs,
        _ => &[],
    }
}

/// Collects the lines of each item nested in a function's body, with no path, and of each
/// macro invocation in it, with the last segment of the macro's path. It does not
/// descend into a nested item, whose whole range it records.
#[derive(Default)]
struct Opaque(Vec<(RangeInclusive<usize>, Option<String>)>);

impl Opaque {
    fn invocation(&mut self, attrs: &[Attribute], mac: &syn::Macro) {
        let span = mac.span();
        let name = mac.path.segments.last().map(|s| s.ident.to_string());
        self.0
            .push((first_line(attrs, span)..=span.end().line, name));
    }
}

impl<'ast> Visit<'ast> for Opaque {
    fn visit_item(&mut self, node: &'ast syn::Item) {
        let span = node.span();
        self.0.push((
            first_line(item_attributes(node), span)..=span.end().line,
            None,
        ));
    }

    fn visit_expr_macro(&mut self, node: &'ast syn::ExprMacro) {
        self.invocation(&node.attrs, &node.mac);
        syn::visit::visit_expr_macro(self, node);
    }

    fn visit_stmt_macro(&mut self, node: &'ast syn::StmtMacro) {
        self.invocation(&node.attrs, &node.mac);
        syn::visit::visit_stmt_macro(self, node);
    }
}

/// The lines of `text` that hold a token, walked into every group with both of its
/// delimiters, or `None` if `text` does not tokenize. A doc comment is an attribute's
/// tokens, and a string literal holds a token on each of its lines.
fn token_lines(text: &str) -> Option<BTreeSet<usize>> {
    fn walk(tokens: TokenStream, lines: &mut BTreeSet<usize>) {
        for token in tokens {
            if let TokenTree::Group(group) = &token {
                lines.insert(group.span_open().start().line);
                lines.insert(group.span_close().start().line);
                walk(group.stream(), lines);
            } else {
                let span = token.span();
                lines.extend(span.start().line..=span.end().line);
            }
        }
    }
    let mut lines = BTreeSet::new();
    walk(TokenStream::from_str(text).ok()?, &mut lines);
    Some(lines)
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
        assert!(matches!(
            try_tree(&[("src/lib.rs", "mod inner;\n"), ("src/inner.rs", "fn {\n")]),
            Err(FullInput::Parse { .. })
        ));
    }

    #[test]
    fn a_file_a_map_names_keeps_the_module_a_crate_root_gives_it() {
        let sources = vec![
            ("src/lib.rs".into(), "pub mod pack;\n".to_owned()),
            (
                "src/pack.rs".into(),
                "#[cfg(test)]\nmod tests {\n    #[test]\n    fn packs() {}\n}\n".to_owned(),
            ),
            ("src/stray.rs".into(), "pub fn stray() {}\n".to_owned()),
        ];
        let crates = [CrateRoot {
            name: "p".to_owned(),
            root: "src/lib.rs".into(),
            package_dir: Utf8PathBuf::new(),
            build_script: false,
            proc_macro: false,
            test_only: false,
        }];
        let also = BTreeSet::from(["src/pack.rs".into(), "src/stray.rs".into()]);
        let tree = Tree::parse(sources, &crates, &also).unwrap();
        let crate_paths = tree
            .functions()
            .map(|f| (f.path.as_str(), f.crate_path.as_deref()))
            .collect_vec();
        // A file only the map names is indexed, with no crate path.
        assert_eq!(
            crate_paths,
            [
                ("tests::packs", Some("pack::tests::packs")),
                ("stray", None)
            ]
        );
        assert_eq!(
            tree.roots_of(Utf8Path::new("src/pack.rs"))
                .iter()
                .map(|c| c.name.as_str())
                .collect_vec(),
            ["p"]
        );
    }

    /// Each line sits in one place: no token, test-only code, the body of a production
    /// function, an item or a tree macro's invocation inside a body, or production code
    /// outside every body (design, Part 2).
    #[test]
    fn each_line_sits_in_one_place() {
        let lib = indoc! {r#"
            macro_rules! twice {
                ($e:expr) => {
                    $e * 2
                };
            }
            /// One.
            pub fn f(n: u32) -> u32 {
                // a note
                let m = n + 1;
                assert!(m > 0);
                twice!(m)
            }
            pub fn g() -> u32 {
                use std::cmp::max;
                max(1, 2)
            }
            pub struct S {
                #[cfg(test)]
                pub seen: u32,
            }
            pub fn h() -> u32 {
                #[cfg(test)]
                let _probe = 1;
                3
            }
            pub fn one() -> u32 { 1 }
            #[cfg(any(test, feature = "testing"))]
            pub mod testing {
                pub fn seed() -> u32 {
                    3
                }
            }
            #[test]
            fn loose() {
                assert_eq!(f(1), 4);
            }
            #[cfg(test)]
            mod tests {
                #[test]
                fn t() {
                    assert_eq!(super::h(), 3);
                }
            }
            pub mod shared;
        "#};
        let it = indoc! {r#"
            mod common;
            #[path = "../src/shared.rs"]
            mod shared;
            #[test]
            fn it() {
                assert_eq!(common::setup() + shared::s(), 12);
            }
        "#};
        let tree = tree(&[
            ("src/lib.rs", lib),
            ("src/shared.rs", "pub fn s() -> u32 {\n    5\n}\n"),
            ("tests/it.rs", it),
            ("tests/common/mod.rs", "pub fn setup() -> u32 {\n    7\n}\n"),
            ("tests/fixtures/x.rs", "pub fn x() -> u32 {\n    9\n}\n"),
        ]);
        let place = |file: &str, line: usize| match tree.place(
            Utf8Path::new(file),
            line,
            tree.macro_names(),
        ) {
            Some(Place::NoToken) => "no token".to_owned(),
            Some(Place::TestOnly) => "test-only".to_owned(),
            Some(Place::Body(function)) => format!("body {}", function.path),
            Some(Place::InBodyItem) => "in a body's item".to_owned(),
            Some(Place::OutsideBody) => "outside".to_owned(),
            None => "unreached".to_owned(),
        };
        let rows = [
            ("src/lib.rs", 3, "outside"),
            // A doc comment is an attribute of its item.
            ("src/lib.rs", 6, "outside"),
            ("src/lib.rs", 7, "outside"),
            ("src/lib.rs", 8, "no token"),
            ("src/lib.rs", 9, "body f"),
            // A macro the tree does not define expands where it is.
            ("src/lib.rs", 10, "body f"),
            // One the tree defines can emit an item that reaches past the function.
            ("src/lib.rs", 11, "in a body's item"),
            // Any item declared in a body, whatever its kind.
            ("src/lib.rs", 14, "in a body's item"),
            ("src/lib.rs", 15, "body g"),
            // A `cfg(test)` field or statement is not an item, so it is production.
            ("src/lib.rs", 18, "outside"),
            ("src/lib.rs", 19, "outside"),
            ("src/lib.rs", 22, "body h"),
            ("src/lib.rs", 23, "body h"),
            // A body on its signature's line is not wholly inside the body.
            ("src/lib.rs", 26, "outside"),
            // `cfg(any(test, …))` can compile into another package's build.
            ("src/lib.rs", 30, "body testing::seed"),
            ("src/lib.rs", 33, "test-only"),
            ("src/lib.rs", 35, "test-only"),
            ("src/lib.rs", 37, "test-only"),
            ("src/lib.rs", 40, "test-only"),
            ("src/lib.rs", 41, "test-only"),
            // A library root reaches this file, so it is production.
            ("src/shared.rs", 2, "body s"),
            // Only a test root reaches these.
            ("tests/it.rs", 3, "test-only"),
            ("tests/it.rs", 6, "test-only"),
            ("tests/common/mod.rs", 2, "test-only"),
            ("tests/fixtures/x.rs", 2, "unreached"),
        ];
        for (file, line, expected) in rows {
            assert_eq!(place(file, line), expected, "{file}:{line}");
        }
    }

    /// An item of any kind under `#[cfg(test)]` is test-only, in a module, an impl, a
    /// trait or an `extern` block. An item beside it without the attribute is not.
    #[test]
    fn an_item_of_any_kind_under_cfg_test_is_test_only() {
        let lib = indoc! {r#"
            #[cfg(test)]
            const C: u32 = 1;
            #[cfg(test)]
            enum E {}
            #[cfg(test)]
            extern crate std as s;
            #[cfg(test)]
            extern "C" {}
            #[cfg(test)]
            impl S {}
            #[cfg(test)]
            macro_rules! m { () => {}; }
            #[cfg(test)]
            static T: u32 = 1;
            #[cfg(test)]
            struct U;
            #[cfg(test)]
            trait Tr {}
            #[cfg(test)]
            trait Al = Tr;
            #[cfg(test)]
            type Ty = u32;
            #[cfg(test)]
            union Un { a: u32 }
            #[cfg(test)]
            use std::fmt;
            pub struct S;
            impl S {
                #[cfg(test)]
                const K: u32 = 1;
                #[cfg(test)]
                fn f() {}
                #[cfg(test)]
                type A = u32;
                #[cfg(test)]
                m!();
                pub const P: u32 = 2;
            }
            pub trait Q {
                #[cfg(test)]
                const K: u32;
                #[cfg(test)]
                fn f();
                #[cfg(test)]
                type A;
                #[cfg(test)]
                m!();
                const P: u32;
            }
            extern "C" {
                #[cfg(test)]
                fn ff();
                #[cfg(test)]
                static FS: u32;
                #[cfg(test)]
                type FT;
                #[cfg(test)]
                m!();
                fn live();
            }
        "#};
        let tree = tree(&[("src/lib.rs", lib)]);
        // Each item's attribute is on its own lines, so the test items are these ranges.
        let test_only = [1..=26, 29..=36, 40..=47, 51..=58];
        for line in 1..=60 {
            let place = tree.place(Utf8Path::new("src/lib.rs"), line, tree.macro_names());
            assert_eq!(
                place == Some(Place::TestOnly),
                test_only.iter().any(|lines| lines.contains(&line)),
                "src/lib.rs:{line} is {place:?}"
            );
        }
    }

    /// A file is test-only, test support, and of each crate root, by every way a root
    /// reaches it: through a `mod` or an `include!`, under each `cfg` on the way. A crate
    /// that includes a file as data is that file's includer.
    #[test]
    fn a_file_takes_test_code_support_and_roots_from_every_way_a_root_reaches_it() {
        let lib = indoc! {r#"
            #[cfg(test)]
            mod helpers;
            #[cfg(any(test, feature = "testing"))]
            pub mod testing;
            #[cfg(not(test))]
            pub mod live;
            #[cfg(any(unix, windows))]
            pub mod either;
            #[cfg(test)]
            mod t {
                mod inner;
                include!("gen_test.rs");
            }
            include!("gen.rs");
            pub mod shared;
            #[test]
            fn a_test() {}
            pub fn plain() -> u32 {
                1
            } pub const AFTER: u32 = 2;
            pub fn data() -> usize {
                include_str!("../other/src/a.rs").len()
                    + include_bytes!("../other/src/b.rs").len()
                    + include!("../other/src/c.rs")
                    + include_str!("shared/mod.rs").len()
            }
            macro_rules! nop {
                () => {};
            }
            pub fn stmt() {
                nop!();
                let _ = 1;
            }
        "#};
        let function = |name: &str| format!("pub fn {name}() -> u32 {{\n    1\n}}\n");
        let tree = tree(&[
            ("src/lib.rs", lib),
            ("src/helpers.rs", &format!("{}mod sub;\n", function("h"))),
            ("src/helpers/sub.rs", &function("hs")),
            (
                "src/testing.rs",
                &format!("{}pub mod deeper;\n", function("seed")),
            ),
            ("src/testing/deeper.rs", &function("d")),
            ("src/live.rs", &function("l")),
            ("src/either.rs", &function("e")),
            ("src/t/inner.rs", &function("i")),
            ("src/gen_test.rs", &function("gt")),
            ("src/gen.rs", &function("g")),
            ("src/shared/mod.rs", "pub mod nested;\n"),
            ("src/shared/nested.rs", &function("n")),
            (
                "tests/it.rs",
                "#[path = \"../src/shared/mod.rs\"]\nmod shared;\n",
            ),
            (
                "other/src/lib.rs",
                "pub mod a;\npub const X: &str = include_str!(\"x.txt\");\n",
            ),
            ("other/src/a.rs", "pub fn a() {}\n"),
        ]);
        let place = |file: &str, line: usize| match tree.place(
            Utf8Path::new(file),
            line,
            tree.macro_names(),
        ) {
            Some(Place::TestOnly) => "test-only".to_owned(),
            Some(Place::Body(function)) => format!("body {}", function.path),
            Some(Place::InBodyItem) => "in a body's item".to_owned(),
            Some(Place::OutsideBody) => "outside".to_owned(),
            other => format!("{other:?}"),
        };
        let places = [
            ("src/helpers.rs", 2, "test-only"),
            ("src/helpers/sub.rs", 2, "test-only"),
            ("src/t/inner.rs", 2, "test-only"),
            ("src/gen_test.rs", 2, "test-only"),
            ("src/gen.rs", 2, "body g"),
            // Test support is production code to the selection.
            ("src/testing.rs", 2, "body seed"),
            ("src/lib.rs", 19, "body plain"),
            // A closing brace's line is outside the body.
            ("src/lib.rs", 20, "outside"),
            ("src/lib.rs", 31, "in a body's item"),
            ("src/lib.rs", 32, "body stmt"),
        ];
        for (file, line, expected) in places {
            assert_eq!(place(file, line), expected, "{file}:{line}");
        }
        let support = tree
            .functions()
            .map(|f| (f.path.as_str(), f.support))
            .collect::<BTreeMap<_, _>>();
        assert_eq!(
            support,
            BTreeMap::from([
                ("a", false),
                ("a_test", true),
                ("d", true),
                ("data", false),
                ("e", false),
                ("g", false),
                ("gt", true),
                ("h", true),
                ("hs", true),
                ("i", true),
                ("l", false),
                ("n", false),
                ("plain", false),
                ("seed", true),
                ("stmt", false),
            ])
        );
        let names = |roots: Vec<&CrateRoot>| roots.iter().map(|r| r.name.clone()).collect_vec();
        let roots_of = |file: &str| names(tree.roots_of(Utf8Path::new(file)));
        let includers = |file: &str| names(tree.includers(Utf8Path::new(file)));
        assert_eq!(roots_of("src/shared/nested.rs"), ["p", "it"]);
        assert_eq!(roots_of("src/lib.rs"), ["p"]);
        assert_eq!(roots_of("tests/it.rs"), ["it"]);
        for file in ["other/src/a.rs", "other/src/b.rs", "other/src/c.rs"] {
            assert_eq!(includers(file), ["p"], "{file}");
        }
        // The crate that includes it also reaches it.
        assert_eq!(includers("src/shared/mod.rs"), Vec::<String>::new());
    }
}
