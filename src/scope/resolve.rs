//! Resolve each line a diff changes to the functions whose tests it marks.

use std::collections::BTreeSet;
use std::iter::once;
use std::mem::discriminant;

use camino::{Utf8Path, Utf8PathBuf};

use super::callers;
use super::diff::{Changes, FileChange};
use super::displace::Displacement;
use super::literals::{self, Literal};
use super::tree::{Item, ItemKind, MacroItem, Refers, Tree};
use super::typename::{self, TypeKey};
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
    /// Every mutant of a package whose map plan is `none`. A new impl or an added derive
    /// can make such a mutant compile, or reach it.
    NoneMutants { package_dir: Utf8PathBuf },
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
    /// It names a type that a change to a derived type reaches, by the type-name rule.
    Derived(String),
    /// A new impl or an added derive, as `<trait> for <type>`, can make a mutant no test
    /// reached compile, or reach it.
    NewlyViable(String),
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
        changes,
        probed,
        marks: BTreeSet::new(),
        resolved: BTreeSet::new(),
        derived: BTreeSet::new(),
        displacement: None,
        literals: None,
    };
    for change in &changes.files {
        if let Err(input) = resolver.file(change) {
            return Resolution::Unresolved(input);
        }
    }
    resolver.derived();
    let changed_functions = resolver
        .marks
        .iter()
        .filter_map(|(target, why)| match (target, why) {
            (Target::Function { file, path }, Why::Changed) => Some((file.clone(), path.clone())),
            _ => None,
        })
        .collect();
    resolver
        .marks
        .extend(callers::callers(base, &changed_functions, foreign));
    Resolution::Marked(
        resolver
            .marks
            .into_iter()
            .map(|(target, why)| Mark { target, why })
            .collect(),
    )
}

/// Whether a change touches a test function: it marks a test's own lines, the head has a
/// test the base does not, or it is unresolved and may touch any.
pub(crate) fn tests_changed(base: &Tree, head: &Tree, resolution: &Resolution) -> bool {
    let Resolution::Marked(marks) = resolution else {
        return true;
    };
    let is_test = |kind: &ItemKind| matches!(kind, ItemKind::Function { test: true, .. });
    let marks_a_test = marks.iter().any(|mark| match (&mark.target, &mark.why) {
        (Target::Function { file, path }, Why::Changed) => {
            base.item_by_path(file, path, is_test).is_some()
        }
        _ => false,
    });
    let adds_a_test = head.items().any(|(file, item)| {
        is_test(&item.kind) && base.item_by_path(file, &item.path, is_test).is_none()
    });
    marks_a_test || adds_a_test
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
    changes: &'a Changes,
    /// Read by the macro rules.
    probed: &'a Probed,
    marks: BTreeSet<(Target, Why)>,
    /// Each base item, as its file, its kind and its path, or each module, as its file
    /// and its path, whose marks are made, so a change of many lines makes them once.
    resolved: BTreeSet<(Utf8PathBuf, &'static str, String)>,
    /// T: the derived types the diff changes, at the base, which the type-name rule reads
    /// once every line is resolved.
    derived: BTreeSet<TypeKey>,
    /// The base indexed for the displacement shapes, once a new item needs it.
    displacement: Option<Displacement<'a>>,
    /// The base's string literals, once a changed file that isn't Rust needs them.
    literals: Option<Vec<Literal>>,
}

impl<'a> Resolver<'a> {
    /// Resolve the lines one file's diff changes.
    fn file(&mut self, change: &FileChange) -> Result<(), FullInput> {
        // A `.rs` file no crate root reaches is not code, so it resolves as data does.
        let reached = self
            .base
            .reaches(change.base_path.as_ref().unwrap_or(&change.path))
            || self.head.reaches(&change.path);
        if change.path.extension() != Some("rs") || !reached {
            return self.not_rust(change);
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

    /// Resolve a changed file that isn't Rust, or a `.rs` file no crate root reaches, at
    /// its path and at its base path (design, Part 4).
    ///
    /// A build input runs every mutant. Otherwise each literal that names the file marks
    /// what holds it, unless it is in a build script, which runs every mutant. A file no
    /// literal names runs every mutant inside a package, and marks nothing outside one.
    fn not_rust(&mut self, change: &FileChange) -> Result<(), FullInput> {
        let base_path = change
            .base_path
            .as_ref()
            .filter(|path| **path != change.path);
        for path in once(&change.path).chain(base_path) {
            let file = path.to_string();
            if literals::is_build_input(path) {
                return Err(FullInput::BuildInput { file });
            }
            let base = self.base;
            let naming = self
                .literals
                .get_or_insert_with(|| literals::literals(base))
                .iter()
                .filter(|literal| literal.names(path))
                .map(|literal| (literal.file.clone(), literal.line))
                .collect::<Vec<_>>();
            if naming.is_empty() {
                if base.package_of(path).is_some() || self.head.package_of(path).is_some() {
                    return Err(FullInput::UnnamedPackageFile { file });
                }
                continue;
            }
            for (literal_file, line) in naming {
                if base
                    .crate_of(&literal_file)
                    .is_some_and(|krate| krate.build_script)
                {
                    return Err(FullInput::BuildScript { file });
                }
                self.literal(&literal_file, line, &file);
            }
        }
        Ok(())
    }

    /// Mark what holds the literal at `line` of `file`, which names the changed `path`:
    /// its function, what names its const or static, or else the functions of its module.
    fn literal(&mut self, file: &Utf8Path, line: usize, path: &str) {
        let why = Why::Literal(path.to_owned());
        let base = self.base;
        let item = base.item_at(file, line);
        match item.map(|item| (item, &item.kind)) {
            Some((item, ItemKind::Function { .. })) => {
                self.marks.insert((
                    Target::Function {
                        file: file.to_owned(),
                        path: item.path.clone(),
                    },
                    why,
                ));
            }
            Some((_, ItemKind::Named { name, refers })) => {
                let names = self.names_from(name, matches!(refers, Refers::Value { .. }));
                self.mark_naming(&names, &why);
            }
            Some((
                _,
                ItemKind::Macro(MacroItem {
                    name,
                    definition: true,
                    ..
                }),
            )) => {
                self.mark_naming(&BTreeSet::from([format!("{name}!")]), &why);
            }
            _ => {
                let module = item.map_or("", |item| item.module.as_str());
                for function in base.functions_in(file, module) {
                    self.marks.insert((
                        Target::Function {
                            file: file.to_owned(),
                            path: function.path.clone(),
                        },
                        why.clone(),
                    ));
                }
            }
        }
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
        let text = tree.line(file, line).unwrap_or_default().trim_start();
        let unattributed = Err(FullInput::UnattributedDerive {
            file: file.to_string(),
            line,
        });
        let Some(item) = tree.item_at(file, line) else {
            return if text.is_empty() || is_comment(text) {
                Ok(())
            } else if text.contains("derive(") {
                unattributed
            } else {
                Err(FullInput::UnheldLine {
                    file: file.to_string(),
                    line,
                })
            };
        };
        // A derive inside an invocation's tokens is on a type no parsed item holds. One in
        // a `macro_rules!` definition is on a type rule 5 reads.
        if text.contains("derive(")
            && matches!(
                &item.kind,
                ItemKind::Verbatim
                    | ItemKind::Macro(MacroItem {
                        definition: false,
                        ..
                    })
            )
        {
            return unattributed;
        }
        match &item.kind {
            ItemKind::Named { name, .. } if self.is_type_line(side, file, line, &item.path) => {
                self.type_line(file, line, name, &item.path)
            }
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
                    Ok(())
                } else {
                    self.displace(file, item);
                    self.in_new_impl(file, line, item)
                }
            }
            ItemKind::Use { .. } => {
                self.module(file, &item.module, "use");
                self.use_item(side, file, line, item)
            }
            ItemKind::Mod { module } => {
                self.module(file, &item.module, "mod");
                self.files_under(side, file, module, "mod");
                Ok(())
            }
            ItemKind::Module(what) => {
                self.module(file, &item.module, what);
                Ok(())
            }
            ItemKind::Impl {
                self_type,
                trait_name,
            } => {
                let at_base = side == Side::Base
                    || self
                        .base
                        .item_by_path(file, &item.path, |kind| {
                            matches!(kind, ItemKind::Impl { .. })
                        })
                        .is_some();
                if at_base {
                    self.module(file, &item.module, "impl");
                    Ok(())
                } else if let Some(trait_name) = trait_name {
                    self.new_impl(file, line, trait_name, self_type)
                } else {
                    // A new inherent impl adds functions no test executed at the map.
                    Ok(())
                }
            }
            ItemKind::Macro(_) => {
                let at_base = match side {
                    Side::Base => Some(item),
                    Side::Head => self.macro_at_base(file, item),
                };
                match at_base {
                    Some(at_base) => self.macro_item(file, line, at_base),
                    // A new invocation of a macro the tree defines marks nothing, as a new
                    // item. Any other can generate any item, such as an impl.
                    None => match &item.kind {
                        ItemKind::Macro(MacroItem {
                            name,
                            definition: false,
                            ..
                        }) if !self.defines_macro(name) => Err(FullInput::ItemMacro {
                            file: file.to_string(),
                            line,
                        }),
                        _ => Ok(()),
                    },
                }
            }
            ItemKind::Verbatim => Err(FullInput::UnheldLine {
                file: file.to_string(),
                line,
            }),
        }
    }

    /// Whether `line` of `file`, read on `side`, is in the struct, enum or union at `path`.
    fn is_type_line(&self, side: Side, file: &Utf8Path, line: usize, path: &str) -> bool {
        let tree = match side {
            Side::Base => self.base,
            Side::Head => self.head,
        };
        tree.type_by_path(file, path)
            .is_some_and(|ty| ty.lines.contains(&line))
    }

    /// Resolve a changed line of the type `name` at `path` of `file`, on either side.
    ///
    /// A type with an attribute macro outside the companion table runs every mutant. A
    /// derived type joins T, and each derive the head adds selects the mutants no test
    /// reached. Any other type resolves by the named-item rule.
    fn type_line(
        &mut self,
        file: &Utf8Path,
        line: usize,
        name: &str,
        path: &str,
    ) -> Result<(), FullInput> {
        let at_base = self.base.type_by_path(file, path);
        let at_head = self.head.type_by_path(file, path);
        for ty in at_base.iter().chain(&at_head) {
            if let Some(generator) = typename::unknown_generator(ty) {
                return Err(FullInput::UnknownGenerator {
                    file: file.to_string(),
                    line,
                    item: name.to_owned(),
                    generator,
                });
            }
        }
        let derived = at_base
            .iter()
            .chain(&at_head)
            .any(|ty| typename::is_derived(ty));
        match (at_base, derived) {
            // A type the base does not have is a new item.
            (None, _) => {
                let item = self
                    .head
                    .item_by_path(file, path, |kind| matches!(kind, ItemKind::Named { .. }));
                if let Some(item) = item {
                    self.displace(file, item);
                }
                Ok(())
            }
            (Some(base), true) => {
                self.derived.insert(TypeKey::of(file, base));
                let added = at_head
                    .iter()
                    .flat_map(|head| head.derives.difference(&base.derives));
                for derive in added {
                    if let Some(package_dir) = self.base.package_of(file) {
                        self.marks.insert((
                            Target::NoneMutants {
                                package_dir: package_dir.to_owned(),
                            },
                            Why::NewlyViable(format!("{derive} for {name}")),
                        ));
                    }
                }
                Ok(())
            }
            (Some(_), false) => {
                let item = self
                    .base
                    .item_by_path(file, path, |kind| matches!(kind, ItemKind::Named { .. }));
                if let Some(item) = item {
                    self.item(file, item);
                }
                Ok(())
            }
        }
    }

    /// Add to T the derived types the `macro_rules!` definitions of `name` emit at
    /// `invocation` of `file`.
    ///
    /// # Errors
    ///
    /// [`FullInput::MacroDerivedType`] for one whose name the fork can't read there: a
    /// metavariable it can't bind, or a bindable one the invocation does not start with.
    fn emitted_at(
        &mut self,
        changed: (&Utf8Path, usize),
        file: &Utf8Path,
        name: &str,
        invocation: &Item,
    ) -> Result<(), FullInput> {
        let ItemKind::Macro(MacroItem { head_ident, .. }) = &invocation.kind else {
            unreachable!("only an invocation emits");
        };
        let unreadable = || FullInput::MacroDerivedType {
            file: changed.0.to_string(),
            line: changed.1,
            macro_name: name.to_owned(),
        };
        for emits in typename::emits_of(self.base, name) {
            if emits.unbound {
                return Err(unreadable());
            }
            let bound = match (emits.bound, head_ident) {
                (true, Some(ident)) => Some(ident),
                (true, None) => return Err(unreadable()),
                (false, _) => None,
            };
            for emitted in emits.literal.iter().chain(bound) {
                self.derived.insert(TypeKey {
                    file: file.to_owned(),
                    module: invocation.module.clone(),
                    name: emitted.clone(),
                });
            }
        }
        Ok(())
    }

    /// Mark what the type-name rule reaches from T, and the functions that name each
    /// `const` or `static` that names a T* type.
    fn derived(&mut self) {
        if self.derived.is_empty() {
            return;
        }
        let derived = typename::derived(self.base, &self.derived);
        self.marks.extend(derived.marks);
        for (value, ty) in derived.values {
            let names = self.names_from(&value, true);
            self.mark_naming(&names, &Why::Derived(ty));
        }
    }

    /// The base item of a macro item of the head: the same macro's item that holds the
    /// base line of one of its lines, or a base line that one of its inserted lines
    /// replaced.
    fn macro_at_base(&self, file: &Utf8Path, item: &Item) -> Option<&'a Item> {
        let base = self.base;
        item.lines
            .clone()
            .flat_map(|line| match self.changes.base_line(file, line) {
                Some(at_base) => vec![at_base],
                None => self.changes.replaced(file, line),
            })
            .filter_map(|line| base.item_at(file, line))
            .find(|at_base| same_macro(&at_base.kind, &item.kind))
    }

    /// Resolve a change to a macro item of the base: a `macro_rules!` definition, or an
    /// item-position invocation.
    fn macro_item(&mut self, file: &Utf8Path, line: usize, item: &Item) -> Result<(), FullInput> {
        let ItemKind::Macro(MacroItem {
            name, definition, ..
        }) = &item.kind
        else {
            unreachable!("only a macro item resolves as one");
        };
        if !self
            .resolved
            .insert((file.to_owned(), "macro", item.lines.start().to_string()))
        {
            return Ok(());
        }
        if !definition {
            self.invocation(file, line, name, item)?;
            return self.emitted_at((file, line), file, name, item);
        }
        // Its item-position invocations resolve as changed invocations. Its
        // expression-position uses are inside their callers' extents (design, Measured
        // 16), so it marks the functions that name it.
        let base = self.base;
        let invocations = base
            .items()
            .filter(|(_, invocation)| is_macro(&invocation.kind, name, false));
        for (invocation_file, invocation) in invocations {
            self.invocation(invocation_file, *invocation.lines.start(), name, invocation)?;
            self.emitted_at((file, line), invocation_file, name, invocation)?;
        }
        let called = format!("{name}!");
        self.mark_naming(&BTreeSet::from([called.clone()]), &Why::Names(called));
        Ok(())
    }

    /// Mark where the probe found the coverage of the code an item-position invocation of
    /// `name` generates: at the invocation, at the definition, or both.
    ///
    /// # Errors
    ///
    /// [`FullInput::ItemMacro`] when neither place is known: the probe found neither, or
    /// only the definition and the tree has none.
    fn invocation(
        &mut self,
        file: &Utf8Path,
        line: usize,
        name: &str,
        invocation: &Item,
    ) -> Result<(), FullInput> {
        let why = Why::Macro(name.to_owned());
        let mut marked = false;
        if self.probed.macro_at_invocation {
            self.marks.insert((lines(file, invocation), why.clone()));
            marked = true;
        }
        if self.probed.macro_at_definition {
            for (definition_file, item) in self.base.items() {
                if is_macro(&item.kind, name, true) {
                    self.marks
                        .insert((lines(definition_file, item), why.clone()));
                    marked = true;
                }
            }
        }
        if marked {
            Ok(())
        } else {
            Err(FullInput::ItemMacro {
                file: file.to_string(),
                line,
            })
        }
    }

    /// Resolve a new `impl <trait_name> for <self_type>` whose header holds `line`.
    ///
    /// For a type the base has, a new `Drop` runs every mutant. Any other trait selects
    /// the mutants of the type's package that no test reached, which it can make compile
    /// or reach.
    fn new_impl(
        &mut self,
        file: &Utf8Path,
        line: usize,
        trait_name: &str,
        self_type: &str,
    ) -> Result<(), FullInput> {
        let packages = self
            .base
            .items()
            .filter(|(_, item)| is_type_named(item, self_type))
            .filter_map(|(file, _)| self.base.package_of(file))
            .map(Utf8Path::to_owned)
            .collect::<BTreeSet<_>>();
        if packages.is_empty() {
            return Ok(());
        }
        if trait_name == "Drop" {
            return Err(FullInput::NewDropImpl {
                file: file.to_string(),
                line,
                item: self_type.to_owned(),
            });
        }
        for package_dir in packages {
            self.marks.insert((
                Target::NoneMutants { package_dir },
                Why::NewlyViable(format!("{trait_name} for {self_type}")),
            ));
        }
        Ok(())
    }

    /// Resolve `item`, new at the head, as its enclosing `impl` of a trait resolves when
    /// the base does not have that impl either. An impl written on one line has no header
    /// line of its own, so `line` is the item's.
    fn in_new_impl(&mut self, file: &Utf8Path, line: usize, item: &Item) -> Result<(), FullInput> {
        let Some((impl_path, _)) = item.path.rsplit_once("::") else {
            return Ok(());
        };
        let is_impl = |kind: &ItemKind| matches!(kind, ItemKind::Impl { .. });
        let head = self.head;
        let Some(ItemKind::Impl {
            self_type,
            trait_name: Some(trait_name),
        }) = head.item_by_path(file, impl_path, is_impl).map(|i| &i.kind)
        else {
            return Ok(());
        };
        if self.base.item_by_path(file, impl_path, is_impl).is_some() {
            return Ok(());
        }
        self.new_impl(file, line, trait_name, self_type)
    }

    /// Whether the base or the head has a `macro_rules!` definition named `name`.
    fn defines_macro(&self, name: &str) -> bool {
        self.base
            .items()
            .chain(self.head.items())
            .any(|(_, item)| is_macro(&item.kind, name, true))
    }

    /// Resolve a changed `use` of the tree on `side` beyond its own module, which
    /// [`Self::module`] marks.
    ///
    /// Each name it binds, and each name that derives from one, marks the functions that
    /// name it and the modules whose `use` items bind it. For an exported `use` that is
    /// every such place. For a private one it is the files of the modules under its own,
    /// which can import it by a path or a glob. A private glob binds names no rule lists,
    /// so it marks every function of those files.
    ///
    /// # Errors
    ///
    /// [`FullInput::GlobReexport`] for an exported glob, which any module can import.
    fn use_item(
        &mut self,
        side: Side,
        file: &Utf8Path,
        line: usize,
        item: &Item,
    ) -> Result<(), FullInput> {
        let ItemKind::Use {
            bound,
            glob,
            exported,
            ..
        } = &item.kind
        else {
            unreachable!("only a use resolves as one");
        };
        if *glob && *exported {
            return Err(FullInput::GlobReexport {
                file: file.to_string(),
                line,
            });
        }
        let class = match side {
            Side::Base => "use at base",
            Side::Head => "use at head",
        };
        if !self
            .resolved
            .insert((file.to_owned(), class, item.lines.start().to_string()))
        {
            return Ok(());
        }
        let tree = match side {
            Side::Base => self.base,
            Side::Head => self.head,
        };
        let within = (!exported).then(|| {
            tree.files_under(file, &item.module)
                .into_iter()
                .collect::<BTreeSet<_>>()
        });
        if *glob {
            self.files_under(side, file, &item.module, "use");
        }
        let base = self.base;
        for name in bound {
            let names = self.names_from(name, true);
            self.mark_naming_within(&names, &Why::Names(name.clone()), within.as_ref());
            let importing = base
                .files()
                .filter(|(other, _)| within.as_ref().is_none_or(|within| within.contains(*other)))
                .flat_map(|(other, _)| base.uses(other).iter().map(move |b| (other, b)))
                .filter(|(_, binding)| binding.name.as_ref().is_some_and(|n| names.contains(n)))
                .map(|(other, binding)| (other.to_owned(), binding.module.clone()))
                .collect::<Vec<_>>();
            for (other, module) in importing {
                self.module(&other, &module, "use");
            }
        }
        Ok(())
    }

    /// Mark every base function of the files that the tree on `side` puts under the
    /// inline `module` of `file`, for a change to a module-level item of kind `what`.
    fn files_under(&mut self, side: Side, file: &Utf8Path, module: &str, what: &str) {
        let tree = match side {
            Side::Base => self.base,
            Side::Head => self.head,
        };
        for under in tree.files_under(file, module) {
            for function in self.base.functions_in(&under, "") {
                self.marks.insert((
                    Target::Function {
                        file: under.clone(),
                        path: function.path.clone(),
                    },
                    Why::Module(what.to_owned()),
                ));
            }
        }
    }

    /// Mark what `item`, new at the head, takes over by the displacement shapes.
    fn displace(&mut self, file: &Utf8Path, item: &Item) {
        if !self
            .resolved
            .insert((file.to_owned(), "new", item.path.clone()))
        {
            return;
        }
        let base = self.base;
        let marks = self
            .displacement
            .get_or_insert_with(|| Displacement::new(base))
            .displaced(file, item);
        self.marks.extend(marks);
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
                    self.mark_naming(&names, &Why::Names(name.clone()));
                }
            }
            ItemKind::Named { name, refers } => {
                let names = self.names_from(name, matches!(refers, Refers::Value { .. }));
                self.mark_naming(&names, &Why::Names(name.clone()));
            }
            ItemKind::Use { .. }
            | ItemKind::Mod { .. }
            | ItemKind::Module(_)
            | ItemKind::Impl { .. }
            | ItemKind::Macro(_)
            | ItemKind::Verbatim => {}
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
                    ItemKind::Use { renames, .. } => {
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
                        refers: Refers::Value { idents, .. },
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

    /// Mark every base function whose tokens hold one of `names`, with `why`.
    fn mark_naming(&mut self, names: &BTreeSet<String>, why: &Why) {
        self.mark_naming_within(names, why, None);
    }

    /// As [`Self::mark_naming`], only in the files `within`, if given.
    fn mark_naming_within(
        &mut self,
        names: &BTreeSet<String>,
        why: &Why,
        within: Option<&BTreeSet<Utf8PathBuf>>,
    ) {
        for (file, item) in self.base.items() {
            if let ItemKind::Function { idents, .. } = &item.kind
                && within.is_none_or(|within| within.contains(file))
                && !idents.is_disjoint(names)
            {
                self.marks.insert((
                    Target::Function {
                        file: file.to_owned(),
                        path: item.path.clone(),
                    },
                    why.clone(),
                ));
            }
        }
    }
}

/// Whether `kind` is a macro item named `name`: a definition, or an invocation.
fn is_macro(kind: &ItemKind, name: &str, definition: bool) -> bool {
    matches!(kind, ItemKind::Macro(item) if item.name == name && item.definition == definition)
}

/// Whether two kinds are the same macro: the same name, both definitions or both
/// invocations.
fn same_macro(a: &ItemKind, b: &ItemKind) -> bool {
    matches!(b, ItemKind::Macro(b) if is_macro(a, &b.name, b.definition))
}

/// A `Lines` target over the lines of `item` of `file`.
fn lines(file: &Utf8Path, item: &Item) -> Target {
    Target::Lines {
        file: file.to_owned(),
        first: *item.lines.start(),
        last: *item.lines.end(),
    }
}

/// Whether `item` is a type named `name`: a struct, enum, union, trait, `type` alias,
/// associated type or foreign type, as a named item whose name derives through nothing
/// or through an alias.
fn is_type_named(item: &Item, name: &str) -> bool {
    matches!(
        &item.kind,
        ItemKind::Named { name: n, refers: Refers::Nothing | Refers::Alias(_) } if n == name
    )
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
            Target::NoneMutants { package_dir } if package_dir.as_str().is_empty() => {
                "none-plan mutants in .".to_owned()
            }
            Target::NoneMutants { package_dir } => format!("none-plan mutants in {package_dir}"),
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
            Why::Derived(item) => format!("derived {item}"),
            Why::NewlyViable(item) => format!("newly_viable {item}"),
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
    use crate::scope::test_util::{resolved, resolved_probed, resolved_with, set, tree, unified};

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
        assert_eq!(resolution.full(), None);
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

    const GETTERS: &str = indoc! {"
        macro_rules! getter {
            ($name:ident, $value:expr) => { pub fn $name() -> u32 { $value } };
        }
        getter!(one, 1);
        getter!(two, 2);
        std::thread_local! { static N: u32 = 1; }
        macro_rules! check {
            ($x:expr) => { assert!($x > 0) };
        }
        pub fn uses_check(n: u32) -> u32 { check!(n); n + 1 }
        pub fn plain() -> u32 { 3 }
    "};

    const AT_INVOCATION: Probed = Probed {
        macro_at_invocation: true,
        macro_at_definition: false,
    };
    const AT_DEFINITION: Probed = Probed {
        macro_at_invocation: false,
        macro_at_definition: true,
    };
    const NOWHERE: Probed = Probed {
        macro_at_definition: false,
        ..AT_DEFINITION
    };

    #[expect(
        clippy::trivially_copy_pass_by_ref,
        reason = "the plan's macro tests pass `&Probed`"
    )]
    fn getters_change(from: &str, to: &str, probed: &Probed) -> Resolution {
        let head = GETTERS.replacen(from, to, 1);
        assert_ne!(head, GETTERS, "{from:?} is in GETTERS");
        resolved_probed(&[("src/lib.rs", GETTERS)], &[("src/lib.rs", &head)], probed)
    }

    #[test]
    fn a_changed_invocation_or_macro_rules_resolves_where_the_probe_found_its_coverage() {
        let row = ("getter!(two, 2);", "getter!(two, 22);");
        let body = ("{ $value }", "{ $value + 0 }");
        let foreign = ("static N: u32 = 1;", "static N: u32 = 2;");
        assert_eq!(
            getters_change(row.0, row.1, &AT_INVOCATION).marked(),
            set(["src/lib.rs:5-5"])
        );
        assert_eq!(
            getters_change(body.0, body.1, &AT_INVOCATION).marked(),
            set(["src/lib.rs:4-4", "src/lib.rs:5-5"])
        );
        assert_eq!(
            getters_change(foreign.0, foreign.1, &AT_INVOCATION).marked(),
            set(["src/lib.rs:6-6"])
        );
        assert_eq!(
            getters_change(row.0, row.1, &AT_DEFINITION).marked(),
            set(["src/lib.rs:1-3"])
        );
        assert_eq!(
            getters_change(body.0, body.1, &AT_DEFINITION).marked(),
            set(["src/lib.rs:1-3"])
        );
        assert_eq!(
            getters_change(foreign.0, foreign.1, &AT_DEFINITION).full(),
            Some("item_macro")
        );
        for (from, to) in [row, body, foreign] {
            assert_eq!(
                getters_change(from, to, &NOWHERE).full(),
                Some("item_macro"),
                "{to}"
            );
        }
        // An expression-position use has its coverage at its call site, inside its caller
        // (design, Measured 16). Its definition marks the caller by name, wherever coverage
        // of item-position invocations lands.
        let expression = ("assert!($x > 0)", "assert!($x >= 0)");
        for probed in [&AT_INVOCATION, &AT_DEFINITION, &NOWHERE] {
            let resolution = getters_change(expression.0, expression.1, probed);
            assert_eq!(
                resolution.marked(),
                set(["src/lib.rs: uses_check"]),
                "{probed:?}"
            );
            assert_eq!(
                resolution.why("src/lib.rs: uses_check"),
                ["names check!"],
                "{probed:?}"
            );
        }
    }

    #[test]
    fn a_new_drop_impl_for_a_type_the_base_has_runs_full() {
        let base = "pub struct Guard;\npub fn make() -> Guard { Guard }\n";
        let head = format!("{base}impl Drop for Guard {{\n    fn drop(&mut self) {{}}\n}}\n");
        let resolution = resolved(&[("src/lib.rs", base)], &[("src/lib.rs", &head)]);
        assert_eq!(resolution.full(), Some("new_drop_impl"));
        let fresh = format!(
            "{base}pub struct Fresh;\nimpl Drop for Fresh {{\n    fn drop(&mut self) {{}}\n}}\n"
        );
        let resolution = resolved(&[("src/lib.rs", base)], &[("src/lib.rs", &fresh)]);
        assert_eq!(resolution.full(), None);
    }

    const SHAPES: &str = indoc! {r#"
        use std::sync::{Arc, LazyLock};
        #[derive(Debug, Clone, PartialEq)]
        pub struct Point {
            #[serde(rename = "x_pos")]
            pub x: i32,
            pub y: i32,
        }
        impl Point {
            pub fn is_origin(&self) -> bool { self.x == 0 && self.y == 0 }
        }
        pub use self::Point as Pt;
        type Shared = Arc<Option<Point>>;
        pub struct Path {
            pub points: Vec<Shared>,
        }
        pub struct Label {
            pub text: String,
        }
        pub static ORIGIN: LazyLock<Point> = LazyLock::new(|| Point { x: 0, y: 0 });
        pub fn origin() -> Point { Point { x: 0, y: 0 } }
        pub fn length(p: &Path) -> usize { p.points.len() }
        pub fn first(p: &Pt) -> i32 { p.x }
        pub fn label(l: &Label) -> usize { l.text.len() }
        pub fn shared_x() -> i32 { ORIGIN.x }
        #[cfg(test)]
        mod tests {
            #[test]
            fn origin_is_zero() { assert_eq!(super::origin(), super::Point { x: 0, y: 0 }); }
        }
    "#};

    #[test]
    fn a_change_to_a_derived_type_marks_what_names_it_or_a_type_that_holds_it_aliases_included() {
        let edits = [
            ("pub y: i32,", "pub y: i64,"),
            ("pub y: i32,\n", "pub y: i32,\n    pub z: i32,\n"),
            (
                "#[derive(Debug, Clone, PartialEq)]",
                "#[derive(Debug, Clone)]",
            ),
            ("rename = \"x_pos\"", "rename = \"x\""),
            (
                "pub struct Point {",
                "#[serde(deny_unknown_fields)]\npub struct Point {",
            ),
        ];
        for (from, to) in edits {
            let head = SHAPES.replacen(from, to, 1);
            assert_ne!(head, SHAPES, "{from:?} is in SHAPES");
            let resolution = resolved(&[("src/lib.rs", SHAPES)], &[("src/lib.rs", &head)]);
            assert_eq!(
                resolution.marked(),
                set([
                    "src/lib.rs: Point::is_origin",
                    "src/lib.rs: first",
                    "src/lib.rs: length",
                    "src/lib.rs: origin",
                    "src/lib.rs: shared_x",
                    "src/lib.rs: tests::origin_is_zero",
                    "src/lib.rs:19-19",
                ]),
                "{to:?}"
            );
            assert_eq!(
                resolution.why("src/lib.rs: length"),
                ["derived Path"],
                "{to:?}"
            );
            assert_eq!(
                resolution.why("src/lib.rs: tests::origin_is_zero"),
                ["derived Point"],
                "{to:?}"
            );
        }
    }

    #[test]
    fn a_change_to_an_entity_model_marks_what_names_its_generated_companions() {
        let base = indoc! {r#"
            pub mod entity {
                use sea_orm::entity::prelude::*;
                #[derive(Clone, Debug, PartialEq, DeriveEntityModel)]
                #[sea_orm(table_name = "probe")]
                pub struct Model {
                    #[sea_orm(primary_key)]
                    pub id: i32,
                    pub name: String,
                }
            }
            pub fn by_name() -> entity::Column { entity::Column::Name }
            pub fn fresh() -> entity::ActiveModel { Default::default() }
            pub fn unrelated() -> u32 { 1 }
        "#};
        let head = base.replace("pub name: String,", "pub name: Option<String>,");
        let resolution = resolved(&[("src/lib.rs", base)], &[("src/lib.rs", &head)]);
        assert_eq!(
            resolution.marked(),
            set(["src/lib.rs: by_name", "src/lib.rs: fresh"])
        );
        assert_eq!(resolution.why("src/lib.rs: fresh"), ["derived ActiveModel"]);
    }

    const EMITTED: &str = indoc! {"
        macro_rules! fields {
            ($($variant:ident,)*) => {
                #[derive(Debug, Clone, Copy, PartialEq)]
                pub enum Field { $($variant,)* }
            };
        }
        fields! { Alpha, Beta, }
        macro_rules! wire_enum {
            ($(#[$attr:meta])* $vis:vis $name:ident { $($variant:ident,)+ }) => {
                $(#[$attr])*
                #[derive(Debug, Clone, Copy, PartialEq)]
                $vis enum $name { $($variant,)+ }
            };
        }
        wire_enum! {
            /// The state of a door.
            pub State { Open, Shut, }
        }
        pub fn first() -> Field { Field::Alpha }
        pub fn open() -> State { State::Open }
        pub fn plain() -> u32 { 1 }
    "};

    #[test]
    fn a_change_to_a_macro_that_emits_a_derived_type_marks_what_names_the_type() {
        let cases = [
            // A row of an invocation whose emitted name is a literal in the definition.
            (
                "fields! { Alpha, Beta, }",
                "fields! { Alpha, Beta, Gamma, }",
                "src/lib.rs:1-6",
                "first",
                "derived Field",
            ),
            // The definition itself.
            (
                "pub enum Field { $($variant,)* }",
                "pub enum Field { $($variant,)* Other, }",
                "src/lib.rs:1-6",
                "first",
                "derived Field",
            ),
            // A row of an invocation that binds the emitted name.
            (
                "pub State { Open, Shut, }",
                "pub State { Open, Shut, Ajar, }",
                "src/lib.rs:8-14",
                "open",
                "derived State",
            ),
        ];
        for (from, to, definition, function, why) in cases {
            let head = EMITTED.replacen(from, to, 1);
            assert_ne!(head, EMITTED, "{from:?} is in EMITTED");
            let resolution = resolved_probed(
                &[("src/lib.rs", EMITTED)],
                &[("src/lib.rs", &head)],
                &AT_DEFINITION,
            );
            let function = format!("src/lib.rs: {function}");
            assert_eq!(
                resolution.marked(),
                set([definition, function.as_str()]),
                "{to:?}"
            );
            assert_eq!(resolution.why(&function), [why], "{to:?}");
        }
    }

    #[test]
    fn a_derived_type_the_rule_cannot_compute_runs_full() {
        let cases = [
            (
                "unknown_generator",
                "#[derive(Debug)]\n#[factory::build]\npub struct Q {\n    pub a: u8,\n}\n",
                "#[derive(Debug)]",
                "#[derive(Debug, Clone)]",
            ),
            (
                "unattributed_derive",
                "elsewhere::declare! {\n    #[derive(Debug)]\n    pub struct R;\n}\n",
                "#[derive(Debug)]",
                "#[derive(Debug, Clone)]",
            ),
            (
                "macro_derived_type",
                "macro_rules! pair {\n    ($kind:ident => $name:ident) => {\n        #[derive(Debug)]\n        pub struct $name;\n    };\n}\npair! { Left => Twin }\n",
                "Left => Twin",
                "Right => Twin",
            ),
        ];
        for (kind, base, from, to) in cases {
            let head = base.replacen(from, to, 1);
            assert_ne!(head, base, "{from:?}");
            let resolution = resolved_probed(
                &[("src/lib.rs", base)],
                &[("src/lib.rs", &head)],
                &AT_DEFINITION,
            );
            assert_eq!(resolution.full(), Some(kind), "{base}");
        }
    }

    #[test]
    fn a_derive_replaced_by_a_manual_impl_marks_what_names_the_type() {
        let base = indoc! {r#"
            #[derive(Debug)]
            pub struct P;
            pub fn show(p: &P) -> String { format!("{p:?}") }
            pub fn unrelated() -> u32 { 1 }
        "#};
        let head = base.replace(
            "#[derive(Debug)]\npub struct P;\n",
            "pub struct P;\nimpl std::fmt::Debug for P {\n    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result { f.write_str(\"P\") }\n}\n",
        );
        assert_ne!(head, base);
        let resolution = resolved(&[("src/lib.rs", base)], &[("src/lib.rs", &head)]);
        // The new impl of a trait for a type the base has also selects the mutants no test
        // reached (Task 9).
        assert_eq!(
            resolution.marked(),
            set(["src/lib.rs: show", "none-plan mutants in ."])
        );
        assert_eq!(resolution.why("src/lib.rs: show"), ["derived P"]);
    }

    #[test]
    fn a_test_that_assigns_an_unturbofished_deserialize_into_a_field_is_marked() {
        let base = indoc! {"
            #[derive(Debug, Clone, PartialEq)]
            pub struct Org {
                pub name: String,
            }
            #[cfg(test)]
            mod tests {
                fn fixture<T: Default>() -> T { T::default() }
                #[test]
                fn a_parsed_org_lands_in_place() {
                    let mut u = fixture();
                    u.orgs[0] = serde_json::from_str(\"{}\").unwrap();
                }
                #[test]
                fn unrelated() { assert_eq!(1, 1); }
            }
        "};
        let head = base.replace("pub name: String,", "pub name: Option<String>,");
        let resolution = resolved(&[("src/lib.rs", base)], &[("src/lib.rs", &head)]);
        assert_eq!(
            resolution.marked(),
            set(["src/lib.rs: tests::a_parsed_org_lands_in_place"])
        );
        assert_eq!(
            resolution.why("src/lib.rs: tests::a_parsed_org_lands_in_place"),
            ["derived Org"]
        );
    }

    #[test]
    fn a_derived_type_marks_where_a_name_resolves_to_it_and_where_a_name_is_ambiguous() {
        let shapes = indoc! {"
            #[derive(Debug, Clone)]
            pub struct Point {
                pub x: i32,
            }
            #[derive(Debug, Clone)]
            pub enum Kind {
                Open(Point),
                Shut,
            }
        "};
        let other = "pub struct Point { pub y: i32 }\npub fn own() -> Point { Point { y: 0 } }\n";
        let user = indoc! {"
            use crate::other::Point;
            use crate::shapes::Kind::*;
            pub fn theirs() -> Point { Point { y: 1 } }
            pub fn qualified() -> crate::shapes::Point { todo!() }
            pub fn elsewhere() -> crate::other::Point { todo!() }
            pub fn shut() -> bool { matches!(Shut, Shut) }
        "};
        // `Point` here is neither defined nor brought in, so it means every `Point`.
        let lib = "pub mod shapes;\npub mod other;\npub mod user;\npub fn loose() -> bool { is::<Point>() }\n";
        let base = [
            ("src/lib.rs", lib),
            ("src/shapes.rs", shapes),
            ("src/other.rs", other),
            ("src/user.rs", user),
        ];
        let changed = shapes.replace("pub x: i32,", "pub x: i64,");
        let mut head = base;
        head[1].1 = &changed;
        let resolution = resolved(&base, &head);
        assert_eq!(
            resolution.marked(),
            set([
                "src/lib.rs: loose",
                "src/user.rs: qualified",
                "src/user.rs: shut",
            ])
        );
        assert_eq!(resolution.why("src/user.rs: shut"), ["derived Kind"]);
    }

    const METER: &str = indoc! {"
        pub fn rate(n: u32) -> u32 { n * 2 }
        pub fn total(n: u32) -> u32 { rate(n) + 1 }
        pub fn via_path(n: u32) -> u32 { crate::rate(n) }
        pub fn elsewhere() -> u32 { other_crate::rate(1) }
        pub struct Meter { n: u32 }
        impl Meter {
            pub fn reading(&self) -> u32 { self.n }
            pub fn len(&self) -> usize { 1 }
        }
        pub fn show(m: &Meter) -> u32 { m.reading() }
        pub fn size(m: &Meter, v: &[u8]) -> usize { m.len() + v.len() }
    "};

    fn meter_change(from: &str, to: &str, foreign: &ForeignNames) -> Resolution {
        let head = METER.replacen(from, to, 1);
        assert_ne!(head, METER, "{from:?} is in METER");
        resolved_with(&[("src/lib.rs", METER)], &[("src/lib.rs", &head)], foreign)
    }

    #[test]
    fn a_caller_by_a_resolved_path_or_a_unique_method_name_is_marked() {
        let foreign = ForeignNames::from_names(["len"]);
        let rate = meter_change("{ n * 2 }", "{ n * 3 }", &foreign);
        assert_eq!(
            rate.marked(),
            set([
                "src/lib.rs: rate",
                "src/lib.rs: total",
                "src/lib.rs: via_path"
            ])
        );
        assert_eq!(rate.why("src/lib.rs: total"), ["calls src/lib.rs: rate"]);
        let reading = meter_change("{ self.n }", "{ self.n + 0 }", &foreign);
        assert_eq!(
            reading.marked(),
            set(["src/lib.rs: Meter::reading", "src/lib.rs: show"])
        );
    }

    #[test]
    fn a_method_name_std_or_a_dependency_also_has_marks_no_caller() {
        let len = meter_change("{ 1 }", "{ 2 }", &ForeignNames::from_names(["len"]));
        assert_eq!(len.marked(), set(["src/lib.rs: Meter::len"]));
        let unknown = meter_change("{ self.n }", "{ self.n + 0 }", &ForeignNames::unknown());
        assert_eq!(unknown.marked(), set(["src/lib.rs: Meter::reading"]));
    }

    #[test]
    fn a_caller_by_self_or_a_type_s_path_is_marked_and_an_unqualified_name_is_not() {
        let base = indoc! {"
            pub struct Gauge;
            impl Gauge {
                pub fn level() -> u32 { 1 }
                pub fn twice() -> u32 { Self::level() * 2 }
            }
            pub fn read() -> u32 { Gauge::level() }
            pub fn other() -> u32 { level() }
        "};
        let head = base.replace("{ 1 }", "{ 2 }");
        let resolution = resolved(&[("src/lib.rs", base)], &[("src/lib.rs", &head)]);
        assert_eq!(
            resolution.marked(),
            set([
                "src/lib.rs: Gauge::level",
                "src/lib.rs: Gauge::twice",
                "src/lib.rs: read"
            ])
        );
        assert_eq!(
            resolution.why("src/lib.rs: Gauge::twice"),
            ["calls src/lib.rs: Gauge::level"]
        );
    }

    #[test]
    fn a_new_override_of_a_workspace_trait_default_is_shape_one() {
        let base = indoc! {"
            pub trait Shape {
                fn sides(&self) -> u32 { 0 }
            }
            pub struct Blob;
            impl Shape for Blob {
            }
            pub fn count(s: &dyn Shape) -> u32 { s.sides() }
        "};
        let head = base.replace(
            "impl Shape for Blob {\n",
            "impl Shape for Blob {\n    fn sides(&self) -> u32 { 1 }\n",
        );
        let resolution = resolved(&[("src/lib.rs", base)], &[("src/lib.rs", &head)]);
        assert_eq!(resolution.marked(), set(["src/lib.rs: Shape::sides"]));
        assert_eq!(resolution.why("src/lib.rs: Shape::sides"), ["displaced 1"]);
    }

    #[test]
    fn a_new_inherent_method_named_like_a_trait_method_is_shape_two() {
        let base = indoc! {r#"
            pub trait Named {
                fn name(&self) -> String { "thing".to_owned() }
            }
            pub struct Cup;
            impl Named for Cup {
                fn name(&self) -> String { "cup".to_owned() }
            }
            pub struct Pot;
            impl Named for Pot {
            }
            impl Cup {
            }
            impl Pot {
            }
        "#};
        let inherent = |ty: &str| {
            base.replace(
                &format!("impl {ty} {{\n"),
                &format!(
                    "impl {ty} {{\n    pub fn name(&self) -> String {{ \"new\".to_owned() }}\n"
                ),
            )
        };
        let cup = resolved(&[("src/lib.rs", base)], &[("src/lib.rs", &inherent("Cup"))]);
        assert_eq!(cup.marked(), set(["src/lib.rs: <Cup as Named>::name"]));
        let pot = resolved(&[("src/lib.rs", base)], &[("src/lib.rs", &inherent("Pot"))]);
        assert_eq!(pot.marked(), set(["src/lib.rs: Named::name"]));
        assert_eq!(pot.why("src/lib.rs: Named::name"), ["displaced 2"]);
    }

    #[test]
    fn a_new_item_that_shadows_a_glob_import_is_shape_three() {
        let base = indoc! {"
            pub mod a {
                pub fn helper() -> u32 { 1 }
            }
            pub mod b {
                use super::a::*;
                pub fn g() -> u32 { helper() }
            }
            pub fn top() -> u32 { 2 }
            #[cfg(test)]
            mod tests {
                use super::*;
                #[test]
                fn t() { assert_eq!(top(), 2); }
            }
        "};
        let in_b = base.replace(
            "    use super::a::*;\n",
            "    use super::a::*;\n    fn helper() -> u32 { 3 }\n",
        );
        assert_eq!(
            resolved(&[("src/lib.rs", base)], &[("src/lib.rs", &in_b)]).marked(),
            set(["src/lib.rs: a::helper"])
        );
        let in_tests = base.replace(
            "    use super::*;\n",
            "    use super::*;\n    fn top() -> u32 { 4 }\n",
        );
        let resolution = resolved(&[("src/lib.rs", base)], &[("src/lib.rs", &in_tests)]);
        assert_eq!(resolution.marked(), set(["src/lib.rs: top"]));
        assert_eq!(resolution.why("src/lib.rs: top"), ["displaced 3"]);
        // A shadowed const has no coverage, so the mark is what names it in that module.
        let consts = indoc! {"
            pub mod a {
                pub const SIZE: u32 = 1;
            }
            pub mod b {
                use super::a::*;
                pub fn size() -> u32 { SIZE }
                pub fn other() -> u32 { 2 }
            }
        "};
        let shadowed = consts.replace(
            "    use super::a::*;\n",
            "    use super::a::*;\n    const SIZE: u32 = 5;\n",
        );
        assert_ne!(shadowed, consts);
        let resolution = resolved(&[("src/lib.rs", consts)], &[("src/lib.rs", &shadowed)]);
        assert_eq!(resolution.marked(), set(["src/lib.rs: b::size"]));
        assert_eq!(resolution.why("src/lib.rs: b::size"), ["displaced 3"]);
    }

    #[test]
    fn a_new_item_under_a_foreign_glob_marks_the_functions_of_its_module_that_name_it() {
        let base = indoc! {"
            pub mod b {
                use serde_json::*;
                pub fn g() -> String { to_string(&1).unwrap() }
                pub fn h() -> u32 { 3 }
            }
        "};
        let head = base.replace(
            "    use serde_json::*;\n",
            "    use serde_json::*;\n    fn to_string(_: &u32) -> Result<String> { Ok(String::new()) }\n",
        );
        let resolution = resolved(&[("src/lib.rs", base)], &[("src/lib.rs", &head)]);
        assert_eq!(resolution.marked(), set(["src/lib.rs: b::g"]));
        assert_eq!(resolution.why("src/lib.rs: b::g"), ["displaced 3"]);
    }

    #[test]
    fn a_new_item_under_a_glob_that_re_exports_a_foreign_glob_marks_as_a_foreign_glob_does() {
        let base = indoc! {"
            pub mod prelude {
                pub use serde_json::*;
            }
            pub mod b {
                use crate::prelude::*;
                pub fn g() -> String { to_string(&1).unwrap() }
                pub fn h() -> u32 { 3 }
            }
        "};
        let head = base.replace(
            "    use crate::prelude::*;\n",
            "    use crate::prelude::*;\n    fn to_string(_: &u32) -> Result<String> { Ok(String::new()) }\n",
        );
        let resolution = resolved(&[("src/lib.rs", base)], &[("src/lib.rs", &head)]);
        assert_eq!(resolution.marked(), set(["src/lib.rs: b::g"]));
        assert_eq!(resolution.why("src/lib.rs: b::g"), ["displaced 3"]);
    }

    #[test]
    fn a_new_impl_block_displaces_as_a_new_method_in_an_existing_block_does() {
        let base = indoc! {r#"
            pub trait Named {
                fn name(&self) -> String { "thing".to_owned() }
            }
            pub struct Cup;
            impl Named for Cup {
                fn name(&self) -> String { "cup".to_owned() }
            }
            pub struct Blob;
            pub fn label(n: &dyn Named) -> String { n.name() }
        "#};
        // Shape 2: an inherent impl that the base does not have.
        let inherent = format!(
            "{base}impl Cup {{\n    pub fn name(&self) -> String {{ \"new\".to_owned() }}\n}}\n"
        );
        let resolution = resolved(&[("src/lib.rs", base)], &[("src/lib.rs", &inherent)]);
        assert_eq!(
            resolution.marked(),
            set(["src/lib.rs: <Cup as Named>::name"])
        );
        assert_eq!(
            resolution.why("src/lib.rs: <Cup as Named>::name"),
            ["displaced 2"]
        );
        // Shape 1: a trait impl that the base does not have, which overrides the default.
        let overriding = format!(
            "{base}impl Named for Blob {{\n    fn name(&self) -> String {{ \"blob\".to_owned() }}\n}}\n"
        );
        let resolution = resolved(&[("src/lib.rs", base)], &[("src/lib.rs", &overriding)]);
        assert_eq!(
            resolution.marked(),
            set(["src/lib.rs: Named::name", "none-plan mutants in ."])
        );
        assert_eq!(resolution.why("src/lib.rs: Named::name"), ["displaced 1"]);
    }

    #[test]
    fn a_literal_naming_a_changed_file_or_its_directory_marks_the_function_that_holds_it() {
        let lib = indoc! {r#"
            pub fn greeting() -> &'static str {
                include_str!("../data/greeting.txt")
            }
            pub fn data_dir() -> &'static str {
                "data"
            }
            pub fn other() -> u32 { 1 }
        "#};
        let resolution = resolved(
            &[("src/lib.rs", lib), ("data/greeting.txt", "hello\n")],
            &[("src/lib.rs", lib), ("data/greeting.txt", "hi\n")],
        );
        assert_eq!(
            resolution.marked(),
            set(["src/lib.rs: data_dir", "src/lib.rs: greeting"])
        );
        assert_eq!(
            resolution.why("src/lib.rs: greeting"),
            ["literal data/greeting.txt"]
        );
    }

    #[test]
    fn a_changed_file_runs_full_when_no_literal_names_it_a_build_script_names_it_or_the_build_reads_it()
     {
        let lib = "pub fn a() -> u32 { 1 }\n";
        // Literals that normalize to the tree root, the package or the file's own directory
        // name no path.
        let roots = "pub fn a() -> u32 { 1 }\npub fn blank() -> &'static str { \"\" }\npub fn here() -> &'static str { \".\" }\npub fn up() -> &'static str { \"..\" }\n";
        let inside = resolved(
            &[("p/src/lib.rs", roots), ("p/data/unnamed.txt", "1\n")],
            &[("p/src/lib.rs", roots), ("p/data/unnamed.txt", "2\n")],
        );
        assert_eq!(inside.full(), Some("unnamed_package_file"));
        let build = "fn main() {\n    let _ = std::fs::read_to_string(\"schema/v1.txt\");\n}\n";
        let named_by_build_script = resolved(
            &[
                ("p/src/lib.rs", lib),
                ("p/build.rs", build),
                ("p/schema/v1.txt", "1\n"),
            ],
            &[
                ("p/src/lib.rs", lib),
                ("p/build.rs", build),
                ("p/schema/v1.txt", "2\n"),
            ],
        );
        assert_eq!(named_by_build_script.full(), Some("build_script"));
        // A literal that names a build input does not turn it into one mark.
        let names_the_lock =
            "pub fn lock() -> &'static str { include_str!(\"../../Cargo.lock\") }\n";
        let lock = resolved(
            &[("p/src/lib.rs", names_the_lock), ("Cargo.lock", "a\n")],
            &[("p/src/lib.rs", names_the_lock), ("Cargo.lock", "b\n")],
        );
        assert_eq!(lock.full(), Some("build_input"));
        let outside = resolved(
            &[("p/src/lib.rs", lib), ("docs/notes.md", "1\n")],
            &[("p/src/lib.rs", lib), ("docs/notes.md", "2\n")],
        );
        assert_eq!(outside.full(), None);
        assert_eq!(outside.marked(), BTreeSet::new());
        let nextest = resolved(
            &[("p/src/lib.rs", lib), (".config/nextest.toml", "a\n")],
            &[("p/src/lib.rs", lib), (".config/nextest.toml", "b\n")],
        );
        assert_eq!(nextest.full(), Some("build_input"));
        // A config of Cargo is an input, and a file of either name elsewhere is not.
        for (file, full) in [
            (".cargo/config.toml", Some("build_input")),
            ("docs/config.md", None),
            ("docs/nextest.toml", None),
        ] {
            let resolution = resolved(
                &[("p/src/lib.rs", lib), (file, "a\n")],
                &[("p/src/lib.rs", lib), (file, "b\n")],
            );
            assert_eq!(resolution.full(), full, "{file}");
        }
    }

    #[test]
    fn a_change_touches_tests_when_it_marks_a_test_s_own_lines_or_adds_a_test() {
        let base = indoc! {"
            pub fn a() -> u32 { 1 }
            #[cfg(test)]
            mod tests {
                #[test]
                fn t() { assert_eq!(super::a(), 1); }
            }
        "};
        let touches = |head: &str| {
            let (base_tree, head_tree) =
                (tree(&[("src/lib.rs", base)]), tree(&[("src/lib.rs", head)]));
            let resolution = resolved(&[("src/lib.rs", base)], &[("src/lib.rs", head)]);
            tests_changed(&base_tree, &head_tree, &resolution)
        };
        // A change that only reaches a test through what it executes leaves the tests
        // the map's run ran at once.
        assert!(!touches(&base.replace("{ 1 }", "{ 2 }")));
        assert!(touches(&base.replace("1); }", "1, \"one\"); }")));
        assert!(touches(&base.replace(
            "    fn t()",
            "    fn u() {}\n    #[test]\n    fn t()"
        )));
        assert!(touches(
            &base.replace("pub fn a()", "#[cfg(x)]\npub fn a()")
        ));
    }

    #[test]
    fn a_changed_use_marks_what_names_a_name_it_binds_wherever_the_name_reaches() {
        let foo = |n: u32| {
            format!("pub struct Foo;\nimpl Foo {{\n    pub fn get() -> u32 {{ {n} }}\n}}\n")
        };
        let (a, b) = (foo(1), foo(2));
        let user = "pub fn twice() -> u32 { crate::Foo::get() * 2 }\npub fn plain() -> u32 { 3 }\n";
        let it = "#[test]\nfn get_is_one() { assert_eq!(p::Foo::get(), 1); }\n#[test]\nfn unrelated() { assert_eq!(1, 1); }\n";
        let lib = |use_line: &str| format!("mod a;\nmod b;\npub mod user;\n{use_line}\n");
        let cases = [
            // Exported: every file that names it.
            (
                "pub use a::Foo;",
                "pub use b::Foo;",
                Some(set(["src/user.rs: twice", "tests/it.rs: get_is_one"])),
            ),
            // Private: only the modules under its own can name it.
            (
                "use a::Foo;",
                "use b::Foo;",
                Some(set(["src/user.rs: twice"])),
            ),
            // A private glob: every function of the modules under its own.
            (
                "use a::*;",
                "use b::*;",
                Some(set([
                    "src/a.rs: Foo::get",
                    "src/b.rs: Foo::get",
                    "src/user.rs: plain",
                    "src/user.rs: twice",
                ])),
            ),
            // An exported glob binds names no rule lists.
            ("pub use a::*;", "pub use b::*;", None),
        ];
        for (from, to, expected) in cases {
            let (base_lib, head_lib) = (lib(from), lib(to));
            let rest = [
                ("src/a.rs", a.as_str()),
                ("src/b.rs", b.as_str()),
                ("src/user.rs", user),
                ("tests/it.rs", it),
            ];
            let files = |lib| once(("src/lib.rs", lib)).chain(rest).collect::<Vec<_>>();
            let resolution = resolved(&files(base_lib.as_str()), &files(head_lib.as_str()));
            match expected {
                Some(marked) => assert_eq!(resolution.marked(), marked, "{to}"),
                None => assert_eq!(resolution.full(), Some("glob_reexport"), "{to}"),
            }
        }
    }

    #[test]
    fn a_changed_mod_declaration_marks_every_function_of_the_files_under_it() {
        let lib = "pub fn a() -> u32 { 1 }\nmod extra;\nmod sibling;\n";
        let extra = "pub mod deeper;\npub fn e() -> u32 { 1 }\n#[cfg(test)]\nmod tests {\n    #[test]\n    fn extra_test() { assert_eq!(super::e(), 1); }\n}\n";
        let files = |lib: &'static str| {
            [
                ("src/lib.rs", lib),
                ("src/extra.rs", extra),
                ("src/extra/deeper.rs", "pub fn n() -> u32 { 2 }\n"),
                ("src/other.rs", extra),
                ("src/other/deeper.rs", "pub fn n() -> u32 { 2 }\n"),
                ("src/sibling.rs", "pub fn s() -> u32 { 3 }\n"),
                // A file `#[path]` loads declares its modules beside it.
                ("src/deeper.rs", "pub fn d() -> u32 { 4 }\n"),
            ]
        };
        let under_extra = set([
            "src/extra.rs: e",
            "src/extra.rs: tests::extra_test",
            "src/extra/deeper.rs: n",
            "src/lib.rs: a",
        ]);
        let removed = resolved(
            &files(lib),
            &files("pub fn a() -> u32 { 1 }\nmod sibling;\n"),
        );
        assert_eq!(removed.marked(), under_extra);
        let moved = resolved(
            &files("pub fn a() -> u32 { 1 }\n#[path = \"extra.rs\"]\nmod extra;\nmod sibling;\n"),
            &files("pub fn a() -> u32 { 1 }\n#[path = \"other.rs\"]\nmod extra;\nmod sibling;\n"),
        );
        let mut under_path = under_extra;
        under_path.remove("src/extra/deeper.rs: n");
        under_path.insert("src/deeper.rs: d".to_owned());
        assert_eq!(moved.marked(), under_path);
    }

    #[test]
    fn a_new_impl_on_one_line_or_a_new_invocation_of_a_macro_the_tree_does_not_define_is_seen() {
        let base = "macro_rules! local {\n    () => {};\n}\npub struct Unit;\npub struct Guard<T>(T);\npub fn make() -> Unit { Unit }\n";
        let cases = [
            ("derive_more::impl_default!(Unit);", Some("item_macro")),
            ("thread_local! { static X: u32 = 1; }", Some("item_macro")),
            (
                "impl Default for Unit { fn default() -> Self { Unit } }",
                None,
            ),
            (
                "impl<T> Drop for Guard<T> { fn drop(&mut self) {} }",
                Some("new_drop_impl"),
            ),
            ("local!();", None),
        ];
        for (added, full) in cases {
            let head = format!("{base}{added}\n");
            let resolution = resolved(&[("src/lib.rs", base)], &[("src/lib.rs", &head)]);
            assert_eq!(resolution.full(), full, "{added}");
        }
        let one_line_default =
            format!("{base}impl Default for Unit {{ fn default() -> Self {{ Unit }} }}\n");
        let resolution = resolved(
            &[("src/lib.rs", base)],
            &[("src/lib.rs", &one_line_default)],
        );
        assert_eq!(resolution.marked(), set(["none-plan mutants in ."]));
    }
}
