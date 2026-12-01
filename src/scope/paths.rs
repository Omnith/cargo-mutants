//! Resolve a name in a file to the definitions it can mean.
//!
//! A name resolves as `rustc` finds it, as far as one file and the `use` items of the
//! tree show: a definition in the same file, then one a `use` brings in. A qualified name
//! resolves in the module its qualifier names. A name this reading can't settle is
//! ambiguous, and comes back with every definition of it. Each rule decides what an
//! ambiguous name means for it: the type-name rule takes every definition, and the caller
//! rule takes none.

use std::collections::{BTreeMap, BTreeSet};

use camino::{Utf8Path, Utf8PathBuf};

use super::tree::{Tree, UseBinding};

/// How deep a chain of `use` items is followed before a name counts as ambiguous.
const USE_DEPTH: usize = 8;

/// A definition a name can resolve to, given by the rule that resolves names.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Def {
    pub file: Utf8PathBuf,
    /// The inline module of its file it is in, such as `a::b`, or empty.
    pub module: String,
    pub name: String,
    /// For an enum, its variants, which a glob `use` of the enum brings in as names of it.
    pub variants: BTreeSet<String>,
}

/// The definitions a name resolves to, by their index in [`Scope::defs`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Resolved {
    /// The definitions the name means. Empty when it means none of them.
    Resolved(BTreeSet<usize>),
    /// The name could not be settled: every definition of it.
    Ambiguous(BTreeSet<usize>),
}

/// What the glob `use` items of a module bring in as one name.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Globbed {
    /// The definitions, by their index in [`Scope::defs`].
    pub defs: BTreeSet<usize>,
    /// A glob of a path outside the tree may bring the name in, directly or through a
    /// workspace module that globs one in turn.
    pub foreign: bool,
}

/// A module, as its package directory and its path within its crate.
type Module = (Utf8PathBuf, Vec<String>);

/// What a qualifier names.
enum Qualifier {
    Module(Module),
    /// A type, so the name after it is an associated item or a variant.
    Type,
    Unknown,
}

/// The definitions of a tree, indexed for name resolution.
pub(crate) struct Scope<'t> {
    tree: &'t Tree,
    defs: Vec<Def>,
    by_name: BTreeMap<String, BTreeSet<usize>>,
    /// The module of each definition, if a crate root reaches its file.
    def_modules: Vec<Option<Module>>,
    modules: BTreeSet<Module>,
    /// The `use` bindings of each module, with their files.
    bindings: BTreeMap<Module, Vec<(&'t Utf8Path, &'t UseBinding)>>,
    /// Every name a path can resolve through: definitions, variants and `use` bindings.
    known: BTreeSet<String>,
}

impl<'t> Scope<'t> {
    /// Index `defs` over `tree`, whose `use` items and modules resolve names to them.
    pub(crate) fn new(tree: &'t Tree, defs: Vec<Def>) -> Scope<'t> {
        let mut by_name: BTreeMap<String, BTreeSet<usize>> = BTreeMap::new();
        let mut known = BTreeSet::new();
        for (id, def) in defs.iter().enumerate() {
            by_name.entry(def.name.clone()).or_default().insert(id);
            known.insert(def.name.clone());
            known.extend(def.variants.iter().cloned());
        }
        let def_modules = defs
            .iter()
            .map(|def| module_of(tree, &def.file, &def.module))
            .collect();
        let mut modules = BTreeSet::new();
        for (file, item) in tree.items() {
            modules.extend(module_of(tree, file, &item.module));
        }
        let mut bindings: BTreeMap<Module, Vec<_>> = BTreeMap::new();
        for (file, _) in tree.files() {
            modules.extend(module_of(tree, file, ""));
            for binding in tree.uses(file) {
                known.extend(binding.name.clone());
                if let Some(module) = module_of(tree, file, &binding.module) {
                    bindings.entry(module).or_default().push((file, binding));
                }
            }
        }
        Scope {
            tree,
            defs,
            by_name,
            def_modules,
            modules,
            bindings,
            known,
        }
    }

    /// The definitions, as given.
    pub(crate) fn defs(&self) -> &[Def] {
        &self.defs
    }

    /// What `path`, written in `module` of `file`, names: its last segment, qualified by
    /// the segments before it.
    pub(crate) fn resolve(&self, file: &Utf8Path, module: &str, path: &[String]) -> Resolved {
        self.resolve_at(file, module, path, 0)
    }

    /// Every definition that a prefix of `path` can name, ambiguous ones included, so
    /// `a::Point::new` reaches `Point`.
    pub(crate) fn every(&self, file: &Utf8Path, module: &str, path: &[String]) -> BTreeSet<usize> {
        let mut found = BTreeSet::new();
        for end in 1..=path.len() {
            if self.known.contains(&path[end - 1]) {
                match self.resolve(file, module, &path[..end]) {
                    Resolved::Resolved(ids) | Resolved::Ambiguous(ids) => found.extend(ids),
                }
            }
        }
        found
    }

    /// What the glob `use` items of `module` in `file` bring in as `name`: the
    /// definitions a glob of the tree's names, and whether a glob of a path the tree does
    /// not hold, whose names `syn` can't list, may bring it in too.
    pub(crate) fn through_globs(&self, file: &Utf8Path, module: &str, name: &str) -> Globbed {
        let mut globbed = Globbed::default();
        let globs = self
            .tree
            .uses(file)
            .iter()
            .filter(|binding| binding.module == module && binding.name.is_none());
        for binding in globs {
            match self.qualifier(file, &binding.module, &binding.path) {
                Qualifier::Unknown => globbed.foreign = true,
                Qualifier::Module(target) => {
                    globbed
                        .defs
                        .extend(self.through_binding(file, binding, name, 0));
                    if self.re_exports_foreign(&target, &mut BTreeSet::new()) {
                        globbed.foreign = true;
                    }
                }
                Qualifier::Type => {
                    globbed
                        .defs
                        .extend(self.through_binding(file, binding, name, 0));
                }
            }
        }
        globbed
    }

    /// Whether a glob of `target` brings in names `syn` can't list: `target`, or a module
    /// it globs in turn, globs a path the tree does not hold, such as
    /// `pub use serde_json::*`. A chain deeper than [`USE_DEPTH`] counts as one.
    fn re_exports_foreign(&self, target: &Module, seen: &mut BTreeSet<Module>) -> bool {
        if seen.len() > USE_DEPTH {
            return true;
        }
        if !seen.insert(target.clone()) {
            return false;
        }
        let globs = self
            .bindings
            .get(target)
            .into_iter()
            .flatten()
            .filter(|(_, binding)| binding.name.is_none());
        for (file, binding) in globs {
            match self.qualifier(file, &binding.module, &binding.path) {
                Qualifier::Unknown => return true,
                Qualifier::Module(next) => {
                    if self.re_exports_foreign(&next, seen) {
                        return true;
                    }
                }
                Qualifier::Type => {}
            }
        }
        false
    }

    fn resolve_at(&self, file: &Utf8Path, module: &str, path: &[String], depth: usize) -> Resolved {
        let Some((name, qualifier)) = path.split_last() else {
            return Resolved::Resolved(BTreeSet::new());
        };
        let every = self.by_name.get(name).cloned().unwrap_or_default();
        if depth > USE_DEPTH {
            return Resolved::Ambiguous(every);
        }
        if !qualifier.is_empty() {
            return match self.qualifier(file, module, qualifier) {
                Qualifier::Module(target) => {
                    let found = self.in_module(&target, name, depth);
                    if found.is_empty() {
                        Resolved::Ambiguous(every)
                    } else {
                        Resolved::Resolved(found)
                    }
                }
                Qualifier::Type => Resolved::Resolved(BTreeSet::new()),
                Qualifier::Unknown => Resolved::Ambiguous(every),
            };
        }
        // A definition in the same file, in the same module first.
        let in_file = every
            .iter()
            .copied()
            .filter(|&id| self.defs[id].file == file)
            .collect::<BTreeSet<_>>();
        let in_module = in_file
            .iter()
            .copied()
            .filter(|&id| self.defs[id].module == module)
            .collect::<BTreeSet<_>>();
        if !in_module.is_empty() {
            return Resolved::Resolved(in_module);
        }
        if !in_file.is_empty() {
            return Resolved::Resolved(in_file);
        }
        // Then one a `use` of the same module brings in.
        let mut found = BTreeSet::new();
        for binding in self.tree.uses(file).iter().filter(|u| u.module == module) {
            found.extend(self.through_binding(file, binding, name, depth));
        }
        if found.is_empty() {
            Resolved::Ambiguous(every)
        } else {
            Resolved::Resolved(found)
        }
    }

    /// What `name` means through one `use` binding of `file`: a binding of that name, a
    /// glob of a module that defines it, or a glob of an enum's variants. Empty when the
    /// binding does not settle it.
    fn through_binding(
        &self,
        file: &Utf8Path,
        binding: &UseBinding,
        name: &str,
        depth: usize,
    ) -> BTreeSet<usize> {
        let resolved =
            |path: &[String]| match self.resolve_at(file, &binding.module, path, depth + 1) {
                Resolved::Resolved(ids) => ids,
                Resolved::Ambiguous(_) => BTreeSet::new(),
            };
        match &binding.name {
            Some(bound) if bound == name => resolved(&binding.path),
            Some(_) => BTreeSet::new(),
            None => match self.qualifier(file, &binding.module, &binding.path) {
                Qualifier::Module(target) => self.in_module(&target, name, depth),
                Qualifier::Type => resolved(&binding.path)
                    .into_iter()
                    .filter(|&id| self.defs[id].variants.contains(name))
                    .collect(),
                Qualifier::Unknown => BTreeSet::new(),
            },
        }
    }

    /// The definitions of `name` in `target`, or those a `use` there brings in, as a
    /// re-export does.
    fn in_module(&self, target: &Module, name: &str, depth: usize) -> BTreeSet<usize> {
        let defined = self
            .by_name
            .get(name)
            .into_iter()
            .flatten()
            .copied()
            .filter(|&id| self.def_modules[id].as_ref() == Some(target))
            .collect::<BTreeSet<_>>();
        if !defined.is_empty() {
            return defined;
        }
        self.bindings
            .get(target)
            .into_iter()
            .flatten()
            .flat_map(|(file, binding)| self.through_binding(file, binding, name, depth + 1))
            .collect()
    }

    /// What the qualifier `segments`, written in `module` of `file`, names.
    fn qualifier(&self, file: &Utf8Path, module: &str, segments: &[String]) -> Qualifier {
        let Some((mut package, mut path)) = module_of(self.tree, file, module) else {
            return Qualifier::Unknown;
        };
        for (index, segment) in segments.iter().enumerate() {
            match segment.as_str() {
                "crate" if index == 0 => path.clear(),
                "self" => {}
                "super" => {
                    if path.pop().is_none() {
                        return Qualifier::Unknown;
                    }
                }
                "Self" => return Qualifier::Type,
                _ => {
                    let mut child = path.clone();
                    child.push(segment.clone());
                    if self.modules.contains(&(package.clone(), child.clone())) {
                        path = child;
                    } else if index == 0
                        && let Some(krate) = self.tree.crates().iter().find(|c| c.name == *segment)
                    {
                        package.clone_from(&krate.package_dir);
                        path.clear();
                    } else if self.by_name.contains_key(segment) {
                        return Qualifier::Type;
                    } else {
                        return Qualifier::Unknown;
                    }
                }
            }
        }
        Qualifier::Module((package, path))
    }
}

/// The module that `module` of `file` is, if a crate root reaches the file.
fn module_of(tree: &Tree, file: &Utf8Path, module: &str) -> Option<Module> {
    let mut path = tree.file_module(file)?.to_vec();
    path.extend(
        module
            .split("::")
            .filter(|segment| !segment.is_empty())
            .map(str::to_owned),
    );
    Some((tree.package_of(file)?.to_owned(), path))
}
