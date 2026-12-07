//! Build inputs, string literals and relative paths, for the scope rules, the tree's
//! `include!` reader and the schemata reads check.

use camino::Utf8Path;
use proc_macro2::{TokenStream, TokenTree};

/// Whether a change to `path` changes how crates build or how their tests run:
/// `Cargo.lock`, any `Cargo.toml`, `rust-toolchain` or `rust-toolchain.toml`, a file under
/// `.cargo/` whose name starts with `config`, or `.config/nextest.toml`.
pub(crate) fn is_build_input(path: &Utf8Path) -> bool {
    let Some(name) = path.file_name() else {
        return false;
    };
    let parent = path.parent().and_then(Utf8Path::file_name);
    matches!(
        name,
        "Cargo.lock" | "Cargo.toml" | "rust-toolchain" | "rust-toolchain.toml"
    ) || (name.starts_with("config") && parent == Some(".cargo"))
        || (name == "nextest.toml" && parent == Some(".config"))
}

/// Collect the values of string literals, including raw strings, in `tokens`, each with
/// the line it starts on, from 1.
pub(crate) fn string_literals(tokens: TokenStream, literals: &mut Vec<(String, usize)>) {
    for token in tokens {
        match token {
            TokenTree::Group(group) => string_literals(group.stream(), literals),
            TokenTree::Literal(literal) => {
                if let Ok(lit) = syn::parse_str::<syn::LitStr>(&literal.to_string()) {
                    literals.push((lit.value(), literal.span().start().line));
                }
            }
            TokenTree::Ident(_) | TokenTree::Punct(_) => (),
        }
    }
}

/// Resolve `.` and `..` in a relative path, returning it with `/` separators and no
/// leading `/`, or `None` if it goes above the root.
pub(crate) fn normalize(path: &str) -> Option<String> {
    let mut parts: Vec<&str> = Vec::new();
    for part in path.split(['/', '\\']) {
        match part {
            "" | "." => (),
            ".." => {
                parts.pop()?;
            }
            part => parts.push(part),
        }
    }
    Some(parts.join("/"))
}
