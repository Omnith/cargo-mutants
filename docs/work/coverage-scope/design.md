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
fork selects the mutants the diff can affect. For an edit wholly inside a function's body, that is
the changed lines' mutants and every mutant whose tests executed the function on the main branch.
For any other change in a Rust file, it is every mutant of the file's package and of the packages
that depend on it. It records why it selected each mutant. When it cannot place a change in a
package, it runs every mutant and says which input. A scoped run also skips the parts of the front
half that the map already answers. **This outcome said every mutant whose tests executed a changed
or deleted line. That was wrong:** a line outside a function body, such as a new impl, is executed
by no test, and its effect reaches tests that never ran it (decision of 2026-12-03).

## Measured

Entries 1 to 18 are dated 2026-12-01, entries 19 to 21 2026-12-02 and entries 22 to 24
2026-12-03. Entries 1 to 14 were read at `16fb08b` in `~/repos/cargo-mutants-wt-cvs`, which is
the rev `jast-platform` pins. `R=16fb08b`. Entries 15 to 17 ran outside the fork. Entries 15 to 19
measured inputs to rules that the decision of 2026-12-03 deletes. They stay as the record of why
those rules existed.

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
2026-12-03 to verify the findings before the decision folds them. The probes are plan Task 24's
regression tests, Steps 3 and 4, written against the helpers the tree already has. They ran in a `git archive`
copy of `abf4e31` with its own target dir, with `assert_eq!` replaced by a macro that prints both
sides, so every row reports:

```
$ git archive abf4e31 | tar -x -C $COPY    # then add plan Task 24 Steps 1 to 3's tests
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
edit to the body is an edit to the signature's line, and takes the package rule.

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
of those packages executed at C, which Part 2 adds to Kane's statement and Open question 9 asks
him to confirm. A change the selector cannot place in a package, or a build input, runs every
mutant.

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

**Soundness now comes by construction.** The body rule rests on one claim: a line wholly inside a
function's body changes what that function does when it runs, and nothing else. Coverage records
which tests ran it. Every change outside that claim takes the package rule, which needs no rule per
kind. Each finding becomes a row the new rules cover without a case of their own. Measured 22 runs
the probes against the tree before the inversion:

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
| M1 | a test helper changes, and the scoped run reuses the map's concurrency verdict | the verdict holds only when every mark is a body edit of production code (Part 6, step (a)) |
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
| `unmapped_package`, `compile_time_package`, `Packages::depended_on` and `Packages::outside` | Part 2's packages. The package rule and `unreached_file` cover them |
| the `because` field of the `test` reason, and the `displaced` reason | Part 5. Every `test` reason is a body edit now |

**What the decision keeps.** The map's checks fail closed, as before: `version_differs`,
`arguments_differ`, `config_differs`, `machine_differs`, `lagged_span`, `test_not_in_tree`,
`unobserved_change` and `mutant_not_in_map`, the completeness of each selection (`NoProfile`), and
the concurrency-verdict gate. M1 to M3 add to them (Part 1, Part 6). The line map stays, because the
body rule and the lag checks read it. The macro probe's result stays only as Measured 16: no rule
reads it.

#### What the inversion costs

**A change outside a function body now runs its package and its dependents.** Under the old rules
such a change marked the functions that name or call what changed. So the unit of scoping is now
the Cargo package, not the module or the item. For rbp's Phase B:

| rbp's design says | After this decision |
|---|---|
| Kane, 2026-12-01, its Problem section: "the code is modular, so the gate runs what a change can affect, and a full run on a pull request is almost never needed" | true at package boundaries only. rbp's design counts 4,436 `core` mutants on `main`, all in one package. Any change outside a function body in `backend-core`, or in a package it depends on, runs every `core` mutant. Splitting `backend-core` into packages is now the lever that makes the gate modular |
| decision 8: the fork resolves a non-Rust file through the literals that name it, and rbp passes the whole diff | the fork runs every mutant on a file no crate root reaches. Each of rbp's last 20 code merges changed such a file (Measured 23). rbp leaves out of the diff the paths it shows no test reads, or every code pull request runs full (Open question 8) |
| decisions 2 and 3: callers, displacement, the type-name rule; `rust-src` in `rust-toolchain.toml` | deleted. rbp need not install `rust-src`. rbp's Phase B design rewrites the decisions that cite the deleted rules |

**How to measure the speedup that remains.** `--list` with the new rule measures it from a map and
a diff, with no build and no test run. For one pull request and one invocation:

```
cargo mutants --list --json --in-diff pr.diff --base-coverage coverage.json <invocation arguments> \
  | jq '{selected: length, by_reason: (group_by(.selection_reason.kind) | map({(.[0].selection_reason.kind): length}) | add)}'
cargo mutants --list --json <invocation arguments> | jq length
```

The first command gives the scoped count and its reasons. The second gives the full population.
The measure is their ratio per pull request. It needs a map whose tree C is the pull request's base
B, or an ancestor of B within rbp decision 9's lag bound. rbp holds no map of a past base, so the
harness first writes one: a full `--test-selection=coverage` run of the invocation at B. For `core`
that costs about one full `core` run per pull request (rbp Measured 1). Plan Task 28 runs it over
rbp's last 20 merged code pull requests, newest first, with rbp's decision 7 triggers applied
before the fork sees the diff, and stops early when five already decide the question. Measured 25
holds the result.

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
| 1. Write the map | 1 | `mutants.out/coverage.json`, version 2 | only a full run writes a map. A run that collects no coverage, or is cut short, writes none. A failed write ends the run with an error |
| 2. Read both sides of the diff. Apply the body rule to an edit wholly inside a function body, and the package rule to any other change in a Rust file | 2, 3 | `--base-coverage <FILE>`, with `--in-diff`. The `test` and `package` reasons | the package rule, with its cause. Full for a build input or a map check |
| 3. Macros | 3 | none of their own | through Part 2 |
| 4. Files no crate root reaches | 8 | the `unreached_file` input | full |
| 5. Record why each mutant was selected | 5 | `selection_reason` on each mutant and `scope` in `schemata.json`. `selection_reason` in `--list --json` | none. A run with schemata writes the record of every selected mutant. A run without schemata writes no `schemata.json`, so only `--list --json` gives the reasons. **This said every selected mutant's record is written. That was wrong:** `main.rs` passes no scope record to the classic lab |
| 6. Shrink the front half of a scoped run | 17 | `scope.front_half` in `schemata.json` | steps (a) and (c) fall back to today's step. Step (d) is not built if its probe fails. A narrowed or lazy baseline that fails refuses the run, as a red baseline does |

### Part 1: the map

rbp decision 1 sets the content. This fork differs in four places, each for a measured reason:

| rbp decision 1 says | This fork | Why |
|---|---|---|
| each source file's content hash at C | a hash of each line of every file the tree indexes (Part 2) | the fork maps C to B from the map alone (Approach, Three trees). A file hash cannot map a line |
| the tree's commit | not recorded | the fork does not read it. The consumer names the commit beside the map |
| the fork's commit and version | both. A build script runs `git rev-parse HEAD` when `git rev-parse --show-toplevel` is the fork's own manifest directory. Otherwise the commit is `null` | a `cargo install --git` build has `.git` (Measured 13). A crates.io build has not. A copy vendored inside another repository would read that repository's commit, and in a worktree `.git` is a file, not a directory |
| a mutant's name | its file, span and description, matched by position | rbp's Measured 16: an ordinal binds the wrong plan when an equal mutant is added above |

**Only a full run writes a map.** A full run collected coverage and had none of `--in-diff`,
`--base-coverage`, `--shard` or `--iterate`. Each of those cuts the population, and none is in the
map's arguments, so a map from such a run would look full to a reader. A file or function filter
(`--file`, `--exclude`, `--re`, `--exclude-re`) is kept in the arguments, so its map applies only to
a run with the same filter. **This part said every run that collected coverage writes a map. That
was wrong:** a scoped run collects coverage for its changed tests (Part 6, step (c)), and it would
have written a map of that slice.

**The reader reads two fields before the rest, and runs full when either differs.** It reads
`version` and `cargo_mutants_version` from the JSON value first. If either differs from this
build's, the run selects every mutant (`version_differs`), and the rest of the map is not read. A
change to any field of the map bumps `version`. Only unreadable JSON, or a map with no numeric
`version`, refuses the run with exit 1. **This part refused another `version` with exit 1. That
was wrong:** every field change bumps `version`, so the `version_differs` path for another fork
version was unreachable. A consumer whose stored map predates a fork bump would have failed
instead of running full.

**The machine is compared on its OS and its architecture.** A map from another OS or architecture
runs full (`machine_differs`). Plans differ by OS: a test under `#[cfg(target_os = "linux")]`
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

**Each selection records whether its coverage is complete.** It is complete when it ran no doctest,
no test lacked a profile (`NoProfile`), no mutant's file went unobserved (`FileNotObserved`), and
coverage linked every confirm-path killer to the mutant it killed. Part 2 reads it.

**The toolchain and the build inputs are compared too.** The map records `rustc -vV`'s
`commit-hash`, the flags cargo passes `rustc` from the environment, and the build target
(`toolchain`). It records a hash of the build inputs: `Cargo.lock`, every member's `Cargo.toml` and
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

### Part 2: the diff reader, the body rule and the package rule

**The reader** keeps every file the diff names, Rust or not, with its base path, its base-side
changed lines and its head-side inserted lines. A patch with no hunks marks its whole file. A `.rs`
patch with no hunks runs full (`base_text`), because its base text is unknown. A renamed file's
base lines are read at its base path in B, and its head lines at its path in H. A renamed `.rs`
file takes the package rule for the packages of both paths (`renamed_file`). **The reader kept no
base path. That was wrong:** a rename with edits resolved its base side at the head's path, where
the base has no file.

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
the directory. A `#[path]` is resolved as `rustc` resolves it. A file the trees index that `syn`
cannot parse runs full (`parse`). `build_map` indexes the same files, and gives the functions of a
file it cannot parse a `null` path. **The trees parsed only the members that hold a file the map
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

**Lines since the map.** A base file the map does not name counts as changed since the map on every
line. The map names every file the trees index at C, so such a file is new since C.

**Each changed line is classified in the tree of its own side.** A deleted base line is read at B.
An inserted head line is read at H. The first step that matches decides:

| Step | The line | Result |
|---|---|---|
| 1 | is in a build input | full, `build_input` |
| 2 | is in a file no crate root reaches on its side | full, `unreached_file` (Part 4) |
| 3 | holds no token: blank, or only a `//` or `/* */` comment that is not a doc comment | nothing |
| 4 | is not wholly inside the body of a function: a signature, an attribute or doc comment, an item, a field, a variant, a `use`, a `mod`, a `const`, a `static`, a macro definition or invocation, or any line no function holds | package rule, `outside_body` |
| 5 | is inside a body, in a nested item other than a function, or in an invocation of a macro that a `macro_rules!` of either tree defines | package rule, `item_in_body` |
| 6 | is inside the body of a `const fn`, of a function in a build script's target, or of a function in a package whose code runs at build time: a proc-macro, or a package that a build script or a proc-macro depends on | package rule, `compile_time` |
| 7 | is inside the body of a function at H that B has no function of at that path | package rule, `unknown_function` |
| 8 | otherwise | the body rule, on the innermost function whose body holds the line |

**A body** is the lines strictly between a function's opening and closing braces. A line that holds
a brace and any part of the signature is not wholly inside it. rustfmt writes every function body
on lines of its own (Measured 24), so on formatted code this loses nothing. A nested function's
signature is inside its outer function's body, and nothing outside the outer function can name it.
So the body rule takes the innermost function whose body holds the line, not the innermost
function whose lines hold it.

**The body rule.** The function's tests at C are marked: the map's records of it by path, else by
extents that overlap its lines mapped to C. Each marked test selects every mutant whose plan holds
it (`test`). A `none`-plan mutant inside the function is selected (`unreached`). An `all`-plan
mutant of a selection the mark found is selected (`unplanned`). A body mark carries the function's
own base lines, so two functions with one path in one file never share a lookup (probe `s2`). A
function the map holds no record of takes the package rule instead (`unknown_function`). The
map-lag checks below apply to a body mark only.

**Why the body rule is sound.** A line wholly inside a body changes what that function does when
it runs, and nothing else. A test whose result can change ran the function, and coverage at C
recorded every test that did, unless the selection is incomplete (`unobserved_change`, below). The
four exceptions are the steps above: a token-free line changes nothing (step 3), a nested item or
a tree macro can emit an item that reaches past the function (step 5), and code that runs when a
crate builds is not run by a test that coverage sees (step 6). A function new at H was run by no
test at C (step 7).

**The package rule.** A change in package P selects:

1. every mutant in P and in every workspace package that depends on P, directly or not, dev and
   build dependencies included;
2. every mutant whose plan at C holds a test of P or of such a package, or a test whose package the
   map does not name;
3. every `all`-plan mutant of a selection that holds such a test.

Each is selected as `package`, with P and the cause of the first change that marked P.

**Clauses 2 and 3 are wider than Kane's statement of 2026-12-03, which named clause 1 only.**
Clause 1 alone fails open: a change in P can weaken a test of P, and that test can be the only
killer of a mutant in a package P depends on. rbp's `codegen` invocation is that case. Its mutants
are in `jast-format-codegen`, and its tests are `jast-format`'s (rbp decision 6). A change outside a
body in `jast-format` would select no `codegen` mutant under clause 1. Open question 9 asks Kane to
confirm.

**Map-lag checks, kept from the first design:**

- **A marked function or test whose lines at B hold a line changed since the map runs full
  (`lagged_span`).** A change since the map may have strengthened it, and the branch may undo that.
- **A test the map names that the base tree does not hold runs full (`test_not_in_tree`).** A
  macro can generate a test.
- **A body mark that reaches no test runs full in an incomplete selection (`unobserved_change`).**
  A doctest, or a child process that wrote no profile, may have executed it. In an incomplete
  selection, a mark that does reach tests also marks the selection's tests that left no profile,
  and its doctests.
- **A mutant whose position and description match no mutant of the map runs full
  (`mutant_not_in_map`).** A mutant the package rule selects is selected before this check, so its
  position is never looked up.

**A reason's precedence** is `in_diff`, then `package`, then `changed_since_map`, then the reasons a
plan gives.

**This part was wrong until 2026-12-03.** It resolved each kind of change by a rule of its own: a
named item to the functions that name it, a `use` or `mod` to the modules it reaches, a derived
type by the type-name rule, a caller by its resolved path or unique method name, a new item by
three displacement shapes, and a new impl or derive to the `none` plans it can make viable. Any
kind those rules did not list marked nothing. That default failed open, and three reviews found
kinds it missed (the decision above). The rules, their full inputs and their tests are deleted.

#### What the rule does not see

Each row is a residual of the body rule's claim, not a kind it fails to list. None is seen in rbp
today, which has no `inventory`, `linkme`, `#[no_mangle]` or `#[export_name]` in `apps` or
`packages` (re-derive with `grep -rlE 'inventory::|linkme|distributed_slice|no_mangle|export_name' --include='*.rs' apps packages`).

| Residual | Why the rule allows it | What brings it back |
|---|---|---|
| A macro the tree does not define, invoked in a body, whose expansion emits an item that reaches past the function: a trait impl for a type outside the block, an exported macro, or a linker-registered item | the fork cannot see a dependency's expansion. `assert_eq!`, `vec!`, `format!`, `json!` and the `tracing` macros expand to expressions, which is how every in-body invocation in rbp reads | a survivor that shape caused, or a consumer that uses such a macro in a body |
| A body edit that moves a later line, read by `line!()`, `column!()`, `Location::caller()` or a panic message | a position is not behaviour the tests are meant to pin | a test that asserts a source position |
| A test that runs another package's code through a process it starts by path, with no dependency edge to that package | the package rule follows Cargo's dependency graph | a consumer test of that shape |
| A body edit of production code that makes the tests interfere when run at once | the map's concurrency verdict is reused for such an edit (Part 6, step (a)) | a false kill traced to interference. Open question 11 |

### Part 3: macros

**No rule of its own.** A `macro_rules!` definition, or a macro invocation outside a body, is outside
every function body, so the package rule takes it (Part 2, step 4). An invocation inside a body is
a body edit when no tree defines the macro, and `item_in_body` when one does (step 5). A body edit
inside a function a macro generates is not a body edit the map knows: the trees index no such
function, so its line is outside every body they hold.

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
| (a) | takes `concurrent_baseline_passed`, `test_jobs` and the env-cleared list from the map. It skips the concurrent baseline and the jobs probe. `test_jobs` is at most the map's, because the verdict holds only at the concurrency it was measured at. An env-cleared executable that appears during the mutants and that the map does not hold sends every missed mutant to the classic path before it is reported. The map lists env-cleared paths relative to the scratch target directory, so they compare across runs (Measured 9) | the map's verdict is `null`, or any mark is not a body edit of production code: a package-rule change, a full selection, or a body edit of a test or of a test helper. Test code is a test, a function under `#[cfg(test)]`, and a function in a `tests` directory. **This step took the map's verdict for every change. That was wrong:** a new test that interferes with its copies could fail only when they run at once, and that failure counted as a kill. **It then re-measured only when a change marked a test's own lines or added a test. That was wrong too:** a `const` in a test module, or a shared helper, changes what the tests share without touching a test's lines (adversarial M1). A production body edit that makes the tests interfere is a residual (Part 2, What the rule does not see) |
| (b) | baselines the selected mutants' plan tests, captured and replayed as today. A kill by a test outside that set counts only after the command it failed in passes unmutated: the same replayed command, with the same test filters. That run happens on the command's first such kill and is kept for the run. A test name that two programs of one target passed proves nothing, because a kill names a test by its target and name only. **The passed set was keyed by target and name alone. That was wrong:** a library's unit test proved a binary's unit test of the same name. A fallback mutant on the classic path does the same: after the lab removes the mutant, it runs the same `cargo test` argv once in that build directory. The timeout reads the larger of this baseline's seconds and the map's | never. With no plan test, the baseline captures the test commands and runs no test. The lazy baseline proves every killer |
| (c) | collects coverage for the changed, new and marked tests only. A marked test is one a body mark reaches. A package-rule change marks no test here: its mutants run their plans at C, and the confirm path runs the whole suite when a plan passes, so a narrow collection costs time and never a kill. A mutant's plan is its plan at C plus those tests that execute it now. A mutant with no plan at C and no collected test runs the full suite | collection fails. Then every selected mutant runs the full suite, as `NoCoverage` does today |
| (d) | seeds the scratch build from a dependency build kept across runs | its probe (plan Task 19) shows less gain than its stale-cache risk. Then the step is not built |

**Step (b) proved a killer alone. That was wrong:** a test can pass alone and fail in the command
it ran in, because of another test in the same process.

## Interfaces / contracts

**`--base-coverage <FILE>`.** Requires `--in-diff`. Refuses `--test-selection=all`. Reads a map.
Refuses with exit 1 a map it cannot read as JSON, or one with no numeric `version`. Another
`version` or `cargo_mutants_version` runs full (`version_differs`). So does another
`cargo_mutants_commit`, when both builds know theirs. **This said the version alone. That was
wrong:** two builds of `27.1.0+omnith.4` from different commits read each other's maps. Otherwise it replaces the `--in-diff` filter with the selection below. With `--list` it prints the
selection. With `--list --json` each entry gains `selection_reason`. It adds no configuration key.

**`mutants.out/coverage.json`**, written atomically at the end of every full run that collected
coverage (Part 1):

| Field | Holds |
|---|---|
| `version` | `2`. A change to any field bumps it. Version 2 added `toolchain` and `build_inputs` |
| `cargo_mutants_version`, `cargo_mutants_commit` | the version string, and the commit or `null` |
| `arguments` | the arguments that shape the population and the tests, one form each, from clap's matches, package selection excluded |
| `packages` | the names of the packages the run resolved, sorted |
| `config_hash` | FNV-1a 64 of the configuration file the run loaded, or `null` |
| `machine` | `os`, `arch`, `logical_cpus` |
| `toolchain` | `rustc_commit` (`rustc -vV`'s `commit-hash`, or `null`), `rustflags` (the first set of `CARGO_ENCODED_RUSTFLAGS`, `RUSTFLAGS` and `CARGO_BUILD_RUSTFLAGS`, or `null`), `target` (`CARGO_BUILD_TARGET`, or `rustc`'s `host`) |
| `build_inputs` | FNV-1a 64 of the build inputs Part 1 lists, as 16 hex digits |
| `baseline_test_seconds`, `test_timeout_seconds`, `test_jobs`, `concurrent_baseline_passed` | from the run |
| `env_cleared_executables` | paths relative to the scratch target directory |
| `outcomes` | counts of caught, missed, timeout, unviable and success |
| `files` | for each file the tree indexes, `lines`: one 16-digit hex FNV-1a 64 per line, without its line ending |
| `selections[]` | `key` (the `cargo test` argv), `complete`, `tests[]` (`package_dir`, `target`, `source`, `name`, `seconds`, `result`), `functions[]` (`name`, `extents[]` of `file` and `span`, `path` or `null`, `tests[]` as indexes) |
| `mutants[]` | `file`, `span`, `description`, `selection` index, `plan`: `{"tests": [..]}`, `"all"` or `"none"` |

A fallback mutant's plan is the test that first failed for it. A kill in the confirm path adds its
killer to the plan. Each plan test also joins the `tests` of every function whose extent overlaps
the mutant, because the test may have run the code where coverage could not see it. **The map
listed only the tests coverage saw. That was wrong:** a killer that ran the code in a child
process whose environment it cleared was missing from the function, so a change elsewhere in that
function selected none of its mutants. A function's `path` is `<file>: <path in file>`, such as
`src/shapes.rs: <Square as Shape>::sides`, or `null` for a function with no `syn` item. Functions
with one path and one set of extents are one record, whatever their mangled names. A `none` plan
is a mutant proven unviable, or one whose code no test executed.

**Selection reasons.** `schemata.json` → `mutant_tests[].selection_reason` for an embedded mutant,
`fallback_mutants[].selection_reason` for a fallback mutant, and `selection_reason` in
`--list --json`:

| `kind` | Other fields | Meaning |
|---|---|---|
| `in_diff` | | the mutant is on a line the diff changed |
| `changed_since_map` | | the mutant is on a line that differs between C and B |
| `package` | `package`, `cause` | the diff changed `package` outside a function body the map knows. The mutant is in that package or one that depends on it, or a test of those packages executed it at C. `package` is the directory from the tree root, `.` for the root. `cause` is `{"kind", "file", "line"}`, with `kind` one of `outside_body`, `item_in_body`, `compile_time` and `unknown_function` (which adds `item`), or `{"kind": "renamed_file", "file", "base_path"}` |
| `test` | `test`, `item` | a test in the mutant's plan executed `item`, a function whose body the diff edited |
| `unplanned` | `item` | the mutant's plan is `all`, and a body edit of `item` reached its selection |
| `unreached` | `item` | the mutant's plan is `none`, and the diff edited the body of `item`, which holds it |
| `full` | `input` | the run selected every mutant, because of `input` |

**Full inputs**, each with the file, line or item it concerns: `version_differs`,
`arguments_differ`, `config_differs`, `machine_differs`, `toolchain_differs`,
`build_inputs_differ`, `base_text`, `parse`, `unreached_file`, `build_input`, `lagged_span`,
`test_not_in_tree`, `unobserved_change` and `mutant_not_in_map`.

**This list and the reasons table held thirteen more inputs, the `because` field and the
`displaced` and `newly_viable` reasons. The decision of 2026-12-03 deletes them:** each belonged
to a rule that enumerated a kind of change, and the package rule or `unreached_file` now covers
that kind.

**`schemata.json` → `scope`**: the map path, the mode (`scoped` or `full`), the full input if
any, the count of selected mutants by reason kind, and `front_half`: which of steps (a) to (d)
ran and their seconds. `method_callers` is gone with the caller rule.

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
   with a `package` reason or a full input. **This criterion required `PROBED` and the `rust-src`
   scan to be read and tested. The decision withdrew both.**
3. `cargo fmt --all --check`, `cargo clippy --all-targets --all-features -- -D warnings`,
   `cargo +1.88 check --all-targets` and `cargo nextest run --all-features` pass.
   `cargo mutants --in-diff` over the branch's diff, with the arguments of the fork's CI job, ends
   with no missed mutant, or each miss is answered in `impl.md`.
4. `NEWS.md` and the book describe `--base-coverage`, `coverage.json`, the body rule, the package
   rule, the reasons and the full inputs. The book says that a change outside a function body runs
   its package and its dependents, that a file no crate root reaches runs every mutant, and that a
   consumer leaves out of the diff the paths no test reads. **This criterion said the book names a
   renamed function as a full run, and fixtures that bundle many types as what widens a selection.
   Both described rules the decision of 2026-12-03 deletes.**
5. The fork's version is `27.1.0+omnith.4`, and `jast-platform` can pin the merge commit.
6. Measured 25 holds, for each of rbp's last 20 merged code pull requests or for those the early
   stop measured, the scoped and the full mutant counts of `core`, the mode, and the counts by
   reason (plan Task 28).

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
| The residuals of the body rule | Part 2, What the rule does not see | the row's own criterion there |
| A cross-version map | the map records the version. Another version runs full | a consumer that cannot afford a full run after each fork bump |

## Open questions

1. **`rust-src` on the gate machines. Answered by Kane on 2026-12-01, and withdrawn by his
   decision of 2026-12-03:** no rule reads `rust-src` now. rbp need not pin it.
2. **rbp decision 9's file-hash check.** The map holds line hashes. The fork maps from them
   (Part 1). The check no longer guards a selection. The map holds no file hash for it to
   compare. **Recommendation:** drop the check from rbp decision 9. Keep the commit in the
   asset name, which the consumer already writes.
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
   `markers_recorded`, and fall back in a scoped run when it is false. Plan Task 26 bumps the map
   to version 2, so the field can ride in that bump. Owner: Kane.

8. **Which paths a consumer leaves out of the diff.** Part 4 runs every mutant on a file no crate
   root reaches. Each of rbp's last 20 code merges changed one (Measured 23), mostly `docs/work`.
   The fork cannot hold a consumer's list (the portability rule). **Recommendation:** rbp's
   Phase B design names a pathspec of paths no test reads, such as `docs/`, `.github/` and
   `.claude/`, and proves each by a search of its test sources. A path a test reads, such as
   `contracts/openapi.yaml`, stays in the diff and runs full. Owner: rbp's Phase B design, with
   Kane's approval.
9. **The package rule's clauses 2 and 3.** Kane's statement of 2026-12-03 named the package and its
   dependents. Part 2 adds the mutants a test of those packages executed, because rbp's `codegen`
   invocation fails open without them. **Recommendation:** keep both clauses. Owner: Kane.
10. **Maps for the measurement.** Plan Task 28 needs a map at each measured base, about one full
   `core` run each. **Recommendation:** run them where rbp's Phase A CI probe runs the full gate,
   newest first, and stop at five if those decide the question. Owner: the orchestrator, with
   Kane's approval of the runner time.
11. **The body rule's residuals.** Part 2, What the rule does not see, lists four. Each is a
   consequence of the body rule's claim, not a kind left unlisted. **Recommendation:** accept them
   with their re-entry criteria. Owner: Kane.

## Dependencies

None in this repository. `jast-platform`'s `mutation-gate-scope` waits on this item's merge for
its `merge-gate` tasks.
