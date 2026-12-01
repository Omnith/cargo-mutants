//! The type-name rule: what a change to a derived type reaches.

use std::collections::{BTreeMap, BTreeSet};

use camino::{Utf8Path, Utf8PathBuf};

use super::paths::{Def, Scope};
use super::resolve::{Target, Why};
use super::tree::{Emits, ItemKind, MacroItem, Refers, Tree, TypeDef};

/// Types that a derive or an attribute macro defines beside the item it is on, in the
/// item's module. A derive is keyed by its path's last segment, and an attribute macro by
/// its last two.
///
/// A derive that is not here is taken to generate impls only (design, Open question 5).
/// Each entry names a public crate's macro, never a consumer's.
pub(crate) const COMPANIONS: &[(&str, &[&str])] = &[
    ("DeriveEntityModel", SEA_ORM_ENTITY),
    ("sea_orm::model", SEA_ORM_ENTITY),
];

/// What `sea-orm`'s entity macros define in an entity's module, read from
/// `sea-orm-macros` 2.0.4's source (design, Part 2, rule 4).
///
/// `DeriveEntityModel` defines `Entity`, `Column`, `PrimaryKey` and `ActiveModel`.
/// `#[sea_orm::model]` keeps `Model` and adds `ModelEx`, then derives `DeriveModelEx` and
/// `DeriveActiveModelEx` on it. Those define `Relation`, `RelatedEntity`, `TypedColumn`, the
/// const `COLUMN`, `EntityLoader`, `EntityReverse`, `EntityLoaderWith`, `EntityLoaderNest`,
/// the trait `EntityLoaderWithParam` and `ActiveModelEx`. A function that names any of them
/// reaches code generated from the model's fields.
const SEA_ORM_ENTITY: &[&str] = &[
    "Entity",
    "Column",
    "PrimaryKey",
    "Relation",
    "RelatedEntity",
    "ActiveModel",
    "ActiveModelEx",
    "Model",
    "ModelEx",
    "TypedColumn",
    "COLUMN",
    "EntityLoader",
    "EntityReverse",
    "EntityLoaderWith",
    "EntityLoaderNest",
    "EntityLoaderWithParam",
];

/// The compiler's built-in attributes, from the Rust reference's "Built-in attributes
/// index" (`https://doc.rust-lang.org/reference/attributes.html`), and `unsafe`, which
/// wraps one. Any other attribute is a macro or a derive's helper.
const BUILT_IN: &[&str] = &[
    "cfg",
    "cfg_attr",
    "test",
    "ignore",
    "should_panic",
    "derive",
    "automatically_derived",
    "macro_export",
    "macro_use",
    "proc_macro",
    "proc_macro_derive",
    "proc_macro_attribute",
    "allow",
    "expect",
    "warn",
    "deny",
    "forbid",
    "deprecated",
    "must_use",
    "link",
    "link_name",
    "link_ordinal",
    "no_link",
    "repr",
    "crate_type",
    "no_main",
    "export_name",
    "link_section",
    "no_mangle",
    "used",
    "crate_name",
    "inline",
    "cold",
    "naked",
    "no_builtins",
    "target_feature",
    "track_caller",
    "instruction_set",
    "doc",
    "no_std",
    "no_implicit_prelude",
    "path",
    "recursion_limit",
    "type_length_limit",
    "panic_handler",
    "global_allocator",
    "windows_subsystem",
    "feature",
    "non_exhaustive",
    "debugger_visualizer",
    "collapse_debuginfo",
    "unsafe",
];

/// The tools whose attributes `rustc` accepts, from the same page's "Tool attributes".
/// `diagnostic::on_unimplemented` and `diagnostic::do_not_recommend` are under one.
const TOOLS: &[&str] = &["clippy", "rustfmt", "diagnostic", "miri", "rust_analyzer"];

/// A derived type, as the file, the inline module and the name it is defined under.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct TypeKey {
    pub file: Utf8PathBuf,
    pub module: String,
    pub name: String,
}

impl TypeKey {
    /// The key of `ty`, defined in `file`.
    pub(crate) fn of(file: &Utf8Path, ty: &TypeDef) -> TypeKey {
        TypeKey {
            file: file.to_owned(),
            module: ty.module.clone(),
            name: ty.name.clone(),
        }
    }
}

/// What the type-name rule marks.
#[derive(Debug, Default)]
pub(crate) struct Derived {
    /// Functions and `const` or `static` items, each with why.
    pub marks: Vec<(Target, Why)>,
    /// Each `const` or `static` that names a `T*` type, with that type's name. The
    /// functions that name it are marked through the names that derive from it.
    pub values: Vec<(String, String)>,
}

/// The names in [`COMPANIONS`] of the macros on `ty`: its derives, and its attribute
/// macros by their last two segments.
fn generators(ty: &TypeDef) -> impl Iterator<Item = &'static [&'static str]> + '_ {
    let derives = ty.derives.iter().cloned();
    let attributes = ty
        .attributes
        .iter()
        .filter(|path| path.len() > 1)
        .map(|path| path[path.len() - 2..].join("::"));
    derives.chain(attributes).filter_map(|key| {
        COMPANIONS
            .iter()
            .find(|(name, _)| *name == key)
            .map(|(_, companions)| *companions)
    })
}

/// Whether the type-name rule resolves a change to `ty`: it has a derive, or an attribute
/// macro in [`COMPANIONS`].
pub(crate) fn is_derived(ty: &TypeDef) -> bool {
    !ty.derives.is_empty() || generators(ty).next().is_some()
}

/// The first attribute macro on `ty` outside [`COMPANIONS`], which can generate types the
/// rule can't see. An attribute macro is a non-built-in outer attribute whose path has
/// more than one segment, or any non-built-in outer attribute on a type the rule does not
/// treat as derived.
pub(crate) fn unknown_generator(ty: &TypeDef) -> Option<String> {
    let derived = is_derived(ty);
    ty.attributes
        .iter()
        .filter(|path| match path.as_slice() {
            [name] => !BUILT_IN.contains(&name.as_str()) && !derived,
            [tool, ..] => {
                !TOOLS.contains(&tool.as_str())
                    && !COMPANIONS
                        .iter()
                        .any(|(key, _)| *key == path[path.len() - 2..].join("::"))
            }
            [] => false,
        })
        .map(|path| path.join("::"))
        .next()
}

/// Mark what a change to a derived type can reach (design, Part 2, the type-name rule).
///
/// A derived impl has no `syn` item and no coverage (design, Measured 15). So a change to a
/// derived type marks every function whose tokens name a type of `T*`: the changed types,
/// the companions their macros generate, and every type whose fields or variants hold a
/// `T*` type, with `type` aliases expanded. The tokens include the raw tokens of macro
/// invocations, where 90 of the 7,629 functions in Measured 17 named the type and nowhere
/// else.
pub(crate) fn derived(tree: &Tree, changed: &BTreeSet<TypeKey>) -> Derived {
    let Definitions {
        defs,
        holds,
        family,
    } = definitions(tree);
    let scope = Scope::new(tree, defs);
    let id_of = |key: &TypeKey| {
        scope.defs().iter().position(|def| {
            def.file == key.file && def.module == key.module && def.name == key.name
        })
    };
    // T, with the companions of each type in it.
    let mut reached = BTreeSet::new();
    for id in changed.iter().filter_map(id_of) {
        reached.extend(family[id].iter().copied());
    }
    // Each type or alias, with the definitions its fields, variants or right side name.
    let refers = holds
        .iter()
        .enumerate()
        .map(|(id, holds)| {
            let def = &scope.defs()[id];
            holds
                .iter()
                .flat_map(|path| scope.every(&def.file, &def.module, path))
                .collect::<BTreeSet<_>>()
        })
        .collect::<Vec<_>>();
    // T*: every type that holds a T* type, to a fixed point.
    loop {
        let joined = (0..refers.len())
            .filter(|id| !reached.contains(id) && !refers[*id].is_disjoint(&reached))
            .collect::<Vec<_>>();
        if joined.is_empty() {
            break;
        }
        for id in joined {
            reached.extend(family[id].iter().copied());
        }
    }
    let mut out = Derived::default();
    // The T* types each file names, which the inference rule reads.
    let mut named_in: BTreeMap<&Utf8Path, BTreeSet<usize>> = BTreeMap::new();
    for &id in &reached {
        let def = &scope.defs()[id];
        named_in.entry(&def.file).or_default().insert(id);
    }
    for (id, refers) in refers.iter().enumerate() {
        let def = &scope.defs()[id];
        named_in
            .entry(&def.file)
            .or_default()
            .extend(refers.intersection(&reached));
    }
    let mut inferring = Vec::new();
    for (file, item) in tree.items() {
        match &item.kind {
            ItemKind::Function {
                paths,
                self_type,
                test,
                field_deserialize,
                ..
            } => {
                let named = paths
                    .iter()
                    .chain(self_type)
                    .flat_map(|path| scope.every(file, &item.module, path))
                    .filter(|id| reached.contains(id))
                    .collect::<BTreeSet<_>>();
                for &id in &named {
                    let target = Target::Function {
                        file: file.to_owned(),
                        path: item.path.clone(),
                    };
                    out.marks
                        .push((target, Why::Derived(scope.defs()[id].name.clone())));
                }
                named_in.entry(file).or_default().extend(named);
                if *test && *field_deserialize {
                    inferring.push((file, item));
                }
            }
            ItemKind::Named {
                name,
                refers: Refers::Value { paths, .. },
            } => {
                let named = paths
                    .iter()
                    .flat_map(|path| scope.every(file, &item.module, path))
                    .filter(|id| reached.contains(id))
                    .collect::<BTreeSet<_>>();
                for &id in &named {
                    let ty = scope.defs()[id].name.clone();
                    let target = Target::Lines {
                        file: file.to_owned(),
                        first: *item.lines.start(),
                        last: *item.lines.end(),
                    };
                    out.marks.push((target, Why::Derived(ty.clone())));
                    out.values.push((name.clone(), ty));
                }
                named_in.entry(file).or_default().extend(named);
            }
            _ => {}
        }
    }
    // A test that assigns an unturbofished deserialize into a field infers its type from
    // the field (design, Measured 18). It is marked for each T* type its file names.
    for (file, item) in inferring {
        for &id in named_in.get(file).into_iter().flatten() {
            let target = Target::Function {
                file: file.to_owned(),
                path: item.path.clone(),
            };
            out.marks
                .push((target, Why::Derived(scope.defs()[id].name.clone())));
        }
    }
    out
}

/// The definitions the type-name rule resolves names to.
struct Definitions {
    defs: Vec<Def>,
    /// The paths each definition's fields, variants or right side hold.
    holds: Vec<BTreeSet<Vec<String>>>,
    /// Each definition with the companions its macros generate.
    family: Vec<BTreeSet<usize>>,
}

/// Every struct, enum, union and `type` alias of `tree`, the companions of each, and each
/// derived type a `macro_rules!` emits at an invocation.
fn definitions(tree: &Tree) -> Definitions {
    let mut out = Definitions {
        defs: Vec::new(),
        holds: Vec::new(),
        family: Vec::new(),
    };
    let mut ids: BTreeMap<(Utf8PathBuf, String, String), usize> = BTreeMap::new();
    let mut define = |out: &mut Definitions, file: &Utf8Path, module: &str, name: &str| {
        *ids.entry((file.to_owned(), module.to_owned(), name.to_owned()))
            .or_insert_with(|| {
                out.defs.push(Def {
                    file: file.to_owned(),
                    module: module.to_owned(),
                    name: name.to_owned(),
                    variants: BTreeSet::new(),
                });
                out.holds.push(BTreeSet::new());
                out.family.push(BTreeSet::from([out.defs.len() - 1]));
                out.defs.len() - 1
            })
    };
    for (file, ty) in tree.types() {
        let id = define(&mut out, file, &ty.module, &ty.name);
        out.defs[id].variants.clone_from(&ty.variants);
        out.holds[id].clone_from(&ty.holds);
        for companions in generators(ty) {
            for companion in companions {
                let companion = define(&mut out, file, &ty.module, companion);
                out.family[id].insert(companion);
            }
        }
    }
    for key in emitted(tree) {
        define(&mut out, &key.file, &key.module, &key.name);
    }
    out
}

/// Each derived type a `macro_rules!` of `tree` emits at an item-position invocation
/// whose name it can read.
fn emitted(tree: &Tree) -> Vec<TypeKey> {
    let mut found = Vec::new();
    for (file, item) in tree.items() {
        let ItemKind::Macro(invocation) = &item.kind else {
            continue;
        };
        if invocation.definition {
            continue;
        }
        for emits in emits_of(tree, &invocation.name) {
            let bound = emits
                .bound
                .then_some(())
                .and(invocation.head_ident.as_ref());
            for name in emits.literal.iter().chain(bound) {
                found.push(TypeKey {
                    file: file.to_owned(),
                    module: item.module.clone(),
                    name: name.clone(),
                });
            }
        }
    }
    found
}

/// What each `macro_rules!` of `tree` named `name` emits.
pub(crate) fn emits_of<'t>(tree: &'t Tree, name: &'t str) -> impl Iterator<Item = &'t Emits> {
    tree.items().filter_map(move |(_, item)| match &item.kind {
        ItemKind::Macro(MacroItem {
            name: defined,
            definition: true,
            emits,
            ..
        }) if defined == name => Some(emits),
        _ => None,
    })
}
