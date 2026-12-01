//! Record the commit cargo-mutants is built from, when its source has `.git`, so that a
//! coverage map says which build wrote it. A `cargo install --git` source has `.git`; a
//! crates.io source does not, and then no commit is recorded.

use std::env;
use std::path::{Path, PathBuf};
use std::process::Command;

fn main() {
    let Some(manifest_dir) = env::var_os("CARGO_MANIFEST_DIR").map(PathBuf::from) else {
        return;
    };
    // A copy vendored inside another repository would otherwise read that repository's
    // commit.
    let Some(top) = git(&manifest_dir, &["rev-parse", "--show-toplevel"]) else {
        return;
    };
    if !same_dir(Path::new(&top), &manifest_dir) {
        return;
    }
    // In a worktree `.git` is a file, so ask git where HEAD is. A commit moves the
    // branch HEAD names, not HEAD itself, so watch the branch's ref too.
    let symbolic = git(&manifest_dir, &["symbolic-ref", "-q", "HEAD"]);
    for name in ["HEAD"].into_iter().chain(symbolic.as_deref()) {
        if let Some(path) = git(&manifest_dir, &["rev-parse", "--git-path", name]) {
            println!(
                "cargo:rerun-if-changed={}",
                manifest_dir.join(path).display()
            );
        }
    }
    if let Some(sha) = git(&manifest_dir, &["rev-parse", "HEAD"])
        && sha.len() == 40
        && sha.bytes().all(|b| b.is_ascii_hexdigit())
    {
        println!("cargo:rustc-env=CARGO_MUTANTS_COMMIT={sha}");
    }
}

/// The trimmed stdout of a successful `git` command run in `dir`, or `None`.
fn git(dir: &Path, args: &[&str]) -> Option<String> {
    let output = Command::new("git")
        .args(args)
        .current_dir(dir)
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let text = String::from_utf8(output.stdout).ok()?;
    Some(text.trim().to_owned())
}

/// True if `a` and `b` name one directory, compared after resolving symlinks.
fn same_dir(a: &Path, b: &Path) -> bool {
    match (a.canonicalize(), b.canonicalize()) {
        (Ok(a), Ok(b)) => a == b,
        _ => false,
    }
}
