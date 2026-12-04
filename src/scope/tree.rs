//! The Rust items of a tree, parsed with `syn`.

use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::ops::RangeInclusive;
use std::str::FromStr;

use camino::{Utf8Component, Utf8Path, Utf8PathBuf};
use proc_macro2::{Delimiter, Spacing, TokenStream, TokenTree};
use quote::ToTokens;
use syn::spanned::Spanned;
use syn::token::Brace;
use syn::visit::Visit;
use syn::{
    AttrStyle, Attribute, ForeignItem, ForeignItemFn, ForeignItemMacro, ForeignItemStatic,
    ForeignItemType, ImplItem, ImplItemConst, ImplItemFn, ImplItemMacro, ImplItemType, ItemConst,
    ItemEnum, ItemExternCrate, ItemFn, ItemForeignMod, ItemImpl, ItemMacro, ItemMod, ItemStatic,
    ItemStruct, ItemTrait, ItemType, ItemUnion, ItemUse, TraitItem, TraitItemConst, TraitItemFn,
    TraitItemMacro, TraitItemType, UseTree,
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
    #[allow(
        dead_code,
        reason = "coverage-scope bridge: Task 25's resolver reads it through `Tree::macro_names`"
    )]
    macro_names: BTreeSet<String>,
}

/// Where a line of a file sits, as the scope rules read it (design, Part 2).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[allow(
    dead_code,
    reason = "coverage-scope bridge: Task 25's resolver reads it"
)]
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
    /// Every item a changed line can be in, each before the items it holds.
    items: Vec<Item>,
    /// The lines of each `cfg` and `cfg_attr` attribute, wherever it is.
    cfg_lines: Vec<RangeInclusive<usize>>,
    /// The module path of the file's top level within its crate, if a crate root reaches
    /// it.
    module: Option<Vec<String>>,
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
    #[allow(
        dead_code,
        reason = "coverage-scope bridge: Task 25's resolver reads it through `Tree::place`"
    )]
    token_lines: Option<BTreeSet<usize>>,
    /// The lines of each item that is test code: under `#[cfg(test)]` or
    /// `cfg(all(…, test, …))`, or with an attribute whose path ends in `test`, its
    /// attributes and doc comments included.
    #[allow(
        dead_code,
        reason = "coverage-scope bridge: Task 25's resolver reads it through `Tree::place`"
    )]
    test_items: Vec<RangeInclusive<usize>>,
    /// The files that an `include_str!`, `include_bytes!` or `include!` with a literal
    /// path names, anywhere in the file.
    #[allow(
        dead_code,
        reason = "coverage-scope bridge: Task 25's resolver reads it through `Tree::includers`"
    )]
    includes: Vec<Utf8PathBuf>,
    /// Every struct, enum, union and `type` alias outside a function's body.
    types: Vec<TypeDef>,
    /// What each `use` outside a function's body brings in.
    uses: Vec<UseBinding>,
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
        /// The paths its tokens hold, macro bodies included.
        paths: BTreeSet<Vec<String>>,
        /// The path of the self type of the `impl` it is in.
        self_type: Option<Vec<String>>,
        /// The paths its body calls, macro bodies included, as `rate(…)` or
        /// `crate::rate(…)` call them.
        calls: BTreeSet<Vec<String>>,
        /// The method names its body calls, macro bodies included, as `m.reading(…)`
        /// calls `reading`.
        methods: BTreeSet<String>,
        /// It is test code: a test, a function under `#[cfg(test)]`, or one in a `tests`
        /// directory.
        test: bool,
        /// Its body assigns into a field, or an index of one, the result of a call to a
        /// deserializer with no turbofish, whose type is inferred from the field.
        field_deserialize: bool,
    },
    /// A named item that is not a function: a `const`, `static`, `struct`, `enum`,
    /// `union`, `type`, trait header, associated item, trait method with no body, or
    /// foreign item.
    Named { name: String, refers: Refers },
    /// A `use`, with each `name as rename` it holds, and what it binds.
    Use {
        renames: Vec<(String, String)>,
        /// Each name it binds in its module. `as _` binds none.
        bound: BTreeSet<String>,
        /// It holds a glob, whose names no rule lists.
        glob: bool,
        /// It has a visibility, so modules outside its own can name what it binds.
        exported: bool,
    },
    /// A `mod` item's header and attributes, inline or not, by the inline module path,
    /// within its file, of the module it declares, such as `a::b`.
    Mod { module: String },
    /// Another module-level item, by its kind: an inner `attribute`, an `extern crate`,
    /// an `extern` block header or an unnamed `const _`.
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
    /// For a definition, the derived types its transcribers emit.
    pub emits: Emits,
    /// For an invocation, the identifier after its leading outer attributes and its
    /// visibility: what a `$name:ident` after nothing but those binds.
    pub head_ident: Option<String>,
}

/// The structs, enums and unions with a `derive(…)` that a `macro_rules!` emits.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Emits {
    /// Names written in a transcriber.
    pub literal: BTreeSet<String>,
    /// A transcriber names one by the `$name:ident` that the arm's matcher puts after
    /// nothing but `$(#[$m:meta])*` and an optional `$v:vis`, which an invocation binds.
    pub bound: bool,
    /// A transcriber names one by any other metavariable, which the fork can't bind.
    pub unbound: bool,
}

/// A struct, enum, union or `type` alias.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct TypeDef {
    pub name: String,
    /// Its path within its file, as its [`Item`]'s.
    pub path: String,
    /// The inline module of its file it is in, as its [`Item`]'s.
    pub module: String,
    /// Its lines, its attributes and doc comments included.
    pub lines: RangeInclusive<usize>,
    /// The last segment of each name in its `derive(…)` and `cfg_attr(…, derive(…))`.
    pub derives: BTreeSet<String>,
    /// The path of each outer attribute, doc comments included, as its segments.
    pub attributes: Vec<Vec<String>>,
    /// The paths its fields' and variants' types hold, walked whole, or an alias's
    /// right side.
    pub holds: BTreeSet<Vec<String>>,
    /// An enum's variants.
    pub variants: BTreeSet<String>,
}

/// One name a `use` brings into its module.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct UseBinding {
    /// The inline module of its file it is in.
    pub module: String,
    /// The path it imports, or for a glob the path whose names it imports.
    pub path: Vec<String>,
    /// The name it binds, or `None` for a glob.
    pub name: Option<String>,
}

/// What a named item's own tokens name, so that a name derives from the names in them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Refers {
    /// The identifiers of a `const`'s or `static`'s initializer, and the paths its type
    /// and initializer hold.
    Value {
        idents: BTreeSet<String>,
        paths: BTreeSet<Vec<String>>,
    },
    /// The identifiers of a `type` alias's type.
    Alias(BTreeSet<String>),
    /// No name derives through it.
    Nothing,
}

impl Item {
    /// For a function in an `impl`, the last segment of the impl's self type and of its
    /// trait, read from the function's path.
    pub(crate) fn impl_of(&self) -> Option<(&str, Option<&str>)> {
        let ItemKind::Function {
            self_type: Some(_), ..
        } = &self.kind
        else {
            return None;
        };
        let (parent, _) = self.path.rsplit_once("::")?;
        let segment = parent.rsplit("::").next()?;
        Some(
            match segment
                .strip_prefix('<')
                .and_then(|s| s.strip_suffix('>'))
                .and_then(|s| s.split_once(" as "))
            {
                Some((self_type, trait_name)) => (self_type, Some(trait_name)),
                None => (segment, None),
            },
        )
    }

    /// Whether the item is a function at its module's level: not in an `impl` or a
    /// trait, and not nested in another function.
    pub(crate) fn is_free_function(&self) -> bool {
        matches!(&self.kind, ItemKind::Function { name, .. } if self.is_module_level(name))
    }

    /// Whether the item, named `name`, is at its module's level: its path is its module's
    /// and its name.
    pub(crate) fn is_module_level(&self, name: &str) -> bool {
        if self.module.is_empty() {
            self.path == name
        } else {
            self.path
                .strip_prefix(self.module.as_str())
                .and_then(|rest| rest.strip_prefix("::"))
                == Some(name)
        }
    }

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
                items,
                cfg_lines,
                types,
                uses,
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
                items,
                cfg_lines,
                reaches: Reached::of(&reach).into_iter().collect(),
                module: reach.module,
                children,
                test_only: false,
                token_lines: token_lines(text),
                test_items,
                includes,
                types,
                uses,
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
    #[allow(
        dead_code,
        reason = "coverage-scope bridge: Task 25's resolver calls it"
    )]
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
    #[allow(
        dead_code,
        reason = "coverage-scope bridge: Task 25's resolver calls it"
    )]
    pub(crate) fn macro_names(&self) -> &BTreeSet<String> {
        &self.macro_names
    }

    /// Every crate root that reaches `file`.
    #[allow(
        dead_code,
        reason = "coverage-scope bridge: Task 25's resolver calls it"
    )]
    pub(crate) fn roots_of(&self, file: &Utf8Path) -> Vec<&CrateRoot> {
        self.files
            .get(file)
            .map(|indexed| self.roots(indexed.krates()))
            .unwrap_or_default()
    }

    /// The crate roots whose code names `file` in an `include_str!`, `include_bytes!` or
    /// `include!` with a literal path, and that do not otherwise reach it.
    #[allow(
        dead_code,
        reason = "coverage-scope bridge: Task 25's resolver calls it"
    )]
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
    #[allow(
        dead_code,
        reason = "coverage-scope bridge: Task 25's resolver calls it through `Tree::roots_of` and `Tree::includers`"
    )]
    fn roots(&self, krates: impl IntoIterator<Item = usize>) -> Vec<&CrateRoot> {
        krates
            .into_iter()
            .map(|krate| &self.crates[krate])
            .collect()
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

    /// Every struct, enum, union and `type` alias, with its file, ordered by file.
    pub(crate) fn types(&self) -> impl Iterator<Item = (&Utf8Path, &TypeDef)> {
        self.files
            .iter()
            .flat_map(|(path, file)| file.types.iter().map(move |ty| (path.as_path(), ty)))
    }

    /// The struct, enum, union or `type` alias of `file` at `path`.
    pub(crate) fn type_by_path(&self, file: &Utf8Path, path: &str) -> Option<&TypeDef> {
        self.files
            .get(file)?
            .types
            .iter()
            .find(|ty| ty.path == path)
    }

    /// What the `use` items of `file` bring in.
    pub(crate) fn uses(&self, file: &Utf8Path) -> &[UseBinding] {
        self.files.get(file).map_or(&[], |file| &file.uses)
    }

    /// The module path of the top level of `file` within its crate, if a crate root
    /// reaches it.
    pub(crate) fn file_module(&self, file: &Utf8Path) -> Option<&[String]> {
        self.files.get(file)?.module.as_deref()
    }

    /// The other files of the crate that reached `file` whose top level is in its inline
    /// `module`, or in a module inside that one, through `mod` and `include!` items.
    pub(crate) fn files_under(&self, file: &Utf8Path, module: &str) -> Vec<Utf8PathBuf> {
        let Some(indexed) = self.files.get(file) else {
            return Vec::new();
        };
        let (Some(top), Some(krate)) = (&indexed.module, indexed.krate()) else {
            return Vec::new();
        };
        let prefix = top
            .iter()
            .map(String::as_str)
            .chain(module.split("::").filter(|segment| !segment.is_empty()))
            .collect::<Vec<_>>();
        self.files
            .iter()
            .filter(|(path, other)| {
                path.as_path() != file
                    && other.krate() == Some(krate)
                    && other.module.as_ref().is_some_and(|module| {
                        module.len() >= prefix.len()
                            && module.iter().zip(&prefix).all(|(a, b)| a == b)
                    })
            })
            .map(|(path, _)| path.clone())
            .collect()
    }

    /// The crate roots the tree was parsed from.
    pub(crate) fn crates(&self) -> &[CrateRoot] {
        &self.crates
    }

    /// The crate root that reached `file` first, through its `mod` and `include!` items.
    /// A file two crates reach is the first one's.
    pub(crate) fn crate_of(&self, file: &Utf8Path) -> Option<&CrateRoot> {
        self.crates.get(self.files.get(file)?.krate()?)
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

impl IndexedFile {
    /// The index in [`Tree::crates`] of the first crate root that reached it.
    fn krate(&self) -> Option<usize> {
        self.reaches.first().map(|by| by.krate)
    }

    /// The index in [`Tree::crates`] of each crate root that reached it.
    #[allow(
        dead_code,
        reason = "coverage-scope bridge: Task 25's resolver calls it through `Tree::roots_of` and `Tree::includers`"
    )]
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
    items: Vec<Item>,
    cfg_lines: Vec<RangeInclusive<usize>>,
    types: Vec<TypeDef>,
    uses: Vec<UseBinding>,
    /// How many function bodies enclose the item being visited.
    fn_depth: usize,
    /// How many `#[cfg(test)]` modules enclose the item being visited.
    test_depth: usize,
    /// The self type of each enclosing `impl`, or `None` for a trait, innermost last.
    self_types: Vec<Option<Vec<String>>>,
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
            items: Vec::new(),
            cfg_lines: Vec::new(),
            types: Vec::new(),
            uses: Vec::new(),
            fn_depth: 0,
            test_depth: 0,
            self_types: Vec::new(),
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
        let self_type = if self.fn_depth == 0 {
            self.self_types.last().cloned().flatten()
        } else {
            None
        };
        let test = self.test_depth > 0
            || self.reach.test
            || self.reach.file.components().any(|c| c.as_str() == "tests")
            || attrs.iter().any(is_test_attribute);
        let mut deserialize = FieldDeserialize(false);
        deserialize.visit_block(body);
        let (calls, methods) = calls(body.to_token_stream());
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
                paths: paths(node.to_token_stream()),
                self_type,
                calls,
                methods,
                test,
                field_deserialize: deserialize.0,
            },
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

    /// Record a struct, enum, union or `type` alias, unless it is inside a function's
    /// body.
    fn type_def(
        &mut self,
        ident: &syn::Ident,
        attrs: &[Attribute],
        node: &impl Spanned,
        holds: BTreeSet<Vec<String>>,
        variants: BTreeSet<String>,
    ) {
        if self.fn_depth > 0 {
            return;
        }
        let name = ident.to_string();
        let path = self
            .namespace
            .iter()
            .chain([&name])
            .map(String::as_str)
            .collect::<Vec<_>>()
            .join("::");
        let outer = attrs
            .iter()
            .filter(|attr| matches!(attr.style, AttrStyle::Outer));
        self.types.push(TypeDef {
            name,
            path,
            module: self.modules.join("::"),
            lines: first_line(attrs, node.span())..=node.span().end().line,
            derives: outer
                .clone()
                .flat_map(|attr| derive_names(attr.meta.to_token_stream()))
                .collect(),
            attributes: outer
                .map(|attr| {
                    attr.path()
                        .segments
                        .iter()
                        .map(|s| s.ident.to_string())
                        .collect()
                })
                .collect(),
            holds,
            variants,
        });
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
            let refers = value(&node.ty, &node.expr);
            self.named(&node.ident, &node.attrs, node, refers);
        }
        syn::visit::visit_item_const(self, node);
    }

    fn visit_item_static(&mut self, node: &'ast ItemStatic) {
        let refers = value(&node.ty, &node.expr);
        self.named(&node.ident, &node.attrs, node, refers);
        syn::visit::visit_item_static(self, node);
    }

    fn visit_item_struct(&mut self, node: &'ast ItemStruct) {
        self.named(&node.ident, &node.attrs, node, Refers::Nothing);
        let holds = field_paths(&node.fields);
        self.type_def(&node.ident, &node.attrs, node, holds, BTreeSet::new());
        syn::visit::visit_item_struct(self, node);
    }

    fn visit_item_enum(&mut self, node: &'ast ItemEnum) {
        self.named(&node.ident, &node.attrs, node, Refers::Nothing);
        let holds = node
            .variants
            .iter()
            .flat_map(|variant| field_paths(&variant.fields))
            .collect();
        let variants = node.variants.iter().map(|v| v.ident.to_string()).collect();
        self.type_def(&node.ident, &node.attrs, node, holds, variants);
        syn::visit::visit_item_enum(self, node);
    }

    fn visit_item_union(&mut self, node: &'ast ItemUnion) {
        self.named(&node.ident, &node.attrs, node, Refers::Nothing);
        let holds = node
            .fields
            .named
            .iter()
            .flat_map(|field| paths(field.ty.to_token_stream()))
            .collect();
        self.type_def(&node.ident, &node.attrs, node, holds, BTreeSet::new());
        syn::visit::visit_item_union(self, node);
    }

    fn visit_item_type(&mut self, node: &'ast ItemType) {
        let refers = Refers::Alias(idents(node.ty.to_token_stream()));
        self.named(&node.ident, &node.attrs, node, refers);
        let holds = paths(node.ty.to_token_stream());
        self.type_def(&node.ident, &node.attrs, node, holds, BTreeSet::new());
        syn::visit::visit_item_type(self, node);
    }

    fn visit_item_use(&mut self, node: &'ast ItemUse) {
        let mut renames = Vec::new();
        use_renames(&node.tree, &mut renames);
        let mut bindings = Vec::new();
        use_bindings(
            &node.tree,
            &mut Vec::new(),
            &self.modules.join("::"),
            &mut bindings,
        );
        let kind = ItemKind::Use {
            renames,
            bound: bindings.iter().filter_map(|b| b.name.clone()).collect(),
            glob: bindings.iter().any(|b| b.name.is_none()),
            exported: !matches!(node.vis, syn::Visibility::Inherited),
        };
        if self.fn_depth == 0 {
            self.uses.extend(bindings);
        }
        self.record(None, &node.attrs, node.span(), None, kind);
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
        let refers = value(&node.ty, &node.expr);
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
        let refers = node
            .default
            .as_ref()
            .map_or(Refers::Nothing, |(_, expr)| value(&node.ty, expr));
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
        self.self_types.push(type_segments(&node.self_ty));
        self.within(segment, |this| {
            this.inner_attributes(&node.attrs);
            syn::visit::visit_item_impl(this, node);
        });
        self.self_types.pop();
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
        self.self_types.push(None);
        self.within(name, |this| {
            this.inner_attributes(&node.attrs);
            syn::visit::visit_item_trait(this, node);
        });
        self.self_types.pop();
    }

    fn visit_item_mod(&mut self, node: &'ast ItemMod) {
        let name = node.ident.to_string();
        let test = node.attrs.iter().any(is_cfg_test);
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
            let kind = ItemKind::Mod {
                module: self.modules.join("::"),
            };
            self.record(None, &node.attrs, node.span(), Some(braces), kind);
            self.test_depth += usize::from(test);
            self.within(name, |this| {
                this.inner_attributes(&node.attrs);
                syn::visit::visit_item_mod(this, node);
            });
            self.test_depth -= usize::from(test);
            self.modules.pop();
            self.mod_dirs.pop();
            return;
        }
        let module = self
            .modules
            .iter()
            .chain([&name])
            .map(String::as_str)
            .collect::<Vec<_>>()
            .join("::");
        self.record(
            None,
            &node.attrs,
            node.span(),
            None,
            ItemKind::Mod { module },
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
            krate: None,
            mod_dir,
            test: test || self.test_depth > 0,
            support: self.in_support(),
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
            if definition {
                self.macro_names.insert(name.clone());
            }
            let tokens = node.mac.tokens.clone();
            let (emits, head_ident) = if definition {
                (emits(tokens), None)
            } else {
                (Emits::default(), head_ident(tokens))
            };
            let kind = ItemKind::Macro(MacroItem {
                name,
                definition,
                emits,
                head_ident,
            });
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

/// Every path `tokens` hold, in groups too, as its identifier segments: `a::b::C` is
/// `[a, b, C]`. Generics end a path, so `Vec<Point>` holds `[Vec]` and `[Point]`.
fn paths(tokens: TokenStream) -> BTreeSet<Vec<String>> {
    let mut found = BTreeSet::new();
    let mut streams = vec![tokens];
    while let Some(stream) = streams.pop() {
        let mut path: Vec<String> = Vec::new();
        let mut colons = 0;
        for tree in stream {
            match tree {
                TokenTree::Ident(ident) => {
                    if colons != 2 && !path.is_empty() {
                        found.insert(std::mem::take(&mut path));
                    }
                    path.push(ident.to_string());
                    colons = 0;
                    continue;
                }
                TokenTree::Punct(punct) if punct.as_char() == ':' && colons < 2 => {
                    colons += 1;
                    continue;
                }
                TokenTree::Group(group) => streams.push(group.stream()),
                TokenTree::Punct(_) | TokenTree::Literal(_) => {}
            }
            if !path.is_empty() {
                found.insert(std::mem::take(&mut path));
            }
            colons = 0;
        }
        if !path.is_empty() {
            found.insert(path);
        }
    }
    found
}

/// The paths `tokens` call and the method names they call, in groups too, so macro
/// bodies count. A call is a path, perhaps with a turbofish, followed by parentheses. A
/// method call is the same after a `.`, with one segment.
fn calls(tokens: TokenStream) -> (BTreeSet<Vec<String>>, BTreeSet<String>) {
    let mut calls = BTreeSet::new();
    let mut methods = BTreeSet::new();
    let mut streams = vec![tokens];
    while let Some(stream) = streams.pop() {
        let mut path: Vec<String> = Vec::new();
        let mut colons = 0;
        // The path follows a `.`, so it is a method or a field.
        let mut after_dot = false;
        let mut dot = false;
        // How deep in a turbofish's `<…>` the scan is.
        let mut generics = 0_usize;
        let mut arrow = false;
        for tree in stream {
            if generics > 0 {
                match &tree {
                    TokenTree::Punct(punct) if punct.as_char() == '<' => generics += 1,
                    TokenTree::Punct(punct) if punct.as_char() == '>' && !arrow => generics -= 1,
                    TokenTree::Group(group) => streams.push(group.stream()),
                    _ => {}
                }
                arrow = matches!(&tree, TokenTree::Punct(p) if p.as_char() == '-');
                continue;
            }
            match tree {
                TokenTree::Ident(ident) => {
                    if colons == 2 && !path.is_empty() {
                        path.push(ident.to_string());
                    } else {
                        path = vec![ident.to_string()];
                        after_dot = dot;
                    }
                    colons = 0;
                    dot = false;
                    continue;
                }
                TokenTree::Punct(punct) if punct.as_char() == ':' && colons < 2 => {
                    colons += 1;
                    continue;
                }
                TokenTree::Punct(punct)
                    if punct.as_char() == '<' && colons == 2 && !path.is_empty() =>
                {
                    generics = 1;
                    colons = 0;
                    continue;
                }
                TokenTree::Group(group) => {
                    if group.delimiter() == Delimiter::Parenthesis
                        && colons == 0
                        && !path.is_empty()
                    {
                        if !after_dot {
                            calls.insert(path.clone());
                        } else if let [method] = path.as_slice() {
                            methods.insert(method.clone());
                        }
                    }
                    streams.push(group.stream());
                    dot = false;
                }
                TokenTree::Punct(punct) => dot = punct.as_char() == '.',
                TokenTree::Literal(_) => dot = false,
            }
            path.clear();
            colons = 0;
        }
    }
    (calls, methods)
}

/// The paths the types of `fields` hold.
fn field_paths(fields: &syn::Fields) -> BTreeSet<Vec<String>> {
    fields
        .iter()
        .flat_map(|field| paths(field.ty.to_token_stream()))
        .collect()
}

/// A `const`'s or `static`'s initializer identifiers, and the paths of its type and
/// initializer.
fn value(ty: &syn::Type, expr: &syn::Expr) -> Refers {
    let mut paths = paths(ty.to_token_stream());
    paths.extend(self::paths(expr.to_token_stream()));
    Refers::Value {
        idents: idents(expr.to_token_stream()),
        paths,
    }
}

/// The last segment of each name in each `derive(…)` that an attribute's tokens hold,
/// inside `cfg_attr(…)` too.
fn derive_names(tokens: TokenStream) -> Vec<String> {
    let mut names = Vec::new();
    let mut streams = vec![tokens];
    while let Some(stream) = streams.pop() {
        let mut after_derive = false;
        for tree in stream {
            match tree {
                TokenTree::Ident(ident) if ident == "derive" => {
                    after_derive = true;
                    continue;
                }
                TokenTree::Group(group) if after_derive => {
                    let mut last = None;
                    for tree in group.stream() {
                        match tree {
                            TokenTree::Ident(ident) => last = Some(ident.to_string()),
                            TokenTree::Punct(punct) if punct.as_char() == ',' => {
                                names.extend(last.take());
                            }
                            _ => {}
                        }
                    }
                    names.extend(last);
                }
                TokenTree::Group(group) => streams.push(group.stream()),
                _ => {}
            }
            after_derive = false;
        }
    }
    names
}

/// What a `use` tree under `prefix` binds in `module`: each name with the path it
/// imports, and each glob with the path whose names it imports. `as _` binds nothing.
fn use_bindings(
    tree: &UseTree,
    prefix: &mut Vec<String>,
    module: &str,
    bindings: &mut Vec<UseBinding>,
) {
    let mut bind = |path: Vec<String>, name: Option<String>| {
        bindings.push(UseBinding {
            module: module.to_owned(),
            path,
            name,
        });
    };
    match tree {
        UseTree::Path(path) => {
            prefix.push(path.ident.to_string());
            use_bindings(&path.tree, prefix, module, bindings);
            prefix.pop();
        }
        UseTree::Name(name) if name.ident == "self" => {
            bind(prefix.clone(), prefix.last().cloned());
        }
        UseTree::Name(name) => {
            let mut path = prefix.clone();
            path.push(name.ident.to_string());
            bind(path, Some(name.ident.to_string()));
        }
        UseTree::Rename(rename) if rename.rename == "_" => {}
        UseTree::Rename(rename) => {
            let mut path = prefix.clone();
            if rename.ident != "self" {
                path.push(rename.ident.to_string());
            }
            bind(path, Some(rename.rename.to_string()));
        }
        UseTree::Glob(_) => bind(prefix.clone(), None),
        UseTree::Group(group) => {
            for tree in &group.items {
                use_bindings(tree, prefix, module, bindings);
            }
        }
    }
}

/// The segments of a type's path, generics dropped, through references and parentheses.
fn type_segments(ty: &syn::Type) -> Option<Vec<String>> {
    match ty {
        syn::Type::Path(type_path) => Some(
            type_path
                .path
                .segments
                .iter()
                .map(|s| s.ident.to_string())
                .collect(),
        ),
        syn::Type::Reference(reference) => type_segments(&reference.elem),
        syn::Type::Paren(paren) => type_segments(&paren.elem),
        syn::Type::Group(group) => type_segments(&group.elem),
        _ => None,
    }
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

/// The last path segments of the calls whose result type the place they are assigned to
/// infers, as serde's deserializers' does.
const DESERIALIZERS: &[&str] = &["from_str", "from_slice", "from_value", "from_reader"];

/// Finds `x.f = d(…)` or `x.f[…] = d(…)`, where `d` is a path ending in one of
/// [`DESERIALIZERS`] with no turbofish, perhaps followed by method calls or `?`. Nested
/// items are not visited.
struct FieldDeserialize(bool);

impl<'ast> Visit<'ast> for FieldDeserialize {
    fn visit_expr_assign(&mut self, node: &'ast syn::ExprAssign) {
        let place = match &*node.left {
            syn::Expr::Field(_) => true,
            syn::Expr::Index(index) => matches!(&*index.expr, syn::Expr::Field(_)),
            _ => false,
        };
        if place && deserializes(&node.right) {
            self.0 = true;
        }
        syn::visit::visit_expr_assign(self, node);
    }

    fn visit_item(&mut self, _node: &'ast syn::Item) {}
}

/// Whether `expr` is a call to a deserializer with no turbofish, or a method call, `?`,
/// `.await` or parentheses on one.
fn deserializes(expr: &syn::Expr) -> bool {
    match expr {
        syn::Expr::MethodCall(call) => deserializes(&call.receiver),
        syn::Expr::Try(expr) => deserializes(&expr.expr),
        syn::Expr::Await(expr) => deserializes(&expr.base),
        syn::Expr::Paren(expr) => deserializes(&expr.expr),
        syn::Expr::Call(call) => match &*call.func {
            syn::Expr::Path(path) => path.path.segments.last().is_some_and(|segment| {
                segment.arguments.is_none()
                    && DESERIALIZERS.iter().any(|name| segment.ident == name)
            }),
            _ => false,
        },
        _ => false,
    }
}

/// The derived types a `macro_rules!` body's arms emit.
fn emits(body: TokenStream) -> Emits {
    let tokens = body.into_iter().collect::<Vec<_>>();
    let mut emits = Emits::default();
    for arm in tokens.windows(4) {
        let [
            TokenTree::Group(matcher),
            TokenTree::Punct(eq),
            TokenTree::Punct(gt),
            TokenTree::Group(transcriber),
        ] = arm
        else {
            continue;
        };
        if eq.as_char() != '=' || gt.as_char() != '>' {
            continue;
        }
        let bindable = bindable_name(matcher.stream());
        let mut derive = false;
        let mut emitted = Vec::new();
        derived_items(transcriber.stream(), &mut derive, &mut emitted);
        for name in emitted {
            match name {
                Emitted::Literal(name) => {
                    emits.literal.insert(name);
                }
                Emitted::Metavariable(name) if bindable.as_ref() == Some(&name) => {
                    emits.bound = true;
                }
                Emitted::Metavariable(_) => emits.unbound = true,
            }
        }
    }
    emits
}

/// The name a transcriber gives a struct, enum or union it emits.
enum Emitted {
    Literal(String),
    Metavariable(String),
}

/// Each struct, enum or union in `stream` that follows a `#[…]` holding `derive`, in
/// token order, groups included. `derive` is pending across groups until an item takes it.
fn derived_items(stream: TokenStream, derive: &mut bool, emitted: &mut Vec<Emitted>) {
    let tokens = stream.into_iter().collect::<Vec<_>>();
    let mut i = 0;
    while i < tokens.len() {
        match &tokens[i] {
            TokenTree::Punct(punct) if punct.as_char() == '#' => {
                if let Some(TokenTree::Group(attr)) = tokens.get(i + 1)
                    && attr.delimiter() == Delimiter::Bracket
                {
                    if idents(attr.stream()).contains("derive") {
                        *derive = true;
                    }
                    i += 1;
                }
            }
            TokenTree::Ident(keyword)
                if *derive && (keyword == "struct" || keyword == "enum" || keyword == "union") =>
            {
                match (tokens.get(i + 1), tokens.get(i + 2)) {
                    (Some(TokenTree::Ident(name)), _) => {
                        emitted.push(Emitted::Literal(name.to_string()));
                    }
                    (Some(TokenTree::Punct(dollar)), Some(TokenTree::Ident(name)))
                        if dollar.as_char() == '$' =>
                    {
                        emitted.push(Emitted::Metavariable(name.to_string()));
                    }
                    _ => {}
                }
                *derive = false;
            }
            TokenTree::Group(group) => derived_items(group.stream(), derive, emitted),
            _ => {}
        }
        i += 1;
    }
}

/// The metavariable of an arm's matcher that an invocation's head identifier binds: a
/// `$name:ident` after nothing but `$(#[$m:meta])*` and an optional `$v:vis`.
fn bindable_name(matcher: TokenStream) -> Option<String> {
    let tokens = matcher.into_iter().collect::<Vec<_>>();
    let mut i = 0;
    if let [
        TokenTree::Punct(dollar),
        TokenTree::Group(group),
        TokenTree::Punct(star),
        ..,
    ] = &tokens[i..]
        && dollar.as_char() == '$'
        && star.as_char() == '*'
        && group.delimiter() == Delimiter::Parenthesis
        && is_meta_attribute(group.stream())
    {
        i += 3;
    }
    if fragment(&tokens[i..], "vis").is_some() {
        i += 4;
    }
    fragment(&tokens[i..], "ident")
}

/// Whether `stream` is `#[$m:meta]`.
fn is_meta_attribute(stream: TokenStream) -> bool {
    let tokens = stream.into_iter().collect::<Vec<_>>();
    match tokens.as_slice() {
        [TokenTree::Punct(hash), TokenTree::Group(attr)] => {
            let inner = attr.stream().into_iter().collect::<Vec<_>>();
            hash.as_char() == '#' && inner.len() == 4 && fragment(&inner, "meta").is_some()
        }
        _ => false,
    }
}

/// The name of a `$name:kind` fragment at the start of `tokens`.
fn fragment(tokens: &[TokenTree], kind: &str) -> Option<String> {
    match tokens {
        [
            TokenTree::Punct(dollar),
            TokenTree::Ident(name),
            TokenTree::Punct(colon),
            TokenTree::Ident(fragment_kind),
            ..,
        ] if dollar.as_char() == '$' && colon.as_char() == ':' && fragment_kind == kind => {
            Some(name.to_string())
        }
        _ => None,
    }
}

/// The identifier an invocation's tokens hold after their leading outer attributes, doc
/// comments included, and a visibility.
fn head_ident(body: TokenStream) -> Option<String> {
    let tokens = body.into_iter().collect::<Vec<_>>();
    let mut i = 0;
    while let [TokenTree::Punct(hash), TokenTree::Group(attr), ..] = &tokens[i..]
        && hash.as_char() == '#'
        && attr.delimiter() == Delimiter::Bracket
    {
        i += 2;
    }
    if let Some(TokenTree::Ident(word)) = tokens.get(i)
        && word == "pub"
    {
        i += 1;
        if let Some(TokenTree::Group(group)) = tokens.get(i)
            && group.delimiter() == Delimiter::Parenthesis
        {
            i += 1;
        }
    }
    match tokens.get(i) {
        Some(TokenTree::Ident(ident)) => Some(ident.to_string()),
        _ => None,
    }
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
            tree.crate_of(Utf8Path::new("src/pack.rs"))
                .map(|c| c.name.as_str()),
            Some("p")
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
