//! The displacement shapes: what a new item takes over with no call site changing.

use std::collections::BTreeSet;

use camino::{Utf8Path, Utf8PathBuf};

use super::paths::{Def, Scope};
use super::resolve::{Target, Why};
use super::tree::{Item, ItemKind, Tree};

/// The base's module-level items, indexed for the glob shape.
pub(crate) struct Displacement<'t> {
    base: &'t Tree,
    scope: Scope<'t>,
    /// For each definition of `scope`, its function's path when it is a free function.
    functions: Vec<Option<String>>,
}

impl<'t> Displacement<'t> {
    /// Index the module-level functions and named items of `base`.
    pub(crate) fn new(base: &'t Tree) -> Displacement<'t> {
        let mut defs = Vec::new();
        let mut functions = Vec::new();
        for (file, item) in base.items() {
            let (name, function) = match &item.kind {
                ItemKind::Function { name, .. } if item.is_free_function() => {
                    (name, Some(item.path.clone()))
                }
                ItemKind::Named { name, .. } if item.is_module_level(name) => (name, None),
                _ => continue,
            };
            let variants = base
                .type_by_path(file, &item.path)
                .map(|ty| ty.variants.clone())
                .unwrap_or_default();
            defs.push(Def {
                file: file.to_owned(),
                module: item.module.clone(),
                name: name.clone(),
                variants,
            });
            functions.push(function);
        }
        Displacement {
            base,
            scope: Scope::new(base, defs),
            functions,
        }
    }

    /// Mark what a new item takes over with no call site changing
    /// (`docs/work/coverage-scope/design.md`, Part 2):
    ///
    /// 1. A new fn in `impl Trait for T`, where the workspace's `Trait` has a default of that
    ///    name: the default.
    /// 2. A new inherent fn on `T` named like a method of a workspace trait `T` implements:
    ///    that method's impl for `T`, or the trait's default.
    /// 3. A new item that a glob import would otherwise bring in: the shadowed item. Under a
    ///    glob from outside the workspace, whose names `syn` cannot list, or one of a
    ///    workspace module that re-exports such a glob, or for a shadowed item that is not a
    ///    function, the functions of the module that name the new item's identifier.
    ///
    /// A derive replaced by a manual impl is the type-name rule's (`typename.rs`).
    ///
    /// Each marks the tests that executed the target at the map's commit.
    pub(crate) fn displaced(&self, file: &Utf8Path, item: &Item) -> Vec<(Target, Why)> {
        let mut marks = Vec::new();
        match (&item.kind, item.impl_of()) {
            (ItemKind::Function { name, .. }, Some((_, Some(trait_name)))) => {
                for (file, path) in self.defaults(trait_name, name) {
                    marks.push((function(file, path), Why::Displaced(1)));
                }
            }
            (ItemKind::Function { name, .. }, Some((self_type, None))) => {
                for (file, path) in self.taken_by_inherent(self_type, name) {
                    marks.push((function(file, path), Why::Displaced(2)));
                }
            }
            (ItemKind::Function { name, .. }, None) if item.is_free_function() => {
                marks.extend(self.shadowed(file, item, name));
            }
            (ItemKind::Named { name, .. }, _) if item.is_module_level(name) => {
                marks.extend(self.shadowed(file, item, name));
            }
            _ => {}
        }
        marks
    }

    /// The defaults that a workspace trait named `trait_name` gives a method `name`.
    fn defaults(&self, trait_name: &str, name: &str) -> Vec<(&'t Utf8Path, &'t str)> {
        self.base
            .items()
            .filter(|(file, item)| {
                matches!(&item.kind, ItemKind::Function { name: n, self_type: None, .. } if n == name)
                    && item.path.rsplit_once("::").is_some_and(|(parent, _)| {
                        parent.rsplit("::").next() == Some(trait_name)
                            && self.is_trait(file, parent)
                    })
            })
            .map(|(file, item)| (file, item.path.as_str()))
            .collect()
    }

    /// What a new inherent `name` on `self_type` takes over: for each workspace trait the
    /// type implements, its impl of `name`, or else the trait's default of it.
    fn taken_by_inherent(&self, self_type: &str, name: &str) -> Vec<(&'t Utf8Path, &'t str)> {
        let traits = self
            .base
            .items()
            .filter_map(|(_, item)| match &item.kind {
                ItemKind::Impl {
                    self_type: ty,
                    trait_name: Some(trait_name),
                } if ty == self_type => Some(trait_name.as_str()),
                _ => None,
            })
            .collect::<BTreeSet<_>>();
        let mut taken = Vec::new();
        for trait_name in traits {
            let implemented = self
                .base
                .items()
                .filter(|(_, item)| {
                    matches!(&item.kind, ItemKind::Function { name: n, .. } if n == name)
                        && item.impl_of() == Some((self_type, Some(trait_name)))
                })
                .map(|(file, item)| (file, item.path.as_str()))
                .collect::<Vec<_>>();
            if implemented.is_empty() {
                taken.extend(self.defaults(trait_name, name));
            } else {
                taken.extend(implemented);
            }
        }
        taken
    }

    /// What a new module-level item named `name` shadows among the names a glob `use`
    /// of its module brings in.
    fn shadowed(&self, file: &Utf8Path, item: &Item, name: &str) -> Vec<(Target, Why)> {
        let globbed = self.scope.through_globs(file, &item.module, name);
        let mut marks = Vec::new();
        let mut by_name = globbed.foreign;
        for id in globbed.defs {
            match &self.functions[id] {
                Some(path) => marks.push((
                    function(&self.scope.defs()[id].file, path),
                    Why::Displaced(3),
                )),
                None => by_name = true,
            }
        }
        if by_name {
            for (in_file, function_item) in self.base.items() {
                if in_file == file
                    && in_module(function_item, &item.module)
                    && matches!(&function_item.kind, ItemKind::Function { idents, .. } if idents.contains(name))
                {
                    marks.push((function(in_file, &function_item.path), Why::Displaced(3)));
                }
            }
        }
        marks
    }

    /// Whether the item of `file` at `path` is a trait: a named item that is no type.
    fn is_trait(&self, file: &Utf8Path, path: &str) -> bool {
        self.base
            .item_by_path(file, path, |kind| matches!(kind, ItemKind::Named { .. }))
            .is_some()
            && self.base.type_by_path(file, path).is_none()
    }
}

/// A function target.
fn function(file: &Utf8Path, path: &str) -> Target {
    Target::Function {
        file: Utf8PathBuf::from(file),
        path: path.to_owned(),
    }
}

/// Whether `item` is in the inline `module` of its file or a module inside it.
fn in_module(item: &Item, module: &str) -> bool {
    module.is_empty()
        || item
            .path
            .strip_prefix(module)
            .is_some_and(|rest| rest.starts_with("::"))
}
