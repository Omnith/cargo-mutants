//! The caller rule: what calls a changed function.

use std::collections::{BTreeMap, BTreeSet};

use camino::{Utf8Path, Utf8PathBuf};

use super::ForeignNames;
use super::paths::{Def, Resolved, Scope};
use super::resolve::{Target, Why};
use super::tree::{Item, ItemKind, Tree};

/// Mark the callers of each changed function that this resolver can name.
///
/// `syn` parses and resolves nothing, so this resolves a call itself, in the caller's
/// module. A call resolves when its path leads to the function through the module tree,
/// `use` items, `self`, `super`, `crate`, `Self`, a type's impls, or a workspace crate's
/// name. A method call resolves when the name is defined once among the package's
/// functions and [`ForeignNames`] does not hold it. Anything else marks nothing: the
/// tests that executed the changed function are marked whatever called it.
pub(crate) fn callers(
    tree: &Tree,
    changed: &BTreeSet<(Utf8PathBuf, String)>,
    foreign: &ForeignNames,
) -> Vec<(Target, Why)> {
    let functions = tree
        .items()
        .filter(|(_, item)| matches!(item.kind, ItemKind::Function { .. }))
        .collect::<Vec<_>>();
    let is_changed = |index: usize| {
        let (file, item) = functions[index];
        changed.contains(&(file.to_owned(), item.path.clone()))
    };
    let changed_names = (0..functions.len())
        .filter(|&index| is_changed(index))
        .map(|index| name_of(functions[index].1))
        .collect::<BTreeSet<_>>();
    if changed_names.is_empty() {
        return Vec::new();
    }
    // Free functions resolve by path, through the module tree and `use` items.
    let mut defs = Vec::new();
    let mut def_function = Vec::new();
    for (index, (file, item)) in functions.iter().enumerate() {
        if item.is_free_function() {
            defs.push(Def {
                file: (*file).to_owned(),
                module: item.module.clone(),
                name: name_of(item).to_owned(),
                variants: BTreeSet::new(),
            });
            def_function.push(index);
        }
    }
    let scope = Scope::new(tree, defs);
    let mut by_name: BTreeMap<&str, Vec<usize>> = BTreeMap::new();
    for (index, (_, item)) in functions.iter().enumerate() {
        by_name.entry(name_of(item)).or_default().push(index);
    }
    let mut marks = Vec::new();
    for (caller, (file, item)) in functions.iter().enumerate() {
        let ItemKind::Function { calls, methods, .. } = &item.kind else {
            continue;
        };
        let mut callees = BTreeSet::new();
        for path in calls {
            let Some(name) = path.last() else { continue };
            if !changed_names.contains(name.as_str()) {
                continue;
            }
            match scope.resolve(file, &item.module, path) {
                Resolved::Resolved(ids) if !ids.is_empty() => {
                    callees.extend(ids.into_iter().map(|id| def_function[id]));
                }
                // A qualifier that is no module may be a type, whose impls hold the name.
                _ => callees.extend(associated(&functions, &by_name, item, path)),
            }
        }
        for method in methods {
            if changed_names.contains(method.as_str())
                && !foreign.is_ambiguous(method)
                && let Some(&[only]) = by_name.get(method.as_str()).map(Vec::as_slice)
            {
                callees.insert(only);
            }
        }
        for callee in callees {
            if callee != caller && is_changed(callee) {
                let (callee_file, callee_item) = functions[callee];
                marks.push((
                    Target::Function {
                        file: (*file).to_owned(),
                        path: item.path.clone(),
                    },
                    Why::Calls(format!("{callee_file}: {}", callee_item.path)),
                ));
            }
        }
    }
    marks
}

/// The one function that `path`, as `Type::name` or `Self::name`, names among the impls
/// of the type its qualifier ends with, or none when no impl or more than one holds it.
fn associated(
    functions: &[(&Utf8Path, &Item)],
    by_name: &BTreeMap<&str, Vec<usize>>,
    caller: &Item,
    path: &[String],
) -> Option<usize> {
    let [.., qualifier, name] = path else {
        return None;
    };
    let self_type = if qualifier == "Self" {
        caller.impl_of()?.0
    } else {
        qualifier.as_str()
    };
    let mut found = by_name
        .get(name.as_str())?
        .iter()
        .copied()
        .filter(|&index| {
            functions[index]
                .1
                .impl_of()
                .is_some_and(|(ty, _)| ty == self_type)
        });
    let only = found.next()?;
    found.next().is_none().then_some(only)
}

/// The name of a function item.
fn name_of(item: &Item) -> &str {
    match &item.kind {
        ItemKind::Function { name, .. } => name,
        _ => unreachable!("only functions are indexed here"),
    }
}
