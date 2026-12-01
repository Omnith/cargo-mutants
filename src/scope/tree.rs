//! The Rust items of a tree, parsed with `syn`.

use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::ops::RangeInclusive;

use camino::{Utf8Component, Utf8Path, Utf8PathBuf};
use proc_macro2::{Spacing, TokenStream, TokenTree};
use quote::ToTokens;
use syn::spanned::Spanned;
use syn::token::Brace;
use syn::visit::Visit;
use syn::{
    AttrStyle, Attribute, ForeignItemFn, ForeignItemMacro, ForeignItemStatic, ForeignItemType,
    ImplItemConst, ImplItemFn, ImplItemMacro, ImplItemType, ItemConst, ItemEnum, ItemExternCrate,
    ItemFn, ItemForeignMod, ItemImpl, ItemMacro, ItemMod, ItemStatic, ItemStruct, ItemTrait,
    ItemType, ItemUnion, ItemUse, TraitItemConst, TraitItemFn, TraitItemMacro, TraitItemType,
    UseTree,
};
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
    /// Every item a changed line can be in, each before the items it holds.
    items: Vec<Item>,
    /// The lines of each `cfg` and `cfg_attr` attribute, wherever it is.
    cfg_lines: Vec<RangeInclusive<usize>>,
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

/// An item a changed line can be in.
///
/// Items inside a function's body are not indexed, except nested functions: a line
/// there is the function's.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Item {
    /// Its path within its file. A function's is its [`FnItem`] path, a named item's is
    /// its namespace and its name, and an `impl`'s is the namespace its functions are in,
    /// such as `<Guard as Drop>`. Another item's is the namespace it is in.
    pub path: String,
    /// The inline module of its file whose functions a change to a module-level item
    /// marks, such as `a::b`, or empty for the file's top level. A module's own header
    /// and attributes are in that module.
    pub module: String,
    /// Its lines, its attributes and doc comments included.
    pub lines: RangeInclusive<usize>,
    /// For a module, `impl`, trait or `extern` block, the lines between its braces, which
    /// it does not hold.
    body: Option<RangeInclusive<usize>>,
    pub kind: ItemKind,
}

/// What an [`Item`] is, as the resolution rules read it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum ItemKind {
    /// A function with a body, and the identifiers its tokens hold, macro bodies
    /// included. Each macro it invokes is also there as `<name>!`.
    Function {
        name: String,
        const_fn: bool,
        idents: BTreeSet<String>,
    },
    /// A named item that is not a function: a `const`, `static`, `struct`, `enum`,
    /// `union`, `type`, trait header, associated item, trait method with no body, or
    /// foreign item.
    Named { name: String, refers: Refers },
    /// A `use`, with each `name as rename` it holds.
    Use { renames: Vec<(String, String)> },
    /// Another module-level item, by its kind: an inner `attribute`, a `mod` header, an
    /// `extern crate`, an `extern` block header or an unnamed `const _`.
    Module(&'static str),
    /// An `impl` block's header and braces, by the last segment of its self type and of
    /// its trait.
    Impl {
        self_type: String,
        trait_name: Option<String>,
    },
    /// An item-position macro invocation, or a `macro_rules!` definition.
    Macro(MacroItem),
    /// Tokens `syn` keeps without parsing them.
    Verbatim,
}

/// An item-position macro, by the last segment of its path.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct MacroItem {
    /// The macro's name: the one an invocation calls, or the one a `macro_rules!` defines.
    pub name: String,
    /// It is a `macro_rules!` definition, not an invocation.
    pub definition: bool,
}

/// What a named item's own tokens name, so that a name derives from the names in them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Refers {
    /// The identifiers of a `const`'s or `static`'s initializer.
    Value(BTreeSet<String>),
    /// The identifiers of a `type` alias's type.
    Alias(BTreeSet<String>),
    /// No name derives through it.
    Nothing,
}

impl Item {
    /// Whether the item holds `line`: a module, `impl`, trait or `extern` block holds
    /// none of the lines between its braces.
    fn holds(&self, line: usize) -> bool {
        self.lines.contains(&line) && !self.body.as_ref().is_some_and(|body| body.contains(&line))
    }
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
                items,
                cfg_lines,
                ..
            } = indexer;
            functions.sort_by(|a, b| (a.lines.start(), &a.path).cmp(&(b.lines.start(), &b.path)));
            // A file only `also` names is indexed, but nothing it declares is followed:
            // no crate root reaches what it reaches.
            if reach.module.is_some() {
                queue.extend(reached);
            }
            files.insert(reach.file, (functions, items, cfg_lines));
        }
        // Take each indexed file's text only once the walk, which looks files up by
        // path, is done.
        let files = files
            .into_iter()
            .map(|(file, (functions, items, cfg_lines))| {
                let text = texts.remove(&file).expect("an indexed file has a text");
                let indexed = IndexedFile {
                    text,
                    functions,
                    items,
                    cfg_lines,
                };
                (file, indexed)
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

    /// The innermost item of `file` that holds `line`, from 1.
    pub(crate) fn item_at(&self, file: &Utf8Path, line: usize) -> Option<&Item> {
        self.files
            .get(file)?
            .items
            .iter()
            .enumerate()
            .filter(|(_, item)| item.holds(line))
            // Items are recorded outermost first, so of two on the same lines the later
            // is inside the other.
            .min_by_key(|(index, item)| (item.lines.end() - item.lines.start(), Reverse(*index)))
            .map(|(_, item)| item)
    }

    /// The item of `file` at `path` that `wanted` accepts.
    pub(crate) fn item_by_path(
        &self,
        file: &Utf8Path,
        path: &str,
        wanted: impl Fn(&ItemKind) -> bool,
    ) -> Option<&Item> {
        self.files
            .get(file)?
            .items
            .iter()
            .find(|item| item.path == path && wanted(&item.kind))
    }

    /// Every item, with its file, ordered by file.
    pub(crate) fn items(&self) -> impl Iterator<Item = (&Utf8Path, &Item)> {
        self.files
            .iter()
            .flat_map(|(path, file)| file.items.iter().map(move |item| (path.as_path(), item)))
    }

    /// The functions of `file` in its inline `module` and the modules inside it, or every
    /// function of the file for the empty module.
    pub(crate) fn functions_in<'t>(
        &'t self,
        file: &Utf8Path,
        module: &'t str,
    ) -> impl Iterator<Item = &'t FnItem> {
        self.files
            .get(file)
            .into_iter()
            .flat_map(|file| &file.functions)
            .filter(move |function| {
                module.is_empty()
                    || function
                        .path
                        .strip_prefix(module)
                        .is_some_and(|rest| rest.starts_with("::"))
            })
    }

    /// Whether `line` of `file`, from 1, is in a `cfg` or `cfg_attr` attribute.
    pub(crate) fn in_cfg(&self, file: &Utf8Path, line: usize) -> bool {
        self.files
            .get(file)
            .is_some_and(|file| file.cfg_lines.iter().any(|lines| lines.contains(&line)))
    }

    /// The text of `line` of `file`, from 1, without its line ending.
    pub(crate) fn line(&self, file: &Utf8Path, line: usize) -> Option<&str> {
        self.files.get(file)?.text.lines().nth(line.checked_sub(1)?)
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
    items: Vec<Item>,
    cfg_lines: Vec<RangeInclusive<usize>>,
    /// How many function bodies enclose the item being visited.
    fn_depth: usize,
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
            items: Vec::new(),
            cfg_lines: Vec::new(),
            fn_depth: 0,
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

    /// Record a function named `name` whose item is `node`, then visit its body under its
    /// name.
    fn function(
        &mut self,
        name: String,
        const_fn: bool,
        attrs: &[Attribute],
        node: &impl ToTokens,
        visit: impl FnOnce(&mut Self),
    ) {
        let span = node.span();
        let first = first_line(attrs, span);
        self.namespace.push(name.clone());
        let path = self.namespace.join("::");
        let crate_path = self.reach.module.as_ref().map(|module| {
            module
                .iter()
                .chain(&self.namespace)
                .map(String::as_str)
                .collect::<Vec<_>>()
                .join("::")
        });
        self.items.push(Item {
            path: path.clone(),
            module: self.modules.join("::"),
            lines: first..=span.end().line,
            body: None,
            kind: ItemKind::Function {
                name,
                const_fn,
                idents: idents(node.to_token_stream()),
            },
        });
        self.functions.push(FnItem {
            file: self.reach.file.clone(),
            path,
            crate_path,
            lines: first..=span.end().line,
        });
        self.fn_depth += 1;
        visit(self);
        self.fn_depth -= 1;
        self.namespace.pop();
    }

    /// Record an item that is not a function, unless it is inside a function's body.
    ///
    /// A named item's path is its namespace and `name`; another's is its namespace.
    /// `braces` are a block's, whose lines between them the item does not hold.
    fn record(
        &mut self,
        name: Option<&str>,
        attrs: &[Attribute],
        span: proc_macro2::Span,
        braces: Option<&Brace>,
        kind: ItemKind,
    ) {
        if self.fn_depth > 0 {
            return;
        }
        let path = self
            .namespace
            .iter()
            .map(String::as_str)
            .chain(name)
            .collect::<Vec<_>>()
            .join("::");
        let body = braces.and_then(|braces| {
            let open = braces.span.open().start().line;
            let close = braces.span.close().start().line;
            (close > open + 1).then(|| open + 1..=close - 1)
        });
        self.items.push(Item {
            path,
            module: self.modules.join("::"),
            lines: first_line(attrs, span)..=span.end().line,
            body,
            kind,
        });
    }

    /// Record a named item.
    fn named(
        &mut self,
        ident: &syn::Ident,
        attrs: &[Attribute],
        node: &impl Spanned,
        refers: Refers,
    ) {
        let name = ident.to_string();
        let kind = ItemKind::Named {
            name: name.clone(),
            refers,
        };
        self.record(Some(&name), attrs, node.span(), None, kind);
    }

    /// Record each inner attribute in `attrs` as a module-level item, in the module
    /// being visited.
    fn inner_attributes(&mut self, attrs: &[Attribute]) {
        for attr in attrs
            .iter()
            .filter(|attr| matches!(attr.style, AttrStyle::Inner(_)))
        {
            self.record(None, &[], attr.span(), None, ItemKind::Module("attribute"));
        }
    }

    /// Visit an item under one more namespace segment.
    fn within(&mut self, segment: String, visit: impl FnOnce(&mut Self)) {
        self.namespace.push(segment);
        visit(self);
        self.namespace.pop();
    }
}

impl<'ast> Visit<'ast> for Indexer<'_> {
    fn visit_file(&mut self, node: &'ast syn::File) {
        self.inner_attributes(&node.attrs);
        syn::visit::visit_file(self, node);
    }

    fn visit_attribute(&mut self, node: &'ast Attribute) {
        if node.path().is_ident("cfg") || node.path().is_ident("cfg_attr") {
            let span = node.span();
            self.cfg_lines.push(span.start().line..=span.end().line);
        }
        syn::visit::visit_attribute(self, node);
    }

    fn visit_item(&mut self, node: &'ast syn::Item) {
        if let syn::Item::Verbatim(tokens) = node {
            self.record(None, &[], tokens.span(), None, ItemKind::Verbatim);
        }
        syn::visit::visit_item(self, node);
    }

    fn visit_item_fn(&mut self, node: &'ast ItemFn) {
        self.function(
            node.sig.ident.to_string(),
            node.sig.constness.is_some(),
            &node.attrs,
            node,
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
            |this| {
                syn::visit::visit_impl_item_fn(this, node);
            },
        );
    }

    fn visit_trait_item_fn(&mut self, node: &'ast TraitItemFn) {
        if node.default.is_some() {
            self.function(
                node.sig.ident.to_string(),
                node.sig.constness.is_some(),
                &node.attrs,
                node,
                |this| {
                    syn::visit::visit_trait_item_fn(this, node);
                },
            );
        } else {
            self.named(&node.sig.ident, &node.attrs, node, Refers::Nothing);
            syn::visit::visit_trait_item_fn(self, node);
        }
    }

    fn visit_item_const(&mut self, node: &'ast ItemConst) {
        if node.ident == "_" {
            self.record(
                None,
                &node.attrs,
                node.span(),
                None,
                ItemKind::Module("const _"),
            );
        } else {
            let refers = Refers::Value(idents(node.expr.to_token_stream()));
            self.named(&node.ident, &node.attrs, node, refers);
        }
        syn::visit::visit_item_const(self, node);
    }

    fn visit_item_static(&mut self, node: &'ast ItemStatic) {
        let refers = Refers::Value(idents(node.expr.to_token_stream()));
        self.named(&node.ident, &node.attrs, node, refers);
        syn::visit::visit_item_static(self, node);
    }

    fn visit_item_struct(&mut self, node: &'ast ItemStruct) {
        self.named(&node.ident, &node.attrs, node, Refers::Nothing);
        syn::visit::visit_item_struct(self, node);
    }

    fn visit_item_enum(&mut self, node: &'ast ItemEnum) {
        self.named(&node.ident, &node.attrs, node, Refers::Nothing);
        syn::visit::visit_item_enum(self, node);
    }

    fn visit_item_union(&mut self, node: &'ast ItemUnion) {
        self.named(&node.ident, &node.attrs, node, Refers::Nothing);
        syn::visit::visit_item_union(self, node);
    }

    fn visit_item_type(&mut self, node: &'ast ItemType) {
        let refers = Refers::Alias(idents(node.ty.to_token_stream()));
        self.named(&node.ident, &node.attrs, node, refers);
        syn::visit::visit_item_type(self, node);
    }

    fn visit_item_use(&mut self, node: &'ast ItemUse) {
        let mut renames = Vec::new();
        use_renames(&node.tree, &mut renames);
        self.record(
            None,
            &node.attrs,
            node.span(),
            None,
            ItemKind::Use { renames },
        );
        syn::visit::visit_item_use(self, node);
    }

    fn visit_item_extern_crate(&mut self, node: &'ast ItemExternCrate) {
        self.record(
            None,
            &node.attrs,
            node.span(),
            None,
            ItemKind::Module("extern crate"),
        );
        syn::visit::visit_item_extern_crate(self, node);
    }

    fn visit_item_foreign_mod(&mut self, node: &'ast ItemForeignMod) {
        self.record(
            None,
            &node.attrs,
            node.span(),
            Some(&node.brace_token),
            ItemKind::Module("extern block"),
        );
        self.inner_attributes(&node.attrs);
        syn::visit::visit_item_foreign_mod(self, node);
    }

    fn visit_foreign_item_fn(&mut self, node: &'ast ForeignItemFn) {
        self.named(&node.sig.ident, &node.attrs, node, Refers::Nothing);
        syn::visit::visit_foreign_item_fn(self, node);
    }

    fn visit_foreign_item_static(&mut self, node: &'ast ForeignItemStatic) {
        self.named(&node.ident, &node.attrs, node, Refers::Nothing);
        syn::visit::visit_foreign_item_static(self, node);
    }

    fn visit_foreign_item_type(&mut self, node: &'ast ForeignItemType) {
        self.named(&node.ident, &node.attrs, node, Refers::Nothing);
        syn::visit::visit_foreign_item_type(self, node);
    }

    fn visit_foreign_item_macro(&mut self, node: &'ast ForeignItemMacro) {
        if let Some(segment) = node.mac.path.segments.last() {
            self.named(&segment.ident, &node.attrs, node, Refers::Nothing);
        }
        syn::visit::visit_foreign_item_macro(self, node);
    }

    fn visit_impl_item_const(&mut self, node: &'ast ImplItemConst) {
        let refers = Refers::Value(idents(node.expr.to_token_stream()));
        self.named(&node.ident, &node.attrs, node, refers);
        syn::visit::visit_impl_item_const(self, node);
    }

    fn visit_impl_item_type(&mut self, node: &'ast ImplItemType) {
        self.named(&node.ident, &node.attrs, node, Refers::Nothing);
        syn::visit::visit_impl_item_type(self, node);
    }

    fn visit_impl_item_macro(&mut self, node: &'ast ImplItemMacro) {
        if let Some(segment) = node.mac.path.segments.last() {
            self.named(&segment.ident, &node.attrs, node, Refers::Nothing);
        }
        syn::visit::visit_impl_item_macro(self, node);
    }

    fn visit_trait_item_const(&mut self, node: &'ast TraitItemConst) {
        let refers = node.default.as_ref().map_or(Refers::Nothing, |(_, expr)| {
            Refers::Value(idents(expr.to_token_stream()))
        });
        self.named(&node.ident, &node.attrs, node, refers);
        syn::visit::visit_trait_item_const(self, node);
    }

    fn visit_trait_item_type(&mut self, node: &'ast TraitItemType) {
        self.named(&node.ident, &node.attrs, node, Refers::Nothing);
        syn::visit::visit_trait_item_type(self, node);
    }

    fn visit_trait_item_macro(&mut self, node: &'ast TraitItemMacro) {
        if let Some(segment) = node.mac.path.segments.last() {
            self.named(&segment.ident, &node.attrs, node, Refers::Nothing);
        }
        syn::visit::visit_trait_item_macro(self, node);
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
            None => self_type.clone(),
        };
        self.record(
            Some(&segment),
            &node.attrs,
            node.span(),
            Some(&node.brace_token),
            ItemKind::Impl {
                self_type,
                trait_name,
            },
        );
        self.within(segment, |this| {
            this.inner_attributes(&node.attrs);
            syn::visit::visit_item_impl(this, node);
        });
    }

    fn visit_item_trait(&mut self, node: &'ast ItemTrait) {
        let name = node.ident.to_string();
        let kind = ItemKind::Named {
            name: name.clone(),
            refers: Refers::Nothing,
        };
        self.record(
            Some(&name),
            &node.attrs,
            node.span(),
            Some(&node.brace_token),
            kind,
        );
        self.within(name, |this| {
            this.inner_attributes(&node.attrs);
            syn::visit::visit_item_trait(this, node);
        });
    }

    fn visit_item_mod(&mut self, node: &'ast ItemMod) {
        let name = node.ident.to_string();
        // An absolute `#[path]` is refused, as the mutation visitor refuses it.
        let path_attribute = find_path_attribute(&node.attrs).ok().flatten();
        if let Some((braces, _)) = &node.content {
            let dir = normalize(
                &self
                    .mod_dir()
                    .join(path_attribute.as_deref().unwrap_or(Utf8Path::new(&name))),
            );
            self.mod_dirs.push(dir);
            self.modules.push(name.clone());
            // An inline module's header and attributes are in the module itself.
            self.record(
                None,
                &node.attrs,
                node.span(),
                Some(braces),
                ItemKind::Module("mod"),
            );
            self.within(name, |this| {
                this.inner_attributes(&node.attrs);
                syn::visit::visit_item_mod(this, node);
            });
            self.modules.pop();
            self.mod_dirs.pop();
            return;
        }
        self.record(
            None,
            &node.attrs,
            node.span(),
            None,
            ItemKind::Module("mod"),
        );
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
            mod_dir,
        });
    }

    fn visit_item_macro(&mut self, node: &'ast ItemMacro) {
        let name = match &node.ident {
            Some(ident) if node.mac.path.is_ident("macro_rules") => Some((ident.to_string(), true)),
            _ => node
                .mac
                .path
                .segments
                .last()
                .map(|segment| (segment.ident.to_string(), false)),
        };
        if let Some((name, definition)) = name {
            let kind = ItemKind::Macro(MacroItem { name, definition });
            self.record(None, &node.attrs, node.span(), None, kind);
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
                mod_dir: self.mod_dir().to_owned(),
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

/// Every identifier in `tokens`, in groups too, so macro bodies count, and each macro an
/// identifier followed by a lone `!` invokes, as `<name>!`.
fn idents(tokens: TokenStream) -> BTreeSet<String> {
    let mut found = BTreeSet::new();
    let mut streams = vec![tokens];
    while let Some(stream) = streams.pop() {
        let mut last_ident = None;
        for tree in stream {
            match tree {
                TokenTree::Ident(ident) => {
                    let ident = ident.to_string();
                    found.insert(ident.clone());
                    last_ident = Some(ident);
                    continue;
                }
                // `x != y` joins its `!` to the `=`; an invocation's `!` stands alone.
                TokenTree::Punct(punct)
                    if punct.as_char() == '!' && punct.spacing() == Spacing::Alone =>
                {
                    if let Some(name) = last_ident.take() {
                        found.insert(format!("{name}!"));
                    }
                }
                TokenTree::Group(group) => streams.push(group.stream()),
                TokenTree::Punct(_) | TokenTree::Literal(_) => {}
            }
            last_ident = None;
        }
    }
    found
}

/// Each `name as rename` of a `use` tree.
fn use_renames(tree: &UseTree, renames: &mut Vec<(String, String)>) {
    match tree {
        UseTree::Path(path) => use_renames(&path.tree, renames),
        UseTree::Rename(rename) => {
            renames.push((rename.ident.to_string(), rename.rename.to_string()));
        }
        UseTree::Group(group) => {
            for tree in &group.items {
                use_renames(tree, renames);
            }
        }
        UseTree::Name(_) | UseTree::Glob(_) => {}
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
