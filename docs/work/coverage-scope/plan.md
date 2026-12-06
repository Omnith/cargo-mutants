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

**Departure, Batch A: the worktree is `~/repos/cargo-mutants-wt-cvs`.** The orchestrator reused
the docs worktree, on branch `feat/cvs-2-coverage-scope` cut from `omnith/main` at `3449b4d`. Read
`cvs` wherever this plan says `cvsx`.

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

**Before Task 2, record a baseline of the whole suite** at the worktree's starting commit. Record
the pass, fail and skip counts and the name of every failure. A later failure that the baseline
already shows is not this item's. Say so in the report rather than fixing it.

| Batch | Tasks | Ends with |
|---|---|---|
| A | 1, 2 | the `rust-src` probe in design `## Measured`. The map's types and their tests green |
| B | 3, 4, 5 | the tree index. Every full run that collects coverage writes the map, with every killer |
| C | 6, 7, 8 | the diff reader, the line map, the core resolution rules |
| D | 9, 10 | macros and `Drop`. The type-name rule for derived types |
| E | 11, 12 | callers. The three displacement shapes |
| F | 13, 14, 15 | selection against the map, non-Rust literals, `--base-coverage` and its reasons |
| G | 16, 17, 18 | front-half steps (a), (b) and (c) |
| H | 19 | the probe for step (d) |
| I | 20 | docs, version, the whole gate |
| J | 21 | `impl.md` |
| K | 22, 23 | pull request, reviews, merge. The rev for `jast-platform`. Task 22 Step 3 and Task 23 wait for Batch O |
| L to O | 24 to 27 | the inversion of 2026-12-03 and its reduction of 2026-12-04. Its own table is under The inversion and its reduction, below |
| one per task | 28 to 39 | the rule without a body, the folds of the reviews of `04ee752`, then the toolchain checks, the docs, the measurement, the gate and the pull request. Its own table is under The rule without a body, below |

---

## File map

| File | Change |
|---|---|
| `build.rs` | new. Sets `CARGO_MUTANTS_COMMIT` from `git rev-parse HEAD` when `git rev-parse --show-toplevel` is the manifest directory |
| `src/schemata/coverage/map.rs` | new. The map's types, `MapRead`, `read_map`, `write_map`, `build_map`, `fnv1a64`, `line_hashes`, `shaping_arguments` |
| `src/schemata/coverage/mod.rs` | `SelectionCoverage` keeps function names and exposes `functions()`. `binary_identity` split out of `same_test_binaries`, with the binary's source path |
| `src/fail_fast.rs` | the walk over `ArgMatches` in `Rerun::new` is shared with `shaping_arguments` |
| `src/schemata/coverage/collect.rs` | step (c): collect only the tests it is given |
| `src/schemata/mod.rs`, `src/schemata/run.rs` | write the map. Killers. `scope` in the report. Front-half steps (a) and (b) |
| `src/process.rs`, `src/output.rs`, `src/outcome.rs`, `src/cargo.rs` | the stopping test reaches `PhaseResult::failed_test` |
| `src/span.rs` | `Span` and `LineColumn` derive `Deserialize` |
| `src/scope/mod.rs` | new. `Reason`, `Because`, `FullInput`, `Probed`, `PROBED`, `Packages`, and the entry point for `main.rs` |
| `src/scope/diff.rs` | new. `Changes`, `FileChange` |
| `src/scope/lines.rs` | new. `LineMap`. Deleted in Task 27 |
| `src/scope/tree.rs` | new. `Tree`, `CrateRoot`, `FnItem` |
| `src/scope/resolve.rs` | new. `resolve`, `Resolution`, `Mark`, `Target`, `Why`. Deleted in Task 27 |
| `src/scope/rules.rs` | new in Task 24. `Mark`, `Resolution`, `resolve` and `verdict_holds`: the body, target and package rules |
| `src/scope/typename.rs`, `src/scope/paths.rs` | new. The type-name rule and `COMPANIONS`. Name resolution, shared with the caller rule |
| `src/scope/callers.rs`, `src/scope/foreign.rs`, `src/scope/displace.rs`, `src/scope/literals.rs` | new. The caller rule, `ForeignNames` and `MethodCallers`, the displacement shapes, non-Rust paths |
| `src/scope/select.rs` | new. `Candidate`, `select`, `Selection` |
| `src/scope/test_util.rs` | new, `#[cfg(test)]`. `unified`, `tree`, `try_tree`, `resolved`, `resolved_with`, `resolved_probed`, `set` |
| `src/schemata/reads.rs` | `string_literals` returns each literal with its line |
| `src/main.rs`, `src/list.rs` | `--base-coverage`. `selection_reason` in `--list --json` |
| `testdata/coverage_scope/` | new tree |
| `tests/main.rs` | the integration tests and their helpers |
| `.config/nextest.toml` | the `coverage_scope_` prefix shows its `SKIPPED` output |
| `NEWS.md`, `book/src/coverage-scope.md`, `book/src/SUMMARY.md`, `book/src/in-diff.md`, `Cargo.toml`, `Cargo.lock` | docs and version |
| `docs/work/coverage-scope/design.md` | Measured 19 from the `rust-src` probe. Measured 20 from Batch B: where a test binary's source path is. Step (d)'s probe takes the next number. Any further fact execution finds. **This row gave 20 to step (d). Batch B used 20 first** |
| `docs/work/coverage-scope/impl.md` | new, Batch I |
| `src/scope/callers.rs`, `foreign.rs`, `displace.rs`, `typename.rs`, `paths.rs` | deleted in Task 27, with `resolve.rs`, `lines.rs`, the literal scanner in `literals.rs` and the item kinds in `tree.rs`. The rules they held enumerated kinds of change, which the decisions of 2026-12-03 and 2026-12-04 replace with the body, target and package rules |
| `src/coverage_map.rs` | Task 29: the function records, `complete`, `test_jobs` and `concurrent_baseline_passed` dropped. Task 35: `Toolchain`, `build_inputs_hash`, map version 2 |
| `src/workspace.rs` | Task 31: `Workspace::resolved`, and `compile_time_packages` over the resolved graph |
| `testdata/coverage_scope_outside_path/` | new in Task 31: a member that reaches another only through a path crate the workspace excludes |

---

## Task 1: probe `rust-src` (Batch A)

The design's Part 1 table, probe (c). This task records data. It writes no fork code. Task 11
tests both behaviours through an injected sysroot. This probe reads the real library.

Kane approved installing `rust-src` on the gate machines on 2026-12-01, on the condition that this
probe passes first. **Do not run `rustup component add`.** `jast-platform` installs the component
in its own item, after this probe.

- [x] **Step 1: look for the library.**

```
rustc -vV | head -1
ls -d "$(rustc --print sysroot)/lib/rustlib/src/rust/library"; echo "exit:$?"
```

- [x] **Step 2: when it exists, find `len`, `write` and `push`** by the scan's own rule, a
  word-bounded `fn <name>`:

```
for name in len write push; do
  printf '%s ' "$name"
  grep -rlwE --include='*.rs' "fn $name" "$(rustc --print sysroot)/lib/rustlib/src/rust/library" | wc -l
done
```

- [x] **Step 3: measure the share of method names the caller rule can resolve**, in a consumer
  package the orchestrator names, such as `jast-platform`'s `apps/backend-core/src`. A name counts
  when the package defines it once and `std` does not define it:

```
python3 -I - "$(rustc --print sysroot)/lib/rustlib/src/rust/library" <consumer package src> <<'EOF'
import collections, pathlib, re, sys
FN = re.compile(r'\bfn\s+([A-Za-z_][A-Za-z0-9_]*)')
def names(root):
    found = collections.Counter()
    for path in pathlib.Path(root).rglob('*.rs'):
        found.update(FN.findall(path.read_text(errors='ignore')))
    return found
std, package = set(names(sys.argv[1])), names(sys.argv[2])
once = [name for name, count in package.items() if count == 1]
print(len([name for name in once if name not in std]), 'of', len(package), 'names: defined once, not in std')
EOF
```

The probe passes when Step 2's three counts are above 0 and Step 3 prints its ratio. When the
library is absent, record that. Absent is the behaviour Task 11's second test covers, and
`jast-platform` runs Steps 2 and 3 again once it has installed the component. **This task proved
only that the directory exists and that three names are in it.** The ratio says how much of the
caller rule the component buys.

**Departure, Batch A: the library was absent, and Steps 2 and 3 ran anyway.** They read the
`rust-src` 1.100.1 archive from the channel manifest, hash-checked, as data in a scratch
directory. The toolchain was not changed. The consumer was `jast-platform`'s
`apps/backend-core/src` at `3837b261`. Design Measured 19 has the result.

- [x] **Step 4: record design Measured 19** in `design.md` → `## Measured`, dated, with the
  commands and their output, then commit:

```
git commit -m 'Record the rust-src probe' -- docs/work/coverage-scope/design.md
```

---

## Task 2: the map's types (Batch A)

**Files:** create `src/schemata/coverage/map.rs`. Modify `src/schemata/coverage/mod.rs` (declare
`pub(crate) mod map;`, `Isolated` derives `Deserialize`), `src/span.rs` (`Span` and
`LineColumn` derive `Deserialize`).

- [x] **Step 1: write the module's interface.** These types are the `coverage.json` contract, so
  they are verbatim. Module doc:

```rust
//! The coverage map: what a run that collected coverage learned, kept on disk so that a
//! later run given a diff can select the mutants the diff can affect (see `crate::scope`).
//!
//! The map holds a hash of each line of each file it names, so a reader maps the map's
//! lines onto its own tree without the commit the map came from.
```

```rust
/// The map version this cargo-mutants writes. A change to any field of the map's types
/// bumps it. A reader runs every mutant on a map of another version.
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
    /// The arguments that shape the mutants and the tests, one form each, package
    /// selection excluded (see [`shaping_arguments`]).
    pub arguments: Vec<String>,
    /// The names of the packages the run resolved, sorted. Two spellings of one package
    /// set compare equal.
    pub packages: Vec<String>,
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
    /// For every file the tree indexes (`crate::scope::Tree`), by its path from the tree
    /// root with `/` separators.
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
    /// Coverage saw every test that could reach a function: no doctest ran, every test
    /// left a profile, every mutant's file was observed, and every confirm-path killer was
    /// among the tests coverage linked to the mutant it killed. A mark that reaches no test
    /// of an incomplete selection runs every mutant.
    pub complete: bool,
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
    /// The source path of the binary's target from its package's directory, as cargo's
    /// artifact messages give it, such as `src/lib.rs` or `tests/it.rs`. A library's and
    /// a binary's unit tests have one binary name, so this tells them apart. It also
    /// gives the target's kind.
    pub source: Option<String>,
    /// Its full name, or `None` for a binary that lists no tests and runs as a whole.
    pub name: Option<String>,
    pub seconds: f64,
    pub result: Isolated,
}

/// One instrumented function, where its code is, and which tests executed it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct MapFunction {
    /// One mangled name of it, as in profiles. Monomorphizations with one path and one
    /// set of extents share a record.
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
    /// No test is known to reach it: a mutant proven unviable, or one whose code no test
    /// executed.
    None,
}

/// Why a map can't be read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum MapError {
    Read(String),
    Json(String),
    /// The map has no numeric `version`, so nothing says how to read it.
    NoVersion,
}

/// What reading a map found.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum MapRead {
    /// A map that this cargo-mutants version wrote.
    Map(CoverageMap),
    /// A map of another map version, or one that another cargo-mutants version wrote.
    /// Its other fields are not read, because they may not parse. A scoped run on it runs
    /// every mutant (`version_differs`).
    OtherVersion {
        version: u64,
        cargo_mutants_version: Option<String>,
    },
}
```

`MapError` implements `Display`. The `NoVersion` message is
`coverage map has no numeric version, so it can't be read`.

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
/// Read a map. Its `version` and `cargo_mutants_version` are read first, and a map where
/// either differs from this build's is returned unread. Only unreadable JSON or a missing
/// `version` is an error.
pub(crate) fn read_map(path: &Utf8Path) -> Result<MapRead, MapError>
```

```rust
/// Write a map atomically, so a reader never sees half of one.
pub(crate) fn write_map(dir: &Utf8Path, map: &CoverageMap) -> Result<()>
```

```rust
/// The arguments given on the command line that shape which mutants exist and which
/// tests run, one form each. A map applies only to a run with the same ones.
///
/// They are read from the parsed `matches`, so the binary's path is not among them and
/// `--x v` equals `--x=v`. Arguments that only change output, speed, timeouts, the
/// output directory, scoping to a diff, sharding or iteration are dropped. So is
/// `--config`, whose content the map's `config_hash` records. `--manifest-path` is kept
/// relative to `workspace_root`. Any argument not known to be droppable is kept, so a
/// new option makes maps from before it apply to nothing.
pub(crate) fn shaping_arguments(matches: &ArgMatches, workspace_root: &Utf8Path) -> Vec<String>
```

Add, under `#[cfg(test)]`, `impl CoverageMap { pub(crate) fn empty() -> CoverageMap }`: version
`MAP_VERSION`, this build's `cargo_mutants_version`, `complete: true` on any selection a test
adds, other strings, vectors and maps empty, zero numbers, `None` options, and `Machine` with
`logical_cpus: 1`. Tests in later tasks build maps from it.

- [x] **Step 2: write the failing tests** in `map.rs`'s `mod test`.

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
    assert_eq!(read_map(&dir.join(COVERAGE_JSON)).unwrap(), MapRead::Map(map));
}

#[test]
fn read_map_leaves_a_map_of_another_map_or_cargo_mutants_version_unread() {
    let dir = tempfile::tempdir().unwrap();
    let path = Utf8Path::from_path(dir.path()).unwrap().join(COVERAGE_JSON);
    let cases = [
        (
            r#"{"version": 2, "shape": "unknown"}"#,
            MapRead::OtherVersion {
                version: 2,
                cargo_mutants_version: None,
            },
        ),
        (
            r#"{"version": 1, "cargo_mutants_version": "0.0.0-other", "shape": "unknown"}"#,
            MapRead::OtherVersion {
                version: 1,
                cargo_mutants_version: Some("0.0.0-other".to_owned()),
            },
        ),
    ];
    for (json, expected) in cases {
        std::fs::write(&path, json).unwrap();
        assert_eq!(read_map(&path).unwrap(), expected, "{json}");
    }
}

#[test]
fn read_map_refuses_only_a_map_with_no_version() {
    let dir = tempfile::tempdir().unwrap();
    let path = Utf8Path::from_path(dir.path()).unwrap().join(COVERAGE_JSON);
    std::fs::write(&path, r#"{"cargo_mutants_version": "27.1.0"}"#).unwrap();
    assert_eq!(read_map(&path).unwrap_err(), MapError::NoVersion);
}

/// The `mutants` subcommand's matches for `argv`, parsed as `main` parses them.
fn mutants_matches(argv: &[&str]) -> ArgMatches {
    crate::Cargo::command()
        .try_get_matches_from(argv)
        .unwrap()
        .subcommand_matches("mutants")
        .unwrap()
        .clone()
}

#[test]
fn shaping_arguments_ignore_the_binary_path_and_the_spelling_and_keep_what_shapes_the_run() {
    let root = Utf8Path::new("/work/tree");
    let shaping = |argv: &[&str]| shaping_arguments(&mutants_matches(argv), root);
    let base = shaping(&[
        "/usr/local/bin/cargo-mutants", "mutants", "-p", "app", "--features", "f",
        "--test-workspace=true", "--", "--include-ignored",
    ]);
    assert!(!base.is_empty());
    let respelled_with_droppable_flags = shaping(&[
        "/home/ci/.cargo/bin/cargo-mutants", "mutants", "--package=app", "--features=f",
        "--test-workspace", "true", "-j2", "--output", "out", "--in-diff", "d.diff",
        "--no-shuffle", "-vV", "--timeout=500", "--list", "--json",
        "--test-selection=coverage", "--", "--include-ignored",
    ]);
    assert_eq!(respelled_with_droppable_flags, base);
    let other_features = ["cargo-mutants", "mutants", "-p", "app", "--features", "g",
        "--test-workspace=true", "--", "--include-ignored"];
    let no_test_args = ["cargo-mutants", "mutants", "-p", "app", "--features", "f",
        "--test-workspace=true"];
    let excluding = ["cargo-mutants", "mutants", "-p", "app", "--features", "f",
        "--test-workspace=true", "--exclude", "x.rs", "--", "--include-ignored"];
    for differs in [&other_features[..], &no_test_args[..], &excluding[..]] {
        assert_ne!(shaping(differs), base, "{differs:?}");
    }
}
```

The round-trip test is the presence half of the other two: without it, a `read_map` that
returns `OtherVersion` or refuses for every map passes. The shaping test asserts properties, not a
format: two spellings are equal, and a change to a shaping argument is not. It leaves out
`--base-coverage`, which `Args` does not have until Task 15. **It passed `--base-coverage` here
until the plan review. That was wrong:** clap refuses the unknown flag, so the test panicked and
Batch A's count could not hold. Task 15 adds the flag to this test.

- [x] **Step 3: watch them fail.** `cargo nextest run --all-features -E 'test(/coverage::map::/)'`.
  Expected: they do not compile, on the missing functions. Expected count once they compile: 6.
  Batch A saw `error[E0425]: cannot find function `fnv1a64` in this scope`, and the missing
  `Deserialize` on `Span` and `Isolated`.

- [x] **Step 4: implement.** In `map.rs`, below the types.
  - `fnv1a64`: the published FNV-1a 64 algorithm, offset basis `0xcbf29ce484222325`, prime
    `0x100000001b3`. Name both constants with a comment that cites the FNV specification. Not
    `std::hash`: its output is not stable across Rust versions.
  - `line_hashes`: `str::lines`, which strips `\n` and `\r\n`.
  - `read_map`: read the file, parse it as `serde_json::Value`, read `version` first. A missing
    or non-numeric `version` is `NoVersion`. Then read `cargo_mutants_version` from the value.
    When either differs from this build's, return `OtherVersion`, unread. Only then deserialize.
  - `write_map`: `crate::output::replace_json_file(dir, COVERAGE_JSON, map)`
    (`src/output.rs:426`), which already writes atomically.
  - `shaping_arguments`: walk the matches as `fail_fast::Rerun::new` does (`fail_fast.rs:225-260`),
    which already writes each argument given on the command line as `--long=value` or `--long`,
    and the arguments after `--` apart. Share that walk: this is its second user. Skip the ids of
    `package`, `workspace` and `exclude_package`, whose resolved result is `packages`, and of
    `jobs`, `output`, `in_diff`, `base_coverage`, `dir`, `timeout`, `build_timeout`,
    `timeout_multiplier`, `build_timeout_multiplier`, `minimum_test_timeout`, `shard`,
    `test_selection`, `colors`, `level`, `stop_tests_on_failure`, `seed_target`, `list`,
    `list_files`, `json`, `diff`, `no_shuffle`, `shuffle`, `no_times`, `caught`, `unviable`,
    `leak_dirs`, `iterate`, `schemata`, `no_schemata` and `config`, by the ids `Args` in
    `src/main.rs` gives them. Write `--manifest-path`'s value relative to `workspace_root`. Sort by
    id, keeping each id's values in order. Add any other id that only changes output or speed, and
    say which in the batch report. `main` computes the arguments once from the matches it already
    holds (`main.rs:712-721`) and passes them in `Options`.
  - `Span`, `LineColumn` and `Isolated` derive `Deserialize`.

**Departures, Batch A.**

| Departure | Why |
|---|---|
| The drop list is `NOT_SHAPING` in `map.rs`. It has `emit_diffs` for `diff`, and leaves out `exclude_package` and `base_coverage` | `--diff`'s id is `emit_diffs`. `Args` has no `exclude_package`. `base_coverage` arrives in Task 15, which adds it to the list |
| `NOT_SHAPING` adds `all_logs`, `annotations`, `line_col`, `jobserver`, `jobserver_tasks` and `sharding` | the first three change only output, the next two only speed, and `sharding` only which shard a run takes |
| An added test, `every_argument_shaping_arguments_drops_is_an_argument`. Task 2's count is 7 | a misspelled id drops nothing. This plan's own list had three. Watched it fail with `"diff"` in the list |
| The shaping test's `assert!(!base.is_empty())` is `assert_ne!(base, Vec::<String>::new())` | clippy 1.100's `assert_is_empty` refuses the first. The assertion is the same |
| The shared walk is `fail_fast::given_arguments`, which returns `GivenArgument`. `Rerun::new` and `shaping_arguments` both read it | the plan named the sharing, not the names |
| `--manifest-path` is written relative only when its canonical path is under the canonical root. Otherwise it is kept as given. An argument with no long name is kept as `--<id>=<value>` | the plan did not say |
| `#[expect(dead_code)]` on `mod map`, and `#[allow(dead_code)]` on `Options::shaping_arguments`, each with its reason. `#[expect(clippy::large_enum_variant)]` on `MapRead` | nothing outside the tests reads the map before Batch B. Measured under `--all-targets`: `expect` holds on the module and is unfulfilled on the field. The module's `expect` fails clippy once every item is used, which is the signal to remove it |

**Clippy fails at `3449b4d` on clippy 1.100, and Batch A did not fix it.** `assert_is_empty` fires at
17 sites in code this branch did not touch, and `decision.rs:172`'s `#[expect]` is unfulfilled. The
crate's `#![warn(clippy::pedantic)]` overrides a command-line `-A`. Batch A's own code adds no clippy
error.

**Departure, Batch B: one mechanical commit before Task 3 fixes it.** The orchestrator approved it.
`Satisfy clippy 1.100's assert_is_empty and drop a stale expectation` rewrites each of the 17 sites
as clippy suggests, `assert_eq!(x, [] as [T; 0])` or `assert_ne!`, and removes the unfulfilled
`#[expect(clippy::float_cmp)]`. Clippy's suggestion does not compile at three sites, which gain the
element type. Nothing else changed. Its gate: clippy clean, and the whole suite at 678 passed, 3
skipped, 0 `SKIPPED`.

- [x] **Step 5: watch them pass.** Same command. Expected: 6 passed. Batch A: 7 passed, with the
  added test below.

- [x] **Step 6: commit.**

```
cargo fmt --all && cargo clippy --all-targets --all-features -- -D warnings
git add src/schemata/coverage/map.rs
git commit -m 'Add the coverage map type, with a version a reader checks first' -- src/schemata/coverage/map.rs src/schemata/coverage/mod.rs src/span.rs src/fail_fast.rs src/main.rs src/options.rs
```

- [ ] **Batch A end:** `df -h /System/Volumes/Data`, then the whole suite. Report counts and each
  RED line.

---

## Task 3: the tree index (Batch B)

**Files:** create `src/scope/mod.rs` (declare the submodules as they are written), `src/scope/tree.rs`,
`src/scope/test_util.rs`. Modify `src/main.rs` (`mod scope;`).

- [x] **Step 1: write the interface.**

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
/// The Rust items of a tree, parsed with `syn`: every file a crate root reaches through
/// `mod` items, whatever their `cfg`, and every file a coverage map names. A `.rs` file
/// no root reaches is not code, such as a test fixture.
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
```

`Tree::parse(sources: Vec<(Utf8PathBuf, String)>, crates: &[CrateRoot], also: &BTreeSet<Utf8PathBuf>)
-> Result<Tree, FullInput>` indexes each source that a crate root reaches through `mod` items, and
each source in `also`, the files a map names. An indexed file `syn` cannot parse is
`FullInput::Parse`. Another source is skipped, parsed or not. `Tree::reaches(file)` says whether a
file is indexed. `Tree::functions()` iterates every `FnItem`, ordered by file, then first line,
then path. `Tree::package_of(file)` gives the `CrateRoot::package_dir` with the longest prefix of
`file`. Later tasks add lookups: by path in a file, by crate path in a crate, and the innermost
item at a line.

`FullInput` is declared in `src/scope/mod.rs` now, with only `Parse { file: String }`, and
`kind(&self) -> &'static str`, the `kind` it serializes as. Later tasks add variants. Its doc:

```rust
/// An input the selection rules can't resolve, so every mutant runs. It is recorded as
/// the `full` reason's `input`.
```

In `test_util.rs`, under `#[cfg(test)]`:

```rust
/// A tree of `files`, path and text. Each `src/lib.rs` is the root of a library crate
/// named for its package directory, or `p` at the top, each `tests/<name>.rs` the root
/// of a test crate `<name>`, and each `build.rs` the root of a build script. Files that
/// aren't Rust are left out.
pub(crate) fn tree(files: &[(&str, &str)]) -> Tree

/// The same, without unwrapping.
pub(crate) fn try_tree(files: &[(&str, &str)]) -> Result<Tree, FullInput>

/// A set of owned strings, for comparing with a resolution's marks.
pub(crate) fn set<const N: usize>(items: [&str; N]) -> BTreeSet<String>
```

- [x] **Step 2: write the failing tests** in `tree.rs`'s `mod test`.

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
```

The first test is the excluded out-of-line module: `helpers` is `#[cfg(test)] mod helpers;`,
which the mutation visitor never reads (design Measured 8). In the second, `outer` and
`outer::inner` start on one line, so the order is the path's. The third is the fork's own
`testdata/parse_fails` case: a `.rs` file no root reaches does not send a run full. It also pins
where a `mod` resolves. `src/nested.rs`'s `mod leaf;` is `src/nested/leaf.rs`, never the
`src/leaf.rs` beside it, which is rbp's `src/api.rs` and `src/api/delivery.rs` layout. An inline
`mod outer { mod deep; }` adds `outer/`.

- [x] **Step 3: watch them fail.** `cargo nextest run --all-features -E 'test(/scope::tree::/)'`.
  Expected count once they compile: 3.

- [x] **Step 4: implement** in `tree.rs`. Private fields. A `syn::visit::Visit` over each file
  that keeps a namespace stack: a `mod` pushes its name, an `impl` pushes `Type` or
  `<Type as Trait>` (the last path segment of each, generics dropped), a `trait` pushes its name,
  a function pushes its name. Every `fn` with a body is a function, trait defaults included. A
  function's lines start at its first attribute: `syn` spans start at the `fn` token, so take the
  minimum over `attrs`' spans. Crate paths: from each root, follow `mod foo;` whatever its
  attributes. In a crate root or a `mod.rs` it is `foo.rs` or `foo/mod.rs` in the declaring
  file's directory. In any other file `src/a.rs` it is `src/a/foo.rs` or `src/a/foo/mod.rs`. An
  inline `mod x { … }` adds `x/` to the directory for the `mod` items inside it. A `#[path]`
  resolves as `rustc` resolves it. Follow an item-position `include!("…")` to its file, relative
  to the declaring file, and index that file under the declaring module. Ignore no `cfg`. Index
  only what that walk reaches, and the files in `also`. **This step said `mod foo;` resolves
  beside the declaring file in every file. That was wrong** for every file but a crate root and a
  `mod.rs`. Do not reuse `visit.rs`'s
  walk: it skips excluded modules by design (`visit.rs:742-745`).
  - Visibility: `pub(crate)`, because `schemata::coverage::map` (Task 4) names functions with it.
  - Span positions come from `proc-macro2`'s `span-locations`, already a feature
    (`Cargo.toml`).

**Departures, Batch B, Task 3.** Batch B saw RED as `left: []` in all three tests against a stub
`parse` that indexed nothing.

| Departure | Why |
|---|---|
| `visit.rs`'s `find_path_attribute` is `pub(crate)`, and the tree reads `#[path]` with it. An absolute `#[path]` is skipped, as the mutation visitor skips it | one rule for what a `#[path]` may name. The walk itself is not shared |
| A file loaded by `#[path]` declares its child modules beside it, as a `mod.rs` does | the plan said `#[path]` resolves as `rustc` resolves it, and `rustc` gives such a file directory ownership |
| A file only `also` names is indexed with `crate_path: None`, and its `mod` and `include!` items are not followed | no crate root reaches what it reaches |
| `include!` inside an inline module joins that module, and is read relative to the declaring file | `include!` is relative to its file, whatever module it is in |
| `#[expect(dead_code)]` on `mod scope` in `main.rs`, and on `test_util::set` | nothing outside the tests reads the tree before Task 4. `set` has no user before the resolution tests |
| `test_util::tree` names a build script's crate `build_script_build` | Cargo's target name for it, with `-` as `_` |
| Probe: resolving a child `mod` beside its declaring file fails the third test with `("src/leaf.rs", "wrong")`. Reversed by an edit | the step's corrected rule has a guard |

- [x] **Step 5: watch them pass.** Same command. Expected: 3 passed.

- [x] **Step 6: commit.**

```
cargo fmt --all && cargo clippy --all-targets --all-features -- -D warnings
git add src/scope/mod.rs src/scope/tree.rs src/scope/test_util.rs
git commit -m 'Index every function of a tree with syn, excluded modules included' -- src/scope/mod.rs src/scope/tree.rs src/scope/test_util.rs src/main.rs
```

---

## Task 4: write the map (Batch B)

**Files:** create `build.rs`. Modify `src/schemata/coverage/map.rs` (`build_map`),
`src/schemata/coverage/mod.rs`, `src/schemata/mod.rs`, `tests/main.rs`, `.config/nextest.toml`.

- [x] **Step 1: write the failing integration tests** in `tests/main.rs`, in the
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
        let records = functions.iter().filter(|f| f["path"] == path).collect_vec();
        assert!(!records.is_empty(), "{path} in {functions:#?}");
        records
            .iter()
            .flat_map(|f| coverage_scope_named(&f["tests"], &names))
            .sorted()
            .dedup()
            .collect_vec()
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

#[test]
fn coverage_scope_map_is_not_written_by_a_run_scoped_to_a_diff_in_test_selection_coverage_tree() {
    if !llvm_tools_available(
        "coverage_scope_map_is_not_written_by_a_run_scoped_to_a_diff_in_test_selection_coverage_tree",
    ) {
        return;
    }
    let tmp = copy_of_testdata("test_selection_coverage");
    let lib = tmp.path().join("src/lib.rs");
    let before = read_to_string(&lib).unwrap();
    let after = before.replacen("a + b", "b + a", 1);
    assert_ne!(after, before);
    write(&lib, &after).unwrap();
    let diff = tmp.path().join("branch.diff");
    let unified = TextDiff::from_lines(&before, &after)
        .unified_diff()
        .header("a/src/lib.rs", "b/src/lib.rs")
        .to_string();
    write(&diff, unified).unwrap();
    run()
        .args(["mutants", "--test-selection=coverage", "--in-diff"])
        .arg(&diff)
        .arg("-d")
        .arg(tmp.path())
        .args(COVERAGE_SCOPE_ARGS)
        .timeout(std::time::Duration::from_secs(600))
        .assert()
        .code(predicate::in_iter([0, 2, 3]));
    // Coverage was collected, so only the scoping keeps the map out.
    let report = coverage_scope_json(&tmp.path().join("mutants.out/schemata.json"));
    assert!(report["test_selection"]["collection"].is_object(), "{report:#}");
    assert!(!tmp.path().join("mutants.out/coverage.json").exists());
}
```

In `.config/nextest.toml`, change the filter to `test(/^(test_selection_coverage_|coverage_scope_)/)`.

- [x] **Step 2: watch them fail.**
  `cargo nextest run --all-features -E 'test(/^coverage_scope_map_/)'`. Expected: the first fails
  on the missing `coverage.json` at `rename`. The second and third pass at once: they are the
  absence halves, and they fail only if a later change writes a map it should not. Break each once
  to watch it fail: write the map unconditionally, run both, see them fail, restore. Expected
  count: 3.

- [x] **Step 3: the build script.** `build.rs` at the root:

```rust
//! Record the commit cargo-mutants is built from, when its source has `.git`, so that a
//! coverage map says which build wrote it. A `cargo install --git` source has `.git`; a
//! crates.io source does not, and then no commit is recorded.
```

INTENT: in `CARGO_MANIFEST_DIR`, run `git rev-parse --show-toplevel`. Go on only when it names
that same directory: a copy vendored inside another repository would otherwise read that
repository's commit. Then run `git rev-parse HEAD`. On success with 40 hex digits, print
`cargo:rustc-env=CARGO_MUTANTS_COMMIT=<sha>`. Otherwise print nothing. Print
`cargo:rerun-if-changed=<path>` for the path `git rev-parse --git-path HEAD` gives, because in a
worktree `.git` is a file. Never fail the build. The map reads it with
`option_env!("CARGO_MUTANTS_COMMIT")`.

- [x] **Step 4: implement the writer.**
  - In `coverage/mod.rs`, `SelectionCoverage` keeps each function's mangled name beside its
    extents, and gains `pub(crate) fn functions(&self)`, which yields each function's name, its
    extents by file, and the indexes of the tests that executed it. Split `identity` out of
    `same_test_binaries` (`coverage/mod.rs:453`) as `pub(crate) fn binary_identity(command,
    roots)`, so the map names a test's binary as the comparison does. It also gives the binary's
    source path, from the `Running unittests <path> (…)` or `Running <path> (…)` line that cargo
    printed for that binary in the baseline log (`fail_fast.rs:347` holds an example).
  - In `map.rs`, `pub(crate) fn build_map(inputs: MapInputs<'_>) -> CoverageMap`. `MapInputs`
    is a struct of borrowed run state, so the call site names each input: the collected
    selections, each embedded mutant with its `Plan`, the fallback mutants with their outcomes,
    the report's baseline seconds, timeout, `test_jobs`, concurrent verdict and env-cleared
    executables, the run's `LabOutcome`, the options, the config path, the scratch target
    directory, and a `Tree` of the build dir's unmutated sources. Each function's `path` is the
    innermost `FnItem` whose lines hold its first extent's first line, as `<file>: <path>`. A
    function in a file the tree could not parse gets `path: None`. Functions with one `path` and
    equal extents are one record, their tests unioned. A mutant's `description` is
    `mutant.name(true)` without the `file:line:col: ` prefix. Its plan: `Plan::Selected` gives
    its tests, `Plan::Uncovered` gives `None`, `Plan::FullSuite` gives `All`. Task 5 adds killers
    and `complete`. `files` holds every file the `Tree` indexes, so a reader can tell a file new
    since the map. `env_cleared_executables` strips the scratch target directory where it is a
    prefix (design Measured 9). `arguments` is the run's shaping arguments from `Options`
    (Task 2). `config_hash` is `fnv1a64` of the config file's bytes, when one was loaded.
  - In `schemata/mod.rs` `test_mutants`, keep each `Work` item's `id` and `plan` before
    `test_embedded` consumes the work (`:1159`, `:1189`). After the fallback mutants and before
    `output_dir.finish()` (`:1282`), when the run is a full run, build the `Tree` over the
    workspace packages' crate roots from the sources `rust_sources` (`:1749`) reads, call
    `build_map`, and write it with `write_map`. A full run collected coverage and had none of
    `--in-diff`, `--base-coverage`, `--shard` or `--iterate` (design, Part 1). A failed write
    returns the error. Any other run writes no map.
  - Log one debug event, `schemata.coverage.map.written`, with the path, the counts of
    selections, tests, functions, mutants and files, and the bytes written.

**Departures, Batch B, Task 4.** RED: the first test failed at `rename` with `NotFound`. The
other two passed at once. Writing the map unconditionally failed both at their `coverage.json`
absence asserts, and an edit reversed it.

| Departure | Why |
|---|---|
| A test binary's source comes from cargo's JSON artifact messages, read by `replay::test_binary_sources`, keyed by the executable's file name with its hash. `Collected::sources` holds it per command, from the listing build's log. `binary_identity` gives the package directory and the target only | design Measured 20: a verbose log has no `Running unittests <path>` line. The artifact messages name the source of a fresh binary too |
| An added test, `test_binary_sources_tell_a_library_and_a_binary_of_one_name_apart`. RED: `left: {}` against a stub | a twin's two binaries must get two sources, or a lib test and a bin test of one name merge |
| `MapTest::source`'s doc said cargo printed the path when it ran the binary. That was wrong. The doc now says the artifact messages give it, here and in Task 2's copy | the same measurement |
| `binary_target` is split out of `binary_identity` | Task 5 reads a failed test's target from a program path alone |
| `MapInputs` takes no config path. `Options` gains `config_hash` and `packages`, which `main` sets beside `shaping_arguments`, and `full_run`, which `Options::new` derives from `--in-diff`, `--shard` and `--iterate` | `test_mutants` receives none of the three, and `main` already holds what each needs |
| `packages` are the names of the packages of the files the run discovered, sorted and unique | discovery is where the package filter resolves |
| `MapInputs::mutants` holds every mutant of the lab outcome, each with its selection's `cargo test` argv and its embedded plan. A mutant that fell back to the classic way loses its embedded plan | one list of every tested mutant. A fallen-back mutant's outcome rests on the full suite |
| `MapPlan::Tests` keeps `Plan::Selected`'s order, fastest first | the plan does not fix an order |
| A function with no extent is left out of `functions` | nothing locates it |
| `Tree` keeps each indexed file's text, with `Tree::files()`, and gains `Tree::function_at(file, line)`, the innermost function, the longer path on a tie | `files` hashes each indexed file's lines. A function's `path` is the innermost item at its first line |
| `unmutated_tree`: a file `syn` can't parse writes a map with no files and no paths, and warns | the run's mutants are all tested by then. A reader runs every mutant of a map with no files |
| The env-cleared list is made relative to each of the build dir's roots joined with `target` | a build dir is named by its path and its canonical path |
| `build.rs` also watches the branch ref that `HEAD` names | a commit moves the branch, not `HEAD` |
| The verbatim `assert!(!add_mutants.is_empty())` is `assert_ne!(add_mutants, [] as [&serde_json::Value; 0])` | clippy 1.100's `assert_is_empty`, as in Task 2 |
| `mod map`'s and `mod scope`'s `#[expect(dead_code)]` stay, with reasons that name `--base-coverage` | `read_map`, `FullInput::kind` and `Tree::package_of` have no reader yet |

- [x] **Step 5: watch them pass.** Same command. Expected: 3 passed, 0 `SKIPPED`. Batch B: 3 passed,
  0 `SKIPPED`.

- [x] **Step 6: commit.**

```
cargo fmt --all && cargo clippy --all-targets --all-features -- -D warnings
git add build.rs
git commit -m 'Write the coverage map at the end of a run that collected coverage' -- build.rs src/schemata/coverage/map.rs src/schemata/coverage/mod.rs src/schemata/mod.rs tests/main.rs .config/nextest.toml
```

---

## Task 5: every killer reaches the map (Batch B)

**Files:** modify `src/process.rs`, `src/output.rs` (`ScenarioOutput`), `src/outcome.rs`
(`PhaseResult`), `src/cargo.rs` (`run_cargo`), `src/schemata/run.rs`, `src/schemata/coverage/map.rs`,
`tests/main.rs`.

- [x] **Step 1: write the failing integration tests** after Task 4's.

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
        // The first failure libtest printed. The stop message is not used: a test process
        // can exit before the watch reads its log, and then there is none.
        let log = read_to_string(out.join(outcome["log_path"].as_str().unwrap())).unwrap();
        let first_failed = log
            .lines()
            .find_map(|line| line.strip_prefix("test ")?.strip_suffix(" ... FAILED"))
            .unwrap_or_else(|| panic!("{name}: no failed test in\n{log}"));
        assert_eq!(first_failed, plan[0], "{name}");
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
        // Coverage did not link the killer to the mutant, so the selection is incomplete.
        assert_eq!(map["selections"][selection]["complete"], false, "{map:#}");
    }
}
```

- [x] **Step 2: watch them fail.**
  `cargo nextest run --all-features -E 'test(/^coverage_scope_map_(gives|adds)/)'`. Expected: the
  first fails on a fallback plan of `"all"`, the second on a plan of `"none"`. Expected count: 2.

- [x] **Step 3: implement.**
  - `ScenarioOutput` (`src/output.rs`) gains a private `failed_test: Option<String>` with
    `pub(crate) fn take_failed_test(&mut self) -> Option<String>`. `Process::run`
    (`src/process.rs:96-114`) stores the stopping test's name there when `FailureWatch` fires,
    beside the existing log message. Today the name reaches only the log (design Measured 6).
  - `PhaseResult` (`src/outcome.rs:299`) gains `failed_test: Option<FailedTest>`. Leave it out of
    `PhaseResult`'s `Serialize` impl, so `outcomes.json` and its snapshots do not change.

```rust
/// A test that failed for a mutant: its test binary and its name.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub(crate) struct FailedTest {
    /// The test binary's file name without the hash.
    pub target: String,
    /// The source path of the binary's target (see `MapTest::source`).
    pub source: Option<String>,
    pub name: String,
}
```

  - `run_cargo` (`src/cargo.rs`) fills it for a test phase. The name comes from
    `take_failed_test`. When tests were not stopped early, it is the first
    `test <name> ... FAILED` line of the phase's log text that names a known test
    (`KnownTests::failed_test`, `fail_fast.rs:111`; `result_line` is private). The target and
    source are those of the last `Running` line the log shows before that line, the target read
    as `replay.rs` reads `RUNNING`, without the hash.
  - In `run.rs`, the direct replay path knows its command, so it fills the target from the
    command's program. `test_with_plan` (`run.rs:841`) keeps the confirm run's `FailedTest` in a
    new private field of `Attempts`. `Tested::Recorded` carries it to the map builder.
  - `build_map`: a fallback mutant whose outcome is caught gets `Tests([index])` of the test
    whose target, source and name equal its `FailedTest`, in its package selection. When no test matches,
    or the outcome is missed or a timeout, its plan is `All`. An unviable mutant's plan is
    `None`. A confirm-path killer is added to the embedded mutant's plan; a `None` plan with a
    killer becomes `Tests([killer])`. Give `selection` the index of the selection whose key equals
    the mutant's `cargo test` argv, or `None`. A selection is `complete` when its collection ran
    no doctest (`CollectionReport::doctests`, `collect.rs:220`), no test's result is
    `Isolated::NoProfile`, no mutant's plan is `FullSuite(FileNotObserved)`, and every
    confirm-path killer was already among its mutant's planned tests.

**Departures, Batch B, Task 5.** RED: both tests failed in `coverage_scope_named`, at
`tests/main.rs:4941`, because the mutant's `plan` held no `tests` array. That is the `"all"` and
`"none"` plans Step 2 predicts.

| Departure | Why |
|---|---|
| `FailedTest::source` is `None` from both paths. `build_map` matches a failed test by target and name when its source is unknown, and only when exactly one test of the selection matches. Otherwise the plan is `All` | a classic test phase prints no artifact messages (design Measured 20), and a replayed command carries no source. Two tests of one target and name are a twin, which a unique match refuses |
| The confirm-path killer is the confirm run's `PhaseResult::failed_test`. `test_one` reads it from the last phase when the selection record says the full suite confirmed. `Attempts` is unchanged. `MutantTest` gains a `#[serde(skip)] confirm_killer`, so `schemata.json` does not change | the confirm run is a test phase like any other, so one field carries it. A second copy in `Attempts` would hold the same value |
| `Tested::Recorded` holds `Box<MutantTest>` | clippy's `large_enum_variant`, once `MutantTest` grew |
| `Runner::run_all_tests` runs the full suite as a test phase that names its first failure. The full-suite plan, the confirm run and the no-plan path call it. `replay` and `run_tests` also return the program of the first command that failed | the direct path knows its command. Three call sites had the same three lines |
| `fail_fast::failed_test` names the failure for both paths: the stopped test, else the first failure of a known test, with its binary from the caller or from cargo's last `Running` line before it. `replay::running_program` reads that line, and `schemata::replay` is `pub(crate)` for it | one rule for the classic and the direct path. `result_line` stays private |
| `ScenarioOutput` gains `record_failed_test`, which `Process::run` calls, beside `take_failed_test`. It also gains `log_len` and `log_since`, which `run_cargo`'s disk-full check now uses too | a private field needs a setter for `process.rs`. Reading a phase's log had one user and now has two |
| `MapInputs::mutants` say how each mutant was tested: `TestedBy::Plan`, with its confirm killer, or `TestedBy::Classic`, with its summary and failed test. An embedded mutant that fell back is `Classic` | the rules differ by path, and an enum keeps the two from mixing |
| A confirm killer the map can't name makes the plan `All` | the outcome rests on a test no index names |
| `FailedTest` is in `src/outcome.rs`, beside `PhaseResult` | its first user |
| `SelectionCoverage::doctests()`, for `complete` | the selection's doctest count was private |
| A timed-out test phase names no failed test. Batch B's first Task 5 commit named one, which was wrong: a test that failed before a timeout would have joined a confirm-path plan | a timeout is not a catch |

- [x] **Step 4: watch them pass.** Same command. Expected: 2 passed, 0 `SKIPPED`. Batch B: 2 passed,
  0 `SKIPPED`.

- [x] **Step 5: commit.**

```
cargo fmt --all && cargo clippy --all-targets --all-features -- -D warnings
git commit -m 'Give the map each fallback mutant'"'"'s first failing test and each confirm-path killer' -- src/process.rs src/output.rs src/outcome.rs src/cargo.rs src/schemata/run.rs src/schemata/coverage/map.rs tests/main.rs
```

- [x] **Batch B end:** `df -h /System/Volumes/Data`, then the whole suite. Report counts, the
  `SKIPPED` count, and each RED line. Batch B, at `7ec047a`, with 18 GiB free: 687 passed, 3 skipped
  (`#[ignore]`d), 0 failed, `SKIPPED` 0. That is Batch A's 678 and the batch's 9 new tests.

---

## Task 6: read both sides of the diff (Batch C)

**Files:** create `src/scope/diff.rs`. Modify `src/scope/test_util.rs` (`unified`).

- [x] **Step 1: write the interface.**

```rust
/// The lines one file's diff changes, read on both sides.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct FileChange {
    /// Its path at the head, or at the base for a deleted file, from the tree root.
    pub path: Utf8PathBuf,
    /// Its path at the base, or `None` for an added file. It differs from `path` for a
    /// rename.
    pub base_path: Option<Utf8PathBuf>,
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
text with each hunk's head lines replaced by its base lines at the hunk's stated head range; a
file the diff does not name is its head text; a `.rs` patch with no hunks, or a hunk whose head
lines differ at its stated range, is `FullInput::BaseText`. `Changes::check_head(&self, read:
impl Fn(&Utf8Path) -> Option<String>) -> Result<(), DiffFilterError>` checks every file the diff
names this way, Rust or not, and fails as `--in-diff` fails on a mismatched diff. Add
`BaseText { file: String }` to `FullInput`.

In `test_util.rs`:

```rust
/// The unified diff from `base` to `head` of one file at `path`, with `a/` and `b/`
/// prefixes, as `git diff` writes it.
pub(crate) fn unified(path: &str, base: &str, head: &str) -> String
```

- [x] **Step 2: write the failing tests** in `diff.rs`'s `mod test`.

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

```rust
#[test]
fn a_rename_keeps_its_base_path_and_a_reverse_that_needs_fuzz_is_base_text() {
    let renamed = indoc! {"
        diff --git a/src/old.rs b/src/new.rs
        similarity index 80%
        rename from src/old.rs
        rename to src/new.rs
        --- a/src/old.rs
        +++ b/src/new.rs
        @@ -1,3 +1,3 @@
         fn a() {}
        -fn b() {}
        +fn b2() {}
         fn c() {}
    "};
    let changes = Changes::parse(renamed).unwrap();
    let path = Utf8Path::new("src/new.rs");
    assert_eq!(changes.files[0].path, path);
    assert_eq!(changes.files[0].base_path.as_deref(), Some(Utf8Path::new("src/old.rs")));
    let head = "fn a() {}\nfn b2() {}\nfn c() {}\n";
    assert_eq!(
        changes.base_text(path, Some(head)).unwrap(),
        "fn a() {}\nfn b() {}\nfn c() {}\n"
    );
    // The context line `fn c() {}` no longer matches. The default fuzz of 2 would apply it.
    let stale = "fn a() {}\nfn b2() {}\nfn c2() {}\n";
    // The hunk's lines are one line below their stated range. A search would find them.
    let shifted = "fn z() {}\nfn a() {}\nfn b2() {}\nfn c() {}\n";
    for head in [stale, shifted] {
        assert!(
            matches!(changes.base_text(path, Some(head)), Err(FullInput::BaseText { .. })),
            "{head:?}"
        );
    }
}
```

The second test runs the binary entry that design Measured 4 read but did not run. The fourth
holds the rename, the fuzz and the search (design, Part 2).

- [x] **Step 3: watch them fail.** `cargo nextest run --all-features -E 'test(/scope::diff::/)'`.
  Expected count once they compile: 4.

- [x] **Step 4: implement** with `flickzeug`, as `in_diff.rs` does. Strip an `a/` or `b/`
  prefix. A modified path of `/dev/null` takes the original path. `base_lines` and `head_lines`
  walk each hunk from `old_range().start()` and `new_range().start()`. `base_path` is the
  patch's original path. `base_text` builds the base by position from each hunk's
  `new_range()` and lines, and compares the head lines there first. Do not apply with
  `flickzeug`: `apply` defaults to a fuzz of 2 (`flickzeug-0.4.5/src/apply.rs:170-177`), and
  `find_position` (`:712-728`) tries every offset outward from the stated line, whatever the
  fuzz. **This step said `apply_with_config` with `max_fuzz: 0`. That was wrong:** the search
  still applies a stale hunk at another place. `unified` uses
  `similar::TextDiff::from_lines(base, head).unified_diff().header(…)`.

**Departures, Batch C, Task 6.** RED: all four tests failed against a stub that read no files.
Two failed at `changes.files[0]` with `index out of bounds`. The others failed at the file list
(`diff.rs:157`) and at the base text (`diff.rs:173`).

| Departure | Why |
|---|---|
| An added test, `check_head_refuses_a_diff_whose_head_side_differs_from_a_file_that_is_not_rust`. RED at `diff.rs:461` with a probe that skipped files that are not Rust, as `--in-diff` does. Reversed by an edit. Task 6's count is 5 | nothing else guards `check_head`. A break lets a stale diff of a data file through, and `--in-diff` never checks such a file |
| `in_diff::mismatched_line` is split out of `check_diff_new_text_matches`. `check_head` and `--in-diff` both call it. `in_diff.rs` is not in this task's file list | `check_head` fails as `--in-diff` fails, with the same message |
| `Changes` holds its hunks owned, in private `Patch`, `Hunk` and `HunkLine` types, each line with its line ending | the interface gives `Changes` no lifetime, and `flickzeug`'s patches borrow the diff text |
| `base_text` reads a `None` head text as empty. A file the diff does not name, with `None`, is empty text | a deleted file and an absent file then take one path |
| `check_head` skips a deleted file and a patch with no hunks. A file with hunks that `read` gives `None` for is `MismatchedDiff` | neither has head lines to check. The diff says the second file exists at the head, and it does not |
| An empty diff parses as `Changes` with no files. A patch that names no file on either side is `InvalidDiff` | the plan did not say. The caller decides what an empty diff means, as `--in-diff` does with `EmptyDiff` |

- [x] **Step 5: watch them pass.** Expected: 4 passed. Batch C: 5 passed, with the added test.

- [x] **Step 6: commit.**

```
cargo fmt --all && cargo clippy --all-targets --all-features -- -D warnings
git add src/scope/diff.rs
git commit -m 'Read both sides of a diff, every file included' -- src/scope/diff.rs src/scope/mod.rs src/scope/test_util.rs
```

---

## Task 7: map the map's lines onto the base (Batch C)

**Files:** create `src/scope/lines.rs`.

- [x] **Step 1: write the interface.**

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

- [x] **Step 2: write the failing test.** This is pure computation, so it pins known values.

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

- [x] **Step 3: watch it fail.** `cargo nextest run --all-features -E 'test(/scope::lines::/)'`.
  Expected count: 1.

- [x] **Step 4: implement** with `similar::capture_diff_slices` over the map's hashes and
  `line_hashes(base_text)`. `similar` is already a dependency (design Measured 12).

**Batch C, Task 7.** RED at `lines.rs:62`, `left: None`, `right: Some(1)`, against a stub that
paired no lines. GREEN: 1 passed. No departure.

- [x] **Step 5: watch it pass. Step 6: commit.**

```
cargo fmt --all && cargo clippy --all-targets --all-features -- -D warnings
git add src/scope/lines.rs
git commit -m 'Map the coverage map'"'"'s lines onto the base by their hashes' -- src/scope/lines.rs src/scope/mod.rs
```

---

## Task 8: the core resolution rules (Batch C)

**Files:** create `src/scope/resolve.rs`. Modify `src/scope/mod.rs` (`Probed`, `ForeignNames`
stub), `src/scope/tree.rs` (lookups), `src/scope/test_util.rs`.

- [x] **Step 1: write the interface.**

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
    /// Lines whose function extents in the map are marked: a `macro_rules!` definition
    /// or invocation.
    Lines { file: Utf8PathBuf, first: usize, last: usize },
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
}
```

```rust
/// What the compiled probe measured about where coverage lands for code a
/// `macro_rules!` invocation generates (`docs/work/coverage-scope/design.md`, Measured 16).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Probed {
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
/// `names LIMIT`, `module use`, `calls src/lib.rs: rate`, `macro getter`, `derived Point`,
/// `newly_viable Default for Unit`, `literal data/greeting.txt` or `displaced 1`.
pub(crate) fn why(&self, target: &str) -> Vec<String>

/// The kind of the full input, as in `schemata.json`, if the resolution is one.
pub(crate) fn full(&self) -> Option<&'static str>
```

`test_util.rs` gains `resolved(base, head)`, `resolved_with(base, head, foreign)` and
`resolved_probed(base, head, probed)`. Each builds both trees with `tree`, joins `unified` for
every path in either list (an absent file is empty text), parses the diff, and calls `resolve`.
The defaults are `ForeignNames::from_names(["len", "clone", "to_string", "fmt", "drop"])` and
`Probed` with both macro flags false.

- [x] **Step 2: write the failing tests** in `resolve.rs`'s `mod test`.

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
```

```rust
#[test]
fn a_renamed_rust_file_runs_full() {
    let base = tree(&[("src/lib.rs", "mod old;\n"), ("src/old.rs", "pub fn a() {}\npub fn b() {}\n")]);
    let head = tree(&[("src/lib.rs", "mod new;\n"), ("src/new.rs", "pub fn a() {}\npub fn b2() {}\n")]);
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
```

The inner attribute in the module test is `allow`, not `cfg`: a changed `cfg` line runs full
(the cfg test). The `cfg_attr` row is the `cfg_attr(…, derive(…))` case. Without the rename
test, a renamed file's base side resolves at its new path, where the base has nothing, and marks
nothing.

- [x] **Step 3: watch them fail.** `cargo nextest run --all-features -E 'test(/scope::resolve::/)'`.
  Expected count once they compile: 9.

- [x] **Step 4: implement.** Doc comment for `resolve`, verbatim:

```rust
/// Resolve every changed line to marks.
///
/// A deleted or replaced base line resolves at the base. An inserted head line resolves
/// at the head, to the item that holds it there, which then maps to the base by its path.
/// A whole new item marks nothing, except through the displacement shapes. A blank line or
/// a comment between items marks nothing: attributes and doc comments belong to their
/// item. Any other line that no item holds runs every mutant.
///
/// The first input no rule resolves stops the resolution, and is returned.
```

INTENT, in `resolve.rs` and `tree.rs`:
- `Tree` gains `item_at(file, line) -> Option<ItemRef>`, the innermost item holding the line.
  A `mod`, `impl` or `trait` holds its own header lines, its attributes and its closing brace; a
  line inside its body that no child item holds is in no item.
- A line in a function marks the function, `Changed`.
- A line in a named item that is not a function marks every function whose tokens hold its
  identifier, `Names`. Named items are `const`, `static`, `struct`, `enum`, `union`, `type`, a
  `trait` header, `ImplItem::{Const, Type, Macro}`, `TraitItem::{Const, Type, Macro}`, a
  `TraitItem::Fn` with no body, and every foreign item. Read a function's identifiers from its
  token stream with `quote::ToTokens`, so macro bodies count. Task 10 replaces this rule for a
  derived type.
- A name includes its `use … as` renames and its `type` aliases, followed to a fixed point.
- A changed `cfg` or `cfg_attr` attribute line is `FullInput::CfgChanged { file, line }`.
- A non-blank line that is not a comment and that no item holds is
  `FullInput::UnheldLine { file, line }`.
- A renamed `.rs` file (`base_path` differs from `path`) is
  `FullInput::RenamedFile { file, base_path }`. A renamed file that is not Rust is a change at both
  paths (Task 14).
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

**Departures, Batch C, Task 8.** RED: all nine tests failed against a stub `resolve` that marked
nothing. The first, at `resolve.rs:157`, was `a_changed_function_body_marks_that_function_only`.
The renamed-file test failed at `resolve.rs:359`, on `full()` being `None`.

| Departure | Why |
|---|---|
| An added test, `a_changed_item_marks_the_functions_that_name_its_type_alias`. RED at `resolve.rs:566`, `left: {}`, with a probe that dropped the alias arm. Reversed by an edit. Task 8's count is 10 | the plan's tests guard `use … as` renames and not `type` aliases. A break under-selects with no signal |
| `item_at` returns `Option<&Item>`, not an `ItemRef`. `Item` has `path`, `module`, `lines` and an `ItemKind`: `Function`, `Named`, `Use`, `Module`, `Macro` or `Verbatim`. `Refers` says what a named item's tokens name | the plan named the return type only |
| The tree indexes every item, and each function's identifiers, as it parses. The map writer's tree holds them too | one walk sets every item's path and module the same way. A second walk at resolve time would repeat the namespace logic |
| Items inside a function's body are not indexed, except nested functions | a line there is the function's, `Changed`. A `use` in a body would otherwise mark its whole module |
| A module-level item marks the functions of its module and of every module inside it, in its file. An inline module's header and inner attributes are in that module. A `mod foo;` is in the module that declares it. A file's inner attributes, `//!` included, are in the file's top level | a `use` reaches a nested `mod tests` through `use super::*` |
| An item-position macro, and tokens `syn` keeps verbatim, are `UnheldLine` | Task 9 resolves macros. Until then no rule holds such a line, so it runs full |
| A `.rs` patch with no hunks that is not a rename is `BaseText` in `resolve` too | its base is unknown wherever it is read |
| A changed `const fn` marks the functions that name the consts and statics computed from it. It does not mark the functions that name the `const fn` itself | those are its callers, which are the caller rule's (Task 11) |
| A `names` mark carries the changed item's name, such as `names LIMIT`, whatever derived name the function holds | it says which change marked the function |
| Associated types are named items that no name derives through. Only a free `type` alias extends a name | an associated type such as `Output` is common enough to mark half a tree |
| A `.rs` file no crate root reaches resolves nothing here | it is not code. Task 14 reads it through the literal rule |
| `ForeignNames::from_names` takes `[&str; N]`. `Resolver` keeps `foreign` and `probed` unread | the plan's calls pass arrays. Tasks 9 and 11 read the two fields |
| `#[expect(clippy::trivially_copy_pass_by_ref)]` on `resolve` and `test_util::resolved_probed` | the plan's verbatim tests pass `&Probed`. The private helper takes `Probed` by value |
| `test_util::set` loses its `#[expect(dead_code)]` | the resolution tests use it now |

- [x] **Step 5: watch them pass.** Expected: 9 passed. Batch C: 10 passed, with the added test.

- [x] **Step 6: commit.**

```
cargo fmt --all && cargo clippy --all-targets --all-features -- -D warnings
git add src/scope/resolve.rs
git commit -m 'Resolve changed lines to the functions whose tests they mark' -- src/scope/resolve.rs src/scope/mod.rs src/scope/tree.rs src/scope/test_util.rs
```

- [x] **Batch C end:** `df -h /System/Volumes/Data`, then the whole suite. Report counts and each
  RED line. Batch C, at `2c5686f`, with 16 GiB free: 704 passed, 3 skipped (`#[ignore]`d), 0 failed,
  `SKIPPED` 0. That is Batch B's 687 and the batch's 17 new tests: the carried map test, 5 in
  `scope::diff`, 1 in `scope::lines` and 10 in `scope::resolve`.

---

## Task 9: macros and `Drop` (Batch D)

**Files:** modify `src/scope/resolve.rs`, `src/scope/mod.rs` (`PROBED`, new `FullInput` kinds).

The tests pass `Probed` values, so they cover every branch. Production code reads only `PROBED`.

- [x] **Step 1: write `PROBED`** in `src/scope/mod.rs`, verbatim:

```rust
/// Where coverage lands for the code a `macro_rules!` invocation generates, measured in
/// `docs/work/coverage-scope/design.md`, Measured 16: an item-position invocation's
/// functions have their regions in the definition, none at the invocation. Run that probe
/// again before changing this.
pub(crate) const PROBED: Probed = Probed {
    macro_at_invocation: false,
    macro_at_definition: true,
};
```

Add to `FullInput`: `NewDropImpl { file: String, line: usize, item: String }` and
`ItemMacro { file: String, line: usize }`. `Target` gains, verbatim:

```rust
    /// Every mutant of a package whose map plan is `none`. A new impl or an added derive
    /// can make such a mutant compile, or reach it.
    NoneMutants { package_dir: Utf8PathBuf },
```

`Why` gains `NewlyViable(String)`, the impl or derive, rendered `newly_viable <item>`.
`Resolution::marked` renders `NoneMutants` as `none-plan mutants in <package_dir>`, with `.` for
the tree root.

- [x] **Step 2: write the failing tests** in `resolve.rs`'s `mod test`.

```rust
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
    // An expression-position use has its coverage at its call site, inside its caller
    // (design, Measured 16). Its definition marks the caller by name, wherever coverage
    // of item-position invocations lands.
    let expression = ("assert!($x > 0)", "assert!($x >= 0)");
    for probed in [&AT_INVOCATION, &AT_DEFINITION, &NOWHERE] {
        let resolution = getters_change(expression.0, expression.1, probed);
        assert_eq!(resolution.marked(), set(["src/lib.rs: uses_check"]), "{probed:?}");
        assert_eq!(resolution.why("src/lib.rs: uses_check"), ["names check!"], "{probed:?}");
    }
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

The first test's last loop is the expression-position case. Without it, a changed `check!`
marks nothing, whatever the probe says.

- [x] **Step 3: watch them fail.** Filter `test(/scope::resolve::/)`. Expected count: 11, of which
  the 2 new ones fail. Batch D: 12, with Batch C's added test, of which the 2 new ones failed.

- [x] **Step 4: implement.** INTENT:
- **Macros.** A changed `macro_rules!` item marks two things. Its item-position invocations
  resolve as a changed invocation does. Every function whose tokens hold `<name>!` is marked, why
  `Names("<name>!")`. A changed item-position invocation, or one that a changed definition
  reaches: with `macro_at_invocation`, a `Lines` mark over the invocation's lines; with
  `macro_at_definition` and a definition in the tree, a `Lines` mark over the definition's lines.
  With neither available, `ItemMacro`. Both flags give both marks. Why: `Macro(<name>)`.
- **`Drop`.** A new `impl Drop for T`, where `T` names a type the base has, is `NewDropImpl`.
- **Newly viable.** A new `impl Trait for T` of any other trait, where `T` names a type the base
  has, marks `NoneMutants` for `T`'s package, why `NewlyViable("<Trait> for <T>")`.

**Departures, Batch D, Task 9.** RED: both new tests failed against Batch C's resolver.
`a_changed_invocation_or_macro_rules_resolves_where_the_probe_found_its_coverage` failed at
`resolve.rs:673`, `left: {}`, `right: {"src/lib.rs:5-5"}`.
`a_new_drop_impl_for_a_type_the_base_has_runs_full` failed at `resolve.rs:728`, `left: None`,
`right: Some("new_drop_impl")`.

| Departure | Why |
|---|---|
| `ItemKind::Macro` carries a `MacroItem`: the macro's name, and whether the item is a `macro_rules!` definition. `ItemKind::Impl { self_type, trait_name }` replaces `Module("impl")`. An impl's path is its namespace segment, such as `<Guard as Drop>`. The commit includes `tree.rs` | the rules read a macro's name and an impl's trait. A head impl maps to the base by its path, as other items do |
| A function's identifiers hold `<name>!` for each macro its tokens invoke. An invocation's `!` stands alone. The `!` of `!=` is joined | the `names check!` mark reads them |
| A head line in a macro item maps to the base through a line of the item that the diff did not insert. An invocation whose every line is new marks nothing | a macro item has no path. A wholly new invocation is a new item |
| A new inherent impl marks nothing. A new trait impl for a type the base does not have marks nothing | both add functions that no test executed at the map. The displacement shapes are Task 12's |
| Until Task 10, "a type the base has" is a named item of that name whose name derives through nothing or through an alias | Task 9 has no type index |
| `ItemMacro` names the changed line. For an invocation that a changed definition reaches, it names the invocation's first line | the line says which input ran full |
| A changed definition with no item-position invocation gives no `Lines` mark. It marks only the functions that name `<name>!` | the test's `check!` case. The definition's own extent holds no function |
| `#[expect(clippy::trivially_copy_pass_by_ref)]` on the verbatim helper `getters_change` | it takes `&Probed`, as Batch C's `resolved_probed` does |

- [x] **Step 5: watch them pass.** Expected: 11 passed. Batch D: 12 passed. The `scope::` filter
  and the coverage map's tests: 28 passed.

- [x] **Step 6: commit.**

```
cargo fmt --all && cargo clippy --all-targets --all-features -- -D warnings
git commit -m 'Resolve macros where the probe found their coverage and by name, and run a new Drop impl full' -- src/scope/resolve.rs src/scope/mod.rs
```

---

## Task 10: the type-name rule (Batch D)

**Files:** create `src/scope/typename.rs`, `src/scope/paths.rs`. Modify `src/scope/resolve.rs`,
`src/scope/tree.rs` (types, `type` aliases, `use … as`), `src/scope/mod.rs` (`FullInput`).

The design's Part 2, "The type-name rule", is the contract. Measured 15 is why a derived type
cannot resolve by extent. Measured 17 is why this rule replaced the full fallback.

- [x] **Step 1: write the interface.** `FullInput` gains `UnattributedDerive { file: String, line:
  usize }`, `UnknownGenerator { file: String, line: usize, item: String, generator: String }` and
  `MacroDerivedType { file: String, line: usize, macro_name: String }`. `Why` gains
  `Derived(String)`, rendered `derived <type>`.

In `typename.rs`, the companion table, verbatim:

```rust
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
/// `sea-orm-macros` 2.0.2's source (design, Part 2, rule 4).
const SEA_ORM_ENTITY: &[&str] = &[
    "Entity", "Column", "PrimaryKey", "Relation", "ActiveModel", "ActiveModelEx", "Model", "ModelEx",
];
```

Before you commit the table, read the entity macros in the `sea-orm-macros` source that the
registry serves for its `max_stable_version`. Add any other type they define in the item's module.
Record the version and what you read in the batch report. **The table listed four names until the
plan review. That was wrong:** 2.0.2 also defines `PrimaryKey`, `Relation` and `ActiveModelEx`,
and its derives require a `ModelEx`, which rbp's dense entities construct.

- [x] **Step 2: write the failing tests** in `resolve.rs`'s `mod test`.

```rust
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
        ("#[derive(Debug, Clone, PartialEq)]", "#[derive(Debug, Clone)]"),
        ("rename = \"x_pos\"", "rename = \"x\""),
        ("pub struct Point {", "#[serde(deny_unknown_fields)]\npub struct Point {"),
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
        assert_eq!(resolution.why("src/lib.rs: length"), ["derived Path"], "{to:?}");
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
        ("fields! { Alpha, Beta, }", "fields! { Alpha, Beta, Gamma, }", "src/lib.rs:1-6", "first", "derived Field"),
        // The definition itself.
        (
            "pub enum Field { $($variant,)* }",
            "pub enum Field { $($variant,)* Other, }",
            "src/lib.rs:1-6",
            "first",
            "derived Field",
        ),
        // A row of an invocation that binds the emitted name.
        ("pub State { Open, Shut, }", "pub State { Open, Shut, Ajar, }", "src/lib.rs:8-14", "open", "derived State"),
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
        assert_eq!(resolution.marked(), set([definition, function.as_str()]), "{to:?}");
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
```

The first test's five edits are the ways a derived type changes: a field, an inserted field, the
derive list, a helper, and an inserted outer attribute. The inserted field is the common case: it
has no base-side line (design, Measured 15). `tests::origin_is_zero` names `Point` only inside
`assert_eq!`'s tokens. `first` names it only through the `Pt` rename. `length` reaches it only
through `Path`'s field, whose `Shared` alias hides it. `Point::is_origin` names nothing but `self`.
`ORIGIN` at line 19 is a `static` whose initializer is not a function, so it is marked by extent,
and `shared_x` through the static's name. **The test had four edits, and no `self` method or
`static`, until the adversarial review. That was wrong:** Measured 17's replay counted `self` and an inserted outer
attribute, so the plan specified a narrower rule than the one measured. The last test is
displacement shape 4, which this rule now resolves. The last is the one inference shape the rule
marks (design, Measured 18): the test names no T\* type and calls no helper that does.

- [x] **Step 3: watch them fail.** Filter `test(/scope::resolve::/)`. Expected count: 17, of which
  the 6 new ones fail. Batch D: 18, with Batch C's added test, of which the 6 new ones failed.

- [x] **Step 4: implement.** Doc comment on the entry point in `typename.rs`, verbatim:

```rust
/// Mark what a change to a derived type can reach (design, Part 2, the type-name rule).
///
/// A derived impl has no `syn` item and no coverage (design, Measured 15). So a change to a
/// derived type marks every function whose tokens name a type of `T*`: the changed types,
/// the companions their macros generate, and every type whose fields or variants hold a
/// `T*` type, with `type` aliases expanded. The tokens include the raw tokens of macro
/// invocations, where 90 of the 7,629 functions in Measured 17 named the type and nowhere
/// else.
```

INTENT:
- **`tree.rs`** indexes every struct, enum and union with its module path, its derive names (from
  `derive(…)` and `cfg_attr(…, derive(…))`), its outer attributes and its lines, outer attributes
  and doc comments included. It indexes each field's and variant's `syn::Type`, each `type` alias
  with its right side, each `use … as` rename, each glob `use` of an enum's variants, and each
  `const` and `static` with its type and initializer.
- **`paths.rs`** resolves a name in a file: a definition in the same file, then one a `use` brings
  in, then one a qualifier names. It returns `Resolved(defs)` or `Ambiguous(every definition of
  the name)`. This rule treats `Ambiguous` as every definition. Task 11's caller rule treats it as
  nothing. It is the first of its two users, so it lives on its own now.
- **T.** A base-side changed line, or an inserted head line that resolves to an item the base has,
  on any line a derived type holds: header, generics, `where`, an outer attribute or doc comment,
  the derive list, a helper, a field or a variant. A `cfg` or `cfg_attr` line is Task 8's
  `CfgChanged` first. For a
  `macro_rules!` whose transcriber holds a `derive(…)` on a `struct`, `enum` or `union`: a changed
  row of an item-position invocation adds the name it emits, and a changed definition adds every
  name it emits. The name is a literal identifier after the keyword in the transcriber, or the
  invocation's binding of a `$name:ident` that the matcher puts after nothing but
  `$(#[$m:meta])*` and an optional `$v:vis`. Anything else is `MacroDerivedType`.
- **T\*.** Add every struct, enum or union of the parsed packages whose fields or variants hold a
  `T*` type, to a fixed point. Walk a field's type whole, generic arguments included. Expand a
  `type` alias first. Resolve each name with `paths.rs`. Each type that joins, T's included, adds
  its `COMPANIONS` names in its module.
- **Marks.** Every function whose token stream, read with `quote::ToTokens`, holds an identifier
  that resolves to a `T*` type, a `type` alias of one, a `use … as` rename of one, or a variant
  of a `T*` enum under a glob `use` of its variants. A function in `impl X` or `impl Trait for X`
  names `X`. One mark per function and type, why `Derived(<type>)`. A `const` or `static` whose
  type or initializer names a `T*` type gets a `Lines` mark over its lines, and joins the names
  the named-item rule extends through, so every function that names it is marked. In a file that
  names a `T*` type, a test function or test helper holding an assignment whose left side is a
  field or an indexed field, and whose right side calls a path ending in `from_str`,
  `from_slice`, `from_value` or `from_reader` with no turbofish, is marked, why `Derived(<type>)`
  for each `T*` type its file names. This rule replaces the named-item rule for a line of a
  derived type.
- **Full inputs.** A changed line holding `derive(` that no parsed item holds is
  `UnattributedDerive`, before the macro rules see it. Any change to an item that carries an
  attribute macro outside `COMPANIONS` is `UnknownGenerator`. An attribute
  macro is a non-built-in outer attribute whose path has more than one segment, or any non-built-in
  outer attribute on an item with no derive. Keep the built-in list as a `const` with a comment
  naming the Rust reference's "Built-in attributes index" as its source.
- **An added derive name** on an item the base has also marks `Target::NoneMutants` for its package
  (Task 9).
- Visibility: `pub(crate)` for what `resolve.rs` calls, private for the rest.

**Departures, Batch D, Task 10.** RED: all six new tests failed against Task 9's resolver.

| Test | RED |
|---|---|
| `a_change_to_a_derived_type_marks_what_names_it_or_a_type_that_holds_it_aliases_included` | `resolve.rs:976`. The named-item rule marked only `first`, `origin` and `tests::origin_is_zero` |
| `a_change_to_an_entity_model_marks_what_names_its_generated_companions` | `resolve.rs:1021`, `left: {}` |
| `a_change_to_a_macro_that_emits_a_derived_type_marks_what_names_the_type` | `resolve.rs:1089`, `left: {"src/lib.rs:1-6"}`, without `first` |
| `a_derived_type_the_rule_cannot_compute_runs_full` | `resolve.rs:1128`, `left: None`, `right: Some("unknown_generator")` |
| `a_derive_replaced_by_a_manual_impl_marks_what_names_the_type` | `resolve.rs:1152`, `left: ["names P"]`, `right: ["derived P"]` |
| `a_test_that_assigns_an_unturbofished_deserialize_into_a_field_is_marked` | `resolve.rs:1176`, `left: {}` |

**The companion table was read from `sea-orm-macros` 2.0.4.** That is the registry's
`max_stable_version` on 2026-12-02. 2.0.4 defines more than the plan's eight names.
`DeriveEntityModel` defines `Entity`, `Column`, `PrimaryKey` and `ActiveModel`
(`derives/entity_model.rs:141`, `:554`, `:601`; `derives/active_model.rs:84`).
`#[sea_orm::model]` (`lib.rs:1398`, `derives/model_ex.rs:21`) keeps `Model`, adds `ModelEx`, and
derives `DeriveModelEx` and `DeriveActiveModelEx` on it. Those define `Relation` and
`RelatedEntity` (`model_ex.rs:1353`, `:1366`), `TypedColumn` and the const `COLUMN`
(`typed_column.rs:92`, `:101`), `EntityLoader`, `EntityReverse`, `EntityLoaderWith`,
`EntityLoaderNest` and the trait `EntityLoaderWithParam` (`entity_loader.rs:749-792`), and
`ActiveModelEx` (`active_model_ex.rs:844`).

| Departure | Why |
|---|---|
| An added test, `a_derived_type_marks_where_a_name_resolves_to_it_and_where_a_name_is_ambiguous`. It was written after `paths.rs`. RED at `resolve.rs:1383` with a probe that took every definition of each name: it marked `own`, `elsewhere` and `theirs`, and not `shut`. Reversed by an edit. Task 10's count is 19 | the plan's tests hold one definition per name, so none fails when resolution stops narrowing or stops reading a glob of an enum's variants. A break over-selects or under-selects with no signal |
| `SEA_ORM_ENTITY` holds the 16 names above, and its doc names 2.0.4 and what each macro defines | read from the source the registry serves. `COLUMN` is a const and `EntityLoaderWithParam` a trait: a function that names either reaches code generated from the model's fields |
| `sea_orm::compact_model` is not a key. A change to a compact model is `unknown_generator` | the plan's table has two keys. rbp uses `#[sea_orm::model]` only. Adding the key is one line if a consumer needs it |
| `unknown_generator` applies to a struct, enum, union or `type` alias, never to a function | design rule 6 is under the type-name rule. On functions, `#[tokio::test]` would run every change to an async test full |
| A type is derived when it has a derive, or an attribute macro in `COMPANIONS`, at the base or at the head. Any other type stays on the named-item rule | a `#[sea_orm::model]` struct need not carry a derive. A type the head gives its first derive is a changed derived type |
| A changed `derive(` line in a `macro_rules!` definition goes to rule 5, not `unattributed_derive`. One in an invocation, in verbatim tokens or in no item is `unattributed_derive` | rule 5 attaches a definition's derive to the types it emits |
| A qualified name resolves only through its qualifier. A qualifier that names a type means nothing, because the name is an associated item or a variant. A qualifier the tree does not hold, or a module that holds no such name, is ambiguous | the same-file step would resolve `other::Point` to a local `Point` |
| A `use` resolves a name only in its own inline module. A module's own `use` items are followed as re-exports, to a depth of 8. A binding that does not settle the name leaves it ambiguous | `rustc` scopes a `use` to its module. Ambiguous is the safe side for this rule |
| A `type` alias is a definition. It joins T\* when its right side holds a T\* type, and a function that names it is marked `derived <alias>` | the field walk then expands aliases with no second pass |
| Test code is a function with an attribute whose last segment is `test`, one under `#[cfg(test)]` or `#[cfg(all(…, test, …))]` on itself or on an enclosing module, inline or declared, or one in a file with a `tests` path component | the plan named "a test function or test helper" only |
| A file names a T\* type when it defines one, or a function, `const`, `static` or type in it names one | the inference rule's file test |
| The deserializer call may sit under method calls, `?`, `.await` or parentheses | the plan's own test assigns `serde_json::from_str("{}").unwrap()` |
| A transcriber emits a type when a `struct`, `enum` or `union` follows a `#[…]` that holds `derive`. The bindable metavariable is the first `$x:ident` after an optional `$(#[$m:meta])*` and an optional `$v:vis`. An invocation binds it with the identifier after its outer attributes, doc comments included, and `pub` or `pub(…)` | the plan stated the shapes. These are how the tokens are read |
| An added derive marks `NoneMutants` for the type's package only | Task 13's selection adds each package in `packages.dependents` |
| `Refers::Value` is a struct variant: the initializer's identifiers, and the paths its type and initializer hold | the named-item rule reads the first, the type-name rule the second |
| `BUILT_IN` adds `unsafe`, which wraps a built-in such as `no_mangle`. Tool attributes are those the reference's "Tool attributes" lists: `clippy`, `rustfmt`, `diagnostic`, `miri` and `rust_analyzer` | the index omits both |
| Task 9's `new_impl` still finds "a type the base has" as a named item of that name | it needs no derive information |

- [x] **Step 5: watch them pass.** Expected: 17 passed. Batch D: 19 passed, with Batch C's and
  Batch D's added tests. The `scope::` filter and the coverage map's tests: 35 passed. The
  binary's unit tests: 518 passed, 1 skipped.

- [x] **Step 6: commit.**

```
cargo fmt --all && cargo clippy --all-targets --all-features -- -D warnings
git add src/scope/typename.rs src/scope/paths.rs
git commit -m 'Resolve a change to a derived type to the functions that name it or a type that holds it' -- src/scope/typename.rs src/scope/paths.rs src/scope/resolve.rs src/scope/tree.rs src/scope/mod.rs
```

- [x] **Batch D end:** `df -h /System/Volumes/Data`, then the whole suite. Report counts and each
  RED line. Batch D, at `9a9744a`, with 22 GiB free: 713 passed, 3 skipped (`#[ignore]`d), 0
  failed, `SKIPPED` 0. That is Batch C's 704 and the batch's 9 new tests: 2 in Task 9, and 7 in
  Task 10 with its added test.

---

## Task 11: callers (Batch E)

**Files:** create `src/scope/callers.rs`, `src/scope/foreign.rs`. Modify `src/scope/resolve.rs`.

- [x] **Step 1: write the interface** in `foreign.rs`:

```rust
/// Method names that code outside the workspace also defines, so a call by that name
/// may reach that code rather than the workspace's.
///
/// Read from a word-bounded `fn <name>` in any dependency's source, or in the standard
/// library's source under `<sysroot>/lib/rustlib/src/rust/library`, which `rust-src`
/// installs. Without that directory every name is ambiguous (design, Part 1, probe (c)).
pub(crate) struct ForeignNames { /* private */ }

/// Whether method callers resolve, as `scope.method_callers` records it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub(crate) struct MethodCallers {
    pub resolved: bool,
    /// Why not, naming the directory that was looked for.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
}
```

`ForeignNames::scan(dependency_dirs: Vec<Utf8PathBuf>, sysroot: Option<&Utf8Path>) ->
ForeignNames` records the directories. On the first query it reads every `.rs` file under them
once and keeps every word-bounded `fn <name>`, in a `OnceLock<HashSet<String>>`, so the type is
`Send + Sync`. `is_ambiguous(&self, name: &str) -> bool`. `method_callers(&self) ->
MethodCallers`. `from_names` and `unknown` for tests and for a caller that already knows.

- [x] **Step 2: write the failing tests.** In `foreign.rs`:

```rust
/// Write a sysroot under `dir` whose `rust-src` library defines `len`, `write` and `push`,
/// as the real one does, and return its path.
fn sysroot_with_library(dir: &Utf8Path) -> Utf8PathBuf {
    let sysroot = dir.join("sysroot");
    let library = sysroot.join("lib/rustlib/src/rust/library");
    for (file, text) in [
        ("core/src/slice/mod.rs", "impl<T> [T] {\n    pub const fn len(&self) -> usize { 0 }\n}\n"),
        ("std/src/io/mod.rs", "pub trait Write {\n    fn write(&mut self, buf: &[u8]) -> usize;\n}\n"),
        ("alloc/src/vec/mod.rs", "impl<T> Vec<T> {\n    pub fn push(&mut self, value: T) {}\n}\n"),
    ] {
        let path = library.join(file);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }
    sysroot
}

#[test]
fn with_rust_src_the_standard_library_s_method_names_are_ambiguous_and_others_are_not() {
    let dir = tempfile::tempdir().unwrap();
    let root = Utf8Path::from_path(dir.path()).unwrap();
    let sysroot = sysroot_with_library(root);
    let dep = root.join("dep");
    std::fs::create_dir_all(dep.join("src")).unwrap();
    std::fs::write(
        dep.join("src/lib.rs"),
        "impl Meter {\n    pub fn frobnicate(&self) {}\n}\n",
    )
    .unwrap();
    let foreign = ForeignNames::scan(vec![dep], Some(sysroot.as_path()));
    for name in ["len", "write", "push", "frobnicate"] {
        assert!(foreign.is_ambiguous(name), "{name}");
    }
    assert!(!foreign.is_ambiguous("frob"));
    assert!(!foreign.is_ambiguous("reading"));
    assert_eq!(
        foreign.method_callers(),
        MethodCallers {
            resolved: true,
            reason: None
        }
    );
}

#[test]
fn without_rust_src_every_method_name_is_ambiguous_and_the_record_says_where_it_looked() {
    let dir = tempfile::tempdir().unwrap();
    let sysroot = Utf8Path::from_path(dir.path()).unwrap().join("sysroot");
    std::fs::create_dir_all(&sysroot).unwrap();
    let foreign = ForeignNames::scan(Vec::new(), Some(sysroot.as_path()));
    assert!(foreign.is_ambiguous("reading"));
    let callers = foreign.method_callers();
    assert!(!callers.resolved);
    let reason = callers.reason.unwrap();
    assert!(
        reason.contains("rust-src") && reason.contains(sysroot.as_str()),
        "{reason}"
    );
}
```

These two are the pass condition of the design's probe (c), through an injected sysroot. Task 1
reads the real library.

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

- [x] **Step 3: watch them fail.** Filters `test(/scope::foreign::/)`, expected 2, and
  `test(/scope::resolve::a_(caller|method)/)`, expected 2.

- [x] **Step 4: implement** in `callers.rs`, called by `resolve` once the changed functions are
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

Resolve a path with Task 10's `paths.rs`. Follow `use` chains within the workspace to a
definition, at most 8 deep. A cycle or a dead end marks nothing. `ForeignNames::scan`'s
directories come from `cargo metadata`: every non-workspace package's manifest directory. The
sysroot comes from `rustc --print sysroot`. Task 15 wires them. When the library directory is
absent, the run reports once, at info, that method callers are not resolved, and why.
`scope.method_callers` records `MethodCallers`.

**Departures, Batch E, Task 11.** RED, with `foreign.rs`'s interface stubbed and no caller rule:

| Test | RED |
|---|---|
| `with_rust_src_the_standard_library_s_method_names_are_ambiguous_and_others_are_not` | `foreign.rs:112`, `len` not ambiguous |
| `without_rust_src_every_method_name_is_ambiguous_and_the_record_says_where_it_looked` | `foreign.rs:131`, `assertion failed: foreign.is_ambiguous("reading")` |
| `a_caller_by_a_resolved_path_or_a_unique_method_name_is_marked` | `resolve.rs:1418`, `left: {"src/lib.rs: rate"}` |
| `a_method_name_std_or_a_dependency_also_has_marks_no_caller` | passed at RED, because nothing marked a caller. After GREEN, a probe that dropped the `ForeignNames` check failed it at `resolve.rs:1442`, `left: {"src/lib.rs: Meter::len", "src/lib.rs: size"}`. Reversed by an edit |
| `a_caller_by_self_or_a_type_s_path_is_marked_and_an_unqualified_name_is_not`, added | written after `callers.rs`. A probe that made the type lookup return nothing failed it at `resolve.rs:1460`, `left: {"src/lib.rs: Gauge::level"}`. Reversed by an edit |

| Departure | Why |
|---|---|
| Step 3's filter `test(/scope::resolve::a_(caller\|method)/)` matches nothing. The tests are under `scope::resolve::test::`. The filter used is `test(/scope::resolve::test::a_(caller\|method)/)`: 3, with the added test | a filter that matches nothing passes |
| An added test, `a_caller_by_self_or_a_type_s_path_is_marked_and_an_unqualified_name_is_not` | the doc comment promises `Self` and a type's impls. No plan test reached that code |
| `ForeignNames` moves from `mod.rs`, where Batch C put a stub, to `foreign.rs`. `scope` re-exports it. It derives `Debug` only | its `OnceLock` cache. No caller compared or cloned it |
| `tree.rs` changes, and the commit includes it. `ItemKind::Function` gains `calls`, the paths its body calls, and `methods`, the method names its body calls, macro bodies included. `Item` gains `impl_of` and `is_free_function` | a call must be told from a mention, and `syn` keeps no tokens after the index. The body alone is read, so a signature is not a call |
| A method name resolves when it is defined once among the functions of every parsed package, not of one package | the same in one package. Across packages it refuses where another package defines the name too. An unresolved call marks nothing, which the design accepts |
| A path call that `paths.rs` does not resolve to a free function is read as `Type::name` or `Self::name`. Impl functions whose self type's last segment is the qualifier's last segment are the candidates. One candidate resolves. Two or more mark nothing | "a type's impls" in the doc comment. Free functions alone are `paths.rs` definitions, so an unqualified call never resolves to an associated function |
| Under the caller rule, `Resolved::Ambiguous` marks nothing. The type-name rule still takes every definition. `METER`'s `elsewhere` is the guard: `other_crate::rate` is ambiguous with one definition, `rate`, and is not marked | design L-3 |
| `ForeignNames::scan` logs at info, once, when it finds no library: `Method callers are not resolved: <reason>`. The reason names the library directory and `rust-src`. With no sysroot, it says the library was not looked for. `unknown()` says no names were read | `scan` runs once per run. Task 15 records `MethodCallers` in `scope.method_callers` |
| `paths.rs` is unchanged by Task 11, and the commit leaves it out | `Scope` resolves free functions as it is |

- [x] **Step 5: watch them pass. Step 6: commit.** Batch E: the `scope::` filter and the coverage
  map's tests, 40 passed.

```
cargo fmt --all && cargo clippy --all-targets --all-features -- -D warnings
git add src/scope/callers.rs src/scope/foreign.rs
git commit -m 'Mark the callers a resolved path or a unique method name names' -- src/scope/callers.rs src/scope/foreign.rs src/scope/paths.rs src/scope/resolve.rs src/scope/mod.rs
```

---

## Task 12: the three displacement shapes (Batch E)

**Files:** create `src/scope/displace.rs`. Modify `src/scope/resolve.rs`.

- [x] **Step 1: write the failing tests** in `resolve.rs`'s `mod test`.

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
```

- [x] **Step 2: watch them fail.** Filter `test(/scope::resolve::a_new_/)`. Expected: 6 match.
  The 4 new ones fail. Task 8's `a_new_function_or_comment…` and Task 9's `a_new_drop_impl…`
  pass.

- [x] **Step 3: implement** in `displace.rs`, called by `resolve` for each item the head has and
  the base lacks. Doc comment, verbatim:

```rust
/// Mark what a new item takes over with no call site changing
/// (`docs/work/coverage-scope/design.md`, Part 2):
///
/// 1. A new fn in `impl Trait for T`, where the workspace's `Trait` has a default of that
///    name: the default.
/// 2. A new inherent fn on `T` named like a method of a workspace trait `T` implements:
///    that method's impl for `T`, or the trait's default.
/// 3. A new item that a glob import would otherwise bring in: the shadowed item. Under a
///    glob from outside the workspace, whose names `syn` cannot list, or for a shadowed
///    item that is not a function, the functions of the module that name the new item's
///    identifier.
///
/// A derive replaced by a manual impl is the type-name rule's (`typename.rs`).
///
/// Each marks the tests that executed the target at the map's commit.
```

The design's fourth shape, a derive replaced by a manual impl, is Task 10's last test.

**Departures, Batch E, Task 12.** RED: the filter matched 7. The 4 new tests and the added one
failed against Task 11's resolver. Task 8's `a_new_function_or_comment…` and Task 9's
`a_new_drop_impl…` passed.

| Test | RED |
|---|---|
| `a_new_override_of_a_workspace_trait_default_is_shape_one` | `resolve.rs:1494`, `left: {}`, `right: {"src/lib.rs: Shape::sides"}` |
| `a_new_inherent_method_named_like_a_trait_method_is_shape_two` | `resolve.rs:1523`, `left: {}`, `right: {"src/lib.rs: <Cup as Named>::name"}` |
| `a_new_item_that_shadows_a_glob_import_is_shape_three` | `resolve.rs:1551`, `left: {}`, `right: {"src/lib.rs: a::helper"}` |
| `a_new_item_under_a_foreign_glob_marks_the_functions_of_its_module_that_name_it` | `resolve.rs:1597`, `left: {}`, `right: {"src/lib.rs: b::g"}` |
| `a_new_impl_block_displaces_as_a_new_method_in_an_existing_block_does`, added | `resolve.rs:1619`, `left: {}`, `right: {"src/lib.rs: <Cup as Named>::name"}` |

| Departure | Why |
|---|---|
| An added test, `a_new_impl_block_displaces_as_a_new_method_in_an_existing_block_does`. A new inherent impl block whose method is named like a trait method of the type is shape 2. A new `impl Trait for T` block that overrides a workspace default is shape 1, beside Task 9's `newly_viable` | Task 9 recorded that a new inherent impl marks nothing. The plan's shape tests add a method to a block the base has. The test's RED shows the new block marked nothing |
| Shape 3 has no new-impl-block case | it is about module-level items, not impls |
| Shapes 1 and 2 run for every new function in an impl, whether its block is new or not. Shape 1 then also marks a default for a type that had no impl of the trait | no call could reach that default on the type, so the mark costs selection time only |
| `paths.rs` gains `Scope::through_globs` and `Globbed`: what a module's glob `use` items bring in as one name, and whether a glob of a path the tree does not hold may bring it in | shape 3 resolves through globs only. `resolve` also takes a same-file definition in another module, which no glob imports |
| A glob of a workspace module that re-exports a foreign glob, such as `pub use serde_json::*`, counts as foreign. `Scope::re_exports_foreign` follows the module's glob re-exports, to a depth of 8, and a chain deeper than that counts as foreign. **This row said such a glob was not seen as foreign, and marked nothing. That was wrong:** it was an under-mark of shape 3. Batch F fixed it with the test `a_new_item_under_a_glob_that_re_exports_a_foreign_glob_marks_as_a_foreign_glob_does`, RED at `resolve.rs:1649`, `left: {}` | `in_module` follows a re-export glob only into the tree, so it can't settle a name from outside it. Fail closed, as a direct foreign glob does |
| `Displacement` indexes the base once per resolution, on the first new item. Its definitions are free functions and module-level named items, with each enum's variants | a new file of many items builds one index, not one per item |
| A new struct, enum, union or `type` alias goes through shape 3 from `type_line` | `type_line` handles a type's lines before the named-item arm, so a new type never reached it |
| A trait is a named item with no `TypeDef` at the trait's path. A trait's default is a function whose self type is `None` under that path | `ItemKind` has no trait kind |
| `Item::is_module_level` in `tree.rs`, which `is_free_function` now calls | shape 3 and the caller rule read the same test. The commit includes `tree.rs` and `mod.rs` |

- [x] **Step 4: watch them pass.** Filter `test(/scope::resolve::/)`. Expected: 23 passed. Batch E:
  27 passed, with the added tests of Batches C, D and E. The `scope::` filter and the coverage
  map's tests: 45 passed.

- [x] **Step 5: commit.**

```
cargo fmt --all && cargo clippy --all-targets --all-features -- -D warnings
git add src/scope/displace.rs
git commit -m 'Mark the targets a new item takes over, by the three displacement shapes' -- src/scope/displace.rs src/scope/resolve.rs
```

- [x] **Batch E end:** `df -h /System/Volumes/Data`, then the whole suite. Report counts and each
  RED line. Run at the start of Batch F, at `7abc8c4`, with 16 GiB free: 723 passed, 3 skipped
  (`#[ignore]`d), 0 failed, `SKIPPED` 0. That is Batch D's 713 and the batch's 10 new tests: 5 in
  Task 11 and 5 in Task 12, each with its added test. It ran beside rbp's mutation gate with
  `--test-threads 2`, because that gate was busy for over 30 minutes.

---

## Task 13: select against the map (Batch F)

**Files:** create `src/scope/select.rs`. Modify `src/scope/mod.rs` (`Reason`, `Because`, the rest
of `FullInput`).

- [x] **Step 1: write the interface** in `src/scope/mod.rs`. These serialize into
  `schemata.json` and `--list --json`, so they are verbatim.

```rust
/// Why a mutant was selected: `selection_reason` on each mutant's record in
/// `schemata.json`, and in `--list --json`.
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
    /// A new item takes over `target`, which `test` executed. `shape` is 1 to 3.
    Displaced {
        shape: u8,
        target: String,
        test: String,
    },
    /// Its plan is `all`, and the diff marked `item` in its selection.
    Unplanned { item: String },
    /// Its plan is `none`, and `item` is a new impl or an added derive in its package.
    NewlyViable { item: String },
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
    Derived,
    Calls,
}
```

The order of `Because` is the order a reason prefers when several marks reach one test: the
first variant wins, then the item's name. `FullInput` derives `Serialize` with
`#[serde(tag = "kind", rename_all = "snake_case")]`, and gains `VersionDiffers { map: String }`,
`ArgumentsDiffer { map: Vec<String> }`, `ConfigDiffers`, `LaggedSpan { file: String, line: usize,
item: String }`, `TestNotInTree { test: String }`, `UnobservedChange { item: String }`,
`MutantNotInMap { mutant: String }`, `UnnamedPackageFile { file: String }`,
`UnmappedPackage { file: String, package: String }`, `CompileTimePackage { file: String, package:
String }`, `BuildScript { file: String }` and `BuildInput { file: String }`. Its `kind` (Task 3)
covers each.

In `src/scope/mod.rs`, verbatim:

```rust
/// Where a change reaches every test through the build, read from `cargo metadata`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Packages {
    /// Proc-macro packages, and the workspace packages that a build script or a
    /// proc-macro depends on, by directory from the tree root.
    pub compile_time: BTreeSet<Utf8PathBuf>,
    /// The workspace packages the invocation's packages depend on, dev and build
    /// dependencies included, by directory from the tree root.
    pub depended_on: BTreeSet<Utf8PathBuf>,
    /// For each workspace package, the workspace packages that depend on it, directly or
    /// not, by directory. A new impl in one can make a mutant in another compile.
    pub dependents: BTreeMap<Utf8PathBuf, BTreeSet<Utf8PathBuf>>,
}
```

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
base: &Tree, packages: &Packages) -> Selection`. Under `#[cfg(test)]`,
`Selection::rendered(&self) -> Vec<Option<String>>` renders each reason as `in_diff`,
`changed_since_map`, `test <test> <item>`, `displaced <shape> <target> <test>`,
`unplanned <item>`, `newly_viable <item>` or `full <kind>`, and
`Selection::full(&self) -> Option<&'static str>`.

- [x] **Step 2: write the failing tests** in `select.rs`'s `mod test`.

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
        source: Some("src/lib.rs".to_owned()),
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
        complete: true,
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
    packages: &Packages,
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
    select(&candidates, &resolution, &changes, map, &base_tree, packages)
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
        &Packages::default(),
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
        &Packages::default(),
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
        &Packages::default(),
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
        &Packages::default(),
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
        &Packages::default(),
        &[A, B, (C.0, C.1, "replace - with / in c")],
    );
    assert_eq!(selection.full(), Some("mutant_not_in_map"));
}

#[test]
fn a_change_the_build_carries_to_every_test_runs_every_mutant_and_one_in_an_unrelated_package_selects_nothing() {
    let macros = "pub fn m() -> u32 { 1 }\n";
    let changed = "pub fn m() -> u32 { 2 }\n";
    let base = [("src/lib.rs", AT_MAP), ("macros/src/lib.rs", macros)];
    let head = [("src/lib.rs", AT_MAP), ("macros/src/lib.rs", changed)];
    let packages = |compile_time: &[&str], depended_on: &[&str]| Packages {
        compile_time: compile_time.iter().map(Utf8PathBuf::from).collect(),
        depended_on: depended_on.iter().map(Utf8PathBuf::from).collect(),
        ..Packages::default()
    };
    let full = |p: &Packages| selected(&at_map_mutants(), &base, &head, p, &[A, B, C]).full();
    assert_eq!(full(&packages(&["macros"], &[])), Some("compile_time_package"));
    assert_eq!(full(&packages(&[], &["macros"])), Some("unmapped_package"));
    let unrelated = selected(&at_map_mutants(), &base, &head, &packages(&[], &[]), &[A, B, C]);
    assert_eq!(unrelated.rendered(), [None, None, None]);
    let script = [("src/lib.rs", AT_MAP), ("build.rs", "fn main() { let _ = 1; }\n")];
    let script_changed = [("src/lib.rs", AT_MAP), ("build.rs", "fn main() { let _ = 2; }\n")];
    assert_eq!(
        selected(&at_map_mutants(), &script, &script_changed, &Packages::default(), &[A, B, C])
            .full(),
        Some("build_script")
    );
}

#[test]
fn a_marked_function_in_a_file_the_map_does_not_name_runs_every_mutant() {
    let base = format!("{AT_MAP}pub mod extra;\n");
    let extra = "pub fn e(n: u32) -> u32 {\n    n + 5\n}\n";
    let changed = "pub fn e(n: u32) -> u32 {\n    n + 6\n}\n";
    let selection = selected(
        &at_map_mutants(),
        &[("src/lib.rs", &base), ("src/extra.rs", extra)],
        &[("src/lib.rs", &base), ("src/extra.rs", changed)],
        &Packages::default(),
        &[A, B, C],
    );
    // The map names no line of `extra.rs`, so every line of it changed since the map.
    assert_eq!(selection.full(), Some("lagged_span"));
}

#[test]
fn a_mark_no_test_executed_runs_full_only_in_an_incomplete_selection_and_selects_an_all_plan() {
    let functions: &[(&str, usize, usize, &[u32])] = &[
        ("a", 1, 3, &[0]),
        ("b", 4, 6, &[0, 1]),
        ("c", 7, 9, &[]),
        ("tests::t0", 13, 14, &[0]),
        ("tests::t1", 15, 16, &[1]),
    ];
    let mut map = map_of(
        AT_MAP,
        functions,
        &[(A.0, A.1, A.2, &[0]), (B.0, B.1, B.2, &[0, 1]), (C.0, C.1, C.2, &[])],
    );
    map.mutants[1].plan = MapPlan::All;
    // No test executed `c` at the map.
    let head = AT_MAP.replace("n - 3", "n - 30");
    let select = |map: &CoverageMap| {
        selected(
            map,
            &[("src/lib.rs", AT_MAP)],
            &[("src/lib.rs", &head)],
            &Packages::default(),
            &[A, B, C],
        )
    };
    assert_eq!(
        select(&map).rendered(),
        [
            None,
            Some("unplanned src/lib.rs: c".to_owned()),
            Some("in_diff".to_owned()),
        ]
    );
    map.selections[0].complete = false;
    assert_eq!(select(&map).full(), Some("unobserved_change"));
    // In an incomplete selection, a mark that reaches `t0` also reaches `t1`, which left
    // no profile, so `c`'s mutant, whose plan holds only `t1`, is selected.
    let mut map = at_map_mutants();
    map.selections[0].complete = false;
    map.selections[0].tests[1].result = Isolated::NoProfile;
    let head = AT_MAP.replace("n + 1", "n + 10");
    let selection = selected(
        &map,
        &[("src/lib.rs", AT_MAP)],
        &[("src/lib.rs", &head)],
        &Packages::default(),
        &[A, B, C],
    );
    assert_eq!(
        selection.rendered(),
        [
            Some("in_diff".to_owned()),
            Some("test p::tests::t0 src/lib.rs: a".to_owned()),
            Some("test p::tests::t1 src/lib.rs: a".to_owned()),
        ]
    );
}

#[test]
fn a_new_impl_for_a_type_the_base_has_selects_the_mutants_no_test_reached() {
    let base = format!("{AT_MAP}pub struct Unit;\n");
    let head = format!("{base}impl Default for Unit {{\n    fn default() -> Unit {{ Unit }}\n}}\n");
    let mut map = at_map_mutants();
    map.mutants[2].plan = MapPlan::None;
    let selection = selected(
        &map,
        &[("src/lib.rs", &base)],
        &[("src/lib.rs", &head)],
        &Packages::default(),
        &[A, B, C],
    );
    assert_eq!(
        selection.rendered(),
        [None, None, Some("newly_viable Default for Unit".to_owned())]
    );
}
```

**Added by Batch C: one more test, a selection against a map with no files.** A tree that `syn`
cannot parse writes a map with no files and a `null` path on every function.
`coverage_scope_map_names_no_files_when_a_reached_file_does_not_parse_in_test_selection_coverage_tree`
guards the writer. Nothing guards the reader yet. Write a test here that selects against a map
whose `files` is empty, with a diff that changes one line of one function. Assert that every
candidate is selected, and none has `None` as its rendered reason. Design Part 2, Lines since the
map, gives the reason: a base file the map does not name is changed on every line. This is the
fail-closed path. A reader that skipped such a file would select nothing.

- [x] **Step 3: watch them fail.** Filter `test(/scope::select::/)`. Expected count: 9, and 10
  with Batch C's added test. Batch F: 11, with the added test below. All 11 failed against a stub
  that selected nothing.

- [x] **Step 4: implement** `select`. Doc comment, verbatim:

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
/// may undo that. A file the map does not name changed since the map on every line.
///
/// A mark that reaches no test runs every mutant when its selection's coverage is
/// incomplete, because a test coverage could not see may have executed it.
```

INTENT: build one `LineMap` per file in `map.files`, from `base`'s text. A base file that
`map.files` does not name has every line changed since the map. A `Function` mark finds the map's
functions whose `path` equals `<file>: <path>`; with none, those whose extents overlap the
function's base lines mapped to the map's lines. A `Lines` mark finds those whose extents overlap
its lines. A marked test's function at the base is found by its crate path in the crate its
target and source name; one not found is `TestNotInTree`, because a macro may have generated it.
A mark whose functions hold no test, in a selection that is not `complete`, is
`UnobservedChange`. In a selection that is not `complete`, every mark also marks the selection's
tests whose result is `Isolated::NoProfile`, and its doctest commands. A `MapPlan::All` mutant is
selected, `Unplanned`, by any mark that finds a
function of its selection, or of any selection when `selection` is `None`. A `MapPlan::None`
mutant is never selected by a test. A `NoneMutants` mark selects every `MapPlan::None` mutant of
its package and of each package in `packages.dependents` for it, `NewlyViable`. Hunks: a changed file in a build-script target is `BuildScript`. A
changed file under a directory in `packages.compile_time` is `CompileTimePackage`. A changed file
under a directory in `packages.depended_on` that no function of the map lies in is
`UnmappedPackage`. Any other changed file in a package that the map does not name is ignored.
Each `Displaced` mark gives a `Displaced` reason.

**Departures, Batch F, Task 13.** RED: all 11 tests failed against a stub `select` that selected
nothing. The first, `a_changed_function_selects_the_mutants_whose_plans_hold_a_test_that_executed_it`,
failed at `select.rs:231` with `left: [None, None, None]`. Batch C's carried test failed at
`select.rs:474`. The added test failed at `select.rs:503`, `left: [None, None, None]`.

| Departure | Why |
|---|---|
| An added test, `an_added_derive_selects_the_none_plan_mutants_of_the_packages_that_depend_on_its_type`. A type in `util` gains `#[derive(Default)]`, and `p`, which depends on `util`, has a `none`-plan mutant. After GREEN, a probe that dropped the `dependents` expansion failed it at `select.rs:980`, `left: [None, None, None]`. Reversed by an edit. Task 13's count is 11 | Batch D's `NoneMutants` mark names the type's package only. Design M-6 selects each package that depends on it too |
| Batch C's carried test is `a_map_that_names_no_file_selects_every_candidate`. It accepts a full selection or a scoped one with every reason set | both select every candidate. A full selection holds no reason per candidate |
| `Selection::rendered` gives one entry, `full <kind>`, for a full selection | the same |
| A package the map names holds a file, a function's extent or a mutant of the map. A mark in any other package marks nothing | a map with no files names no file. Files alone dropped every mark of the carried test |
| A changed file's package is the innermost package directory that holds it, from the base's crate roots and `Packages`. `compile_time` and `depended_on` are read by that directory | the root package's directory is empty, which is a prefix of every path |
| `Tree::crate_of(file)`: the first crate root that reached a file. The commit includes `tree.rs` | `hunks` finds a build-script file by it, and a marked test's function is found by its crate root and its crate path |
| A mark that reaches no test in any selection runs full when any selection is incomplete | the selection's doctests may execute it, and nothing says which selection a doctest is in |
| In an incomplete selection, a mark also reaches each test with `NoProfile` and each test whose target is `rustdoc`. A `rustdoc` test is never looked for in the tree | `binary_identity` names a doctest command's target `rustdoc` |
| A test that runs as a whole binary, with no name, is found by its crate root alone. Its lines are not checked against the map | it has no function |
| A mutant's reason is the best of its plan's tests: a rule before a displacement shape, then `Because`'s order, then the item, then the plan's order. An `all` plan takes the best mark that found a function of its selection | the plan states the order of `Because` only |
| `FullInput` gains `VersionDiffers`, `ArgumentsDiffer`, `ConfigDiffers`, `UnnamedPackageFile` and `BuildInput` here, as Step 1 lists. Tasks 14 and 15 use them | Step 1's list |
| `#[expect(clippy::similar_names)]` on the verbatim helper `map_of` | it names `text` and `test` |

- [x] **Step 5: watch them pass. Step 6: commit.** Batch F: 11 passed. The `scope::` filter and
  the coverage map's tests: 56 passed.

```
cargo fmt --all && cargo clippy --all-targets --all-features -- -D warnings
git add src/scope/select.rs
git commit -m 'Select the mutants whose plans hold a marked test, and run every mutant on a lagged span' -- src/scope/select.rs src/scope/mod.rs
```

---

## Task 14: non-Rust files through string literals (Batch F)

**Files:** create `src/scope/literals.rs`. Modify `src/schemata/reads.rs`, `src/scope/resolve.rs`.

- [x] **Step 1: write the failing tests** in `resolve.rs`'s `mod test`.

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
fn a_changed_file_runs_full_when_no_literal_names_it_a_build_script_names_it_or_the_build_reads_it() {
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
        &[("p/src/lib.rs", lib), ("p/build.rs", build), ("p/schema/v1.txt", "1\n")],
        &[("p/src/lib.rs", lib), ("p/build.rs", build), ("p/schema/v1.txt", "2\n")],
    );
    assert_eq!(named_by_build_script.full(), Some("build_script"));
    // A literal that names a build input does not turn it into one mark.
    let names_the_lock = "pub fn lock() -> &'static str { include_str!(\"../../Cargo.lock\") }\n";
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
}
```

- [x] **Step 2: watch them fail.** Filter `test(/scope::resolve::a_(literal|changed_file)/)`.
  Expected count: 2. Batch F: that filter matched 0, because the tests are under
  `scope::resolve::test::`. `test(/scope::resolve::test::a_(literal|changed_file)/)` matched 2. Both
  failed: the first at `resolve.rs:1706`, `left: {}`, and the second at `resolve.rs:1726`,
  `left: None`, `right: Some("unnamed_package_file")`.

- [x] **Step 3: implement.** In `reads.rs`, `string_literals` returns each literal with its line.
  `named_files` keeps its behaviour and its tests. In `literals.rs`, generalize it (design
  Measured 10): a literal names a changed path when, joined to the literal's file's directory,
  its package directory or the tree root, it equals the path or a directory that holds it. The
  literal's line resolves through `Tree::item_at`, as a changed line would, why `Literal(<path>)`.
  First, before any literal: `Cargo.lock`, any `Cargo.toml`, `rust-toolchain`,
  `rust-toolchain.toml` and a file under `.cargo/` whose name starts with `config` are
  `BuildInput`. Drop every literal that normalizes (`reads.rs:84-97`) to the tree root, to its
  package's directory or to its own file's directory: `""`, `"."`, `"/"`, `"./"`, and `".."` from
  `src/`. Accept a directory literal only strictly below its package's directory. A literal inside
  a build-script target that names a changed path is `FullInput::BuildScript`. A changed non-Rust
  path that no literal names: `UnnamedPackageFile` when `Tree::package_of` finds a package;
  anything else marks nothing. **This step checked literals first and kept every literal. Both
  were wrong.** rbp's `s3_object_store.rs:4319` names `Cargo.lock` with `include_str!`, so a
  lockfile change became one mark. And `""` names every path once the `.rs` filter at
  `reads.rs:51-53` is gone, so `unnamed_package_file` and `build_input` never fired. A `whole_file` change counts as changed.
  A renamed file is a change at its base path and at its path. A changed `.rs` file that no crate
  root reaches (`Tree::reaches`) is a non-Rust path here. Doc comment on the module, verbatim:

```rust
//! Resolve a changed file that isn't Rust to the code that names it in a string literal,
//! such as `include_str!("../data/x.txt")` or `concat!(env!("CARGO_MANIFEST_DIR"),
//! "/tests/fixture")`.
//!
//! A test may build a path from pieces no literal shows. So a changed file inside a
//! package that no literal names runs every mutant, and one outside every package marks
//! nothing, unless the build reads it. A file a build script names runs every mutant,
//! because the script's output reaches every test.
```

**Departures, Batch F, Task 14.**

| Departure | Why |
|---|---|
| `schemata::reads` is `pub(crate)`, with `string_literals` and `normalize`. The commit includes `src/schemata/mod.rs` | `literals.rs` reads literals with the same scanner and normalizes with the same rule |
| `Literal` keeps the paths a literal can name, joined to its file's directory, its package's directory and the tree root, each without those that equal one of the three. `literals::literals` reads every base file once per resolution, on the first changed file that isn't Rust | one scan, not one per changed path |
| A literal resolves by the item that holds it at the base: a function marks itself; a `const`, `static` or other named item marks the functions that name it, through its derived names; a `macro_rules!` definition marks the functions that invoke it. Any other line marks the functions of its module, such as `#![doc = include_str!("../README.md")]` | "as a changed line would" names `item_at` only. A literal outside a function still needs a mark that reaches tests |
| A `.rs` file is not Rust here when neither the base reaches its base path nor the head reaches its path | a file a crate root reaches on one side is code |
| A file no literal names runs full when either tree's `package_of` holds it | the base and the head have the same crate roots |

- [x] **Step 4: watch them pass. Step 5: commit.** Batch F: 2 passed. The `scope::`, coverage map
  and `reads::` filter: 62 passed.

```
cargo fmt --all && cargo clippy --all-targets --all-features -- -D warnings
git add src/scope/literals.rs
git commit -m 'Resolve a changed non-Rust file through the literals that name it' -- src/scope/literals.rs src/schemata/reads.rs src/scope/resolve.rs src/scope/mod.rs
```

---

## Task 15: `--base-coverage`, and the reasons on record (Batch F)

**Files:** create `testdata/coverage_scope/`. Modify `src/main.rs`, `src/list.rs`,
`src/scope/mod.rs`, `src/schemata/mod.rs`, `src/schemata/run.rs`, `tests/main.rs`.

- [x] **Step 1: write the testdata tree.** `copy_of_testdata` renames every `Cargo_test.toml`.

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

- [x] **Step 2: write the failing tests** in `tests/main.rs`, after Task 5's.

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
fn base_coverage_refuses_a_map_with_no_version_in_small_well_tested_tree() {
    let tmp = copy_of_testdata("small_well_tested");
    let map = tmp.path().join("coverage-base.json");
    write(&map, r#"{"cargo_mutants_version": "27.1.0"}"#).unwrap();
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
        .stderr(contains("coverage map has no numeric version"));
}

#[test]
fn base_coverage_refuses_test_selection_all() {
    let tmp = copy_of_testdata("small_well_tested");
    run()
        .args(["mutants", "--list", "--test-selection=all", "--in-diff", "branch.diff"])
        .args(["--base-coverage", "coverage.json", "-d"])
        .arg(tmp.path())
        .assert()
        .failure()
        .stderr(contains("--test-selection"));
}

#[test]
fn coverage_scope_list_runs_every_mutant_on_a_proc_macro_change_in_schemata_compile_time_dependency_tree() {
    if !llvm_tools_available(
        "coverage_scope_list_runs_every_mutant_on_a_proc_macro_change_in_schemata_compile_time_dependency_tree",
    ) {
        return;
    }
    let tmp = copy_of_testdata("schemata_compile_time_dependency");
    let map = coverage_scope_base_map(tmp.path(), &[]);
    // `macros` is a proc-macro package. `compile_time_packages` names only its
    // dependencies, so this is the case the scope's own set must add.
    let diff = coverage_scope_diff(
        tmp.path(),
        &[coverage_scope_edit(
            tmp.path(),
            "macros/src/lib.rs",
            &[("words::greeting())", "words::greeting().to_owned())")],
        )],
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
    assert!(!listed.is_empty());
    for mutant in listed {
        let reason = &mutant["selection_reason"];
        assert_eq!(reason["kind"], "full", "{mutant:#}");
        assert_eq!(reason["input"]["kind"], "compile_time_package", "{mutant:#}");
    }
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
    let mutant_tests = report["mutant_tests"].as_array().unwrap();
    assert!(!mutant_tests.is_empty(), "{report:#}");
    for test in mutant_tests {
        assert!(test["selection_reason"]["kind"].is_string(), "{test:#}");
    }
}
```

In `src/scope/mod.rs`'s `mod test`, the comparison that runs a map full, verbatim:

```rust
#[test]
fn a_map_that_differs_from_this_run_in_what_shapes_a_plan_runs_full() {
    let mut map = CoverageMap::empty();
    map.machine.os = std::env::consts::OS.to_owned();
    map.machine.arch = std::env::consts::ARCH.to_owned();
    let today = Today::from_map(&map);
    assert_eq!(map_differs(&map, &today), None);
    // Another host of the same target scopes a run.
    let mut bigger = map.clone();
    bigger.machine.logical_cpus = 64;
    assert_eq!(map_differs(&bigger, &today), None);
    let cases: [(&str, fn(&mut CoverageMap)); 6] = [
        ("version_differs", |m| m.cargo_mutants_version = "0.0.0-other".to_owned()),
        ("arguments_differ", |m| m.arguments.push("--features=f".to_owned())),
        ("arguments_differ", |m| m.packages.push("other".to_owned())),
        ("config_differs", |m| m.config_hash = Some("0123456789abcdef".to_owned())),
        ("machine_differs", |m| m.machine.os = "plan9".to_owned()),
        ("machine_differs", |m| m.machine.arch = "sparc".to_owned()),
    ];
    for (kind, change) in cases {
        let mut other = map.clone();
        change(&mut other);
        assert_eq!(map_differs(&other, &today).map(|f| f.kind()), Some(kind), "{kind}");
    }
}
```

`Today` holds what this run would write in those fields: `cargo_mutants_version`, `arguments`,
`packages`, `config_hash`, `os` and `arch`. `Today::from_map` is `#[cfg(test)]`.
`map_differs(map: &CoverageMap, today: &Today) -> Option<FullInput>` checks in that order.
`FullInput` gains `MachineDiffers { map_os: String, map_arch: String }`.

Add `"--base-coverage", "m.json"` to the respelled argv of Task 2's
`shaping_arguments_ignore_the_binary_path_and_the_spelling_and_keep_what_shapes_the_run`, now that
the flag exists. Add `"base_coverage"` to `NOT_SHAPING` in `map.rs` in the same step: Batch A left it
out, because `every_argument_shaping_arguments_drops_is_an_argument` refuses an id `Args` lacks.

- [x] **Step 3: watch them fail.** Filters
  `test(/^(base_coverage_|coverage_scope_(list|run_reports))/)`, expected count 6, and
  `test(/scope::a_map_that_differs/)`, expected 1. The three `base_coverage_` tests fail on the
  unknown flag. Batch F: the first filter matched 6, and 5 failed on the unknown flag.
  `base_coverage_refuses_test_selection_all` passed, because clap's usage line for the unknown
  argument names `--test-selection`. The second filter matched 0, because the test is under
  `scope::test::`. `test(/scope::test::a_map_that_differs/)` matched 1, and failed at
  `mod.rs:318`, `left: None`, `right: Some("version_differs")`. The shaping test failed on the
  unknown `--base-coverage`.

- [x] **Step 4: implement.**
  - `Args` in `src/main.rs` gains `--base-coverage <FILE>`, `requires = "in_diff"`, under the
    `Filters` heading. Its help: `Select the mutants the --in-diff diff can affect, from the
    coverage map a run with coverage wrote to mutants.out/coverage.json.` With
    `--test-selection=all` on the command line or in the configuration, it is an error that names
    `--test-selection`. With `llvm-tools` present it collects coverage whatever the `Auto` cost
    model decides (`schemata/mod.rs:1108-1126`): step (c) and every plan need it.
  - In `main.rs` at `:656`, when `--base-coverage` is given, call
    `scope::scope_mutants(mutants, &args, &workspace, &options)` in place of `diff_filter_file`.
    It reads the map first: an unreadable map or another version is an error, exit 1. Then the
    diff, the trees and the selection. It returns the selected mutants and a `ScopeRecord`:
    each selected mutant's `Reason` keyed by `mutant.name(true)`, the mode, the full input if
    any, and whether method callers were resolved.
  - `scope_mutants` reads the map with `read_map`. `MapRead::OtherVersion` gives
    `VersionDiffers`. Then `map_differs` compares the rest. It checks the head side of every file
    the diff names with `Changes::check_head` (Task 6), and fails as `--in-diff` does on a
    mismatch. **This step used `in_diff::check_diff_new_text_matches`. That was wrong:** it checks
    only files that hold a mutant (`in_diff.rs:159-170`), so a stale hunk in a test file passed. It parses the workspace packages that hold a file of
    `map.files`, and every workspace package they depend on, dev and build dependencies
    included (`Packages::depended_on`). The base tree takes each file's base text from
    `Changes::base_text`. The head tree is the same packages read from disk. Crate roots,
    build-script and proc-macro targets, and package directories come from the workspace's
    `cargo metadata`. `Packages::compile_time` is `compile_time_packages` (`schemata/mod.rs:1706`)
    as directories, plus every proc-macro package's own directory. That function leaves the
    proc-macro package out, and schemata planning excludes proc-macro packages separately
    (`schemata/mod.rs:1640-1645`), so the scope adds them rather than changing it.
    `ForeignNames::scan` gets every non-workspace package's directory and the sysroot from
    `rustc --print sysroot`.
  - A `Full` selection keeps every mutant, prints one warning line naming the input, and gives
    each mutant `Reason::Full`.
  - `--list --json` adds `selection_reason` to each entry when a `ScopeRecord` exists. Text
    `--list` is unchanged.
  - `schemata::test_mutants` takes the `ScopeRecord` as an `Option`. `MutantTest` (`run.rs:64`)
    gains `selection_reason: Option<Reason>`, skipped when `None`. It sits on `MutantTest`, not in
    `MutantSelection`, because `selection` exists only when coverage was collected. `FallbackMutant`
    gains `selection_reason`. `Report` gains `scope`: the map path, `mode`, `full_input`, the count
    of selected mutants by reason kind, and `method_callers` (`MethodCallers`).
  - One debug event, `scope.select.done`, with the mode, the counts by reason kind, the number of
    marks and marked tests, and the seconds taken. One trace event per selected mutant,
    `scope.selected`, with its name and reason.

**Departures, Batch F, Task 15.**

| Departure | Why |
|---|---|
| **`Tree::parse` took a file the map names before a crate root's `mod` items reached it. That was wrong, and Batch B wrote it.** Such a file was indexed with no module and no crate path, and the crate walk then skipped it. `coverage_scope_list_selects_across_files_and_packages_in_coverage_scope_tree` ran every mutant on `test_not_in_tree` for `pack::tests::pack_offsets_the_kind`. An added test, `a_file_a_map_names_keeps_the_module_a_crate_root_gives_it`, failed at `tree.rs:1878`, `left: [("tests::packs", None), ("stray", None)]`. A file only `also` names is now taken once the crate roots reach nothing more. The commit includes `tree.rs` | the map writer passes no `also` files, so no run showed it before the scope read the map's files |
| `coverage_scope_run_reports_a_survivor_…` asserted that `mutant_tests` is not empty. **That was wrong for this tree.** No test executes `add` at the head, so no test process records the schema's code in the baseline. `markers_not_recorded` then sends all 4 mutants to the classic way, and their reasons are in `fallback_mutants`. The test now reads both lists. Batch F left no test that names the mark in either record. Batch G added `coverage_scope_run_records_why_a_mutant_run_the_classic_way_was_selected_in_coverage_scope_tree`. A diff to `under_limit` selects `LIMIT`'s two `const_context` mutants through `zz_limit`'s test, and the test asserts each `fallback_mutants` entry's `test`, `item` and `because`. It also asserts an embedded `in_diff` reason. RED, with the fallback writer blanked: `main.rs:5458`, `left: Null`, `right: "test"`. RED, with the embedded writer blanked: `main.rs:5441`. Both reversed by an edit | design Part 5 puts the reason on both records. The existing sandbox guard is not this item's to change |
| `base_coverage_refuses_test_selection_all` passed at RED. After GREEN, a probe that turned off the refusal failed it: stderr said `can't read coverage map`. Reversed by an edit | Step 3 says why it passed at RED |
| `scope_mutants(mutants, diff_path, map_path, workspace, options)` takes the two paths, not `&Args`. It returns `ScopeError`: an unreadable map exits 1, a diff fails as `--in-diff` fails, and an unreadable source exits 70. An empty diff exits 0, as `--in-diff` does | `Args` is private to `main.rs` |
| The parsed packages are those that hold a file, a function's extent or a mutant of the map, with every workspace package they depend on. `Packages::depended_on` leaves out the invoked packages themselves. `dependents` follows every dependency kind | a map with no files still names its functions' and mutants' files |
| The base tree leaves out a file the diff adds. A `.rs` file the diff deletes, in a parsed package, is rebuilt from the diff | the head's file list is the walk's input |
| `scope.select.done` records the marks and the selected count, not the marked tests | `Selection` is verbatim and does not carry them |
| `schemata.json` → `scope` is `ScopeReport`: `map`, `mode`, `full_input`, `selected_by_reason` and `method_callers`. Each record's reason is looked up by the mutant's name in the report | the report already names each record by `name(true)` |
| `ForeignNames::from_names` and `unknown` are `#[cfg(test)]`. `LineMap::base_line` and its field carry `#[cfg_attr(not(test), expect(dead_code))]`. `mod scope`'s and `mod map`'s `#[expect(dead_code)]` are gone | `--base-coverage` reads the rest. Nothing outside the tests reads those three |
| `schemata::compile_time_packages` and `rust_sources` are `pub(crate)`. `map::description` is shared by the map writer and the scope's candidates | each has a second reader |
| `#[expect(clippy::type_complexity, clippy::semicolon_if_nothing_returned)]` on the verbatim `a_map_that_differs_…` test, and `assert_ne!` for one `assert!(!listed.is_empty())` | clippy 1.100, after rustfmt's layout |

- [x] **Step 5: watch them pass.** Same filter. Expected: 4 passed, 0 `SKIPPED`. Batch F: the
  filter's 6 passed, 0 `SKIPPED`. `scope::test::a_map_that_differs`, the two shaping tests and the
  added tree test passed. The `scope::`, coverage map and `reads::` filter with the six: 70 passed.

- [x] **Step 6: commit.**

```
cargo fmt --all && cargo clippy --all-targets --all-features -- -D warnings
git add testdata/coverage_scope
git commit -m 'Add --base-coverage, which selects the mutants a diff can affect and records why' -- src/main.rs src/list.rs src/scope/mod.rs src/schemata/mod.rs src/schemata/run.rs src/schemata/coverage/map.rs tests/main.rs testdata/coverage_scope
```

- [x] **Batch F end:** `df -h /System/Volumes/Data`, then the whole suite. Report counts, the
  `SKIPPED` count, and each RED line. Batch F, at `a422396`, with 21 GiB free: 745 passed, 3
  skipped (`#[ignore]`d), 0 failed, `SKIPPED` 0. That is Batch E's 723 and the batch's 22 new
  tests: 11 in Task 13, 1 for the foreign re-export glob, 2 in Task 14, and 8 in Task 15 with its
  added tree test. It ran beside rbp's mutation gate with `--test-threads 2`, because that gate
  was busy for over 30 minutes.

---

## Task 16: front-half step (a), the concurrent verdict (Batch G)

**Files:** modify `src/schemata/mod.rs`, `tests/main.rs`.

- [x] **Step 1: write the failing test.**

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
    let map_jobs = base["test_jobs"].clone();
    assert!(map_jobs.as_u64().unwrap() < 4, "{base:#}");
    // `-j4` asks for more workers than the verdict was measured at, so the map caps it.
    for (verdict, jobs) in [(false, json!(1)), (true, map_jobs.clone())] {
        base["concurrent_baseline_passed"] = json!(verdict);
        write(&map, base.to_string()).unwrap();
        coverage_scope_run(tmp.path(), &diff, &map)
            .arg("-j4")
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
    // With no `-j`, the run takes the map's workers and probes nothing.
    coverage_scope_run(tmp.path(), &diff, &map).assert().code(0);
    let report = coverage_scope_report(tmp.path());
    assert_eq!(report["test_jobs"], map_jobs, "{report:#}");
    assert_eq!(report["jobs_probe"], json!([]), "{report:#}");
}
```

- [x] **Step 2: watch it fail.** Filter `test(/^coverage_scope_run_takes/)`. Expected: it fails
  on `test_jobs` or `jobs_probe`. Count: 1. The env-cleared test moved to Task 17: the classic
  path it relies on proves its killers with Task 17's lazy baseline. Batch G: the filter matched
  1. It failed at `main.rs:5500` on `test_jobs`, `left: 4`, `right: 1`.

- [x] **Step 3: implement.** In `schemata::test_mutants`, with a `ScopeRecord` and a map whose
  `concurrent_baseline_passed` is not `null`: skip `concurrent_baseline` and `probe_jobs`
  (`:1024-1056`). `test_jobs` is `--jobs` clamped as today and capped at the map's `test_jobs`,
  or the map's `test_jobs` without `--jobs`, and 1 when the map's verdict is false. The verdict
  holds only at the concurrency it was measured at. `scope.front_half.concurrent_baseline` is
  `from_map` or `run`. Outside a scoped run nothing changes. The env-cleared list is Task 17's.

**Departures, Batch G, Task 16.**

| Departure | Why |
|---|---|
| `coverage_scope_report` landed in the carried commit before Task 16, with the carried test that reads it | the carried test needs it |
| `ScopeRecord` gains `base: Option<CoverageMap>`: the map, kept only when `map_differs` finds nothing. A run whose map differs in version, arguments, configuration or target takes nothing from it. A full selection from a tree input, such as `unheld_line`, still takes the front half from its map | the map's verdict and timings hold only for the same run shape and target |
| `scope.front_half` is `FrontHalf`, filled in by `test_mutants`. `concurrent_baseline` is a `Source`, `from_map` or `run` | `ScopeReport` is built before the run starts |
| The workers are also clamped to the number of embedded mutants, as `--jobs` is today | the plan names the cap at the map's workers only |
| `schemata.jobs.chosen` gains `from_map` | so the debug log says where the workers came from |

- [x] **Step 4: watch it pass. Step 5: commit.** Batch G: 1 passed. The `coverage_scope_`,
  `base_coverage_` and `scope::` filter: 68 passed, 0 `SKIPPED`.

```
cargo fmt --all && cargo clippy --all-targets --all-features -- -D warnings
git commit -m 'Take the concurrent verdict from the map in a scoped run, capped at its workers' -- src/schemata/mod.rs tests/main.rs
```

---

## Task 17: front-half step (b), the narrowed and lazy baselines, and the env-cleared list (Batch G)

**Files:** modify `src/schemata/mod.rs`, `src/schemata/run.rs`, `src/schemata/plan.rs`
(`FallbackReason`), `src/lab.rs`, `src/timeouts.rs`, `tests/main.rs`.

- [x] **Step 1: write the failing tests.**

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
    coverage_scope_run(tmp.path(), &diff, &map)
        .arg("--timeout-multiplier=2")
        .assert()
        .code(0);
    let report = coverage_scope_report(tmp.path());
    let narrowed = report["scope"]["front_half"]["baseline_tests"].as_u64().unwrap();
    assert!(
        narrowed >= 1 && usize::try_from(narrowed).unwrap() < all_tests,
        "{narrowed} of {all_tests}"
    );
    // The multiplier is 2, so the map's 100 s baseline gives at least 200 s.
    assert!(
        report["test_timeout_seconds"].as_f64().unwrap() >= 200.0,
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

- [x] **Step 2: watch them fail.** Filter `test(/^coverage_scope_run_(baselines|refuses|retests)/)`.
  Expected: the first fails on the missing `baseline_tests`, the second on exit 0 with the
  variable set, the third on exit 2. Count: 3. Batch G: the filter matched 3, and all 3 failed.
  The first failed at `main.rs:5545` on the missing `baseline_tests`. **The other two
  expectations were wrong.** The second exited 4, and its stderr did not name
  `breaks_when_asked`: `LIMIT`'s mutants are the only ones selected, none is embedded, and the
  classic way ran its own full baseline. The third exited 0, and failed at `main.rs:5612`: both
  mutants fell back as `markers_not_recorded`, because the only process that runs `main.rs`'s
  code clears its environment.

- [x] **Step 3: implement.** Doc comment on the narrowed baseline, verbatim:

```rust
/// In a scoped run, the baseline runs only the selected mutants' plan tests, captured
/// and replayed as a full baseline is. A test outside that set that fails for a mutant
/// counts as a kill only once the command it failed in passes with no mutant active:
/// the same replayed command, with the same test filters, so a test that fails only
/// beside another one is caught. That run happens on the command's first such kill and
/// is kept for the rest of the run. If it fails, the tree is red, and the run refuses
/// as a red baseline does.
```

INTENT:
- `runner.baseline` (`schemata/mod.rs:842`) gets libtest `--exact` filters naming the plan
  tests. With no plan test, it gets a filter that names no test, so it still captures every
  command and runs none. A command is idle in a scoped run only when the map lists no test for
  its binary, because the narrowed baseline runs no test in most binaries.
- Known tests for fail-fast are the narrowed baseline's `ok` tests and the map's tests that
  passed alone.
- A `FailedTest` (Task 5) whose test is not in the narrowed baseline and not yet proven: the
  command it failed in runs once with no mutant active, replayed with the same arguments and
  filters. A pass is recorded for that command for the run. A failure ends the run with
  `ExitCode::BaselineFailed` and an error that names the test, the command and its log. A failure
  that names no test is proven the same way. **The classic path for fallback mutants**
  (`lab.rs`): after the lab removes a mutant from its build directory, a kill that rests on a test
  not yet proven runs the same `cargo test` argv once in that build directory. That build runs
  unmutated, so it costs one rebuild of the package per proven argv. The result is kept for that
  argv for the run.
- **The env-cleared list** (`:1077`) is the map's, joined to this run's scratch target directory,
  plus any the baseline markers record. After the mutants (`:1227`), a new executable sends every
  embedded mutant reported missed to the classic path with
  `FallbackReason::EnvironmentClearedDuringMutants`, before its outcome is recorded. Today it only
  warns.
- The test timeout is `test_timeout` (`timeouts.rs:56`) over the larger of the narrowed
  baseline's seconds and the map's `baseline_test_seconds`. When the map's machine differs from
  this one, say so once at info.
- `scope.front_half` gains `baseline_tests`, `baseline_seconds`, `lazy_baselines` and
  `lazy_baseline_seconds`.

**Departures, Batch G, Task 17.**

| Departure | Why |
|---|---|
| An added test, `coverage_scope_run_proves_each_killer_s_command_once_in_coverage_scope_tree`. A change to `add` selects its mutants on the changed line, the narrowed baseline runs no test, and each kill is proven. It asserts one lazy baseline for the one command. RED, with the re-check under the lock removed: `main.rs:5609`, `left: 4`, `right: 1`. Before the lock, four workers proved one command at once | "That run happens on the command's first such kill" is a contract, and nothing else checks it |
| The added test first asserted that a red tree refuses on the embedded path, with `COVERAGE_SCOPE_BREAK` set. **That premise was wrong.** It exited 0: each kill was by `add_small_numbers` in a selected run, `--exact tests::add_small_numbers`, which passes with no mutant active. No test reaches the embedded path's red tree. The classic path's is reached by the plan's second test | a selected run's command holds only the selected tests |
| New file `src/lazy_baseline.rs`: `LazyBaselines` and `RedTree`, shared by `lab.rs` and the schemata runner. `LazyBaselines::prove` runs a command once per run under one lock. The verbatim doc comment is on `schemata::Narrowing` | both the classic and the embedded path prove kills |
| A scoped run with no embedded mutant runs no classic baseline. `lab::test_mutants` takes `ScopedClassic`: the map's known tests, its baseline time for the timeout, and the shared `LazyBaselines`. After `SchemaChangesBehavior`, the classic way still runs its own baseline | the plan's second test selects only fallback mutants, and with a full classic baseline the lazy baseline never runs |
| The sandbox check that falls back every mutant as `markers_not_recorded` is skipped when the narrowed baseline passed no test. The debug event `schemata.baseline.markers.unchecked` records it. The map's run made the check with the same arguments on the same target. The map does not record that verdict, so a sandboxed tree whose map run fell back every mutant passes this unchecked. Raised as an open question | a baseline that runs no test can't record a process |
| In a scoped run, a missed embedded mutant's outcome waits for the end of the mutants as `Tested::Missed`. `Runner::finish_missed` records it, or hands it to the classic way as `FallbackReason::EnvironmentClearedDuringMutants` | "before its outcome is recorded" |
| `PhaseResult` gains `failed_command`, not serialized: the argv of the replayed command that failed, with its filters. A `cargo test` phase leaves it `None`, and its proof runs the selection's `cargo test` argv | the proof replays the command the kill failed in |
| Each selection's filter is `--exact` and the plan tests' names. A selection whose `cargo test` argv names no map selection runs a full baseline. The plan tests are those of every selected mutant, fallback ones too. The filters are taken off each captured command: a libtest binary takes them last, rustdoc as `--test-args` pairs. A command that does not end with them sends every mutant to `cargo test` | the replayed commands must run every test for a mutant |
| `select_located` returns the selection and each candidate's index in `map.mutants`. `Selection` is unchanged, and `select` is `#[cfg(test)]`. `ScopeRecord.at_map` holds the index by mutant name | the narrowed baseline needs each selected mutant's plan |
| A test the narrowed baseline passed is known by its binary target and name (`fail_fast::passed_tests_by_binary`) | a name alone can be in two binaries |
| `KnownTestsBySelection::add_names` adds the map's tests that passed alone. `stops_on_failure` is split out of `known_tests` | both use the same options check |
| `Timeouts::from_baseline_at_least` and `from_test_baseline` | the map's baseline sets the floor, or the whole timeout with no baseline |
| The env-cleared executables compare relative to the scratch target directories. `map::relative_to_any` is `pub(crate)` | the map's paths are relative, and the markers' are absolute |
| The plan names `src/schemata/plan.rs` for `FallbackReason`. The commit also includes `src/lazy_baseline.rs`, `src/main.rs`, `src/fail_fast.rs`, `src/outcome.rs`, `src/outcome/timing.rs`, `src/output.rs`, `src/cargo.rs`, `src/scope/mod.rs`, `src/scope/select.rs` and `src/schemata/coverage/map.rs` | the rows above |

- [x] **Step 4: watch them pass. Step 5: commit.** Batch G: the 3 and the added test passed.
  The `coverage_scope_`, `base_coverage_`, `scope::`, `schemata`, `fail_fast`, `timeouts` and
  `lab` filter: 257 passed, 0 `SKIPPED`.

```
cargo fmt --all && cargo clippy --all-targets --all-features -- -D warnings
git commit -m 'Baseline only the plan tests in a scoped run, and prove any other killer green before it counts' -- src/schemata/mod.rs src/schemata/run.rs src/schemata/plan.rs src/lab.rs src/timeouts.rs tests/main.rs
```

---

## Task 18: front-half step (c), collect only what changed (Batch G)

**Files:** modify `src/schemata/coverage/collect.rs`, `src/schemata/mod.rs`, `tests/main.rs`.

- [x] **Step 1: write the failing test.**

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
            // No line endings in the search strings: Windows CI checks testdata out with CRLF.
            &[
                ("a + b", "b + a"),
                (
                    "use super::*;",
                    "use super::*;\n\n    #[test]\n    fn add_large_numbers() {\n        assert_eq!(add(200, 300), 500);\n    }",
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

- [x] **Step 2: watch it fail.** Expected: `collection.tests` is the whole suite. Count: 1.
  Batch G: the filter `test(/^coverage_scope_run_collects/)` matched 1. It failed at
  `main.rs:5706` on `collection.tests`, `left: 8`, `right: 2`.

- [x] **Step 3: implement.** `collect` (`collect.rs:261`) takes the test cases to run. In a scoped
  run they are the changed tests, the tests the map does not list, and the marked tests, matched
  by binary identity, source and name. A scoped run always collects when `llvm-tools` is present
  (Task 15). Each embedded mutant's plan is its plan in the map plus the
  collected tests whose coverage now executes it. A mutant with no plan in the map and no
  collected test that executes it runs the full suite, `FullSuiteReason::NoCoverage`. A failed
  collection gives every selected mutant `NoCoverage`, as today (`:1164`).
  `scope.front_half.collected_tests` records the count.

**Departures, Batch G, Task 18.**

| Departure | Why |
|---|---|
| The marked tests are the map's tests a mark reached. `select_located` returns them in `Located.marked_tests`, and `ScopeRecord.marked_tests` holds them. A changed test is one of them, because its own function's mark reaches it. The internal enum that was `Located` is `Position` | a test's identity in the map is its selection and its index there |
| `collect` takes `wanted: Option<&Wanted>`, a function of the selection's `cargo test` argv and the test's `TestKey`. A test the map does not list, or one a mark reached, is collected. A test it leaves out is still in its selection's coverage, passed and with nothing executed, so that a plan can name it | `Plan::Selected` indexes the selection's coverage tests |
| `TestKey` in `map.rs`: package directory, target, source and name, as the map writer derives them. The writer and `collect` share it | the plan's "matched by binary identity, source and name" |
| `scoped_plan`: a `tests` plan at the map, those of its tests that passed alone, plus the collected tests that execute the mutant. A `none` plan keeps the collected plan. Any other mutant that no collected test executes runs the full suite as `NoCoverage` | the plan names the `tests` case and the no-plan case only |
| `collect` lost its trailing `debug!` to `CollectionReport::trace`, and its case split to `wanted_cases` and `left_out_run` | `clippy::too_many_lines` |
| The commit includes `src/schemata/coverage/map.rs`, `src/scope/mod.rs` and `src/scope/select.rs` | the rows above |

- [x] **Step 4: watch it pass. Step 5: commit.** Batch G: 1 passed.

```
cargo fmt --all && cargo clippy --all-targets --all-features -- -D warnings
git commit -m 'Collect coverage only for changed, new and marked tests in a scoped run' -- src/schemata/coverage/collect.rs src/schemata/mod.rs tests/main.rs
```

- [x] **Batch G end:** `df -h /System/Volumes/Data`, then the whole suite. Report counts, the
  `SKIPPED` count, and each RED line. Batch G, at `Collect coverage only for changed, new and
  marked tests in a scoped run`, with 16 GiB free: 752 passed, 3 skipped (`#[ignore]`d), 0
  failed, `SKIPPED` 0. That is Batch F's 745 and the batch's 7 new tests: 1 carried from Batch F,
  1 in Task 16, 4 in Task 17 with its added test, and 1 in Task 18. It ran beside rbp's mutation
  gate with `--test-threads 2`, because that gate was busy for over 30 minutes, in 571 s of
  wall time at a load average near 20. The time is a measurement under load, not a speed figure.

---

## Task 19: probe step (d), a dependency build kept across runs (Batch H)

Step (d) adds a cache that can go stale. Its gain is the smallest of the four (rbp's design,
decision 17). This task measures it and builds nothing.

- [x] **Step 1: measure on this repository.** On a clean copy of the worktree, run
  `cargo mutants --in-diff <a one-line diff to src/span.rs> --base-coverage <map>` twice, after a
  map from `cargo mutants --test-selection=coverage --file src/span.rs`. Read
  `schemata.json` → `check_passes[0].seconds` and the front-half seconds of each scoped run.
  Then repeat the scoped run with its scratch `target/` seeded by hand from the first run's
  `target/mutants/` dependency output, with `--leak-dirs` to find it. Record the three runs, the
  load average after each, and the difference.
- [x] **Step 2: record design Measured 20** with the commands and output. **Batch H: it is
  Measured 21.** Batch B used 20, as the file map says.
- [x] **Step 3: decide.** It passes when seeding saves at least a quarter of the measured front
  half. Either way, stop. A pass goes to Kane with the measurement as design Open question 4,
  because a cache outside the run is a new configuration key. A fail records that step (d) is not
  built and why, in `impl.md` (Task 21).
- [x] **Step 4: commit the Measured entry.**

```
git commit -m 'Record the dependency-cache probe for a scoped run'"'"'s front half' -- docs/work/coverage-scope/design.md
```

**Departures, Batch H, Task 19.**

| Departure | Why |
|---|---|
| The seeded run is the check pass's own `cargo test --no-run` command, timed in copies of S1's leaked build dir, cold twice and seeded twice. It is not a third scoped run | a scoped run can't be seeded by hand. The fork sets each build dir's `CARGO_TARGET_DIR`, and `--copy-target` or a `copy_target` key makes the run full (`arguments_differ` or `config_differs`) |
| The map took two runs | the first failed its replayed baseline on a `rust-src` install by another process, and wrote no map |
| Every run set `RUST_TEST_THREADS=2` | the machine was shared with another session's mutation gate |
| The commit includes `plan.md` | these ticks and this table |

Batch H: seeding saves 12.8 s of a 21.4 s build. That is 1.5% of the scoped front half, against
25%. Step (d) is not built. Open question 4 is answered: no key.

---

## Task 20: docs, version and the whole gate (Batch I)

**Files:** modify `NEWS.md`, `book/src/SUMMARY.md`, `book/src/in-diff.md`, `Cargo.toml` `:3`,
`Cargo.lock`. Create `book/src/coverage-scope.md`.

- [x] **Step 1: version.** `Cargo.toml` `version = "27.1.0+omnith.4"`. Run `cargo build` so
  `Cargo.lock` follows. In `NEWS.md`, change the version bullet's `27.1.0+omnith.3` to
  `27.1.0+omnith.4`.
- [x] **Step 2: `NEWS.md`.** Under `## Unreleased`, after the version bullet, in the file's style:
  - **New:** a run that collects coverage writes `mutants.out/coverage.json`: each test, the
    functions it executed, each mutant's plan, and hashes of each line of each file it names.
  - **New:** `--base-coverage <FILE>` with `--in-diff` selects the mutants the diff can affect:
    those on changed lines, those on lines changed since the map, and those whose tests executed
    a changed or deleted line when the map was collected. Each selected mutant's reason is in
    `schemata.json` and `--list --json`. An input it cannot resolve runs every mutant and names
    the input. A change to a derived type selects through the functions that name it or a type
    that holds it. It needs `llvm-tools`, and `rust-src` to resolve method callers.
  - **Changed:** a scoped run takes the concurrent-baseline verdict and the env-cleared list from
    the map, baselines only the plan tests, and collects coverage only for changed, new and
    marked tests.
- [x] **Step 3: the book.** `book/src/coverage-scope.md`: what the map holds, which run writes
  one, how to scope a run, the reason values, the full inputs, and what is not detected (design,
  Out of scope). Say that a renamed function runs every mutant, because its mutants' names change
  and match nothing in the map. Say that `rust-src` is the consumer's to install, and what the
  selection loses without it. Give the architecture signal from design Measured 17: a test fixture
  that bundles many types, such as one that holds every in-memory adapter, widens the selection of
  a change to any of them, where a type that many functions name does not. Name no consumer.
  Link it from `SUMMARY.md` after "Testing code changed in a diff", and from `in-diff.md`'s end.
- [ ] **Step 4: the whole gate.** `df -h /System/Volumes/Data` first.

```
cargo fmt --all --check
cargo clippy --all-targets --all-features -- -D warnings
cargo +1.88 check --all-targets
cargo nextest run --all-features
cargo test --workspace
git diff omnith/main.. > /tmp/cvs.diff
cargo mutants -vV --in-diff /tmp/cvs.diff --timeout=500 --build-timeout=500 --exclude=windows.rs --exclude=console.rs
```

The last two lines are the fork's CI job (`.github/workflows/tests.yml:282-308`). The `+1.88` line
is the MSRV that CI's test matrix builds (`tests.yml:89`). Install that toolchain first if it is
missing. Expected: fmt and clippy clean, the MSRV check clean, every test passes, 0 `SKIPPED`,
and no missed mutant. Answer each miss by
`jast-platform`'s triage table: a test through the interface for a contract, a test of the math
for pure computation, or an accepted exclusion in `.cargo/mutants.toml` with its reason. Quote the
counts.

- [x] **Step 5: commit.**

```
git add book/src/coverage-scope.md
git commit -m 'Describe the coverage map and --base-coverage' -- NEWS.md book/src/coverage-scope.md book/src/SUMMARY.md book/src/in-diff.md Cargo.toml Cargo.lock
```

**Step 4 is not done.** Its mutation line did not finish. Every other line passed. The counts are
in `impl.md`, Gates.

**Departures, Batch I, Task 20.**

| Departure | Why |
|---|---|
| `cargo +1.88 check --all-targets` warned `unfulfilled_lint_expectations` at `src/scope/lines.rs:20`. `LineMap::base_of_map` now carries `cfg_attr(not(test), allow(dead_code, reason = …))`. `base_line` keeps its `expect`. Commit `d3a86a9`. **Task 15's departure row says both carry `expect`. That was right until this commit** | rustc 1.88 counts the read in the dead `base_line` as a use of the field. 1.100 does not. One `expect` cannot hold on both |
| The mutation line ran with this branch's debug binary by path, `-o` in a scratch dir, and `RUST_TEST_THREADS=2` | the installed binary serves rbp's gates. The machine was shared |
| The mutation line got a SIGTERM from outside the run after 59,150 s. 164 of its 1,249 mutants have an outcome. It was not run again | the fork measured that its tests interfere when run at once, so it tested one mutant at a time. At that rate the other 1,085 would take days. **This row said the pull request's CI job runs the same line in its place. That was wrong:** the job stops at 360 minutes, and the fork's CI has never run. `impl.md` gives the numbers |
| The docs commit came before the mutation line | the line reads `git diff omnith/main..`, which needs the commits. Its `.rs` check refused the uncommitted `lines.rs` fix |
| The 3 timeouts were each run alone, not the whole line again. Each was a slow catch. `3193482` adds three in-process tests that catch them and their 8 sibling mutants in about 1 s each | the whole line takes days on this machine. `impl.md`, The three timeouts, holds the runs |

---

## Task 21: `impl.md` (Batch J)

- [x] **Step 1: write `docs/work/coverage-scope/impl.md`** in the shape of
  `docs/work/fallback-build-cost/impl.md`: one paragraph on what shipped, a table of changes with
  their commits, the probes' outcomes and the `PROBED` values, the gate counts from Task 20,
  step (d)'s outcome, and Execution findings: each plan step that execution changed, and why. No
  narrative.
- [x] **Step 2: commit.**

```
git add docs/work/coverage-scope/impl.md
git commit -m 'Record what coverage-scope shipped' -- docs/work/coverage-scope/impl.md
```

---

## Task 22: pull request, reviews, merge (Batch K)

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
- [ ] **Step 3: merge, after Task 39,** with `gh pr merge --repo Omnith/cargo-mutants --merge --delete-branch`,
  once every check that exists has passed. Merge only with Kane's word: this is a code pull request.
  Then `git -C ~/repos/cargo-mutants pull omnith main`. Remove the worktree
  `~/repos/cargo-mutants-wt-cvsx` and its target.

---

## Task 23: the rev for `jast-platform` (Batch K)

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

---

## The inversion and its reduction (Tasks 24 to 27)

Kane's decision of 2026-12-03 inverted the selector's default. His decision of 2026-12-04 reduced
it to four parts: the body rule, the target rule, the package rule, and full (design, Approach,
Decision, 2026-12-04). Tasks 24 to 27 build it, one task and one dispatch each. Kane's decision of
2026-12-07 deletes the first part, the body rule: Task 28. Tasks 28 to 39
follow, under The rule without a body. Task 22's Step 3 (merge) and Task 23 wait for Task 39.
**This paragraph named Tasks 28 to 32 as the toolchain checks, the docs, the measurement, the gate
and the pull request. Kane's decisions of 2026-12-07 put seven tasks before them, so they are now
Tasks 35 to 39.**

**This section planned the second decision of 2026-12-03 in Tasks 24 to 30: item rules, a `use`
rule, a doc rule, a name search and item identity by text, in one batch. That plan was wrong:**
each rule held only while a list of channels was complete, and the fifth review found six entries
missing. None of it was built.

The execution rules above hold for every batch here. The worktree is
`~/repos/cargo-mutants-wt-cvs`, branch `feat/cvs-2-coverage-scope`. Push to `omnith`: `origin` is
upstream and refuses with 403. Two uncommitted files belong to graft, ` M .gitignore` and
`?? .ignore`. Never commit them.

| Batch | Tasks | Ends with |
|---|---|---|
| L | 24 | the tree partition and the new types. One commit |
| M | 25 | the resolver and the concurrency verdict. One commit |
| N | 26 | the selection against the new marks, `base_differs`, and `scope_mutants` switched to them. One commit |
| O | 27 | the dead rules deleted, with every bridge allow. One commit |
| P onward | 28 to 39 | The rule without a body, below. **This table gave Batch P to Tasks 28 and 29, Q to Task 30 and R to Tasks 31 and 32 until 2026-12-07** |

**The bridge.** Tasks 24 to 26 add code beside code they leave in place, and Task 26 leaves the old
resolver dead. Each item that is dead between two tasks carries
`#[allow(dead_code, reason = "coverage-scope bridge: <what uses or deletes it>")]`. It is
`#[allow]`, not `#[expect]`. An item whose only consumer is test code fulfils an expectation in one
target and leaves it unfulfilled in the other (jast-platform `AGENTS.md`, Measured facts). An item
that a later task starts to use would leave an expectation unfulfilled too. `#[allow]` says nothing
when it is no longer needed. Task 27 removes every one, and `git grep -n "coverage-scope bridge"`
names nothing after it.

**Test bodies below are verbatim, and each must fail first.** Design Measured 26 ran the new tests
against `557b6e2` and quotes each RED. Where a RED is a compile error until a later step adds a
name, the step says so, and says the failure to watch for after the stub. That second failure is
predicted, not measured: watch it. A test that passes at `557b6e2` pins behaviour the tree has. Its
step says which code to break by hand after the task lands. Watch it fail, then restore the code
with an edit, never with `git checkout --`.

**The fifth review of `557b6e2`, 2026-12-04:**

| Finding | Where |
|---|---|
| H1 to H6: holes in the added, removed and changed-item rules, the `use` rule, the channel list and the name search's scopes | deleted with those rules (design, Decision, 2026-12-04). No code holds them, so no test |
| M1: Measured 25 miscounted `62ee212a`, and gave the withdrawn rule's figures | design Measured 25, restated for column T |
| M2: the old Task 28's maps | Task 37 |
| M3: each new test's true RED | design Measured 26, and each step's RED line below |
| M4: one batch for the whole change | Tasks 24 to 27, and The bridge |
| L3: a `cfg(test)` field or statement in production code | design Part 2. Task 24's partition test, rows 18, 19, 22 and 23 |
| L4: target-rule rows with `package_dir: Some(..)`, and another target left out | Task 26 Step 1, `a_test_only_change_selects_what_its_own_target_s_tests_executed` |
| L5: lag | design Measured 25, Three inputs the diffs do not measure |

**The adversarial review of `d013e25`, folds the reduction keeps:**

| Finding | Where |
|---|---|
| HIGH 1: coverage at C used as coverage at B | Task 26 Step 1's `the_diff_starts_…`, Task 26 Step 3's base check, Task 27's deletion of the bridge from C to B |
| HIGH 2: a test added selects its package | Task 26 Step 1's `a_test_only_change_…`: the target rule takes it |
| MEDIUM 1: a `.rs` file another package includes as data | Task 24 Step 6 (`includers`), Task 25 Step 4, Task 26 Step 1's `a_file_another_crate_…` |
| MEDIUM 2: `cfg(any(test, …))` and the concurrency verdict | Task 24 Step 5 (`support`), Task 25 Step 2's verdict test |
| MEDIUM 3: a map built in CI reads `machine_differs` on a Mac | Task 37 |
| MEDIUM 4: clause 3 and the `package_dir: None` branch untested | Task 26 Step 1's `a_package_mark_reaches_…` |
| LOW: a nested function's signature takes the outer body rule | answered differently: every item nested in a body takes the package rule (design, Part 2) |
| LOW: the toolchain misses `CARGO_PROFILE_*`, `CARGO_TARGET_<TRIPLE>_RUSTFLAGS` and the wrappers | Task 35, Steps 1 to 3 |
| LOW: `rustc -vV` runs in the wrong directory | Task 35 Step 3 runs it in the workspace root. The step's reviewer checks the directory |
| LOW: an `impl Trait` or async return type is observable without running the function | a signature line takes the package rule. A body edit that changes the hidden type is a residual (design, Part 2) |
| LOW: the `s2` and `s3` heads do not compile | answered: the resolver reads text and never compiles it |
| LOW: Open question 8's proof method conflicts with Part 4 | design Open question 8 is rbp's |

---

## Task 24: the tree partition and the new types (Batch L)

**Files:** modify `src/scope/tree.rs`, `src/scope/test_util.rs`, `src/scope/mod.rs`,
`src/schemata/mod.rs`, `src/list.rs` if it matches on `Reason` or `FullInput`. Create
`src/scope/rules.rs`.

- [ ] **Step 1: start.** `df -h /System/Volumes/Data` (stop under 12 GiB). Run the whole
  `cargo nextest run --all-features --test-threads 2` and record the pass, fail and skip counts at
  the starting commit, with the name of every failure. Task 27 compares against them.

- [ ] **Step 2: the partition test, in `src/scope/tree.rs`'s `mod test`.** Verbatim:

```rust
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
```

  Run: `cargo nextest run --all-features -E 'test(/scope::tree::test::each_line_sits/)'`.
  RED at `557b6e2` (design Measured 26): it does not compile, with E0433 for `Place` and E0599
  for `place` and `macro_names`. Add Step 6's names as stubs first: `place` returns `None`, and
  `macro_names` returns an empty set the tree holds. Then watch it fail at its first row:
  `left: "unreached"`, `right: "outside"`, `src/lib.rs:3`. That failure is predicted.

- [ ] **Step 3: the test layout marks a `tests/` root as test-only.** In `src/scope/test_util.rs`,
  `crate_root` becomes, verbatim:

```rust
/// The crate `path` is the root of, by the layout [`tree`] describes.
fn crate_root(path: &Utf8Path) -> Option<CrateRoot> {
    let file_name = path.file_name()?;
    let parent = path.parent()?;
    let (package_dir, name, build_script, test_only) = if file_name == "build.rs" {
        (parent.to_owned(), "build_script_build".to_owned(), true, false)
    } else if file_name == "lib.rs" && parent.file_name() == Some("src") {
        let package_dir = parent.parent()?.to_owned();
        let name = package_dir.file_name().unwrap_or("p").replace('-', "_");
        (package_dir, name, false, false)
    } else if parent.file_name() == Some("tests") {
        let package_dir = parent.parent()?.to_owned();
        let name = path.file_stem()?.replace('-', "_");
        (package_dir, name, false, true)
    } else {
        return None;
    };
    Some(CrateRoot {
        name,
        root: path.to_owned(),
        package_dir,
        build_script,
        proc_macro: false,
        test_only,
    })
}
```

- [ ] **Step 4: a crate root knows whether only tests compile it.** On `CrateRoot`, after
  `proc_macro`:

```rust
    /// The target is a test, a bench or an example. Cargo compiles its code only into
    /// that target, never into a package's library or binaries.
    pub test_only: bool,
```

  INTENT: both production constructors set it from the target's kinds:
  `target.kind.contains(&TargetKind::Test)`, `Bench` or `Example`. They are
  `WorkspacePackages::read` (`src/scope/mod.rs:663`) and the tree reader in
  `src/schemata/mod.rs:2310`. The test constructor at `tree.rs:1918` sets `false`.

- [ ] **Step 5: each function knows its body.** On `FnItem`, after `lines`:

```rust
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
```

  INTENT, in `Indexer::function`, which `visit_item_fn`, `visit_impl_item_fn` and
  `visit_trait_item_fn` call:
  - `body` from `block.brace_token.span`: the open brace's line plus one, to the close brace's
    line less one.
  - `const_fn` as the indexer computes it today for `ItemKind::Function`.
  - `support`: the function is test-only (Step 6), or a `cfg` whose tokens hold the ident `test`
    outside a `not(…)` group is on it or on an item or module around it. Write that predicate
    beside `is_cfg_test` (`tree.rs:1500`). `is_cfg_test` keeps its meaning.
  - `opaque`: a `syn::visit::Visit` over the block. It records each `Stmt::Item`, of any kind,
    with no path, and each `ExprMacro` and `StmtMacro` with its path's last segment. It does not
    descend into a nested item, whose whole range is already recorded.

  Leave the `test` flag of `ItemKind::Function` and its path check at `tree.rs:649` as they are.
  The old resolver reads them until Task 27 deletes both.

- [ ] **Step 6: where a line sits.** In `src/scope/tree.rs`, beside `Tree`:

```rust
/// Where a line of a file sits, as the scope rules read it (design, Part 2).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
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
```

  On `Tree`:

```rust
    /// Where `line` of `file`, from 1, sits, or `None` for a file no crate root reaches.
    /// `macros` are the names a `macro_rules!` defines, in either tree.
    pub(crate) fn place(
        &self,
        file: &Utf8Path,
        line: usize,
        macros: &BTreeSet<String>,
    ) -> Option<Place<'_>>

    /// The names that a `macro_rules!` anywhere in the tree defines, in a body or not.
    pub(crate) fn macro_names(&self) -> &BTreeSet<String>

    /// Every crate root that reaches `file`.
    pub(crate) fn roots_of(&self, file: &Utf8Path) -> Vec<&CrateRoot>

    /// The crate roots whose code names `file` in an `include_str!`, `include_bytes!` or
    /// `include!` with a literal path, and that do not otherwise reach it.
    pub(crate) fn includers(&self, file: &Utf8Path) -> Vec<&CrateRoot>
```

  INTENT for `place`, in this order:
  - `None` when no root reaches `file`.
  - `NoToken` when no token touches the line. `IndexedFile` keeps the sorted line ranges of every
    token of `text.parse::<proc_macro2::TokenStream>()`, walked into every group, with both of a
    group's delimiters. A doc comment is an attribute token, so it holds a token. A multi-line
    string literal holds a token on each of its lines.
  - `TestOnly` when the line lies in a test-only item, or the file is test-only. The indexer
    records per file the line ranges of each item, `syn`'s `Item`, `ImplItem`, `TraitItem` and
    `ForeignItem` and each `Stmt::Item`, that carries `is_cfg_test` or an attribute whose path
    ends in `test`, attributes and doc comments included. A file is test-only when a `mod` under
    `is_cfg_test` declares it, or when every root that reaches it has `test_only`. A field, a
    statement, an expression or a match arm is not an item (design, Part 2).
  - The outermost function whose `body` holds the line, that is, one whose own lines lie in no
    other function's body. None is `OutsideBody`.
  - `InBodyItem` when the line lies in one of that function's `opaque` ranges whose path is
    `None` or a name in `macros`. Otherwise `Body`.

  INTENT for `macro_names`: the indexer records the ident of every `macro_rules!` item at any
  depth, an `Item::Macro` whose path is `macro_rules` and that has an ident.

  INTENT for `roots_of`: the roots the reach walk already records for each file. `crate_of` returns
  the first of them.

  INTENT for `includers`: the indexer records each `include_str!`, `include_bytes!` and `include!`
  invocation whose first argument is a string literal, in any position, resolved against the
  including file's directory with `scope::literals::normalize`. `includers` returns each root that
  reaches an including file and does not reach `file`. Task 25 reads it. Until then it carries the
  bridge allow.

- [ ] **Step 7: the new types.** Create `src/scope/rules.rs`, declared `mod rules;` in
  `src/scope/mod.rs` beside `mod resolve;`:

```rust
//! What each changed line of a diff marks.
//!
//! A line wholly inside the body of a production function marks that function. A line
//! of test-only code marks each test target that compiles it. Any other line of a Rust
//! file marks its package. A build input, or a file no crate root reaches, is an input
//! no rule resolves (design, Part 2).

/// One thing a changed line marks.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Mark {
    /// A line wholly inside the body of the production function at `path` of `file`
    /// changed. The tests that executed the function at the map are marked.
    Body {
        file: Utf8PathBuf,
        path: String,
        /// The function's lines at the base, which are its lines at the map, its
        /// attributes and doc comments included.
        lines: RangeInclusive<usize>,
        /// The first changed line that marked it, for a cause that names it.
        line: usize,
        /// The function is test support (`FnItem::support`).
        support: bool,
    },
    /// A change in production code of the package at `package_dir` that the body rule
    /// does not hold. Every mutant of that package and of its dependents runs, and every
    /// mutant a test of those packages executed at the map.
    Package { package_dir: Utf8PathBuf, cause: Cause },
    /// A change in test-only code that the test target whose crate root is `source`, in
    /// the package at `package_dir`, compiles. Every mutant a test of that target
    /// executed at the map runs, and, for a library's or a binary's own unit tests,
    /// every `none`-plan mutant of that crate.
    Target {
        package_dir: Utf8PathBuf,
        source: Utf8PathBuf,
        cause: Cause,
    },
}

/// What a diff marks, or the input that makes every mutant run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Resolution {
    /// Every mark: at most one per function, one per package and one per test target.
    Marked(Vec<Mark>),
    /// An input no rule resolves, so every mutant runs.
    Unresolved(FullInput),
}
```

  `rules.rs` imports `RangeInclusive`, `Utf8PathBuf`, and `Cause` and `FullInput` from `super`. A
  target's `source` is relative to its package directory, as a map test's `source` is.

  In `src/scope/mod.rs`, beside `Reason`:

```rust
/// Why a change takes the package rule or the target rule: `cause` on a `package` or a
/// `target` reason.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub(crate) enum Cause {
    /// A line that holds a token outside every function body: a signature, an attribute
    /// or a doc comment, an item, a field, a `use`, a `mod`, or a macro's definition or
    /// invocation outside a body.
    OutsideBody { file: String, line: usize },
    /// A line inside a body, in an item nested in the body or in an invocation of a macro
    /// the trees define. Either can emit an item, such as an impl, that reaches past the
    /// function.
    ItemInBody { file: String, line: usize },
    /// A line inside a body whose code runs when a crate builds: a `const fn`, a build
    /// script, a proc-macro, or a package a build script or a proc-macro depends on. No
    /// test's coverage sees it run.
    CompileTime { file: String, line: usize },
    /// A line inside the body of a function the map holds no record of, by path or by
    /// extent, such as one new since the map.
    UnknownFunction {
        file: String,
        line: usize,
        item: String,
    },
    /// A renamed `.rs` file. The packages of both of its paths run.
    RenamedFile { file: String, base_path: String },
    /// A changed `.rs` file that an `include_str!`, `include_bytes!` or `include!` with a
    /// literal path names, in a crate that does not otherwise reach it. The text is that
    /// crate's data.
    IncludedFile { file: String, line: usize },
    /// A line of test-only code. Only the test targets that compile it can see it.
    TestOnly { file: String, line: usize },
}
```

  `Reason` gains, before `Test`:

```rust
    /// The diff changed production code of `package` in a way the body rule does not
    /// hold, for `cause`. The mutant is in that package or one that depends on it, or a
    /// test of those packages executed it at the map. `package` is the directory from the
    /// tree root, `.` for the root.
    Package { package: String, cause: Cause },
    /// The diff changed test-only code of the test target whose crate root is `source` in
    /// `package`, for `cause`. A test of that target executed the mutant at the map, or
    /// the mutant is a `none`-plan mutant of that crate.
    Target {
        package: String,
        source: String,
        cause: Cause,
    },
```

  `FullInput` gains:

```rust
    /// A changed file that is not a build input, and that no crate root of a workspace
    /// member reaches: a file that is not Rust, a `.rs` fixture, or a file of a package
    /// outside the workspace. A test can build its path at run time.
    UnreachedFile { file: String },
    /// The diff's base side is not the map's tree at `line` of `file`: a line whose hash
    /// differs, or a file the trees index that the map does not name (`line` 0). The diff
    /// must start at the tree the map was collected on.
    BaseDiffers { file: String, line: usize },
```

  INTENT: `Cause::kind` returns the serialized `kind`. `Reason::kind` and `FullInput::kind` gain
  their arms. `Reason::rendered` is test code, so its arms are verbatim:
  `Reason::Package { package, cause } => format!("package {package} {}", cause.kind()),` and
  `Reason::Target { package, source, cause } => format!("target {package} {source} {}", cause.kind()),`.
  Every `match` on `Reason` or `FullInput` follows, `src/list.rs` included if it has one. Each new
  item that nothing calls yet carries the bridge allow, naming the task that first uses it.

- [ ] **Step 8: run and commit.** Expected: `each_line_sits_in_one_place` passes, and
  `cargo nextest run --all-features -E 'test(/scope::tree::test::/)'` runs 5 tests and passes.
  Then `cargo fmt --all --check`, `cargo clippy --all-targets --all-features -- -D warnings`, and
  `cargo nextest run --all-features -E 'test(/scope::/)'`, all clean.

```
git add src/scope/rules.rs
git commit -m 'Place each changed line: no token, test-only, a body, an item in a body, or outside' -- src/scope/tree.rs src/scope/test_util.rs src/scope/mod.rs src/scope/rules.rs src/schemata/mod.rs
```

  Add `src/list.rs` to the paths if Step 7 changed it.

---

## Task 25: the resolver (Batch M)

**Files:** modify `src/scope/rules.rs`, `src/scope/test_util.rs`, `src/scope/mod.rs`.

- [ ] **Step 1: three test helpers in `src/scope/test_util.rs`**, after `unified`. Test code,
  verbatim. Task 26's selection tests use them too:

```rust
/// The head of `base` with `from` replaced once by `to`. A `from` that `base` does not
/// hold would leave the head equal to the base, so it panics.
pub(crate) fn edited(base: &str, from: &str, to: &str) -> String {
    assert!(base.contains(from), "{from:?} is not in the base");
    base.replacen(from, to, 1)
}

/// Owned files as the selection helpers take them.
pub(crate) fn as_refs<'f>(files: &'f [(&'f str, String)]) -> Vec<(&'f str, &'f str)> {
    files
        .iter()
        .map(|(path, text)| (*path, text.as_str()))
        .collect()
}

/// The change from the files `base` to the files `head`: every path either one names,
/// diffed as `git diff` writes it.
pub(crate) fn diff_of(base: &[(&str, &str)], head: &[(&str, &str)]) -> Changes {
    let text_of = |files: &[(&str, &str)], path: &str| {
        files
            .iter()
            .find(|(p, _)| *p == path)
            .map_or("", |(_, text)| *text)
            .to_owned()
    };
    let paths = base
        .iter()
        .chain(head)
        .map(|(path, _)| *path)
        .collect::<BTreeSet<_>>();
    let diff = paths
        .iter()
        .map(|path| unified(path, &text_of(base, path), &text_of(head, path)))
        .collect::<String>();
    Changes::parse(&diff).unwrap()
}
```

- [ ] **Step 2: the resolution tests, at the end of `src/scope/rules.rs`.** Verbatim:

```rust
#[cfg(test)]
mod test {
    use std::collections::BTreeSet;

    use camino::Utf8PathBuf;
    use indoc::indoc;

    use super::*;
    use crate::scope::test_util::{as_refs, diff_of, edited, set, tree};

    /// The marks of the change from the files `base` to the files `head`, rendered.
    fn marked(
        base: &[(&str, &str)],
        head: &[(&str, &str)],
        packages: &Packages,
    ) -> BTreeSet<String> {
        resolve(&tree(base), &tree(head), &diff_of(base, head), packages).marked()
    }

    #[test]
    fn a_changed_line_marks_its_function_its_package_or_its_test_targets() {
        let lib = indoc! {"
            macro_rules! twice {
                ($e:expr) => {
                    $e * 2
                };
            }
            pub fn f(n: u32) -> u32 {
                let m = n + 1;
                twice!(m)
            }
            pub const fn k(n: u32) -> u32 {
                n + 3
            }
            // a note
            pub fn h() -> u32 {
                2
            }
            #[cfg(test)]
            mod tests {
                #[test]
                fn t() {
                    assert_eq!(super::h(), 2);
                }
            }
        "};
        let build = "fn main() {\n    let _ = 1;\n}\n";
        let common = "pub fn setup() -> u32 {\n    7\n}\n";
        let a = "mod common;\n#[test]\nfn a() {\n    assert_eq!(common::setup(), 7);\n}\n";
        let b = "mod common;\n#[test]\nfn b() {\n    assert_eq!(common::setup(), 7);\n}\n";
        let base = [
            ("src/lib.rs", lib),
            ("build.rs", build),
            ("tests/a.rs", a),
            ("tests/b.rs", b),
            ("tests/common/mod.rs", common),
        ];
        let rows: [(&str, &str, &str, &[&str]); 11] = [
            (
                "src/lib.rs",
                "let m = n + 1;",
                "let m = n + 2;",
                &["body src/lib.rs: f"],
            ),
            // A deleted line is read at the base, and an inserted one at the head.
            (
                "src/lib.rs",
                "    let m = n + 1;\n",
                "",
                &["body src/lib.rs: f"],
            ),
            (
                "src/lib.rs",
                "    let m = n + 1;\n",
                "    let m = n + 1;\n    let _ = m;\n",
                &["body src/lib.rs: f"],
            ),
            (
                "src/lib.rs",
                "twice!(m)",
                "twice!(m + 0)",
                &["package . item_in_body"],
            ),
            // Code that runs when a crate builds is not run by a test coverage sees.
            ("src/lib.rs", "n + 3", "n + 4", &["package . compile_time"]),
            ("build.rs", "= 1", "= 2", &["package . compile_time"]),
            (
                "src/lib.rs",
                "pub fn h() -> u32 {",
                "pub fn h() -> u64 {",
                &["package . outside_body"],
            ),
            (
                "src/lib.rs",
                "$e * 2",
                "$e * 3",
                &["package . outside_body"],
            ),
            ("src/lib.rs", "// a note", "// another note", &[]),
            // Test-only code marks each test target that compiles it.
            (
                "src/lib.rs",
                "super::h(), 2",
                "super::h(), 3",
                &["target . src/lib.rs test_only"],
            ),
            (
                "tests/common/mod.rs",
                "    7\n",
                "    8\n",
                &[
                    "target . tests/a.rs test_only",
                    "target . tests/b.rs test_only",
                ],
            ),
        ];
        for (file, from, to, expected) in rows {
            let head = base.map(|(path, text)| {
                let text = if path == file {
                    edited(text, from, to)
                } else {
                    text.to_owned()
                };
                (path, text)
            });
            assert_eq!(
                marked(&base, &as_refs(&head), &Packages::default()),
                expected
                    .iter()
                    .map(|m| (*m).to_owned())
                    .collect::<BTreeSet<_>>(),
                "{file}: {from}"
            );
        }
        // A package whose code runs when another package builds.
        let compile_time = Packages {
            compile_time: BTreeSet::from([Utf8PathBuf::new()]),
            ..Packages::default()
        };
        let head = [("src/lib.rs", edited(lib, "n + 1", "n + 2"))];
        assert_eq!(
            marked(&base[..1], &as_refs(&head), &compile_time),
            set(["package . compile_time"])
        );
        // A renamed file runs the packages of both its paths. Without that, a rename that
        // only inserts lines would lose the old test target's kills.
        let renamed = indoc! {"
            diff --git a/tests/old.rs b/tests/new.rs
            similarity index 80%
            rename from tests/old.rs
            rename to tests/new.rs
            --- a/tests/old.rs
            +++ b/tests/new.rs
            @@ -3,0 +4 @@ fn o() {
            +    assert!(!false);
        "};
        let old = "#[test]\nfn o() {\n    assert!(true);\n}\n";
        let new = "#[test]\nfn o() {\n    assert!(true);\n    assert!(!false);\n}\n";
        let resolution = resolve(
            &tree(&[("src/lib.rs", lib), ("tests/old.rs", old)]),
            &tree(&[("src/lib.rs", lib), ("tests/new.rs", new)]),
            &Changes::parse(renamed).unwrap(),
            &Packages::default(),
        );
        assert_eq!(resolution.marked(), set(["package . renamed_file"]));
    }

    #[test]
    fn the_map_s_concurrency_verdict_holds_only_for_edits_inside_production_function_bodies() {
        let lib = indoc! {r#"
            pub fn a() -> u32 {
                11
            }
            #[cfg(any(test, feature = "testing"))]
            pub mod testing {
                pub fn seed() -> u32 {
                    3
                }
            }
            #[cfg(test)]
            mod tests {
                #[test]
                fn t() {
                    assert_eq!(super::a(), 11);
                }
            }
        "#};
        let holds = |from: &str, to: &str| {
            let base = [("src/lib.rs", lib)];
            let head = [("src/lib.rs", edited(lib, from, to))];
            let head = as_refs(&head);
            verdict_holds(&resolve(
                &tree(&base),
                &tree(&head),
                &diff_of(&base, &head),
                &Packages::default(),
            ))
        };
        assert!(holds("    11\n", "    12\n"));
        // A shared helper under `cfg(any(test, …))` is production code to the selection,
        // and test support to the verdict.
        assert!(!holds("        3\n", "        4\n"));
        // A test added or changed may interfere with its copies.
        assert!(!holds(
            "    #[test]\n    fn t() {",
            "    #[test]\n    fn t2() {}\n    #[test]\n    fn t() {"
        ));
        assert!(!holds("super::a(), 11", "super::a(), 12"));
        assert!(!holds("pub fn a() -> u32 {", "pub fn a() -> u64 {"));
    }
}
```

  Run: `cargo nextest run --all-features -E 'test(/scope::rules::test::/)'`. Expected count 2.
  RED at `557b6e2` (design Measured 26): they do not compile, with E0425 for `resolve` and
  `verdict_holds`. After Task 24 the types exist. Add `resolve` returning
  `Resolution::Marked(Vec::new())` and `verdict_holds` returning `true` as stubs, with Step 3's
  renderers. Then watch the first test fail at its first row, `left: {}`,
  `right: {"body src/lib.rs: f"}`, and the verdict test fail at its second assertion, the
  `cfg(any(test, …))` one. Both failures are predicted.

- [ ] **Step 3: the test renderers, in `src/scope/rules.rs`.** Test code, verbatim:

```rust
#[cfg(test)]
impl Mark {
    /// The mark as `body <file>: <path>`, `package <dir> <cause kind>` or
    /// `target <dir> <source> <cause kind>`, with `.` for the root package.
    fn rendered(&self) -> String {
        match self {
            Mark::Body { file, path, .. } => format!("body {file}: {path}"),
            Mark::Package { package_dir, cause } => {
                format!("package {} {}", super::display_dir(package_dir), cause.kind())
            }
            Mark::Target {
                package_dir,
                source,
                cause,
            } => format!(
                "target {} {source} {}",
                super::display_dir(package_dir),
                cause.kind()
            ),
        }
    }
}

#[cfg(test)]
impl Resolution {
    /// Each mark, rendered, or none when an input is unresolved.
    pub(crate) fn marked(&self) -> BTreeSet<String> {
        match self {
            Resolution::Marked(marks) => marks.iter().map(Mark::rendered).collect(),
            Resolution::Unresolved(_) => BTreeSet::new(),
        }
    }
}
```

  INTENT: `display_dir`, in `src/scope/mod.rs`, private to `scope`, is the one place the root
  package's empty directory becomes `.`. Task 26's `Reason::Package` and `Reason::Target` store
  its result.

- [ ] **Step 4: `resolve`.** In `src/scope/rules.rs`:

```rust
/// Resolve every changed line to marks.
///
/// Each line is read in the tree of its side: a deleted base line at the base, and an
/// inserted head line at the head. A build input, a file no crate root reaches, or a
/// `.rs` patch with no hunks is an input no rule resolves, and the first one stops the
/// resolution. A line that holds no token marks nothing. A line of test-only code marks
/// each test target that compiles it. A line wholly inside the body of a production
/// function that runs only when a test runs it marks that function. Any other line marks
/// its package (design, Part 2).
pub(crate) fn resolve(
    base: &Tree,
    head: &Tree,
    changes: &Changes,
    packages: &Packages,
) -> Resolution
```

  INTENT. `macros` is the union of both trees' `macro_names`. For each changed file, in diff
  order:
  1. Its path or its base path is a build input, by `literals::is_build_input`: `BuildInput`.
  2. Its path is not `.rs`: `UnreachedFile`.
  3. `whole_file` is set: `BaseText`, as today.
  4. A `base_path` that differs from `path` is a rename. For each side, each root of that side's
     tree that reaches that side's path gives a `Package` mark with `Cause::RenamedFile`. When
     neither side's path is reached, `UnreachedFile`. Read no line of a renamed file: the
     package rule already covers both sides.
  5. Each line of `base_lines` is placed at the base, at the base path. Each line of `head_lines`
     is placed at the head. `place` gives `None`: `UnreachedFile`. `NoToken`: nothing.
     `TestOnly`: a `Target` mark with `Cause::TestOnly` for each root of `roots_of(file)` on
     that side that is not a build script. `source` is the root's path relative to its package
     directory. `InBodyItem`: a `Package` mark with `Cause::ItemInBody` for each root's package.
     `OutsideBody`: the same with `Cause::OutsideBody`.
  6. `Body(f)` takes the package rule with `Cause::CompileTime` when `f.const_fn`, when a root
     that reaches the file is a build script, or when a root's package is in
     `packages.compile_time`. Otherwise, on the base side, it is a `Body` mark on `f`. On the head
     side, `f` maps to its base function through the diff: `changes.base_line(path, b)`, where
     `b` is the line before `f.body`'s first line, gives the base line that opens the base
     function's body. The base function whose `body` starts on the line after it, with `f`'s
     path, gets the `Body` mark. No such function, or a `None` base line, gives a `Package` mark
     with `Cause::UnknownFunction` and `item` as `<file>: <path>`.
  7. A `.rs` file with an entry in `includers`, in either tree, also gives a `Package` mark with
     `Cause::IncludedFile` for each includer's package, at its first changed line.

  Keep one `Package` mark per package and one `Target` mark per target, each with its first
  cause, and one `Body` mark per function, with its first line. A `Body` mark's `lines` are the
  base function's `lines`, and `support` is its `support`.

- [ ] **Step 5: `verdict_holds`.** In `src/scope/rules.rs`:

```rust
/// Whether the map's verdict on tests run at once holds for this change: every mark is a
/// body edit of production code that is not test support. A change to a test, to a test
/// helper, or outside a body may change what the tests share, and the map's run never ran
/// that alongside its copies.
pub(crate) fn verdict_holds(resolution: &Resolution) -> bool
```

  INTENT: `Marked`, with every mark a `Body` whose `support` is false. `Unresolved` is false.
  A change of comments alone has no marks, and holds. `resolve` and `verdict_holds` carry the
  bridge allow until Task 26 calls them.

- [ ] **Step 6: run and commit.** Expected: both tests pass, and the count is 2. Then fmt,
  clippy, and `cargo nextest run --all-features -E 'test(/scope::/)'`, all clean.

```
git commit -m 'Resolve each changed line to its function, its test targets or its package' -- src/scope/rules.rs src/scope/test_util.rs src/scope/mod.rs
```

---

## Task 26: the selection, the base check, and the switch (Batch N)

**Files:** modify `src/scope/select.rs`, `src/scope/mod.rs`, `src/schemata/mod.rs`, `src/list.rs`
if it renders a reason, `tests/main.rs`.

- [ ] **Step 1: the selection tests, in `src/scope/select.rs`'s `mod test`.** Change its
  `test_util` import to `use crate::scope::test_util::{as_refs, diff_of, edited, tree};`. Delete
  `selected`, `mutants_with_equal_descriptions_bind_to_their_own_plans_by_position` and
  `a_map_that_names_no_file_selects_every_candidate`, which the block below replaces. Add the block
  at the end of the module, verbatim. `selected_at` resolves with the resolver the tree has today,
  as `selected` did. Step 3 changes that one call:

```rust
    /// Select among `candidates`, as (line, column, description) in `src/lib.rs` at the
    /// head, for the change from `base` to `head`, against `map`.
    fn selected(
        map: &CoverageMap,
        base: &[(&str, &str)],
        head: &[(&str, &str)],
        packages: &Packages,
        candidates: &[(usize, usize, &str)],
    ) -> Selection {
        let candidates = candidates
            .iter()
            .map(|(line, column, description)| ("src/lib.rs", *line, *column, *description))
            .collect_vec();
        selected_at(map, base, head, packages, &candidates)
    }

    /// Select among `candidates`, as (file, line, column, description) at the head, for
    /// the change from `base` to `head`, against `map`.
    fn selected_at(
        map: &CoverageMap,
        base: &[(&str, &str)],
        head: &[(&str, &str)],
        packages: &Packages,
        candidates: &[(&str, usize, usize, &str)],
    ) -> Selection {
        let base_tree = tree(base);
        let head_tree = tree(head);
        let changes = diff_of(base, head);
        let probed = Probed {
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
            .map(|(file, line, column, description)| Candidate {
                file: (*file).into(),
                span: Span::quad(*line, *column, *line, column + 1),
                description: (*description).to_owned(),
            })
            .collect_vec();
        select(
            &candidates,
            &resolution,
            &changes,
            map,
            &base_tree,
            packages,
        )
    }

    /// The shapes the adversarial review of 2026-12-03 demonstrated, each a change outside
    /// every function body that marked nothing. `src/lib.rs` is `AT_MAP` followed by more
    /// items, so `t0` and `t1` still execute `a`, `b` and `c`.
    #[test]
    fn a_change_outside_a_function_body_selects_every_mutant_of_its_package() {
        let getter = indoc! {"
            macro_rules! getter {
                ($name:ident, $value:expr) => {
                    pub fn $name() -> u32 {
                        $value
                    }
                };
            }
            pub struct X;
            impl X {
                getter!(one, 1);
            }
        "};
        let sub_for = indoc! {"
            macro_rules! sub_for {
                ($t:ident) => {
                    impl std::ops::Sub for $t {
                        type Output = $t;
                        fn sub(self, other: $t) -> $t {
                            $t(self.0 - other.0)
                        }
                    }
                };
            }
            pub struct Money(pub i64);
        "};
        let money = indoc! {"
            pub struct Money(pub i64);
            impl std::ops::Sub<i64> for Money {
                type Output = Money;
                fn sub(self, other: i64) -> Money {
                    Money(self.0 - other)
                }
            }
        "};
        let sub_money = indoc! {"
            impl std::ops::Sub<Money> for Money {
                type Output = Money;
                fn sub(self, other: Money) -> Money {
                    Money(self.0 - other.0)
                }
            }
        "};
        let div_money = indoc! {"
            impl std::ops::Div<Money> for f64 {
                type Output = f64;
                fn div(self, other: Money) -> f64 {
                    self / other.0 as f64
                }
            }
        "};
        let speak = indoc! {"
            pub trait Speak {
                fn speak(&self) -> u32;
            }
            impl Speak for u32 {
                fn speak(&self) -> u32 {
                    *self
                }
            }
        "};
        let uses_prelude = indoc! {"
            pub mod ext1;
            pub mod ext2;
            pub mod prelude;
            use crate::prelude::*;
            pub fn spoken(d: u32) -> u32 {
                d.speak()
            }
        "};
        let lib = |extra: &str| format!("{AT_MAP}{extra}");
        let with_prelude = |module: &str| {
            vec![
                ("src/lib.rs", lib(uses_prelude)),
                ("src/ext1.rs", speak.to_owned()),
                ("src/ext2.rs", speak.to_owned()),
                (
                    "src/prelude.rs",
                    format!("pub use crate::{module}::Speak as _;\n"),
                ),
            ]
        };
        let shapes = [
            (
                "p11: a macro invocation inside an impl",
                vec![("src/lib.rs", lib(getter))],
                vec![("src/lib.rs", lib(&edited(getter, "one, 1", "one, 2")))],
            ),
            (
                "p1b: a new invocation of a tree macro that emits an impl",
                vec![("src/lib.rs", lib(sub_for))],
                vec![("src/lib.rs", lib(&format!("{sub_for}sub_for!(Money);\n")))],
            ),
            (
                "p3: a new impl of a trait the type already implements",
                vec![("src/lib.rs", lib(money))],
                vec![("src/lib.rs", lib(&format!("{money}{sub_money}")))],
            ),
            (
                "p4: a new impl for a foreign type",
                vec![("src/lib.rs", lib(money))],
                vec![("src/lib.rs", lib(&format!("{money}{div_money}")))],
            ),
            (
                "p8: a trait import retargeted through `as _` and a glob",
                with_prelude("ext1"),
                with_prelude("ext2"),
            ),
        ];
        let package = Some("package . outside_body".to_owned());
        for (shape, base, head) in &shapes {
            let mut map = map_of(
                &base[0].1,
                AT_MAP_FUNCTIONS,
                &[
                    (A.0, A.1, A.2, &[0]),
                    (B.0, B.1, B.2, &[0, 1]),
                    (C.0, C.1, C.2, &[1]),
                ],
            );
            // The map is the base's: it names every file the base holds.
            for (path, text) in &base[1..] {
                map.files.insert(
                    (*path).to_owned(),
                    MappedFile {
                        lines: line_hashes(text),
                    },
                );
            }
            let selection = selected(
                &map,
                &as_refs(base),
                &as_refs(head),
                &Packages::default(),
                &[A, B, C],
            );
            assert_eq!(
                selection.rendered(),
                [package.clone(), package.clone(), package.clone()],
                "{shape}"
            );
        }
    }

    /// The adversarial review's `s2` and `s3`: a mutant no test reached at the map, in a
    /// function a signature or a field type change reaches without the function changing.
    #[test]
    fn a_none_plan_mutant_beside_a_changed_signature_or_field_type_is_selected() {
        // `s2`: two functions with one path in one file. The first one's return type
        // changes, and a mutant on its body line had no plan.
        let getters = indoc! {"
            pub struct W<T>(pub T);
            impl W<u8> {
                pub fn get(&self) -> u8 {
                    self.0
                }
            }
            impl W<u16> {
                pub fn get(&self) -> u16 {
                    self.0
                }
            }
        "};
        // `s3`: a field type changes on a type with no derive, and `twice` reaches the
        // field without naming the type.
        let cents = indoc! {"
            pub struct Cents(pub u32);
            pub fn cents(n: u32) -> Cents {
                Cents(n)
            }
            pub fn twice(n: u32) -> u32 {
                let c = cents(n);
                c.0 + c.0
            }
        "};
        let cases = [
            (
                getters,
                edited(getters, "-> u8 {", "-> u32 {"),
                (21, 9, "replace W<u8>::get -> u8 with 0"),
            ),
            (
                cents,
                edited(cents, "Cents(pub u32)", "Cents(pub i64)"),
                (24, 9, "replace + with - in twice"),
            ),
        ];
        for (extra, head_extra, candidate) in cases {
            let base = format!("{AT_MAP}{extra}");
            let head = format!("{AT_MAP}{head_extra}");
            let mut map = map_of(
                &base,
                AT_MAP_FUNCTIONS,
                &[(candidate.0, candidate.1, candidate.2, &[])],
            );
            map.mutants[0].plan = MapPlan::None;
            let selection = selected(
                &map,
                &[("src/lib.rs", &base)],
                &[("src/lib.rs", &head)],
                &Packages::default(),
                &[candidate],
            );
            assert_eq!(
                selection.rendered(),
                [Some("package . outside_body".to_owned())],
                "{}",
                candidate.2
            );
        }
    }

    /// The adversarial review's `p6` and `p10`: a file no crate root reaches can be read
    /// by any test through a path built at run time, so no rule can place it.
    #[test]
    fn a_changed_file_no_crate_root_reaches_runs_every_mutant_whatever_it_is() {
        let core = indoc! {r#"
            pub fn fixtures() -> std::path::PathBuf {
                std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures")
            }
        "#};
        let cases = [
            ("fixtures/a.json", "{}\n", "{\"a\": 1}\n", "unreached_file"),
            (
                "apps/core/data/b.json",
                "{}\n",
                "{\"b\": 1}\n",
                "unreached_file",
            ),
            // A package outside the workspace: no root of the trees reaches its file.
            (
                "deep/src/imp.rs",
                "pub fn d() -> u32 {\n    1\n}\n",
                "pub fn d() -> u32 {\n    2\n}\n",
                "unreached_file",
            ),
            ("Cargo.lock", "# a\n", "# b\n", "build_input"),
        ];
        for (file, before, after, kind) in cases {
            let selection = selected(
                &at_map_mutants(),
                &[("apps/core/src/lib.rs", core), (file, before)],
                &[("apps/core/src/lib.rs", core), (file, after)],
                &Packages::default(),
                &[],
            );
            assert_eq!(selection.full(), Some(kind), "{file}");
        }
    }

    #[test]
    fn a_change_outside_a_body_selects_its_package_its_dependents_and_what_their_tests_executed() {
        let util = "pub fn u(n: u32) -> u32 {\n    n + 7\n}\n";
        let other = "pub fn o(n: u32) -> u32 {\n    n + 9\n}\n";
        let mut map = at_map_mutants();
        for (file, text) in [("util/src/lib.rs", util), ("other/src/lib.rs", other)] {
            map.files.insert(
                file.to_owned(),
                MappedFile {
                    lines: line_hashes(text),
                },
            );
        }
        // `t0` and `t1` are the root package's tests. `other`'s own test executed `o`.
        for test in &mut map.selections[0].tests {
            test.package_dir = Some(String::new());
        }
        map.selections.push(MapSelection {
            key: vec!["cargo".to_owned(), "test".to_owned(), "-p=other".to_owned()],
            complete: true,
            tests: vec![MapTest {
                package_dir: Some("other".to_owned()),
                target: "other".to_owned(),
                source: Some("src/lib.rs".to_owned()),
                name: Some("tests::o_adds_nine".to_owned()),
                seconds: 0.1,
                result: Isolated::Passed,
            }],
            functions: Vec::new(),
        });
        // `t0` executed `u`'s mutant. Only `other`'s test executed `o`'s.
        for (file, description, selection) in [
            ("util/src/lib.rs", "replace + with - in u", 0),
            ("other/src/lib.rs", "replace + with - in o", 1),
        ] {
            map.mutants.push(MapMutant {
                file: file.to_owned(),
                span: Span::quad(2, 7, 2, 8),
                description: description.to_owned(),
                selection: Some(selection),
                plan: MapPlan::Tests(vec![0]),
            });
        }
        let candidates = [
            ("src/lib.rs", A.0, A.1, A.2),
            ("util/src/lib.rs", 2, 7, "replace + with - in u"),
            ("other/src/lib.rs", 2, 7, "replace + with - in o"),
        ];
        // The root package depends on `util`. Nothing depends on `other`.
        let packages = Packages {
            dependents: BTreeMap::from([(
                Utf8PathBuf::from("util"),
                BTreeSet::from([Utf8PathBuf::new()]),
            )]),
            ..Packages::default()
        };
        let files = |lib: &str, util: &str| {
            vec![
                ("src/lib.rs", lib.to_owned()),
                ("util/src/lib.rs", util.to_owned()),
                ("other/src/lib.rs", other.to_owned()),
            ]
        };
        let select = |head: &[(&str, String)]| {
            selected_at(
                &map,
                &as_refs(&files(AT_MAP, util)),
                &as_refs(head),
                &packages,
                &candidates,
            )
            .rendered()
        };
        // A new impl of a type the base already has is global to its crate. In the root
        // package it runs the root's mutants, and `u`'s, which a test of the root package
        // executed. `o`'s test is `other`'s.
        let impl_for_u8 = "pub trait Tag {}\nimpl Tag for u8 {}\n";
        let root = Some("package . outside_body".to_owned());
        assert_eq!(
            select(&files(&format!("{AT_MAP}{impl_for_u8}"), util)),
            [root.clone(), root, None]
        );
        // In `util` it runs `util`'s mutants and those of the root package, which depends
        // on it.
        let in_util = Some("package util outside_body".to_owned());
        assert_eq!(
            select(&files(AT_MAP, &format!("{util}{impl_for_u8}"))),
            [in_util.clone(), in_util, None]
        );
    }

    #[test]
    fn a_body_edit_of_a_function_the_map_holds_no_record_of_selects_its_package() {
        let base = format!("{AT_MAP}pub mod extra;\n");
        let extra = "pub fn e(n: u32) -> u32 {\n    n + 5\n}\n";
        let mut map = map_of(
            &base,
            AT_MAP_FUNCTIONS,
            &[
                (A.0, A.1, A.2, &[0]),
                (B.0, B.1, B.2, &[0, 1]),
                (C.0, C.1, C.2, &[1]),
            ],
        );
        // The map names `src/extra.rs`, and holds no function of it.
        map.files.insert(
            "src/extra.rs".to_owned(),
            MappedFile {
                lines: line_hashes(extra),
            },
        );
        let selection = selected(
            &map,
            &[("src/lib.rs", &base), ("src/extra.rs", extra)],
            &[
                ("src/lib.rs", &base),
                ("src/extra.rs", &edited(extra, "n + 5", "n + 6")),
            ],
            &Packages::default(),
            &[A, B, C],
        );
        let package = Some("package . unknown_function".to_owned());
        assert_eq!(
            selection.rendered(),
            [package.clone(), package.clone(), package]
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
        // A comment above both shifts them down a line, and marks nothing. The change to
        // `d`'s body marks `t1`.
        let head = format!("// a note\n{}", leads.replace("    n\n", "    n + 0\n"));
        let selection = selected(
            &map,
            &[("src/lib.rs", leads)],
            &[("src/lib.rs", &head)],
            &Packages::default(),
            &[(3, 15, description), (4, 7, description)],
        );
        assert_eq!(
            selection.rendered(),
            [None, Some("test p::tests::t1 src/lib.rs: d".to_owned())]
        );
    }

    #[test]
    fn a_none_plan_mutant_in_a_function_whose_body_changed_is_selected() {
        let base = indoc! {"
            pub fn c(n: u32) -> u32 {
                let m = n + 1;
                m - 3
            }
            #[cfg(test)]
            mod tests {
                #[test]
                fn t0() { assert_eq!(super::c(4), 2); }
            }
        "};
        // No test reached `c`'s last line at the map, or its mutant did not build.
        let mut map = map_of(
            base,
            &[("c", 1, 4, &[0]), ("tests::t0", 7, 8, &[0])],
            &[
                (2, 15, "replace + with - in c", &[0]),
                (3, 7, "replace - with + in c", &[]),
            ],
        );
        map.mutants[1].plan = MapPlan::None;
        let head = edited(base, "n + 1", "n + 2");
        let selection = selected(
            &map,
            &[("src/lib.rs", base)],
            &[("src/lib.rs", &head)],
            &Packages::default(),
            &[
                (2, 15, "replace + with - in c"),
                (3, 7, "replace - with + in c"),
            ],
        );
        assert_eq!(
            selection.rendered(),
            [
                Some("in_diff".to_owned()),
                Some("unreached src/lib.rs: c".to_owned()),
            ]
        );
    }

    #[test]
    fn a_map_that_names_no_file_selects_every_candidate() {
        // A tree that `syn` can't parse writes a map with no files and no paths.
        let mut map = at_map_mutants();
        map.files.clear();
        for function in &mut map.selections[0].functions {
            function.path = None;
        }
        let head = AT_MAP.replace("n + 1", "n + 10");
        let selection = selected(
            &map,
            &[("src/lib.rs", AT_MAP)],
            &[("src/lib.rs", &head)],
            &Packages::default(),
            &[A, B, C],
        );
        // The map names no file, so it cannot show that the diff starts at its tree.
        assert_eq!(selection.full(), Some("base_differs"));
    }

    /// The adversarial review's HIGH 1 of `d013e25`. Between the map's tree and the
    /// branch's base, `g` came to call `W::len`. Read from the branch's base, `len`'s edit
    /// reached no test. Read from the map's tree, `g`'s edit reaches `t1`. A diff from any
    /// other base runs every mutant.
    #[test]
    fn the_diff_starts_at_the_map_s_tree_and_any_other_base_runs_every_mutant() {
        let at_map = indoc! {"
            pub struct W(pub u32);
            impl W {
                pub fn len(&self) -> u32 {
                    self.0 + 1
                }
            }
            pub fn g(x: u32) -> u32 {
                let y = x;
                y * 2
            }
            #[cfg(test)]
            mod tests {
                use super::*;
                #[test]
                fn t1() {
                    assert_eq!(g(3), 6);
                }
            }
        "};
        let at_base = edited(at_map, "let y = x;", "let y = W(x).len() - 1;");
        let at_head = edited(&at_base, "self.0 + 1", "self.0 - 1");
        let mutant = (9, 7, "replace * with + in g");
        let map = map_of(
            at_map,
            &[
                ("W::len", 3, 5, &[]),
                ("g", 7, 10, &[1]),
                ("tests::t1", 15, 17, &[1]),
            ],
            &[(mutant.0, mutant.1, mutant.2, &[1])],
        );
        let from_map = selected(
            &map,
            &[("src/lib.rs", at_map)],
            &[("src/lib.rs", &at_head)],
            &Packages::default(),
            &[mutant],
        );
        assert_eq!(
            from_map.rendered(),
            [Some("test p::tests::t1 src/lib.rs: g".to_owned())]
        );
        let from_base = selected(
            &map,
            &[("src/lib.rs", &at_base)],
            &[("src/lib.rs", &at_head)],
            &Packages::default(),
            &[mutant],
        );
        assert_eq!(from_base.full(), Some("base_differs"));
    }

    /// Any change in test-only code takes the target rule: the mutants whose plans hold a
    /// test of its own target, an `all` plan in a selection that holds one, and, for a
    /// library's own unit tests, the crate's `none`-plan mutants. Another target's tests,
    /// and the mutants only they executed, are left out.
    #[test]
    fn a_test_only_change_selects_what_its_own_target_s_tests_executed() {
        let lib = indoc! {"
            pub fn a(n: u32) -> u32 {
                n + 1
            }
            pub fn b(n: u32) -> u32 {
                n * 2
            }
            pub fn c(n: u32) -> u32 {
                n - 3
            }
            pub fn d(n: u32) -> u32 {
                n / 5
            }
            #[cfg(test)]
            mod tests {
                use super::*;
                #[test]
                fn t0() {
                    assert_eq!(a(1), 2);
                }
                #[test]
                fn t1() {
                    assert_eq!(b(2), 4);
                }
            }
        "};
        let it = "#[test]\nfn it() {\n    assert_eq!(p::d(10), 2);\n}\n";
        let candidates = [
            (2, 7, "replace + with - in a"),
            (5, 7, "replace * with + in b"),
            (8, 7, "replace - with + in c"),
            (11, 7, "replace / with * in d"),
        ];
        let mut map = map_of(
            lib,
            &[
                ("a", 1, 3, &[0]),
                ("b", 4, 6, &[1]),
                ("c", 7, 9, &[]),
                ("d", 10, 12, &[]),
                ("tests::t0", 17, 19, &[0]),
                ("tests::t1", 21, 23, &[1]),
            ],
            &[
                (candidates[0].0, candidates[0].1, candidates[0].2, &[0]),
                (candidates[1].0, candidates[1].1, candidates[1].2, &[]),
                (candidates[2].0, candidates[2].1, candidates[2].2, &[]),
                (candidates[3].0, candidates[3].1, candidates[3].2, &[0]),
            ],
        );
        // `t0` and `t1` are the library's own unit tests. Only `tests/it.rs` executed `d`.
        for test in &mut map.selections[0].tests {
            test.package_dir = Some(String::new());
        }
        map.selections.push(MapSelection {
            key: vec![
                "cargo".to_owned(),
                "test".to_owned(),
                "--test=it".to_owned(),
            ],
            complete: true,
            tests: vec![MapTest {
                package_dir: Some(String::new()),
                target: "it".to_owned(),
                source: Some("tests/it.rs".to_owned()),
                name: Some("it".to_owned()),
                seconds: 0.1,
                result: Isolated::Passed,
            }],
            functions: Vec::new(),
        });
        map.mutants[1].plan = MapPlan::All;
        map.mutants[2].plan = MapPlan::None;
        map.mutants[3].selection = Some(1);
        map.files.insert(
            "tests/it.rs".to_owned(),
            MappedFile {
                lines: line_hashes(it),
            },
        );
        let in_lib = Some("target . src/lib.rs test_only".to_owned());
        let in_it = Some("target . tests/it.rs test_only".to_owned());
        let rows = [
            (
                "a test added",
                "src/lib.rs",
                "        assert_eq!(b(2), 4);\n    }\n",
                "        assert_eq!(b(2), 4);\n    }\n    #[test]\n    fn t2() {\n        assert_eq!(a(b(1)), 3);\n    }\n",
                [in_lib.clone(), in_lib.clone(), in_lib.clone(), None],
            ),
            (
                "a test's body edited",
                "src/lib.rs",
                "assert_eq!(b(2), 4);",
                "assert_eq!(b(3), 6);",
                [in_lib.clone(), in_lib.clone(), in_lib.clone(), None],
            ),
            (
                "a test removed",
                "src/lib.rs",
                "    #[test]\n    fn t0() {\n        assert_eq!(a(1), 2);\n    }\n",
                "",
                [in_lib.clone(), in_lib.clone(), in_lib.clone(), None],
            ),
            (
                "an import added to the tests' module",
                "src/lib.rs",
                "    use super::*;\n",
                "    use super::*;\n    use std::cmp::max;\n",
                [in_lib.clone(), in_lib.clone(), in_lib, None],
            ),
            (
                "a change in another test target",
                "tests/it.rs",
                "p::d(10), 2",
                "p::d(15), 3",
                [None, None, None, in_it],
            ),
        ];
        for (row, file, from, to, expected) in rows {
            let base = [("src/lib.rs", lib), ("tests/it.rs", it)];
            let head = base.map(|(path, text)| {
                let text = if path == file {
                    edited(text, from, to)
                } else {
                    text.to_owned()
                };
                (path, text)
            });
            let selection = selected(
                &map,
                &base,
                &as_refs(&head),
                &Packages::default(),
                &candidates,
            );
            assert_eq!(selection.rendered(), expected, "{row}");
        }
    }

    /// Package rule clauses 2 and 3. A test whose package the map does not name may be a
    /// test of the marked package, and an `all`-plan mutant in a selection that holds such
    /// a test may be killed only by it. A test of a package the mark does not reach selects
    /// nothing.
    #[test]
    fn a_package_mark_reaches_a_test_of_no_named_package_and_an_all_plan_beside_it() {
        let util = "pub fn u(n: u32) -> u32 {\n    n + 7\n}\n";
        let mut map = at_map_mutants();
        map.files.insert(
            "util/src/lib.rs".to_owned(),
            MappedFile {
                lines: line_hashes(util),
            },
        );
        // `t0` names no package. `t1` is the root package's.
        map.selections[0].tests[1].package_dir = Some(String::new());
        map.mutants[0].plan = MapPlan::Tests(vec![0]);
        map.mutants[1].plan = MapPlan::All;
        map.mutants[2].plan = MapPlan::Tests(vec![1]);
        let files = |util: &str| {
            vec![
                ("src/lib.rs", AT_MAP.to_owned()),
                ("util/src/lib.rs", util.to_owned()),
            ]
        };
        // Nothing depends on `util`, so clause 1 selects none of the root's mutants.
        let selection = selected_at(
            &map,
            &as_refs(&files(util)),
            &as_refs(&files(&format!(
                "{util}pub trait Tag {{}}\nimpl Tag for u8 {{}}\n"
            ))),
            &Packages::default(),
            &[
                ("src/lib.rs", A.0, A.1, A.2),
                ("src/lib.rs", B.0, B.1, B.2),
                ("src/lib.rs", C.0, C.1, C.2),
            ],
        );
        let util_rule = Some("package util outside_body".to_owned());
        assert_eq!(selection.rendered(), [util_rule.clone(), util_rule, None]);
    }

    /// A `.rs` file another crate includes as data is that crate's data. rbp's
    /// `backend-core` reads `yunyun`'s client this way, and does not depend on `yunyun`.
    #[test]
    fn a_file_another_crate_includes_as_data_selects_that_crate_s_package() {
        let other = "pub fn o(n: u32) -> u32 {\n    n + 9\n}\n";
        let lib =
            format!("{AT_MAP}pub const OTHER: &str = include_str!(\"../other/src/lib.rs\");\n");
        let mut map = map_of(
            &lib,
            AT_MAP_FUNCTIONS,
            &[
                (A.0, A.1, A.2, &[0]),
                (B.0, B.1, B.2, &[0, 1]),
                (C.0, C.1, C.2, &[1]),
            ],
        );
        map.files.insert(
            "other/src/lib.rs".to_owned(),
            MappedFile {
                lines: line_hashes(other),
            },
        );
        // Both tests are the root package's, so `other`'s own package rule selects none.
        for test in &mut map.selections[0].tests {
            test.package_dir = Some(String::new());
        }
        let files = |other: &str| {
            vec![
                ("src/lib.rs", lib.clone()),
                ("other/src/lib.rs", other.to_owned()),
            ]
        };
        let selection = selected_at(
            &map,
            &as_refs(&files(other)),
            &as_refs(&files(&edited(other, "n + 9", "n + 10"))),
            &Packages::default(),
            &[
                ("src/lib.rs", A.0, A.1, A.2),
                ("src/lib.rs", B.0, B.1, B.2),
                ("src/lib.rs", C.0, C.1, C.2),
            ],
        );
        let included = Some("package . included_file".to_owned());
        assert_eq!(
            selection.rendered(),
            [included.clone(), included.clone(), included]
        );
    }
```

  Run: `cargo nextest run --all-features -E 'test(/scope::select::test::/)'`. RED at `557b6e2`:
  design Measured 26 quotes each test's rows. Ten fail. `p3`'s row fails with three `test`
  reasons rather than `None`. `the_diff_starts_…` passes its first assertion, which is the
  control, and fails its second with `left: None`. Two pass, because they pin behaviour the tree
  has: `mutants_with_equal_…` and `a_none_plan_mutant_in_a_function_whose_body_changed_…`. Step 5
  breaks each by hand.

- [ ] **Step 2: delete the selection tests whose clauses this task reverses.** Each asserts a rule
  the decisions delete:
  `a_change_the_build_carries_to_every_test_runs_every_mutant_and_one_in_an_unrelated_package_selects_nothing`,
  `a_marked_function_in_a_file_the_map_does_not_name_runs_every_mutant`,
  `a_new_impl_for_a_type_the_base_has_selects_the_mutants_no_test_reached`,
  `a_none_plan_mutant_in_a_marked_function_is_selected`,
  `an_added_derive_selects_the_none_plan_mutants_of_the_packages_that_depend_on_its_type`,
  `a_function_changed_both_since_the_map_and_on_the_branch_runs_every_mutant` and
  `a_mutant_on_a_line_changed_since_the_map_is_selected`. The last two assert the bridge from C to
  B. `the_diff_starts_…` covers what replaces it. Keep
  `a_changed_function_selects_the_mutants_whose_plans_hold_a_test_that_executed_it`, the body
  rule's outcome example, `a_mark_no_test_executed_runs_full_only_in_an_incomplete_selection_and_selects_an_all_plan`
  and `a_mutant_the_map_does_not_hold_runs_every_mutant`. They pass before and after.

- [ ] **Step 3: the selection.** `select` and `select_located` take `&rules::Resolution`. In the
  test module, which imports `crate::scope::rules`, `selected_at`'s resolution becomes:

```rust
        let resolution = rules::resolve(&base_tree, &head_tree, &changes, packages);
```

  and its `probed` binding and the `ForeignNames`, `Probed` and old `resolve` imports go. `select`'s
  doc becomes:

```rust
/// Select the candidates the change can affect.
///
/// The diff must start at the map's tree: a base file the map does not name, or a base
/// line whose hash differs from the map's, runs every mutant (`base_differs`).
///
/// A candidate on a changed head line is `in_diff`. A candidate in a package that a
/// production change marked, or in a package that depends on one, is `package`. So is one
/// whose plan holds a test of those packages, or whose `all` plan is in a selection that
/// holds one. A candidate whose plan holds a test of a marked test target, or whose `all`
/// plan is in a selection that holds one, or a `none`-plan candidate of a marked unit-test
/// target's crate, is `target`. A candidate whose position and description match no
/// mutant of the map runs every mutant: an ordinal or a name alone would bind an equal
/// mutant's plan.
///
/// A body mark becomes the map's records of its function: by path, or by extents that
/// overlap its lines at the base, which are its lines at the map. None turns it into a
/// package mark. Their tests select every mutant whose plan holds one. A body mark that
/// reaches no test runs every mutant when its selection's coverage is incomplete, because
/// a test coverage could not see may have executed it.
```

  INTENT, in order:
  - `Unresolved(input)` is `Full(input)`.
  - The base check. For each file `base.files()` gives, a file `map.files` does not name is
    `BaseDiffers { file, line: 0 }`. Otherwise the first line whose `line_hashes` entry differs
    from the map's, or the first line past the shorter list, is `BaseDiffers { file, line }`.
    It runs before any mark is read.
  - Each `Body` mark: the map's functions as `map_functions` finds them today, by path and then
    by extent, with the mark's `lines` as its lines at the map. None gives a `Package` mark with
    `Cause::UnknownFunction` for each root of `base.roots_of(file)`. Otherwise apply the
    `unobserved_change` check as `reach` does today, keep the tests and selections, and keep the
    lines for `unreached`.
  - The `Package` marks give the set S: each marked package and every package in
    `packages.dependents` of it. A test belongs to S when its `package_dir` is in S or is
    `None`.
  - Each `Target` mark: a test belongs to it when its `package_dir` and `source` match the
    target's, or when either is `None`. The target is a unit-test target when its root is not
    `test_only`.
  - `reason`, per candidate, in this order. `in_diff` for a candidate on a changed head line.
    `package` when the candidate's package, from `base.roots_of`, is in S. Then the position:
    the candidate's line maps to the base through `changes.base_line`, and the map's mutant at
    that position with that description is its record. None is `MutantNotInMap`. Then `package`
    when its plan holds a test of S, or its plan is `all` in a selection that holds one. Then
    `target` when its plan holds a test of a marked target, or is `all` in a selection that holds
    one, or is `none` in a file a marked unit-test target's root reaches. Then the plan reasons,
    `test`, `unplanned` and `unreached`, as today.
  - `package` names the first marked package, by directory order, whose S reaches the candidate,
    with that mark's cause. `target` names the first marked target, by package and source. Both
    store `display_dir`'s form.
  - `marked_tests` holds the tests of `Body` marks only.

  `LineMap` leaves `select.rs`: the diff starts at the map's tree, so a base line is a map line.
  `Reason::Test` loses its `because` field, and `Because`, `Via::Displaced` and `Reached::viable`
  lose their last producer. Every item this step leaves dead carries the bridge allow. Do not
  delete it here: Task 27 does.

- [ ] **Step 4: the switch in `scope_mutants`.** In `src/scope/mod.rs`:
  - `Trees::read` parses every workspace member's crates, not only those that hold a file the map
    names and their dependencies. A change in an unrelated member then sits in its own package,
    whose rule selects nothing outside it and its dependents (design, Part 2, The trees).
  - `scope_mutants` calls `rules::resolve(&trees.base, &trees.head, &changes, &packages)` and
    passes the result to `select_located`.
  - `ScopeRecord::tests_changed` becomes:

```rust
    /// Every mark is a body edit of production code that is not test support, so the
    /// map's verdict on tests run at once holds (`rules::verdict_holds`).
    pub verdict_holds: bool,
```

  `scope_mutants` sets it from `rules::verdict_holds`, and a full selection sets it to `false`.
  `map_verdict` in `src/schemata/mod.rs` reads `.filter(|scope| scope.verdict_holds)`. The
  record literal in `a_scoped_report_counts_the_commands_run_to_prove_a_killer` changes its
  `tests_changed: true` line to `verdict_holds: false`. The verdict test there becomes, verbatim:

```rust
    #[test]
    fn a_scoped_run_takes_the_map_s_concurrent_verdict_only_when_the_verdict_holds() {
        let mut map = CoverageMap::empty();
        map.concurrent_baseline_passed = Some(true);
        map.test_jobs = 4;
        let record = |verdict_holds: bool| ScopeRecord {
            map: "coverage.json".into(),
            full_input: None,
            reasons: HashMap::new(),
            method_callers: None,
            base: Some(map.clone()),
            at_map: HashMap::new(),
            marked_tests: BTreeSet::new(),
            verdict_holds,
        };
        assert_eq!(map_verdict(Some(&record(true))), Some((true, 4)));
        // A change outside a production function's body may make the tests interfere.
        assert_eq!(map_verdict(Some(&record(false))), None);
        assert_eq!(map_verdict(None), None);
    }
```

  Its RED is a compile error, E0560 for `verdict_holds`, until the field is renamed. It then pins
  `map_verdict`'s filter: drop the `.filter` by hand, watch the second assertion fail, and restore
  it with an edit. `method_callers` leaves `ScopeRecord` in Task 27.

  The old `resolve`, `tests_changed`, `LineMap` and the modules only they use are dead now. Put the
  bridge allow on their `mod` declarations, `mod resolve;`, `mod lines;`, `mod callers;`,
  `mod displace;`, `mod foreign;`, `mod paths;` and `mod typename;`, and on each other item clippy
  names.

- [ ] **Step 5: break the two tests that passed at once.** In `Selector`'s position lookup, match
  the map's mutant on its description alone, ignoring its span. Watch
  `mutants_with_equal_descriptions_bind_to_their_own_plans_by_position` fail at its one
  assertion. Restore the code with an edit. In `reason`, make the `unreached` arm give `None`.
  Watch `a_none_plan_mutant_in_a_function_whose_body_changed_is_selected` fail at its second row.
  Restore the code with an edit. Record both failure lines in the batch report.

- [ ] **Step 6: the integration tests in `tests/main.rs`.**

  `coverage_scope_list_runs_every_mutant_on_a_proc_macro_change_in_schemata_compile_time_dependency_tree`
  becomes
  `coverage_scope_list_runs_a_proc_macro_s_package_and_its_dependents_in_schemata_compile_time_dependency_tree`.
  Its `for mutant in listed { … }` loop becomes, verbatim:

```rust
    // The proc-macro's body runs when its dependents build, so its package and every
    // package that depends on it run.
    let packaged = listed
        .iter()
        .filter(|m| m["selection_reason"]["kind"] == "package")
        .collect_vec();
    assert_ne!(packaged, [] as [&serde_json::Value; 0], "{listed:#?}");
    for mutant in packaged {
        let reason = &mutant["selection_reason"];
        assert_eq!(reason["package"], "macros", "{mutant:#}");
        assert_eq!(reason["cause"]["kind"], "compile_time", "{mutant:#}");
    }
    assert!(
        listed
            .iter()
            .all(|m| ["package", "in_diff"]
                .contains(&m["selection_reason"]["kind"].as_str().unwrap())),
        "{listed:#?}"
    );
```

  RED at `557b6e2` (design Measured 26): it fails at `assert_ne!(packaged, [])`, because every
  listed mutant was `full`.

  In `coverage_scope_run_records_why_a_mutant_run_the_classic_way_was_selected_in_coverage_scope_tree`,
  delete the line `assert_eq!(reason["because"], "changed", "{mutant:#}");`.

  `coverage_scope_list_selects_a_mutant_whose_killer_ran_it_where_coverage_could_not_see_in_schemata_env_cleared_tree`
  edits `greeting`'s signature line, which now takes the package rule, so its `test` reasons
  become `package`. `greeting`'s body is one line, and both of its mutants span the body, so a
  body edit would make them `in_diff`. Replace the test with this one, which asserts the same
  contract in the map, verbatim:

```rust
#[test]
fn coverage_scope_map_links_a_killer_that_ran_where_coverage_could_not_see_to_its_function_in_schemata_env_cleared_tree()
 {
    if !llvm_tools_available(
        "coverage_scope_map_links_a_killer_that_ran_where_coverage_could_not_see_to_its_function_in_schemata_env_cleared_tree",
    ) {
        return;
    }
    let tmp = copy_of_testdata("schemata_env_cleared");
    let map = coverage_scope_json(&coverage_scope_base_map(tmp.path(), &[]));
    // `greeting` runs only in a child whose environment the test clears, so no profile
    // shows the CLI test executing it. Its kill joins the test to `greeting`'s record, so
    // a body edit of `greeting` marks the test.
    let linked = map["selections"]
        .as_array()
        .unwrap()
        .iter()
        .enumerate()
        .flat_map(|(index, selection)| {
            let names = coverage_scope_test_names(&map, index);
            selection["functions"]
                .as_array()
                .unwrap()
                .iter()
                .filter(|f| f["path"] == "src/main.rs: greeting")
                .flat_map(|f| coverage_scope_named(&f["tests"], &names))
                .collect_vec()
        })
        .collect_vec();
    assert!(
        linked
            .iter()
            .any(|name| name.contains("greets_with_cleared_environment")),
        "{map:#}"
    );
}
```

  At `557b6e2` it passes (design Measured 26). Comment out the `link_plan_tests` call in
  `build_map` (`src/schemata/coverage/map.rs:167` at `557b6e2`) by hand, watch it fail at its
  `assert!`, and restore the call with an edit.

  The other `coverage_scope_` tests edit lines wholly inside bodies, a test's assertion, which
  now takes the target rule, or the `const` `LIMIT`, which takes the package rule. Their premises
  hold under the new rules, so expect them to pass unchanged. If one fails, quote the failure, set
  the assertion to what design Part 2 gives, name the table step in a comment, and record it in the
  batch report.

- [ ] **Step 7: run and commit.**
  `cargo nextest run --all-features -E 'test(/scope::/) | test(/coverage_scope_/) | test(/schemata::test::a_scoped/)'`.
  Expected: every test passes, `SKIPPED` 0. Quote the count. Then fmt and clippy, clean with the
  bridge allows.

```
git commit -m 'Select against the body, target and package rules, from a diff that starts at the map' -- src/scope src/schemata/mod.rs tests/main.rs
```

  Add `src/list.rs` to the paths if this task changed it.

---

## Task 27: delete what the reduction leaves dead (Batch O)

**Files:** delete `src/scope/resolve.rs`, `src/scope/callers.rs`, `src/scope/foreign.rs`,
`src/scope/displace.rs`, `src/scope/typename.rs`, `src/scope/paths.rs` and `src/scope/lines.rs`.
Modify `src/scope/{mod.rs,select.rs,tree.rs,literals.rs,test_util.rs}`, `src/schemata/mod.rs`,
`src/list.rs`.

- [ ] **Step 1: the dependents reader test, in `src/scope/mod.rs`'s `mod test`.** It replaces
  `a_path_dependency_or_patch_outside_the_workspace_is_an_outside_package`, whose `outside`,
  `depended_on` and `foreign_dirs` go in Step 2. Verbatim:

```rust
    #[test]
    fn every_member_that_depends_on_a_package_directly_or_not_is_its_dependent() {
        let tmp = tempfile::tempdir().unwrap();
        let root = Utf8Path::from_path(tmp.path()).unwrap();
        let write = |path: &str, text: &str| {
            let path = root.join(path);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, text).unwrap();
        };
        write(
            "Cargo.toml",
            "[workspace]\nmembers = [\"top\", \"mid\", \"leaf\", \"alone\"]\n",
        );
        for (name, dependency) in [
            ("top", Some("mid")),
            ("mid", Some("leaf")),
            ("leaf", None),
            ("alone", None),
        ] {
            let dependencies = dependency.map_or(String::new(), |dep| {
                format!("\n[dependencies]\n{dep} = {{ path = \"../{dep}\" }}\n")
            });
            write(
                &format!("{name}/Cargo.toml"),
                &format!(
                    "[package]\nname = \"{name}\"\nversion = \"0.0.0\"\nedition = \"2021\"\n{dependencies}"
                ),
            );
            write(&format!("{name}/src/lib.rs"), "");
        }
        let workspace = Workspace::open(root).unwrap();
        let packages = WorkspacePackages::read(workspace.metadata()).packages();
        let dirs = |names: &[&str]| {
            names
                .iter()
                .map(Utf8PathBuf::from)
                .collect::<BTreeSet<_>>()
        };
        assert_eq!(
            packages.dependents.get(Utf8Path::new("leaf")),
            Some(&dirs(&["mid", "top"]))
        );
        assert_eq!(
            packages.dependents.get(Utf8Path::new("mid")),
            Some(&dirs(&["top"]))
        );
        assert_eq!(packages.dependents.get(Utf8Path::new("alone")), None);
    }
```

  RED: it does not compile, E0061, because `WorkspacePackages::packages` takes the invoked package
  names at `557b6e2` (`src/scope/mod.rs:733`). Step 2 removes the argument. It then pins behaviour
  the tree has, so it passes at once: make `with_dependencies` stop after one hop by hand, watch
  the `leaf` assertion fail, and restore the code with an edit.

- [ ] **Step 2: delete the items.** Each is dead after Task 26, so `cargo clippy` names it once its
  bridge allow goes. Confirm each with `graft callers <symbol>` before it goes:

| Where | Delete |
|---|---|
| `scope/mod.rs` | `mod resolve`, `mod lines`, `mod callers`, `mod displace`, `mod foreign`, `mod paths`, `mod typename`; `ForeignNames`, `Because`, `Probed`, `PROBED`, `sysroot`; `Reason::ChangedSinceMap`, `Reason::Displaced`, `Reason::NewlyViable`; `ScopeRecord::method_callers` and `ScopeReport::method_callers`, with the `method_callers: None` lines of the two `ScopeRecord` literals in `src/schemata/mod.rs`'s tests; `Packages::depended_on` and `outside`; `WorkspacePackages::foreign_dirs` and `outside`, and `overriding_paths`; `WorkspacePackages::packages`'s argument and the `depended_on` it computed; the `FullInput` variants `CfgChanged`, `UnheldLine`, `RenamedFile`, `NewDropImpl`, `ItemMacro`, `GlobReexport`, `UnattributedDerive`, `UnknownGenerator`, `MacroDerivedType`, `LaggedSpan`, `TestNotInTree`, `UnnamedPackageFile`, `UnmappedPackage`, `CompileTimePackage` and `BuildScript` |
| `scope/tree.rs` | `Item`, `ItemKind`, `MacroItem`, `Emits`, `TypeDef`, `UseBinding`, `Refers`, `impl_of`, `is_free_function`, `is_module_level`, `item_at`, `item_by_path`, `items`, `functions_in`, `in_cfg`, `types`, `type_by_path`, `uses`, `files_under`, `file_module` if unused, and the indexer's `named`, `type_def`, `idents`, `paths`, `calls`, `field_paths`, `value`, `derive_names`, `use_bindings`, `type_segments`, `FieldDeserialize`, `deserializes`, `DESERIALIZERS`, `emits`, `Emitted`, `derived_items`, `bindable_name`, `is_meta_attribute`, `fragment`, `head_ident`, `use_renames`, `type_name`, and the path check at `tree.rs:649`. Keep what `place`, `build_map` and the reach walk read: `Tree::files`, `functions`, `function_at`, `crates`, `crate_of`, `roots_of`, `reaches`, `line`, `place`, `macro_names`, `includers` |
| `scope/literals.rs` | `Literal`, `literals` and `Literal::names`. Keep `is_build_input`, `string_literals` and `normalize`: `rules`, `schemata::reads` and `WorkspacePackages::read` use them |
| `scope/select.rs` | `Via`, `Reach`'s `Via` half, `Reached::viable`, `Selector::hunks`, `Selector::functions`, `Selector::changed_since_map`, `Selector::lines`, the lag arm of `check_test`, and `Selector::mapped`, `instrumented` and `in_crates` if nothing else reads them |
| `scope/test_util.rs` | `resolved`, `resolved_with`, `resolved_probed`, `NOT_PROBED`, `default_foreign` and `resolve_both`, with their imports. Keep `tree`, `try_tree`, `set`, `unified`, `edited`, `as_refs` and `diff_of` |

  The unit tests inside the deleted files go with them: every test of `resolve.rs`, and
  `lines.rs`'s `line_map_pairs_unchanged_lines_across_an_insertion_and_a_deletion`. The four tests
  of `tree.rs` stay: they assert the function index, which `build_map` reads. `similar` stays a
  dependency only if `graft grep "similar::"` names a use outside `test_util.rs`. If that is its
  only use, move it to `[dev-dependencies]` at the same version.

  Then remove every bridge allow. `git grep -n "coverage-scope bridge"` must print nothing.

- [ ] **Step 3: gates.** `cargo fmt --all --check`, `cargo clippy --all-targets --all-features --
  -D warnings`, `cargo +1.88 check --all-targets`, then the whole
  `cargo nextest run --all-features --test-threads 2`. Expected: clean. The suite count is Task 24
  Step 1's baseline, less the tests Tasks 26 and 27 deleted, plus the tests Tasks 24 to 27 added.
  Quote all three numbers, and `SKIPPED` 0.

  Then the diff's mutants, with CI's flags and the unit tests only:
  `cargo mutants -vV --in-diff <(git diff abf4e31) --timeout=500 --build-timeout=500
  --exclude=windows.rs --exclude=console.rs -- --bin cargo-mutants`. A missed mutant is a question
  about the program first (jast-platform `AGENTS.md`, Mutation testing). A miss in `place`,
  `resolve`, `verdict_holds`, the base check or the package and target rules' reach is in a
  contract we own: answer it with a test through `place`, `resolve` or `select`. Record each
  answer in `impl.md`.

- [ ] **Step 4: commit.** `git commit -- <path>` records the deletion of a tracked path, so list
  the deleted files:

```
git commit -m 'Delete the rules the body, target and package rules replace' -- src/scope src/schemata/mod.rs src/list.rs Cargo.toml Cargo.lock
```

  Drop `Cargo.toml` and `Cargo.lock` from the paths if `similar` did not move. Check
  `git status --short` after: only ` M .gitignore` and `?? .ignore` stay.

---

## The rule without a body (Tasks 28 to 39)

Kane's decisions of 2026-12-07 delete the body rule, fold the soundness and correctness reviews of
`04ee752`, and keep comment-only lines as no change (design, Approach, Decision, 2026-12-07: no
body rule, and Decision, 2026-12-07: comment-only lines). Tasks 28 to 34 build them. Tasks 35 to 39
are the old Tasks 28 to 32, with their references brought up to date.

| Task | Ends with |
|---|---|
| 28 | the body rule deleted, with every item only it read. F1's regression test. Open question 19's test renamed, with its property. One code commit |
| 29 | the map's function records, `complete`, `test_jobs` and `concurrent_baseline_passed` dropped, with the tree's function index. One code commit |
| 30 | the base check in both directions (F2). One code commit |
| 31 | dependents and compile-time packages from the resolved dependency graph (F3). One code commit |
| 32 | an unchanged line whose place differs between the trees, read as changed (F5). One code commit |
| 33 | every base lookup at the base path, and the pure rename (the rename finding, Open question 17). One code commit |
| 34 | the `of_target` row, and one `normalize`. One code commit |
| 35 | the toolchain and build-input checks, map version 2 (the old Task 28) |
| 36 | `NEWS.md` and the book (the old Task 29) |
| 37 | the measurement on rbp, in design Measured 27 (the old Task 30) |
| 38 | the whole gate, and `impl.md` (the old Task 31) |
| 39 | the pull request (the old Task 32) |

**Rules for Tasks 28 to 34, beside the execution rules above.**

- **One dispatch per task, on the tree the task before it left.** Each task starts by quoting
  `git log --oneline -1` and `git status --short`, which shows only the graft files.
- **No bridge allows.** Each task deletes what it leaves dead in the same commit. `cargo clippy
  -D warnings` names a dead item, so the compiler is the list. Delete what it names and nothing
  it does not name, unless this plan names it.
- **Every RED line below is predicted from reading the code at `04ee752`.** No build ran for this
  plan. Watch each one, quote it in `impl.md`, and say so when it differs. A test that passes at
  once fits a Verify RED exception or is wrong: break the code it guards by hand, watch it fail,
  and restore the code with an edit, never with `git checkout --`.
- **Quote each filter's count before and after.** A task says how its count moves. A filter that
  matches nothing passes.
- **Each task ends with two commits.** The code commit, then `impl.md`: the commit, each test's
  RED and GREEN, the departures, a targeted mutation run over the functions the task wrote or
  changed with each miss answered (Task 27's `impl.md` section is the shape), and the gates. The
  gates are `cargo fmt --all --check`, `cargo clippy --all-targets --all-features -- -D warnings`
  after touching a source file, `cargo +1.88 check --all-targets` with and without
  `--all-features`, and `cargo nextest run --all-features --test-threads 2 --no-fail-fast` with
  `SKIPPED` 0. Commit `impl.md` with
  `git commit -m 'Record Task <n>: <what>' -- docs/work/coverage-scope/impl.md`.

---

## Task 28: delete the body rule

**Why.** Design, Approach, Decision, 2026-12-07: no body rule. A mutant can send a test into the
edited function, and the map recorded only the run without it (Measured 28, F1).

**Files:** modify `src/scope/tree.rs`, `src/scope/rules.rs`, `src/scope/select.rs`,
`src/scope/mod.rs`, `src/scope/test_util.rs`, `src/schemata/mod.rs`, `tests/main.rs`.

**Count.** Before Step 1, quote
`cargo nextest list --all-features -E 'test(/scope::/) | test(/coverage_scope_/) | test(/schemata::test::a_scoped/)'`.
This task deletes 8 of those tests and adds 1, so the count after is 7 fewer. Deleted: in
`rules.rs`, `an_inserted_line_marks_its_own_function_of_two_with_one_path` and
`the_map_s_concurrency_verdict_holds_only_for_edits_inside_production_function_bodies`. In
`select.rs`, `a_changed_function_selects_the_mutants_whose_plans_hold_a_test_that_executed_it`,
`a_mark_no_test_executed_runs_full_only_in_an_incomplete_selection_and_selects_an_all_plan`,
`a_body_edit_of_a_function_the_map_holds_no_record_of_selects_its_package` and
`a_none_plan_mutant_in_a_function_whose_body_changed_is_selected`. In `schemata/mod.rs`,
`a_scoped_run_takes_the_map_s_concurrent_verdict_only_when_the_verdict_holds`. In
`tests/main.rs`, `coverage_scope_run_takes_the_concurrent_baseline_verdict_from_the_map_in_coverage_scope_tree`.
Each asserts a body mark, a `test`, `unplanned` or `unreached` reason, `unobserved_change`, or the
verdict's reuse. Added: F1's test.

- [ ] **Step 1: F1's regression test, in `src/scope/select.rs`'s `mod test`**, in place of
  `a_changed_function_selects_the_mutants_whose_plans_hold_a_test_that_executed_it`. Verbatim:

```rust
    /// The soundness review of `04ee752`, F1. With `h`'s mutant applied, `t0` calls `g(0)`,
    /// which no test ran at the map. The edit makes `g(0)` return 7, so `t0` passes and the
    /// mutant is missed at the head. Coverage at the map gives `g` only `t1`, so a rule that
    /// marks the tests that executed an edited function misses `h`'s mutant. Every change in
    /// production code takes the package rule.
    #[test]
    fn a_body_edit_selects_a_mutant_whose_tests_never_executed_the_edited_function() {
        let base = indoc! {"
            pub fn g(x: u32) -> u32 {
                x + 1
            }
            pub fn h(n: u32) -> u32 {
                if n == 0 { 7 } else { g(n) }
            }
            #[cfg(test)]
            mod tests {
                use super::*;
                #[test]
                fn t0() { assert_eq!(h(0), 7); }
                #[test]
                fn t1() { assert_eq!(g(5), 6); }
            }
        "};
        let h_mutant = "replace == with != in h";
        let g_mutant = "replace + with - in g";
        let map = map_of(
            base,
            &[
                ("g", 1, 3, &[1]),
                ("h", 4, 6, &[0]),
                ("tests::t0", 11, 11, &[0]),
                ("tests::t1", 13, 13, &[1]),
            ],
            &[(5, 10, h_mutant, &[0]), (2, 7, g_mutant, &[1])],
        );
        let head = edited(
            base,
            "    x + 1\n",
            "    if x == 0 {\n        return 7;\n    }\n    x + 1\n",
        );
        let selection = selected(
            &map,
            &[("src/lib.rs", base)],
            &[("src/lib.rs", &head)],
            &Packages::default(),
            &[(8, 10, h_mutant), (5, 7, g_mutant)],
        );
        let package = Some("package . production".to_owned());
        assert_eq!(selection.rendered(), [package.clone(), package]);
    }
```

  Run `cargo nextest run --all-features -E 'test(/a_body_edit_selects_a_mutant_whose_tests_never/)'`:
  1 test. Predicted RED: `left: [None, Some("test p::tests::t1 src/lib.rs: g")]`.

- [ ] **Step 2: the resolution test, in `src/scope/rules.rs`'s `mod test`.** Replace
  `a_changed_line_marks_its_function_its_package_or_its_test_targets` with this test. Verbatim:

```rust
    /// Each changed line marks its package, or the test targets that compile it, or
    /// nothing when it holds no token. A doc comment holds a token.
    #[test]
    fn a_changed_line_marks_its_package_or_its_test_targets() {
        let lib = indoc! {"
            //! Rows.
            macro_rules! twice {
                ($e:expr) => {
                    $e * 2
                };
            }
            pub fn f(n: u32) -> u32 {
                let m = n + 1;
                twice!(m)
            }
            pub const fn k(n: u32) -> u32 {
                n + 3
            }
            // a note
            /// Two.
            pub fn h() -> u32 {
                2
            }
            #[cfg(test)]
            mod tests {
                #[test]
                fn t() {
                    assert_eq!(super::h(), 2);
                }
            }
        "};
        let build = "fn main() {\n    let _ = 1;\n}\n";
        let common = "pub fn setup() -> u32 {\n    7\n}\n";
        let a = "mod common;\n#[test]\nfn a() {\n    assert_eq!(common::setup(), 7);\n}\n";
        let b = "mod common;\n#[test]\nfn b() {\n    assert_eq!(common::setup(), 7);\n}\n";
        let base = [
            ("src/lib.rs", lib),
            ("build.rs", build),
            ("tests/a.rs", a),
            ("tests/b.rs", b),
            ("tests/common/mod.rs", common),
        ];
        let production: &[&str] = &["package . production"];
        let rows: [(&str, &str, &str, &[&str]); 14] = [
            // Any production line that holds a token, in a body or not.
            ("src/lib.rs", "let m = n + 1;", "let m = n + 2;", production),
            // A deleted line is read at the base, and an inserted one at the head.
            ("src/lib.rs", "    let m = n + 1;\n", "", production),
            (
                "src/lib.rs",
                "    let m = n + 1;\n",
                "    let m = n + 1;\n    let _ = m;\n",
                production,
            ),
            ("src/lib.rs", "twice!(m)", "twice!(m + 0)", production),
            ("src/lib.rs", "$e * 2", "$e * 3", production),
            ("src/lib.rs", "n + 3", "n + 4", production),
            ("build.rs", "= 1", "= 2", production),
            (
                "src/lib.rs",
                "pub fn h() -> u32 {",
                "pub fn h() -> u64 {",
                production,
            ),
            // A doc comment is an attribute, which a doctest or a macro can read.
            ("src/lib.rs", "/// Two.", "/// Two, always.", production),
            ("src/lib.rs", "//! Rows.", "//! The rows.", production),
            // A comment holds no token, edited or reflowed.
            ("src/lib.rs", "// a note", "// another note", &[]),
            ("src/lib.rs", "// a note", "// a\n// note", &[]),
            // Test-only code marks each test target that compiles it.
            (
                "src/lib.rs",
                "super::h(), 2",
                "super::h(), 3",
                &["target . src/lib.rs test_only"],
            ),
            (
                "tests/common/mod.rs",
                "    7\n",
                "    8\n",
                &[
                    "target . tests/a.rs test_only",
                    "target . tests/b.rs test_only",
                ],
            ),
        ];
        for (file, from, to, expected) in rows {
            let head = base.map(|(path, text)| {
                let text = if path == file {
                    edited(text, from, to)
                } else {
                    text.to_owned()
                };
                (path, text)
            });
            assert_eq!(
                marked(&base, &as_refs(&head), &Packages::default()),
                expected
                    .iter()
                    .map(|m| (*m).to_owned())
                    .collect::<BTreeSet<_>>(),
                "{file}: {from}"
            );
        }
        // A renamed file runs the packages of both its paths. Without that, a rename that
        // only inserts lines would lose the old test target's kills.
        let renamed = indoc! {"
            diff --git a/tests/old.rs b/tests/new.rs
            similarity index 80%
            rename from tests/old.rs
            rename to tests/new.rs
            --- a/tests/old.rs
            +++ b/tests/new.rs
            @@ -3,0 +4 @@ fn o() {
            +    assert!(!false);
        "};
        let old = "#[test]\nfn o() {\n    assert!(true);\n}\n";
        let new = "#[test]\nfn o() {\n    assert!(true);\n    assert!(!false);\n}\n";
        let resolution = resolve(
            &tree(&[("src/lib.rs", lib), ("tests/old.rs", old)]),
            &tree(&[("src/lib.rs", lib), ("tests/new.rs", new)]),
            &Changes::parse(renamed).unwrap(),
            &Packages::default(),
        );
        assert_eq!(resolution.marked(), set(["package . renamed_file"]));
    }
```

  In the same module, `a_rust_file_that_another_crate_includes_marks_that_crate_s_package`'s
  expected set becomes `set(["package . production", "package checker included_file"])`. Delete
  `an_inserted_line_marks_its_own_function_of_two_with_one_path` and
  `the_map_s_concurrency_verdict_holds_only_for_edits_inside_production_function_bodies`.

  Predicted RED, `cargo nextest run --all-features -E 'test(/scope::rules::/)'`, 2 tests: the
  first row, `left: {"body src/lib.rs: f"}`. The include test: `left` holds
  `"body src/generated.rs: g"`.

- [ ] **Step 3: the place tests, in `src/scope/tree.rs`'s `mod test`.**

  In `each_line_sits_in_one_place`, keep `lib`, `it` and `tree` as they are. Replace the doc
  comment, the `place` closure and `rows`. Verbatim:

```rust
    /// Each line sits in one place: no token, test-only code, or production code (design,
    /// Part 2).
```

```rust
        let place = |file: &str, line: usize| match tree.place(Utf8Path::new(file), line) {
            Some(Place::NoToken) => "no token",
            Some(Place::TestOnly) => "test-only",
            Some(Place::Production) => "production",
            None => "unreached",
        };
        let rows = [
            // A doc comment is an attribute of its item.
            ("src/lib.rs", 6, "production"),
            ("src/lib.rs", 8, "no token"),
            ("src/lib.rs", 9, "production"),
            // A tree macro's invocation, and an item declared in a body.
            ("src/lib.rs", 11, "production"),
            ("src/lib.rs", 14, "production"),
            // A `cfg(test)` field or statement is not an item, so it is production.
            ("src/lib.rs", 18, "production"),
            ("src/lib.rs", 19, "production"),
            // `cfg(any(test, …))` can compile into another package's build.
            ("src/lib.rs", 30, "production"),
            ("src/lib.rs", 33, "test-only"),
            ("src/lib.rs", 35, "test-only"),
            ("src/lib.rs", 37, "test-only"),
            ("src/lib.rs", 40, "test-only"),
            ("src/lib.rs", 41, "test-only"),
            // A library root reaches this file, so it is production.
            ("src/shared.rs", 2, "production"),
            // Only a test root reaches these.
            ("tests/it.rs", 3, "test-only"),
            ("tests/it.rs", 6, "test-only"),
            ("tests/common/mod.rs", 2, "test-only"),
            ("tests/fixtures/x.rs", 2, "unreached"),
        ];
```

  In `an_item_of_any_kind_under_cfg_test_is_test_only`, the call becomes
  `tree.place(Utf8Path::new("src/lib.rs"), line)`.

  Rename `a_file_takes_test_code_support_and_roots_from_every_way_a_root_reaches_it` to
  `a_file_takes_test_code_and_roots_from_every_way_a_root_reaches_it`. Keep `lib` and `tree`.
  Replace its doc comment, everything from the `place` closure to the end of the `support`
  assertion, and the `names` closure. Verbatim:

```rust
    /// A file is test-only, and of each crate root, by every way a root reaches it: through
    /// a `mod` or an `include!`, under each `cfg` on the way. A crate that includes a file
    /// as data is that file's includer.
```

```rust
        let place = |file: &str, line: usize| match tree.place(Utf8Path::new(file), line) {
            Some(Place::TestOnly) => "test-only".to_owned(),
            Some(Place::Production) => "production".to_owned(),
            other => format!("{other:?}"),
        };
        let places = [
            ("src/helpers.rs", 2, "test-only"),
            ("src/helpers/sub.rs", 2, "test-only"),
            ("src/t/inner.rs", 2, "test-only"),
            ("src/gen_test.rs", 2, "test-only"),
            ("src/gen.rs", 2, "production"),
            // `cfg(any(test, …))` is production code.
            ("src/testing.rs", 2, "production"),
            ("src/testing/deeper.rs", 2, "production"),
            ("src/lib.rs", 19, "production"),
        ];
        for (file, line, expected) in places {
            assert_eq!(place(file, line), expected, "{file}:{line}");
        }
        let names = |roots: Vec<&CrateRoot>| {
            roots
                .iter()
                .map(|r| r.root.to_string())
                .collect_vec()
        };
```

  The assertions after `names` compare root paths now: `roots_of("src/shared/nested.rs")` is
  `["src/lib.rs", "tests/it.rs"]`, `roots_of("src/lib.rs")` is `["src/lib.rs"]`,
  `roots_of("tests/it.rs")` is `["tests/it.rs"]`, and each `includers(file)` in the loop is
  `["src/lib.rs"]`. The last assertion stays.

  Predicted RED: the module does not compile: no variant `Place::Production`, and `place` takes
  three arguments.

- [ ] **Step 4: the selection tests, in `src/scope/select.rs`'s `mod test`.** Delete
  `a_mark_no_test_executed_runs_full_only_in_an_incomplete_selection_and_selects_an_all_plan`,
  `a_body_edit_of_a_function_the_map_holds_no_record_of_selects_its_package` and
  `a_none_plan_mutant_in_a_function_whose_body_changed_is_selected`. In every other test,
  `"package . outside_body"` becomes `"package . production"`, and `"package util outside_body"`
  becomes `"package util production"`. In
  `the_diff_starts_at_the_map_s_tree_and_any_other_base_runs_every_mutant`, the first expected
  reason becomes `Some("package . production".to_owned())`, and its doc comment's third sentence
  becomes: "Read from the map's tree, `g`'s edit is a production change, which selects `g`'s
  mutant." Replace two tests. Verbatim:

```rust
    #[test]
    fn a_mutant_the_map_does_not_hold_runs_every_mutant() {
        // A test-only change reads each candidate's plan, so each is looked up in the map.
        let head = AT_MAP.replace("assert_eq!(c(b(2)), 1);", "assert_eq!(c(b(3)), 3);");
        let selection = selected(
            &at_map_mutants(),
            &[("src/lib.rs", AT_MAP)],
            &[("src/lib.rs", &head)],
            &Packages::default(),
            &[A, B, (C.0, C.1, "replace - with / in c")],
        );
        assert_eq!(selection.full(), Some("mutant_not_in_map"));
    }
```

```rust
    #[test]
    fn mutants_with_equal_descriptions_bind_to_their_own_plans_by_position() {
        let leads = indoc! {"
            pub fn lead(n: u32) -> u32 {
                let m = n - 1;
                m - 1
            }
            #[cfg(test)]
            mod tests {
                use super::*;
                #[test]
                fn t0() { assert_eq!(lead(3), 1); }
            }
        "};
        let it = "#[test]\nfn it() {\n    assert_eq!(p::lead(2), 0);\n}\n";
        let description = "replace - with + in lead";
        let mut map = map_of(
            leads,
            &[("lead", 1, 4, &[0]), ("tests::t0", 9, 9, &[0])],
            &[(2, 15, description, &[0]), (3, 7, description, &[0])],
        );
        // The second mutant's only test is `tests/it.rs`'s.
        map.selections.push(MapSelection {
            key: vec![
                "cargo".to_owned(),
                "test".to_owned(),
                "--test=it".to_owned(),
            ],
            complete: true,
            tests: vec![MapTest {
                package_dir: Some(String::new()),
                target: "it".to_owned(),
                source: Some("tests/it.rs".to_owned()),
                name: Some("it".to_owned()),
                seconds: 0.1,
                result: Isolated::Passed,
            }],
            functions: Vec::new(),
        });
        map.mutants[1].selection = Some(1);
        map.files.insert(
            "tests/it.rs".to_owned(),
            MappedFile {
                lines: line_hashes(it),
            },
        );
        // A comment above both shifts them down a line, and marks nothing. The change to
        // `tests/it.rs` marks its own target only.
        let head = format!("// a note\n{leads}");
        let selection = selected(
            &map,
            &[("src/lib.rs", leads), ("tests/it.rs", it)],
            &[
                ("src/lib.rs", &head),
                ("tests/it.rs", &edited(it, "lead(2), 0", "lead(3), 1")),
            ],
            &Packages::default(),
            &[(3, 15, description), (4, 7, description)],
        );
        assert_eq!(
            selection.rendered(),
            [None, Some("target . tests/it.rs test_only".to_owned())]
        );
    }
```

  Both pass at once against `04ee752`: a test-only change already reads plans there. After Step 6
  they must still pass. Watch each fail once by hand: for the first, make `reason` read
  `self.position(candidate, changes).ok()` and return `Ok(None)` on `None`; for the second, make
  `position` match on the description alone. Restore each with an edit.

- [ ] **Step 5: the integration tests, in `tests/main.rs`.**

  Replace `coverage_scope_list_selects_across_files_and_packages_in_coverage_scope_tree`.
  Verbatim:

```rust
#[test]
fn coverage_scope_list_runs_a_changed_package_its_dependents_and_what_their_tests_executed_in_coverage_scope_tree()
 {
    if !llvm_tools_available(
        "coverage_scope_list_runs_a_changed_package_its_dependents_and_what_their_tests_executed_in_coverage_scope_tree",
    ) {
        return;
    }
    let tmp = copy_of_testdata("coverage_scope");
    let map = coverage_scope_base_map(tmp.path(), &[]);
    // List the selection of one edit to `file`, then put the file back, so that the next
    // diff starts at the map's tree too.
    let listed = |file: &str, from: &str, to: &str| {
        let diff = coverage_scope_diff(
            tmp.path(),
            &[coverage_scope_edit(tmp.path(), file, &[(from, to)])],
        );
        let output = coverage_scope_run(tmp.path(), &diff, &map)
            .args(["--list", "--json"])
            .output()
            .unwrap();
        coverage_scope_edit(tmp.path(), file, &[(to, from)]);
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        let listed: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
        listed.as_array().unwrap().clone()
    };
    let reasons = |listed: &[serde_json::Value], file: &str| {
        listed
            .iter()
            .filter(|m| m["file"] == file)
            .map(|m| m["selection_reason"].clone())
            .collect_vec()
    };
    // An edit inside `util`'s `rate` runs `util` and `app`, which depends on it, though no
    // test that executed `rate` executed `kind`.
    let in_util = listed("util/src/lib.rs", "n * 2", "2 * n");
    let kinds = reasons(&in_util, "app/src/kinds.rs");
    assert_ne!(kinds, [] as [serde_json::Value; 0], "{in_util:#?}");
    for reason in kinds {
        assert_eq!(reason["kind"], "package", "{reason:#}");
        assert_eq!(reason["package"], "util", "{reason:#}");
        assert_eq!(reason["cause"]["kind"], "production", "{reason:#}");
    }
    // An edit in `app` runs `app`, and `util`'s `rate`, which `app`'s test of `total`
    // executed, though `util` depends on nothing.
    let in_app = listed("app/src/pack.rs", "kind(n) + 10", "10 + kind(n)");
    let rate = reasons(&in_app, "util/src/lib.rs");
    assert_ne!(rate, [] as [serde_json::Value; 0], "{in_app:#?}");
    for reason in rate {
        assert_eq!(reason["kind"], "package", "{reason:#}");
        assert_eq!(reason["package"], "app", "{reason:#}");
    }
}
```

  Predicted RED at `04ee752`: `assert_ne!(kinds, [])`, because the body rule marked `rate`'s
  tests only.

  In `coverage_scope_list_runs_a_proc_macro_s_package_and_its_dependents_in_schemata_compile_time_dependency_tree`,
  the comment before the diff becomes "`macros` is a proc-macro package. A change to its code runs
  its package and every package that depends on it.", and the expected cause kind becomes
  `"production"`.

  In `coverage_scope_run_records_why_a_mutant_run_the_classic_way_was_selected_in_coverage_scope_tree`,
  the comment's second sentence becomes "The diff changes `app`'s production code, so they run by
  the package rule.", and the loop's assertions become, verbatim:

```rust
        assert_eq!(reason["kind"], "package", "{mutant:#}");
        assert_eq!(reason["package"], "app", "{mutant:#}");
        assert_eq!(reason["cause"]["file"], "app/src/lib.rs", "{mutant:#}");
```

  Delete `coverage_scope_run_takes_the_concurrent_baseline_verdict_from_the_map_in_coverage_scope_tree`.

  In `coverage_scope_run_proves_each_killer_s_command_once_in_coverage_scope_tree`, delete the
  `baseline_tests` assertion, and replace the comment before the diff with, verbatim:

```rust
    // `add`'s mutants are on the changed line, so the map gives them no plan. Their killer,
    // `add_small_numbers`, is in no other selected mutant's plan, so the narrowed baseline
    // does not run it, and every kill rests on a command proven once.
```

  In `coverage_scope_run_retests_missed_mutants_classically_when_an_env_cleared_executable_appears_in_schemata_env_cleared_tree`,
  replace the comment and the loop over `functions` with, verbatim:

```rust
    // A map that doesn't know the executable, so it first appears among the mutants. No
    // mutant's plan names a test either, as when coverage could not link the killer, so
    // the narrowed baseline runs no test and the sandbox check is skipped.
    base["env_cleared_executables"] = json!([]);
    for mutant in base["mutants"].as_array_mut().unwrap() {
        mutant["plan"] = json!({"tests": []});
    }
```

  Predicted: without that change it fails at its last assertion, because the package rule selects
  `double`'s mutants and the narrowed baseline runs the CLI test.

  Replace `coverage_scope_run_collects_coverage_only_for_changed_new_and_marked_tests_in_coverage_scope_tree`
  (design Open question 19). Verbatim:

```rust
#[test]
fn coverage_scope_run_collects_coverage_for_the_tests_the_map_does_not_list_in_coverage_scope_tree()
 {
    if !llvm_tools_available(
        "coverage_scope_run_collects_coverage_for_the_tests_the_map_does_not_list_in_coverage_scope_tree",
    ) {
        return;
    }
    let tmp = copy_of_testdata("coverage_scope");
    let map = coverage_scope_base_map(tmp.path(), &[]);
    // A new function, which only a new test covers.
    let diff = coverage_scope_diff(
        tmp.path(),
        &[coverage_scope_edit(
            tmp.path(),
            "app/src/lib.rs",
            // No line endings in the search strings: Windows CI checks testdata out with CRLF.
            &[
                (
                    "/// Calls into another package.",
                    "/// Subtracts `b` from `a`.\npub fn sub(a: u32, b: u32) -> u32 {\n    a - b\n}\n\n/// Calls into another package.",
                ),
                (
                    "use super::*;",
                    "use super::*;\n\n    #[test]\n    fn sub_small_numbers() {\n        assert_eq!(sub(5, 3), 2);\n    }",
                ),
            ],
        )],
    );
    coverage_scope_run(tmp.path(), &diff, &map).assert().code(0);
    let report = coverage_scope_report(tmp.path());
    // The new test is the only one the map does not list.
    assert_eq!(
        report["test_selection"]["collection"]["tests"], 1,
        "{report:#}"
    );
    let sub_mutants = report["mutant_tests"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|t| t["name"].as_str().unwrap().contains("sub"))
        .collect_vec();
    assert_ne!(sub_mutants, [] as [&serde_json::Value; 0], "{report:#}");
    for test in sub_mutants {
        // The map holds no plan for them, so the new test's coverage is their whole plan,
        // and it catches each.
        assert_eq!(test["selection"]["selected_tests"], 1, "{test:#}");
        assert_eq!(test["summary"], "CaughtMutant", "{test:#}");
    }
}
```

  It may pass at once after Step 6. Watch it fail by making `wanted_test` return `false` for a
  test the map does not list, by a hand edit: the `selected_tests` assertion, or the collection
  count, fails. Restore with an edit.

- [ ] **Step 6: delete the body rule.** Let the compiler name what each deletion leaves dead.

  `src/scope/tree.rs`. `Place` loses its lifetime and three variants. Verbatim:

```rust
/// Where a line of a file sits, as the scope rules read it (design, Part 2).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Place {
    /// The line holds no token: it is blank, or holds only a comment that is not a doc
    /// comment.
    NoToken,
    /// Test-only code. Only the test targets whose crate roots reach the file compile it.
    TestOnly,
    /// Production code: any other line that holds a token, a doc comment included.
    Production,
}
```

  INTENT: `Tree::place(&self, file, line) -> Option<Place>` keeps its first three checks and
  returns `Production` for the rest: no body lookup and no `macros` argument. Delete
  `Tree::macro_names` and the field, the indexer's `macro_names` and the insert in
  `visit_item_macro` (keep the walk), `Opaque`, `FnItem`'s `body`, `const_fn`, `support` and
  `opaque`, `Tree::functions_in`, and every item only they read: `is_cfg_support`, the indexer's
  `support_depth` and `in_support`, `Reach::support`, `Reached::support`, and the loop in
  `Tree::parse` that sets `support`. Keep `FnItem` itself, `Tree::function_at` and
  `Tree::functions`: `build_map` reads them until Task 29.

  `src/scope/mod.rs`. `Cause` loses `OutsideBody`, `ItemInBody`, `CompileTime` and
  `UnknownFunction`, and gains, first, verbatim:

```rust
    /// A line of production code that holds a token, a doc comment included. Cargo
    /// compiles it into its package and the packages that depend on it.
    Production { file: String, line: usize },
```

  Delete `Cause::kind`. `Reason` loses `Test`, `Unplanned` and `Unreached`, with their arms.
  `FullInput` loses `UnobservedChange`, with its arm. `Packages` loses `compile_time`, so
  `WorkspacePackages` loses `compile_time`, its `compile_time_packages` call and the import.
  `ScopeRecord` loses `marked_tests` and `verdict_holds`. `FrontHalf` loses
  `concurrent_baseline`, and `Source` goes. `scope_mutants`'s doc comment says "each changed
  line resolves to the target or the package rule".

  `src/scope/rules.rs`. The module doc and `resolve`'s doc, verbatim:

```rust
//! What each changed line of a diff marks.
//!
//! A line of test-only code marks each test target that compiles it. Any other line of a
//! Rust file that holds a token marks its package. A line that holds no token marks
//! nothing. A build input, or a file no crate root reaches, is an input no rule resolves
//! (design, Part 2).
```

```rust
/// Resolve every changed line to marks.
///
/// Each line is read in the tree of its side: a deleted base line at the base, and an
/// inserted head line at the head. A build input, a file no crate root reaches, or a
/// `.rs` patch with no hunks is an input no rule resolves, and the first one stops the
/// resolution. A line that holds no token marks nothing. A line of test-only code marks
/// each test target that compiles it. Any other line marks its package (design, Part 2).
```

  INTENT: `Mark::Body`, `Rules::macros`, `Rules::body`, `Rules::base_function`, `Marks::bodies`,
  `Marks::body` and `verdict_holds` go. `Rules::line` maps `Place::Production` to the package
  marks with `Cause::Production`. `Resolution::Marked`'s doc says "one per package and one per
  test target". The test-only `Resolution::marked` loses `pub(crate)` and renders `Unresolved` as
  the one string `full <kind>`, so an expected empty set fails on it. Its doc, verbatim:

```rust
    /// Each mark, rendered, or the one string `full <kind>` when an input is unresolved,
    /// so that an expected empty set fails on it.
```

  `src/scope/test_util.rs` gains the helper both renderers read the cause's kind through.
  Verbatim doc and signature:

```rust
/// The `kind` tag `value` serializes with, as the test renderers compare it.
pub(crate) fn kind_of(value: &impl serde::Serialize) -> String
```

  INTENT: `serde_json::to_value`, then the `kind` field as a string. Each `expect` says what it
  expects. `Mark::rendered` and `Reason::rendered` call it where they called `Cause::kind`.

  `src/scope/select.rs`. `select` loses `pub(crate)`: only its own tests call it. Its doc,
  verbatim:

```rust
/// Select the candidates the change can affect.
///
/// The diff must start at the map's tree: a base file the map does not name, or a base
/// line whose hash differs from the map's, runs every mutant (`base_differs`).
///
/// A candidate on a changed head line is `in_diff`. A candidate in a package that a
/// production change marked, or in a package that depends on one, is `package`. So is one
/// whose plan holds a test of those packages, or whose `all` plan is in a selection that
/// holds one. A candidate whose plan holds a test of a marked test target, or whose `all`
/// plan is in a selection that holds one, or a `none`-plan candidate of a marked unit-test
/// target's crate, is `target`. A candidate whose position and description match no
/// mutant of the map runs every mutant: an ordinal or a name alone would bind an equal
/// mutant's plan.
```

  INTENT: `Reached` keeps `packages` and `targets`. `tests`, `selections`, `bodies`,
  `map_functions`, `DOCTESTS`, `Located::marked_tests` and the `incomplete` scan go.
  `select_located`'s doc says "with each candidate's mutant in the map". `reason` returns
  `Ok(None)` after the target check: no plan gives a reason of its own now. `reach` cannot fail
  now, so it returns `Reached`.

  `src/schemata/mod.rs`. `map_verdict` goes, and the concurrent baseline's branch that took the
  map's verdict: a scoped run measures concurrency as an unscoped run does. The two lines that
  set `front_half.concurrent_baseline` go. `wanted_test` loses `marked_tests`. Its doc,
  verbatim:

```rust
/// True if coverage is collected for `test` of the selection run by `key`, in a scoped
/// run: a test the map does not list. The map answers for the rest. A mutant with no plan
/// in the map, such as one in a new function, takes its plan from these tests alone.
```

  The `ScopeRecord` literals in `mod test` lose the two fields. In `src/scope/mod.rs`'s
  `the_report_counts_selected_mutants_by_the_kind_each_reason_serializes_as`, the cause becomes
  `Cause::Production { file: "src/lib.rs".to_owned(), line: 1 }`.

- [ ] **Step 7: run and commit.** Each test above passes. The filter's count is 7 fewer than
  before Step 1. Then the gates. Expected: `git grep -n -e 'verdict_holds' -e 'marked_tests' -e
  'UnobservedChange' -e 'OutsideBody' -e 'macro_names' -- src` prints nothing.

```
git commit -m 'Delete the body rule: every production change takes the package rule' -- src/scope/tree.rs src/scope/rules.rs src/scope/select.rs src/scope/mod.rs src/scope/test_util.rs src/schemata/mod.rs tests/main.rs
```

---

## Task 29: drop the map's function records and the tree's function index

**Why.** After Task 28 no rule reads `selections[].functions`, `selections[].complete`,
`test_jobs` or `concurrent_baseline_passed`. Each is still written, so the compiler cannot name
them. The tree's function index fed only `build_map`'s function records. Design, Approach,
Decision, 2026-12-07, What it deletes. `MAP_VERSION` stays 1 here: Task 35 bumps it to 2 for both
changes, because no map of version 1 was released.

**Files:** modify `src/coverage_map.rs`, `src/schemata/coverage/map.rs`,
`src/schemata/coverage/mod.rs`, `src/schemata/mod.rs`, `src/scope/tree.rs`,
`src/scope/select.rs`, `src/scope/mod.rs`, `src/scope/test_util.rs`, `tests/main.rs`.

**No new test.** A deletion of data no rule reads keeps every selection. The map's output changes
by design, and Task 35's version bump records it. `impl.md` gives each deletion its one-line
reason.

**Count.** `tree.rs` loses `every_function_is_indexed_with_its_attributes_in_every_module`,
`syntactic_paths_name_trait_methods_by_their_type_and_trait` and
`a_file_a_map_names_keeps_the_module_a_crate_root_gives_it`. `tests/main.rs` loses
`coverage_scope_map_links_a_killer_that_ran_where_coverage_could_not_see_to_its_function_in_schemata_env_cleared_tree`.
A unit test in `src/schemata/coverage/map.rs` whose only assertions read a deleted field goes
too: name each in `impl.md`. Quote the whole suite's count before and after.

- [ ] **Step 1: the tests.** In `src/scope/select.rs`'s `mod test`, `map_of` loses its
  `functions` argument. Verbatim:

```rust
    /// A map of `src/lib.rs` as `text`, with one selection of tests `t0` and `t1` of the
    /// library `p`, and `mutants` as (line, column, description, plan tests).
    #[expect(
        clippy::similar_names,
        reason = "the plan's verbatim helper names a file's `text` and a map `test`"
    )]
    fn map_of(text: &str, mutants: &[(usize, usize, &str, &[u32])]) -> CoverageMap {
        let test = |name: &str| MapTest {
            package_dir: None,
            target: "p".to_owned(),
            source: Some("src/lib.rs".to_owned()),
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
```

  Every call drops its functions table. `AT_MAP_FUNCTIONS` and each local table go. Every
  `MapSelection` literal loses `complete` and `functions`. In
  `a_map_that_names_no_file_selects_every_candidate`, the loop that sets each function's `path` to
  `None` goes, and the comment says "A tree that `syn` can't parse writes a map with no files."

  In `src/scope/tree.rs`'s `mod test`, delete the three tests above. In
  `only_files_a_crate_root_reaches_are_indexed_and_an_unreachable_one_may_fail_to_parse`, the
  function list becomes the indexed files. Verbatim, in place of `functions` and its assertion:

```rust
        let files = tree.files().map(|(path, _)| path.as_str()).collect_vec();
        assert_eq!(
            files,
            [
                "src/generated.rs",
                "src/inner.rs",
                "src/lib.rs",
                "src/nested.rs",
                "src/nested/leaf.rs",
                "src/outer/deep.rs",
            ]
        );
```

  This list is predicted: `src/nested.rs` holds no function, so the old list could not show it.
  If `files()` also holds a file only the map names, `tree()` passes no map, so none is added.
  Watch it: if the list differs, the difference is a finding about which files are indexed, not
  a value to paste.

  In `tests/main.rs`, replace
  `coverage_scope_map_records_each_test_that_executes_a_function_in_test_selection_coverage_tree`.
  Verbatim:

```rust
#[test]
fn coverage_scope_map_records_each_mutant_s_plan_and_each_file_s_lines_in_test_selection_coverage_tree()
 {
    if !llvm_tools_available(
        "coverage_scope_map_records_each_mutant_s_plan_and_each_file_s_lines_in_test_selection_coverage_tree",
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
        map["files"]["src/lib.rs"]["lines"]
            .as_array()
            .unwrap()
            .len(),
        lib.lines().count()
    );
    let names = coverage_scope_test_names(&map, 0);
    let add_mutants = map["mutants"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|m| m["description"].as_str().unwrap().contains("add"))
        .collect_vec();
    assert_ne!(add_mutants, [] as [&serde_json::Value; 0]);
    for mutant in add_mutants {
        assert_eq!(
            coverage_scope_named(&mutant["plan"]["tests"], &names),
            ["test::add_slowly", "test::add_small_numbers"],
            "{mutant:#}"
        );
    }
}
```

  Delete
  `coverage_scope_map_links_a_killer_that_ran_where_coverage_could_not_see_to_its_function_in_schemata_env_cleared_tree`:
  its contract was the function record. The killer's place in its mutant's plan is
  `coverage_scope_map_adds_a_confirm_path_killer_to_the_plan_in_test_selection_coverage_killed_child_tree`'s.

- [ ] **Step 2: the deletions.** INTENT: `MapFunction`, `MapExtent`, `MapSelection::functions` and
  `::complete`, and `CoverageMap::test_jobs` and `::concurrent_baseline_passed` go from
  `src/coverage_map.rs`, with their fill in `CoverageMap::empty`. `build_map` stops building
  function records and the `complete` flag, and `link_plan_tests` goes. The log line in
  `src/schemata/mod.rs` that counts the map's functions goes, and so do the two fields where the
  report fills the map. In `src/scope/tree.rs`, `FnItem`, `IndexedFile::functions`,
  `Tree::function_at` and `Tree::functions` go, with every item only they read: the indexer's
  function collection, its namespace and `within`, the visitor overrides that only build a
  function's path, and `type_name`. The walk, the test items, the token lines, the includes and
  the roots stay. `CrateRoot::name` and `CrateRoot::proc_macro` go, with their fill in
  `WorkspacePackages::read` and `test_util::crate_root`. Then let the compiler name the rest,
  such as `SelectionCoverage::functions` or `Reach::module` if nothing else reads them. Record each
  in `impl.md`.

- [ ] **Step 3: run and commit.** The suite passes, with the count Step 1 predicts. Expected:
  `git grep -n -e 'MapFunction' -e 'link_plan_tests' -e 'FnItem' -e 'crate_path' -- src` prints
  nothing.

```
git commit -m 'Drop the map'"'"'s function records, which only the body rule read' -- src/coverage_map.rs src/schemata/coverage/map.rs src/schemata/coverage/mod.rs src/schemata/mod.rs src/scope/tree.rs src/scope/select.rs src/scope/mod.rs src/scope/test_util.rs tests/main.rs
```

  Add any further path the compiler led to, and name it in `impl.md`.

---

## Task 30: the base check in both directions (F2)

**Why.** Design Measured 28, F2, and Part 2, The base is the map's tree.

**Files:** modify `src/scope/select.rs`, `src/scope/mod.rs`.

- [ ] **Step 1: the test, in `src/scope/select.rs`'s `mod test`.** Verbatim:

```rust
    /// The soundness review of `04ee752`, F2. A test file deleted between the map's tree
    /// and the branch's base, outside the diff, took a mutant's only killer with it. The
    /// map names the file and the base does not hold it, so the diff does not start at the
    /// map's tree. A deletion the diff itself holds starts there.
    #[test]
    fn a_file_the_map_names_that_the_base_does_not_hold_runs_every_mutant() {
        let it = "#[test]\nfn it() {\n    assert_eq!(p::b(2), 4);\n}\n";
        let mut map = at_map_mutants();
        map.files.insert(
            "tests/it.rs".to_owned(),
            MappedFile {
                lines: line_hashes(it),
            },
        );
        let head = AT_MAP.replace("n + 1", "n + 10");
        // Deleted between the map's tree and the base: neither side of the diff holds it.
        let outside = selected(
            &map,
            &[("src/lib.rs", AT_MAP)],
            &[("src/lib.rs", &head)],
            &Packages::default(),
            &[A, B, C],
        );
        assert_eq!(outside.full(), Some("base_differs"));
        // Deleted by the diff: its base side holds it.
        let inside = selected(
            &map,
            &[("src/lib.rs", AT_MAP), ("tests/it.rs", it)],
            &[("src/lib.rs", &head)],
            &Packages::default(),
            &[A, B, C],
        );
        assert_eq!(inside.full(), None);
    }
```

  Run `cargo nextest run --all-features -E 'test(/a_file_the_map_names_that_the_base_does_not/)'`:
  1 test. Predicted RED: the first assertion, `left: None`, `right: Some("base_differs")`.

- [ ] **Step 2: the check.** INTENT: after its loop over the base tree's files, `check_base`
  walks the map's files in key order and refuses the first that the base tree does not index,
  as `BaseDiffers` with `line` 0. A file the diff deletes is in the base tree already, from the
  diff's own text (`Trees::read`), so it needs no case of its own. The docs, verbatim:

```rust
    /// Refuse a diff that does not start at the map's tree: a base file the map does not
    /// name, a base line whose hash differs from the map's, or a file the map names that
    /// the base does not hold.
```

  `select`'s second paragraph, verbatim:

```rust
/// The diff must start at the map's tree: a base file the map does not name, a file the
/// map names that the base does not hold, or a base line whose hash differs from the
/// map's, runs every mutant (`base_differs`).
```

  `FullInput::BaseDiffers`'s doc, in `src/scope/mod.rs`, verbatim:

```rust
    /// The diff's base side is not the map's tree at `line` of `file`: a line whose hash
    /// differs, or a file only one of the base and the map holds (`line` 0). The diff must
    /// start at the tree the map was collected on.
```

- [ ] **Step 3: run and commit.** The test passes. Then the gates.

```
git commit -m 'Refuse a base that lacks a file the map names' -- src/scope/select.rs src/scope/mod.rs
```

---

## Task 31: dependents and compile-time packages from the resolved graph (F3)

**Why.** Design Measured 28, F3, Measured 29, and Part 2, A package's dependents come from the
resolved dependency graph. `--no-deps` metadata holds no package outside the workspace, so no walk
over it can cross one.

**Files:** create `testdata/coverage_scope_outside_path/` (below). Modify `src/workspace.rs`,
`src/scope/mod.rs`, `src/schemata/mod.rs`, `tests/main.rs`.

- [ ] **Step 1: the testdata tree.** Verbatim.

  `testdata/coverage_scope_outside_path/Cargo_test.toml`:

```toml
# A workspace for `--base-coverage` whose member `a` reaches member `b` only through `ext`,
# a path crate the workspace excludes. A change to `b` can change what `a` does.

[workspace]
members = ["a", "b"]
exclude = ["ext"]
resolver = "2"
```

  `testdata/coverage_scope_outside_path/a/Cargo_test.toml`:

```toml
[package]
name = "coverage-scope-outside-a"
version = "0.0.0"
edition = "2021"
publish = false

[lib]
doctest = false

[dependencies]
coverage-scope-outside-ext = { path = "../ext" }
```

  `testdata/coverage_scope_outside_path/ext/Cargo_test.toml`:

```toml
[package]
name = "coverage-scope-outside-ext"
version = "0.0.0"
edition = "2021"
publish = false

[lib]
doctest = false

[dependencies]
coverage-scope-outside-b = { path = "../b" }
```

  `testdata/coverage_scope_outside_path/b/Cargo_test.toml`:

```toml
[package]
name = "coverage-scope-outside-b"
version = "0.0.0"
edition = "2021"
publish = false

[lib]
doctest = false
```

  `testdata/coverage_scope_outside_path/a/src/lib.rs`:

```rust
//! Reaches `b` only through `ext`, a crate outside the workspace.

/// One more than `ext`'s double of `n`.
pub fn a(n: u32) -> u32 {
    coverage_scope_outside_ext::e(n) + 1
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_adds_one_to_the_double() {
        assert_eq!(super::a(3), 9);
    }
}
```

  `testdata/coverage_scope_outside_path/ext/src/lib.rs`:

```rust
//! A path crate the workspace excludes, between `a` and `b`.

/// Twice `b` of `n`.
pub fn e(n: u32) -> u32 {
    coverage_scope_outside_b::b(n) * 2
}
```

  `testdata/coverage_scope_outside_path/b/src/lib.rs`:

```rust
//! A member that only `ext`, outside the workspace, depends on.

/// One more than `n`.
pub fn b(n: u32) -> u32 {
    n + 1
}
```

  Check that `copy_of_testdata` renames `ext/Cargo_test.toml` too: it renames every
  `Cargo_test.toml` under the tree (`tests/util/mod.rs`).

- [ ] **Step 2: the tests.**

  In `tests/main.rs`, `coverage_scope_base_map` gives the copy a lockfile first. Its doc and its
  first statement, verbatim:

```rust
/// Run every mutant of the copy `tree` with coverage, and move the map it writes out of
/// the output directory that the next run replaces. Returns the map's path. A scoped run
/// reads the resolved dependency graph, which needs a `Cargo.lock`, so the copy gets one
/// first. Every tree these tests copy has only path dependencies, so it needs no network.
fn coverage_scope_base_map(tree: &Path, extra_args: &[&str]) -> std::path::PathBuf {
    let status = std::process::Command::new("cargo")
        .args(["generate-lockfile", "--offline"])
        .current_dir(tree)
        .status()
        .unwrap();
    assert!(status.success(), "cargo generate-lockfile in {tree:?}");
```

  The rest of its body stays. Then the regression test. Verbatim:

```rust
#[test]
fn coverage_scope_list_runs_a_member_that_reaches_the_changed_one_through_a_crate_outside_the_workspace_in_coverage_scope_outside_path_tree()
 {
    if !llvm_tools_available(
        "coverage_scope_list_runs_a_member_that_reaches_the_changed_one_through_a_crate_outside_the_workspace_in_coverage_scope_outside_path_tree",
    ) {
        return;
    }
    let tmp = copy_of_testdata("coverage_scope_outside_path");
    let map = coverage_scope_base_map(tmp.path(), &[]);
    let diff = coverage_scope_diff(
        tmp.path(),
        &[coverage_scope_edit(
            tmp.path(),
            "b/src/lib.rs",
            &[("n + 1", "1 + n")],
        )],
    );
    let list = || {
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
        listed.as_array().unwrap().clone()
    };
    // `a` depends on `ext`, which depends on `b`, so a change to `b` can change `a`.
    let listed = list();
    let in_a = listed
        .iter()
        .filter(|m| m["file"] == "a/src/lib.rs")
        .collect_vec();
    assert_ne!(in_a, [] as [&serde_json::Value; 0], "{listed:#?}");
    for mutant in in_a {
        let reason = &mutant["selection_reason"];
        assert_eq!(reason["kind"], "package", "{mutant:#}");
        assert_eq!(reason["package"], "b", "{mutant:#}");
    }
    // Without a lockfile cargo cannot give the graph unwritten, so every mutant runs.
    std::fs::remove_file(tmp.path().join("Cargo.lock")).unwrap();
    let listed = list();
    assert_ne!(listed, [] as [serde_json::Value; 0]);
    for mutant in &listed {
        assert_eq!(mutant["selection_reason"]["kind"], "full", "{mutant:#}");
    }
}
```

  Predicted RED: `assert_ne!(in_a, [])`: `a`'s mutants are not listed, because `b` has no
  dependent. The last half asserts only that every mutant runs. Until Task 35 its input is
  `dependency_graph`. From Task 35 the lockfile's removal is a build-input change, which the map
  check finds first. Quote the input in `impl.md` at each task.

  In `src/workspace.rs`'s `mod test`, the compile-time half. Verbatim:

```rust
    /// A build script's dependency runs when the crate builds, also when it reaches a
    /// member through a path crate the workspace excludes.
    #[test]
    fn a_member_a_build_script_reaches_through_a_crate_outside_the_workspace_runs_at_compile_time()
    {
        let tmp = tempfile::tempdir().unwrap();
        let root = Utf8Path::from_path(tmp.path()).unwrap();
        let write = |path: &str, text: &str| {
            let path = root.join(path);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, text).unwrap();
        };
        write(
            "Cargo.toml",
            "[workspace]\nmembers = [\"app\", \"words\"]\nexclude = [\"ext\"]\nresolver = \"2\"\n",
        );
        let package = |name: &str, section: &str| {
            format!("[package]\nname = \"{name}\"\nversion = \"0.0.0\"\nedition = \"2021\"\n{section}")
        };
        write(
            "app/Cargo.toml",
            &package("app", "\n[build-dependencies]\next = { path = \"../ext\" }\n"),
        );
        write("app/build.rs", "fn main() {}\n");
        write(
            "ext/Cargo.toml",
            &package("ext", "\n[dependencies]\nwords = { path = \"../words\" }\n"),
        );
        write("words/Cargo.toml", &package("words", ""));
        for dir in ["app", "ext", "words"] {
            write(&format!("{dir}/src/lib.rs"), "");
        }
        // With no `Cargo.lock`, `--locked` gives no graph.
        assert!(Workspace::open(root).unwrap().resolved().is_none());
        let status = std::process::Command::new("cargo")
            .args(["generate-lockfile", "--offline"])
            .current_dir(root)
            .status()
            .unwrap();
        assert!(status.success());
        let workspace = Workspace::open(root).unwrap();
        let resolved = workspace.resolved();
        assert!(resolved.is_some());
        assert_eq!(
            compile_time_packages(workspace.metadata(), resolved),
            HashSet::from(["words".to_owned()])
        );
        // Without the resolved graph, the walk reads only the members' own manifests.
        assert_eq!(
            compile_time_packages(workspace.metadata(), None),
            HashSet::new()
        );
    }
```

  Use the module's own imports, and add `HashSet` if it lacks it. In `src/scope/mod.rs`'s
  `every_member_that_depends_on_a_package_directly_or_not_is_its_dependent`, run the same
  `cargo generate-lockfile --offline` before `Workspace::open`, and read the packages with
  `WorkspacePackages::read(workspace.metadata()).packages(workspace.resolved().unwrap())`.

  Predicted RED for the unit test: it does not compile until `Workspace::resolved` and the second
  argument exist. With stubs that return `None` and ignore the argument, the assertion after
  `generate-lockfile` fails: `assert!(resolved.is_some())`.

- [ ] **Step 3: the resolved graph.** In `src/workspace.rs`, `Workspace` gains a field for the
  graph, read at most once. Verbatim doc and signature:

```rust
    /// The workspace's resolved dependency graph, read once by `cargo metadata --locked`
    /// without `--no-deps`, or `None` when the tree has no `Cargo.lock` or cargo cannot
    /// resolve it without writing one.
    ///
    /// It holds every package the build compiles, those outside the workspace included,
    /// so a walk over it reaches a member through a path crate the workspace excludes.
    /// `--locked` keeps the tree's `Cargo.lock` unwritten.
    pub fn resolved(&self) -> Option<&cargo_metadata::Metadata>
```

  INTENT: a `std::sync::OnceLock<Option<cargo_metadata::Metadata>>`, filled on the first call.
  It runs only when the workspace root holds `Cargo.lock`, with the manifest path and directory
  that `Workspace::open` uses, `.other_options(["--locked".to_owned()])`, and no `.no_deps()`. A
  cargo failure is a `warn!` that names the error, and `None`. Lazy, because only a scoped run and
  a run with schemata read it: `--list` without `--base-coverage` pays nothing (Measured 29: under
  1.5 s on rbp, under 0.4 s warm).

  `compile_time_packages` takes the graph as well. Verbatim doc and signature:

```rust
/// Names of the workspace packages whose code can run at compile time, where the
/// schema's mutant id can't be seen: the dependencies of build scripts and of
/// proc-macros, and their dependencies in turn.
///
/// With the resolved graph, the walk crosses packages outside the workspace, so a member
/// that a build script reaches through an excluded path crate is found. Without it, the
/// walk reads only the workspace's own manifests and cannot see such a member. Its
/// mutants are then embedded, and its outcome can differ from a classic run's.
pub(crate) fn compile_time_packages(
    metadata: &cargo_metadata::Metadata,
    resolved: Option<&cargo_metadata::Metadata>,
) -> HashSet<String>
```

  INTENT with the graph: the seeds are each package's build dependencies, and each proc-macro
  package's normal dependencies, over every package in `resolve.nodes`, read from each
  dependency's `dep_kinds`. The walk follows normal and build edges, never dev edges, through
  every node. The result is the seeds' closure, kept to workspace members, by name. Without the
  graph, today's walk. `plan_packages` (`src/schemata/mod.rs`) passes `workspace.resolved()`.

- [ ] **Step 4: the dependents.** In `src/scope/mod.rs`, `WorkspacePackages::packages` takes the
  graph: `fn packages(&self, resolved: &cargo_metadata::Metadata) -> Packages`. INTENT: reverse
  every edge of `resolve.nodes`, of any kind, and walk back from each member. A member's
  dependents are the other members the walk reaches, through any package. `depends_on` and
  `with_dependencies` go if nothing else reads them. `FullInput` gains, verbatim:

```rust
    /// cargo could not give the workspace's resolved dependency graph without writing
    /// `Cargo.lock`: the tree has none, or it is out of date with the manifests. Without
    /// the graph a package's dependents are unknown.
    DependencyGraph,
```

  with its `kind` arm, `dependency_graph`. `scope_mutants` reads `workspace.resolved()` after the
  map checks. `None` selects every mutant with this input.

- [ ] **Step 5: run and commit.** The tests pass. The integration test's map run ran on a tree
  with an excluded path crate: quote its outcome line. Then the gates.

```
git add testdata/coverage_scope_outside_path
git commit -m 'Find dependents and compile-time packages through crates outside the workspace' -- src/workspace.rs src/scope/mod.rs src/schemata/mod.rs tests/main.rs testdata/coverage_scope_outside_path
```

---

## Task 32: an unchanged line whose place differs between the trees (F5)

**Why.** Design Measured 28, F5, and Part 2, A line can change place without changing. The
relayed fix, a test-only line only when its item is test-only in both trees and the package rule
for a test item's attribute lines, holds for F5's probe and misses the two other rows below.

**Files:** modify `src/scope/rules.rs`, `src/scope/mod.rs`, `src/scope/select.rs`.

- [ ] **Step 1: the test, in `src/scope/select.rs`'s `mod test`.** Verbatim:

```rust
    /// The soundness review of `04ee752`, F5, and two shapes beside it. Each moves the
    /// lines of an inherent `impl W` between production code and test-only code, or out of
    /// a comment, and changes no line of it. That `impl` decides which `len` `size` calls.
    #[test]
    fn a_line_that_moves_between_test_and_production_code_unchanged_selects_its_package() {
        let lib = indoc! {"
            pub trait Len {
                fn len(&self) -> u32;
            }
            pub struct W(pub u32);
            impl Len for W {
                fn len(&self) -> u32 {
                    self.0
                }
            }
            pub fn size(w: &W) -> u32 {
                w.len() + 1
            }
        "};
        let inherent = "impl W {\n    pub fn len(&self) -> u32 {\n        99\n    }\n}\n";
        let tests = |inside: &str| {
            format!(
                "#[cfg(test)]\nmod tests {{\n    use super::*;\n    #[test]\n    fn t0() {{}}\n{inside}}}\n"
            )
        };
        let shapes = [
            (
                "F5: `#[cfg(test)]` removed before an inherent `len`",
                format!("{lib}#[cfg(test)]\n{inherent}"),
                format!("{lib}{inherent}"),
            ),
            (
                "a test module's closing brace moved below an `impl`",
                format!("{lib}{}{inherent}", tests("")),
                format!("{lib}{}", tests(inherent)),
            ),
            (
                "the `/*` and `*/` around an `impl` deleted",
                format!("{lib}/*\n{inherent}*/\n"),
                format!("{lib}{inherent}"),
            ),
        ];
        let size = (11, 13, "replace + with - in size");
        for (shape, base, head) in &shapes {
            let map = map_of(base, &[(size.0, size.1, size.2, &[0])]);
            let selection = selected(
                &map,
                &[("src/lib.rs", base)],
                &[("src/lib.rs", head)],
                &Packages::default(),
                &[size],
            );
            assert_eq!(
                selection.rendered(),
                [Some("package . place_changed".to_owned())],
                "{shape}"
            );
        }
    }
```

  Run `cargo nextest run --all-features -E 'test(/a_line_that_moves_between_test_and_production/)'`:
  1 test. Predicted RED, the first shape: `left: [Some("target . src/lib.rs test_only")]`. With
  that shape alone fixed, the second gives the same, and the third `left: [None]`.

- [ ] **Step 2: the comparison.** `Cause` gains, verbatim:

```rust
    /// A line the diff leaves unchanged whose place differs between the trees: no token,
    /// test-only code or production code. `line` is its head line.
    PlaceChanged { file: String, line: usize },
```

  INTENT: after every changed file, `resolve` compares the place of each line the diff leaves
  unchanged. For each file the head tree indexes, at its path and at its base path from the diff,
  skipping a file the diff adds: every head line the diff does not insert, with its base line from
  `Changes::base_line`. Then each file only the base tree indexes, line for line. A file no root
  reaches on one side has no place there. Where the two places differ, each side marks as a
  changed line of that side would, with `PlaceChanged`: production marks its packages, test-only
  its test targets, and no token or no place marks nothing. Reuse `Rules::line`'s marking, with the
  cause passed in, so the two cannot drift. This runs last, so a package keeps the cause of a
  changed line that marked it first. Add a sentence to the module doc, verbatim:

```rust
//! A line the diff leaves unchanged marks too when its place differs between the trees:
//! removing `#[cfg(test)]`, moving a brace or deleting a comment's delimiters moves lines
//! between production code, test-only code and no code without changing them.
```

  The cost is one place per line of each indexed file at each side, which is linear in the tree.

- [ ] **Step 3: run and commit.** The test passes, and so does every `scope::` test that passed
  before: each of their changes moves no unchanged line. Then the gates.

```
git commit -m 'Read a line that moves between test and production code as changed' -- src/scope/rules.rs src/scope/mod.rs src/scope/select.rs
```

---

## Task 33: every base lookup at the base path, and the pure rename

**Why.** The correctness review of `04ee752`, MEDIUM: `reason` and `position` look a candidate's
roots and its map mutant up at the head path. Design Part 2, The reader and Every lookup at the
base takes the base path. Open question 17 folds in.

**Files:** modify `src/scope/select.rs`, `src/scope/rules.rs`, `src/scope/diff.rs`.

- [ ] **Step 1: the test, in `src/scope/select.rs`'s `mod test`.** Verbatim:

```rust
    /// The correctness review of `04ee752`. A candidate in a renamed file is at its head
    /// path. Its crate roots and its mutant at the map are at its base path. A rename with
    /// no hunks has the same text at both paths, so it takes the rename rule too.
    #[test]
    fn a_mutant_in_a_renamed_file_is_looked_up_at_its_base_path() {
        let old = "pub fn o(n: u32) -> u32 {\n    let m = n + 9;\n    m * 2\n}\n";
        let lib = format!("{AT_MAP}pub mod old;\n");
        let head_lib = format!("{AT_MAP}pub mod new;\n");
        let mut map = map_of(&lib, &[(A.0, A.1, A.2, &[0])]);
        map.files.insert(
            "src/old.rs".to_owned(),
            MappedFile {
                lines: line_hashes(old),
            },
        );
        map.mutants.push(MapMutant {
            file: "src/old.rs".to_owned(),
            span: Span::quad(2, 15, 2, 16),
            description: "replace + with - in o".to_owned(),
            selection: Some(0),
            plan: MapPlan::Tests(vec![0]),
        });
        let mod_line = indoc! {"
            diff --git a/src/lib.rs b/src/lib.rs
            --- a/src/lib.rs
            +++ b/src/lib.rs
            @@ -18 +18 @@
            -pub mod old;
            +pub mod new;
        "};
        let select_with = |rename: &str, new: &str, line: usize| {
            let diff = format!("{rename}{mod_line}");
            let base = tree(&[("src/lib.rs", lib.as_str()), ("src/old.rs", old)]);
            let head = tree(&[("src/lib.rs", head_lib.as_str()), ("src/new.rs", new)]);
            let changes = Changes::parse(&diff).unwrap();
            let resolution = rules::resolve(&base, &head, &changes, &Packages::default());
            let candidates = [Candidate {
                file: "src/new.rs".into(),
                span: Span::quad(line, 15, line, 16),
                description: "replace + with - in o".to_owned(),
            }];
            select(
                &candidates,
                &resolution,
                &changes,
                &map,
                &base,
                &Packages::default(),
            )
            .rendered()
        };
        let renamed = Some("package . renamed_file".to_owned());
        let edited_rename = indoc! {"
            diff --git a/src/old.rs b/src/new.rs
            similarity index 80%
            rename from src/old.rs
            rename to src/new.rs
            --- a/src/old.rs
            +++ b/src/new.rs
            @@ -1,0 +2 @@
            +    let _ = n;
        "};
        let new = "pub fn o(n: u32) -> u32 {\n    let _ = n;\n    let m = n + 9;\n    m * 2\n}\n";
        assert_eq!(select_with(edited_rename, new, 3), [renamed.clone()]);
        let pure_rename = indoc! {"
            diff --git a/src/old.rs b/src/new.rs
            similarity index 100%
            rename from src/old.rs
            rename to src/new.rs
        "};
        assert_eq!(select_with(pure_rename, old, 2), [renamed]);
        // The base text of a rename with no hunks is its head text.
        assert_eq!(
            Changes::parse(pure_rename)
                .unwrap()
                .base_text(Utf8Path::new("src/new.rs"), Some(old)),
            Ok(old.to_owned())
        );
    }
```

  `AT_MAP` holds 17 lines, so `pub mod old;` is line 18. Run
  `cargo nextest run --all-features -E 'test(/a_mutant_in_a_renamed_file_is_looked_up/)'`: 1 test.
  Predicted RED, the first assertion: `left: [Some("full mutant_not_in_map")]`. With it fixed, the
  second: `left: [Some("full base_text")]`.

- [ ] **Step 2: the base path.** `Changes` gains, verbatim doc and signature:

```rust
    /// The base path of the file at `path` at the head: its rename's base path, itself when
    /// the diff names it unrenamed or does not name it, or `None` for a file the diff adds.
    pub(crate) fn base_path<'p>(&'p self, path: &'p Utf8Path) -> Option<&'p Utf8Path>
```

  INTENT: `Selector::reason` reads the candidate's roots in the base tree at that path, and
  `Selector::position` looks the map's mutant up at it. A candidate in a file the diff adds has
  no base path: it has no roots at the base, and no mutant at the map. In `src/scope/diff.rs`, a
  patch with no hunks that renames a `.rs` file is not `whole_file`, and `base_text` gives its
  head text. `Rules::file` then sends it to `renamed`, as a rename with hunks.

- [ ] **Step 3: run and commit.** The test passes. Then the gates.

```
git commit -m 'Look a renamed file'"'"'s mutants up at its base path, and scope a pure rename' -- src/scope/select.rs src/scope/rules.rs src/scope/diff.rs
```

---

## Task 34: the `of_target` row, and one `normalize`

**Why.** The correctness review of `04ee752`, LOW. No `of_target` row has a second package's
library unit test, so a mutant of `of_target`'s package clause survives. Two `normalize` helpers
treat a leading `..` apart.

**Files:** modify `src/scope/select.rs`, `src/scope/tree.rs`, `src/scope/literals.rs`.

- [ ] **Step 1: the test, in `src/scope/select.rs`'s `mod test`.** Verbatim:

```rust
    /// A test-only change in the root package's library selects what its own unit tests
    /// executed, and not what another package's library unit tests executed, though both
    /// targets have the source path `src/lib.rs`.
    #[test]
    fn a_test_only_change_leaves_out_another_package_s_unit_tests_of_the_same_source_path() {
        let mut map = at_map_mutants();
        // `t0` is the root package's. `t1` is `util`'s, from a library at its own
        // `src/lib.rs`.
        map.selections[0].tests[0].package_dir = Some(String::new());
        map.selections[0].tests[1].package_dir = Some("util".to_owned());
        let head = AT_MAP.replace("assert_eq!(b(a(1)), 4);", "assert_eq!(b(a(2)), 6);");
        let selection = selected(
            &map,
            &[("src/lib.rs", AT_MAP)],
            &[("src/lib.rs", &head)],
            &Packages::default(),
            &[A, B, C],
        );
        let root = Some("target . src/lib.rs test_only".to_owned());
        assert_eq!(selection.rendered(), [root.clone(), root, None]);
    }
```

  It passes at once: it pins what `of_target` does. Watch it fail with `of_target`'s package
  clause made `true` by a hand edit: `left` ends `Some("target . src/lib.rs test_only")`. Restore
  with an edit.

- [ ] **Step 2: one `normalize`.** INTENT: `tree.rs`'s `normalize` goes. Its callers use
  `literals::normalize`, which gives `None` for a path that climbs above the tree root. A `#[path]`
  or an `include!` that climbs above the root then names no file, as it did when the kept `..`
  matched no source. No output changes, so no test: `impl.md` gives the one-line reason.

- [ ] **Step 3: run and commit.** The test passes. Then the gates.

```
git commit -m 'Pin a test target by its package, and keep one path normalizer' -- src/scope/select.rs src/scope/tree.rs src/scope/literals.rs
```

---

## Task 35: the toolchain and build-input checks

**This task was Task 28 until 2026-12-07.** Its steps are unchanged but for three points. The map
version 2 also covers Task 29's dropped fields. `coverage_scope_map_records_each_mutant_s_plan_and_each_file_s_lines_in_test_selection_coverage_tree`
asserts `version` 2. `tests/main.rs` joins the commit.

**Files:** modify `src/coverage_map.rs`, `src/scope/mod.rs`, `src/schemata/coverage/map.rs`,
`src/schemata/mod.rs`, `tests/main.rs`.

- [ ] **Step 1: the tests.** In `src/coverage_map.rs`'s `mod test`, which imports
  `std::collections::BTreeMap` for the toolchain test:

```rust
    #[test]
    fn the_build_inputs_hash_follows_each_build_input_and_no_source() {
        let tmp = tempfile::tempdir().unwrap();
        let root = Utf8Path::from_path(tmp.path()).unwrap().join("tree");
        let home = Utf8Path::from_path(tmp.path()).unwrap().join("cargo-home");
        let write = |path: &Utf8Path, text: &str| {
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, text).unwrap();
        };
        for path in ["Cargo.toml", "member/Cargo.toml", "Cargo.lock", "src/lib.rs"] {
            write(&root.join(path), "a\n");
        }
        let manifests = [
            camino::Utf8PathBuf::from("Cargo.toml"),
            camino::Utf8PathBuf::from("member/Cargo.toml"),
        ];
        let hash = || build_inputs_hash(&root, &manifests, Some(&home));
        let before = hash();
        assert_eq!(before.len(), 16, "{before}");
        write(&root.join("src/lib.rs"), "b\n");
        assert_eq!(hash(), before, "a source is not a build input");
        // Each input changes the hash, whether it is edited or new.
        for path in [
            root.join("member/Cargo.toml"),
            root.join("Cargo.lock"),
            root.join("rust-toolchain.toml"),
            root.join(".cargo/config.toml"),
            root.join(".config/nextest.toml"),
            home.join("config.toml"),
        ] {
            let earlier = hash();
            write(&path, &format!("{path}\n"));
            assert_ne!(hash(), earlier, "{path}");
        }
    }

    #[test]
    fn the_toolchain_is_rustc_s_commit_and_target_with_what_changes_rustc_s_output() {
        let rustc_vv = "rustc 1.100.1 (20ddd0171 2026-11-25)\nbinary: rustc\ncommit-hash: 20ddd01716aa\ncommit-date: 2026-11-25\nhost: aarch64-apple-darwin\nrelease: 1.100.1\n";
        let read = |vars: &[(&str, &str)]| {
            Toolchain::read(
                rustc_vv,
                vars.iter()
                    .map(|(name, value)| ((*name).to_owned(), (*value).to_owned())),
            )
        };
        // A variable that changes nothing `rustc` emits is not recorded.
        assert_eq!(
            read(&[("HOME", "/Users/k"), ("CARGO_TERM_COLOR", "always")]),
            Toolchain {
                rustc_commit: Some("20ddd01716aa".to_owned()),
                rustflags: None,
                target: "aarch64-apple-darwin".to_owned(),
                env: BTreeMap::new(),
            }
        );
        // A profile setting, a target's own flags and a wrapper each are.
        let built = read(&[
            ("CARGO_PROFILE_DEV_OVERFLOW_CHECKS", "false"),
            ("CARGO_TARGET_AARCH64_APPLE_DARWIN_RUSTFLAGS", "-Cdebuginfo=0"),
            ("RUSTC_WRAPPER", "sccache"),
            ("CARGO_TERM_COLOR", "always"),
        ]);
        assert_eq!(
            built.env.keys().map(String::as_str).collect::<Vec<_>>(),
            [
                "CARGO_PROFILE_DEV_OVERFLOW_CHECKS",
                "CARGO_TARGET_AARCH64_APPLE_DARWIN_RUSTFLAGS",
                "RUSTC_WRAPPER",
            ]
        );
        let flagged = read(&[
            ("CARGO_BUILD_RUSTFLAGS", "-Copt-level=1"),
            ("RUSTFLAGS", "-Cdebuginfo=0"),
            ("CARGO_BUILD_TARGET", "wasm32-unknown-unknown"),
        ]);
        assert_eq!(flagged.rustflags.as_deref(), Some("-Cdebuginfo=0"));
        assert_eq!(flagged.target, "wasm32-unknown-unknown");
        let encoded = read(&[
            ("CARGO_ENCODED_RUSTFLAGS", "-Cdebuginfo=1"),
            ("RUSTFLAGS", "-Cdebuginfo=0"),
        ]);
        assert_eq!(encoded.rustflags.as_deref(), Some("-Cdebuginfo=1"));
        let configured = read(&[("CARGO_BUILD_RUSTFLAGS", "-Copt-level=1")]);
        assert_eq!(configured.rustflags.as_deref(), Some("-Copt-level=1"));
    }
```

  In `src/scope/mod.rs`, replace `a_map_that_differs_from_this_run_in_what_shapes_a_plan_runs_full`:

```rust
    #[test]
    #[expect(
        clippy::type_complexity,
        clippy::semicolon_if_nothing_returned,
        reason = "the plan's verbatim test, as rustfmt lays it out"
    )]
    fn a_map_that_differs_from_this_run_in_what_shapes_a_plan_runs_full() {
        let mut map = CoverageMap::empty();
        map.machine.os = std::env::consts::OS.to_owned();
        map.machine.arch = std::env::consts::ARCH.to_owned();
        map.cargo_mutants_commit = Some("1111111".to_owned());
        map.toolchain.rustc_commit = Some("20ddd01716aa".to_owned());
        map.toolchain.target = "aarch64-apple-darwin".to_owned();
        map.build_inputs = "fedcba9876543210".to_owned();
        let today = Today::from_map(&map);
        assert_eq!(map_differs(&map, &today), None);
        // Another host of the same target scopes a run, and so does a build that knows
        // no commit, such as one from crates.io.
        let mut bigger = map.clone();
        bigger.machine.logical_cpus = 64;
        assert_eq!(map_differs(&bigger, &today), None);
        let mut uncommitted = map.clone();
        uncommitted.cargo_mutants_commit = None;
        assert_eq!(map_differs(&uncommitted, &today), None);
        let cases: [(&str, fn(&mut CoverageMap)); 11] = [
            ("version_differs", |m| {
                m.cargo_mutants_version = "0.0.0-other".to_owned()
            }),
            ("version_differs", |m| {
                m.cargo_mutants_commit = Some("2222222".to_owned())
            }),
            ("arguments_differ", |m| {
                m.arguments.push("--features=f".to_owned())
            }),
            ("arguments_differ", |m| m.packages.push("other".to_owned())),
            ("config_differs", |m| {
                m.config_hash = Some("0123456789abcdef".to_owned())
            }),
            ("machine_differs", |m| m.machine.os = "plan9".to_owned()),
            ("machine_differs", |m| m.machine.arch = "sparc".to_owned()),
            ("toolchain_differs", |m| {
                m.toolchain.rustc_commit = Some("3333333".to_owned())
            }),
            ("toolchain_differs", |m| {
                m.toolchain.rustflags = Some("-Cpanic=abort".to_owned())
            }),
            ("toolchain_differs", |m| {
                m.toolchain.target = "x86_64-unknown-linux-musl".to_owned()
            }),
            ("build_inputs_differ", |m| {
                m.build_inputs = "0123456789abcdef".to_owned()
            }),
        ];
        for (kind, change) in cases {
            let mut other = map.clone();
            change(&mut other);
            assert_eq!(
                map_differs(&other, &today).map(|f| f.kind()),
                Some(kind),
                "{kind}"
            );
        }
    }
```

  Run them. Expected: they fail to compile on `Toolchain`, `build_inputs_hash`, `toolchain` and
  `build_inputs`. Add the types and fields with stubs (`read` returns a fixed `Toolchain`, the hash
  returns `"0000000000000000"`, `map_differs` ignores both), and watch each fail at its first
  assertion that reads them.

- [ ] **Step 2: the types,** in `src/coverage_map.rs`:

```rust
/// The compiler a map's plans were measured with.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Toolchain {
    /// `commit-hash` from `rustc -vV`, or `None` for a `rustc` that prints none.
    pub rustc_commit: Option<String>,
    /// The flags cargo passes `rustc` from the environment, the first set of
    /// `CARGO_ENCODED_RUSTFLAGS`, `RUSTFLAGS` and `CARGO_BUILD_RUSTFLAGS`, in cargo's
    /// order. A configuration file's flags are in the build inputs.
    pub rustflags: Option<String>,
    /// `CARGO_BUILD_TARGET`, or `rustc`'s `host`.
    pub target: String,
    /// Every other variable that changes what `rustc` emits, by name: each
    /// `CARGO_PROFILE_*`, each `CARGO_TARGET_*_RUSTFLAGS`, `RUSTC`, `RUSTC_WRAPPER` and
    /// `RUSTC_WORKSPACE_WRAPPER`. `CARGO_PROFILE_DEV_OVERFLOW_CHECKS` alone decides
    /// whether `+` overflows or panics.
    pub env: BTreeMap<String, String>,
}

impl Toolchain {
    /// Read from `rustc -vV`'s output, and from the environment's variables, by name and
    /// value.
    pub(crate) fn read(rustc_vv: &str, vars: impl IntoIterator<Item = (String, String)>) -> Toolchain
}

/// FNV-1a 64, as 16 hex digits, of every file that changes how the tree builds or how its
/// tests run: `Cargo.lock`, each of `manifests`, `rust-toolchain`, `rust-toolchain.toml`,
/// `.config/nextest.toml`, `.cargo/config` and `.cargo/config.toml` in `root` and in each
/// directory above it, and `config` and `config.toml` in `cargo_home`. Each file found is
/// hashed with where it was found, relative to `root`, to an ancestor or to `cargo_home`,
/// and its content. A file missing at `root` is hashed as missing, so adding one changes
/// the hash.
pub(crate) fn build_inputs_hash(
    root: &Utf8Path,
    manifests: &[Utf8PathBuf],
    cargo_home: Option<&Utf8Path>,
) -> String
```

  `CoverageMap` gains `pub toolchain: Toolchain` and `pub build_inputs: String`, after `machine`,
  each with a one-line doc that names the function that fills it. `CoverageMap::empty` fills them
  with `Toolchain::default()` and an empty string. `MAP_VERSION` becomes 2, and its doc says
  version 2 added the two fields and dropped the function records, `complete`, `test_jobs` and
  `concurrent_baseline_passed` (Task 29). No map of version 1 was released, so one bump covers
  both.

  INTENT for `read`: parse the `commit-hash: ` and `host: ` lines; `rustflags` is the first of
  the three variables that `vars` holds, in cargo's order; `target` is `CARGO_BUILD_TARGET` when
  set; `env` keeps each variable that `env`'s doc names. `Toolchain` derives `Default`, so `env`
  is empty in a map that predates it, and `MAP_VERSION`'s bump already covers it.

  INTENT for the hash: an ancestor's file is hashed only when it exists, so two checkouts at
  different depths compare equal when neither has one. The order is fixed: the root's files in
  the order the doc names them, then the ancestors from nearest, then `cargo_home`.

- [ ] **Step 3: today's toolchain and build inputs.** `FullInput` gains:

```rust
    /// The map's toolchain differs from this run's: `rustc`'s commit, the flags cargo
    /// passes it, or the target. `rustc -vV` that cannot run counts as differing.
    ToolchainDiffers { map: Toolchain },
    /// The map's build inputs differ from this run's: a lockfile, a manifest, a toolchain
    /// file, or a cargo or nextest configuration file, between the map's tree and this one.
    BuildInputsDiffer,
```

  INTENT: `Today` gains `toolchain` and `build_inputs`. `Today::of` takes the workspace as well as
  the options. It runs `rustc -vV` once, as `$RUSTC` or `rustc`, in the workspace root, so a
  `rust-toolchain.toml` selects the same compiler the build uses, and passes `std::env::vars()`
  for the flags and `env`. The fork sets its own `RUSTC_WORKSPACE_WRAPPER` only on the commands it
  starts: confirm with `graft grep "RUSTC_WORKSPACE_WRAPPER"` that no `std::env::set_var` comes
  first, so the map records the variable the user set, not the fork's. A `rustc -vV` that fails gives `rustc_commit: None` and
  `target: "unknown"`, which no map written by a run that built holds. It hashes the build inputs
  with the root `Cargo.toml` and each member's manifest from `cargo metadata`, and `CARGO_HOME`,
  else `~/.cargo`. `map_differs` checks the toolchain after the machine, then the build inputs.
  `build_map` (`src/schemata/coverage/map.rs`) writes both from `Today::of`, so the writer and the
  reader compute them one way. `Today::from_map` copies them.

  In `tests/main.rs`,
  `coverage_scope_map_records_each_mutant_s_plan_and_each_file_s_lines_in_test_selection_coverage_tree`
  asserts `map["version"]` is 2.

- [ ] **Step 4: run and commit.** The three tests pass. Then fmt, clippy, and
  `cargo nextest run --all-features -E 'test(/coverage_map::/) | test(/scope::/) | test(/coverage_scope_/)'`,
  `SKIPPED` 0.

```
git commit -m 'Run a scoped run full when the toolchain or a build input differs from the map' -- src/coverage_map.rs src/scope/mod.rs src/schemata/coverage/map.rs src/schemata/mod.rs tests/main.rs
```


---

## Task 36: `NEWS.md` and the book

**This task was Task 29 until 2026-12-07.**

**Files:** modify `NEWS.md`, `book/src/coverage-scope.md`.

**The design commits leave the book unchanged on purpose.** It describes what the code does, and
the code changes in Tasks 24 to 35. This task brings it to the code.

- [ ] **Step 1: `NEWS.md`.** Rewrite the two `--base-coverage` bullets under `## Unreleased`. The
  selection: `--in-diff` starts at the map's tree, and any other base runs every mutant. Any
  change to test-only code selects what its own test target's tests executed, as reason `target`.
  Any other change in a Rust file that holds a token runs its package, the packages that depend
  on it, and the mutants their tests executed, as reason `package`. A comment change selects
  nothing. A doc-comment change takes its item's rule. A line that moves between test-only and
  production code without changing is read as changed. A file no crate root reaches runs every
  mutant. A tree whose dependency graph cargo cannot give without writing `Cargo.lock` runs every
  mutant. The map: version 2, with the toolchain and a hash of the build inputs, and no function
  records. A run whose toolchain or build inputs differ runs every mutant. Remove "and `rust-src`
  to resolve method callers".
- [ ] **Step 2: the book.** In `book/src/coverage-scope.md`: replace the description of the
  resolution rules with design Part 2's table, the target rule and the package rule. Say that the
  diff starts at the map's tree. Replace the reasons and full inputs with design Interfaces'. Say
  that a production change runs its package and its dependents, so package boundaries decide what
  such a change costs, and why an edit inside a function's body is no exception (design, Approach,
  Decision, 2026-12-07). Say that a test-only change reaches only its own test target, that a
  comment change selects nothing and a doc comment takes its item's rule, that a file no crate
  root reaches runs every mutant, and that a consumer leaves out of the diff the paths it has shown
  no test reads. Say that a scoped run needs a `Cargo.lock`. Remove what it says of `rust-src`, of
  a renamed function, of a body edit, and of fixtures that bundle many types. Give the residuals
  of design Part 2, What the rule does not see. Name no consumer.
- [ ] **Step 3: commit.**

```
git commit -m 'Describe how a change is scoped by its test target or its package' -- NEWS.md book/src/coverage-scope.md
```

---

## Task 37: measure the rule on rbp's last 20 code pull requests

**This task was Task 30 until 2026-12-07.** It drops the records of each selection's `complete`
flag, which Task 29 deletes.

**Why.** Design Measured 25 predicts from the diffs alone that `core` runs full on all 20 whole
merges, and that each merge's test side takes the target rule. Neither prediction rests on the
body rule, so Task 28 leaves both standing. A map can confirm the first once.
Only a map can show the second: how much of `core` a target-rule selection runs. Every command runs
in the `jast-platform` checkout, which stays read-only, or in a scratch copy of it. Kane answered
design Open question 15 on 2026-12-04: one map per machine class, Kane's Mac and CI Linux.

- [ ] **Step 1: the binary.** Build this branch once and install it to a scratch root, so rbp's
  installed fork stays as it is:
  `cargo install --path ~/repos/cargo-mutants-wt-cvs --locked --root /tmp/cvs-measure`. Every
  command below calls `/tmp/cvs-measure/bin/cargo-mutants mutants`.
- [ ] **Step 2: settle the pathspec first.** A path left out of the diff must be one no test reads
  (design Open question 8). In `jast-platform` at the newest merge M, list what rbp's Rust code
  names under `scripts/` and `infra/`:
  `grep -rnoE '"[^"]*(scripts|infra)/[^"]*"' --include='*.rs' apps packages | sort -u`. Decide
  each path under `scripts/` and each file under `infra/` that one of the 20 merges changes:
  - a path a test names, such as `infra/ploi/api-env.keys`, stays in the diff;
  - a directory a test names, or a path a test builds at run time, stays in the diff;
  - `docs/`, `**/*.md`, `.github/` and `.claude/` leave the diff when the same search finds no
    test that reads them.

  Record the list and the search beside the results. It is rbp's to approve, and a different list
  changes the result.
- [ ] **Step 3: predict.** For each of the 20 merges, from `git diff --no-renames --name-only B M`
  with the pathspec applied: a build input or rbp decision 7's full trigger, a file outside every
  package that the pathspec keeps, or neither. Record the test targets each merge's test-only
  lines touch: a file under `tests/` is its own target and any target that reaches it; a line in a
  `#[cfg(test)]` module of `src/` is its library's or binary's unit-test target. Name the throwaway
  script that reads them, kept with rbp's notes as Measured 17's scripts are.
- [ ] **Step 4: one map.** Take B as the newest merge's first parent. Write a scratch copy of B with
  `git archive B | tar -x -C /tmp/cvs-measure/tree-b`. Do not use `git worktree add`: it writes to
  `jast-platform`'s `.git`. With Docker's `dev-db` and `dev-s3` up as `just mutants` needs them,
  run the `core` invocation from `scripts/mutants-invocations.sh` there, with
  `--test-selection=coverage` and `-o /tmp/cvs-measure/map-b`. Check `df -h /System/Volumes/Data`
  first, and stop under 12 GiB.
- [ ] **Step 5: the predicted-full control.** In a scratch copy of the newest merge M, run:

```
/tmp/cvs-measure/bin/cargo-mutants mutants --list --json --in-diff pr-m.diff \
  --base-coverage /tmp/cvs-measure/map-b/mutants.out/coverage.json <the core arguments> \
  | jq '{selected: length, by_reason: (group_by(.selection_reason.kind) | map({(.[0].selection_reason.kind): length}) | add), first: .[0].selection_reason}'
/tmp/cvs-measure/bin/cargo-mutants mutants --list --json <the core arguments> | jq length
```

  `pr-m.diff` is `git diff --no-renames B M -- . <the pathspec's exclusions>`. Expected: every
  mutant, by a full input or by `package` over `backend-core`. Any other result is a finding:
  stop and report it before Step 6.
- [ ] **Step 6: the test side.** For each merge, newest first, write a diff from B that changes one
  line of test-only code in each target Step 3 recorded for it. A new `#[test] fn probe() {}` in
  the target's own test module, or in its `tests/` file, is enough: the target rule selects the
  same mutants whatever the test-only change is. Apply it in a scratch copy of B, and run Step 5's
  two commands with that diff. Record the selected count against the full population, and the
  counts by reason. Merges with the same targets share one diff.
- [ ] **Step 7: both machine classes.** Kane answered Open questions 10 and 15: one map on his Mac
  and one on CI Linux. A map scopes a run only on its own OS and architecture (`machine_differs`),
  so run Steps 4 to 6 again on CI Linux, with every `--list` in the same job that built its map.
  The job is a new dispatch-only workflow in `jast-platform`. It runs Postgres and versitygw as
  service containers, because `core` runs with `pg-tests,s3-tests`. Kane approved the workflow on
  2026-12-04. This step opens it as its own pull request in `jast-platform`, which is reviewed
  there before it is dispatched.
- [ ] **Step 8: record design Measured 27.** The pathspec and its search. The control's mode. One
  row per merge: its number, M, the targets its test side touches, and that selection's count
  against the full population. Below it: each map's machine class, the fork commit, the `jast-platform` commit, and the commands. The durable finding is the
  ratio per target and the ordering of the targets, not the seconds. If the measurement shows that
  one map per machine class misreads a merge, correct design Open question 15 in place and say so.
- [ ] **Step 9: commit.** Delete `/tmp/cvs-measure` by its literal path when the counts are
  recorded.

```
git commit -m 'Record the target rule'"'"'s selection on rbp'"'"'s last code pull requests' -- docs/work/coverage-scope/design.md
```

---

## Task 38: the whole gate, and `impl.md`

**This task was Task 31 until 2026-12-07.**

- [ ] **Step 1: the gate.** Task 20 Step 4's lines, at the tree of Task 37's commit. Quote the
  counts. The mutation line cannot finish on the shared machine (`impl.md`, The partial mutation
  run). Run instead Task 27 Step 3's line over `git diff abf4e31`, and say so.
- [ ] **Step 2: `impl.md`.** Each of Tasks 28 to 37 wrote its own section. Check that each holds
  its commit, its tests' REDs and GREENs, its departures, its mutation answers and its gates. Fold
  each execution finding into the task that owns it, as a Departures table, and list the ones that
  change the design in Execution findings.
- [ ] **Step 3: commit.**

```
git commit -m 'Record the rule'"'"'s gates and findings' -- docs/work/coverage-scope/impl.md docs/work/coverage-scope/plan.md
```

---

## Task 39: the pull request

**This task was Task 32 until 2026-12-07.**

- [ ] **Step 1: push.** `git push omnith feat/cvs-2-coverage-scope`.
- [ ] **Step 2: the body.** Rewrite pull request 5's body with
  `gh pr edit 5 --repo Omnith/cargo-mutants --body-file <body>`, under jast-platform's rules for
  a pull request description, which the dispatch carries: one sentence on what it does, a table of
  what landed, a table of what was found, one line per defect, and the review focus as paths. The
  focus is `src/scope/rules.rs`, `src/scope/select.rs`, `src/scope/tree.rs`, `src/scope/mod.rs`,
  `src/workspace.rs` and `src/coverage_map.rs`. Link the design's decisions rather than restating
  them.
- [ ] **Step 3: reviews.** The orchestrator dispatches a code and architecture review and then an
  adversarial review over `git diff abf4e31..`, as Task 22 Step 2 does. The adversarial prompt
  says that each earlier review was satisfied with a selector that a later review broke, the body
  rule among them. Fold every verified CRITICAL, HIGH and MEDIUM finding, then run Task 38 Step 1
  again.
- [ ] **Step 4:** Task 22 Step 3 (merge, with Kane's word) and Task 23 follow.
