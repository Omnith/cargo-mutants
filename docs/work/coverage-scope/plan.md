# coverage-scope implementation plan

> **For agentic workers:** REQUIRED SUB-SKILL: use `superpowers:subagent-driven-development`
> (recommended) or `superpowers:executing-plans` to implement this plan batch by batch. Steps use
> checkbox (`- [ ]`) syntax for tracking.

**Goal:** a run that collects coverage writes a map. A later run given that map and a diff selects
the mutants the diff can affect, says why for each, and skips the front-half work the map
answers.

**Architecture:** `src/schemata/coverage/map.rs` holds the map and writes it at the end of a run.
A new module, `src/scope/`, reads the diff on both sides, parses the base and the head with `syn`,
resolves each changed line to marks, and selects mutants against the map. `main.rs` runs the
selection in place of the `--in-diff` filter when `--base-coverage` is given. The schemata runner
reads the map for the front half.

**Tech stack:** Rust 2024, MSRV 1.88, `syn` 2 with `full` and `visit`, `flickzeug` 0.4.5,
`similar` 2, cargo-mutants' own test harness (`assert_cmd`, testdata trees), `cargo-nextest`.

The design is `design.md` in this directory. It says what and why. This plan says in what order.
Test bodies, testdata files and doc comments below are the contract and stay verbatim.
Implementation is given as intent and pointers. The compiler and `maintainable-rust` produce the
code. Where this plan and the design disagree, the design wins: stop and report.

---

## Execution rules (every batch)

**Skills to invoke at the start of each batch:** `superpowers:using-superpowers`,
`superpowers:subagent-driven-development`, `superpowers:test-driven-development`,
`superpowers:verification-before-completion`, `skills-dev:maintainable-rust`,
`skills-dev:api-and-interface-design`, `skills-dev:observability-and-instrumentation`. Add
`superpowers:systematic-debugging` when a batch starts from a finding.

**Where.** The orchestrator cuts the worktree once this item's docs pull request has merged, and
runs `graft build` in it:

```
git -C ~/repos/cargo-mutants fetch omnith
git -C ~/repos/cargo-mutants worktree add ~/repos/cargo-mutants-wt-cvsx -b feat/cvs-2-coverage-scope omnith/main
cd ~/repos/cargo-mutants-wt-cvsx && graft build
```

- Prefix every Bash call with `cd ~/repos/cargo-mutants-wt-cvsx &&`. The shell's working directory
  resets between calls.
- Every cargo command runs with `CARGO_TARGET_DIR=~/repos/cargo-mutants-wt-cvsx/target`. Never
  share a target dir with another worktree: cargo can then run the other tree's test binary.
- Discover code with `graft grep "<literal>"`, `graft skeleton <file>`, `graft callers <symbol>`
  and `graft ask "<question>" --source`, each behind the same `cd` prefix.

**Disk.** The disk is shared with other sessions and has filled before.
- Run `df -h /System/Volumes/Data` before the first build of each batch and before any run of the
  whole suite. Stop and report if under 12 GiB is free.
- Delete what you create when you are done with it: probe crates, scratch copies, extra target
  dirs. Report what you deleted. Delete by literal path, never with a glob or a path in a variable.
- Do not delete anything you did not create.

**Git.**
- No tree-wide git: no `stash`, `clean`, `checkout`, `switch`, `reset`, `restore`, `rebase`,
  `merge`, `add -A` or `add .`.
- Commit with `git commit -m '<msg>' -- <paths>`. List every path. A new file needs
  `git add <path>` first: `git commit -- <path>` refuses a path git does not know.
- Commit messages follow this repository's own style: a plain sentence in the imperative, for
  example `Write the coverage map at the end of a run that collected coverage`. No attribution
  lines.

**Gates.** From `AGENTS.md` and `.github/workflows/tests.yml`.
- `cargo fmt --all --check` and `cargo clippy --all-targets --all-features -- -D warnings`
  before each commit.
- Filtered `cargo nextest run --all-features -E '<filter>'` within a task. The whole
  `cargo nextest run --all-features` at the end of each batch.
- **Quote a filter's expected count and compare it.** A filter that matches nothing passes.
- **Watch every new test fail before you make it pass.** Record the failure line in the batch
  report.
- Tests whose names start `coverage_scope_` need `llvm-tools`. Without it they print `SKIPPED` on
  stderr and pass. Check `llvm-cov` is installed (design Measured 14) before trusting a green run of
  them. Quote the `SKIPPED` count, which must be 0.

**Tool usage (verbatim from jast-platform's CLAUDE.md):**
- Do not use `cd` commands inline or the `git` command's `-C <dir>` flag when already in the
  command's target directory.
- Never pass git pager flags: no `git -c core.pager=...`, no `--no-pager`, no `GIT_PAGER=`
  overrides. `git commit` invokes no pager and short `git log`/`git status`/`git show --stat`
  calls don't need one; the harness handles output. Inconsistent pager flags also defeat the
  permission allowlist.
- When surfacing a command's exit status, use exactly one canonical form: **`echo "exit:$?"`**.
  Prefer relying on the harness's own exit reporting.

**Registry lookups** send `User-Agent: jast-rbp-dependency-check` and no personal identifier.

**Batches.** One implementer per batch, dispatched by the orchestrator, which reviews between
batches.

**Before Task 3, record a baseline of the whole suite** at the worktree's starting commit. Record
the pass, fail and skip counts and the name of every failure. A later failure that the baseline
already shows is not this item's. Say so in the report rather than fixing it.

| Batch | Tasks | Ends with |
|---|---|---|
| A | 1, 2, 3 | both probes in design `## Measured`. The map's types and their tests green |
| B | 4, 5, 6 | the tree index. Every run that collects coverage writes the map, with every killer |
| C | 7, 8, 9 | the diff reader, the line map, the core resolution rules |
| D | 10, 11, 12 | macros, derives and `Drop`. Callers. The four displacement shapes |
| E | 13, 14, 15 | selection against the map, non-Rust literals, `--base-coverage` and its reasons |
| F | 16, 17, 18 | front-half steps (a), (b) and (c) |
| G | 19 | the probe for step (d) |
| H | 20 | docs, version, the whole gate |
| I | 21 | `impl.md` |
| J | 22, 23 | pull request, reviews, merge. The rev for `jast-platform` |

---

## File map

| File | Change |
|---|---|
| `build.rs` | new. Sets `CARGO_MUTANTS_COMMIT` from `git rev-parse HEAD` when the source has `.git` |
| `src/schemata/coverage/map.rs` | new. The map's types, `read_map`, `write_map`, `build_map`, `fnv1a64`, `line_hashes`, `shaping_arguments` |
| `src/schemata/coverage/mod.rs` | `SelectionCoverage` keeps function names and exposes `functions()`. `binary_identity` split out of `same_test_binaries` |
| `src/schemata/coverage/collect.rs` | step (c): collect only the tests it is given |
| `src/schemata/mod.rs`, `src/schemata/run.rs` | write the map. Killers. `scope` in the report. Front-half steps (a) and (b) |
| `src/process.rs`, `src/output.rs`, `src/outcome.rs`, `src/cargo.rs` | the stopping test reaches `PhaseResult::failed_test` |
| `src/span.rs` | `Span` and `LineColumn` derive `Deserialize` |
| `src/scope/mod.rs` | new. `Reason`, `Because`, `FullInput`, `Probed`, `PROBED`, and the entry point for `main.rs` |
| `src/scope/diff.rs` | new. `Changes`, `FileChange` |
| `src/scope/lines.rs` | new. `LineMap` |
| `src/scope/tree.rs` | new. `Tree`, `CrateRoot`, `FnItem` |
| `src/scope/resolve.rs` | new. `resolve`, `Resolution`, `Mark`, `Target`, `Why` |
| `src/scope/callers.rs`, `src/scope/foreign.rs`, `src/scope/displace.rs`, `src/scope/literals.rs` | new. The caller rule, `ForeignNames`, the displacement shapes, non-Rust paths |
| `src/scope/select.rs` | new. `Candidate`, `select`, `Selection` |
| `src/scope/test_util.rs` | new, `#[cfg(test)]`. `unified`, `tree`, `resolved`, `resolved_with`, `resolved_probed`, `set` |
| `src/schemata/reads.rs` | `string_literals` returns each literal with its line |
| `src/main.rs`, `src/list.rs` | `--base-coverage`. `selection_reason` in `--list --json` |
| `testdata/coverage_scope/` | new tree |
| `tests/main.rs` | the integration tests and their helpers |
| `.config/nextest.toml` | the `coverage_scope_` prefix shows its `SKIPPED` output |
| `NEWS.md`, `book/src/coverage-scope.md`, `book/src/SUMMARY.md`, `book/src/in-diff.md`, `Cargo.toml`, `Cargo.lock` | docs and version |
| `docs/work/coverage-scope/design.md` | Measured 15 and 16 from the probes. Any further fact execution finds |
| `docs/work/coverage-scope/impl.md` | new, Batch I |

---

## Task 1: probe where derived coverage lands (Batch A)

The design's Part 1 table sets the pass conditions. This task records data. It writes no fork
code.

- [ ] **Step 1: pin the probe's dependencies.** For each of `serde`, `serde_json`, `thiserror`,
  `sea-orm` and `utoipa`, read `max_stable_version` from the registry, then query OSV with that
  version:

```
curl -sS -H 'User-Agent: jast-rbp-dependency-check' https://crates.io/api/v1/crates/serde \
  | python3 -I -c 'import json,sys; print(json.load(sys.stdin)["crate"]["max_stable_version"])'
curl -sS -H 'User-Agent: jast-rbp-dependency-check' -X POST \
  -d '{"package":{"name":"serde","ecosystem":"crates.io"},"version":"<x.y.z>"}' https://api.osv.dev/v1/query
```

Pin each as `=x.y.z`. Record the five versions and the five OSV answers in the batch report. A
non-empty OSV answer stops the task: report it.

- [ ] **Step 2: write the probe crate** in a scratch directory the orchestrator names, outside
  the repository. `Cargo.toml` names the five dependencies: `serde` with `derive`, `sea-orm` with
  `macros` and no default features, `utoipa` with its defaults. `src/lib.rs`:

```rust
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Default, PartialEq, Hash)]
pub struct Point {
    pub x: i32,
    pub y: i32,
}

#[derive(Debug, Default, PartialEq)]
pub enum Mode {
    #[default]
    Off,
    On,
}

#[derive(Serialize, Deserialize, Debug)]
pub struct Wire {
    #[serde(rename = "x_pos")]
    pub x: i32,
    #[serde(default)]
    pub y: i32,
}

#[derive(thiserror::Error, Debug)]
pub enum Failure {
    #[error("bad input: {0}")]
    Bad(String),
    #[error("missing")]
    Missing,
}

#[derive(utoipa::ToSchema, Serialize)]
pub struct Shape {
    #[schema(example = 3)]
    pub sides: u32,
}

pub mod entity {
    use sea_orm::entity::prelude::*;

    #[derive(Clone, Debug, PartialEq, Eq, DeriveEntityModel)]
    #[sea_orm(table_name = "probe")]
    pub struct Model {
        #[sea_orm(primary_key)]
        pub id: i32,
        pub name: String,
    }

    #[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
    pub enum Relation {}

    impl ActiveModelBehavior for ActiveModel {}
}

macro_rules! getter {
    ($name:ident, $value:expr) => {
        pub fn $name() -> u32 {
            $value
        }
    };
}

getter!(one, 1);
getter!(two, 2);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn derived_and_generated_code_runs() {
        let p = Point::default();
        assert_eq!(p.clone(), Point { x: 0, y: 0 });
        let _ = format!("{p:?} {:?}", Mode::default());
        let mut h = std::collections::hash_map::DefaultHasher::new();
        std::hash::Hash::hash(&p, &mut h);
        let w: Wire = serde_json::from_str(r#"{"x_pos": 1}"#).unwrap();
        assert_eq!(serde_json::to_string(&w).unwrap(), r#"{"x_pos":1,"y":0}"#);
        assert_eq!(Failure::Bad("x".into()).to_string(), "bad input: x");
        assert_eq!(Failure::Missing.to_string(), "missing");
        let _ = <Shape as utoipa::PartialSchema>::schema();
        let _ = format!("{:?}", entity::Column::Name);
        assert_eq!(one() + two(), 3);
    }
}
```

If the `entity` module does not compile against the pinned `sea-orm`, replace it with that
version's documented minimal entity, keeping one `#[sea_orm(…)]` helper on a field. Record the
change. The `macro_rules!` part serves Task 2, so both probes share one build.

- [ ] **Step 3: build and run it instrumented, once,** then export with the collector's own flags
  (design Measured 1):

```
cd <probe> && RUSTFLAGS="-C instrument-coverage" LLVM_PROFILE_FILE="<probe>/prof/%p-%m.profraw" cargo test --lib 2>&1 | tail -5
<llvm-bin>/llvm-profdata merge -sparse <probe>/prof/*.profraw -o <probe>/merged.profdata
<llvm-bin>/llvm-cov export -format=text -skip-expansions -instr-profile=<probe>/merged.profdata \
  -object <the lib test binary that cargo printed> > <probe>/export.json
```

`<llvm-bin>` is `$(rustc --print sysroot)/lib/rustlib/<host>/bin`.

- [ ] **Step 4: list each function's code regions in `src/lib.rs`** with this script, kept in the
  probe directory:

```python
import json, sys

export = json.load(open(sys.argv[1]))
for data in export["data"]:
    for function in data["functions"]:
        files = function["filenames"]
        lines = sorted({(r[0], r[2]) for r in function["regions"]
                        if r[7] == 0 and files[r[5]].endswith(sys.argv[2])})
        if lines:
            print(function["name"], function["count"], lines)
```

```
python3 -I <probe>/regions.py <probe>/export.json src/lib.rs
```

- [ ] **Step 5: record design Measured 15.** Append it to `design.md` → `## Measured`, dated, with
  the commands, the versions and the script's output. Below the output, one table row per derive
  path (`Debug`, `Clone`, `Default`, `PartialEq`, `Hash`, `Serialize`, `Deserialize`, `Error`,
  `ToSchema`, `DeriveEntityModel`, `EnumIter`, `DeriveRelation`): does a function it generates
  have a region on its `derive` line, on each of its helper attribute lines, and on each field or
  variant line? Name the mangled function for each yes. A derive with no generated function in the
  output gets three noes.

Then two lists, which Task 10 copies into `PROBED`: the derives with a yes on the `derive` line and
on every helper line (`derives_on_attribute`), and the derives that also have a yes on every field
or variant line (`derives_on_fields`). Either list may be empty. An empty `derives_on_attribute`
is the design's permanent fallback. It is a valid result.

- [ ] **Step 6: commit the Measured entry.**

```
git commit -m 'Record where derived coverage lands' -- docs/work/coverage-scope/design.md
```

---

## Task 2: probe where `macro_rules!` coverage lands (Batch A)

- [ ] **Step 1: read `one` and `two`** from Task 1's script output. No new build.

- [ ] **Step 2: record design Measured 16** below Measured 15. State which lines the regions of
  `one` and `two` cover: the invocation lines `getter!(one, 1);` and `getter!(two, 2);`, the
  `macro_rules!` body, both, or neither. Set two values, which Task 10 copies into `PROBED`:
  `macro_at_invocation` is true when each generated function has a region overlapping its own
  invocation. `macro_at_definition` is true when it has one inside the definition. Both may be
  false.

- [ ] **Step 3: commit.**

```
git commit -m 'Record where macro_rules coverage lands' -- docs/work/coverage-scope/design.md
```

- [ ] **Step 4: delete the probe directory** by its literal path, and report the free space.

---

## Task 3: the map's types (Batch A)

**Files:** create `src/schemata/coverage/map.rs`. Modify `src/schemata/coverage/mod.rs` (declare
`pub(crate) mod map;`, `Isolated` derives `Deserialize`), `src/span.rs` (`Span` and
`LineColumn` derive `Deserialize`).

- [ ] **Step 1: write the module's interface.** These types are the `coverage.json` contract, so
  they are verbatim. Module doc:

```rust
//! The coverage map: what a run that collected coverage learned, kept on disk so that a
//! later run given a diff can select the mutants the diff can affect (see `crate::scope`).
//!
//! The map holds a hash of each line of each file it names, so a reader maps the map's
//! lines onto its own tree without the commit the map came from.
```

```rust
/// The map version this cargo-mutants writes and reads.
pub(crate) const MAP_VERSION: u32 = 1;

/// The map's file name in `mutants.out`.
pub(crate) const COVERAGE_JSON: &str = "coverage.json";

/// What one run that collected coverage learned, written to `mutants.out/coverage.json`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct CoverageMap {
    /// [`MAP_VERSION`] when written. A reader refuses any other.
    pub version: u32,
    pub cargo_mutants_version: String,
    /// The commit cargo-mutants was built from, if its source had `.git`.
    pub cargo_mutants_commit: Option<String>,
    /// The arguments that shape the mutants and the tests, in order (see
    /// [`shaping_arguments`]).
    pub arguments: Vec<String>,
    /// FNV-1a 64 of the configuration file the run loaded, as 16 hex digits.
    pub config_hash: Option<String>,
    pub machine: Machine,
    pub baseline_test_seconds: f64,
    pub test_timeout_seconds: Option<f64>,
    pub test_jobs: usize,
    pub concurrent_baseline_passed: Option<bool>,
    /// Executables that ran schema code without the mutant id, relative to the scratch
    /// target directory when they are under it, so that they compare across runs.
    pub env_cleared_executables: Vec<String>,
    pub outcomes: OutcomeCounts,
    /// For each file the map names, by its path from the tree root with `/` separators.
    pub files: BTreeMap<String, MappedFile>,
    pub selections: Vec<MapSelection>,
    pub mutants: Vec<MapMutant>,
}

/// The machine a map was collected on, so that a reader can say when its own differs.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Machine {
    pub os: String,
    pub arch: String,
    pub logical_cpus: usize,
}

/// How many mutants of the run had each outcome.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct OutcomeCounts {
    pub caught: usize,
    pub missed: usize,
    pub timeout: usize,
    pub unviable: usize,
    pub success: usize,
}

/// One file as the map saw it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct MappedFile {
    /// [`line_hashes`] of its text.
    pub lines: Vec<String>,
}

/// The tests of one package selection, and the functions they executed.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct MapSelection {
    /// The selection's `cargo test` argv, which identifies it.
    pub key: Vec<String>,
    pub tests: Vec<MapTest>,
    pub functions: Vec<MapFunction>,
}

/// One test, identified so that it is the same test in another build.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct MapTest {
    /// Its package's directory from the tree root, if the test command named one.
    pub package_dir: Option<String>,
    /// Its test binary's file name without the hash.
    pub target: String,
    /// Its full name, or `None` for a binary that lists no tests and runs as a whole.
    pub name: Option<String>,
    pub seconds: f64,
    pub result: Isolated,
}

/// One instrumented function, where its code is, and which tests executed it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct MapFunction {
    /// Mangled name, as in profiles.
    pub name: String,
    pub extents: Vec<MapExtent>,
    /// `<file>: <path in file>` of the innermost `syn` function that holds its first
    /// extent, or `None` for code no `syn` function holds, such as a macro's.
    pub path: Option<String>,
    /// Indexes into the selection's tests.
    pub tests: Vec<u32>,
}

/// The extent of a function's code in one file: from its first region's start to its
/// last region's end.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct MapExtent {
    pub file: String,
    pub span: Span,
}

/// One mutant, found again by its file, its position and its description.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct MapMutant {
    pub file: String,
    pub span: Span,
    /// Its name without the file and position, such as `replace + with - in add`.
    pub description: String,
    /// Index of its package selection, if the run collected coverage for it.
    pub selection: Option<usize>,
    pub plan: MapPlan,
}

/// Which tests a mutant's outcome rests on.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum MapPlan {
    /// These tests, as indexes into its selection's tests: those that executed its code,
    /// or the test that first failed for it, and any test that caught it when the full
    /// suite confirmed it.
    Tests(Vec<u32>),
    /// Any test might reach it: a mutant that ran the full suite and that no test is known
    /// to have caught.
    All,
    /// No test reaches it: a mutant proven unviable.
    None,
}

/// Why a map can't be read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum MapError {
    Read(String),
    Json(String),
    Version { found: u64, expected: u32 },
}
```

`MapError` implements `Display`. The `Version` message names both versions, as
`coverage map version {found} can't be read: this cargo-mutants reads version {expected}`.

```rust
/// FNV-1a 64 of `bytes`.
///
/// A fixed, published hash, so a map's line hashes compare across builds, platforms and
/// Rust versions, which `std`'s hasher does not promise.
pub(crate) fn fnv1a64(bytes: &[u8]) -> u64
```

```rust
/// One hash per line of `text`, as 16 lowercase hex digits of [`fnv1a64`] of the line
/// without its line ending, so a file checked out with CRLF hashes as with LF.
pub(crate) fn line_hashes(text: &str) -> Vec<String>
```

```rust
/// Read a map, refusing one of another version before reading the rest of it.
pub(crate) fn read_map(path: &Utf8Path) -> Result<CoverageMap, MapError>
```

```rust
/// Write a map atomically, so a reader never sees half of one.
pub(crate) fn write_map(dir: &Utf8Path, map: &CoverageMap) -> Result<()>
```

```rust
/// The arguments from `argv` that shape which mutants exist and which tests run, in
/// order. A map applies only to a run with the same ones.
///
/// Arguments that only change output, speed, timeouts, the output directory or how
/// mutants are selected from the list are dropped. Any argument not known to be one of
/// those is kept, so a new option makes maps from before it apply to nothing.
pub(crate) fn shaping_arguments(argv: &[String]) -> Vec<String>
```

Add, under `#[cfg(test)]`, `impl CoverageMap { pub(crate) fn empty() -> CoverageMap }`: version
`MAP_VERSION`, empty strings, vectors and maps, zero numbers, `None` options, and `Machine` with
`logical_cpus: 1`. Tests in later tasks build maps from it.

- [ ] **Step 2: write the failing tests** in `map.rs`'s `mod test`.

```rust
#[test]
fn fnv1a64_matches_published_test_vectors() {
    assert_eq!(fnv1a64(b""), 0xcbf2_9ce4_8422_2325);
    assert_eq!(fnv1a64(b"a"), 0xaf63_dc4c_8601_ec8c);
    assert_eq!(fnv1a64(b"foobar"), 0x8594_4171_f739_67e8);
}

#[test]
fn line_hashes_give_equal_lines_equal_hashes_whatever_the_line_ending() {
    let unix = line_hashes("fn a() {}\n\nfn a() {}\n");
    let windows = line_hashes("fn a() {}\r\n\r\nfn a() {}\r\n");
    assert_eq!(unix.len(), 3);
    assert_eq!(unix, windows);
    assert_eq!(unix[0], unix[2]);
    assert_ne!(unix[0], unix[1]);
    assert_eq!(unix[0], format!("{:016x}", fnv1a64(b"fn a() {}")));
}

#[test]
fn read_map_reads_a_map_that_write_map_wrote() {
    let dir = tempfile::tempdir().unwrap();
    let dir = Utf8Path::from_path(dir.path()).unwrap();
    let mut map = CoverageMap::empty();
    map.files.insert(
        "src/lib.rs".to_owned(),
        MappedFile {
            lines: line_hashes("pub fn a() {}\n"),
        },
    );
    write_map(dir, &map).unwrap();
    assert_eq!(read_map(&dir.join(COVERAGE_JSON)).unwrap(), map);
}

#[test]
fn read_map_refuses_another_version_and_names_both() {
    let dir = tempfile::tempdir().unwrap();
    let path = Utf8Path::from_path(dir.path()).unwrap().join(COVERAGE_JSON);
    std::fs::write(&path, r#"{"version": 2, "shape": "unknown"}"#).unwrap();
    let err = read_map(&path).unwrap_err();
    assert_eq!(
        err,
        MapError::Version {
            found: 2,
            expected: MAP_VERSION
        }
    );
    let message = err.to_string();
    assert!(
        message.contains("version 2") && message.contains("version 1"),
        "{message}"
    );
}

#[test]
fn shaping_arguments_keep_what_shapes_mutants_and_tests_and_drop_the_rest() {
    let argv = [
        "mutants", "-p", "app", "-j2", "--output", "out", "--in-diff", "d.diff",
        "--base-coverage", "m.json", "--features", "f", "--no-shuffle", "-vV",
        "--timeout=500", "--test-workspace=true", "--list", "--json",
        "--test-selection=coverage", "--", "--include-ignored",
    ]
    .map(str::to_owned);
    assert_eq!(
        shaping_arguments(&argv),
        ["-p", "app", "--features", "f", "--test-workspace=true", "--", "--include-ignored"]
    );
}
```

The round-trip test is the presence half of the refusal test: without it, a `read_map` that
refuses everything passes.

- [ ] **Step 3: watch them fail.** `cargo nextest run --all-features -E 'test(/coverage::map::/)'`.
  Expected: they do not compile, on the missing functions. Expected count once they compile: 5.

- [ ] **Step 4: implement.** In `map.rs`, below the types.
  - `fnv1a64`: the published FNV-1a 64 algorithm, offset basis `0xcbf29ce484222325`, prime
    `0x100000001b3`. Name both constants with a comment that cites the FNV specification. Not
    `std::hash`: its output is not stable across Rust versions.
  - `line_hashes`: `str::lines`, which strips `\n` and `\r\n`.
  - `read_map`: read the file, parse it as `serde_json::Value`, check `version` first, then
    deserialize. A missing or non-numeric `version` is `Version { found: 0, … }`.
  - `write_map`: `crate::output::replace_json_file(dir, COVERAGE_JSON, map)`
    (`src/output.rs:426`), which already writes atomically.
  - `shaping_arguments`: drop a leading `mutants`. Drop these flags, with their value when they
    take one, whether written `--flag value`, `--flag=value` or a short `-xVALUE`:
    `-j`/`--jobs`, `-o`/`--output`, `-D`/`--in-diff`, `--base-coverage`, `-d`/`--dir`,
    `--timeout`, `--build-timeout`, `--timeout-multiplier`, `--build-timeout-multiplier`,
    `--minimum-test-timeout`, `--shard`, `--test-selection`, `--colors`, `--level`,
    `--stop-tests-on-failure`, `--seed-target`. Drop these flags that take no value: `--list`,
    `--list-files`, `--json`, `--diff`, `--no-shuffle`, `--shuffle`, `--no-times`, `--caught`,
    `--unviable`, `-v`, `-V`, `--leak-dirs`, `--iterate`, `--schemata`, `--no-schemata`, and a
    short cluster such as `-vV` made only of `v` and `V`. Keep everything else in order. Keep
    everything after `--`. Read the flag names from `Args` in `src/main.rs`. Add any other flag
    there that only changes output or speed. Say which in the batch report.
  - `Span`, `LineColumn` and `Isolated` derive `Deserialize`.

- [ ] **Step 5: watch them pass.** Same command. Expected: 5 passed.

- [ ] **Step 6: commit.**

```
cargo fmt --all && cargo clippy --all-targets --all-features -- -D warnings
git add src/schemata/coverage/map.rs
git commit -m 'Add the coverage map type, with a version a reader checks first' -- src/schemata/coverage/map.rs src/schemata/coverage/mod.rs src/span.rs
```

- [ ] **Batch A end:** `df -h /System/Volumes/Data`, then the whole suite. Report counts and each
  RED line.

---

## Task 4: the tree index (Batch B)

**Files:** create `src/scope/mod.rs` (declare the submodules as they are written), `src/scope/tree.rs`,
`src/scope/test_util.rs`. Modify `src/main.rs` (`mod scope;`).

- [ ] **Step 1: write the interface.**

```rust
//! Select the mutants a diff can affect, from a coverage map of an earlier run.
//!
//! The diff's base side is read at the base B, rebuilt from the tree with the diff
//! reversed. Its head side is read at the head H, the tree being tested. Each changed
//! line resolves to marks: functions, or line ranges whose functions the map knows by
//! extent. The tests the map says executed a mark select the mutants whose plans hold
//! them. An input no rule resolves selects every mutant, and says which input.
//!
//! See `docs/work/coverage-scope/design.md`.
```

```rust
/// The Rust items of a tree, parsed with `syn`, every module included: those that
/// `#[cfg(test)]` excludes from mutation, and out-of-line ones.
pub(crate) struct Tree { /* private */ }

/// A crate root, from a target of a package's manifest.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct CrateRoot {
    /// The crate name, as code names it: the target name with `-` as `_`.
    pub name: String,
    pub root: Utf8PathBuf,
    pub package_dir: Utf8PathBuf,
    /// The target is a build script, whose code runs at build time.
    pub build_script: bool,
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
```

`Tree::parse(sources: Vec<(Utf8PathBuf, String)>, crates: &[CrateRoot]) -> Result<Tree, FullInput>`
parses each `.rs` source. A file `syn` cannot parse is `FullInput::Parse`. `Tree::functions()`
iterates every `FnItem`, ordered by file and then first line. `Tree::package_of(file)` gives the
`CrateRoot::package_dir` with the longest prefix of `file`. Later tasks add lookups: by path in a
file, by crate path in a crate, and the innermost item at a line.

`FullInput` is declared in `src/scope/mod.rs` now, with only `Parse { file: String }`. Task 13
adds the rest. Its doc:

```rust
/// An input the selection rules can't resolve, so every mutant runs. It is recorded as
/// the `full` reason's `input`.
```

In `test_util.rs`, under `#[cfg(test)]`:

```rust
/// A tree of `files`, path and text. Each `src/lib.rs` is the root of a library crate
/// named for its package directory, or `p` at the top, and each `tests/<name>.rs` is the
/// root of a test crate `<name>`. Files that aren't Rust are left out.
pub(crate) fn tree(files: &[(&str, &str)]) -> Tree

/// A set of owned strings, for comparing with a resolution's marks.
pub(crate) fn set<const N: usize>(items: [&str; N]) -> BTreeSet<String>
```

- [ ] **Step 2: write the failing tests** in `tree.rs`'s `mod test`.

```rust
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
            ("src/lib.rs", "tests::area_is_three", Some("tests::area_is_three"), 19..=21),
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
```

The first test is the excluded out-of-line module: `helpers` is `#[cfg(test)] mod helpers;`,
which the mutation visitor never reads (design Measured 8).

- [ ] **Step 3: watch them fail.** `cargo nextest run --all-features -E 'test(/scope::tree::/)'`.
  Expected count once they compile: 2.

- [ ] **Step 4: implement** in `tree.rs`. Private fields. A `syn::visit::Visit` over each file
  that keeps a namespace stack: a `mod` pushes its name, an `impl` pushes `Type` or
  `<Type as Trait>` (the last path segment of each, generics dropped), a `trait` pushes its name,
  a function pushes its name. Every `fn` with a body is a function, trait defaults included. A
  function's lines start at its first attribute: `syn` spans start at the `fn` token, so take the
  minimum over `attrs`' spans. Crate paths: from each root, follow `mod foo;` to `foo.rs` or
  `foo/mod.rs` beside the declaring file, or to a `#[path]`, whatever its attributes. Ignore no
  `cfg`. A file no root reaches has no crate path. Do not reuse `visit.rs`'s walk: it skips
  excluded modules by design (`visit.rs:742-745`).
  - Visibility: `pub(crate)`, because `schemata::coverage::map` (Task 5) names functions with it.
  - Span positions come from `proc-macro2`'s `span-locations`, already a feature
    (`Cargo.toml`).

- [ ] **Step 5: watch them pass.** Same command. Expected: 2 passed.

- [ ] **Step 6: commit.**

```
cargo fmt --all && cargo clippy --all-targets --all-features -- -D warnings
git add src/scope/mod.rs src/scope/tree.rs src/scope/test_util.rs
git commit -m 'Index every function of a tree with syn, excluded modules included' -- src/scope/mod.rs src/scope/tree.rs src/scope/test_util.rs src/main.rs
```

---

## Task 5: write the map (Batch B)

**Files:** create `build.rs`. Modify `src/schemata/coverage/map.rs` (`build_map`),
`src/schemata/coverage/mod.rs`, `src/schemata/mod.rs`, `tests/main.rs`, `.config/nextest.toml`.

- [ ] **Step 1: write the failing integration tests** in `tests/main.rs`, in the
  coverage-based test selection section, after `mutants_by_plan`.

```rust
/// Arguments of every `coverage_scope_` run: every package's tests for each mutant, in a
/// fixed order, with no timing table.
const COVERAGE_SCOPE_ARGS: &[&str] = &["--test-workspace=true", "--no-shuffle", "--no-times"];

/// Run every mutant of the copy `tree` with coverage, and move the map it writes out of
/// the output directory that the next run replaces. Returns the map's path.
fn coverage_scope_base_map(tree: &Path, extra_args: &[&str]) -> std::path::PathBuf {
    run()
        .args(["mutants", "--test-selection=coverage", "-d"])
        .arg(tree)
        .args(COVERAGE_SCOPE_ARGS)
        .args(extra_args)
        .timeout(std::time::Duration::from_secs(600))
        .assert()
        .code(predicate::in_iter([0, 2, 3]));
    let kept = tree.join("coverage-base.json");
    rename(tree.join("mutants.out/coverage.json"), &kept).unwrap();
    kept
}

/// A JSON file, parsed.
fn coverage_scope_json(path: &Path) -> serde_json::Value {
    serde_json::from_str(&read_to_string(path).unwrap()).unwrap()
}

/// The names of the tests of a map's selection `index`, in index order.
fn coverage_scope_test_names(map: &serde_json::Value, index: usize) -> Vec<String> {
    map["selections"][index]["tests"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["name"].as_str().unwrap_or("").to_owned())
        .collect()
}

/// The sorted names of the tests that a list of indexes into `names` picks.
fn coverage_scope_named(indexes: &serde_json::Value, names: &[String]) -> Vec<String> {
    indexes
        .as_array()
        .unwrap()
        .iter()
        .map(|i| names[usize::try_from(i.as_u64().unwrap()).unwrap()].clone())
        .sorted()
        .collect()
}

#[test]
fn coverage_scope_map_records_each_test_that_executes_a_function_in_test_selection_coverage_tree() {
    if !llvm_tools_available(
        "coverage_scope_map_records_each_test_that_executes_a_function_in_test_selection_coverage_tree",
    ) {
        return;
    }
    let tmp = copy_of_testdata("test_selection_coverage");
    let map = coverage_scope_json(&coverage_scope_base_map(tmp.path(), &[]));
    assert_eq!(map["version"], 1);
    let commit = &map["cargo_mutants_commit"];
    assert!(
        commit.is_null() || commit.as_str().unwrap().len() == 40,
        "{commit}"
    );
    assert!(map["machine"]["logical_cpus"].as_u64().unwrap() >= 1);
    let lib = read_to_string(tmp.path().join("src/lib.rs")).unwrap();
    assert_eq!(
        map["files"]["src/lib.rs"]["lines"].as_array().unwrap().len(),
        lib.lines().count()
    );
    let names = coverage_scope_test_names(&map, 0);
    let tests_of = |path: &str| {
        let functions = map["selections"][0]["functions"].as_array().unwrap();
        let function = functions
            .iter()
            .find(|f| f["path"] == path)
            .unwrap_or_else(|| panic!("{path} in {functions:#?}"));
        coverage_scope_named(&function["tests"], &names)
    };
    assert_eq!(
        tests_of("src/lib.rs: add"),
        ["test::add_slowly", "test::add_small_numbers"]
    );
    assert_eq!(tests_of("src/lib.rs: untested"), Vec::<String>::new());
    let add_mutants = map["mutants"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|m| m["description"].as_str().unwrap().contains("add"))
        .collect_vec();
    assert!(!add_mutants.is_empty());
    for mutant in add_mutants {
        assert_eq!(
            coverage_scope_named(&mutant["plan"]["tests"], &names),
            ["test::add_slowly", "test::add_small_numbers"],
            "{mutant:#}"
        );
    }
}

#[test]
fn coverage_scope_map_is_not_written_without_coverage_in_test_selection_coverage_tree() {
    let tmp = copy_of_testdata("test_selection_coverage");
    run()
        .args(["mutants", "--test-selection=all", "--no-shuffle", "-d"])
        .arg(tmp.path())
        .timeout(std::time::Duration::from_secs(600))
        .assert()
        .code(predicate::in_iter([0, 2]));
    assert!(tmp.path().join("mutants.out/outcomes.json").is_file());
    assert!(!tmp.path().join("mutants.out/coverage.json").exists());
}
```

In `.config/nextest.toml`, change the filter to `test(/^(test_selection_coverage_|coverage_scope_)/)`.

- [ ] **Step 2: watch them fail.**
  `cargo nextest run --all-features -E 'test(/^coverage_scope_map_/)'`. Expected: the first fails
  on the missing `coverage.json` at `rename`. The second passes at once: it is the absence half,
  and it fails only if a later change writes a map without coverage. Break it once to watch it
  fail: write the map unconditionally, run it, see it fail, restore. Expected count: 2.

- [ ] **Step 3: the build script.** `build.rs` at the root:

```rust
//! Record the commit cargo-mutants is built from, when its source has `.git`, so that a
//! coverage map says which build wrote it. A `cargo install --git` source has `.git`; a
//! crates.io source does not, and then no commit is recorded.
```

INTENT: run `git rev-parse HEAD` in `CARGO_MANIFEST_DIR`. On success with 40 hex digits, print
`cargo:rustc-env=CARGO_MUTANTS_COMMIT=<sha>`. Otherwise print nothing. Print
`cargo:rerun-if-changed=.git/HEAD`. Never fail the build. The map reads it with
`option_env!("CARGO_MUTANTS_COMMIT")`.

- [ ] **Step 4: implement the writer.**
  - In `coverage/mod.rs`, `SelectionCoverage` keeps each function's mangled name beside its
    extents, and gains `pub(crate) fn functions(&self)`, which yields each function's name, its
    extents by file, and the indexes of the tests that executed it. Split `identity` out of
    `same_test_binaries` (`coverage/mod.rs:453`) as `pub(crate) fn binary_identity(command,
    roots) -> (Option<&str>, &str)`, so the map names a test's binary as the comparison does.
  - In `map.rs`, `pub(crate) fn build_map(inputs: MapInputs<'_>) -> CoverageMap`. `MapInputs`
    is a struct of borrowed run state, so the call site names each input: the collected
    selections, each embedded mutant with its `Plan`, the fallback mutants with their outcomes,
    the report's baseline seconds, timeout, `test_jobs`, concurrent verdict and env-cleared
    executables, the run's `LabOutcome`, the options, the config path, the scratch target
    directory, and a `Tree` of the build dir's unmutated sources. Each function's `path` is the
    innermost `FnItem` whose lines hold its first extent's first line, as `<file>: <path>`. A
    mutant's `description` is `mutant.name(true)` without the `file:line:col: ` prefix. Its plan:
    `Plan::Selected` gives its tests, `Plan::Uncovered` gives `None`, `Plan::FullSuite` gives
    `All`. Task 6 adds killers. `files` holds every file named by an extent or a mutant.
    `env_cleared_executables` strips the scratch target directory where it is a prefix
    (design Measured 9). `arguments` is `shaping_arguments(std::env::args())`. `config_hash` is
    `fnv1a64` of the config file's bytes, when one was loaded.
  - In `schemata/mod.rs` `test_mutants`, keep each `Work` item's `id` and `plan` before
    `test_embedded` consumes the work (`:1159`, `:1189`). After the fallback mutants and before
    `output_dir.finish()` (`:1282`), when coverage was collected, build the `Tree` over the
    workspace packages' sources with the existing `rust_sources` (`:1749`), call `build_map`,
    and write it with `write_map`. A failed write returns the error. A run that collected no
    coverage writes no map.
  - Log one debug event, `schemata.coverage.map.written`, with the path, the counts of
    selections, tests, functions, mutants and files, and the bytes written.

- [ ] **Step 5: watch them pass.** Same command. Expected: 2 passed, 0 `SKIPPED`.

- [ ] **Step 6: commit.**

```
cargo fmt --all && cargo clippy --all-targets --all-features -- -D warnings
git add build.rs
git commit -m 'Write the coverage map at the end of a run that collected coverage' -- build.rs src/schemata/coverage/map.rs src/schemata/coverage/mod.rs src/schemata/mod.rs tests/main.rs .config/nextest.toml
```

---

## Task 6: every killer reaches the map (Batch B)

**Files:** modify `src/process.rs`, `src/output.rs` (`ScenarioOutput`), `src/outcome.rs`
(`PhaseResult`), `src/cargo.rs` (`run_cargo`), `src/schemata/run.rs`, `src/schemata/coverage/map.rs`,
`tests/main.rs`.

- [ ] **Step 1: write the failing integration tests** after Task 5's.

```rust
#[test]
fn coverage_scope_map_gives_each_caught_fallback_mutant_its_first_failing_test_in_schemata_tree() {
    if !llvm_tools_available(
        "coverage_scope_map_gives_each_caught_fallback_mutant_its_first_failing_test_in_schemata_tree",
    ) {
        return;
    }
    let tmp = copy_of_testdata("schemata");
    let map = coverage_scope_json(&coverage_scope_base_map(tmp.path(), &[]));
    let out = tmp.path().join("mutants.out");
    let report = coverage_scope_json(&out.join("schemata.json"));
    let fallback: HashSet<&str> = report["fallback_mutants"]
        .as_array()
        .unwrap()
        .iter()
        .map(|m| m["name"].as_str().unwrap())
        .collect();
    let outcomes = coverage_scope_json(&out.join("outcomes.json"));
    let caught_fallback = outcomes["outcomes"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|o| o["summary"] == "CaughtMutant")
        .filter(|o| {
            o["scenario"]["Mutant"]["name"]
                .as_str()
                .is_some_and(|name| fallback.contains(name))
        })
        .collect_vec();
    assert!(!caught_fallback.is_empty(), "{report:#}");
    for outcome in caught_fallback {
        let name = outcome["scenario"]["Mutant"]["name"].as_str().unwrap();
        let mutant = map["mutants"]
            .as_array()
            .unwrap()
            .iter()
            .find(|m| {
                let start = &m["span"]["start"];
                format!(
                    "{}:{}:{}: {}",
                    m["file"].as_str().unwrap(),
                    start["line"],
                    start["column"],
                    m["description"].as_str().unwrap()
                ) == name
            })
            .unwrap_or_else(|| panic!("{name} in the map"));
        let selection = usize::try_from(mutant["selection"].as_u64().unwrap()).unwrap();
        let plan = coverage_scope_named(
            &mutant["plan"]["tests"],
            &coverage_scope_test_names(&map, selection),
        );
        assert_eq!(plan.len(), 1, "{mutant:#}");
        let log = read_to_string(out.join(outcome["log_path"].as_str().unwrap())).unwrap();
        assert!(
            log.contains(&format!("stopped tests: {} failed", plan[0])),
            "{name}: {plan:?} in\n{log}"
        );
    }
}

#[test]
fn coverage_scope_map_adds_a_confirm_path_killer_to_the_plan_in_test_selection_coverage_killed_child_tree() {
    if !llvm_tools_available(
        "coverage_scope_map_adds_a_confirm_path_killer_to_the_plan_in_test_selection_coverage_killed_child_tree",
    ) {
        return;
    }
    let tmp = copy_of_testdata("test_selection_coverage_killed_child");
    let map = coverage_scope_json(&coverage_scope_base_map(tmp.path(), &[]));
    let triple = map["mutants"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|m| m["description"].as_str().unwrap().contains("triple"))
        .collect_vec();
    assert!(!triple.is_empty(), "{map:#}");
    for mutant in triple {
        // No profile shows `triple` running, since the killed server writes none. The
        // integration test caught each mutant when the full suite confirmed it.
        let selection = usize::try_from(mutant["selection"].as_u64().unwrap()).unwrap();
        let plan = coverage_scope_named(
            &mutant["plan"]["tests"],
            &coverage_scope_test_names(&map, selection),
        );
        assert_eq!(plan, ["server_prints_six_then_is_killed"], "{mutant:#}");
    }
}
```

- [ ] **Step 2: watch them fail.**
  `cargo nextest run --all-features -E 'test(/^coverage_scope_map_(gives|adds)/)'`. Expected: the
  first fails on a fallback plan of `"all"`, the second on a plan of `"none"`. Expected count: 2.

- [ ] **Step 3: implement.**
  - `ScenarioOutput` (`src/output.rs`) gains a private `failed_test: Option<String>` with
    `pub(crate) fn take_failed_test(&mut self) -> Option<String>`. `Process::run`
    (`src/process.rs:96-114`) stores the stopping test's name there when `FailureWatch` fires,
    beside the existing log message. Today the name reaches only the log (design Measured 6).
  - `PhaseResult` (`src/outcome.rs:299`) gains `failed_test: Option<FailedTest>`. Leave it out of
    `PhaseResult`'s `Serialize` impl, so `outcomes.json` and its snapshots do not change.

```rust
/// A test that failed for a mutant: its test binary's target and its name.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub(crate) struct FailedTest {
    /// The test binary's file name without the hash.
    pub target: String,
    pub name: String,
}
```

  - `run_cargo` (`src/cargo.rs`) fills it for a test phase. The name comes from
    `take_failed_test`. When tests were not stopped early, it is the first
    `test <name> ... FAILED` line of the phase's log text that names a known test
    (`fail_fast::result_line`). The target is the program of the last `Running` line the log
    shows before that line, read as `replay.rs` reads `RUNNING`, without the hash.
  - In `run.rs`, the direct replay path knows its command, so it fills the target from the
    command's program. `test_with_plan` (`run.rs:841`) keeps the confirm run's `FailedTest` in a
    new private field of `Attempts`. `Tested::Recorded` carries it to the map builder.
  - `build_map`: a fallback mutant whose outcome is caught gets `Tests([index])` of the test
    whose target and name equal its `FailedTest`, in its package selection. When no test matches,
    or the outcome is missed or a timeout, its plan is `All`. An unviable mutant's plan is
    `None`. A confirm-path killer is added to the embedded mutant's plan; a `None` plan with a
    killer becomes `Tests([killer])`. Give `selection` the index of the selection whose key equals
    the mutant's `cargo test` argv, or `None`.

- [ ] **Step 4: watch them pass.** Same command. Expected: 2 passed, 0 `SKIPPED`.

- [ ] **Step 5: commit.**

```
cargo fmt --all && cargo clippy --all-targets --all-features -- -D warnings
git commit -m 'Give the map each fallback mutant'"'"'s first failing test and each confirm-path killer' -- src/process.rs src/output.rs src/outcome.rs src/cargo.rs src/schemata/run.rs src/schemata/coverage/map.rs tests/main.rs
```

- [ ] **Batch B end:** `df -h /System/Volumes/Data`, then the whole suite. Report counts, the
  `SKIPPED` count, and each RED line.

---

## Task 7: read both sides of the diff (Batch C)

**Files:** create `src/scope/diff.rs`. Modify `src/scope/test_util.rs` (`unified`).

- [ ] **Step 1: write the interface.**

```rust
/// The lines one file's diff changes, read on both sides.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct FileChange {
    /// Its path at the head, or at the base for a deleted file, from the tree root.
    pub path: Utf8PathBuf,
    /// Lines of the base that the diff deletes or replaces, from 1.
    pub base_lines: BTreeSet<usize>,
    /// Lines of the head that the diff inserts, from 1.
    pub head_lines: BTreeSet<usize>,
    /// The patch has no hunks, as for a binary file, a mode change or a rename, so
    /// which lines changed is unknown.
    pub whole_file: bool,
}

/// Every file a diff names, Rust or not, whether or not it holds a mutant.
///
/// `--in-diff` keeps only the head side of `.rs` files that hold a mutant (design
/// Measured 3). This keeps everything, because a deleted line, a test file and a data
/// file can each change what a test checks.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Changes {
    pub files: Vec<FileChange>,
    /* private: the parsed patches, for base_line and base_text */
}
```

`Changes::parse(diff_text: &str) -> Result<Changes, DiffFilterError>`: an unparseable diff is
`DiffFilterError::InvalidDiff`, as for `--in-diff`. `Changes::base_line(&self, path, head_line)
-> Option<usize>`: the base line of a head line, or `None` when the diff inserted it.
`Changes::base_text(&self, path, head_text: Option<&str>) -> Result<String, FullInput>`: the head
text with the diff reversed; a file the diff does not name is its head text; a `.rs` patch with
no hunks is `FullInput::BaseText`. Add `BaseText { file: String }` to `FullInput`.

In `test_util.rs`:

```rust
/// The unified diff from `base` to `head` of one file at `path`, with `a/` and `b/`
/// prefixes, as `git diff` writes it.
pub(crate) fn unified(path: &str, base: &str, head: &str) -> String
```

- [ ] **Step 2: write the failing tests** in `diff.rs`'s `mod test`.

```rust
#[test]
fn changes_read_deleted_base_lines_and_inserted_head_lines_from_each_hunk() {
    let diff = indoc! {"
        --- a/src/lib.rs
        +++ b/src/lib.rs
        @@ -1,4 +1,5 @@
         fn a() {}
        -fn b() {}
        +fn b2() {}
        +fn b3() {}
         fn c() {}
         fn d() {}
    "};
    let changes = Changes::parse(diff).unwrap();
    let file = &changes.files[0];
    assert_eq!(file.path, "src/lib.rs");
    assert_eq!(file.base_lines, BTreeSet::from([2]));
    assert_eq!(file.head_lines, BTreeSet::from([2, 3]));
    assert!(!file.whole_file);
}

#[test]
fn changes_keep_files_that_are_not_rust_and_patches_without_hunks() {
    let diff = indoc! {"
        diff --git a/data/greeting.txt b/data/greeting.txt
        --- a/data/greeting.txt
        +++ b/data/greeting.txt
        @@ -1 +1 @@
        -hello
        +hi
        diff --git a/data/logo.png b/data/logo.png
        index 1111111..2222222 100644
        Binary files a/data/logo.png and b/data/logo.png differ
        diff --git a/src/lib.rs b/src/lib.rs
        --- a/src/lib.rs
        +++ b/src/lib.rs
        @@ -1 +1 @@
        -pub fn a() -> u32 { 1 }
        +pub fn a() -> u32 { 2 }
    "};
    let changes = Changes::parse(diff).unwrap();
    let files = changes
        .files
        .iter()
        .map(|f| (f.path.as_str(), f.whole_file, f.base_lines.len()))
        .collect_vec();
    assert_eq!(
        files,
        [
            ("data/greeting.txt", false, 1),
            ("data/logo.png", true, 0),
            ("src/lib.rs", false, 1),
        ]
    );
}

#[test]
fn base_text_is_the_head_text_with_the_diff_reversed() {
    let base = "fn a() {}\nfn b() {}\nfn c() {}\n";
    let head = "fn a() {}\nfn b2() {}\nfn b3() {}\nfn c() {}\n";
    let changes = Changes::parse(&unified("src/lib.rs", base, head)).unwrap();
    let path = Utf8Path::new("src/lib.rs");
    assert_eq!(changes.base_text(path, Some(head)).unwrap(), base);
    assert_eq!(changes.base_line(path, 4), Some(3));
    assert_eq!(changes.base_line(path, 2), None);
    let deleted = indoc! {"
        diff --git a/src/gone.rs b/src/gone.rs
        deleted file mode 100644
        --- a/src/gone.rs
        +++ /dev/null
        @@ -1,2 +0,0 @@
        -pub fn g() -> u32 { 1 }
        -pub fn h() -> u32 { 2 }
    "};
    let changes = Changes::parse(deleted).unwrap();
    assert_eq!(changes.files[0].path, "src/gone.rs");
    assert_eq!(changes.files[0].base_lines, BTreeSet::from([1, 2]));
    assert_eq!(
        changes.base_text(Utf8Path::new("src/gone.rs"), None).unwrap(),
        "pub fn g() -> u32 { 1 }\npub fn h() -> u32 { 2 }\n"
    );
}
```

The second test runs the binary entry that design Measured 4 read but did not run.

- [ ] **Step 3: watch them fail.** `cargo nextest run --all-features -E 'test(/scope::diff::/)'`.
  Expected count once they compile: 3.

- [ ] **Step 4: implement** with `flickzeug`, as `in_diff.rs` does. Strip an `a/` or `b/`
  prefix. A modified path of `/dev/null` takes the original path. `base_lines` and `head_lines`
  walk each hunk from `old_range().start()` and `new_range().start()`. `base_text` applies
  `Diff::reverse()` with `flickzeug::apply` (design Measured 4). `unified` uses
  `similar::TextDiff::from_lines(base, head).unified_diff().header(…)`.

- [ ] **Step 5: watch them pass.** Expected: 3 passed.

- [ ] **Step 6: commit.**

```
cargo fmt --all && cargo clippy --all-targets --all-features -- -D warnings
git add src/scope/diff.rs
git commit -m 'Read both sides of a diff, every file included' -- src/scope/diff.rs src/scope/mod.rs src/scope/test_util.rs
```

---

## Task 8: map the map's lines onto the base (Batch C)

**Files:** create `src/scope/lines.rs`.

- [ ] **Step 1: write the interface.**

```rust
/// How a file's lines when the map was collected, at C, correspond to its lines at the
/// base B.
///
/// It diffs the line hashes the map recorded against B's lines, so it needs neither
/// the commit C nor `git` (design, Approach).
pub(crate) struct LineMap { /* private */ }
```

`LineMap::new(map_lines: &[String], base_text: &str) -> LineMap`. `map_line(base_line) ->
Option<usize>`: C's line, or `None` for a line inserted or changed since C. `base_line(map_line)
-> Option<usize>`: B's line, or `None` for a line deleted or changed since C.
`changed_base_lines() -> &BTreeSet<usize>`: every B line with no C counterpart, and both B lines
around each deletion, so a span that held a deleted line counts as changed.

- [ ] **Step 2: write the failing test.** This is pure computation, so it pins known values.

```rust
#[test]
fn line_map_pairs_unchanged_lines_across_an_insertion_and_a_deletion() {
    let at_map = line_hashes("a\nb\nc\nd\ne\n");
    let map = LineMap::new(&at_map, "a\nX\nb\nc\ne\n");
    assert_eq!(map.map_line(1), Some(1));
    assert_eq!(map.map_line(2), None);
    assert_eq!(map.map_line(3), Some(2));
    assert_eq!(map.map_line(4), Some(3));
    assert_eq!(map.map_line(5), Some(5));
    assert_eq!(map.base_line(4), None);
    assert_eq!(map.base_line(5), Some(5));
    // The inserted line, and both neighbours of the deleted line `d`.
    assert_eq!(map.changed_base_lines(), &BTreeSet::from([2, 4, 5]));
}
```

- [ ] **Step 3: watch it fail.** `cargo nextest run --all-features -E 'test(/scope::lines::/)'`.
  Expected count: 1.

- [ ] **Step 4: implement** with `similar::capture_diff_slices` over the map's hashes and
  `line_hashes(base_text)`. `similar` is already a dependency (design Measured 12).

- [ ] **Step 5: watch it pass. Step 6: commit.**

```
cargo fmt --all && cargo clippy --all-targets --all-features -- -D warnings
git add src/scope/lines.rs
git commit -m 'Map the coverage map'"'"'s lines onto the base by their hashes' -- src/scope/lines.rs src/scope/mod.rs
```

---

## Task 9: the core resolution rules (Batch C)

**Files:** create `src/scope/resolve.rs`. Modify `src/scope/mod.rs` (`Probed`, `ForeignNames`
stub), `src/scope/tree.rs` (lookups), `src/scope/test_util.rs`.

- [ ] **Step 1: write the interface.**

```rust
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
    /// Lines whose function extents in the map are marked: a macro invocation, a derive,
    /// a derive helper or a field of a derived item.
    Lines { file: Utf8PathBuf, first: usize, last: usize },
}

/// Which rule made a mark, and the item that made it.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Why {
    /// The function's own lines changed.
    Changed,
    /// It names a changed item, perhaps through consts and statics that name it.
    Names(String),
    /// A module-level item changed in its module: a `use`, an inner attribute, an `impl`
    /// header or an unnamed item.
    Module(String),
    /// It calls a changed function, by a path or method name that resolves to it.
    Calls(String),
    /// A changed `macro_rules!` item or invocation.
    Macro(String),
    /// A changed derive or derive helper attribute of this item.
    Derive(String),
    /// It holds a string literal that names a changed file.
    Literal(String),
    /// A new item takes it over, by the shape given (design, Interfaces).
    Displaced(u8),
}
```

```rust
/// What the compiled probes measured about where coverage lands
/// (`docs/work/coverage-scope/design.md`, Measured 15 and 16).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Probed {
    /// Derives whose generated impls have coverage on the `derive` line and on their
    /// helper attributes' lines. A change to any other derive runs every mutant.
    pub derives_on_attribute: &'static [&'static str],
    /// Derives whose generated impls' coverage also spans the item's field and variant
    /// lines. A field change on an item with any other derive runs every mutant.
    pub derives_on_fields: &'static [&'static str],
    /// A `macro_rules!`-generated function's coverage overlaps its invocation.
    pub macro_at_invocation: bool,
    /// It lies inside the `macro_rules!` definition.
    pub macro_at_definition: bool,
}
```

`resolve(base: &Tree, head: &Tree, changes: &Changes, foreign: &ForeignNames, probed: &Probed) ->
Resolution`. In this task `ForeignNames` is a stub with `from_names` and `unknown`; Task 11 fills
it in. Under `#[cfg(test)]`, `Resolution` gains:

```rust
/// Each marked target, as `file: path` or `file:first-last`. Empty when unresolved.
pub(crate) fn marked(&self) -> BTreeSet<String>

/// Why `target` is marked, one entry per rule that marked it, sorted: `changed`,
/// `names LIMIT`, `module use`, `calls src/lib.rs: rate`, `macro getter`, `derive Point`,
/// `literal data/greeting.txt` or `displaced 1`.
pub(crate) fn why(&self, target: &str) -> Vec<String>

/// The kind of the full input, as in `schemata.json`, if the resolution is one.
pub(crate) fn full(&self) -> Option<&'static str>
```

`test_util.rs` gains `resolved(base, head)`, `resolved_with(base, head, foreign)` and
`resolved_probed(base, head, probed)`. Each builds both trees with `tree`, joins `unified` for
every path in either list (an absent file is empty text), parses the diff, and calls `resolve`.
The defaults are `ForeignNames::from_names(["len", "clone", "to_string", "fmt", "drop"])` and
`Probed` with empty lists and both macro flags false.

- [ ] **Step 2: write the failing tests** in `resolve.rs`'s `mod test`.

```rust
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
        pub fn paths() -> usize { PATHS_MAX }
        pub fn budget() -> usize { BUDGET }
        pub fn halved() -> usize { HALF_LINE }
        pub fn untouched() -> usize { 3 }
    "};
    let line_max = base.replace("= 4096;", "= 8192;");
    assert_eq!(
        resolved(&[("src/lib.rs", base)], &[("src/lib.rs", &line_max)]).marked(),
        set(["src/lib.rs: budget", "src/lib.rs: halved", "src/lib.rs: paths"])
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
            "mod tests {\n    #![cfg(any())]\n",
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
    let added_line = "pub fn a() -> u32 {\n    let _ = 0;\n    1\n}\n";
    let resolution = resolved(&[("src/lib.rs", base)], &[("src/lib.rs", added_line)]);
    assert_eq!(resolution.marked(), set(["src/lib.rs: a"]));
}
```

- [ ] **Step 3: watch them fail.** `cargo nextest run --all-features -E 'test(/scope::resolve::/)'`.
  Expected count once they compile: 6.

- [ ] **Step 4: implement.** Doc comment for `resolve`, verbatim:

```rust
/// Resolve every changed line to marks.
///
/// A deleted or replaced base line resolves at the base. An inserted head line resolves
/// at the head, to the item that holds it there, which then maps to the base by its path.
/// A whole new item marks nothing, except through the displacement shapes. A line in no
/// item, such as a comment between items, marks nothing: attributes and doc comments
/// belong to their item.
///
/// The first input no rule resolves stops the resolution, and is returned.
```

INTENT, in `resolve.rs` and `tree.rs`:
- `Tree` gains `item_at(file, line) -> Option<ItemRef>`, the innermost item holding the line.
  A `mod`, `impl` or `trait` holds only its own header lines and attributes; a line inside its
  body that no child item holds is in no item.
- A line in a function marks the function, `Changed`.
- A line in a named item that is not a function (`const`, `static`, `struct`, `enum`, `union`,
  `type`, `trait` header) marks every function whose tokens hold its identifier, `Names`. Read a
  function's identifiers from its token stream with `quote::ToTokens`, so macro bodies count.
- A changed `const`, `static` or `const fn` first extends the name set through every `const`
  and `static` whose initializer names it, to a fixed point.
- A `use`, an inner attribute, an `impl` header, an `extern crate`, a `mod` header or an unnamed
  item (`const _`) marks every function in its module, `Module`. Its module is the innermost
  `mod` block, or the file.
- A head line maps to the base by the path of the item that holds it at the head, through
  `Tree` lookups by path. An item path absent from the base is new.
- `.rs` files only. Task 14 adds the others.
- Visibility `pub(crate)` for the types, private for the helpers. `scope::select` reads
  `Resolution`.

- [ ] **Step 5: watch them pass.** Expected: 6 passed.

- [ ] **Step 6: commit.**

```
cargo fmt --all && cargo clippy --all-targets --all-features -- -D warnings
git add src/scope/resolve.rs
git commit -m 'Resolve changed lines to the functions whose tests they mark' -- src/scope/resolve.rs src/scope/mod.rs src/scope/tree.rs src/scope/test_util.rs
```

- [ ] **Batch C end:** `df -h /System/Volumes/Data`, then the whole suite. Report counts and each
  RED line.

---

## Task 10: macros, derives and `Drop` (Batch D)

**Files:** modify `src/scope/resolve.rs`, `src/scope/mod.rs` (`PROBED`, new `FullInput` kinds).

The tests pass `Probed` values, so they cover every branch the probes can select. Production code
reads only `PROBED`.

- [ ] **Step 1: write `PROBED`** in `src/scope/mod.rs`, with the lists and flags from design
  Measured 15 and 16:

```rust
/// Where coverage landed in the compiled probes of `docs/work/coverage-scope/design.md`,
/// Measured 15 (derives) and 16 (`macro_rules!`). Re-run them before changing this.
pub(crate) const PROBED: Probed = Probed { /* from Measured 15 and 16 */ };
```

Add to `FullInput`: `ChangedDerive`, `ChangedHelperAttribute`, `DerivedField` and `NewDropImpl`,
each `{ file: String, line: usize, item: String }`, and `ItemMacro { file: String, line: usize }`.

- [ ] **Step 2: write the failing tests** in `resolve.rs`'s `mod test`.

```rust
const GETTERS: &str = indoc! {"
    macro_rules! getter {
        ($name:ident, $value:expr) => { pub fn $name() -> u32 { $value } };
    }
    getter!(one, 1);
    getter!(two, 2);
    std::thread_local! { static N: u32 = 1; }
    pub fn plain() -> u32 { 3 }
"};

const AT_INVOCATION: Probed = Probed {
    derives_on_attribute: &[],
    derives_on_fields: &[],
    macro_at_invocation: true,
    macro_at_definition: false,
};
const AT_DEFINITION: Probed = Probed {
    macro_at_invocation: false,
    macro_at_definition: true,
    ..AT_INVOCATION
};
const NOWHERE: Probed = Probed {
    macro_at_definition: false,
    ..AT_DEFINITION
};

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
    assert_eq!(getters_change(row.0, row.1, &AT_INVOCATION).marked(), set(["src/lib.rs:5-5"]));
    assert_eq!(
        getters_change(body.0, body.1, &AT_INVOCATION).marked(),
        set(["src/lib.rs:4-4", "src/lib.rs:5-5"])
    );
    assert_eq!(
        getters_change(foreign.0, foreign.1, &AT_INVOCATION).marked(),
        set(["src/lib.rs:6-6"])
    );
    assert_eq!(getters_change(row.0, row.1, &AT_DEFINITION).marked(), set(["src/lib.rs:1-3"]));
    assert_eq!(getters_change(body.0, body.1, &AT_DEFINITION).marked(), set(["src/lib.rs:1-3"]));
    assert_eq!(
        getters_change(foreign.0, foreign.1, &AT_DEFINITION).full(),
        Some("item_macro")
    );
    for (from, to) in [row, body, foreign] {
        assert_eq!(getters_change(from, to, &NOWHERE).full(), Some("item_macro"), "{to}");
    }
}

const POINT: &str = indoc! {r#"
    #[derive(Debug, Clone, PartialEq)]
    pub struct Point {
        #[serde(rename = "x_pos")]
        pub x: i32,
        pub y: i32,
    }
    pub fn origin() -> Point { Point { x: 0, y: 0 } }
    pub fn unrelated() -> u32 { 1 }
"#};

const ATTRIBUTE_AND_FIELDS: Probed = Probed {
    derives_on_attribute: &["Debug", "Clone", "PartialEq"],
    derives_on_fields: &["Debug", "Clone", "PartialEq"],
    macro_at_invocation: false,
    macro_at_definition: false,
};
const ATTRIBUTE_ONLY: Probed = Probed {
    derives_on_fields: &[],
    ..ATTRIBUTE_AND_FIELDS
};
const NO_DERIVE: Probed = Probed {
    derives_on_attribute: &[],
    ..ATTRIBUTE_ONLY
};

fn point_change(from: &str, to: &str, probed: &Probed) -> Resolution {
    let head = POINT.replacen(from, to, 1);
    assert_ne!(head, POINT, "{from:?} is in POINT");
    resolved_probed(&[("src/lib.rs", POINT)], &[("src/lib.rs", &head)], probed)
}

#[test]
fn a_changed_derive_or_helper_attribute_resolves_by_extent_only_for_a_probed_derive() {
    let derive = ("#[derive(Debug, Clone, PartialEq)]", "#[derive(Debug, Clone)]");
    let helper = ("rename = \"x_pos\"", "rename = \"x\"");
    for probed in [&ATTRIBUTE_AND_FIELDS, &ATTRIBUTE_ONLY] {
        let resolution = point_change(derive.0, derive.1, probed);
        assert_eq!(resolution.marked(), set(["src/lib.rs:1-1"]));
        assert_eq!(resolution.why("src/lib.rs:1-1"), ["derive Point"]);
        assert_eq!(point_change(helper.0, helper.1, probed).marked(), set(["src/lib.rs:3-3"]));
    }
    assert_eq!(point_change(derive.0, derive.1, &NO_DERIVE).full(), Some("changed_derive"));
    assert_eq!(
        point_change(helper.0, helper.1, &NO_DERIVE).full(),
        Some("changed_helper_attribute")
    );
    // A derive the probe did not measure runs full, whatever the others measured.
    assert_eq!(
        point_change(derive.0, "#[derive(Debug, Clone, PartialEq, Getters)]", &ATTRIBUTE_AND_FIELDS)
            .full(),
        Some("changed_derive")
    );
}

#[test]
fn a_changed_field_of_a_derived_item_resolves_by_extent_only_when_the_probe_covers_fields() {
    let field = ("pub y: i32,", "pub y: i64,");
    assert_eq!(
        point_change(field.0, field.1, &ATTRIBUTE_AND_FIELDS).marked(),
        set(["src/lib.rs: origin", "src/lib.rs:5-5"])
    );
    assert_eq!(point_change(field.0, field.1, &ATTRIBUTE_ONLY).full(), Some("derived_field"));
    assert_eq!(point_change(field.0, field.1, &NO_DERIVE).full(), Some("derived_field"));
    let fresh = format!("{POINT}#[derive(Debug)]\npub struct Fresh;\n");
    let resolution = resolved_probed(&[("src/lib.rs", POINT)], &[("src/lib.rs", &fresh)], &NO_DERIVE);
    assert_eq!(resolution.full(), None);
    assert_eq!(resolution.marked(), BTreeSet::new());
}

#[test]
fn a_new_drop_impl_for_a_type_the_base_has_runs_full() {
    let base = "pub struct Guard;\npub fn make() -> Guard { Guard }\n";
    let head = format!("{base}impl Drop for Guard {{\n    fn drop(&mut self) {{}}\n}}\n");
    let resolution = resolved(&[("src/lib.rs", base)], &[("src/lib.rs", &head)]);
    assert_eq!(resolution.full(), Some("new_drop_impl"));
    let fresh =
        format!("{base}pub struct Fresh;\nimpl Drop for Fresh {{\n    fn drop(&mut self) {{}}\n}}\n");
    let resolution = resolved(&[("src/lib.rs", base)], &[("src/lib.rs", &fresh)]);
    assert_eq!(resolution.full(), None);
}
```

- [ ] **Step 3: watch them fail.** Filter `test(/scope::resolve::/)`. Expected count: 10, of which
  the 4 new ones fail.

- [ ] **Step 4: implement.** INTENT:
- **Macros.** A changed `macro_rules!` item resolves to every item-position invocation of its
  name. A changed item-position invocation, or an invocation a changed definition reaches:
  with `macro_at_invocation`, a `Lines` mark over the invocation's lines; with
  `macro_at_definition` and a definition in the tree, a `Lines` mark over the definition's lines.
  With neither available, `ItemMacro`. Both flags give both marks. Why: `Macro(<name>)`.
- **Derives.** A changed base line inside a `derive(…)` list, or a `cfg_attr(…, derive(…))`,
  on an item the head still has, compares the derive names on both sides. Each name added or
  removed must be in `derives_on_attribute`, else `ChangedDerive`. Then the mark is `Lines` over
  the changed line, why `Derive(<item>)`. This rule wins over the named-item rule for that line.
  A derive on an item the base lacks is a new item.
- **Helpers.** A derive helper is any attribute that is not one of the compiler's built-in
  attributes, on an item with a `derive`, or on its fields or variants. Keep the built-in list as
  a `const` with a comment naming the Rust reference's "Built-in attributes index" as its source.
  A changed helper line: when every derive of the item is in `derives_on_attribute`, `Lines` over
  it, why `Derive`. Otherwise `ChangedHelperAttribute`.
- **Fields.** A changed field or variant line of an item with a derive: the named-item rule as
  before, plus, when every derive of the item is in `derives_on_fields`, `Lines` over the line.
  Otherwise `DerivedField`.
- **`Drop`.** A new `impl Drop for T`, where `T` names a type the base has, is `NewDropImpl`.
- Doc comment on the derive rule, verbatim:

```rust
/// A derived impl has no `syn` item, so it is found by where its coverage lands. The
/// probes in the design measured that per derive, and a derive they did not measure
/// runs every mutant when it changes.
```

- [ ] **Step 5: watch them pass.** Expected: 10 passed.

- [ ] **Step 6: commit.**

```
cargo fmt --all && cargo clippy --all-targets --all-features -- -D warnings
git commit -m 'Resolve macros and derives where the probes found their coverage, and run a new Drop impl full' -- src/scope/resolve.rs src/scope/mod.rs
```

---

## Task 11: callers (Batch D)

**Files:** create `src/scope/callers.rs`, `src/scope/foreign.rs`. Modify `src/scope/resolve.rs`.

- [ ] **Step 1: write the interface** in `foreign.rs`:

```rust
/// Method names that code outside the workspace also defines, so a call by that name
/// may reach that code rather than the workspace's.
///
/// Read from a word-bounded `fn <name>` in any dependency's source or in the standard
/// library's source from `rust-src`. Without `rust-src`, every name is ambiguous (design
/// Measured 14).
pub(crate) struct ForeignNames { /* private */ }
```

`ForeignNames::scan(dependency_dirs: Vec<Utf8PathBuf>, std_source: Option<Utf8PathBuf>) ->
ForeignNames`, which records the directories and searches each name once, on first query.
`is_ambiguous(&self, name: &str) -> bool`. `from_names` and `unknown` for tests and for a caller
that already knows. Keep the per-name cache behind a `Mutex`, so the type is `Send + Sync`.

- [ ] **Step 2: write the failing tests.** In `foreign.rs`:

```rust
#[test]
fn foreign_names_find_a_word_bounded_fn_in_dependency_sources() {
    let dir = tempfile::tempdir().unwrap();
    let dep = Utf8Path::from_path(dir.path()).unwrap().to_owned();
    std::fs::create_dir_all(dep.join("src")).unwrap();
    std::fs::write(
        dep.join("src/lib.rs"),
        "impl Meter {\n    pub fn frobnicate(&self) {}\n}\n",
    )
    .unwrap();
    let foreign = ForeignNames::scan(vec![dep.clone()], Some(dep.clone()));
    assert!(foreign.is_ambiguous("frobnicate"));
    assert!(!foreign.is_ambiguous("frob"));
    assert!(!foreign.is_ambiguous("reading"));
    let without_rust_src = ForeignNames::scan(vec![dep.clone()], None);
    assert!(without_rust_src.is_ambiguous("reading"));
}
```

In `resolve.rs`:

```rust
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
        set(["src/lib.rs: rate", "src/lib.rs: total", "src/lib.rs: via_path"])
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
```

- [ ] **Step 3: watch them fail.** Filters `test(/scope::foreign::/)`, expected 1, and
  `test(/scope::resolve::a_(caller|method)/)`, expected 2.

- [ ] **Step 4: implement** in `callers.rs`, called by `resolve` once the changed functions are
  known. One level only: each function marked `Changed` marks its callers, why
  `Calls(<file>: <path>)`. Doc comment, verbatim:

```rust
/// Mark the callers of each changed function that this resolver can name.
///
/// `syn` parses and resolves nothing, so this resolves a call itself, in the caller's
/// module. A call resolves when its path leads to the function through the module tree,
/// `use` items, `self`, `super`, `crate`, `Self`, a type's impls, or a workspace crate's
/// name. A method call resolves when the name is defined once among the package's
/// functions and [`ForeignNames`] does not hold it. Anything else marks nothing: the
/// tests that executed the changed function are marked whatever called it.
```

Follow `use` chains within the workspace to a definition, at most 8 deep. A cycle or a dead end
marks nothing. `ForeignNames::scan`'s directories come from `cargo metadata`: every non-workspace
package's manifest directory. `std_source` is `<sysroot>/lib/rustlib/src/rust/library` when it is
a directory. Task 15 wires them. When `std_source` is `None`, the run reports once, at info, that
method callers are not resolved, and why. `scope.method_callers` records `false`.

- [ ] **Step 5: watch them pass. Step 6: commit.**

```
cargo fmt --all && cargo clippy --all-targets --all-features -- -D warnings
git add src/scope/callers.rs src/scope/foreign.rs
git commit -m 'Mark the callers a resolved path or a unique method name names' -- src/scope/callers.rs src/scope/foreign.rs src/scope/resolve.rs src/scope/mod.rs
```

---

## Task 12: the displacement shapes (Batch D)

**Files:** create `src/scope/displace.rs`. Modify `src/scope/resolve.rs`.

- [ ] **Step 1: write the failing tests** in `resolve.rs`'s `mod test`.

```rust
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
            &format!("impl {ty} {{\n    pub fn name(&self) -> String {{ \"new\".to_owned() }}\n"),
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
fn a_derive_replaced_by_a_manual_impl_is_shape_four_for_a_probed_derive() {
    let base = "#[derive(Debug)]\npub struct P;\n";
    let head = indoc! {r#"
        pub struct P;
        impl std::fmt::Debug for P {
            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result { f.write_str("P") }
        }
    "#};
    let probed = Probed {
        derives_on_attribute: &["Debug"],
        ..NO_DERIVE
    };
    let resolution = resolved_probed(&[("src/lib.rs", base)], &[("src/lib.rs", head)], &probed);
    assert_eq!(resolution.marked(), set(["src/lib.rs:1-1"]));
    assert_eq!(resolution.why("src/lib.rs:1-1"), ["displaced 4"]);
    let unprobed = resolved_probed(&[("src/lib.rs", base)], &[("src/lib.rs", head)], &NO_DERIVE);
    assert_eq!(unprobed.full(), Some("changed_derive"));
}
```

- [ ] **Step 2: watch them fail.** Filter `test(/scope::resolve::a_(new|derive_replaced)/)`.
  Expected: 7 match. The 5 new ones fail. Task 9's `a_new_function_or_comment…` and Task 10's `a_new_drop_impl…` pass.

- [ ] **Step 3: implement** in `displace.rs`, called by `resolve` for each item the head has and
  the base lacks. Doc comment, verbatim:

```rust
/// Mark what a new item takes over with no call site changing (`jast-platform`'s
/// mutation-gate-scope design, decision 2):
///
/// 1. A new fn in `impl Trait for T`, where the workspace's `Trait` has a default of that
///    name: the default.
/// 2. A new inherent fn on `T` named like a method of a workspace trait `T` implements:
///    that method's impl for `T`, or the trait's default.
/// 3. A new item that a glob import would otherwise bring in: the shadowed item. Under a
///    glob from outside the workspace, whose names `syn` cannot list, the functions of
///    the module that name the new item's identifier.
/// 4. A derive replaced by a manual impl of the same trait: the derive's lines, when the
///    probe measured that derive.
///
/// Each marks the tests that executed the target at the map's commit.
```

Shape 4 replaces the derive rule's mark for the same line, so `why` holds only `displaced 4`.
Shape 2 also counts a trait implied by a probed derive; its target is then the derive's lines.

- [ ] **Step 4: watch them pass.** Filter `test(/scope::resolve::/)`. Expected: 17 passed.

- [ ] **Step 5: commit.**

```
cargo fmt --all && cargo clippy --all-targets --all-features -- -D warnings
git add src/scope/displace.rs
git commit -m 'Mark the targets a new item takes over, by the four displacement shapes' -- src/scope/displace.rs src/scope/resolve.rs
```

- [ ] **Batch D end:** `df -h /System/Volumes/Data`, then the whole suite. Report counts and each
  RED line.

---

## Task 13: select against the map (Batch E)

**Files:** create `src/scope/select.rs`. Modify `src/scope/mod.rs` (`Reason`, `Because`, the rest
of `FullInput`).

- [ ] **Step 1: write the interface** in `src/scope/mod.rs`. These serialize into
  `schemata.json` and `--list --json`, so they are verbatim.

```rust
/// Why a mutant was selected: `selection.reason` in `schemata.json`, and
/// `selection_reason` in `--list --json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub(crate) enum Reason {
    /// It is on a line the diff changed.
    InDiff,
    /// It is on a line that differs between the map's tree and the base.
    ChangedSinceMap,
    /// A test in its plan executed `item`, which the diff marked.
    Test {
        test: String,
        item: String,
        because: Because,
    },
    /// A new item takes over `target`, which `test` executed.
    Displaced {
        shape: u8,
        target: String,
        test: String,
    },
    /// Every mutant runs, because of `input`.
    Full { input: FullInput },
}

/// Which rule marked the item a test executed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Because {
    Changed,
    Names,
    Module,
    Literal,
    Macro,
    Derive,
    Calls,
}
```

The order of `Because` is the order a reason prefers when several marks reach one test: the
first variant wins, then the item's name. `FullInput` derives `Serialize` with
`#[serde(tag = "kind", rename_all = "snake_case")]`, and gains `VersionDiffers { map: String }`,
`ArgumentsDiffer { map: Vec<String> }`, `ConfigDiffers`, `LaggedSpan { file: String, line: usize,
item: String }`, `MutantNotInMap { mutant: String }`, `UnnamedPackageFile { file: String }` and
`CompileTimePackage { file: String, package: String }`. `FullInput::kind(&self) -> &'static str`
gives the serialized `kind`.

In `select.rs`:

```rust
/// A mutant at the head, as selection sees it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Candidate {
    pub file: Utf8PathBuf,
    pub span: Span,
    /// Its name without the file and position, as the map records it.
    pub description: String,
}

/// Which candidates run, and why.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Selection {
    /// Each candidate's reason, or `None` for one that does not run.
    Scoped(Vec<Option<Reason>>),
    /// Every candidate runs.
    Full(FullInput),
}
```

`select(candidates: &[Candidate], resolution: &Resolution, changes: &Changes, map: &CoverageMap,
base: &Tree, compile_time: &BTreeSet<Utf8PathBuf>) -> Selection`. Under `#[cfg(test)]`,
`Selection::rendered(&self) -> Vec<Option<String>>` renders each reason as `in_diff`,
`changed_since_map`, `test <test> <item>`, `displaced <shape> <target> <test>` or `full <kind>`,
and `Selection::full(&self) -> Option<&'static str>`.

- [ ] **Step 2: write the failing tests** in `select.rs`'s `mod test`.

```rust
/// The tree at the map: `t0` executes `a` and `b`, and `t1` executes `b` and `c`.
const AT_MAP: &str = indoc! {"
    pub fn a(n: u32) -> u32 {
        n + 1
    }
    pub fn b(n: u32) -> u32 {
        n * 2
    }
    pub fn c(n: u32) -> u32 {
        n - 3
    }
    #[cfg(test)]
    mod tests {
        use super::*;
        #[test]
        fn t0() { assert_eq!(b(a(1)), 4); }
        #[test]
        fn t1() { assert_eq!(c(b(2)), 1); }
    }
"};

const AT_MAP_FUNCTIONS: &[(&str, usize, usize, &[u32])] = &[
    ("a", 1, 3, &[0]),
    ("b", 4, 6, &[0, 1]),
    ("c", 7, 9, &[1]),
    ("tests::t0", 13, 14, &[0]),
    ("tests::t1", 15, 16, &[1]),
];

/// A map of `src/lib.rs` as `text`, with one selection of tests `t0` and `t1` of the
/// library `p`, `functions` as (path, first line, last line, tests), and `mutants` as
/// (line, column, description, plan tests).
fn map_of(
    text: &str,
    functions: &[(&str, usize, usize, &[u32])],
    mutants: &[(usize, usize, &str, &[u32])],
) -> CoverageMap {
    let test = |name: &str| MapTest {
        package_dir: None,
        target: "p".to_owned(),
        name: Some(format!("tests::{name}")),
        seconds: 0.1,
        result: Isolated::Passed,
    };
    let mut map = CoverageMap::empty();
    map.files.insert(
        "src/lib.rs".to_owned(),
        MappedFile {
            lines: line_hashes(text),
        },
    );
    map.selections.push(MapSelection {
        key: vec!["cargo".to_owned(), "test".to_owned()],
        tests: vec![test("t0"), test("t1")],
        functions: functions
            .iter()
            .map(|(path, first, last, tests)| MapFunction {
                name: format!("mangled_{path}"),
                extents: vec![MapExtent {
                    file: "src/lib.rs".to_owned(),
                    span: Span::quad(*first, 1, *last, 2),
                }],
                path: Some(format!("src/lib.rs: {path}")),
                tests: tests.to_vec(),
            })
            .collect(),
    });
    map.mutants = mutants
        .iter()
        .map(|(line, column, description, plan)| MapMutant {
            file: "src/lib.rs".to_owned(),
            span: Span::quad(*line, *column, *line, column + 1),
            description: (*description).to_owned(),
            selection: Some(0),
            plan: MapPlan::Tests(plan.to_vec()),
        })
        .collect();
    map
}

/// Select among `candidates`, as (line, column, description) in `src/lib.rs` at the
/// head, for the change from `base` to `head`, against `map`.
fn selected(
    map: &CoverageMap,
    base: &[(&str, &str)],
    head: &[(&str, &str)],
    compile_time: &[&str],
    candidates: &[(usize, usize, &str)],
) -> Selection {
    let base_tree = tree(base);
    let head_tree = tree(head);
    let paths: BTreeSet<&str> = base.iter().chain(head).map(|(path, _)| *path).collect();
    let text = |files: &[(&str, &str)], path: &str| {
        files
            .iter()
            .find(|(p, _)| *p == path)
            .map_or("", |(_, t)| *t)
            .to_owned()
    };
    let diff: String = paths
        .iter()
        .map(|path| unified(path, &text(base, path), &text(head, path)))
        .collect();
    let changes = Changes::parse(&diff).unwrap();
    let probed = Probed {
        derives_on_attribute: &[],
        derives_on_fields: &[],
        macro_at_invocation: false,
        macro_at_definition: false,
    };
    let resolution = resolve(
        &base_tree,
        &head_tree,
        &changes,
        &ForeignNames::from_names(["len"]),
        &probed,
    );
    let candidates = candidates
        .iter()
        .map(|(line, column, description)| Candidate {
            file: "src/lib.rs".into(),
            span: Span::quad(*line, *column, *line, column + 1),
            description: (*description).to_owned(),
        })
        .collect_vec();
    let compile_time = compile_time.iter().map(Utf8PathBuf::from).collect();
    select(&candidates, &resolution, &changes, map, &base_tree, &compile_time)
}

const A: (usize, usize, &str) = (2, 7, "replace + with - in a");
const B: (usize, usize, &str) = (5, 7, "replace * with + in b");
const C: (usize, usize, &str) = (8, 7, "replace - with + in c");

fn at_map_mutants() -> CoverageMap {
    map_of(
        AT_MAP,
        AT_MAP_FUNCTIONS,
        &[(A.0, A.1, A.2, &[0]), (B.0, B.1, B.2, &[0, 1]), (C.0, C.1, C.2, &[1])],
    )
}

#[test]
fn a_changed_function_selects_the_mutants_whose_plans_hold_a_test_that_executed_it() {
    let head = AT_MAP.replace("n + 1", "n + 10");
    let selection = selected(
        &at_map_mutants(),
        &[("src/lib.rs", AT_MAP)],
        &[("src/lib.rs", &head)],
        &[],
        &[A, B, C],
    );
    assert_eq!(
        selection.rendered(),
        [
            Some("in_diff".to_owned()),
            Some("test p::tests::t0 src/lib.rs: a".to_owned()),
            None,
        ]
    );
}

#[test]
fn mutants_with_equal_descriptions_bind_to_their_own_plans_by_position() {
    let leads = indoc! {"
        pub fn lead(n: u32) -> u32 {
            let m = n - 1;
            m - 1
        }
        pub fn d(n: u32) -> u32 {
            n
        }
        #[cfg(test)]
        mod tests {
            use super::*;
            #[test]
            fn t0() { assert_eq!(lead(3), 1); }
            #[test]
            fn t1() { assert_eq!(lead(d(2)), 0); }
        }
    "};
    let description = "replace - with + in lead";
    let map = map_of(
        leads,
        &[
            ("lead", 1, 4, &[0, 1]),
            ("d", 5, 7, &[1]),
            ("tests::t0", 11, 12, &[0]),
            ("tests::t1", 13, 14, &[1]),
        ],
        &[(2, 15, description, &[0]), (3, 7, description, &[1])],
    );
    // A new function above both shifts them down a line. The change to `d` marks `t1`.
    let head = format!("pub fn z() {{}}\n{}", leads.replace("    n\n", "    n + 0\n"));
    let selection = selected(
        &map,
        &[("src/lib.rs", leads)],
        &[("src/lib.rs", &head)],
        &[],
        &[(3, 15, description), (4, 7, description)],
    );
    assert_eq!(
        selection.rendered(),
        [None, Some("test p::tests::t1 src/lib.rs: d".to_owned())]
    );
}

#[test]
fn a_function_changed_both_since_the_map_and_on_the_branch_runs_every_mutant() {
    let base = AT_MAP.replace("n * 2", "n * 3");
    let head = base.replace("n * 3", "n * 4");
    let selection = selected(
        &at_map_mutants(),
        &[("src/lib.rs", &base)],
        &[("src/lib.rs", &head)],
        &[],
        &[A, B, C],
    );
    assert_eq!(selection.full(), Some("lagged_span"));
}

#[test]
fn a_mutant_on_a_line_changed_since_the_map_is_selected() {
    let base = AT_MAP.replace("n - 3", "n - 4");
    let head = base.replace("n + 1", "n + 10");
    let selection = selected(
        &at_map_mutants(),
        &[("src/lib.rs", &base)],
        &[("src/lib.rs", &head)],
        &[],
        &[A, B, (C.0, C.1, "replace - with + in c")],
    );
    assert_eq!(
        selection.rendered(),
        [
            Some("in_diff".to_owned()),
            Some("test p::tests::t0 src/lib.rs: a".to_owned()),
            Some("changed_since_map".to_owned()),
        ]
    );
}

#[test]
fn a_mutant_the_map_does_not_hold_runs_every_mutant() {
    let head = AT_MAP.replace("n + 1", "n + 10");
    let selection = selected(
        &at_map_mutants(),
        &[("src/lib.rs", AT_MAP)],
        &[("src/lib.rs", &head)],
        &[],
        &[A, B, (C.0, C.1, "replace - with / in c")],
    );
    assert_eq!(selection.full(), Some("mutant_not_in_map"));
}

#[test]
fn a_change_in_a_compile_time_package_runs_every_mutant_and_in_another_package_selects_nothing() {
    let macros = "pub fn m() -> u32 { 1 }\n";
    let changed = "pub fn m() -> u32 { 2 }\n";
    let base = [("src/lib.rs", AT_MAP), ("macros/src/lib.rs", macros)];
    let head = [("src/lib.rs", AT_MAP), ("macros/src/lib.rs", changed)];
    let compile_time = selected(&at_map_mutants(), &base, &head, &["macros"], &[A, B, C]);
    assert_eq!(compile_time.full(), Some("compile_time_package"));
    let other = selected(&at_map_mutants(), &base, &head, &[], &[A, B, C]);
    assert_eq!(other.rendered(), [None, None, None]);
}
```

- [ ] **Step 3: watch them fail.** Filter `test(/scope::select::/)`. Expected count: 6.

- [ ] **Step 4: implement** `select`. Doc comment, verbatim:

```rust
/// Select the candidates the change can affect.
///
/// A candidate on a changed head line is `in_diff`. Otherwise its line maps to the base
/// through the diff, then to the map's tree through the line hashes. A line with no
/// counterpart is `changed_since_map`. A candidate whose position and description match
/// no mutant of the map runs every mutant: an ordinal or a name alone would bind an
/// equal mutant's plan.
///
/// Each mark becomes the map's functions: by path, or by extents that overlap its lines,
/// mapped to the base. Their tests select every mutant whose plan holds one. A marked
/// function or test whose lines at the base hold a line changed since the map runs
/// every mutant, because a change since the map may have strengthened it and the branch
/// may undo that.
```

INTENT: build one `LineMap` per file in `map.files`, from `base`'s text. A `Function` mark finds
the map's functions whose `path` equals `<file>: <path>`; with none, those whose extents overlap
the function's base lines mapped to the map's lines. A `Lines` mark finds those whose extents
overlap its lines. A marked test's function at the base is found by its crate path in the crate
its target names; one not found is a lagged span. A `MapPlan::All` mutant is selected by any
marked test of its selection, or of any selection when `selection` is `None`. A `MapPlan::None`
mutant is never selected by a test. Hunks: a changed file under a package directory in
`compile_time`, or in a build-script target's files, that no file of the map shares a package
with, is `CompileTimePackage`. A changed file in a package that the map does not name and
that is not compile-time is ignored. Each `Displaced` mark gives a `Displaced` reason.

- [ ] **Step 5: watch them pass. Step 6: commit.**

```
cargo fmt --all && cargo clippy --all-targets --all-features -- -D warnings
git add src/scope/select.rs
git commit -m 'Select the mutants whose plans hold a marked test, and run every mutant on a lagged span' -- src/scope/select.rs src/scope/mod.rs
```

---

## Task 14: non-Rust files through string literals (Batch E)

**Files:** create `src/scope/literals.rs`. Modify `src/schemata/reads.rs`, `src/scope/resolve.rs`.

- [ ] **Step 1: write the failing tests** in `resolve.rs`'s `mod test`.

```rust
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
fn a_changed_file_no_literal_names_runs_full_inside_a_package_and_marks_nothing_outside() {
    let lib = "pub fn a() -> u32 { 1 }\n";
    let inside = resolved(
        &[("p/src/lib.rs", lib), ("p/data/unnamed.txt", "1\n")],
        &[("p/src/lib.rs", lib), ("p/data/unnamed.txt", "2\n")],
    );
    assert_eq!(inside.full(), Some("unnamed_package_file"));
    let outside = resolved(
        &[("p/src/lib.rs", lib), ("docs/notes.md", "1\n")],
        &[("p/src/lib.rs", lib), ("docs/notes.md", "2\n")],
    );
    assert_eq!(outside.full(), None);
    assert_eq!(outside.marked(), BTreeSet::new());
}
```

- [ ] **Step 2: watch them fail.** Filter `test(/scope::resolve::a_(literal|changed_file)/)`.
  Expected count: 2.

- [ ] **Step 3: implement.** In `reads.rs`, `string_literals` returns each literal with its line.
  `named_files` keeps its behaviour and its tests. In `literals.rs`, generalize it (design
  Measured 10): a literal names a changed path when, joined to the literal's file's directory,
  its package directory or the tree root, it equals the path or a directory that holds it. The
  literal's line resolves through `Tree::item_at`, as a changed line would, why `Literal(<path>)`.
  A changed non-Rust path that no literal names: `UnnamedPackageFile` when `Tree::package_of`
  finds a package, nothing when it does not. A `whole_file` change counts as changed. Doc
  comment on the module, verbatim:

```rust
//! Resolve a changed file that isn't Rust to the code that names it in a string literal,
//! such as `include_str!("../data/x.txt")` or `concat!(env!("CARGO_MANIFEST_DIR"),
//! "/tests/fixture")`.
//!
//! A test may build a path from pieces no literal shows. So a changed file inside a
//! package that no literal names runs every mutant, and one outside every package marks
//! nothing.
```

- [ ] **Step 4: watch them pass. Step 5: commit.**

```
cargo fmt --all && cargo clippy --all-targets --all-features -- -D warnings
git add src/scope/literals.rs
git commit -m 'Resolve a changed non-Rust file through the literals that name it' -- src/scope/literals.rs src/schemata/reads.rs src/scope/resolve.rs src/scope/mod.rs
```

---

## Task 15: `--base-coverage`, and the reasons on record (Batch E)

**Files:** create `testdata/coverage_scope/`. Modify `src/main.rs`, `src/list.rs`,
`src/scope/mod.rs`, `src/schemata/mod.rs`, `src/schemata/run.rs`, `tests/main.rs`.

- [ ] **Step 1: write the testdata tree.** `copy_of_testdata` renames every `Cargo_test.toml`.

`testdata/coverage_scope/Cargo_test.toml`:

```toml
# A workspace for `--base-coverage`, which selects the mutants a diff can affect from a
# coverage map of an earlier run.
#
# `app` calls `util` across packages. In `app`, `pack`'s test reaches `kind` in another
# file, so a change to `pack` selects `kind`'s mutants. `add` has one test, so dropping
# that test's call and assertion leaves `add`'s mutants missed. `LIMIT` is a const whose
# mutants each take their own build, and only `tests/zz_limit.rs` catches them.
# `breaks_when_asked` fails when `COVERAGE_SCOPE_BREAK` is set, and it runs before
# `zz_limit`, because the library's unit tests run first. `greeting` reads a text file.

[workspace]
members = ["app", "util"]
resolver = "2"
```

`testdata/coverage_scope/util/Cargo_test.toml`:

```toml
[package]
name = "coverage-scope-util"
version = "0.0.0"
edition = "2021"
publish = false

[lib]
doctest = false
```

`testdata/coverage_scope/util/src/lib.rs`:

```rust
//! A dependency of `app` in the same workspace.

/// Doubles `n`. Only `app`'s tests execute it.
pub fn rate(n: u32) -> u32 {
    n * 2
}
```

`testdata/coverage_scope/app/Cargo_test.toml`:

```toml
[package]
name = "coverage-scope-app"
version = "0.0.0"
edition = "2021"
publish = false

[lib]
doctest = false

[dependencies]
coverage-scope-util = { path = "../util" }
```

`testdata/coverage_scope/app/src/lib.rs`:

```rust
//! Functions whose tests reach across files, packages and a text file.

pub mod kinds;
pub mod pack;

/// A limit whose mutants can't be embedded in a schema.
pub const LIMIT: u32 = 5 + 5;

/// True if `n` is under [`LIMIT`].
pub fn under_limit(n: u32) -> bool {
    n < LIMIT
}

/// Tested by exactly one test.
pub fn add(a: u32, b: u32) -> u32 {
    a + b
}

/// Calls into another package.
pub fn total(n: u32) -> u32 {
    coverage_scope_util::rate(n) + 1
}

/// Reads a text file at compile time.
pub fn greeting() -> &'static str {
    include_str!("../data/greeting.txt").trim()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn add_small_numbers() {
        assert_eq!(add(2, 3), 5);
    }

    #[test]
    fn total_doubles_and_adds_one() {
        assert_eq!(total(4), 9);
    }

    #[test]
    fn greeting_is_hello() {
        assert_eq!(greeting(), "hello");
    }

    #[test]
    fn breaks_when_asked() {
        assert!(std::env::var_os("COVERAGE_SCOPE_BREAK").is_none());
    }
}
```

`testdata/coverage_scope/app/src/kinds.rs`:

```rust
//! A function whose only test is in another file.

/// The kind of `n`, one of three.
pub fn kind(n: u32) -> u32 {
    n % 3
}
```

`testdata/coverage_scope/app/src/pack.rs`:

```rust
//! Packs a number with its kind.

use crate::kinds::kind;

/// `n`'s kind, offset by ten.
pub fn pack(n: u32) -> u32 {
    kind(n) + 10
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pack_offsets_the_kind() {
        assert_eq!(pack(4), 11);
        assert_eq!(pack(5), 12);
    }
}
```

`testdata/coverage_scope/app/tests/zz_limit.rs`:

```rust
//! The only test of `LIMIT`'s value. Its binary runs after the library's unit tests.

use coverage_scope_app::under_limit;

#[test]
fn nine_is_under_the_limit_and_ten_is_not() {
    assert!(under_limit(9));
    assert!(!under_limit(10));
}
```

`testdata/coverage_scope/app/data/greeting.txt` holds `hello` and a newline.

- [ ] **Step 2: write the failing tests** in `tests/main.rs`, after Task 6's.

```rust
/// Apply `edits`, each `from` replaced once by `to`, to `file` of the copy `tree`, and
/// return the unified diff of the whole change to that file.
fn coverage_scope_edit(tree: &Path, file: &str, edits: &[(&str, &str)]) -> String {
    let path = tree.join(file);
    let before = read_to_string(&path).unwrap();
    let mut after = before.clone();
    for (from, to) in edits {
        assert_eq!(after.matches(from).count(), 1, "{from:?} once in {file}");
        after = after.replacen(from, to, 1);
    }
    write(&path, &after).unwrap();
    TextDiff::from_lines(&before, &after)
        .unified_diff()
        .header(&format!("a/{file}"), &format!("b/{file}"))
        .to_string()
}

/// Write `diffs` to one diff file beside the copy `tree`'s packages, and return its path.
fn coverage_scope_diff(tree: &Path, diffs: &[String]) -> std::path::PathBuf {
    let path = tree.join("branch.diff");
    write(&path, diffs.concat()).unwrap();
    path
}

/// `cargo mutants` on the copy `tree`, scoped by `diff` against `map`.
fn coverage_scope_run(tree: &Path, diff: &Path, map: &Path) -> assert_cmd::Command {
    let mut command = run();
    command
        .args(["mutants", "-d"])
        .arg(tree)
        .args(COVERAGE_SCOPE_ARGS)
        .arg("--in-diff")
        .arg(diff)
        .arg("--base-coverage")
        .arg(map)
        .timeout(std::time::Duration::from_secs(600));
    command
}

#[test]
fn base_coverage_requires_in_diff() {
    let tmp = copy_of_testdata("small_well_tested");
    run()
        .args(["mutants", "--list", "--base-coverage", "coverage.json", "-d"])
        .arg(tmp.path())
        .assert()
        .failure()
        .stderr(contains("--in-diff"));
}

#[test]
fn base_coverage_refuses_a_map_of_another_version_in_small_well_tested_tree() {
    let tmp = copy_of_testdata("small_well_tested");
    let map = tmp.path().join("coverage-base.json");
    write(&map, r#"{"version": 99}"#).unwrap();
    let diff = tmp.path().join("branch.diff");
    write(&diff, "").unwrap();
    run()
        .args(["mutants", "--list", "-d"])
        .arg(tmp.path())
        .arg("--in-diff")
        .arg(&diff)
        .arg("--base-coverage")
        .arg(&map)
        .assert()
        .code(1)
        .stderr(contains("version 99").and(contains("version 1")));
}

#[test]
fn coverage_scope_list_selects_across_files_and_packages_in_coverage_scope_tree() {
    if !llvm_tools_available(
        "coverage_scope_list_selects_across_files_and_packages_in_coverage_scope_tree",
    ) {
        return;
    }
    let tmp = copy_of_testdata("coverage_scope");
    let map = coverage_scope_base_map(tmp.path(), &[]);
    // Both edits keep the behaviour, so the tests that executed each still pass.
    let diff = coverage_scope_diff(
        tmp.path(),
        &[
            coverage_scope_edit(tmp.path(), "app/src/pack.rs", &[("kind(n) + 10", "10 + kind(n)")]),
            coverage_scope_edit(tmp.path(), "util/src/lib.rs", &[("n * 2", "2 * n")]),
        ],
    );
    let output = coverage_scope_run(tmp.path(), &diff, &map)
        .args(["--list", "--json"])
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let listed: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    let listed = listed.as_array().unwrap();
    // `kind` is in a file the diff doesn't touch. The changed `pack`'s test executed it.
    let kinds = listed
        .iter()
        .filter(|m| m["file"] == "app/src/kinds.rs")
        .collect_vec();
    assert!(!kinds.is_empty(), "{listed:#?}");
    for mutant in kinds {
        let reason = &mutant["selection_reason"];
        assert_eq!(reason["kind"], "test", "{mutant:#}");
        assert_eq!(reason["item"], "app/src/pack.rs: pack", "{mutant:#}");
    }
    // `total`'s test executed `rate`, which changed in another package.
    assert!(
        listed.iter().any(|m| m["file"] == "app/src/lib.rs"
            && m["name"].as_str().unwrap().contains("in total")
            && m["selection_reason"]["item"] == "util/src/lib.rs: rate"),
        "{listed:#?}"
    );
    // `add`'s only test executed neither change.
    assert!(
        listed
            .iter()
            .all(|m| !m["name"].as_str().unwrap().contains("in add")),
        "{listed:#?}"
    );
}

#[test]
fn coverage_scope_run_reports_a_survivor_when_a_test_drops_its_call_and_assertion_in_coverage_scope_tree() {
    if !llvm_tools_available(
        "coverage_scope_run_reports_a_survivor_when_a_test_drops_its_call_and_assertion_in_coverage_scope_tree",
    ) {
        return;
    }
    let tmp = copy_of_testdata("coverage_scope");
    let map = coverage_scope_base_map(tmp.path(), &[]);
    // At the head the test no longer executes `add`, so only coverage from the map
    // links them.
    let diff = coverage_scope_diff(
        tmp.path(),
        &[coverage_scope_edit(
            tmp.path(),
            "app/src/lib.rs",
            &[("assert_eq!(add(2, 3), 5);", "")],
        )],
    );
    coverage_scope_run(tmp.path(), &diff, &map).assert().code(2);
    let out = tmp.path().join("mutants.out");
    let missed = read_to_string(out.join("missed.txt")).unwrap();
    assert!(
        missed.lines().any(|line| line.contains(" in add")),
        "{missed}"
    );
    let report = coverage_scope_json(&out.join("schemata.json"));
    assert_eq!(report["scope"]["mode"], "scoped", "{report:#}");
    for test in report["mutant_tests"].as_array().unwrap() {
        assert!(
            test["selection"]["reason"]["kind"].is_string(),
            "{test:#}"
        );
    }
}
```

- [ ] **Step 3: watch them fail.** Filter
  `test(/^(base_coverage_|coverage_scope_(list|run_reports))/)`. Expected count: 4. The two
  `base_coverage_` tests fail on the unknown flag.

- [ ] **Step 4: implement.**
  - `Args` in `src/main.rs` gains `--base-coverage <FILE>`, `requires = "in_diff"`, under the
    `Filters` heading. Its help: `Select the mutants the --in-diff diff can affect, from the
    coverage map a run with coverage wrote to mutants.out/coverage.json.`
  - In `main.rs` at `:656`, when `--base-coverage` is given, call
    `scope::scope_mutants(mutants, &args, &workspace, &options)` in place of `diff_filter_file`.
    It reads the map first: an unreadable map or another version is an error, exit 1. Then the
    diff, the trees and the selection. It returns the selected mutants and a `ScopeRecord`:
    each selected mutant's `Reason` keyed by `mutant.name(true)`, the mode, the full input if
    any, and whether method callers were resolved.
  - `scope_mutants` compares the map's `cargo_mutants_version`, `arguments` and `config_hash`
    with today's first, giving `VersionDiffers`, `ArgumentsDiffer` and `ConfigDiffers`. It builds
    the base tree over the workspace packages that hold a file of `map.files`, each file's base
    text from `Changes::base_text`. The head tree is the same packages read from disk. Crate roots
    and package directories come from the workspace's `cargo metadata`; compile-time packages
    from `compile_time_packages` (`schemata/mod.rs:1706`) as directories. `ForeignNames::scan`
    gets every non-workspace package's directory and `rust-src` when present.
  - A `Full` selection keeps every mutant, prints one warning line naming the input, and gives
    each mutant `Reason::Full`.
  - `--list --json` adds `selection_reason` to each entry when a `ScopeRecord` exists. Text
    `--list` is unchanged.
  - `schemata::test_mutants` takes the `ScopeRecord` as an `Option`. `MutantSelection`
    (`run.rs:83`) gains `reason: Option<Reason>`, skipped when `None`. `FallbackMutant` gains
    `selection_reason`. `Report` gains `scope`: the map path, `mode`, `full_input`, the count of
    selected mutants by reason kind, and `method_callers`.
  - One debug event, `scope.select.done`, with the mode, the counts by reason kind, the number of
    marks and marked tests, and the seconds taken. One trace event per selected mutant,
    `scope.selected`, with its name and reason.

- [ ] **Step 5: watch them pass.** Same filter. Expected: 4 passed, 0 `SKIPPED`.

- [ ] **Step 6: commit.**

```
cargo fmt --all && cargo clippy --all-targets --all-features -- -D warnings
git add testdata/coverage_scope
git commit -m 'Add --base-coverage, which selects the mutants a diff can affect and records why' -- src/main.rs src/list.rs src/scope/mod.rs src/schemata/mod.rs src/schemata/run.rs tests/main.rs testdata/coverage_scope
```

- [ ] **Batch E end:** `df -h /System/Volumes/Data`, then the whole suite. Report counts, the
  `SKIPPED` count, and each RED line.

---

## Task 16: front-half step (a), the concurrent verdict and the env-cleared list (Batch F)

**Files:** modify `src/schemata/mod.rs`, `src/schemata/plan.rs` (`FallbackReason`),
`tests/main.rs`.

- [ ] **Step 1: write the failing tests.**

```rust
/// The `schemata.json` of the last run in the copy `tree`.
fn coverage_scope_report(tree: &Path) -> serde_json::Value {
    coverage_scope_json(&tree.join("mutants.out/schemata.json"))
}

#[test]
fn coverage_scope_run_takes_the_concurrent_baseline_verdict_from_the_map_in_coverage_scope_tree() {
    if !llvm_tools_available(
        "coverage_scope_run_takes_the_concurrent_baseline_verdict_from_the_map_in_coverage_scope_tree",
    ) {
        return;
    }
    let tmp = copy_of_testdata("coverage_scope");
    let map = coverage_scope_base_map(tmp.path(), &["-j2"]);
    let diff = coverage_scope_diff(
        tmp.path(),
        &[coverage_scope_edit(tmp.path(), "app/src/pack.rs", &[("kind(n) + 10", "10 + kind(n)")])],
    );
    let mut base = coverage_scope_json(&map);
    for (verdict, jobs) in [(false, 1), (true, 2)] {
        base["concurrent_baseline_passed"] = json!(verdict);
        write(&map, base.to_string()).unwrap();
        coverage_scope_run(tmp.path(), &diff, &map)
            .arg("-j2")
            .assert()
            .code(0);
        let report = coverage_scope_report(tmp.path());
        assert_eq!(report["test_jobs"], jobs, "{report:#}");
        assert_eq!(report["jobs_probe"], json!([]), "{report:#}");
        assert_eq!(
            report["scope"]["front_half"]["concurrent_baseline"],
            "from_map",
            "{report:#}"
        );
    }
}

#[test]
fn coverage_scope_run_retests_missed_mutants_classically_when_an_env_cleared_executable_appears_in_schemata_env_cleared_tree() {
    if !llvm_tools_available(
        "coverage_scope_run_retests_missed_mutants_classically_when_an_env_cleared_executable_appears_in_schemata_env_cleared_tree",
    ) {
        return;
    }
    let tmp = copy_of_testdata("schemata_env_cleared");
    let map = coverage_scope_base_map(tmp.path(), &[]);
    let mut base = coverage_scope_json(&map);
    let executables = base["env_cleared_executables"].as_array().unwrap();
    assert!(!executables.is_empty(), "{base:#}");
    assert!(
        executables
            .iter()
            .all(|exe| Path::new(exe.as_str().unwrap()).is_relative()),
        "{base:#}"
    );
    // A map that doesn't know the executable, so it first appears among the mutants.
    base["env_cleared_executables"] = json!([]);
    write(&map, base.to_string()).unwrap();
    let diff = coverage_scope_diff(
        tmp.path(),
        &[coverage_scope_edit(
            tmp.path(),
            "src/main.rs",
            &[("format!(\"Hello, {name}!\")", "format!(\"Hello, {}!\", name)")],
        )],
    );
    coverage_scope_run(tmp.path(), &diff, &map).assert().code(0);
    let report = coverage_scope_report(tmp.path());
    assert!(
        report["fallback_mutants"]
            .as_array()
            .unwrap()
            .iter()
            .any(|m| m["reason"] == "environment_cleared_during_mutants"),
        "{report:#}"
    );
}
```

- [ ] **Step 2: watch them fail.** Filter `test(/^coverage_scope_run_(takes|retests)/)`. Expected:
  the first fails on `test_jobs` or `jobs_probe`, the second on exit 2. Count: 2.

- [ ] **Step 3: implement.** In `schemata::test_mutants`, with a `ScopeRecord` and a map whose
  `concurrent_baseline_passed` is not `null`: skip `concurrent_baseline` and `probe_jobs`
  (`:1024-1056`). `test_jobs` is `--jobs` clamped as today, or the map's `test_jobs` without
  `--jobs`, and 1 when the map's verdict is false. The env-cleared list (`:1077`) is the map's,
  joined to this run's scratch target directory, plus any the baseline markers record. After the
  mutants (`:1227`), a new executable sends every embedded mutant reported missed to the classic
  path with `FallbackReason::EnvironmentClearedDuringMutants`, before its outcome is recorded.
  Today it only warns. `scope.front_half.concurrent_baseline` is `from_map` or `run`. Outside a
  scoped run nothing changes.

- [ ] **Step 4: watch them pass. Step 5: commit.**

```
cargo fmt --all && cargo clippy --all-targets --all-features -- -D warnings
git commit -m 'Take the concurrent verdict and the env-cleared list from the map in a scoped run' -- src/schemata/mod.rs src/schemata/plan.rs tests/main.rs
```

---

## Task 17: front-half step (b), the narrowed and lazy baselines (Batch F)

**Files:** modify `src/schemata/mod.rs`, `src/schemata/run.rs`, `src/lab.rs`,
`src/timeouts.rs`, `tests/main.rs`.

- [ ] **Step 1: write the failing tests.**

```rust
#[test]
fn coverage_scope_run_baselines_only_plan_tests_and_times_out_on_the_larger_baseline_in_coverage_scope_tree() {
    if !llvm_tools_available(
        "coverage_scope_run_baselines_only_plan_tests_and_times_out_on_the_larger_baseline_in_coverage_scope_tree",
    ) {
        return;
    }
    let tmp = copy_of_testdata("coverage_scope");
    let map = coverage_scope_base_map(tmp.path(), &[]);
    let mut base = coverage_scope_json(&map);
    let all_tests: usize = base["selections"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| s["tests"].as_array().unwrap().len())
        .sum();
    base["baseline_test_seconds"] = json!(100.0);
    write(&map, base.to_string()).unwrap();
    let diff = coverage_scope_diff(
        tmp.path(),
        &[coverage_scope_edit(tmp.path(), "app/src/pack.rs", &[("kind(n) + 10", "10 + kind(n)")])],
    );
    coverage_scope_run(tmp.path(), &diff, &map).assert().code(0);
    let report = coverage_scope_report(tmp.path());
    let narrowed = report["scope"]["front_half"]["baseline_tests"].as_u64().unwrap();
    assert!(
        narrowed >= 1 && usize::try_from(narrowed).unwrap() < all_tests,
        "{narrowed} of {all_tests}"
    );
    // The default multiplier is 5, so the map's 100 s baseline gives at least 500 s.
    assert!(
        report["test_timeout_seconds"].as_f64().unwrap() >= 500.0,
        "{report:#}"
    );
}

#[test]
fn coverage_scope_run_refuses_when_a_killer_outside_the_narrowed_baseline_fails_unmutated_in_coverage_scope_tree() {
    if !llvm_tools_available(
        "coverage_scope_run_refuses_when_a_killer_outside_the_narrowed_baseline_fails_unmutated_in_coverage_scope_tree",
    ) {
        return;
    }
    let tmp = copy_of_testdata("coverage_scope");
    let map = coverage_scope_base_map(tmp.path(), &[]);
    // `LIMIT`'s mutants are on the changed line, so they have no plan and run the whole
    // suite. `breaks_when_asked` is in no plan, so only the lazy baseline can find it
    // failing with no mutant active.
    let diff = coverage_scope_diff(
        tmp.path(),
        &[coverage_scope_edit(tmp.path(), "app/src/lib.rs", &[("= 5 + 5;", "= 6 + 4;")])],
    );
    coverage_scope_run(tmp.path(), &diff, &map)
        .env("COVERAGE_SCOPE_BREAK", "1")
        .assert()
        .code(4)
        .stderr(contains("breaks_when_asked"));
    coverage_scope_run(tmp.path(), &diff, &map).assert().code(0);
}
```

- [ ] **Step 2: watch them fail.** Filter `test(/^coverage_scope_run_(baselines|refuses)/)`.
  Expected: the first fails on the missing `baseline_tests`, the second on exit 0 with the
  variable set. Count: 2.

- [ ] **Step 3: implement.** Doc comment on the narrowed baseline, verbatim:

```rust
/// In a scoped run, the baseline runs only the selected mutants' plan tests, captured
/// and replayed as a full baseline is. A test outside that set that fails for a mutant
/// counts as a kill only once it passes alone with no mutant active. That run happens
/// on its first kill and is kept for the rest of the run. If it fails, the tree is red,
/// and the run refuses as a red baseline does.
```

INTENT:
- `runner.baseline` (`schemata/mod.rs:842`) gets libtest `--exact` filters naming the plan
  tests. With no plan test, it gets a filter that names no test, so it still captures every
  command and runs none. A command is idle in a scoped run only when the map lists no test for
  its binary, because the narrowed baseline runs no test in most binaries.
- Known tests for fail-fast are the narrowed baseline's `ok` tests and the map's tests that
  passed alone.
- A `FailedTest` (Task 6) whose test is not in the narrowed baseline and not yet proven runs once
  with no mutant active: one test, `--exact`, through its replayed command. A pass is recorded
  for the run. A failure ends the run with `ExitCode::BaselineFailed` and an error that names the
  test and its log. A failure that names no test runs its whole binary the same way. The classic
  path for fallback mutants (`lab.rs`) does the same.
- The test timeout is `test_timeout` (`timeouts.rs:56`) over the larger of the narrowed
  baseline's seconds and the map's `baseline_test_seconds`. When the map's machine differs from
  this one, say so once at info.
- `scope.front_half` gains `baseline_tests`, `baseline_seconds`, `lazy_baselines` and
  `lazy_baseline_seconds`.

- [ ] **Step 4: watch them pass. Step 5: commit.**

```
cargo fmt --all && cargo clippy --all-targets --all-features -- -D warnings
git commit -m 'Baseline only the plan tests in a scoped run, and prove any other killer green before it counts' -- src/schemata/mod.rs src/schemata/run.rs src/lab.rs src/timeouts.rs tests/main.rs
```

---

## Task 18: front-half step (c), collect only what changed (Batch F)

**Files:** modify `src/schemata/coverage/collect.rs`, `src/schemata/mod.rs`, `tests/main.rs`.

- [ ] **Step 1: write the failing test.**

```rust
#[test]
fn coverage_scope_run_collects_coverage_only_for_changed_new_and_marked_tests_in_coverage_scope_tree() {
    if !llvm_tools_available(
        "coverage_scope_run_collects_coverage_only_for_changed_new_and_marked_tests_in_coverage_scope_tree",
    ) {
        return;
    }
    let tmp = copy_of_testdata("coverage_scope");
    let map = coverage_scope_base_map(tmp.path(), &[]);
    let diff = coverage_scope_diff(
        tmp.path(),
        &[coverage_scope_edit(
            tmp.path(),
            "app/src/lib.rs",
            &[
                ("    a + b\n", "    b + a\n"),
                (
                    "    use super::*;\n",
                    "    use super::*;\n\n    #[test]\n    fn add_large_numbers() {\n        assert_eq!(add(200, 300), 500);\n    }\n",
                ),
            ],
        )],
    );
    coverage_scope_run(tmp.path(), &diff, &map).assert().code(0);
    let report = coverage_scope_report(tmp.path());
    // `add_small_numbers` executed the changed `add`, and `add_large_numbers` is new.
    assert_eq!(
        report["test_selection"]["collection"]["tests"], 2,
        "{report:#}"
    );
    let add_mutants = report["mutant_tests"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|t| t["name"].as_str().unwrap().contains("add"))
        .collect_vec();
    assert!(!add_mutants.is_empty(), "{report:#}");
    for test in add_mutants {
        // On the changed line, so no plan at the map: the two collected tests run it.
        assert_eq!(test["selection"]["selected_tests"], 2, "{test:#}");
    }
}
```

- [ ] **Step 2: watch it fail.** Expected: `collection.tests` is the whole suite. Count: 1.

- [ ] **Step 3: implement.** `collect` (`collect.rs:261`) takes the test cases to run. In a scoped
  run they are the changed tests, the tests the map does not list, and the marked tests, matched
  by binary identity and name. Each embedded mutant's plan is its plan in the map plus the
  collected tests whose coverage now executes it. A mutant with no plan in the map and no
  collected test that executes it runs the full suite, `FullSuiteReason::NoCoverage`. A failed
  collection gives every selected mutant `NoCoverage`, as today (`:1164`).
  `scope.front_half.collected_tests` records the count.

- [ ] **Step 4: watch it pass. Step 5: commit.**

```
cargo fmt --all && cargo clippy --all-targets --all-features -- -D warnings
git commit -m 'Collect coverage only for changed, new and marked tests in a scoped run' -- src/schemata/coverage/collect.rs src/schemata/mod.rs tests/main.rs
```

- [ ] **Batch F end:** `df -h /System/Volumes/Data`, then the whole suite. Report counts, the
  `SKIPPED` count, and each RED line.

---

## Task 19: probe step (d), a dependency build kept across runs (Batch G)

Step (d) adds a cache that can go stale. Its gain is the smallest of the four (rbp's design,
decision 17). This task measures it and builds nothing.

- [ ] **Step 1: measure on this repository.** On a clean copy of the worktree, run
  `cargo mutants --in-diff <a one-line diff to src/span.rs> --base-coverage <map>` twice, after a
  map from `cargo mutants --test-selection=coverage --file src/span.rs`. Read
  `schemata.json` → `check_passes[0].seconds` and the front-half seconds of each scoped run.
  Then repeat the scoped run with its scratch `target/` seeded by hand from the first run's
  `target/mutants/` dependency output, with `--leak-dirs` to find it. Record the three runs, the
  load average after each, and the difference.
- [ ] **Step 2: record design Measured 17** with the commands and output.
- [ ] **Step 3: decide.** It passes when seeding saves at least a quarter of the measured front
  half. Either way, stop. A pass goes to Kane with the measurement as design Open question 4,
  because a cache outside the run is a new configuration key. A fail records that step (d) is not
  built and why, in `impl.md` (Task 21).
- [ ] **Step 4: commit the Measured entry.**

```
git commit -m 'Record the dependency-cache probe for a scoped run'"'"'s front half' -- docs/work/coverage-scope/design.md
```

---

## Task 20: docs, version and the whole gate (Batch H)

**Files:** modify `NEWS.md`, `book/src/SUMMARY.md`, `book/src/in-diff.md`, `Cargo.toml` `:3`,
`Cargo.lock`. Create `book/src/coverage-scope.md`.

- [ ] **Step 1: version.** `Cargo.toml` `version = "27.1.0+omnith.4"`. Run `cargo build` so
  `Cargo.lock` follows. In `NEWS.md`, change the version bullet's `27.1.0+omnith.3` to
  `27.1.0+omnith.4`.
- [ ] **Step 2: `NEWS.md`.** Under `## Unreleased`, after the version bullet, in the file's style:
  - **New:** a run that collects coverage writes `mutants.out/coverage.json`: each test, the
    functions it executed, each mutant's plan, and hashes of each line of each file it names.
  - **New:** `--base-coverage <FILE>` with `--in-diff` selects the mutants the diff can affect:
    those on changed lines, those on lines changed since the map, and those whose tests executed
    a changed or deleted line when the map was collected. Each selected mutant's reason is in
    `schemata.json` and `--list --json`. An input it cannot resolve runs every mutant and names
    the input. It needs `llvm-tools`, and `rust-src` to resolve method callers.
  - **Changed:** a scoped run takes the concurrent-baseline verdict and the env-cleared list from
    the map, baselines only the plan tests, and collects coverage only for changed, new and
    marked tests.
- [ ] **Step 3: the book.** `book/src/coverage-scope.md`: what the map holds, how to make one,
  how to scope a run, the reason values, the full inputs, and what is not detected (design, Out
  of scope). Link it from `SUMMARY.md` after "Testing code changed in a diff", and from
  `in-diff.md`'s end.
- [ ] **Step 4: the whole gate.** `df -h /System/Volumes/Data` first.

```
cargo fmt --all --check
cargo clippy --all-targets --all-features -- -D warnings
cargo nextest run --all-features
cargo test --workspace
git diff omnith/main.. > /tmp/cvs.diff
cargo mutants -vV --in-diff /tmp/cvs.diff --timeout=500 --build-timeout=500 --exclude=windows.rs --exclude=console.rs
```

The last two lines are the fork's CI job (`.github/workflows/tests.yml:282-308`). Expected: fmt and
clippy clean, every test passes, 0 `SKIPPED`, and no missed mutant. Answer each miss by
`jast-platform`'s triage table: a test through the interface for a contract, a test of the math
for pure computation, or an accepted exclusion in `.cargo/mutants.toml` with its reason. Quote the
counts.

- [ ] **Step 5: commit.**

```
git add book/src/coverage-scope.md
git commit -m 'Describe the coverage map and --base-coverage' -- NEWS.md book/src/coverage-scope.md book/src/SUMMARY.md book/src/in-diff.md Cargo.toml Cargo.lock
```

---

## Task 21: `impl.md` (Batch I)

- [ ] **Step 1: write `docs/work/coverage-scope/impl.md`** in the shape of
  `docs/work/fallback-build-cost/impl.md`: one paragraph on what shipped, a table of changes with
  their commits, the probes' outcomes and the `PROBED` values, the gate counts from Task 20,
  step (d)'s outcome, and Execution findings: each plan step that execution changed, and why. No
  narrative.
- [ ] **Step 2: commit.**

```
git add docs/work/coverage-scope/impl.md
git commit -m 'Record what coverage-scope shipped' -- docs/work/coverage-scope/impl.md
```

---

## Task 22: pull request, reviews, merge (Batch J)

- [ ] **Step 1: push and open the pull request** against the fork, never upstream:

```
git push -u omnith feat/cvs-2-coverage-scope
gh pr create --repo Omnith/cargo-mutants --base main --head feat/cvs-2-coverage-scope --title 'Write a coverage map, and select the mutants a diff can affect from it' --body-file <body>
```

The body follows jast-platform's pull request rules, which the orchestrator passes in the
dispatch: one sentence on what it does, a table of what landed, a table of what was found, review
focus as a list of paths.

- [ ] **Step 2: reviews.** The orchestrator dispatches a code and architecture review and then an
  adversarial review over the diff. Fold every verified CRITICAL, HIGH and MEDIUM finding on the
  same branch. Re-run the Task 20 gate after the folds.
- [ ] **Step 3: merge** with `gh pr merge --repo Omnith/cargo-mutants --merge --delete-branch`,
  once every check that exists has passed. Merge only with Kane's word: this is a code pull request.
  Then `git -C ~/repos/cargo-mutants pull omnith main`. Remove the worktree
  `~/repos/cargo-mutants-wt-cvsx` and its target.

---

## Task 23: the rev for `jast-platform` (Batch J)

The precedent made no tag. `fallback-build-cost` bumped the version to `27.1.0+omnith.2` in its
docs task and merged with a merge commit. `jast-platform` then pinned that merge commit in
`just _mutants-tool`. `jast-platform` pins `16fb08b`, the merge commit of PR #2.
This item does the same.

- [ ] **Step 1: record the merge commit's full sha** from `git -C ~/repos/cargo-mutants log -1
  --format=%H omnith/main` after the merge, and that `cargo mutants --version` built from it
  prints `27.1.0+omnith.4`.
- [ ] **Step 2: do not push a `v*` tag.** `.github/workflows/release.yml` runs on `v*` tags, and
  its `publish-crate` job runs `cargo publish` to crates.io.
- [ ] **Step 3: hand the sha to `jast-platform`.** Its `mutation-gate-scope` item bumps the rev
  in `just _mutants-tool` to it, as a change in that repository. Add the sha to `impl.md` and
  commit it on the main branch with a docs pull request, as the precedent recorded its merge in
  `impl.md`.
