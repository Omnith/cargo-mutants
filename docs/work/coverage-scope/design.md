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

A maintainer passes a coverage map from a full run on the main branch, and the diff from the map's
tree to the branch's head. The fork selects the mutants the diff can affect. A change to test-only
code selects the mutants that its own test target's tests executed. Any other change in a Rust file
selects every mutant of the file's package and of the packages that depend on it, and every mutant
their tests executed. A line that holds only a comment selects nothing. It records why it selected
each mutant. When it cannot place a change, or the diff does not start at the map's tree, it runs
every mutant and says which input. A scoped run also skips the parts of the front half that the map
already answers. **This outcome said every mutant whose tests executed a changed or deleted line.
That was wrong:** a line outside a function body, such as a new impl, is executed by no test, and
its effect reaches tests that never ran it (decision of 2026-12-03). **It then sent every change
outside a body to the package rule. That was wrong for test-only code:** a test-only change reaches
only its own test target (the second decision of 2026-12-03). **It then let a test added select
nothing, and let an item that only its name reaches select only the code that names it. That was
wrong:** each such rule needed a list of the channels a change can reach past its item, and five
reviews kept finding entries missing from the list (the decision of 2026-12-04). **It then let an
edit wholly inside a production function's body select only the mutants whose tests executed the
function. That was wrong:** a mutant elsewhere can change control flow so that a test reaches the
edited function, and the map records only the run without the mutant (the decision of
2026-12-07).

## Measured

Entries 1 to 18 are dated 2026-12-01, entries 19 to 21 2026-12-02, entries 22 to 25 2026-12-03,
entry 26 and entry 25's restatement 2026-12-04, and entries 28 to 30 2026-12-07. Entry 27 is
reserved for plan Task 37's measurement. Entries 1 to 14 were read at `16fb08b` in
`~/repos/cargo-mutants-wt-cvs`, which is the rev `jast-platform` pins. `R=16fb08b`. Entries 15 to
17 ran outside the fork. Entries 15 to 19 measured inputs to rules that the decision of 2026-12-03
deletes. They stay as the record of why those rules existed.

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

**15. Probe (a): no derived impl is instrumented. A full fallback for a change to a derived item
would fire on about two thirds of merges.** The adversarial plan review built a scratch crate on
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
`sea-orm` and `utoipa` were not. The type-name rule does not read a derive's coverage, so they need
no probe (Part 2).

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

`union+` is the rate a derive fallback would fire at. Part 2 resolves an inserted head line at H, so a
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

**17. The type-name rule costs less than half the derive fallback over rbp's 25 `core` replays.
Its derive trigger runs none of them full. The replay models no map lag.** Measured 2026-12-01
by `typename_rule.py`, kept with rbp's notes. It
replays the derive rules over the 25 runs of rbp's Measured 25. The full run's logs give a lower
bound on which tests executed a production function:

```
$ cd jast-platform && python3 -I $NOTES/scripts/typename_rule.py $NOTES $NOTES/caller-rule-2026-12-01
full invocation: 4458 mutants, 5310 s
rule (iii) over 25 runs: selected median 590, max 1768; worker seconds median 752, max 2481; full runs 0; runs at or above 90% of full seconds 0
rule (F) over 25 runs: selected median 4458, max 4458; worker seconds median 5310, max 5310; full runs 16; runs at or above 90% of full seconds 16
rule (T) over 25 runs: selected median 1153, max 2709; worker seconds median 1757, max 3766; full runs 0; runs at or above 90% of full seconds 0
rule (Tr) over 25 runs: selected median 1023, max 2423; worker seconds median 1618, max 3354; full runs 0; runs at or above 90% of full seconds 0
runs the derive trigger fires on: 16 of 25; runs where (iii-T) > (iii): 15; runs where (iii-Tr) > (iii): 14
```

Summed over the 25 runs from the per-run lines of `typename-rule.txt`:

| Rule | Worker seconds | Full runs from the derive trigger |
|---|---|---|
| (iii): rbp's rule with no derive handling | 22,268 | 0 |
| (F): the derive fallback (Measured 15) | 91,391 | 16 of 25 |
| (T): the type-name rule, every definition of a name | 45,292 | 0 |
| **(Tr): the type-name rule, names resolved (adopted)** | **37,343** | **0** |

**This entry said the rule runs none of the 25 full. That was wrong as a claim about the fork.**
The replay counts only the derive trigger. It does not model `lagged_span`: a marked function or
test whose span changed between C and B runs full in the fork. The type-name rule marks more
functions than (iii), so more runs can lag. `lag_span.py` counts changed functions, not marks, so
it cannot re-derive this. rbp's item measures it on its first scoped runs.

The replay counts two things that Part 2 now states, and that the first version of Part 2 left
out. `self` and `Self` inside `impl X` name `X`, so every function of an impl of `X` names it
(`typename_rule.py:18`, `:273-276`). An inserted line among a type's outer attributes is a change
to the type.

#516 is 654 mutants and 493 s under both (iii) and (Tr). A function that names a T\* type only
inside a macro's arguments is one that a rule walking only parsed types and paths would drop:

```
$ python3 -I $NOTES/scripts/typename_macro_tokens.py $NOTES/caller-rule-2026-12-01 | tail -1
all runs: fns naming T* 7629, only inside macro arguments 90
```

`typename_hunt.py` and `typename_macro_items.py` hunted the shapes that reach a derived type
without naming it. They were not re-run for this entry. Summed from the hunt's six chunk outputs,
`typename-hunt-0.txt` to `-5.txt`, over 97 merge-package rows with a derived-item hit:

| Category | What it is | Merges | Disposal |
|---|---|---|---|
| `alias` | a `type` alias whose right side names T\* | 20 | Part 2, rule 1 |
| `const` | a `const` or `static` whose declared type names T\* | 15 | Part 2, rule 3 |
| `infer` | a function that deserializes with no turbofish, in a file that names T\*, and names none itself | 65 | the field-assignment shape: Part 2, rule 3. The rest stays unmarked, with 0 residual tests (Measured 18) |
| `entity` | a `sea-orm` entity, whose generated companions code names instead | 8 | Part 2, rule 4 |
| `rename` | a `use … as` rename of a T\* type | 4 | Part 2, aliases |
| `flatten` | a `#[serde(flatten)]` field of a T\* type | 2 | covered: the field's type is walked, so its holder joins T\* |
| `vglob` | a glob `use` of a T\* enum's variants | 1 | Part 2, rule 3 |

**This entry said the hunt found three holes. That was wrong:** it found seven categories, and
four of them had no stated disposal.

Selection width came from test fixtures that bundle the changed type, such as rbp's `Rig`,
`Harness` and in-memory adapters. It did not come from types that many functions name.

**18. Inference into a derived type leaves no residual test over rbp's 120 merges. Marking every
inference site costs a quarter more worker time, and makes #516 4.9 times longer.** Measured
2026-12-01 by four scripts kept with rbp's notes, over the 193 `infer` hits of Measured 17's hunt:

```
$ cd jast-platform && O=$NOTES/caller-rule-2026-12-01
$ python3 -I $NOTES/scripts/infer_sites.py $O/infer-sites.json $O/typename-hunt-*.txt | tail -1
hits 193; distinct (path, fn) 23; context groups 29
$ python3 -I $NOTES/scripts/infer_hole.py $NOTES $O/infer-hole-<n>.json $O/typename-hunt-*.txt   # four chunks, n = 0 to 3
$ python3 -I $NOTES/scripts/infer_summary.py $O/infer-hole-*.json
merge-package rows 66 (65 merges); hits 193; core rows 60
hits by target kind: {'value': 52, 'nonserde': 34, 'named': 35, 'param': 30, 'field': 6, 'generic': 36}
unresolved target evidence: 0
hits with a residual test: 0; residual (merge, test) pairs 0; distinct tests 0; lost (merge, mutant) pairs 0; distinct mutants 0
$ python3 -I $NOTES/scripts/infer_cost.py $NOTES $O $O/infer-cost.json | tail -4
full invocation: 4458 mutants, 5310 s
(Tr) over 25 runs: selected median 1023, sum 27405, max 2423; worker seconds median 1618, sum 37343, max 3354
(TrI) over 25 runs: selected median 1432, sum 35623, max 3020; worker seconds median 1914, sum 46930, max 4123
added by the extension: mutants median 162, sum 8218; worker seconds median 153, sum 9587; runs where it adds any: 16 of 25
$ grep '^#516' $O/infer-cost.txt
#516 (first-parent, in-diff) (iii-Tr)   654   493s | (iii-Tr+infer)  1800  2417s | added  1146 mutants  1924s | fns +172 tests + 339
```

The produced types were `serde_json::Value`, a `from_str` that is not serde's, a type the function
spells, a generic `DeserializeOwned` helper whose every caller spells the type or fills a
container literal, a `Build::new` parameter that container closure covers, and a field assignment.
(TrI) marks every function holding a deserialize, `.parse(`, `.into(`, `.collect(` or
`::default(` call with no turbofish, in a file that names T\*.

**One real shape exists: a test assigns an unturbofished deserialize into a field.** rbp's
`domain/portal.rs` at `1cfa491d^1:819`, in
`the_profile_names_each_app_of_the_acting_org_and_a_bad_name_is_no_name`:

```
    let mut u = sample_user();
    u.organisations[0] = serde_json::from_str(&format!(
```

It is covered today only because the helper `sample_user() -> PortalUser` names a T\* type.
Part 2's rule 3 marks the shape itself.

**19. Probe (c): `rust-src` passes both steps, read from the component's own archive. The caller
rule can resolve about five in six of rbp's method names with it, and none without it.**
Measured 2026-12-02 on Kane's machine. The sysroot still has no library, as Measured 14 found.
Only one toolchain is installed:

```
$ rustc -vV | head -1
rustc 1.100.1 (20ddd0171 2026-11-25)
$ ls -d "$(rustc --print sysroot)/lib/rustlib/src/rust/library"; echo "exit:$?"
ls: /Users/kanebruce/.rustup/toolchains/1.100.1-aarch64-apple-darwin/lib/rustlib/src/rust/library: No such file or directory
exit:1
$ ls /Users/kanebruce/.rustup/toolchains/
1.100.1-aarch64-apple-darwin/
```

The toolchain was not changed. Steps 2 and 3 read the archive that `rustup component add rust-src`
installs for this toolchain, as data in a scratch directory. The channel manifest names it, and its
commit is the active rustc's:

```
$ curl -sS -A jast-rbp-dependency-check -O https://static.rust-lang.org/dist/channel-rust-1.100.1.toml
$ grep -A9 '^\[pkg.rust-src\]' channel-rust-1.100.1.toml | grep -e version -e xz_
version = "1.100.1 (20ddd0171 2026-11-25)"
xz_url = "https://static.rust-lang.org/dist/2026-11-27/rust-src-1.100.1.tar.xz"
xz_hash = "7fa2b6310c255785f6567c5745b38a7c75070703f777d0c8c53a867019b31128"
$ shasum -a 256 rust-src-1.100.1.tar.xz
7fa2b6310c255785f6567c5745b38a7c75070703f777d0c8c53a867019b31128  rust-src-1.100.1.tar.xz
$ L=<extracted>/rust-src-1.100.1/rust-src/lib/rustlib/src/rust/library
```

Step 2, the scan's own word-bounded `fn <name>`, counts files:

```
$ for name in len write push; do printf '%s ' "$name"; grep -rlwE --include='*.rs' "fn $name" "$L" | wc -l; done
len      104
write      136
push       20
```

Step 3 ran the plan's script (Task 1, Step 3) over `jast-platform`'s `apps/backend-core/src` at
`3837b261`. A second run of the same script printed what the `std` exclusion removes:

```
$ python3 -I - "$L" ~/repos/om-jastusa/remote-build-platform-v2/apps/backend-core/src <<'EOF' ...
2879 of 3404 names: defined once, not in std
56027 std names; 2966 package names defined once; 87 of those also in std
```

So `std` removes 87 of the 2966 names the package defines once. That is about 3%. Without the
library, every method call is ambiguous, so the rule resolves 0 of them. The count includes test
function names, because the script reads every `fn`.

**What this proves and what it does not.** The archive is the file set the component installs. It
is not the component installed. The scan reads the sysroot path, so `jast-platform` runs Steps 1
to 3 again on its gate machine after it installs the component.

**20. A verbose `cargo test` log prints no test binary's source path. Cargo's JSON artifact
messages carry it, for a fresh binary too.** Measured 2026-12-02 on cargo 1.100.1, in a scratch copy
of `testdata/schemata`. The baseline and the coverage listing run `cargo test --verbose`. Verbose
cargo prints each test binary's command, and only concise cargo prints `Running unittests <path>`:

```
$ cargo test --verbose 2>&1 | grep -E 'Running|Doc-tests' | cut -c1-90
     Running `rustc --crate-name cargo_mutants_testdata_schemata --edition=2024 src/lib.rs
     Running `rustc --crate-name cargo_mutants_testdata_schemata --edition=2024 src/lib.rs
     Running `rustc --crate-name ignored_only --edition=2024 tests/ignored_only.rs --error-f
     Running `/…/target/debug/build/cargo-mutants-testdata-schemata/b17813f2b28db5e9/out/carg
     Running `/…/target/debug/build/cargo-mutants-testdata-schemata/958415ecdc768db3/out/igno
   Doc-tests cargo_mutants_testdata_schemata
```

The `rustc` lines name the source, but a fresh crate prints none. Both runs also pass
`--message-format=json`, and each test artifact message names the executable and the target's
source, with `"fresh": true` as well:

```
$ cargo test --no-run --message-format=json | <print fresh, target, kind, src_path, executable>
True ignored_only ['test'] /…/schemata/tests/ignored_only.rs ignored_only-958415ecdc768db3
True cargo_mutants_testdata_schemata ['lib'] /…/schemata/src/lib.rs cargo_mutants_testdata_schemata-b17813f2b28db5e9
```

So a test binary's source path is read from the artifact messages, keyed by the executable's file
name with its hash. A library's and a binary's unit tests share a name and differ in hash.
`replay::test_binary_sources` reads it.

**21. Probe (d): seeding the scratch build from a kept dependency build saves about 1.5% of a
scoped run's front half. Step (d) is not built.** Measured 2026-12-02 on Kane's machine, at
`279b4e6`, with that commit's debug binary run by path. The tree is a `git archive` copy of the
same commit, so no `target/` came with it. Another session's mutation gate ran throughout. Every
command ran with `CARGO_BUILD_JOBS=4` and `RUST_TEST_THREADS=2`.

The map came from a full run over `src/span.rs`. The scoped runs then took a one-line diff that
turns `l.column + 1` into `1 + l.column` in `From<proc_macro2::LineColumn>`:

```
$ cargo-mutants mutants --test-selection=coverage --file src/span.rs -d $COPY
73 mutants tested in 60m: 66 caught, 7 unviable
$ cargo-mutants mutants --file src/span.rs --in-diff span.diff --base-coverage coverage.json \
    [--leak-dirs] -d $COPY
66 mutants tested in 21m: 65 caught, 1 unviable
```

The first map run failed its replayed baseline and wrote no map. `proc_macro_tree_is_well_tested`
failed on `component download failed for rust-src: could not rename 'downloaded' file`: another
process installed `rust-src` into the same toolchain at that moment. The second run wrote it.

The front half is `wall_seconds` less `mutant_tests_wall_seconds` and `fallback_wall_seconds`, from
`schemata.json`. The two scoped runs are the same command. Run S1 also leaked its dirs:

| Run | Front half | `check_passes[].seconds` | Build | Baseline | Direct baseline | Collection, its build | Load after (1, 5, 15 min) |
|---|---|---|---|---|---|---|---|
| map | 3605 | 16.3, 8.3 | 2.2 | 500.1 | 575.4 | 299.6, 8.6 | 16.50, 26.86, 27.17 |
| S1 | 856.3 | 18.0, 7.3 | 2.2 | 302.9 | 301.5 | 223.3, 8.2 | 8.01, 11.53, 14.40 |
| S2 | 873.1 | 14.9, 6.7 | 2.1 | 318.7 | 302.1 | 227.2, 17.7 | 9.38, 10.74, 10.47 |

The map run's front half also held the jobs probe, 2198 s. A scoped run skips it (step (a)).

Only the first check pass compiles dependencies. S1's `schemata-build-1.log` holds 153 `Compiling`
lines. The coverage copy's `schemata-coverage-list.log` holds 1, because the fork already seeds
that copy from the baseline build.

**A scoped run cannot be seeded by hand.** The fork sets `CARGO_TARGET_DIR` to each build dir's
own `target/` (`cargo.rs:341`). `--copy-target` is a shaping argument, and a
`copy_target` key changes `config_hash`, so either makes the scoped run full. So the probe timed the
check pass's own command in copies of S1's leaked build dir. Each copy's sources have an mtime of
now, as `copy_tree` gives them. A seeded copy's `target/` is S1's, copied with its mtimes and
without `incremental/`, as `copy_target_dir` copies it:

```
$ CARGO_TARGET_DIR=$D/target cargo test --no-run --profile=mutants \
    --package=cargo-mutants@27.1.0+omnith.3 --manifest-path $D/Cargo.toml
cold1   compiling=153  Finished `mutants` profile [unoptimized] target(s) in 21.54s  load=7.73 10.08 10.24
seeded1 compiling=1    Finished `mutants` profile [unoptimized] target(s) in 8.55s   load=7.39 9.93 10.19
cold2   compiling=153  Finished `mutants` profile [unoptimized] target(s) in 21.31s  load=7.40 9.77 10.12
seeded2 compiling=1    Finished `mutants` profile [unoptimized] target(s) in 8.62s   load=7.66 9.75 10.11
```

Seeding saves 12.8 s of a 21.4 s build, without counting the 405 MB copy of the seed. Against S1
and S2's front half that is 1.5%, and the threshold was 25%. The front half is the baselines and
the coverage run: 96% of S1's is the two baselines and the collection's tests. **So step (d) is
not built, and Open question 4 needs no key.** Re-entry criterion: a consumer whose scoped front
half is mostly its dependency build, measured the same way.

**22. The adversarial review's probes select nothing, or the wrong thing, at `abf4e31`.** Measured
2026-12-03 to verify the findings before the decision folds them. The probes were the first
version of the plan's regression tests, written against the helpers the tree already has. Their
selection rows are now plan Task 26's tests, and Measured 26 runs them again. They ran in a `git archive`
copy of `abf4e31` with its own target dir, with `assert_eq!` replaced by a macro that prints both
sides, so every row reports:

```
$ git archive abf4e31 | tar -x -C $COPY    # then add the probes' tests
$ CARGO_TARGET_DIR=$COPY/target cargo test --bin cargo-mutants -q -- --nocapture \
    scope::select::test::a_change_outside scope::select::test::a_none_plan_mutant_beside \
    scope::select::test::a_changed_file_no_crate scope::select::test::a_body_edit_of \
    scope::resolve::test::a_changed_line_marks 2>&1 | grep CHECK
CHECK [p11: a macro invocation inside an impl] left=[None, None, None]
CHECK [p1b: a new invocation of a tree macro that emits an impl] left=[None, None, None]
CHECK [p3: a new impl of a trait the type already implements] left=[Some("test p::tests::t0 src/lib.rs: a"), Some("test p::tests::t0 src/lib.rs: a"), Some("test p::tests::t1 src/lib.rs: b")]
CHECK [p4: a new impl for a foreign type] left=[None, None, None]
CHECK [p8: a trait import retargeted through `as _` and a glob] left=[None, None, None]
CHECK [replace W<u8>::get -> u8 with 0] left=[None]
CHECK [replace + with - in twice] left=[None]
CHECK [fixtures/a.json] left=None
CHECK [apps/core/data/b.json] left=Some("unnamed_package_file")
CHECK [deep/src/imp.rs] left=None
CHECK [Cargo.lock] left=Some("build_input")
CHECK left=[None, None, None] | right=[Some("package . outside_body"), Some("package . outside_body"), None]
CHECK left=[None, None, None] | right=[Some("package util outside_body"), Some("package util outside_body"), None]
CHECK left=[Some("full lagged_span")] | right=[Some("package . unknown_function"), …]
CHECK [n + 3] left={"src/lib.rs: k"}
CHECK [twice!(m)] left={"src/lib.rs: f"}
CHECK [            L↵] left={"src/lib.rs: g::<L as Default>::default"}
CHECK [pub fn h() -> u32 {] left={"src/lib.rs: h"}
CHECK [// a note] left={}
CHECK left={"build.rs: main"}
```

`left` is what the tree selected. `p11`, `p1b`, `p4`, `p8`, `s2`, `s3`, `p6` and `p10` each
selected nothing for the mutants at stake. The two `None` rows of the package test show a new item
in a package marking nothing, in the package and in its dependent. **`p3` did not reproduce in
this probe's form.** Its new impl shares the path `<Money as Sub>` with the existing one, so the
module rule marked every function of the one file. The reviewer's `p3` held its consumer in
another file. The test keeps the row: under the package rule it holds either way. The last six
lines are the old marks for the classification test's rows. They show the old rules naming
functions where the body rule now takes the package rule, which is the decision, not a further
hole.

**23. Each of rbp's last 20 merged code pull requests changed a file outside every package.**
Measured 2026-12-03 on `jast-platform` at `8f7deccb`. A code merge is a first-parent merge whose
diff changes a `.rs` file. The package directories are the `members` of rbp's root `Cargo.toml`.
The build inputs are left out, because they run full under either design:

```
$ members='^(apps/desktop-helper|packages/jast-format|packages/jast-format-codegen|apps/backend-core|packages/dedup-measure|apps/yunyun|packages/yunyun-codegen|packages/secret|packages/artifact-key|packages/cdn-origin|apps/cdn-origin-worker)/'
$ n=0; for m in $(git log --first-parent --merges --format=%h origin/main -200); do
    files=$(git diff --no-renames --name-only "$m^1" "$m")
    echo "$files" | grep -q '\.rs$' || continue
    n=$((n+1)); [ $n -gt 20 ] && break
    outside=$(echo "$files" | grep -v -E "$members" | grep -v -E '^(Cargo.lock|Cargo.toml|rust-toolchain.*|\.cargo/config.*)$')
    printf '%s rs=%s outside=%s %s\n' "$m" "$(echo "$files" | grep -c '\.rs$')" \
      "$(echo "$outside" | grep -c .)" "$(echo "$outside" | grep . | cut -d/ -f1-2 | sort -u | tr '\n' ' ' | cut -c1-80)"
  done
a26950a5 rs=21 outside=8  contracts/openapi.yaml deny.toml docs/work infra/otelcol scripts/mutants-invocat…
aaad2578 rs=13 outside=20 .cargo/mutants.toml .claude/skills .github/workflows AGENTS.md docs/work infra/t…
57bc9f2b rs=55 outside=11 AGENTS.md contracts/metadata-schema.toml contracts/openapi.yaml docs/work infra/…
af30a440 rs=16 outside=6  docs/deploy.md docs/work scripts/mutants-invocations.sh
3837b261 rs=6  outside=6  .github/workflows docs/work infra/otelcol scripts/check-shipping.sh scripts/muta…
41e2ceae rs=4  outside=3  contracts/openapi.yaml docs/work scripts/mutants-invocations.sh
94ec3c82 rs=51 outside=1  scripts/mutants-invocations.sh
9685e407 rs=6  outside=1  contracts/openapi.yaml
915e4b39 rs=2  outside=5  docs/work scripts/mutants-invocations.sh
7411c4ba rs=19 outside=12 docs/deploy.md docs/work infra/otelcol infra/ploi Justfile scripts/mutants-invoc…
b51e0407 rs=27 outside=8  docs/deploy.md docs/work infra/otelcol Justfile scripts/mutants-invocations.sh
26687be7 rs=1  outside=2  docs/work
f66c16a6 rs=45 outside=28 .cargo/mutants.toml .claude/skills .github/workflows clippy.toml compose.yaml co…
008ecb35 rs=30 outside=21 .cargo/mutants.toml .dockerignore .github/workflows .gitignore AGENTS.md archite…
62ee212a rs=2  outside=5  docs/deploy.md docs/work infra/ploi
3e3399f4 rs=14 outside=10 .github/workflows compose.yaml contracts/openapi.yaml docs/deploy.md docs/work s…
0ecc41e4 rs=11 outside=13 compose.yaml docs/deploy.md docs/work infra/otelcol infra/ploi scripts/api-env-p…
50f381dc rs=4  outside=3  docs/work
e814ddc9 rs=3  outside=2  docs/work
2ca53cc2 rs=27 outside=19 .github/workflows contracts/openapi.yaml docs/work infra/otelcol infra/ploi migr…
```

So with the whole diff, Part 4 runs every one of them full. 18 of the 20 change `docs/work`. Two
also change a non-Rust file inside a member directory: `f66c16a6` 3 files and `008ecb35` 4, from
`git diff --no-renames --name-only "$m^1" "$m" | grep -E "$members" | grep -v -E '\.rs$|Cargo\.toml$'`.

**24. rustfmt writes every function body on lines of its own.** Measured 2026-12-03 with rustfmt
1.11.0-stable (`20ddd01716 2026-11-25`), the formatter of rustc 1.100.1, on default settings:

```
$ printf 'pub fn a() -> u32 { 1 }\npub fn b(n: u32) -> u32 { n + 1 }\n' > one_line.rs
$ rustfmt --edition 2024 --emit stdout one_line.rs
pub fn a() -> u32 {
    1
}
pub fn b(n: u32) -> u32 {
    n + 1
}
```

So on formatted code no body shares a line with its signature, and the body rule's line test
loses nothing. On code written one function to a line, such as this fork's own test fixtures, an
edit to the body is an edit to the signature's line, and takes the package rule. No rule reads
this entry since the decision of 2026-12-07 deleted the body rule. It stays as the record.

**25. With the rule of 2026-12-04, column T, `core` runs full on all 20 of rbp's last 20 code
merges. On their test-only changes alone it reaches the package rule on none: each takes the
target rule.** Measured 2026-12-03 on `jast-platform` at `8f7deccb`, from the diffs alone: no map,
no build, no mutation run. The inputs are Measured 23's 20 merges. Restated 2026-12-04 for the
rule Kane chose, below the table. **This entry's heading gave the withdrawn rule's figures, 18 of
20, as the design's. That was wrong once the decision of 2026-12-04 withdrew that rule.**

The probe was a throwaway Rust binary, built offline against the fork's own pins of `syn`
2.0.104, `proc-macro2` 1.0.95 with `span-locations`, and `quote` 1.0.35. It lived in
`~/.claude/jobs/5863a4b6/tmp/cvs-measure/`, outside both repositories, and is deleted. It is not
committed. For each merge M with base B = `M^1`, it:

- reads `git diff --no-renames -U0 B M -- '*.rs'`, and the build inputs from
  `git diff --no-renames --name-only B M`;
- parses each changed file at B and at M, and walks every member's crate roots at both commits
  for `mod` and `#[path]`, so that each line knows its package and whether it is test-only;
- classifies each changed line at its own side, finding items by path, as Part 2 says;
- runs the name search as `git grep -n -w -F <name> <commit> -- <scope>`, and skips lines whose
  first token is `//`;
- counts `core` full when a line takes the package rule in `backend-core` or in a package it
  depends on, `jast-format`, `jast-format-codegen`, `artifact-key` or `secret`.

A test-only line that takes the target rule in `backend-core` counts apart, as `t`. The merge list
is Measured 23's loop, written one hash to a line:

```
$ cd jast-platform && <Measured 23's loop, printing $m> > merges.txt
$ R_OFF=lint PRIVATE_SCOPE=1 TEST_SIDE=1 cvs-measure ~/repos/om-jastusa/remote-build-platform-v2 -v < merges.txt
```

The rules compared:

| Rule | What it is |
|---|---|
| D | the first decision, at `d013e25`: the body rule, else the package rule |
| **T** | test-only code by the target rule, production code as D. **Adopted 2026-12-04** |
| R | the second decision's rules, where a changed item marks only itself and only when no other code uses its name |
| the rule | the second decision's rules, with the item, `use` and doc rows. Withdrawn 2026-12-04 |
| N | the rule, with a signature or an impl header also counted as a reader, for added and removed items as well |

T's test side differs from the probe's in one way. The probe let a test added, removed or ignored
take the second decision's item rows. The rule of 2026-12-04 sends every test-only line to the
target rule. The whole-merge column T does not change, because each of the 20 also changes
production code outside a body.

`-` is scoped, `t` is the target rule only, `P` is `core` full. "Test side" is the verdict from the
merge's test-only lines alone. The causes are the rule's forcing items, by kind. A build input
runs every mutant whatever the column says.

| Merge | Build input | D | T | R | Rule | N | Test side D, R, rule | What forces the rule |
|---|---|---|---|---|---|---|---|---|
| `a26950a5` | `Cargo.lock`, `backend-core` | P | P | P | P | P | P t t | type definitions 24, signatures 6, impls 5 |
| `aaad2578` | root `Cargo.toml` | P | P | P | P | P | P t - | crate-root `use` 6, lint attributes 6, consts 2 |
| `57bc9f2b` | `Cargo.lock`, `jast-format` | P | P | P | P | P | P t t | type definitions 39, signatures 18, impls 6 |
| `af30a440` | | P | P | P | P | P | P t t | items whose names are in use 29, signatures 14, type definitions 13, all in `src/bin` |
| `3837b261` | | P | P | P | P | P | P - - | signatures 2, type definitions 2, an item macro |
| `41e2ceae` | | P | P | P | P | P | P t - | type definitions 5, an impl |
| `94ec3c82` | the toolchain | P | P | P | P | - | P t t | lint attributes on impls and modules 12 |
| `9685e407` | | P | P | P | P | P | P - - | one type definition |
| `915e4b39` | | P | P | t | - | - | P t - | |
| `7411c4ba` | | P | P | P | P | P | P t t | signatures 12, items whose names are in use 12, type definitions 5 |
| `b51e0407` | | P | P | P | P | P | P t t | type definitions 12, signatures 7, crate-root `use` 6 |
| `26687be7` | | P | P | - | - | - | P - - | |
| `f66c16a6` | `backend-core` | P | P | P | P | P | P t t | type definitions 18, test lint attributes 16, crate-root `use` 17 |
| `008ecb35` | root, `Cargo.lock`, five members | P | P | P | P | P | P t t | signatures 7, impls 5, type definitions 5 |
| `62ee212a` | | P | P | P | P | P | P - - | a field's doc comment in `CdnConfig`, read as its definition: wrong, below |
| `3e3399f4` | | P | P | P | P | P | P t t | type definitions 4, signatures 2 |
| `0ecc41e4` | | P | P | P | P | P | P t t | crate-root `use` 3, type definitions 3, impls 2 |
| `50f381dc` | | P | P | P | P | P | P - - | `State`'s definition, a field of `InMemoryObjectStore` |
| `e814ddc9` | | P | P | P | P | P | P - - | signatures 2, a type definition, all in `src/bin` |
| `2ca53cc2` | `Cargo.lock`, `backend-core` | P | P | P | P | P | P t t | type definitions 14, items whose names are in use 10, crate-root `use` 9 |

**The totals, as orderings.** On the whole merge, D and T run `core` full on all 20. R scopes 1
and sends 1 to the target rule only. The rule scopes 2. N scopes 3, the third being `94ec3c82`,
which changes the toolchain. A
struct's or enum's definition that other code names outside a body forces 17 of the rule's 18 full
merges, and 11 of the 11 that change no build input. On the test side alone, D reaches the
package on all 20. R clears 6 and the rule 9. Neither ever reaches the package or a dependent.
The rest take the target rule.

**What each row of the rule buys.** Each run drops one row and keeps the others, with
`PRIVATE_SCOPE=1` and the lint row still in. Counted against the run with every row:

| Row dropped | Whole merges it changes | Test sides it changes |
|---|---|---|
| added | `915e4b39` and `26687be7` both lose their scope | almost all of the 10 scoped |
| removed | none | 4 |
| changed item | `915e4b39` | 3 |
| private `use` | none | 2 |
| doc | `26687be7` | none |
| lint | `94ec3c82`, which changes the toolchain | 1, the same merge |

So the lint row buys nothing that is not already full. Part 2 has no lint row: a lint attribute
is an attribute line of its item, and the changed-item rule reads it. The run with the lint row
also scopes `94ec3c82` on the whole merge, and that is why its test-side count is 10, not 9.

**Where the forcing changes sit in `backend-core/src`**, by first path component, with test-only
lines marked `(t)` and `src/bin` as `bin`:

| Merge | Under the rule | Changes a build input or `domain` or `ports` |
|---|---|---|
| `af30a440` | `bin`, `bin(t)` | no |
| `41e2ceae` | `api`, `intake` | no |
| `9685e407` | `api` | no |
| `915e4b39` | none | no |
| `26687be7` | none | no |
| `62ee212a` | `config` | no |
| `50f381dc` | `adapters` | no |
| `e814ddc9` | `bin` | no |
| the other 12 | | yes |

Under D the same count is 5: `af30a440`, `915e4b39`, `26687be7`, `62ee212a` and `e814ddc9`. D
also forces `domain` on `41e2ceae`, `9685e407` and `50f381dc`, by lines the rule resolves.

**The probe's own defects, found by reading forcing items before the numbers were used.** The
first runs counted a renamed and rewritten test as an unknown function, a block-local test double
and its `impl Read` as an item that escapes its body, a name in a `//` comment as a use, and
`src/entity/build.rs` as a build script. Each was a probe error, and each is fixed above. Each
also showed a rule the design needed: identity by path, the nested-item condition, the comment
skip, and crate roots read from the package. The first two are in Part 2.

**What it does not show.** The probe counts merges, not mutants or seconds. A target-rule
selection's size needs a map. It treats every function as one the map holds a record of, so
`unknown_function` never fires. It reads `cfg(test)` from attributes, not from a `--cfg` the gate
passes. Plan Task 37 measures with maps.

**`62ee212a` was miscounted.** The probe read a field's doc comment as a change to the type's
definition: `/// Every CDN link's lifetime.` on `CdnConfig::link_ttl_seconds`, `config.rs:2439` at
`62ee212a`. The merge also changes the production constant `CDN_LINK_TTL_SECONDS_DEFAULT` outside
a body. Under T both lines take the package rule, so its row stays P. Under R and the withdrawn
rule, the doc row and the changed-item row could scope it, so R may give 17, not 18. That is not
re-run: the probe is deleted. Re-derive the merge's lines with
`git diff --no-renames -U0 62ee212a^1 62ee212a -- apps/backend-core/src/config.rs`.

**Restated for the rule of 2026-12-04, column T.**

| Figure | Merges of 20 | From |
|---|---|---|
| the whole merge runs `core` full | 20 | column T. 7 change a build input. The other 13 change production code outside a body in `backend-core` or a package it depends on |
| the whole merge is scoped, or takes the target rule only | 0 | column T |
| the test side alone reaches the package rule | 0 | every test-only line takes the target rule |
| the test side alone takes the target rule | 20 | derived from column D and not re-run. D's test side reaches the package on all 20, so each merge holds a test-only line outside a body |

Against R's 18, or 17 corrected, the production-side rules bought 2 or 3 of the 20 merges. That
ordering is what the decision of 2026-12-04 rests on.

**Three inputs the diffs do not measure.** Each can only send more merges full.

| Input | What it does | What is known |
|---|---|---|
| The pathspec | a changed file no crate root reaches runs every mutant (Part 4). A consumer leaves out of the diff only the paths it shows no test reads | `infra/` and `scripts/` cannot be left out whole. rbp's tests read files under both by literal path, among them `infra/ploi/api-env.keys` (`config.rs:5122`), `infra/ploi/nginx-jast-api.conf` (`api/upload_session.rs:1126`) and `scripts/api-env-preflight.py` (`config.rs:5052`). `scripts/mutants-invocations.sh`, which `915e4b39` changes, is named by no Rust literal. The whole merge already runs full on all 20, so the pathspec moves only the test side: a merge that changes a file a test reads runs every mutant |
| Completeness | none since the decision of 2026-12-07. In an incomplete selection, a body mark that reached no test ran every mutant (`unobserved_change`). The body rule, the input and the map's `complete` flag are deleted | nothing to record |
| Lag | the diff starts at the map's tree, so a code merge between C and B is part of the diff. One lagged code merge nearly always runs `core` full | rbp's Measured 22 simulates the gate on `main` at the unloaded full-gate runtime: lag 0 on 20 of 21 Rust merges, and 2 on the other. At four times that runtime, lag 0 on 16. The CI runtime is not measured (rbp Open question 3). So at today's runtime the cost is small |

Re-derive the paths rbp's Rust code names, at `8f7deccb`:

```
$ cd jast-platform && grep -rnoE '"[^"]*(scripts|infra)/[^"]*"' --include='*.rs' apps packages | sort -u
```

**26. The new tests' REDs at `557b6e2`.** Measured 2026-12-04 in a `git archive` copy of
`557b6e2` with its own target dir, deleted after. The selection tests are plan Task 26 Step 1's,
with `selected_at` calling the resolver the tree has. `assert_eq!` was shadowed in the probe by a
macro that prints both sides, so every row reports:

```
$ git archive 557b6e2 | tar -x -C $COPY    # then insert plan Task 26 Step 1's tests and Task 25 Step 1's helpers
$ CARGO_TARGET_DIR=$COPY/target cargo test --bin cargo-mutants -q -- --nocapture --test-threads 1 \
    <the twelve test names> 2>&1 | grep CHECK
```

| Test | At `557b6e2` |
|---|---|
| `a_change_outside_a_function_body_selects_every_mutant_of_its_package` | fails on every shape. `p11`, `p1b`, `p4`, `p8`: `[None, None, None]`. `p3`: three `test` reasons |
| `a_none_plan_mutant_beside_a_changed_signature_or_field_type_is_selected` | fails: `[None]` on both rows |
| `a_changed_file_no_crate_root_reaches_runs_every_mutant_whatever_it_is` | fails. `fixtures/a.json` and `deep/src/imp.rs`: `None`. `apps/core/data/b.json`: `unnamed_package_file`. `Cargo.lock` passes |
| `a_change_outside_a_body_selects_its_package_its_dependents_and_what_their_tests_executed` | fails: `[None, None, None]` on both rows |
| `a_body_edit_of_a_function_the_map_holds_no_record_of_selects_its_package` | fails: `[None, None, None]` |
| `a_map_that_names_no_file_selects_every_candidate` | fails: `lagged_span` |
| `the_diff_starts_at_the_map_s_tree_and_any_other_base_runs_every_mutant` | the first assertion, the control, passes. The second fails: `None` |
| `a_test_only_change_selects_what_its_own_target_s_tests_executed` | fails on every row. A test added and a change in `tests/it.rs`: no reason. A test's body edited: `unplanned` for `b` only. A test removed and an import added: `test` for `a` and `unplanned` for `b` |
| `a_package_mark_reaches_a_test_of_no_named_package_and_an_all_plan_beside_it` | fails: `[None, None, None]` |
| `a_file_another_crate_includes_as_data_selects_that_crate_s_package` | fails: `[None, None, None]` |
| `mutants_with_equal_descriptions_bind_to_their_own_plans_by_position` | passes. It pins behaviour the tree has |
| `a_none_plan_mutant_in_a_function_whose_body_changed_is_selected` | passes. It pins behaviour the tree has |

The tests of plan Tasks 24 and 25 do not compile at `557b6e2`. `each_line_sits_in_one_place` gives
E0433 for `Place` and E0599 for `place` and `macro_names`. The resolution tests give E0425 for
`resolve` and `verdict_holds`. In the probe's empty `rules` module they also gave E0433 and E0422
for `Packages` and `Changes`, which Task 24's `rules.rs` imports. The integration tests, run with `cargo test --test main <name>`:

| Test | At `557b6e2` |
|---|---|
| `coverage_scope_list_runs_a_proc_macro_s_package_and_its_dependents_…`, the rewrite of plan Task 26 Step 6 | fails at `assert_ne!(packaged, [])`: no listed mutant has kind `package` |
| `coverage_scope_map_links_a_killer_that_ran_where_coverage_could_not_see_to_its_function_…` | passes. With the `link_plan_tests` call in `build_map` commented out, it fails at its `assert!`. Restored with an edit |

**28. The soundness review of `04ee752` broke the body rule and four other rules, each end to
end.** Measured 2026-12-07 by that review, at `04ee752`. The orchestrator relayed each probe and
its result. They were not run again for this entry. Plan Tasks 28 and 30 to 33 make each probe a
regression test through `select` or `--list`, and record its RED.

| Finding | The probe | What it showed |
|---|---|---|
| F1 | `g(x) = x + 1`; `h(n) = if n == 0 { 7 } else { g(n) }`; test `t`: `h(0) == 7`; test `tg`: `g(5) == 6`. At H the body of `g` gains `if x == 0 { return 7; }` | the map gives `g` the plan `[tg]`. The mutant `==` → `!=` in `h` has the plan `[t]`, and `t` catches it at C. The scoped list selected 5 mutants, 3 `in_diff` and 2 `test tg`, and not `h`'s. The unscoped run at H printed `MISSED src/lib.rs:9:10: replace == with != in h` |
| F2 | a test file is deleted between C and B, outside the diff | `b`'s only killer is gone, and no `base_differs` fires. `check_base` (`select.rs:176-195`) checks that every file the base tree indexes is in the map, and never the reverse |
| F3 | member `a` depends on `ext`, a path crate the workspace excludes, which depends on member `b`. A change to `b` | 0 mutants of `a` selected. `depends_on` (`scope/mod.rs:568-577`) and `compile_time_packages` (`workspace.rs:289-328`) stop at a package outside the workspace |
| F4 | a tree macro `make` hidden behind `use make as mk;` | step 5 knew a tree macro only by its definition's name, so it did not see `mk!` as a tree macro |
| F5 | `#[cfg(test)]` deleted before an inherent `len`, which then shadows a trait method in production | 0 mutants selected. The deleted line is test-only, so it took the target rule (`tree.rs:261-262`, `rules.rs:231-238`). The lines that became production are not changed lines |

**29. `cargo metadata --no-deps` drops the edge through a package outside the workspace. The
resolved graph keeps it, at a cost under 1.5 s on rbp.** Measured 2026-12-07. The fork reads
metadata with `--no-deps` (`workspace.rs:111-112`), so `metadata.resolve` is `None` there. A
scratch workspace in `/tmp/cvs-f3probe/ws` held F3's shape: members `a` and `b`, `ext` excluded, `a`
depends on `ext`, and `ext` on `b`:

```
$ cargo metadata --format-version 1 --offline > full.json
$ cargo metadata --format-version 1 --offline --no-deps > nodeps.json
workspace members ['a', 'b']
a -> ['ext']
b -> []
ext -> ['b']
no-deps: a depends on ['ext'] packages ['a', 'b']
```

The first four lines are `full.json`'s `resolve.nodes`. With `--no-deps`, `ext` is not a package,
so no walk can reach `b` from `a`. The cost, on `jast-platform` at `0f64ebda`, two runs each,
`/usr/bin/time -p`, `--locked --offline`:

| Command | Run 1 | Run 2 |
|---|---|---|
| `cargo metadata --format-version 1 --no-deps` | 0.08 s | 0.02 s |
| `cargo metadata --format-version 1` | 1.22 s | 0.36 s |

The resolved graph held 832 packages, against the 11 members. The second run is the warm one.

Without a lockfile, `--locked` gives no graph. A copy of the scratch workspace with its
`Cargo.lock` removed:

```
$ cargo metadata --format-version 1 --locked --offline >/dev/null; echo "exit:$?"
error: cannot create the lock file /private/tmp/cvs-f3probe/lockless/Cargo.lock because --locked was passed to prevent this
exit:101
```

`ls testdata/*/Cargo.lock` matches no file at `04ee752`: every test tree is in this case.

**30. A comment rule that leaves out doc comments keeps about one seventh of rbp's comment-only
file changes.** Measured 2026-12-07. rbp's split simulation of that day
(`~/.local/share/jast-rbp-notes/split-measure-2026-12-07/`, fix `f3` in `scripts/sim4.py`) treats
every comment line as no change outside the files utoipa reads, doc comments included. Its input
`m4.json` classifies each changed line of `apps/backend-core/src` over rbp's last 40 merged code
pull requests. A throwaway script, `/tmp/cvs-f3probe/f3split.py`, took each file change with no
production code line and at least one comment line, and asked whether any changed line starts with
`///`, `//!`, `/**` or `/*!`:

```
$ python3 -I /tmp/cvs-f3probe/f3split.py ~/repos/om-jastusa/remote-build-platform-v2 \
    ~/.local/share/jast-rbp-notes/split-measure-2026-12-07/m4.json
files with no production code line and a comment line: 84 in 33 PRs
  of those, with a doc-comment line changed: 72
  with plain comments only (test lines aside): 12 in 9 PRs
```

So 12 of the 84 file changes hold plain comments only. The test is a prefix match on each changed
line, test lines included, so it can only count a file as holding a doc comment too often. The
simulation's `f3` gain is not split by kind of comment. The script and the scratch workspace are
deleted.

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

### Decision, 2026-12-03: scope only an edit inside a function body

Kane, 2026-12-03. **The selector scopes precisely only a change that lies wholly inside the body of
a function the map knows.** Such an edit marks the tests that executed the function at C. Any other
change in a Rust file takes the package rule: every mutant of its package, and of every workspace
package that depends on it, runs, with a reason that names the cause. So does every mutant a test
of those packages executed at C, which Part 2 adds to Kane's statement and he confirmed (Open
question 9). A change the selector cannot place in a package, or a build input, runs every
mutant. The second decision of the same day narrowed the package rule for test-only code, for an
item that only its name reaches, and for a private `use`. **The decision of 2026-12-04 keeps only
the test-only narrowing** (below).

**Why.** Until this decision the selector read each kind of change and decided which tests it
reaches. A kind it did not recognise marked nothing, so the gate reported a pass it never
measured. Three reviews found such kinds. Each fold closed some, and new ones kept appearing:

| Review | Holes found | Kinds |
|---|---|---|
| Code and architecture review of `ef74785` | 3 HIGH, 5 MEDIUM, folded (`impl.md`, Review fold) | a retargeted `pub use`; a `none`-plan mutant in a changed function; a fallback mutant's killer missing from its function; a body-less `mod`; a one-line impl, or a new invocation of a macro the tree does not define; a test change under the map's concurrency verdict; a path dependency outside the workspace; `.config/nextest.toml` |
| Adversarial review of that fold, 2026-12-03 | 8 HIGH | a macro invocation inside an `impl`, trait or `extern` block; a new invocation of a tree macro that emits an impl; a new trait impl found only by `<SelfType as TraitLastSegment>`; two functions with one path in one file; a directory literal outside its own package; a path dependency of an excluded path dependency; a field type change on a type with no derive; a trait import retargeted through `as _` or a glob |
| The same adversarial review | 3 MEDIUM (M1 to M3) | the concurrency verdict reused after a test-helper change; the lag of non-`.rs` build inputs not checked; no toolchain in the map |

**The design was wrong from Part 2 to Part 4 until this decision.** It enumerated kinds of change,
and its default for every kind it did not enumerate was "marks nothing". Each rule was right for
its kinds. The selector was only as sound as the list was complete, and the list was not complete
after three reviews.

**Soundness now comes by construction.** The body rule rested on one claim: a line wholly inside a
function's body changes what that function does when it runs, and nothing else. Coverage records
which tests ran it. Every change outside that claim takes the package rule, which needs no rule per
kind. **That claim held, and the conclusion drawn from it was wrong.** Coverage records the tests
that ran the function without a mutant. A mutant elsewhere can send a test into the function that
no test ran there at the map (Decision, 2026-12-07). Each finding becomes a row the new rules
cover without a case of their own. Measured 22 runs the probes against the tree before the
inversion:

| Finding | The change | Covered by |
|---|---|---|
| `p11` | `getter!(one, 1)` to `getter!(one, 2)` inside `impl X` | package rule: the line is in no function body |
| `p1b` | a new `sub_for!(Money);` whose transcriber emits `impl Sub for Money` | package rule |
| `p3`, `p4` | a new `impl Sub<Money> for Money` beside `impl Sub<i64> for Money`, and a new `impl Div<Money> for f64` | package rule |
| `s2` | the return type of the first of two `W::get` in one file changes, with a `none`-plan mutant on its body line | package rule. A body mark also carries its own lines, so no lookup by path can bind the other function |
| `p6` | `fixtures/a.json`, which `apps/core` reads through `.join("../../fixtures")` | `unreached_file` (Part 4) |
| `p10` | a file of `deep`, reached through `member` → `../vendor/inner` → `../deep` with `vendor` excluded | `unreached_file` |
| `p14`, `s3` | `Cents(pub u32)` to `Cents(pub i64)`, with a `none`-plan `+` → `-` mutant in `twice`, which reaches the field without naming the type | package rule |
| `p8` | `pub use crate::ext1::Speak as _;` to `ext2`, which a consumer reads through `use crate::prelude::*;` | package rule |
| M1 | a test helper changes, and the scoped run reuses the map's concurrency verdict | a scoped run never reuses the verdict (Part 6, step (a)). **This row said the verdict holds when every mark is a body edit of production code. The decision of 2026-12-07 deleted the body rule, and the reuse with it** |
| M2 | `Cargo.lock` changes between C and B | `build_inputs_differ` (Part 1) |
| M3 | `rustc`, `RUSTFLAGS` or the build target changes after the map | `toolchain_differs` (Part 1) |

**What the decision deletes.** Fewer rules leave fewer places to be wrong. The fork keeps only what
the body rule, the package graph, the build inputs and the map checks need:

| Deleted | It was |
|---|---|
| the named-item, `use`, `mod`, module and associated-item rules, with `glob_reexport`, `unheld_line` and `cfg_changed` | Part 2's resolution of a line outside a body |
| the type-name rule, `COMPANIONS`, rule 5 and the field-deserialize rule, with `unattributed_derive`, `unknown_generator` and `macro_derived_type` | Part 2's derived types |
| the caller rule, method-name ambiguity, `ForeignNames`, `MethodCallers`, the `rust-src` scan and `scope.method_callers` | Part 2's callers |
| the three displacement shapes, `new_impl`, `newly_viable` and `new_drop_impl` | Part 2's new items |
| the item-macro and macro-name rules, `item_macro`, `Probed` and `PROBED` | Part 3 |
| the literal scanner as a selection rule, with `unnamed_package_file` and `build_script`. `string_literals` and `normalize` stay, because `schemata::reads` uses them | Part 4 |
| `LineMap`, the `changed_since_map` reason, `lagged_span` and `test_not_in_tree` | the bridge from the map's tree C to the branch's base B. The second decision of 2026-12-03 starts the diff at C |
| `unmapped_package`, `compile_time_package`, `Packages::depended_on` and `Packages::outside` | Part 2's packages. The package rule and `unreached_file` cover them |
| the `because` field of the `test` reason, and the `displaced` reason | Part 5. Every `test` reason is a mark on a function now |

**What the decision keeps.** The map's checks fail closed, as before: `version_differs`,
`arguments_differ`, `config_differs`, `machine_differs` and `mutant_not_in_map`. M2 and M3 add to
them (Part 1). **This paragraph also kept `unobserved_change`, the completeness of each selection
for a body mark, and the concurrency-verdict gate. The decision of 2026-12-07 deleted all three
with the body rule:** each served a body mark only. The macro probe's result stays only as Measured 16: no
rule reads it. **This paragraph kept `lagged_span`, `test_not_in_tree` and the line map. That was
wrong:** they checked only what a change marked (adversarial HIGH 1 of `d013e25`). The second
decision replaces them with `base_differs`.

#### What the inversion costs

**A change outside a function body now runs its package and its dependents.** Under the old rules
such a change marked the functions that name or call what changed. So the unit of scoping is now
the Cargo package, not the module or the item. Since the decision of 2026-12-07, an edit inside a
body runs its package too. For rbp's Phase B:

| rbp's design says | After this decision |
|---|---|
| Kane, 2026-12-01, its Problem section: "the code is modular, so the gate runs what a change can affect, and a full run on a pull request is almost never needed" | true at package boundaries only. rbp's design counts 4,436 `core` mutants on `main`, all in one package. Any change outside a function body in `backend-core`, or in a package it depends on, runs every `core` mutant. Splitting `backend-core` into packages is now the lever that makes the gate modular |
| decision 8: the fork resolves a non-Rust file through the literals that name it, and rbp passes the whole diff | the fork runs every mutant on a file no crate root reaches. Each of rbp's last 20 code merges changed such a file (Measured 23). rbp leaves out of the diff the paths it shows no test reads, or every code pull request runs full (Open question 8) |
| decisions 2 and 3: callers, displacement, the type-name rule; `rust-src` in `rust-toolchain.toml` | deleted. rbp need not install `rust-src`. rbp's Phase B design rewrites the decisions that cite the deleted rules |

**How to measure the speedup that remains.** Measured 25 predicts it from the diffs alone, with no
map. `--list` with the rule measures it from a map and a diff, with no build and no test run. For
one pull request and one invocation:

```
cargo mutants --list --json --in-diff pr.diff --base-coverage coverage.json <invocation arguments> \
  | jq '{selected: length, by_reason: (group_by(.selection_reason.kind) | map({(.[0].selection_reason.kind): length}) | add)}'
cargo mutants --list --json <invocation arguments> | jq length
```

The first command gives the scoped count and its reasons. The second gives the full population.
The measure is their ratio per pull request. It needs a map whose tree C is the pull request's base
B, and `pr.diff` from C to the pull request's merge. rbp holds no map of a past base, so the
harness first writes one: a full `--test-selection=coverage` run of the invocation at B. For `core`
that costs about one full `core` run per pull request (rbp Measured 1). Plan Task 37 runs it, with
rbp's decision 7 triggers applied before the fork sees the diff. It builds maps only where the
diffs alone leave the answer open (Decision, 2026-12-04, The predicted speedup). Measured 27 holds
the result. **This paragraph ran a map for each of the last 20 merges. That was wrong once Measured
25 predicted all 20 full from the diffs alone:** a map then confirms the prediction once and
measures nothing more.

### Decision, 2026-12-03, second: where a change can reach, and the map at the diff's base

Kane, 2026-12-03, on the adversarial review of `d013e25`: fold HIGH 1's fix, and resolve at its
root why adding a test selected the whole package. Measured 25 holds the measurement.

**HIGH 1: the diff starts at the map's tree.** The lag checks compared across C..B only the lines
of a marked function and of a marked test (`select.rs:360-374` and `:425-440` at `d013e25`, read to
verify the finding). A change between C and B in another function, in a test, or in a data file
could route a test into a marked function, and no check saw it. The consumer now passes the diff
from C to H. The fork checks, line by line, that the diff's base side is the map's tree. Otherwise
it runs every mutant (`base_differs`). A change between C and B is then a change of the diff, and
the same rules read it. `LineMap`, the `changed_since_map` reason, `lagged_span` and
`test_not_in_tree` are deleted. Each existed only to bridge C and B.

**Why adding a test selected its package.** The first decision partitioned a line by its place:
inside a function body or not. A new test's `#[test]` and signature lines are outside every body,
so the package rule took them. The adversarial review counted 18 of rbp's last 20 code merges
that add a test.

**From first principles.** A mutant that is not selected keeps its verdict from the map's run. A
mutant is caught when at least one test fails with it applied. A test's run at H is the same as
its run at C up to the first operation whose meaning the change altered. That operation is in one
of three places:

| Place | Example | What records the tests that reach it |
|---|---|---|
| code the change edited | a body line | coverage at C: the test ran the function before the operation |
| code that names what the change touched | a caller of a function whose signature changed | coverage at C, of the code that names it |
| a channel that needs no name | an impl, an item-position macro, a derive or attribute macro, a linker attribute, the test harness, a build input, a file read at run time | nothing. These take the package rule, or run every mutant |

**Where test-only code can reach.** Test-only code is an item under `cfg(test)` or
`cfg(all(…, test, …))`, a `#[test]` function, and every item of a file that only test targets
reach. It compiles only into its own target's test binary. No other target compiles it, and no
dependent package does. Inside that binary it reaches its own runs, the code that names it, and the
crate's global channels. An impl in test code is one: an inherent method shadows a trait method in
method resolution, also in production code compiled into the same binary. The harness runs a test
that nothing names. `cfg(any(test, …))` is not test-only: a feature compiles it into a dependent's
build. rbp's `jast_format::testing` is such a module (adversarial MEDIUM 2).

**An added test can only add a kill, with two exceptions.** A mutant's verdict is caught when any
test fails. A new test adds one more test that can fail, so a mutant caught at C stays caught. A
new item can shadow a glob import or a prelude name that existing code uses. A new test can share
run-time state with an existing test and mask its kill. **This paragraph concluded that a new test
needs no selection, with a name search for the first exception. That was withdrawn on
2026-12-04:** the name search is deleted, so a new test takes the target rule, which re-runs what
its target's tests executed and so covers both exceptions inside that target.

**The hypothesis held for reach and failed as the cause.** The partition "production against
test-only" is right about where a change can reach. It is not what made `core` run full. Every one
of the 20 merges also changed production code outside a function body. With every test-only
change resolved, `core` still runs full on all 20 (Measured 25, rule T).

**This section then set rules for production code too. Its rule table, its soundness argument, its
count of full runs, its split ceiling and its predicted speedup rested on them. That was wrong:**
each of those rules needed a list of the channels a change can reach past its item, and the list
was never complete. The decision of 2026-12-04 deletes them. The next section holds the rule.

### Decision, 2026-12-04: the body rule, the target rule and the package rule

Kane, 2026-12-04, on the fifth review of `557b6e2`: build the test-only rule only. **The rule has
three parts, and none of them lists a kind of change:**

| Part | The changed line | Result |
|---|---|---|
| 1. The target rule | any line of test-only code: under `cfg(test)`, in a `#[test]` function, or in a file that every crate root reaches only through a `#[cfg(test)]` module or from a test, bench or example root | the mutants whose plans hold a test of its own target, the `all`-plan mutants of a selection that holds one, and, for a library's or a binary's own unit tests, the crate's `none`-plan mutants |
| 2. The package rule | any other line of a Rust file that holds a token | every mutant of its package and of the packages that depend on it, and every mutant a test of those packages executed at C (Open question 9) |
| 3. Full | a build input, a file no crate root reaches, a base that is not the map's tree (`base_differs`), or a map check that fails | every mutant |

**This table had a fourth part first, the body rule: an edit wholly inside a production function's
body marked only the tests that executed the function at C. That was wrong:** a mutant elsewhere
can send a test into the edited function (Decision, 2026-12-07).

`cfg(any(test, feature = "testing"))` is production code for this partition, because a feature can
compile it into another package's build. A line that holds no token, such as a blank line or a `//`
comment, changes nothing the compiler reads, and marks nothing. A line the diff leaves unchanged
marks only when its place differs between the trees (Part 2).

**Why.** The fifth review of `557b6e2` found six HIGH holes. Each sat in a rule that narrowed the
package rule for production code:

| Finding | The hole | Its rule |
|---|---|---|
| H1 | an added or removed private `use` of a trait marked nothing. A probe moved `w.len()` from `Vec::len`, which gave 3, to `Len::len`, which gave 99 | the added and removed item rules |
| H2 | the `use` rule marked functions only, so it missed `const LIMIT = FACTOR * 2` in its module | the `use` rule |
| H3 | a `const` that feeds a `const fn` got a body mark that reaches no test | the changed-item rule |
| H4 | an added private item that a tree macro resolves by name at its call site | the added rule |
| H5 | the edition-2024 `#[unsafe(no_mangle)]` was not seen as a linker attribute, because `syn` reports its path as `unsafe` | the list of channels past an item |
| H6 | an item-position `include!` was outside the private scope | the name search's scopes |

The test-only rule had none. **Each narrowing rule needed an enumeration of the global channels a
change can reach past its item, and five reviews kept finding entries missing from it.** The rule
above enumerates nothing. A line is in test-only code, or it is not. Measured 25 shows what the
narrowing bought: 2 or 3 of rbp's last 20 code merges.

**What the decision deletes.** None of it was built. The second decision of 2026-12-03 designed
it, and the plan's Task 24 of that day planned it:

| Deleted | What it did |
|---|---|
| the added, removed and changed-item rules | an item that only its name reaches marked only the code that names it |
| the `use` rule | a private `use` marked every function of its module |
| the doc rule, and the test of whether a macro reads an item | a doc comment that no macro reads marked nothing |
| the name search and its scopes | `Tree::uses`, `Scope`, the private and the package scopes |
| item identity by kind, path and text | `ItemRecord`, `items_at`, `item`, `text` and `module_functions`, and the rule that an item whose text is the same in both trees is unchanged |
| the list of channels past an item, and of the nested items that reach past a block | an impl, an item macro, a `macro_rules!`, an `extern` block, a trait item, a linker attribute, a derive other than the standard library's. Every item nested in a body now takes the package rule, whatever its kind |
| a test added selects nothing, and a test removed or ignored marks itself | the target rule takes both |

**What it keeps.** The target rule. The package rule, with clauses 2 and 3. The diff from C and
`base_differs`. `unreached_file`, `build_input` and the map checks, `toolchain_differs` and
`build_inputs_differ` among them (Part 1). `included_file` for a `.rs` file another crate reads as
data. `renamed_file`. **This list kept the body rule and its `compile_time` guard first. The
decision of 2026-12-07 deleted both.**

**Why it is sound.** A test's run at H is the same as its run at C up to the first operation whose
meaning the change altered (the first-principles table above). A test-only line compiles only into
its own target's test binary, so only that target's tests can diverge. Every killer of a mutant at
C is in that mutant's plan (Part 1), so a weakened test of the target is found through the plans
that hold it. Every other line that holds a token takes the package rule, and Cargo compiles it
into nothing outside the package and its dependents. A file no root reaches, a build input, or a
base that is not C runs every mutant. Part 2's residuals are the rule's assumptions, not kinds it
lists. **This paragraph first argued that a line wholly inside a production function's body changes
only what that function does, so the tests coverage saw run it are the ones that can diverge. That
was wrong** (Decision, 2026-12-07).

**The production side rests on package boundaries.** With this rule, `core` runs full on any
production change in `backend-core` or in a package it depends on. The
selector cannot narrow that change without a list of channels, and the list is what failed. So
the lever is how the code is packaged and how its types couple, not the selector. A type that
`domain` or `ports` defines, changed outside a body, reaches every layer that depends on them.
Measured 25's module table is the input: under column T, as under D, a split along the hexagon's
layers could scope at most 5 of the 20 merges. That question lives in rbp's coming design item on
splitting `backend-core` into packages. It has no directory yet. Until it has, rbp's Phase B design
at `docs/work/increment-3/mutation-gate-scope/` holds it (Open question 12).

**What still runs `core` full.** All 20 of rbp's last 20 code merges (Measured 25, column T):

| Cause | Merges |
|---|---|
| a build input: `backend-core`'s or the root's `Cargo.toml`, `Cargo.lock`, the toolchain | 7 |
| production code outside a body in `backend-core` or a package it depends on, with no build input | 13 |

**The predicted speedup for rbp.** None on a whole merge of the last 20: each runs the full `core`
invocation, as today. The rule gains on a pull request that changes only test code, or only
comments. On the test side alone, every one of the 20 takes the target rule. How much of `core` a
target-rule selection runs depends on the target. An integration target such as `tests/pg.rs` may
run a part of it. The library's own unit tests may run most of it. Only a map shows it, and plan
Task 37 measures it. **This paragraph also named a pull request that changes only the bodies of
production functions. The decision of 2026-12-07 sends such a change to the package rule.**

### Decision, 2026-12-07: no body rule

Kane, 2026-12-07, with the orchestrator, on the soundness and correctness reviews of `04ee752`.
**Every change in a Rust file that is not test-only, and that holds a token, takes the package
rule. The body rule is deleted** (option A).

**Why.** The body rule held that an edit wholly inside a production function's body changes only
what that function does when it runs, so the tests coverage saw run it at C are the only ones that
can diverge. The claim about the function is true. The conclusion was wrong. Coverage at C records
the run without any mutant. A mutant changes control flow, and with it which functions a test
reaches. So a test can reach the edited function only when a mutant elsewhere is applied, and the
map never saw that run. Measured 28, F1:

```
g(x) = x + 1
h(n) = if n == 0 { 7 } else { g(n) }
test t:  h(0) == 7
test tg: g(5) == 6
```

| Step | What happens |
|---|---|
| at C | the map gives `g` the plan `[tg]`. The mutant `==` → `!=` in `h` has the plan `[t]`. With it, `t` calls `g(0)`, gets 1, and fails: caught |
| at H | the body of `g` gains `if x == 0 { return 7; }`. With the mutant, `t` calls `g(0)`, gets 7, and passes: missed |
| the body rule | marks `g`, whose tests at C are `[tg]`. It selects `g`'s mutants and the changed lines'. `h`'s mutant keeps its verdict from C, caught. The scoped list selected 5 mutants: 3 `in_diff`, 2 `test tg` |
| an unscoped run at H | `MISSED src/lib.rs:9:10: replace == with != in h` |

**What a sound body rule would need, and why neither is built.**

| Way | Why not |
|---|---|
| coverage of each mutated run | it knows which tests reach `g` with each mutant applied. That is a run per mutant with coverage, which costs more than the full run it would scope |
| a static call graph: every function that can call `g`, and every mutant in them | it must resolve calls through traits, generics, closures, function pointers and macros. That is the enumeration five reviews broke |

**What it deletes.** The body rule and everything only it reads:

| Deleted | It was |
|---|---|
| the body rule, `Mark::Body`, `Rules::body` and `Rules::base_function` | Part 2's body rule, and the mapping of a head function to its base function |
| `Place::Body`, `Place::InBodyItem` and `Place::OutsideBody`, which become one `Place::Production` | the three places a production line could hold |
| the macro-name step (old step 5), `Tree::macro_names`, the indexer's macro names and `Opaque` | the step that sent a line in a nested item or a tree macro's invocation to the package rule. F4 broke it with `use make as mk;`. It read only production lines inside a body, so it is dead. A test-only line took the target rule before it |
| the `compile_time` step (old step 6), `Packages::compile_time`, `FnItem::const_fn`, and the scope's call of `compile_time_packages` | the guard that sent a body edit of code run at build time to the package rule. Every production line takes the package rule now |
| `FnItem::body`, `FnItem::opaque` and `FnItem::support`, `is_cfg_support` and the indexer's and the walk's `support` | the body's lines, its opaque ranges, and test support, which only the concurrency verdict read |
| `verdict_holds`, `ScopeRecord::verdict_holds`, `map_verdict`, `FrontHalf::concurrent_baseline`, `Source`, and the map's `test_jobs` and `concurrent_baseline_passed` | the reuse of the map's concurrency verdict (below) |
| `ScopeRecord::marked_tests`, `Located::marked_tests`, and the `marked_tests` argument of `wanted_test` | the tests a body mark reached, for step (c) |
| the `test`, `unplanned` and `unreached` reasons, and the `unobserved_change` input | the reasons a body mark gave, and its check of an incomplete selection |
| the `outside_body`, `item_in_body`, `compile_time` and `unknown_function` causes, which become `production` | the four ways a production line took the package rule |
| the map's `selections[].functions`, `complete`, `MapFunction`, `MapExtent`, `link_plan_tests`, and the tree's function index: `FnItem`, `Tree::function_at`, `functions_in` and `functions`, and the paths the indexer builds | the body rule's lookup of a function's tests. No other rule reads them. The package and target rules read each mutant's plan, which holds every killer (Part 1) |

**The concurrency verdict has no reuse left.** It held only when every mark was a body edit of
production code that is not test support. Without body marks it holds only for a diff that marks
nothing: every changed line holds no token, or is test-only code that only a build script reaches.
Such a diff selects only `in_diff` mutants whose span holds a changed token-free line, such as a
whole-body replacement around an edited comment. That case is rare and small, and re-measuring it
costs one concurrent baseline. A package-rule or target-rule change re-measures concurrency anyway.
So a scoped run always runs the concurrent baseline or the jobs probe, as an unscoped run does.

**What it costs.** Nothing on rbp's last 20 code merges. Measured 25's column T already ran `core`
full on all 20, and sent every test side to the target rule. The body rule scoped no whole merge
there. rbp's split simulation of 2026-12-07 already models every production change at package
granularity (Measured 30's source). So the speedup rests, as before, on the target rule, on
comment-only changes, and on how rbp splits `backend-core` into packages.

**The reviews of `04ee752`, folded.** The soundness review demonstrated five findings end to end
(Measured 28). The correctness review raised two MEDIUM findings and seven LOW ones.

| Finding | The fold |
|---|---|
| F1: the body rule fails open | the body rule is deleted (above). Plan Task 28 |
| F2: `check_base` checks one direction only | every file the map names must be a file the base tree indexes. A file the diff deletes is indexed at the base from the diff's own text, so it needs no exception (Part 2, The base is the map's tree). Plan Task 30 |
| F3: dependents stop at a package outside the workspace | the package rule's dependents, and `compile_time_packages`, walk the resolved dependency graph through every package (Part 2, The package rule). Plan Task 31 |
| F4: a tree macro behind `use … as` | the step is deleted with the body rule. It read only production lines inside a body, and a test-only line took the target rule before it. Plan Task 28 |
| F5: adding or removing `#[cfg(test)]` moves code between production and test | a line the diff leaves unchanged whose place differs between the trees is read as changed on both sides (Part 2, A line can change place without changing). Plan Task 32 |
| MEDIUM: a renamed file's lookups use the head path | each lookup in the base tree and in the map takes the base path from `FileChange::base_path`. A rename with no hunks takes the rename rule (Part 2, The reader). Open question 17 is closed by it. Plan Task 33 |
| MEDIUM: Open question 19, step (c) collects tests the map does not list | the code stays. Part 6 step (c) is corrected, and says why. The test is renamed, and asserts the property. The related gap is Open question 20. Plan Task 28 |
| LOW: `CrateRoot::proc_macro`, `CrateRoot::name` and `FnItem::crate_path` are dead | deleted, with the assertions that pin them. Plan Tasks 28 and 29 |
| LOW: `Cause::kind` exists only for the test renderers | deleted. The renderers read the serde tag through `serde_json::to_value`. Plan Task 28 |
| LOW: the `// a note` row cannot fail | a resolution that runs every mutant renders as `full <kind>`, so an expected empty set fails on it. Plan Task 28 |
| LOW: no `of_target` row has a second package's library unit test | a row for it. Plan Task 34 |
| LOW: three stale design sentences | the first cause, the test-only definition and the position lookup for target-rule candidates, each corrected in Part 2 |
| LOW: `select` is `pub(crate)`, and `Resolution::marked` is `pub(crate)` | both private: each has one reader, its own module's tests. `Resolution::marked` is under `#[cfg(test)]` already. Plan Task 28 |
| LOW: two `normalize` helpers treat a leading `..` apart | one helper, `literals::normalize`, which gives `None` above the tree root. A `#[path]` or an `include!` that climbs above the root then names no file, as before. Plan Task 34 |

**F5's fix is wider than the one the orchestrator relayed.** The relayed fix had two parts: a line
is test-only only when its item is test-only in both trees, and a changed line among a test item's
attribute lines takes the package rule. That fix holds for F5's probe. It misses two shapes, read
from the code and not run:

| Shape | Why the relayed fix misses it |
|---|---|
| a test module's closing `}` moves below a production `impl` | the only changed lines are the two `}` lines. Each sits in the test module, which is test-only in both trees, and neither is an attribute line. The `impl` becomes test-only, and production loses it |
| the `/*` and `*/` lines around production code are deleted | the changed lines hold no token, so they mark nothing (`token_lines`, `tree.rs:918-934`; `Rules::file`, `rules.rs:154-161`). The code between them becomes production and is no changed line |

So Part 2 compares the place of every line the diff leaves unchanged. It names no attribute and no
delimiter. F5's probe is one of its regression rows, and the two shapes above are the others.

### Decision, 2026-12-07: comment-only lines

Kane, 2026-12-07, from rbp's split simulation, where comment-only hunks were the largest single gain
(Measured 30's source, fix `f3`). **A changed line that holds no token marks nothing. A doc comment
holds a token, so it takes its item's rule: the package rule in production code, the target rule in
test-only code.** This is option 1 below.

**The rule already holds for a plain comment.** `token_lines` (`tree.rs:918-934`) tokenizes each
file with `proc_macro2`, which drops `//` and `/* */` comments and keeps doc comments as `#[doc]`
attributes. A string literal holds a token on each of its lines. Step 3 of Part 2 sends a line with
no token to nothing. Open question 16 (a) kept that on 2026-12-04. So no code changes for it. What
changes is that it can fail: Part 2's comparison of unchanged lines catches the `/*` and `*/` shape
above, which this rule alone missed.

**A doc comment is different.** `///` and `//!` are `#[doc = "…"]` attributes. Three readers see
them:

| Reader | What a doc change does |
|---|---|
| rustdoc's doctests | a code block in a doc comment is a test. Adding, removing or editing one changes the tests that run |
| a derive or attribute macro that reads docs | utoipa's `ToSchema`, `IntoParams` and `#[utoipa::path]`, and clap's derives, put the doc text into the code they emit, which a test can read |
| `#[doc = include_str!(…)]` | it is an attribute with a macro call, not a doc comment. Its file is not Rust, so a change to it runs every mutant (`unreached_file`) |

| Option | The rule | Its argument |
|---|---|---|
| **1 (adopted)** | a doc-comment line takes its item's rule, as any token does | needs no argument beyond the partition. It costs the comment rule most of its gain on rbp: 72 of the 84 comment-only file changes Measured 30 found hold a doc comment |
| 2, as stated | a doc-comment change on an item with no code block, under no derive or attribute macro, marks nothing | "under no macro that reads docs" needs a list of the macros that read docs. That is the enumeration five reviews broke |
| 2s, strict | a doc-comment line marks nothing when its item and every item around it carry no attribute other than doc comments, no macro invocation holds it, and its doc text holds no code block at the base and at the head | needs no list. Any attribute disqualifies, so no list of which macros read docs is needed. A code block is judged by a conservative test: any fence, or any line indented four spaces or a tab, counts as one. It does not clear a field of a derived type, or an item of a utoipa file. Its gain on rbp is not measured |

**Option 1, because its argument is the partition itself.** Option 2s can be argued without a
list, so it is not ruled out. It is a new rule with its own code, a doc-text test and an
attribute walk, for a gain no one has measured. Kane closed it on 2026-12-07 (Open question 22).

**A changed line can move later lines.** A comment line added or removed shifts every later line
of its file. A mutant's position maps through the diff, so selection is not affected. A reader of a
line number is: `line!()`, `column!()`, `Location::caller()`, and a doctest's name, which holds its
line. Part 2, What the rule does not see, holds the first three. Open question 23 holds the
doctest name.

**Token-identical hunks.** rbp's split notes found them common, such as a reflowed comment.

| The hunk | How the rule reads it |
|---|---|
| a reflowed comment, plain | every line holds no token, so it marks nothing |
| a reflowed doc comment | each line holds a token, so it takes its item's rule |
| reflowed code, with the same tokens in the same order | each line holds a token, so it takes its place's rule. To read it as no change, the rule must also show that nothing reads a token's line or spacing: `line!()`, `stringify!` inside `assert!`, a proc macro's `Span::source_text`. That is a list of readers, so it is not built |

### How the parts fit

**The portability rule.** The fork holds nothing of any one consumer. No consumer path, package
name or trigger list appears in its code, tests or book. A consumer passes a map, a diff and its
own flags. `jast-platform` is the first consumer. orbweaver is the second.

**Two trees.** C is the tree the map was collected on, and the diff starts there. H is the tree
being tested, which is the working tree. The branch's own base B matters only to the consumer, which
picks the map. The fork never runs `git` (Measured 12):

| Needs | How the fork gets it |
|---|---|
| C's text | H's text with the diff reversed (Measured 4). A deleted file has no H text. Its whole base text is in the diff |
| proof that the diff starts at C | the map records a hash of each line of every file the trees index. The diff's base side must equal them, file by file and line by line. A file the trees index at the base that the map does not name, a file the map names that the base tree does not index, or a line that differs, runs every mutant (`base_differs`) |
| C's commit | not needed. The fork checks the text the map recorded, whatever commit it came from. The consumer names the commit beside the map |

**This said three trees, and mapped C onto B with `similar`. That was wrong:** the mapping
checked only the lines of what a change marked, so a change between C and B elsewhere went unseen
(the second decision of 2026-12-03).

**The six parts.** Each part names its rbp decisions, its interface and how it fails. Every
failure of a selection input runs every mutant of the invocation and records the input (the
`full` reason, below). A failure to read the map is a usage error, because a scoped run on a map
the fork cannot read would measure nothing.

| Part | rbp decisions | Interface | Fails |
|---|---|---|---|
| 1. Write the map | 1 | `mutants.out/coverage.json`, version 2 | only a full run writes a map. A run that collects no coverage, or is cut short, writes none. A failed write ends the run with an error |
| 2. Read both sides of the diff, from the map's tree. Apply the target rule to test-only code. Any other change in a Rust file that holds a token takes the package rule. **This row also applied item rules and a `use` rule, which the decision of 2026-12-04 deleted, and the body rule, which the decision of 2026-12-07 deleted** | 2, 3 | `--base-coverage <FILE>`, with `--in-diff`. The `package` and `target` reasons | the package rule, with its cause. Full for a build input, a file no crate root reaches, a base that is not the map's tree, or a map check |
| 3. Macros | 3 | none of their own | through Part 2 |
| 4. Files no crate root reaches | 8 | the `unreached_file` input | full |
| 5. Record why each mutant was selected | 5 | `selection_reason` on each mutant and `scope` in `schemata.json`. `selection_reason` in `--list --json` | none. A run with schemata writes the record of every selected mutant. A run without schemata writes no `schemata.json`, so only `--list --json` gives the reasons. **This said every selected mutant's record is written. That was wrong:** `main.rs` passes no scope record to the classic lab |
| 6. Shrink the front half of a scoped run | 17 | `scope.front_half` in `schemata.json` | step (c) falls back to today's step. Step (d) is not built if its probe fails. A narrowed or lazy baseline that fails refuses the run, as a red baseline does |

### Part 1: the map

rbp decision 1 sets the content. This fork differs in four places, each for a measured reason:

| rbp decision 1 says | This fork | Why |
|---|---|---|
| each source file's content hash at C | a hash of each line of every file the tree indexes (Part 2) | the fork checks from the map alone that the diff starts at C, and names the first line that does not (Approach, Two trees). A file hash cannot name a line |
| the tree's commit | not recorded | the fork does not read it. The consumer names the commit beside the map |
| the fork's commit and version | both. A build script runs `git rev-parse HEAD` when `git rev-parse --show-toplevel` is the fork's own manifest directory. Otherwise the commit is `null` | a `cargo install --git` build has `.git` (Measured 13). A crates.io build has not. A copy vendored inside another repository would read that repository's commit, and in a worktree `.git` is a file, not a directory |
| a mutant's name | its file, span and description, matched by position | rbp's Measured 16: an ordinal binds the wrong plan when an equal mutant is added above |

**Only a full run writes a map.** A full run collected coverage and had none of `--in-diff`,
`--base-coverage`, `--shard` or `--iterate`. Each of those cuts the population, and none is in the
map's arguments, so a map from such a run would look full to a reader. A file or function filter
(`--file`, `--exclude`, `--re`, `--exclude-re`) is kept in the arguments, so its map applies only to
a run with the same filter. **This part said every run that collected coverage writes a map. That
was wrong:** a scoped run collects coverage for the tests the map does not list (Part 6, step (c)),
and it would have written a map of that slice.

**The reader reads two fields before the rest, and runs full when either differs.** It reads
`version` and `cargo_mutants_version` from the JSON value first. If either differs from this
build's, the run selects every mutant (`version_differs`), and the rest of the map is not read. A
change to any field of the map bumps `version`. Only unreadable JSON, or a map with no numeric
`version`, refuses the run with exit 1. **This part refused another `version` with exit 1. That
was wrong:** every field change bumps `version`, so the `version_differs` path for another fork
version was unreachable. A consumer whose stored map predates a fork bump would have failed
instead of running full.

**The machine is compared on its OS and its architecture.** A map from another OS or architecture
runs full (`machine_differs`). So a map built in CI on Linux scopes no run on Kane's Mac, and the
measurement of plan Task 37 counts on the machine class that built each map (adversarial
MEDIUM 3). Plans differ by OS: a test under `#[cfg(target_os = "linux")]`
executes nothing on macOS, and rbp has such code in at least ten files of `apps/backend-core/src`.
The host name and the CPU count are not compared, so a map from another machine of the same
target scopes a run. **The map recorded the machine and compared nothing.**

**The arguments come from clap's parsed matches, not from `argv`.** The map records the arguments
that shape the population and the tests, and the hash of the configuration file the run loaded. A
scoped run whose arguments or configuration differ from the map's runs full. Each kept argument is
written in one form, so `--features f` and `--features=f` compare equal. Package selection is
compared as the resolved package names, which the map records in `packages`, not as `-p` or
`--workspace` arguments: two spellings of one set select the same mutants. `--manifest-path` is kept
relative to the workspace root. `--config` is dropped, because `config_hash` covers its content.
**The plan read `std::env::args()`. That was wrong:** `argv[0]` is the binary's path, which differs
between installs, so every map would have run full.

**A test is identified by four things.** They are its package directory, its binary's file name
without the hash, the source path of the binary's target, and its name. **The source path was
missing.** A library and a binary of one package build test binaries with one file name, and both
can hold `tests::it_works` (the plan review's `twin` probe crate). **This said the source path is
the one cargo printed when it ran the binary. That was wrong:** a verbose run prints no such line.
The path comes from cargo's JSON artifact messages (Measured 20).

**Every killer is in its mutant's plan.** A fallback mutant's plan is the test that first failed
for it, and a kill in the confirm path adds its killer to the plan (Interfaces). The target and
package rules rest on that: a change can turn a caught mutant missed only by changing what one of
its killers does, and each killer is found through the plans that hold it. **This part recorded
whether each selection's coverage was complete, and said Part 2 reads it. Only the body rule read
it, for a mark that reached no test. The decision of 2026-12-07 deletes the field with the body
rule.**

**The toolchain and the build inputs are compared too.** The map records `rustc -vV`'s
`commit-hash`, run in the workspace root so that a `rust-toolchain.toml` selects the compiler the
build uses. It records the flags cargo passes `rustc` from the environment, the build target, and
every other environment variable that changes what `rustc` emits: each `CARGO_PROFILE_*`, each
`CARGO_TARGET_<TRIPLE>_RUSTFLAGS`, `RUSTC`, `RUSTC_WRAPPER` and `RUSTC_WORKSPACE_WRAPPER`, read
as the fork was started, before it sets its own wrapper (`toolchain`). **The map recorded only the
first set of rustflags. That was wrong:** `CARGO_PROFILE_DEV_OVERFLOW_CHECKS` alone decides whether
`+` overflows or panics, which decides some verdicts (adversarial LOW). It records a hash of the build inputs: `Cargo.lock`, every member's `Cargo.toml` and
the root's, `rust-toolchain` and `rust-toolchain.toml`, `.config/nextest.toml`, and each cargo
configuration file cargo reads, in the tree root, above it, and in `$CARGO_HOME` (`build_inputs`).
A scoped run whose toolchain differs runs full (`toolchain_differs`). So does one whose build
inputs differ (`build_inputs_differ`). The diff's own build inputs already run full; this check
catches a change between C and B, which no diff the fork reads shows. **The map recorded neither
until 2026-12-03. That was wrong:** a `rustup update`, a new `RUSTFLAGS`, or a `Cargo.lock` change
on the main branch after the map left its plans scoping runs they no longer described (adversarial
M2 and M3). A cargo configuration in `$CARGO_HOME` differs between machines, so a map from one
machine scopes a run on another only when both read the same one.

**Probes.** Probes (a), (b) and (c) ran on 2026-12-01 and 2026-12-02 (Measured 15, 16 and 19).
They measured inputs to the type-name rule, the macro rules and the method-caller rule. The
decision of 2026-12-03 deletes those rules, so no rule reads the probes now. `PROBED` is deleted.
The measurements stay, as the record of why those rules existed.

**`rust-src` is not read.** Kane approved it as the consumer's to install on 2026-12-01, for the
method-caller rule. That rule is deleted, so a consumer need not install the component.

### Part 2: the diff reader, the target rule and the package rule

**The reader** keeps every file the diff names, Rust or not, with its base path, its base-side
changed lines and its head-side inserted lines. A patch with no hunks marks its whole file. A `.rs`
patch with no hunks runs full (`base_text`), because its base text is unknown, unless it renames
the file: a pure rename's base text is its head text. A renamed file's base lines are read at its
base path, and its head lines at its path in H. A renamed `.rs` file takes the package rule for the
packages of both paths (`renamed_file`). **The reader kept no base path. That was wrong:** a rename
with edits resolved its base side at the head's path, where the base has no file. **A pure rename
then ran every mutant as `base_text`. That was wrong:** its base text is known, and the rename rule
selects less (Open question 17, closed on 2026-12-07).

**Every lookup at the base takes the base path.** A candidate is a mutant at H, at its head path.
Its crate roots in the base tree and its mutant in the map are looked up at the base path that
`FileChange::base_path` gives, and its line maps through the diff. **`reason` and `position`
(`select.rs:392`, `:305-331` at `04ee752`) looked both up at the head path. That was wrong:** a
mutant on an unchanged line of a renamed file found no root and no mutant at the map, and ran every
mutant as `mutant_not_in_map` (the correctness review of `04ee752`).

**The base text** is built by position, not by search. First, the head side of every file the
diff names is checked against the tree, line by line at each hunk's stated head range. A mismatch
fails as `--in-diff` fails on a mismatched diff. Then each hunk's head lines are replaced by its
base lines at that stated range. A hunk whose head lines do not match there is `base_text`.
**The first fold of this paragraph applied the reverse with `flickzeug`'s fuzz set to 0. That was
wrong too:** `find_position` (`flickzeug-0.4.5/src/apply.rs:712-728`) tries every offset outward
from the stated line, so a stale hunk in a test file could apply at another place. And
`check_diff_new_text_matches` (`in_diff.rs:159-170`) checks only files that hold a mutant.

**The trees** hold every `.rs` file that a crate root of a workspace member reaches, whatever the
`cfg`, at B and at H. A root reaches a file through `mod` items and through an item-position
`include!("…")`. A `mod foo;` in a crate root or in a `mod.rs` resolves to `foo.rs` or
`foo/mod.rs` in the declaring file's directory. In any other file, such as `src/api.rs`, it
resolves to `src/api/foo.rs` or `src/api/foo/mod.rs`. An inline `mod x { mod y; }` adds `x/` to
the directory. A `#[path]` is resolved as `rustc` resolves it. A path that climbs above the tree
root names no file. A file the trees index that `syn` cannot parse runs full (`parse`). `build_map`
indexes the same files for their line hashes. A tree it cannot parse writes a map that names no
file, so the base check runs every mutant on it. **The trees parsed only the members that hold a file the map
names, and the members they depend on. That was wrong once the package rule existed:** a change in
an unrelated member was then a file no root reaches, and ran full. Parsing every member places it
in its own package, whose rule selects nothing outside it and its dependents.

**A file's package** is the package of each crate root that reaches it, at B or at H. A file no
root reaches has no package (Part 4).

**Build inputs.** A change to `Cargo.lock`, to any `Cargo.toml`, to `rust-toolchain` or
`rust-toolchain.toml`, to a file under `.cargo/` whose name starts with `config`, or to
`.config/nextest.toml`, runs full (`build_input`). Each changes how crates build or how their
tests run. They are checked before any other rule. **This list left out `.config/nextest.toml`.
That was wrong:** it sets retries, test groups and timeouts for every test.

**The base is the map's tree.** Every file the trees index at the base must be a file the map
names, with the map's hash on every line. Every file the map names must be a file the base tree
indexes. Otherwise the run selects every mutant (`base_differs`, with the first file and line, and
line 0 for a file only one side holds). A file the diff deletes is indexed at the base from the
diff's own text, so a deletion inside the diff passes. It is checked after the diff's own full
inputs (steps 1 and 2) and before any mark is read. **This paragraph counted a base file the map
does not name as changed since the map on every line. That was wrong once the diff starts at C:**
such a file is a diff that does not start at C. **It then checked only the first direction. That
was wrong:** a test file deleted between C and B, outside the diff, took the only killer of a
mutant with it, and nothing fired (Measured 28, F2).

**A file's crates.** A file belongs to each crate root that reaches it, at the base or at the head.
A line is **test-only** when an item that holds it is under `cfg(test)` or `cfg(all(…, test, …))`,
or is a `#[test]` function. A whole file is test-only when every way a crate root reaches it passes
through a `#[cfg(test)]` module or starts at a test, bench or example root. The roots' kinds decide,
not a `tests` directory in the path: a library can reach `src/tests/x.rs` through a `mod` with no
`cfg`. An item here is any item `syn` parses, nested items included: a module, a function, an impl
and the items inside it, a type, a `use`. A crate's **test target** is its package directory and the
source path of its crate root, as a map test records them (Part 1). A test-only line belongs to the
test targets of every crate root that reaches its file, other than a build script's.
`cfg(any(test, …))` is not test-only: a feature can compile it into another package's build.
**This paragraph said a file is test-only when a `mod` under such a `cfg` declares it, or when
every root that reaches it is a test, a bench or an example. That was wrong:** a file a test
reaches through `#[cfg(test)] mod` and a library reaches through a plain `mod` is compiled into
production code. Plan Task 24 built the rule above.

**A `cfg(test)` field, statement, expression or match arm is production code.** None of them is an
item. That costs narrowing, not soundness: it takes the package rule, which selects all that the
target rule would.

**Each changed line is classified in the tree of its own side.** A deleted base line is read at the
base. An inserted head line is read at H. A line's **place** is one of three: no token, test-only,
or production. The first step that matches decides:

| Step | The line | Result |
|---|---|---|
| 1 | is in a build input | full, `build_input` |
| 2 | is in a file no crate root reaches on its side | full, `unreached_file` (Part 4) |
| 3 | holds no token: blank, or only a `//` or `/* */` comment that is not a doc comment | nothing |
| 4 | is test-only | the target rule, `test_only` |
| 5 | otherwise: production code, a doc comment included | the package rule, `production` |

**This table had eight steps until 2026-12-07.** Steps 5 to 7 sent a line in a nested item or a
tree macro's invocation to the package rule (`item_in_body`), a line of code run at build time to
the package rule (`compile_time`), and a line wholly inside a body to the body rule. Step 8 named
the rest `outside_body`. The decision of 2026-12-07 deleted the body rule, and the three steps that
guarded it with it. **Part 2 also held a list of the channels past an item, a test of whether a
macro reads an item, a name search, and the added, removed, changed-item, doc and `use` rules,
until 2026-12-04. They were wrong:** each held only while the channel list was complete, and five
reviews found it was not (Approach, Decision, 2026-12-04). The table had twelve steps then.

**A line can change place without changing.** Removing a `#[cfg(test)]` makes the lines of its
item production code. Moving a test module's closing brace below an `impl` makes the `impl`
test-only. Deleting the `/*` and `*/` around code makes the code production. In each case the lines
whose place changed are lines the diff does not change. So every line the diff leaves unchanged, in
a file either tree indexes, is placed at both sides: at its base line in the base tree and at its
head line in the head tree, through `FileChange::base_path` for a renamed file. A line whose place
differs is read as a changed line on both sides, with the cause `place_changed`. Its production
side takes the package rule, and its test-only side the target rule. A side with no token, or in a
file no crate root reaches, marks nothing. **This part read only changed lines until 2026-12-07.
That was wrong:** removing `#[cfg(test)]` before an inherent `len` made it shadow a trait method in
production, and the change selected nothing (Measured 28, F5). The comparison names no attribute
and no delimiter, so it needs no list.

**The target rule.** A test-only change in test target T selects:

1. every mutant whose plan at C holds a test of T, or a test whose package or source path the map
   does not name;
2. every `all`-plan mutant of a selection that holds such a test;
3. when T is a library's or a binary's own unit-test target, every `none`-plan mutant of that
   crate. An impl in test code can make a mutant compile in that binary.

Each is selected as `target`, with T and its cause, `test_only` or `place_changed`. T's own crate
holds no other mutant, and no dependent package compiles T's test-only code, so nothing else can
change. A test added, removed, ignored or edited takes this rule alike.

**This part held a body rule until 2026-12-07,** with the lines that make a body, the lookup of a
function's tests in the map by its path, and the `test`, `unplanned` and `unreached` reasons. **It
was wrong:** a mutant elsewhere can send a test into the edited function, and the map never saw
that run (Approach, Decision, 2026-12-07).

**Why the rules are sound.** A caught mutant at C turns missed at H only if each of its killers
passes with it at H. So the change altered the run of a killer: its code, or code it ran. A killer
is in the mutant's plan (Part 1). A test-only line compiles only into its own target's test
binary, so the killer is a test of that target, and the target rule selects every plan that holds
one. A production line compiles into its package and the packages that depend on it, and nothing
else, so the killer is a test of one of them, and the package rule selects every plan that holds
one. A mutant whose own code changed is in its package, which clause 1 selects. A mutant that did
not compile at C and compiles at H is in a marked package, or is a `none`-plan mutant of a marked
unit-test target. A token-free line changes nothing the compiler reads (step 3), and a line whose
place changes is read as changed. A file no root reaches, a build input, or a base that is not C
runs every mutant. A missed mutant that a change makes caught keeps its miss from C. That fails
closed.

**The package rule.** A change in package P selects:

1. every mutant in P and in every workspace package that depends on P, directly or not, dev and
   build dependencies included, through packages outside the workspace too;
2. every mutant whose plan at C holds a test of P or of such a package, or a test whose package the
   map does not name;
3. every `all`-plan mutant of a selection that holds such a test.

Each is selected as `package`. The reason names the first marked package, in directory order, that
the mutant's package is or depends on, or whose test its plan holds. Its cause is the first line
that marked that package: in the diff's order of files, the base lines before the head lines, a
rename or an include after the file's lines, and the lines that changed place last. **This said
"the cause of the first change that marked P". That was wrong:** it named no order, and the reason
names one package of several (the correctness review of `04ee752`).

**A package's dependents come from the resolved dependency graph.** They are the workspace members
that reach P by any chain of dependencies in `cargo metadata`'s `resolve`, through packages outside
the workspace as well. `--no-deps` metadata holds no such package (Measured 29). The graph is read
once, lazily, by `cargo metadata --format-version 1 --locked`, without `--no-deps`. `--locked`
keeps the tree's `Cargo.lock` unwritten. A tree with no `Cargo.lock`, or one out of date with its
manifests, gives no graph: `cargo metadata --locked` exits 101 there (Measured 29). A scoped run
then runs every mutant (`dependency_graph`). `compile_time_packages`, which decides which packages
the schema leaves out, walks the same graph, and without it walks the workspace's own manifests
as before (Open question 24). No tree under `testdata/` holds a `Cargo.lock`, so a refusal there
would stop every schemata run of the suite. **Both walked only the workspace's own
manifests until 2026-12-07. That was wrong:** a member that depends on an excluded path crate,
which depends on another member, was not that member's dependent, and a change to the second
selected none of the first's mutants (Measured 28, F3).

**Clauses 2 and 3 are wider than Kane's statement of 2026-12-03, which named clause 1 only.**
Clause 1 alone fails open: a change in P can weaken a test of P, and that test can be the only
killer of a mutant in a package P depends on. rbp's `codegen` invocation is that case. Its mutants
are in `jast-format-codegen`, and its tests are `jast-format`'s (rbp decision 6). A change outside a
body in `jast-format` would select no `codegen` mutant under clause 1. Kane confirmed both clauses
(Open question 9).

**A file another crate includes as data.** A `.rs` file that an `include_str!`, `include_bytes!` or
`include!` with a literal path names, in a crate that does not otherwise reach it, is that crate's
data. A change to it also takes the including package's package rule (`included_file`). rbp's
`backend-core` reads `apps/yunyun/src/client.rs` this way in `application/portal_auth.rs`, and
does not depend on `yunyun` (adversarial MEDIUM 1, read at `8f7deccb`). The trees record each such
literal, resolved against the file that holds it.

**The map check, kept from the first design: a mutant whose position and description match no
mutant of the map runs full (`mutant_not_in_map`).** A mutant on a changed line, or in a marked
package or one of its dependents, is selected before this check, so its position is never looked
up. Every other candidate's position is looked up, because clauses 2 and 3 and the target rule read
its plan. **This said a mutant the package or target rule selects is never looked up. That was
wrong for the target rule and for clauses 2 and 3:** they select by the plan, which the position
finds. **`unobserved_change` was the other check. The decision of 2026-12-07 deleted it:** only a
body mark read it.

**`lagged_span` and `test_not_in_tree` are deleted.** Each bridged the map's tree C and the
branch's base B. The diff now starts at C (`base_differs`), so neither checks anything.

**A reason's precedence** is `in_diff`, then `package`, then `target`.

**This part was wrong until 2026-12-03.** It resolved each kind of change by a rule of its own: a
named item to the functions that name it, a `use` or `mod` to the modules it reaches, a derived
type by the type-name rule, a caller by its resolved path or unique method name, a new item by
three displacement shapes, and a new impl or derive to the `none` plans it can make viable. Any
kind those rules did not list marked nothing. That default failed open, and three reviews found
kinds it missed (the first decision). The rules, their full inputs and their tests are deleted.
**The item rules of the second decision repeated that failure one level down.** Their default was
the package rule, not "marks nothing". But each held only for an item that opens no channel past
its name, and that condition was itself a list. The fifth review found six entries missing from
it. The decision of 2026-12-04 deletes them.

#### What the rule does not see

Each row is a residual of the rules' claims, not a kind they fail to list. rbp has no
`inventory`, `linkme`, `#[no_mangle]` or `#[export_name]` in `apps` or `packages` (re-derive with
`grep -rlE 'inventory::|linkme|distributed_slice|no_mangle|export_name' --include='*.rs' apps packages`).

| Residual | Why the rule allows it | Closed in a consumer by | What brings it back |
|---|---|---|---|
| A test that reads a `.rs` file at run time through a path it builds | the trees place a `.rs` file by the crates that compile it. A token-free change to it marks nothing at all. rbp has two such tests: `apps/yunyun/tests/wire_is_current.rs` and the layering check in `apps/backend-core/src/lib.rs`. The layering check runs no mutant's code. The drift gate compares the file with what the code generator renders, and its baseline at H must pass, so a mutant that changes the rendered text still fails it | a test that reads source with a literal `include_str!` path, which the trees already resolve, whatever the change holds. Converting rbp's two tests closes the row for rbp | a consumer test that kills a mutant by a source file's text |
| A token-free line, added or removed, that moves a later line read by `line!()`, `column!()`, `Location::caller()` or a panic message | a position is not behaviour the tests are meant to pin. A line that holds a token takes its package's rule, which re-runs every reader in the package and its dependents | a test that pins a source position pins an incidental value, which rbp's Testing Methodology forbids. rbp has no `line!()`, `column!()` or `Location::caller` in `apps` or `packages` today | a test that asserts a source position |
| A test that runs another package's code through a process it starts by path, with no dependency edge to that package | the package rule follows Cargo's dependency graph | each spawning test stays in the package that builds the binary, where `CARGO_BIN_EXE_*` is available, or in a package that declares the dependency. rbp's spawns are all `CARGO_BIN_EXE_*` from its own package | a consumer test of that shape |
| A test that shares state with a test of another binary through the file system, a port or a process it starts | the target rule re-runs only its own target's plans. Test binaries run one after another, so such state outlives a binary only when a test leaves it behind | hermetic tests: no fixed paths, ports or process environment shared between tests. rbp has no `env::set_var` in `apps` or `packages`. Its temp-directory sweeps reap on age | a false kill or a masked kill traced to shared state. Open question 11 |

The consumer-side gates in the column above are rbp's to add, in rbp's split and code-quality
design item. They become `maintainable-rust` guidance only after rbp measures the speedup (Open
question 13).

**This table held three rows the decision of 2026-12-07 removes.** A macro the tree does not
define, whose expansion in a body emits an item past the function, and a body edit that changes
the hidden type of an `impl Trait` or `async` return, were residuals of the body rule. Each now
takes the package rule, and Cargo compiles the expansion and the type into nothing outside the
package and its dependents. A body edit that makes the tests interfere when run at once was a
residual of the verdict's reuse, which is deleted. The fourth row above replaces it: interference
between tests of one binary is re-measured by the concurrent baseline every scoped run now runs.

**This table held a row for a test added that masks a kill through shared run-time state, and a
row for a name that `paste!` or `concat_idents!` builds. The decision of 2026-12-04 removes both:**
a new test takes the target rule, which re-runs what its target's tests executed, and no rule reads
a name now.

### Part 3: macros

**No rule of its own.** A `macro_rules!` definition or a macro invocation in production code takes
the package rule (Part 2, step 5). One in test-only code takes the target rule (step 4). Whether a
tree defines the macro, and by which name, no longer matters. **This part sent an invocation inside
a body to the body rule when no tree defined the macro, and to `item_in_body` when one did. The
decision of 2026-12-07 deleted both with the body rule.** Step 5 knew a tree macro only by its
definition's name, so `use make as mk;` hid one from it (Measured 28, F4).

**This part resolved an item-position invocation to the definition's extent, by probe (b), and an
expression-position invocation to the functions that name it. Both rules are deleted:** they missed
an invocation inside an `impl` (probe `p11`) and a new invocation that emits an impl (probe `p1b`).
`PROBED` is deleted with them.

### Part 4: files no crate root reaches

**A changed file that is not a build input, and that no crate root of a workspace member reaches at
B or at H, runs every mutant (`unreached_file`).** That is every file that is not Rust, a `.rs`
fixture, and a file of a package outside the workspace. A test can build any path at run time, so
no rule can say which test reads such a file.

**A consumer leaves out of the diff the paths it has shown that no test reads.** The fork holds
nothing of any one consumer, so it cannot hold that list (the portability rule). Each of rbp's last
20 code merges changed a file outside every package (Measured 23), so this matters at once (Open
question 8).

**This part resolved such a file through the string literals that name it. That was wrong:** a
literal names a path only when the scanner can normalize it, and `.join("../../fixtures")` from a
package two levels down named nothing (probe `p6`). A file of `deep`, a path dependency of an
excluded path dependency, was in no package the reader knew, and marked nothing (probe `p10`).

### Part 5: selection reasons

rbp decision 5. The values are in Interfaces. A full run records its input once at the top of
`scope`. Every mutant's reason is `full` with that input. The reason sits on the mutant's record
itself, not inside its coverage selection, which exists only when the run collected coverage.

### Part 6: the front half

rbp decision 17, steps (a) to (d), in that order. `--base-coverage` collects coverage whenever
`llvm-tools` is present, whatever the `Auto` cost model would decide, because step (c) and the
plans need it. `--base-coverage` with `--test-selection=all` is refused.

| Step | What the scoped run does | Falls back to today when |
|---|---|---|
| (a) | takes the env-cleared list from the map. It runs the concurrent baseline or the jobs probe, as an unscoped run does. An env-cleared executable that appears during the mutants and that the map does not hold sends every missed mutant to the classic path before it is reported. The map lists env-cleared paths relative to the scratch target directory, so they compare across runs (Measured 9). **This step also took `concurrent_baseline_passed` and `test_jobs` from the map, and skipped the concurrent baseline and the jobs probe, when every mark was a body edit of production code that is not test support. The decision of 2026-12-07 deleted that reuse with the body rule:** with no body mark, only a diff that marks nothing could reuse the verdict, and such a diff selects only a few `in_diff` mutants (Approach, Decision, 2026-12-07). The test-support reading of `cfg(any(test, …))`, which adversarial MEDIUM 2 added for the reuse, is deleted with it | never |
| (b) | baselines the selected mutants' plan tests, captured and replayed as today. A kill by a test outside that set counts only after the command it failed in passes unmutated: the same replayed command, with the same test filters. That run happens on the command's first such kill and is kept for the run. A test name that two programs of one target passed proves nothing, because a kill names a test by its target and name only. **The passed set was keyed by target and name alone. That was wrong:** a library's unit test proved a binary's unit test of the same name. A fallback mutant on the classic path does the same: after the lab removes the mutant, it runs the same `cargo test` argv once in that build directory. The timeout reads the larger of this baseline's seconds and the map's | never. With no plan test, the baseline captures the test commands and runs no test. The lazy baseline proves every killer |
| (c) | collects coverage for every test the map does not list, and for no other. No rule marks a test for collection. A package-rule or target-rule mutant runs its plan at C, and the confirm path runs the whole suite when a plan passes. A mutant's plan is its plan at C plus those tests that execute it now. A mutant with no plan at C, such as one on a changed line or in a new function, takes its plan from this collection alone, because the narrowed baseline (step (b)) runs only plan tests the map lists. Without the new tests, a new function's mutants would get no plan that names the test that covers them. A mutant with no plan at C and no collected test runs the full suite. **This step said it collects only the tests a body mark reaches, and that a narrow collection costs time and never a kill. That was wrong:** the code collects every test the map does not list, and a new function's plan reads them (Open question 19, answered 2026-12-07). **It also collected changed tests until 2026-12-04, and the tests a body mark reached until 2026-12-07.** Neither rule exists now | collection fails. Then every selected mutant runs the full suite, as `NoCoverage` does today |
| (d) | seeds the scratch build from a dependency build kept across runs | its probe (plan Task 19) shows less gain than its stale-cache risk. Then the step is not built |

**Step (b) proved a killer alone. That was wrong:** a test can pass alone and fail in the command
it ran in, because of another test in the same process.

## Interfaces / contracts

**`--base-coverage <FILE>`.** Requires `--in-diff`, whose diff starts at the map's tree. Refuses
`--test-selection=all`. Reads a map.
Refuses with exit 1 a map it cannot read as JSON, or one with no numeric `version`. Another
`version` or `cargo_mutants_version` runs full (`version_differs`). So does another
`cargo_mutants_commit`, when both builds know theirs. **This said the version alone. That was
wrong:** two builds of `27.1.0+omnith.4` from different commits read each other's maps. A diff
whose base side is not the map's tree runs full (`base_differs`). Otherwise it replaces the
`--in-diff` filter with the selection below. With `--list` it prints the
selection. With `--list --json` each entry gains `selection_reason`. It adds no configuration key.

**`mutants.out/coverage.json`**, written atomically at the end of every full run that collected
coverage (Part 1):

| Field | Holds |
|---|---|
| `version` | `2`. A change to any field bumps it. Version 2 added `toolchain` and `build_inputs`, and dropped `selections[].functions`, `selections[].complete`, `test_jobs` and `concurrent_baseline_passed`. No map of version 1 was released, so the two changes share one bump |
| `cargo_mutants_version`, `cargo_mutants_commit` | the version string, and the commit or `null` |
| `arguments` | the arguments that shape the population and the tests, one form each, from clap's matches, package selection excluded |
| `packages` | the names of the packages the run resolved, sorted |
| `config_hash` | FNV-1a 64 of the configuration file the run loaded, or `null` |
| `machine` | `os`, `arch`, `logical_cpus` |
| `toolchain` | `rustc_commit` (`rustc -vV`'s `commit-hash`, or `null`), `rustflags` (the first set of `CARGO_ENCODED_RUSTFLAGS`, `RUSTFLAGS` and `CARGO_BUILD_RUSTFLAGS`, or `null`), `target` (`CARGO_BUILD_TARGET`, or `rustc`'s `host`), `env` (each `CARGO_PROFILE_*`, each `CARGO_TARGET_*_RUSTFLAGS`, `RUSTC`, `RUSTC_WRAPPER` and `RUSTC_WORKSPACE_WRAPPER` the fork was started with, by name) |
| `build_inputs` | FNV-1a 64 of the build inputs Part 1 lists, as 16 hex digits |
| `baseline_test_seconds`, `test_timeout_seconds` | from the run |
| `env_cleared_executables` | paths relative to the scratch target directory |
| `outcomes` | counts of caught, missed, timeout, unviable and success |
| `files` | for each file the tree indexes, `lines`: one 16-digit hex FNV-1a 64 per line, without its line ending |
| `selections[]` | `key` (the `cargo test` argv), `tests[]` (`package_dir`, `target`, `source`, `name`, `seconds`, `result`) |
| `mutants[]` | `file`, `span`, `description`, `selection` index, `plan`: `{"tests": [..]}`, `"all"` or `"none"` |

A fallback mutant's plan is the test that first failed for it. A kill in the confirm path adds its
killer to the plan. A `none` plan is a mutant proven unviable, or one whose code no test executed.
**This table also held `selections[].functions`, each function's extents, path and tests,
`selections[].complete`, `test_jobs` and `concurrent_baseline_passed`. Only the body rule and the
verdict's reuse read them, so the decision of 2026-12-07 drops them with both.** A killer's link to its function, which a killer in a child process needed, goes with
them: the killer stays in its mutant's plan.

**Selection reasons.** `schemata.json` → `mutant_tests[].selection_reason` for an embedded mutant,
`fallback_mutants[].selection_reason` for a fallback mutant, and `selection_reason` in
`--list --json`:

| `kind` | Other fields | Meaning |
|---|---|---|
| `in_diff` | | the mutant is on a line the diff changed |
| `package` | `package`, `cause` | the diff changed production code of `package`. The mutant is in that package or one that depends on it, or a test of those packages executed it at C. `package` is the directory from the tree root, `.` for the root. `cause` is `{"kind", "file", "line"}`, with `kind` one of `production`, `place_changed` and `included_file`, or `{"kind": "renamed_file", "file", "base_path"}` |
| `target` | `package`, `source`, `cause` | the diff changed test-only code of the test target at `package` and `source`. A test of that target executed the mutant at C, or the mutant is a `none`-plan mutant of that crate. `cause` is `{"kind", "file", "line"}`, with `kind` one of `test_only` and `place_changed` |
| `full` | `input` | the run selected every mutant, because of `input` |

`line` is the line on the side the cause was read at: a base line for a deleted line, a head line
otherwise. **This table held the `test`, `unplanned` and `unreached` reasons, and the causes
`outside_body`, `item_in_body`, `compile_time` and `unknown_function`. The decision of 2026-12-07
deletes them with the body rule.**

**Full inputs**, each with the file, line or item it concerns: `version_differs`,
`arguments_differ`, `config_differs`, `machine_differs`, `toolchain_differs`,
`build_inputs_differ`, `base_text`, `parse`, `unreached_file`, `build_input`, `base_differs`,
`dependency_graph` and `mutant_not_in_map`. **It held `unobserved_change` until the decision of 2026-12-07.** **This list held `lagged_span` and
`test_not_in_tree`, and the reasons held `changed_since_map`. The second decision of 2026-12-03
deletes them:** the diff starts at the map's tree.

**This list and the reasons table held thirteen more inputs, the `because` field and the
`displaced` and `newly_viable` reasons. The decision of 2026-12-03 deletes them:** each belonged
to a rule that enumerated a kind of change, and the package rule or `unreached_file` now covers
that kind.

**`schemata.json` → `scope`**: the map path, the mode (`scoped` or `full`), the full input if
any, the count of selected mutants by reason kind, and `front_half`: which of steps (b) and (c)
ran, with their tests and seconds. `method_callers` is gone with the caller rule.
`front_half.concurrent_baseline` is gone with the reuse of the map's verdict.

**The 3-question gate** for `--base-coverage`:

| Question | Answer |
|---|---|
| The second implementation that justifies it | it serves `jast-platform` and orbweaver (Kane, 2026-12-01). Without a map the mode is today's `--in-diff` |
| The deletion criterion | long-lived. It is a selection mode, not a rollout flag |
| Throwaway prototype? | no |

## Acceptance criteria

1. Every test the plan names exists, was watched failing first, and passes. The tests that need
   `llvm-tools` say `SKIPPED` without it. They fail in CI.
2. Measured 15, 16 and 19 record probes (a) to (c). No rule reads them after the decision of
   2026-12-03, and `PROBED`, `Probed` and the sysroot scan are gone. Measured 22 records the
   adversarial probes at `abf4e31`. Each is a regression test that selects the mutants at stake
   with a `package` reason or a full input. Adversarial HIGH 1 of `d013e25` is a regression test
   that selects its mutant from a diff that starts at the map, and runs full from any other base.
   A test-only change selects its own target's mutants and no other target's (plan Task 26).
   Measured 28 records the soundness review's probes F1 to F5 of `04ee752`. Each probe that showed
   a mutant missing is a regression test through `select` or `--list` that selects that mutant
   (plan Tasks 28 and 30 to 33). F4's step is deleted, so it has none.
   **This criterion required `PROBED` and the `rust-src` scan to be read and tested. The decision
   withdrew both. It then required that a test added select nothing. The decision of 2026-12-04
   withdrew that.**
3. `cargo fmt --all --check`, `cargo clippy --all-targets --all-features -- -D warnings`,
   `cargo +1.88 check --all-targets` and `cargo nextest run --all-features` pass.
   `cargo mutants --in-diff` over the branch's diff, with the arguments of the fork's CI job, ends
   with no missed mutant, or each miss is answered in `impl.md`.
4. `NEWS.md` and the book describe `--base-coverage`, `coverage.json`, Part 2's table, the
   target and package rules, the reasons and the full inputs. The book says that the diff starts
   at the map's tree, that a production change runs its package and its dependents, so package
   boundaries decide its cost, that a test-only change reaches only its own test target, that a
   comment change selects nothing and a doc-comment change takes its item's rule, that a file no
   crate root reaches runs every mutant, and that a consumer leaves out of the diff the paths no
   test reads. **This criterion named the body rule until the decision of 2026-12-07.** **This criterion said the book names a renamed function as a full run,
   and fixtures that bundle many types as what widens a selection. Both described rules the
   decision of 2026-12-03 deletes. It then named item and `use` rules, which the decision of
   2026-12-04 deletes.**
5. The fork's version is `27.1.0+omnith.4`, and `jast-platform` can pin the merge commit.
6. Measured 27 holds what plan Task 37 measures with maps: the settled pathspec, the predicted-full
   control and its mode, and for each of rbp's last 20 merged code pull requests the size of its
   test side's target-rule selection of `core` against the full population, with the machine class
   of each map. **This criterion named Measured 26 and plan Task 28, and a scoped count per merge.
   Measured 25's restatement predicts every whole merge full, so only the test side is left to
   measure. It also named each selection's `complete` flag, which the map no longer holds.**

`jast-platform`'s own acceptance criteria, such as the #516 selection and the before and after
gate times, run in its item against the pinned rev.

## Out of scope

**This table held three rows the decision of 2026-12-03 removed.** A new method beside an `&self`
one, an impl for `&T`, inference into a derived type and a derive outside the companion table are
each a change outside a function body, so the package rule takes them.

| Item | Why not now | What brings it back |
|---|---|---|
| Folding struct-field and `impl Trait` fallback mutants into the schema | rbp's Out of scope and its Open question 6 | `jast-platform` measures its gain after this item |
| A consumer's triggers, map transport and per-invocation decision | rbp decisions 6, 7, 9 and 10 are `jast-platform`'s | never in this fork |
| The residuals of the rule | Part 2, What the rule does not see | the row's own criterion there |
| A cross-version map | the map records the version. Another version runs full | a consumer that cannot afford a full run after each fork bump |

## Open questions

1. **`rust-src` on the gate machines. Answered by Kane on 2026-12-01, and withdrawn by his
   decision of 2026-12-03:** no rule reads `rust-src` now. rbp need not pin it.
2. **rbp decision 9's line-hash check, and the diff rbp passes. Answered by the second decision
   of 2026-12-03:** the fork checks that the diff starts at the map's tree (`base_differs`), so
   rbp's check repeats it. rbp passes `git diff C H`, with C the map's commit, in place of
   `git diff B H`. Decision 2's lag rule goes with the fork's. Decision 9's bound on C..B stays:
   every change between C and B is now a change of the diff, so a lagged map makes a wider
   selection, and the bound limits that. Owner: rbp's Phase B design.
3. **A change to a derived item. Answered by Kane on 2026-12-02, and superseded by his decision
   of 2026-12-03:** a change to a derived item is outside every function body, so the package rule
   takes it. The answer of 2026-12-02 was: adopt the type-name rule,
   resolved as the caller rule resolves a path, with three hole fixes: generated companions,
   `type` aliases, and `macro_rules!` that emit a derived type (Part 2, Measured 17). The full
   fallback stays only where T\* cannot be computed. **This question first recommended accepting
   the fallback unmeasured. That was wrong:** it fired on 16 of 25 `core` replays.
4. **Step (d)'s configuration key. Answered by the probe on 2026-12-02:** no key. Seeding saves
   about 1.5% of a scoped run's front half against a 25% threshold, so step (d) is not built
   (Measured 21).
5. **A derive outside the companion table that generates a type. Moot since 2026-12-03:** the
   companion table is deleted, and a derive is outside every function body.

6. **Inference into a derived type. Answered by Kane on 2026-12-02, and moot since 2026-12-03:**
   the type-name rule is deleted. The answer of 2026-12-02 was: record the hole, and add the
   narrow rule for a deserialize assigned into a field (Part 2, rule 3; Measured 18). The other
   inference shapes stay unmarked. **This question recommended measuring the wholesale rule
   before deciding.** It was measured: 0 residual tests, at +26% worker seconds.

7. **The sandbox check when the narrowed baseline runs no test.** A process that runs the schema's
   code with the mutant id records it. With none, every mutant falls back as
   `markers_not_recorded`. A narrowed baseline with no plan test runs no process, so a scoped run
   skips the check then (plan Task 17). The map's run made the check with the same arguments on
   the same target, but the map does not record its verdict. A tree whose map run fell back
   every mutant for this reason would then run its scoped mutants embedded, and report them
   missed. **Recommendation:** record `baseline_processes > 0` in the map, as
   `markers_recorded`, and fall back in a scoped run when it is false. Plan Task 35 bumps the map
   to version 2, so the field can ride in that bump. Owner: Kane.

8. **Which paths a consumer leaves out of the diff.** Part 4 runs every mutant on a file no crate
   root reaches. Each of rbp's last 20 code merges changed one (Measured 23), mostly `docs/work`.
   The fork cannot hold a consumer's list (the portability rule). **Recommendation:** rbp's
   Phase B design names a pathspec of paths no test reads, such as `docs/`, `.github/` and
   `.claude/`, and proves each by a search of its test sources. A path a test reads, such as
   `contracts/openapi.yaml`, stays in the diff and runs full. `infra/` and `scripts/` cannot be
   left out whole: rbp's tests read files under both by literal path (Measured 25, Three inputs).
   Plan Task 37 settles the list for `scripts/` and for each `infra/` file before it builds a map.
   Owner: rbp's Phase B design, with Kane's approval.
9. **The package rule's clauses 2 and 3. Answered by Kane on 2026-12-03:** keep both. His
   statement of that day named the package and its dependents. Part 2 adds the mutants a test of
   those packages executed, because rbp's `codegen` invocation fails open without them.
10. **Maps for the measurement. Answered by Kane on 2026-12-03:** measure both on his machine and
   in CI. A map scopes only a run on its own OS and architecture (`machine_differs`), so plan Task
   37 counts each map on the machine class that built it. The CI half needs Postgres and versitygw
   as service containers, as rbp's `core` invocation runs with `pg-tests,s3-tests`
   (adversarial MEDIUM 3).
11. **The rule's residuals. Answered by Kane on 2026-12-03:** accept the four, with their
   re-entry criteria. **The decision of 2026-12-07 changes the table.** It removes three rows: a
   dependency's macro that emits an item past a body, a body edit that changes a hidden return
   type, and a body edit that makes the tests interfere. It narrows the line-position row to
   token-free lines. It adds one row: a test that shares state with a test of another binary
   through the file system, a port or a process, which the target rule does not re-run. **Kane
   accepted the new table on 2026-12-07**, with hermetic tests as the consumer's gate.
12. **Narrowing or a split of `backend-core`. Answered by Kane on 2026-12-04:** build no
   production-side narrowing. The rule runs `core` full on all 20 of rbp's last 20 code merges, and
   the narrowing bought 2 or 3 of them at the cost of six HIGH holes (Approach, Decision,
   2026-12-04). The split is rbp's question, in its coming design item on splitting `backend-core`
   into packages, with Measured 25's module table as its input. **This question recommended
   building the narrowing rules in this item.** Owner of the split: Kane, in rbp.
13. **The residuals of 2026-12-03 and 2026-12-04. Answered by Kane on 2026-12-04, with a
   direction:** for each residual, ask whether well-engineered modular code can hold it, and cover
   the bases. The orchestrator's analysis for rbp is the column "Closed in a consumer by" in Part 2,
   What the rule does not see. Each row keeps its re-entry criterion. The sentence under that
   table says who adds the consumer-side gates. The rows themselves: an attribute macro on a
   function joins row 1. A test that reads a `.rs` file at run time is new; rbp has two such
   tests, which change no verdict (the row says why). The hidden type of an `impl Trait` or
   `async` return is new on 2026-12-04. The decision of 2026-12-04 removes the rows for a test
   added that shares run-time state and for a name a macro builds.
14. **The crate as the unit of the package rule.** Cargo builds a package's binaries on its
   library, never the reverse. So a change outside a body in a binary's crate can reach that
   binary and the package's integration tests, which run it, and not the library. 2 of the 20
   merges, `af30a440` and `e814ddc9`, change only `backend-core`'s `legacy_import` binary outside
   a body, and would scope under a crate rule (Measured 25). **Recommendation:** decide it with
   rbp's split item (Open question 12), because both change the unit of the package rule. Not
   planned until then. Owner: Kane.
15. **Plan Task 37's maps. Answered by Kane on 2026-12-04:** accepted. Task 37 builds one map
   per machine class, at the newest merge's base: one on Kane's Mac, and one on CI Linux. It reads
   each merge's test side from that map with a diff that touches the same test targets, and uses
   the newest merge's whole diff as the control. The CI map is built by a new dispatch-only
   workflow in `jast-platform`, with Postgres and versitygw as service containers. Kane approved
   that workflow. It lands in its own reviewed pull request in `jast-platform`, which Task 37
   Step 7 opens. The task was numbered 30 until 2026-12-07. His direction before the answer was: build maps only for the merges the rule
   predicts target-only or scoped on the test side, plus one predicted-full control. Under column
   T that is every merge, because every test side takes the target rule (Measured 25). A
   target-rule selection depends on the target and on the map, not on the merge. A map per merge
   adds only the lag between the bases.
16. **Two choices that Kane's statement of 2026-12-04 does not name. Answered by Kane on
   2026-12-04:** keep both. (a) A line that holds no token marks nothing (Part 2, step 3). (b)
   Every item nested in a body takes the package rule, whatever its kind (step 5), where the old
   step 6 sent only the kinds it listed. Neither lists a channel: the first reads tokens, and the
   second reads whether an item is there. Without the first, a comment edit outside a body runs
   its package. Without the second, the body rule needs the list H5 broke. **(b) is moot since the
   decision of 2026-12-07:** the body rule and its step 5 are deleted. (a) stands, and the decision
   on comment-only lines builds on it.
17. **A rename with no edits runs every mutant.** Part 2's reader runs a `.rs` patch with no hunks
   full (`base_text`) before it reads a rename. So a pure rename never reaches the rename rule.
   Probed on Task 25's tree: `Changes::parse` of a `similarity index 100%` rename gives
   `whole_file: true` with no lines. That fails closed. Such a patch's base text is its head text,
   so the rename rule, the package rule for the packages of both paths, would hold it and select
   less. **Recommendation:** a narrowing for later. Read a pure rename's base text as its head
   text, and send it to the rename rule. Not planned. Owner: the orchestrator. **Closed by the
   decision of 2026-12-07:** the correctness review's rename finding folds it. Part 2's reader
   reads a pure rename's base text as its head text. Plan Task 33 builds it.
18. **The body rule's lookup by extent.** Part 2 finds a body mark's records by path, else by
   extents that overlap its lines. `build_map` gives a record the path of the function that holds
   its first extent's first line. So a record whose extent overlaps a function's lines has that
   function's path, unless its first extent lies outside every function and a later one inside.
   No map shape in this repository's tests or rbp's is known to do that. A map whose paths are
   all `null` has no files, so `base_differs` runs it full first. Plan Task 26's targeted
   mutation run left four mutants of the fallback missed, because no selection test can reach
   it with a map `build_map` would write. **Recommendation:** delete the fallback in Task 27. A
   function the map then finds by no path takes the package rule (`unknown_function`), which
   selects more, never less. Owner: the orchestrator. **Answered by the orchestrator,
   2026-12-04: delete the fallback.** Plan Task 27 deleted it. `map_functions` finds records by
   path only. **Moot since the decision of 2026-12-07:** the body rule, `map_functions` and the
   map's function records are deleted.
19. **Step (c) still collects new tests.** Part 6 says step (c) collects only the tests a body
   mark reaches, and withdrew the collection of changed and new tests on 2026-12-04.
   `wanted_test` in `src/schemata/mod.rs` still collects every test the map does not hold. After
   plan Task 26, `coverage_scope_run_collects_coverage_only_for_changed_new_and_marked_tests_in_coverage_scope_tree`
   passes unchanged: a new test in `app/src/lib.rs` is collected, beside the marked
   `add_small_numbers`. No plan task changes it. **This said the collection costs time and never
   a kill. That was wrong:** the answer below shows a plan that reads it.
   **Recommendation:** decide whether step (c) keeps the new tests, then make the code, the test's
   name and Part 6 say the same. Owner: the orchestrator. **Answered by the orchestrator,
   2026-12-04: make the code agree with Part 6, if no selection decision reads coverage from a new
   test.** Plan Task 27 checked that first, and one does. So the code is unchanged, and this
   question stays open. `scoped_plan` in `src/schemata/mod.rs` builds a mutant's plan from the
   collected tests that execute it. For a mutant with no map record, or with a `none` plan, the
   collected tests are its whole plan. A new function with a new test is that case. Read from the
   code, not run: without the new test the plan is `uncovered`. The narrowed baseline runs only
   map plan tests, with `--exact`, so `ran_in_baseline` is false. With
   `CARGO_MUTANTS_COVERAGE_CONFIRM` at its default, `reached`, the run then reports the mutant
   missed without running a test. Probed on Task 27's tree: with
   `wanted_test` returning `false` for a test the map does not list, the four `add` mutants of
   the test above run 1 selected test, not 2. The new `add_large_numbers` leaves their plans.
   Part 6 step (c)'s claim that a narrow collection "costs time and never a kill" holds only for
   mutants whose plan at C is a list of tests. Owner: the orchestrator. **Answered by Kane and the
   orchestrator, 2026-12-07: keep the code.** Part 6 step (c) now says it collects every test the
   map does not list, and why. Plan Task 28 renames the test so its name no longer says "changed",
   and makes it assert the property: a new function that only a new test covers gets a plan that
   names that test, and its mutants are caught. The related gap is Open question 20.
20. **An edited test that newly reaches an older function.** A test-only change takes the target
   rule, which selects the mutants whose plans at C hold a test of the target. An edited test can
   now execute an older function whose mutants' plans hold no test of that target. Such a mutant is
   not selected. If it was caught at C, its killers are unchanged, so it stays caught. If it was
   missed at C and the edited test now kills it, the run keeps the miss from C. That fails closed:
   a stale miss, never a false pass. The shared-state exception is Part 2's new residual row. Read
   from the rules, not run. **Answered by Kane on 2026-12-07:** accepted as a known limitation.
   It fails closed: the stale miss is reported, and a miss sends the user to a full run. Re-entry
   criterion: plan Task 37's measurement on rbp shows the case is frequent. Then a later item
   collects the coverage of a changed test in step (c) and adds the mutants it now executes, at
   the cost of running each changed test once more.
21. **What the fork needs for sharding.** Kane chose sharding as the main efficiency fix on
   2026-12-07. rbp designs it in its own item, `mutants-sharding`. Questions for the fork, not
   designed here: whether shards can share one build of the tree, and whether `--shard` works with
   schemata and with `--base-coverage`. Part 1 already makes a run with `--shard` write no map.
   Owner: Kane, in rbp's `mutants-sharding`.
22. **Option 2s for doc comments.** The decision on comment-only lines adopts option 1: a
   doc-comment line takes its item's rule. Option 2s, a doc line that marks nothing when its item
   and every item around it carry no attribute but doc comments, no macro invocation holds it, and
   neither side's doc text holds a code block, needs no list. Measured 30 shows doc comments are in
   72 of rbp's 84 comment-only file changes, but not how many of those 2s would clear. A doc line
   on a field of a derived type, or on any item with an attribute, stays with its item's rule
   under 2s. **Answered by Kane on 2026-12-07:** option 1. Only a `//` or `/* */` comment is no
   change. A doc comment takes its item's rule. Option 2s is closed, and is not built.
23. **A doctest's name holds its line.** rustdoc names a doctest by its file and line, such as
   `src/lib.rs - f (line 12)`. A token-free line added above it renames it, and selects nothing. A
   mutant whose plan at C names that doctest, from a confirm-path kill, would then run a plan test
   whose filter matches no test. Not probed: reading the code does not show what the narrowed
   baseline does with a filter that matches nothing. **The probe:** a map of a tree whose only
   killer of one mutant is a doctest, then a scoped run of a diff that adds a `//` line above the
   doctest. Record the mutant's outcome. Owner: the orchestrator.
24. **The resolved graph needs an up-to-date `Cargo.lock`.** Part 2 reads the graph by
   `cargo metadata --locked`. A tree with no `Cargo.lock`, or one out of date with its manifests,
   gives none. A scoped run of such a tree runs every mutant (`dependency_graph`), and
   `compile_time_packages` falls back to the workspace's own manifests, so F3's compile-time half
   stays open there. Without `--locked`, `cargo metadata` would write the user's `Cargo.lock`.
   **The option:** read the graph in the scratch copy the run already builds in, where a written
   lockfile harms nothing. It costs one more `cargo metadata` in the copy, and resolution there may
   need the network. **Answered by Kane on 2026-12-07:** when the graph cannot be read, a scoped
   run goes in full (`dependency_graph`). That is the fallback this part already has. rbp commits
   its lockfile, and `cargo build` writes one in any tree it builds.

## Dependencies

None in this repository. `jast-platform`'s `mutation-gate-scope` waits on this item's merge for
its `merge-gate` tasks.
