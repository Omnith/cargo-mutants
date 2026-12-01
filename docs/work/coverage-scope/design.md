# coverage-scope

## Problem

A diff-scoped run (`--in-diff`) mutates only the lines a branch changed. It cannot see a test
that the branch weakened, because a test line holds no mutant. It cannot see an unchanged mutant
that a production change elsewhere lets survive. So a consumer that wants a sound gate runs every
mutant on every pull request.

The fix needs coverage from before the change. The fork collects per-test coverage today, but it
keeps it in memory and deletes it when the run ends (Measured 1).

`jast-platform`'s design
[`docs/work/increment-3/mutation-gate-scope/design.md`](https://github.com/jastlabs/jast-platform/blob/main/docs/work/increment-3/mutation-gate-scope/design.md)
sets the rules. This item is that design's Open question 1. Kane approved it on 2026-12-01 as one
item, with the front half inside it. Decisions 1, 2, 3, 5, 8 and 17 there are this fork's. So is
the fork half of its interfaces table. This document cites them as "rbp decision N" and does
not restate them.

## User outcome

A maintainer passes a coverage map from a full run on the main branch, and the branch's diff. The
fork selects the mutants the diff can affect: the changed lines, and every mutant whose tests
executed a changed or deleted line on the main branch. It records why it selected each mutant.
When it cannot resolve an input, it runs every mutant and says which input. A scoped run also
skips the parts of the front half that the map already answers.

## Measured

All entries 2026-12-01, read at `16fb08b` in `~/repos/cargo-mutants-wt-cvs`, which is the rev
`jast-platform` pins. `R=16fb08b`.

**1. Coverage is collected per test, held in memory, and deleted.** It is a set of functions per
test, keyed by mangled name, with each function's extent per file. Only code regions are read, and
macro expansions are skipped. The scratch directory goes unless `--leak-dirs` is given. No code
writes a map:

```
$ git grep -n -e "-skip-expansions" -e "CODE_REGION_KIND: u64" -e "\"instrument-coverage\"" \
    -e "prefix(\"cargo-mutants-coverage-\")" -e "if runner.options.leak_dirs" $R -- src/schemata/coverage
16fb08b:src/schemata/coverage/collect.rs:270:        .prefix("cargo-mutants-coverage-")
16fb08b:src/schemata/coverage/collect.rs:276:    let _scratch = if runner.options.leak_dirs {
16fb08b:src/schemata/coverage/collect.rs:666:        .args(["export", "-format=text", "-skip-expansions"])
16fb08b:src/schemata/coverage/llvm.rs:17:const CODE_REGION_KIND: u64 = 0;
16fb08b:src/schemata/coverage/llvm.rs:27:        args.extend(["-C".into(), "instrument-coverage".into()]);
16fb08b:src/schemata/coverage/llvm.rs:176:                "instrument-coverage"

$ git grep -n -e "extents: HashMap" -e "tests_by_function: Vec" -e "pub(crate) fn plan(&self" \
    -e "fn overlaps" $R -- src/schemata/coverage/mod.rs
16fb08b:src/schemata/coverage/mod.rs:254:    extents: HashMap<Utf8PathBuf, Vec<(Span, FunctionId)>>,
16fb08b:src/schemata/coverage/mod.rs:256:    tests_by_function: Vec<Vec<u32>>,
16fb08b:src/schemata/coverage/mod.rs:275:        let mut extents: HashMap<Utf8PathBuf, Vec<(Span, FunctionId)>> = HashMap::new();
16fb08b:src/schemata/coverage/mod.rs:355:    pub(crate) fn plan(&self, file: &Utf8Path, span: Span) -> Plan {
16fb08b:src/schemata/coverage/mod.rs:408:fn overlaps(extent: Span, span: Span) -> bool {

$ git grep -n -F '"coverage.json"' $R -- src; echo "exit:$?"
exit:1
```

An extent is the span from the first region's start to the last region's end, per file
(`coverage/mod.rs:276-295`). The instrumented build wraps only the workspace's crates, through
`RUSTC_WORKSPACE_WRAPPER` (`collect.rs:12-15`). So a test of one package records the functions it
executed in every other workspace package.

**2. `schemata.json` keeps counts, not tests.** A mutant's record names no test:

```
$ git grep -n -e "pub selected_tests" -e "pub tests_run" -e "pub plan: &" $R -- src/schemata/run.rs
16fb08b:src/schemata/run.rs:85:    pub plan: &'static str,
16fb08b:src/schemata/run.rs:89:    pub selected_tests: usize,
16fb08b:src/schemata/run.rs:93:    pub tests_run: usize,
```

**3. `--in-diff` drops three kinds of input.** It keeps only `.rs` paths on the head side. It
looks a path up only for a mutant's own file. It never reads the base side:

```
$ git grep -n -e "path.extension() == Some(\"rs\")" -e "lines_changed_by_path.get(path)" \
    -e "hunk.new_range().start()" -e "old_range" $R -- src/in_diff.rs
16fb08b:src/in_diff.rs:108:        if path != "/dev/null" && path.extension() == Some("rs") {
16fb08b:src/in_diff.rs:119:        if let Some(lines_changed) = lines_changed_by_path.get(path) {
16fb08b:src/in_diff.rs:216:        let mut lineno: usize = hunk.new_range().start();
16fb08b:src/in_diff.rs:276:        let mut lineno: usize = hunk.new_range().start();
```

A hunk in a non-Rust file, in a `.rs` file that holds no mutant of the invocation, or in a deleted
file is dropped without a word. A patch with no hunks, such as a rename or a binary file, is
already tested as parsing to no lines:

```
$ git grep -n -e "fn parse_diff_with_only_moves" -e "fn parse_diff_with_binary_files" \
    -e "Flickzeug treats this as empty" $R -- src/in_diff.rs
16fb08b:src/in_diff.rs:358:    fn parse_diff_with_only_moves() {
16fb08b:src/in_diff.rs:392:    fn parse_diff_with_binary_files() {
16fb08b:src/in_diff.rs:396:        // Flickzeug treats this as empty (maybe reading it as just a preface) which is reasonable,
```

**4. The diff library already reads the base side and reverses a patch.** `flickzeug` 0.4.5 is a
direct dependency. Read in its registry source:

```
$ grep -n -e "pub fn old_range" -e "pub fn original" -e "pub fn reverse(&self) -> Diff" \
    flickzeug-0.4.5/src/patch/mod.rs; grep -n "^pub fn apply(" flickzeug-0.4.5/src/apply.rs
52:    pub fn original(&self) -> Option<&T> {
68:    pub fn reverse(&self) -> Diff<'_, T> {
345:    pub fn old_range(&self) -> HunkRange {
300:pub fn apply(base_image: &str, diff: &Diff<'_, str>) -> ApplyResult<String, ApplyError> {
```

Its parser keeps a `diff --git` entry with no hunks as a patch with no hunks
(`patch/parse.rs:153-158`). A bare `Binary files … differ` line with no `diff --git` header parses
as nothing. Not run: the plan's diff-reader test runs both shapes.

**5. A plan is computed for embedded mutants only, by position, after the baseline.** Fallback
mutants never get one. The confirm path runs the full suite when the selected tests pass:

```
$ git grep -n -e "item.plan = Some(match selector.coverage" \
    -e "Plan::FullSuite(FullSuiteReason::NoCoverage)," -e "let fallback = embedding.classic_fallback()" \
    -e "test_mutants_after_baseline(" $R -- src/schemata/mod.rs
16fb08b:src/schemata/mod.rs:1159:            item.plan = Some(match selector.coverage[item.selection] {
16fb08b:src/schemata/mod.rs:1164:                None => Plan::FullSuite(FullSuiteReason::NoCoverage),
16fb08b:src/schemata/mod.rs:1250:    let fallback = embedding.classic_fallback().cloned().collect_vec();
16fb08b:src/schemata/mod.rs:1259:        (output_dir, fallback_workers) = test_mutants_after_baseline(
16fb08b:src/schemata/mod.rs:1300:    let fallback = embedding.classic_fallback().cloned().collect_vec();

$ git grep -n -e "log.message(\"confirming with all tests\")" \
    -e "record.verdict_changed = !status.is_success()" $R -- src/schemata/run.rs
16fb08b:src/schemata/run.rs:924:        log.message("confirming with all tests")?;
16fb08b:src/schemata/run.rs:930:        record.verdict_changed = !status.is_success();
```

The front half runs in this order (`schemata/mod.rs:1-35`): plan, check, build, baseline
(`runner.baseline` at `:842`, the replay at `:910`, the timeout at `:946`), the concurrent baseline
or the jobs probe (`:1028`), the env-cleared list (`:1077`), then coverage (`:1108-1125`).

**6. A fallback mutant runs its package selection's whole suite. The killer's name reaches only
the log.** The lab runs `cargo test` and stops at the first failure of a test the baseline reported
`ok` (`lab.rs:180-212`, `:443-445`). The stopping test's name is a log line. `PhaseResult` has no
field for it:

```
$ git grep -n -e "debug!(test_name, ?elapsed, \"stopped tests after failure\")" \
    -e "\"stopped tests: {test_name} failed" $R -- src/process.rs
16fb08b:src/process.rs:104:                debug!(test_name, ?elapsed, "stopped tests after failure");
16fb08b:src/process.rs:107:                        "stopped tests: {test_name} failed; rerun this mutant with complete output: {command}"
16fb08b:src/process.rs:110:                        format!("stopped tests: {test_name} failed (see --stop-tests-on-failure)")
$ git grep -n -A9 "pub struct PhaseResult" $R -- src/outcome.rs
16fb08b:src/outcome.rs:299:pub struct PhaseResult {
16fb08b:src/outcome.rs-300-    /// What phase was this?
16fb08b:src/outcome.rs-301-    pub phase: Phase,
16fb08b:src/outcome.rs-302-    /// How long did it take?
16fb08b:src/outcome.rs-303-    pub duration: Duration,
16fb08b:src/outcome.rs-304-    /// Did it succeed?
16fb08b:src/outcome.rs-305-    pub process_status: Exit,
16fb08b:src/outcome.rs-306-    /// What command was run, as an argv list.
16fb08b:src/outcome.rs-307-    pub argv: Vec<String>,
16fb08b:src/outcome.rs-308-}
```

**7. `--baseline=skip` turns schemata off and runs without a timeout from the tests.** The classic
lab then knows no test names, so fail-fast is off. The test timeout is the 300 s fallback unless
`--timeout` is given:

```
$ git grep -n -e "else if options.baseline != BaselineStrategy::Run" -e "Some(\"--baseline=skip\")" $R -- src/schemata/mod.rs
16fb08b:src/schemata/mod.rs:242:    } else if options.baseline != BaselineStrategy::Run {
16fb08b:src/schemata/mod.rs:243:        Some("--baseline=skip")
$ git grep -n -e "BaselineStrategy::Skip => Timeouts::without_baseline" $R -- src/lab.rs
16fb08b:src/lab.rs:92:        BaselineStrategy::Skip => Timeouts::without_baseline(options),
$ git grep -n -e "const FALLBACK_TIMEOUT_SECS" -e "test: Some(test_timeout(None, options))" $R -- src/timeouts.rs
16fb08b:src/timeouts.rs:44:            test: Some(test_timeout(None, options)),
16fb08b:src/timeouts.rs:49:const FALLBACK_TIMEOUT_SECS: u64 = 300;
```

**8. Test code is classified only to skip it. No `test_support` key exists.** An excluded
`mod foo;` returns before the visitor records it, so `foo.rs` is never read:

```
$ git grep -n -e "^fn attrs_excluded" -e "attr_is_cfg_test(attr) || attr_is_test(attr)" \
    -e "if meta.path.is_ident(\"test\")" -e "trace!(\"mod excluded by attrs\")" -e "v.external_mods.push" $R -- src/visit.rs
16fb08b:src/visit.rs:743:            trace!("mod excluded by attrs");
16fb08b:src/visit.rs:773:                v.external_mods.push(ExternalModRef {
16fb08b:src/visit.rs:1110:fn attrs_excluded(attrs: &[Attribute]) -> bool {
16fb08b:src/visit.rs:1113:        .any(|attr| attr_is_cfg_test(attr) || attr_is_test(attr) || attr_is_mutants_skip(attr))
16fb08b:src/visit.rs:1129:        if meta.path.is_ident("test") {
$ git grep -n test_support $R; echo "exit:$?"
exit:1
```

**9. An env-cleared executable is recorded as an absolute path.** The schema writes
`current_exe()` and the marker reader returns it as written:

```
$ git grep -n -e "let exe = std::env::current_exe()" $R -- src/schemata/generate.rs
16fb08b:src/schemata/generate.rs:98:                let exe = std::env::current_exe().unwrap_or_default();
$ git grep -n -e "executables.insert(read_to_string(entry.path())?)" $R -- src/schemata/markers.rs
16fb08b:src/schemata/markers.rs:102:                executables.insert(read_to_string(entry.path())?);
```

**10. A string-literal scanner exists, for `.rs` paths only.** It tries each literal relative to
its file, its package and the tree root. A file walk that ignores module structure exists beside
it. So does the compile-time package set:

```
$ git grep -n -e ".filter(|l| Utf8Path::new(l).extension() == Some(\"rs\"))" -e "^pub(crate) fn named_files" $R -- src/schemata/reads.rs
16fb08b:src/schemata/reads.rs:37:pub(crate) fn named_files(
16fb08b:src/schemata/reads.rs:52:            .filter(|l| Utf8Path::new(l).extension() == Some("rs"))
$ git grep -n -e "^fn rust_sources" -e "^fn compile_time_packages" $R -- src/schemata/mod.rs
16fb08b:src/schemata/mod.rs:1706:fn compile_time_packages(metadata: &cargo_metadata::Metadata) -> HashSet<String> {
16fb08b:src/schemata/mod.rs:1749:fn rust_sources(dir: &Utf8Path, root: &Utf8Path) -> Result<Vec<(String, String)>> {
```

**11. A test binary already has an identity that survives a rebuild:** its package directory
relative to the tree root, and its file name without the hash.

```
$ git grep -n -e "^pub(crate) fn same_test_binaries" -e "Binaries are compared by package directory" $R -- src/schemata/coverage/mod.rs
16fb08b:src/schemata/coverage/mod.rs:451:/// Binaries are compared by package directory relative to the tree's root, and by
16fb08b:src/schemata/coverage/mod.rs:453:pub(crate) fn same_test_binaries(
```

**12. The fork runs no `git`, has no build script, and already depends on a line differ.**

```
$ git grep -n -F "Command::new(\"git\")" $R -- src; echo "exit:$?"
exit:1
$ git grep -n -e "^similar = " -e "^flickzeug = " $R -- Cargo.toml
16fb08b:Cargo.toml:38:flickzeug = "0.4.5"
16fb08b:Cargo.toml:54:similar = "2.1"
$ git ls-tree --name-only $R build.rs; echo "exit:$?"
exit:0
```

`git ls-tree` printed no name, so there is no `build.rs`.

**13. A `cargo install --git` build has the commit in its source directory.**

```
$ cd ~/.cargo/git/checkouts/cargo-mutants-63946d2f91cc6241/16fb08b && git rev-parse HEAD
16fb08b85a843c5da73ce7f8e5f5b6093d77ca4a
```

**14. On Kane's machine `llvm-tools` is installed and `rust-src` is not.**

```
$ rustc -vV | head -1
rustc 1.100.1 (20ddd0171 2026-11-25)
$ ls "$(rustc --print sysroot)/lib/rustlib/src/rust/library"
ls: /Users/kanebruce/.rustup/toolchains/1.100.1-aarch64-apple-darwin/lib/rustlib/src/rust/library: No such file or directory
$ ls "$(rustc --print sysroot)/lib/rustlib/aarch64-apple-darwin/bin" | grep llvm- | tr '\n' ' '
llvm-ar llvm-as llvm-cov llvm-dis llvm-link llvm-nm llvm-objcopy llvm-objdump llvm-profdata llvm-readobj llvm-size llvm-strip
```

So a rule that needs the standard library's method names cannot read them on this machine today.

**15. Probe (a): no derived impl is instrumented. A derived item's change runs full, and that
fallback fires on about two thirds of merges.** The adversarial plan review built a scratch crate on
rustc 1.100.1, with `-C instrument-coverage` added by a `RUSTC_WORKSPACE_WRAPPER` as the collector
adds it (Measured 1). It exported with and without `-skip-expansions`. Its `src/lib.rs`, in part:

```
  3 #[derive(Debug, Clone, Default, PartialEq, Hash)]
  4 pub struct Point {
  9 #[derive(Debug, Default, PartialEq)]
 10 pub enum Mode {
 11     #[default]
 16 #[derive(Serialize, Deserialize, Debug)]
 17 pub struct Wire {
 18     #[serde(rename = "x_pos")]
 20     #[serde(default)]
 24 #[derive(thiserror::Error, Debug)]
 25 pub enum Failure {
 26     #[error("bad input: {0}")]
 69     fn derived_and_generated_code_runs() {   // formats, clones, hashes, round-trips and displays all four
 92 impl std::fmt::Debug for Manual {
 93     fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
```

Every function with a region in `lib.rs`, read from each export with the review's `regions.py`
(name, count, `(line start, line end, kind)`). The skip and no-skip exports list the same 15
functions. None has a region on lines 3 to 30, and no export names a second source file or a
`Debug`, `Clone`, `Hash`, `Serialize` or `Display` function. A second build with the manual impl
names it:

```
export-skip.json, export-noskip.json (identical function sets):
_RNvCs5E6xY7Dtx4A_5probe3one 1 [(34, 34, 0), (36, 36, 0)]
_RNvCs5E6xY7Dtx4A_5probe3two 1 [(34, 34, 0), (36, 36, 0)]
_RNvCs5E6xY7Dtx4A_5probe10uses_check 1 [(53, 53, 0), (54, 54, 0), (55, 55, 0), (56, 56, 0)]
_RNvNtCs5E6xY7Dtx4A_5probe5testss_31derived_and_generated_code_runs 1 [(69, 69, 0), (70, 70, 0), (71, 71, 0), (72, 72, 0), (73, 73, 0), (74, 74, 0), (75, 75, 0), (76, 76, 0), (77, 77, 0), (78, 78, 0), (79, 79, 0), (80, 80, 0)]
derive-like: []
export2.json:
_RNvXCs5E6xY7Dtx4A_5probeNtB2_6ManualNtNtCsaHfKWZq67oM_4core3fmt5Debug3fmt 1 [(93, 93, 0), (94, 94, 0), (95, 95, 0)]
```

So neither reading of probe (a) passes. No extent overlaps a derive or helper attribute line, and
none covers a field or variant line. The standard derives, `serde` and `thiserror` were measured.
`sea-orm` and `utoipa` were not. A derive the probe did not measure runs full anyway (Part 1).

**The cost.** `derived_field_rate.py` reads rbp's last 120 merges, the population of rbp's
Measured 25. It counts the merges whose first-parent diff touches a struct or enum that carries a
derive at the base. It is kept with rbp's notes, outside both repositories:

```
$ cd jast-platform && python3 -I $NOTES/scripts/derived_field_rate.py $NOTES/caller-rule-2026-12-01/targets.json.merges
old       34 of 120   28.3%  derive or helper attribute line, rbp Measured 25 method (--no-renames, regex)
attr      34 of 120   28.3%  derive-list or helper-attribute line on a derived item
field     43 of 120   35.8%  field or variant code line on a derived item
union     53 of 120   44.2%  UNION attr or field (base-side lines only)
field+    77 of 120   64.2%  field or variant line, pure insertions inside the body included
union+    81 of 120   67.5%  UNION attr or field+ (the fork rule: inserted lines resolve at H)

union+ merges per package directory:
  apps/backend-core                  69 of 120   57.5%
  apps/yunyun                        13 of 120   10.8%
  packages/jast-format                6 of 120    5.0%
```

`union+` is the rate this fork's rule fires at. Part 2 resolves an inserted head line at H, so a
field added to a derived struct is a field change, and an added field changes a derived impl as an
edited one does. 103 of the 120 merges change a `.rs` file in `backend-core`. 69 of those 103 touch
a derived item there. The `old` row re-derives rbp's 34 of 120 by that entry's own method.

**16. Probe (b): `macro_rules!` regions land in the definition for an item, and at the call site
for an expression.** The same crate and exports. Lines 32 to 56:

```
 32 macro_rules! getter {
 34         pub fn $name() -> u32 {
 35             $value
 36         }
 40 getter!(one, 1);
 41 getter!(two, 2);
 43 macro_rules! check {
 45         assert!($x > 0)
 53 pub fn uses_check(n: u32) -> u32 {
 54     check!(n);
```

`one` and `two` each have regions on lines 34 and 36, inside the definition, and none on their
invocations at 40 and 41. The two functions share one extent.
Line 35, which holds the invocation's argument, has no region. `uses_check` has a region on line
54, the call site of `check!`. The definition's line 45 has none. So a function an item-position
invocation generates is found by the definition's extent, not by the invocation's. An
expression-position invocation lies inside its caller's extent. A changed definition reaches it
only through a rule that reads the caller's tokens, because no extent overlaps the definition.

### rbp's citations of this fork at `16fb08b`

Every other citation in rbp's design resolves at `16fb08b`. These do not:

| rbp cites | At `16fb08b` |
|---|---|
| `run.rs:894` for the uncovered-mutant message (Measured 7) | the message is at `run.rs:881`. Line 894 is the "running N of M tests" message |
| `schemata/mod.rs:905-950` for the baseline that runs the tests twice (Measured 17) | the first run, `runner.baseline`, is at `:842`. The range holds only the replay (`:910`) and the timeout (`:946`) |
| `markers.rs:97-106` as where the fork writes an env-cleared executable (Measured 24) | `markers.rs` reads it. `generate.rs:98` writes it, from `current_exe()` |
| `attr_is_cfg_test` "matches only a top-level `test` ident" for `cfg(any(test, …))` (Measured 14) | the result, false, is right. The cause is not shown: the closure does not consume `any(…)`'s list, so `parse_nested_meta` may return its error arm at `visit.rs:1132-1140`. Not run. Moot here, because rbp decision 3 drops the classifier |

`collect.rs:266-276` stops before the `--leak-dirs` branch ends at `:282`, and `copy_tree.rs:314`
is the end of `copy_tree`, which starts at `:224`. Both point at the right code.

## Approach

**The portability rule.** The fork holds nothing of any one consumer. No consumer path, package
name or trigger list appears in its code, tests or book. A consumer passes a map, a diff and its
own flags. `jast-platform` is the first consumer. orbweaver is the second.

**Three trees.** C is the tree the map was collected on. B is the base the diff starts from. H is
the tree being tested, which is the working tree. The fork never runs `git` (Measured 12):

| Needs | How the fork gets it |
|---|---|
| B's text | H's text with the diff reversed (Measured 4). A deleted file has no H text. Its whole base text is in the diff |
| C..B, which rbp decision 2 reads as `git diff C B` | the map records a hash of each line of each file it names. The fork diffs those hashes against B's lines with `similar` |
| C's commit | not needed. The fork maps from the text the map recorded, whatever commit it came from. The consumer names the commit beside the map |

**The six parts.** Each part names its rbp decisions, its interface and how it fails. Every
failure of a selection input runs every mutant of the invocation and records the input (the
`full` reason, below). A failure to read the map is a usage error, because a scoped run on a map
the fork cannot read would measure nothing.

| Part | rbp decisions | Interface | Fails |
|---|---|---|---|
| 1. Write the map, after two compiled probes | 1, and the probe in 2 | `mutants.out/coverage.json`, version 1 | a run that collects no coverage writes no map. A run cut short writes no map. A failed write ends the run with an error |
| 2. Read both sides of the diff and resolve it | 2, 3 | `--base-coverage <FILE>`, with `--in-diff` | full, with the unresolved input |
| 3. Resolve macro invocations by extent, after a compiled probe | 3 | the `macro` mark | full when the probe finds no extent in the tree |
| 4. Resolve non-Rust paths through string literals | 8 | the `literal` mark | full when a changed file in a mapped package is named by no literal |
| 5. Record why each mutant was selected | 5 | `selection.reason`, `selection_reason` and `scope` in `schemata.json`. `selection_reason` in `--list --json` | none: the record is written for every selected mutant |
| 6. Shrink the front half of a scoped run | 17 | `scope.front_half` in `schemata.json` | steps (a) and (c) fall back to today's step. Step (d) is not built if its probe fails. A narrowed or lazy baseline that fails refuses the run, as a red baseline does |

### Part 1: the map

rbp decision 1 sets the content. This fork differs in four places, each for a measured reason:

| rbp decision 1 says | This fork | Why |
|---|---|---|
| each source file's content hash at C | a hash of each line of each file the map names | the fork maps C to B from the map alone (Approach, Three trees). A file hash cannot map a line |
| the tree's commit | not recorded | the fork does not read it. The consumer names the commit beside the map |
| the fork's commit and version | both. The commit comes from a build script that runs `git rev-parse HEAD`. It is `null` when the source has no `.git` | a `cargo install --git` build has `.git` (Measured 13). A crates.io build has not |
| a mutant's name | its file, span and description, matched by position | rbp's Measured 16: an ordinal binds the wrong plan when an equal mutant is added above |

The map also records the cargo-mutants arguments that shape the population and the tests. It
records the hash of the configuration file the run loaded. A scoped run whose arguments, configuration or
version differ from the map's runs full.

**Two compiled probes come first** (plan Tasks 1 and 2), because their results select a branch of
the resolution rules:

| Probe | Records | Passes when | If it does not pass |
|---|---|---|---|
| (a) derives | where the coverage extents of a `#[derive]`-generated impl land, for the standard derives, `serde`, `thiserror`, `sea-orm` and `utoipa`, each with a helper attribute | an extent overlaps the `derive` attribute's line and the helper attribute's line | a changed derive or helper attribute on an item that exists at B runs full. That is permanent (rbp decisions 2 and 3) |
| (a), second reading | whether those extents also cover the item's field and variant lines | they do | a changed field or variant line on a derived item runs full (rbp Open question 12) |
| (b) `macro_rules!` | where the extents of a function a `macro_rules!` invocation generates land | an extent overlaps the invocation | if the extents land in the definition, a changed invocation marks every function of that definition. If they land nowhere in the tree, a changed invocation or definition runs full |

The probes run in a scratch crate outside the repository, under the same `llvm-cov export` flags
the collector uses (Measured 1). Their output goes into this section as Measured 15 and 16 when
they run. The plan writes every branch's tests. The executor implements the branch the probe
selects and records the choice in a `const` whose doc comment cites the Measured entry.

A derive's rule applies only to the derive paths the probe measured. A derive the probe did not
measure runs full when its line changes. A consumer that uses another derive gets the safe answer
until a probe adds it.

### Part 2: the diff reader and the resolution rules

The reader keeps every file the diff names, Rust or not, with its base-side changed lines and its
head-side inserted lines. A patch with no hunks marks its whole file. A `.rs` patch with no hunks
runs full, because its base text is unknown.

The resolution rules are rbp decision 3 and the displacement, caller, lag and package parts of rbp
decision 2. The plan holds one test per rule. Four points are this fork's own:

- **A line in no item marks nothing.** A plain comment between items is the only such line.
  Attributes and doc comments belong to their item (rbp decision 3).
- **Every deleted base line resolves at B. Every inserted head line resolves at H, then maps to
  B by its path.** A replaced line takes both. A whole new item marks nothing except through
  the displacement shapes.
- **A method name's ambiguity is read from the dependencies' and the standard library's source.**
  A word-bounded `fn <name>` in any dependency's source, or in `rust-src`, makes the name
  ambiguous. Without `rust-src` every method call is ambiguous. The run says so once
  (Measured 14). An ambiguous call marks nothing, which rbp decision 2 accepts as covered by the
  coverage rule.
- **A derive helper attribute is any attribute on a derived item, its fields or its variants that
  is not one of the compiler's built-in attributes.** `serde`, `default`, `error`, `sea_orm` and
  `schema` are helpers by this rule. So is any other derive's helper.

### Part 3: macros

A changed `macro_rules!` item resolves to every invocation of it. A changed item-position
invocation resolves to the function extents that overlap it at C, mapped to B. Probe (b) decides
which branch the code takes (Part 1 table).

### Part 4: non-Rust files

rbp decision 8. The fork generalizes its literal scanner (Measured 10) from `.rs` candidates to
every changed path, and to a directory that holds one. It keeps the scanner's three bases. A
literal resolves to the item that holds it. A changed file in a mapped package's directory that no
literal names runs full. A changed file outside every package that no literal names marks nothing.

### Part 5: selection reasons

rbp decision 5. The values are in Interfaces. A full run records its input once at the top of
`scope`. Every mutant's reason is `full` with that input.

### Part 6: the front half

rbp decision 17, steps (a) to (d), in that order.

| Step | What the scoped run does | Falls back to today when |
|---|---|---|
| (a) | takes `concurrent_baseline_passed`, `test_jobs` and the env-cleared list from the map. It skips the concurrent baseline and the jobs probe. An env-cleared executable that appears during the mutants and that the map does not hold sends every missed mutant to the classic path before it is reported. The map lists env-cleared paths relative to the scratch target directory, so they compare across runs (Measured 9) | the map's verdict is `null` |
| (b) | baselines the selected mutants' plan tests, captured and replayed as today. A kill by a test outside that set counts only after the test passes once unmutated. That run happens on the test's first kill and is kept for the run. The timeout reads the larger of this baseline's seconds and the map's | never. With no plan test, the baseline captures the test commands and runs no test. The lazy baseline proves every killer |
| (c) | collects coverage for the changed, new and marked tests only. A mutant's plan is its plan at C plus those tests that execute it now. A mutant with no plan at C and no collected test runs the full suite | collection fails. Then every selected mutant runs the full suite, as `NoCoverage` does today |
| (d) | seeds the scratch build from a dependency build kept across runs | its probe (plan Task 19) shows less gain than its stale-cache risk. Then the step is not built |

## Interfaces / contracts

**`--base-coverage <FILE>`.** Requires `--in-diff`. Reads a map. Refuses with exit 1 a map it
cannot read or whose `version` is not 1, naming both versions. Otherwise it replaces the
`--in-diff` filter with the selection below. With `--list` it prints the selection. With
`--list --json` each entry gains `selection_reason`. It adds no configuration key.

**`mutants.out/coverage.json`**, written atomically at the end of every run that collected
coverage:

| Field | Holds |
|---|---|
| `version` | `1` |
| `cargo_mutants_version`, `cargo_mutants_commit` | the version string, and the commit or `null` |
| `arguments` | the arguments that shape the population and the tests, in order |
| `config_hash` | FNV-1a 64 of the configuration file the run loaded, or `null` |
| `machine` | `os`, `arch`, `logical_cpus` |
| `baseline_test_seconds`, `test_timeout_seconds`, `test_jobs`, `concurrent_baseline_passed` | from the run |
| `env_cleared_executables` | paths relative to the scratch target directory |
| `outcomes` | counts of caught, missed, timeout, unviable and success |
| `files` | for each file the map names, `lines`: one 16-digit hex FNV-1a 64 per line, without its line ending |
| `selections[]` | `key` (the `cargo test` argv), `tests[]` (`package_dir`, `target`, `name`, `seconds`, `result`), `functions[]` (`name`, `extents[]` of `file` and `span`, `path` or `null`, `tests[]` as indexes) |
| `mutants[]` | `file`, `span`, `description`, `selection` index, `plan`: `{"tests": [..]}`, `"all"` or `"none"` |

A fallback mutant's plan is the test that first failed for it. A kill in the confirm path adds its
killer to the plan. A function's `path` is `<file>: <path in file>`, such as
`src/shapes.rs: <Square as Shape>::sides`, or `null` for a function with no `syn` item.

**Selection reasons.** `schemata.json` → `mutant_tests[].selection.reason` for an embedded
mutant, `fallback_mutants[].selection_reason` for a fallback mutant, and `selection_reason` in
`--list --json`:

| `kind` | Other fields | Meaning |
|---|---|---|
| `in_diff` | | the mutant is on a line the diff changed |
| `changed_since_map` | | the mutant is on a line that differs between C and B |
| `test` | `test`, `item`, `because` | a test in the mutant's plan executed `item`, which the diff marked. `because` is `changed`, `names`, `module`, `calls`, `macro`, `derive` or `literal` |
| `displaced` | `shape` (1 to 4), `target`, `test` | a new item takes over `target`, and `test` executed it |
| `full` | `input` | the run selected every mutant, because of `input` |

**Full inputs**, each with the file, line or item it concerns: `version_differs`,
`arguments_differ`, `config_differs`, `base_text`, `parse`, `lagged_span`, `mutant_not_in_map`,
`changed_derive`, `changed_helper_attribute`, `derived_field`, `new_drop_impl`, `item_macro`,
`unnamed_package_file`, `compile_time_package`.

**`schemata.json` → `scope`**: the map path, the mode (`scoped` or `full`), the full input if
any, the count of selected mutants by reason kind, whether method callers were resolved, and
`front_half`: which of steps (a) to (d) ran and their seconds.

**The 3-question gate** for `--base-coverage`:

| Question | Answer |
|---|---|
| The second implementation that justifies it | it serves `jast-platform` and orbweaver (Kane, 2026-12-01). Without a map the mode is today's `--in-diff` |
| The deletion criterion | long-lived. It is a selection mode, not a rollout flag |
| Throwaway prototype? | no |

## Acceptance criteria

1. Every test the plan names exists, was watched failing first, and passes. The tests that need
   `llvm-tools` say `SKIPPED` without it. They fail in CI.
2. The two probes' output is in `## Measured` as entries 15 and 16, with the branch each selected.
   The code holds only that branch, in a `const` whose doc cites the entry.
3. `cargo fmt --all --check`, `cargo clippy --all-targets --all-features -- -D warnings` and
   `cargo nextest run --all-features` pass. `cargo mutants --in-diff` over the branch's diff, with
   the arguments of the fork's CI job, ends with no missed mutant, or each miss is answered in
   `impl.md`.
4. `NEWS.md` and the book describe `--base-coverage`, `coverage.json` and the reasons.
5. The fork's version is `27.1.0+omnith.4`, and `jast-platform` can pin the merge commit.

`jast-platform`'s own acceptance criteria, such as the #516 selection and the before and after
gate times, run in its item against the pinned rev.

## Out of scope

| Item | Why not now | What brings it back |
|---|---|---|
| Folding struct-field and `impl Trait` fallback mutants into the schema | rbp's Out of scope and its Open question 6 | `jast-platform` measures its gain after this item |
| A consumer's triggers, map transport and per-invocation decision | rbp decisions 6, 7, 9 and 10 are `jast-platform`'s | never in this fork |
| A new `Drop` impl, a new by-value method beside an `&self` one, an impl for `&T` or a smart pointer, and dispatch from outside the workspace | rbp decision 2's residual risk. A new `Drop` impl for an existing type runs full. The rest are not detected | a full run on the main branch that finds a survivor one of them caused |
| A cross-version map | the map records the version. Another version runs full | a consumer that cannot afford a full run after each fork bump |

## Open questions

1. **`rust-src` on the gate machines.** The method-caller rule needs the standard library's method
   names, and `rust-src` is not installed on Kane's machine (Measured 14). Without it, every
   method call is ambiguous and marks nothing, which rbp decision 2 accepts. **Recommendation:**
   install `rust-src` wherever `jast-platform` runs the gate, as `llvm-tools` already is.
2. **rbp decision 9's file-hash check.** The map holds line hashes. The fork maps from them
   (Part 1). The check no longer guards a selection. The map holds no file hash for it to
   compare. **Recommendation:** drop the check from rbp decision 9. Keep the commit in the
   asset name, which the consumer already writes.
3. **A change to a derived item runs full on about two thirds of merges.** Probe (a) found no
   derived coverage at all (Measured 15). So a changed derive, helper attribute, field or variant
   on a derived item runs full. That fires on 81 of rbp's last 120 merges, and on 69 of the 103
   that change `backend-core`. **This question said the rate was above 28% and recommended
   accepting it unmeasured. The first half was right. The second was wrong:** at this rate the
   scoped gate runs full on most pull requests, which changes the item's value. Kane decides.

   | Option | Cost |
   |---|---|
   | Accept the full fallback | the scoped run helps on about one merge in three |
   | A type-name rule: a change to derived `T` marks every function whose tokens name `T`, and the tests that executed them at C | unmeasured. It misses a derived impl reached without naming `T`: an inferred binding, a generic, a `?` conversion |
   | Stop the item | the gate stays a full run on every pull request |

   **Recommendation:** measure the type-name rule's selection over rbp's 25 `core` replays before
   choosing. The replay scripts exist. The full fallback removes about two thirds of the item's
   reach.
4. **Step (d)'s configuration key.** If its probe passes, the dependency cache needs a place on
   disk that outlives a run. That is a new key, and the design adds none today.
   **Recommendation:** decide after the probe, with the probe's output in front of you.

## Dependencies

None in this repository. `jast-platform`'s `mutation-gate-scope` waits on this item's merge for
its `merge-gate` tasks.
