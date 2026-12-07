# coverage-scope: what shipped

A run that collects coverage now writes a coverage map, `mutants.out/coverage.json`. A later run
given the map and a diff, `--in-diff <diff> --base-coverage <map>`, selects the mutants the diff
can affect, records why it selected each, and runs every mutant when an input can't be resolved.
A scoped run baselines only its plan tests, and collects coverage for the tests the map does not
list. It runs the concurrent baseline or the jobs probe as an unscoped run does: Task 28 deleted
the reuse of the map's verdict with the body rule. **This paragraph said a scoped run collects
coverage only for the tests the diff reaches. That was wrong** (design, Open question 19). Step
(d), a dependency build kept across runs, is not built: its probe saved about 1.5% of the front
half.

## What shipped

Branch `feat/cvs-2-coverage-scope`, version `27.1.0+omnith.4`.

| Change | Plan task | Commit |
|---|---|---|
| The `rust-src` probe, design Measured 19 | 1 | `72341dd` |
| The map's types, its version, and the arguments that shape a run | 2 | `32714a3` |
| Clippy 1.100's `assert_is_empty`, and a stale expectation | before 3 | `a5b264a` |
| The tree index: every function of every file a crate root reaches | 3 | `e27612c` |
| The map is written at the end of a full run that collected coverage. A tree `syn` can't parse writes a map with no files | 4 | `2ded26a`, `a794a40` |
| Each fallback mutant's first failing test and each confirm-path killer reach the map. A timed-out phase names no failed test | 5 | `4766722`, `7ec047a` |
| The diff reader, both sides, every file | 6 | `3293d65` |
| The line map from the map's line hashes onto the base | 7 | `c9aa3e3` |
| The core resolution rules | 8 | `2c5686f` |
| Macros, and a new `Drop` impl runs full | 9 | `65040bd` |
| The type-name rule for derived types | 10 | `9a9744a` |
| Callers by resolved path and by unique method name | 11 | `f382eb2` |
| The three displacement shapes. A module that re-exports a foreign glob counts as foreign | 12 | `7abc8c4`, `5a18488` |
| Selection against the map, and `lagged_span` | 13 | `a58faff` |
| Non-Rust files through the string literals that name them | 14 | `e8980a7` |
| `--base-coverage`, and the reasons in `schemata.json` and `--list --json` | 15 | `a422396`, `e758512` |
| Front-half step (a): the concurrent verdict from the map, capped at its workers | 16 | `69c2741` |
| Front-half step (b): the narrowed baseline and the lazy proof of a killer | 17 | `8e441b2` |
| Front-half step (c): coverage only for changed, new and marked tests | 18 | `b54d0b4` |
| Step (d)'s probe, design Measured 21 | 19 | `6305f08` |
| The MSRV check's unfulfilled lint expectation | 20 | `d3a86a9` |
| `NEWS.md`, `book/src/coverage-scope.md` and its links. The version | 20 | `ca74986` |
| In-process tests of `ScenarioOutput`'s stopped test and phase log, and of the lazy-baseline count, so that their mutants are caught before the self-mutation timeout | 20 | `3193482` |
| `omnith/main` merged: a guarded `_` arm is not a match's catch-all (PR 4) | before 19 | `279b4e6` |

Each batch's suite result is in the plan, at its batch-end line.

## Probes

| Probe | Outcome | Where |
|---|---|---|
| (a) derives | no derived impl has coverage. A derived type resolves by the type-name rule | design Measured 15 |
| (b) `macro_rules!` | an item-position invocation's functions have their regions in the definition. An expression-position invocation's are at its call site | design Measured 16 |
| (c) `rust-src` | passes both steps, read from the component's archive | design Measured 19 |
| (d) a kept dependency build | saves 12.8 s of a 21.4 s build. That is about 1.5% of a scoped run's front half, against a 25% threshold. **Not built.** Open question 4 needs no key | design Measured 21 |

`PROBED` in `src/scope/mod.rs` holds probe (b): `macro_at_invocation: false`,
`macro_at_definition: true`.

## Gates

Task 20 Step 4, at the tree of `ca74986`, with 19 GiB free.

| Gate | Result |
|---|---|
| `cargo fmt --all --check` | clean |
| `cargo clippy --all-targets --all-features -- -D warnings`, rustc 1.100.1 | clean |
| `cargo +1.88 check --all-targets`, and with `--all-features` | clean after `d3a86a9`. Before it, 1 warning |
| `cargo nextest run --all-features --test-threads 2` | 754 passed, 3 skipped (`#[ignore]`d), 0 failed. `SKIPPED` 0, with `llvm-tools` installed |
| `cargo test --workspace` | 546 unit tests passed, 1 ignored. 208 integration tests passed, 2 ignored. 2 doctests passed. 0 failed |
| `cargo mutants -vV --in-diff <git diff omnith/main..> --timeout=500 --build-timeout=500 --exclude=windows.rs --exclude=console.rs` | **not finished.** 1,249 mutants: 1,045 embedded, 204 fallback. 164 have an outcome: 28 caught, 133 unviable, 3 timeouts, 0 missed. A SIGTERM from outside the run stopped it after 59,150 s |

The suite count is Batch G's 752 and the 2 tests that PR 4 added.

The same gates again at the tree of `3193482`, with 17 GiB free, all on 2026-12-03:

| Gate | Result |
|---|---|
| `cargo fmt --all --check` | clean |
| `cargo clippy --all-targets --all-features -- -D warnings`, rustc 1.100.1 | clean, with the changed files re-checked |
| `cargo +1.88 check --all-targets`, and with `--all-features` | clean, with the changed files re-checked |
| `cargo nextest run --all-features --test-threads 2` | 757 passed, 3 skipped, 0 failed |
| `cargo test --workspace` | 549 unit tests passed, 1 ignored. 208 integration tests passed, 2 ignored. 2 doctests passed. 0 failed |

757 is 754 and the 3 tests of `3193482`.

### The partial mutation run

The run started at 2026-12-02T12:44:36Z and stopped at 05:10Z the next day, after 59,150 s. A
SIGTERM from outside the run stopped it. 1,085 of its 1,249 mutants had no outcome then. The 133
unviable outcomes came from the check pass, before any test ran.

**It tested one mutant at a time.** Its front half took 2,138 s. The jobs probe passed at 1 and 2
jobs, and failed at 4 at 500.06 s, the `--timeout` value. The concurrent baseline failed too. The
run warned that the tests interfere, and set 1 worker. The baseline took 406 s on the shared
machine.

**The run's `mutants.out` is gone.** It was deleted on 2026-12-03 by a process outside this item,
while the timeouts were being triaged. Its `outcomes.json` was copied first and is kept outside the
repository. Its `schemata.json`, `debug.log` and logs are lost. Re-derive the counts from that copy:

```
jq -c '{total_mutants, caught, missed, timeout, unviable, start_time}' outcomes.json
```

### The three timeouts are slow catches, not hangs

```
src/output.rs:578:9: replace ScenarioOutput::take_failed_test -> Option<String> with Some("xyzzy".into())
src/output.rs:592:9: replace ScenarioOutput::log_since -> Result<String> with Ok("xyzzy".into())
src/schemata/mod.rs:579:9: replace Report::record_lazy_baselines with ()
```

**The cause.** Only the integration tests in `tests/main.rs` reach these functions. They run the
`cargo-mutants` binary as a child process, and the child runs without the mutant id: the run warns
`Some tests run code of the tree without the mutant id` and names `target/mutants/cargo-mutants`.
So the embedded test phase cannot see the mutant. Its plan passes, its confirmation with all tests
passes, and the mutant goes to a classic retest. On this machine the two embedded phases took
longer than 500 s together. Only the classic retest catches the mutant.

| Mutant | The partial run, `--timeout=500` | Alone, `--timeout=1500`, before the tests | Alone, `--timeout=500`, after `3193482` |
|---|---|---|---|
| `take_failed_test` → `Some("xyzzy")` | timeout, test phase 500.1 s | plan of 115 tests passed. All integration tests passed in 643.7 s. Classic retest caught it in 49.5 s, by `coverage_scope_map_adds_a_confirm_path_killer_to_the_plan_in_test_selection_coverage_killed_child_tree` | caught, test 0.7 s |
| `log_since` → `Ok("xyzzy")` | 431.1 s passed, then timeout at 500.1 s | plan of 35 tests passed. All integration tests passed in 585.0 s. Classic retest caught it in 11.6 s, by `a_build_that_runs_out_of_disk_stops_the_run_in_disk_full_build_tree_without_schemata` | caught, test 0.6 s |
| `record_lazy_baselines` → `()` | timeout, test phase 500.1 s | plan of 23 tests passed. All integration tests passed in 485.1 s. Classic retest caught it in 89.7 s, by `coverage_scope_run_proves_each_killer_s_command_once_in_coverage_scope_tree` | caught, test 1.0 s |

The unmutated baseline took 425.5 s in the run before the tests, and 364.9 s in the run after `3193482`.

**No edit that keeps the outcome removes the root.** The root is the process boundary between the
integration tests and the binary they run, not the shape of these functions.

**The answer is three in-process tests, in `3193482`.** Each guards a contract that a wire field
depends on:

| Test | The contract | Mutants it catches, alone with `-- --bin cargo-mutants` |
|---|---|---|
| `output::test::the_test_that_stopped_a_phase_is_taken_once` | the coverage map names the test that stopped a phase, and a later phase does not inherit it | `record_failed_test` → `()`; `take_failed_test` → `None`, `Some(String::new())`, `Some("xyzzy")` |
| `output::test::log_since_reads_only_what_was_appended_after_the_length` | a phase's failed test and its full-disk check read only that phase's output | `log_len` → `Ok(0)`, `Ok(1)`, `Err`; `log_since` → `Ok(String::new())`, `Ok("xyzzy")`, `Err` |
| `schemata::test::a_scoped_report_counts_the_commands_run_to_prove_a_killer` | `schemata.json` → `scope.front_half.lazy_baselines` counts the commands run to prove a killer | `record_lazy_baselines` → `()` |

Each test passed on the unmutated code and failed under each of its mutants. Only the new test
failed in each mutant's log. The run after `3193482` then gave the 10 mutants of the four `ScenarioOutput`
functions and the one of `record_lazy_baselines` a `caught` outcome, under `--timeout=500`. Five
of the 11 had no outcome in the partial run.

**Not shown: that the embedded phase now catches them.** The schema baseline of the run after `3193482` timed out
on the loaded machine, so the run tested all 11 the classic way. The new tests are in the binary
that receives the mutant id, and they execute these functions, so coverage puts them in each
plan. No run has shown it.

**The run after `3193482` named a timeout as a failure.** Its schema baseline ended `Timeout`. The run then
said `Tests fail with the schema and no mutant active, … perhaps because they read the source
files`, and tested every mutant the classic way. This is not traced. It is outside this item's
diff.

### CI's `pr-mutants` job cannot finish this diff

`tests.yml`'s `pr-mutants` job runs the partial run's line on a pull request. It is not sharded. It
sets no `timeout-minutes`, so GitHub stops it at 360 minutes.

| Input | Value |
|---|---|
| The fork's CI history | none. `gh api repos/Omnith/cargo-mutants/actions/runs` gives `total_count` 0 on 2026-12-03. Pull requests 1 to 4 have no checks |
| Upstream's `pr-mutants`, on 4 pull requests in October and November 2026 | 16 s to 25 min |
| The partial run, on this machine | 164 of 1,249 outcomes in 59,150 s, at 1 worker. Its front half alone took 2,138 s |
| A mutant that only the integration tests reach | its plan and its confirmation took 962 s to 1,070 s of test time before its classic retest, in the run before the tests |

To finish in 360 minutes at 1 worker, a CI runner must test the 1,085 mutants left at about 18 s
each, after a front half. A mutant that only the integration tests reach took more than 50 times
that here.
**The job will be stopped at 360 minutes, unless the runner can test mutants at once and is many
times faster than this machine.** Re-derive the history with
`gh run list --repo Omnith/cargo-mutants --workflow tests.yml`.

## Execution findings

Each batch folded its findings into the plan task that owns it, as a Departures table under that
task. These are the ones that changed what the plan or the design said.

| Finding | Folded into | Commit |
|---|---|---|
| The `rust-src` library was absent on Kane's machine. The probe read the component's archive as data | plan Task 1, design Measured 19 | `72341dd` |
| A verbose `cargo test` log prints no test binary's source path. Cargo's JSON artifact messages carry it | plan Task 4, design Measured 20 | `2ded26a` |
| A timed-out test phase named a failed test. A test that failed before a timeout would have joined a confirm-path plan | plan Task 5 | `7ec047a` |
| `check_head` skipped files that are not Rust, as `--in-diff` does | plan Task 6 | `3293d65` |
| `Tree::parse` took a file the map names before a crate root's `mod` items reached it, so the file had no module | plan Task 15 | `a422396` |
| A test asserted a survivor in `mutant_tests`. `markers_not_recorded` sends that tree's mutants to the classic way | plan Task 15, and Batch G's carried test | `a422396`, `e758512` |
| The sandbox check is skipped when the narrowed baseline runs no test, and the map does not record the map run's verdict | plan Task 17, design Open question 7 | `8e441b2`, `2b71ec4` |
| A test's premise, that a red tree refuses on the embedded path, was wrong. A selected run's command holds only the selected tests | plan Task 17 | `8e441b2` |
| A scoped run can't be seeded by hand, so probe (d) timed the check pass's own command | plan Task 19, design Measured 21 | `6305f08` |
| Step (d)'s Measured entry is 21, not 20. Batch B used 20 | plan Task 19 | `6305f08` |
| rustc 1.88 left a lint expectation on `LineMap::base_of_map` unfulfilled | plan Task 20 | `d3a86a9` |
| The mutation line did not finish on the shared machine | plan Task 20 | none |
| The partial run's 3 timeouts were slow catches. Only the integration tests reached the code, through a child process without the mutant id | this file, The three timeouts | `3193482` |
| CI's `pr-mutants` job cannot finish this diff in 360 minutes, and the fork's CI has never run | this file, CI's `pr-mutants` job. The workflow is unchanged: changing it is Kane's call | none |
| A test binary of `testdata/schemata` outlived the partial run. Its parent was gone, and it ran at 100% CPU from 2026-12-02T23:26Z until at least 05:12Z the next day. That tree holds mutants that never end. A nested run's child escaped the outer timeout's kill. Not traced, and not shown to be this branch's | none | none |

**Open question 7 is still open.** No task in Batches H to J builds `markers_recorded`.

**`rust-src` is installed on Kane's machine now.** Another process installed it into the 1.100.1
toolchain during Batch H. The first map run of probe (d) failed on that install. Design Measured
14 records the state on 2026-12-01, when it was not installed.

## Review fold

A code and architecture review of `ef74785` raised 17 findings. The fold reproduced each finding
about behaviour as a failing test through the interface it names, against that tree, before the
fix. A finding whose RED did not reproduce was not folded.

| Finding | Outcome | RED before the fix | Commit |
|---|---|---|---|
| **H1** A retargeted `pub use` marked nothing outside its file | folded | `a_changed_use_marks_what_names_a_name_it_binds_wherever_the_name_reaches`: `left: {}` | `bea2b33` |
| **H2** A `none`-plan mutant in a changed function was never selected | folded, as reason `unreached` | `a_none_plan_mutant_in_a_marked_function_is_selected`: C was `None` | `bea2b33` |
| **H3** A fallback mutant's killer was missing from its function's `tests` | folded, after a probe | the probe's scoped `--list --json` gave `[]`. The integration test failed at its count | `5c30235`, `4363ad2` |
| **M1** Removing a body-less `mod foo;` marked only the declaring file | folded | `left: {"src/lib.rs: a"}` | `bea2b33` |
| **M2** A one-line new impl, or a new invocation of a macro the tree does not define, marked nothing | folded | `derive_more::impl_default!(Unit);`: `left: None`, `right: Some("item_macro")` | `bea2b33` |
| **M3** The map's concurrent verdict held for a change that changes or adds a test | folded, with a unit test of the decision | `left: Some((true, 4))`, `right: None` | `0f9cda2` |
| **M4** A path dependency or `[patch]` path outside the workspace was invisible | folded | the reader: `left: {}`. The selector, with the check removed: `left: None` | `bea2b33` |
| **M5** `scope` and `schemata` imported each other | folded, as a move | none: a refactor | `04cd342` |
| **L1** A map from another commit of the same version scoped a run | folded | `left: None`, `right: Some("version_differs")` | `734085f` |
| **L2** A library's unit test proved a binary's unit test of the same name | folded | `assert!(proved("tests::shared"))` failed | `734085f`, `90d9638` |
| **L3** `.config/nextest.toml` was not a build input | folded | `left: None`, `right: Some("build_input")` | `bea2b33` |
| **L4** A scoped run with schemata off records no reasons | the design corrected | none | `61e1c95` |
| **L5** The rbp plan's mismatches | handed to the orchestrator. They are rbp's to fix | none | none |
| **L6** Open question 7 | unchanged | none | none |
| **L7** A run without `--base-coverage` parses failed-phase logs and writes a map | stated, with a NEWS sentence | none | `61e1c95` |
| **L8** The no-file map test passed for any full input | folded | with the no-file arm of `changed_since_map` broken: `left: None`, `right: Some("lagged_span")` | `734085f` |
| **L9** The coverage tests return without `llvm-tools` | refuted | none | none |

**L9 is refuted.** Every guarded test calls `llvm_tools_available` in `tests/main.rs`. Without
the tools it writes `SKIPPED <test>` to stderr, past the harness's capture. Under `CI` it fails
the test, unless `CARGO_MUTANTS_TESTS_ALLOW_MISSING_LLVM_TOOLS` is set. `.config/nextest.toml`
shows that output for `coverage_scope_` and `test_selection_coverage_` tests that pass. The gate
table counts the `SKIPPED` lines. Two older guarded tests fall outside that filter:
`coverage_build_is_not_incremental_in_test_selection_coverage_tree` and
`test_selection_auto_records_its_choice_and_matches_classic_in_test_selection_coverage_tree`.
Both predate this branch, so the fold leaves them.

**L6 fails closed.** A scoped run whose narrowed baseline ran no test skips the sandbox check.
In a sandboxed tree its embedded mutants then report missed. A missed mutant fails the gate. It
can never report a false catch.

**L7 is a behaviour difference from `omnith/main`.** A full run with `--test-selection=coverage`
now writes `mutants.out/coverage.json`. To name each fallback mutant's killer there, it reads
the first failing test from each failed test phase's log. `NEWS.md` says both.

**M5's move.** `04cd342` moves code and changes no serialized name or output. The map's field
names and every `kind` string are the same. The unit suite passed 557 tests before the move and
557 after. The map's types and `Isolated` are in `coverage_map`, which both modules import. The
string-literal helpers are in `scope::literals`, and the workspace readers in `workspace`.
`schemata` imports `scope`, and nothing imports the other way. `Tree` and `CrateRoot` stay in
`scope`, because that is the direction kept.

### What the fold found

| Finding | Where it went | Commit |
|---|---|---|
| M2's fix sent a replaced one-line invocation full. Its head line had no base line, so it read as new. An inserted head line now pairs with the base lines its run of changes deleted | `Changes::replaced`, design Part 3 | `bea2b33` |
| M4's suggested source finds nothing. `Workspace::open` runs `cargo metadata --no-deps`, which lists members only. The fold reads the members' dependency paths and the root manifest's `[patch]` and `[replace]` tables | design Part 2, Packages | `bea2b33` |
| M4 bites only in a virtual workspace. With a root package at `""`, every path is in a package, and the change already ran full as `unnamed_package_file` | the selector test's layout | `bea2b33` |
| H3's fix changed a test's premise. A change to `greeting` now reaches the CLI test, so the narrowed baseline runs it and the sandbox check fires before the executable appears among the mutants. The test's map now drops `main.rs`'s test links too | `coverage_scope_run_retests_missed_mutants_classically_…` | `90d9638` |
| The fork makes no mutant for a function named `new`, so the deduplication in `LazyBaselines::new` was unmeasured. It is `from_passed` now | `src/lazy_baseline.rs` | `90d9638` |
| L2's deduplication can empty the passed set while the baseline ran tests. `passed_none` gates the sandbox check, so it keeps its own flag | `LazyBaselines::passed_none` | `734085f` |
| The targeted mutation run found 4 misses in `Changes::replaced`: no test stepped a change block of more than one line. Mutants in `passed_tests_by_binary` and `is_build_input` were missed too, and a test that asserted only that a comment marks nothing | direct tests, below | `4363ad2` |
| `foreign_dirs` is always empty. `Workspace::open` runs `cargo metadata --no-deps`, so `metadata.packages` holds members only, and no dependency's method names are ever read. A name then counts as unique more often, so callers are over-marked, never dropped. Not fixed here: it predates the fold, and it widens a selection rather than narrowing one | handed to the orchestrator | none |

### Targeted mutation run

The regex names every function the fold changed. It runs with CI's flags and the unit tests only:

```
cargo mutants -vV --re "$RE" --timeout=500 --build-timeout=500 \
  --exclude=windows.rs --exclude=console.rs -- --bin cargo-mutants
```

`$RE` covers `Resolver::{line, in_new_impl, defines_macro, use_item, files_under,
mark_naming_within, macro_at_base}`, `tests_changed`, `Tree::files_under`,
`Indexer::visit_item_{use, mod}`, `Changes::replaced`, `is_build_input`,
`Selector::{hunks, reach, reason}`, `map_differs`, `WorkspacePackages::{read, packages}`,
`overriding_paths`, `LazyBaselines::{from_passed, passed_none}`, `passed_tests_by_binary`,
`map_verdict`, `build_map` and `link_plan_tests`. The whole `--in-diff` self-mutation was not run.

| Run | Mutants | Caught | Missed | Unviable |
|---|---|---|---|---|
| First, at `90d9638` | 149 | 106 | 30 | 13 |
| After `4363ad2` | 143 | 119 | 11 | 13 |
| After `6905518` | 143 | 120 | 10 | 13 |

**The 10 misses left.** Only an integration test reaches 2 of them. The other 8 are on lines
the fold did not write.

**`delete !` in `WorkspacePackages::read`'s `foreign_dirs` filter was a miss that narrows.**
Without the `!`, every member's directory is foreign, every workspace method name is ambiguous,
and no method caller is marked. No test pinned it. The reader test now asserts that no member is
foreign. With the `!` deleted by hand, it failed.

| Mutant | Why it stays |
|---|---|
| `link_plan_tests` → `()`, and its `==` → `!=` | the fold's own code. Only `coverage_scope_list_selects_a_mutant_whose_killer_…` reaches it, through a child process. That test failed on the code before the fix, which is the `()` mutant. Applied by hand, `!=` failed it at the same assertion |
| `build_map`'s `s.key == input.key` → `!=` | older. It leaves a mutant with no selection, and a `tests` plan with no selection is never selected. `coverage_scope_map_gives_each_caught_fallback_mutant_its_first_failing_test_…` unwraps each mutant's `selection`, so it fails |
| `WorkspacePackages::read`: `proc_macro \|= …` → `&=`, and `\|\|` → `&&` in the compile-time check | older. `coverage_scope_list_runs_every_mutant_on_a_proc_macro_change_…` covers the proc-macro path |
| `Resolver::line`: `side == Side::Base \|\| …` → `&&` in the impl arm | older. The left side is redundant: a base impl's own path always finds it. The mutant can only treat an edited existing trait impl's header as a new impl, which widens a selection |
| `Selector::reach`: the `<` that keeps the first viable item by name, 3 mutants | older. It picks which item name a `newly_viable` reason shows |
| `Selector::reach`: `record.target == DOCTESTS` → `!=` | older. It marks more tests of an incomplete selection, which widens a selection |

The cargo-mutants author's rule applies: a miss is a question, not an order to write a test.
Of the 8 older misses, only the `build_map` one can narrow a selection, and an integration test
catches it.

### Fold gates

At the tree of `4363ad2`, with 18 GiB free, on 2026-12-03. `6905518` then changed one unit
test. At `6905518`, fmt and clippy were clean again and the unit suite passed 559 tests.

| Gate | Result |
|---|---|
| `cargo fmt --all --check` | clean |
| `cargo clippy --all-targets --all-features -- -D warnings`, rustc 1.100.1 | clean |
| `cargo +1.88 check --all-targets`, and with `--all-features` | clean |
| `cargo nextest run --all-features --test-threads 2` | 768 passed, 3 skipped (`#[ignore]`d), 0 failed. `SKIPPED` 0, with `llvm-tools` installed |
| `cargo test --workspace` | 559 unit tests passed, 1 ignored. 209 integration tests passed, 2 ignored. 2 doctests passed. 0 failed |

768 is 757 and the 11 tests the fold adds: 10 unit tests and 1 integration test.

## The adversarial review, and the inversion

An adversarial review of the fold, on 2026-12-03, found 8 HIGH and 3 MEDIUM findings. Each HIGH
was a kind of change the resolution rules did not list, so it marked nothing and the gate would
report a pass it never measured. Design Measured 22 reproduces them at `abf4e31`: `p11`, `p1b`,
`p4`, `p8`, `s2`, `s3`, `p6` and `p10` each selected nothing for the mutants at stake. `p3` did not
reproduce in the single-file form the probe used.

| Finding | Severity | Where it goes |
|---|---|---|
| A macro invocation inside an `impl`, trait or `extern` block was indexed as a named item (`p11`) | HIGH | package rule |
| A new invocation of a tree macro that emits an impl marked nothing (`p1b`) | HIGH | package rule |
| A new trait impl was found only by `<SelfType as TraitLastSegment>` (`p3`, `p4`) | HIGH | package rule |
| Two functions with one path in one file collided in `select`'s `HashMap` (`s2`) | HIGH | package rule. A body mark carries its own lines |
| A directory literal outside its own package named nothing (`p6`) | HIGH | `unreached_file` |
| A path dependency of an excluded path dependency was invisible (`p10`) | HIGH | `unreached_file` |
| A field type change on a type with no derive marked only the functions that spell its name (`p14`, `s3`) | HIGH | package rule |
| A trait import retargeted through `as _` or a glob reached no method caller (`p8`) | HIGH | package rule |
| M1: the concurrency verdict was reused after a test-helper change | MEDIUM | the verdict holds only for production body edits. Plan Task 24 |
| M2: the lag of non-`.rs` build inputs was not checked | MEDIUM | `build_inputs_differ`. Plan Task 26 |
| M3: the map recorded no toolchain | MEDIUM | `toolchain_differs`. Plan Task 26 |

**None is folded as a fix of its own.** Kane decided on 2026-12-03 to invert the selector's
default instead: scope precisely only an edit wholly inside a function body, and run the package
and its dependents for any other change. Design, Approach, Decision, 2026-12-03, holds the
decision, its reason and what it costs rbp. Plan Tasks 24 to 32 build it, as the decision of
2026-12-04 reduced it (below). **This said Tasks 24 to 30, for the plan that the reduction
replaced.**

**The adversarial review of `d013e25`, folded into the design on 2026-12-03.** HIGH 1, coverage at
C used as coverage at B, and HIGH 2, a test added selects its package, are the design's second
decision. Plan Task 26 holds their regression tests now. Its MEDIUM and LOW findings land as the
plan's tables under The inversion and its reduction say. Design Measured 25 measured that rule on
rbp's last 20 code merges, from the diffs alone: it scoped `core` on 2. No code changed. **This
said plan Task 24 Steps 3a to 10, for the plan that the reduction replaced.**

## The fifth review, and the reduction

A review of `557b6e2`, the design and plan of the second decision, found six HIGH holes on
2026-12-04. Each sat in a rule that narrowed the package rule for production code. The test-only
rule had none.

| Finding | The hole |
|---|---|
| H1 | an added or removed private `use` of a trait marked nothing. A probe moved `w.len()` from `Vec::len` (3) to `Len::len` (99) |
| H2 | the `use` rule missed non-function items, such as `const LIMIT = FACTOR * 2` |
| H3 | a `const` that feeds a `const fn` got a body mark that reaches no test |
| H4 | an added private item that a tree macro resolves by name at its call site |
| H5 | the edition-2024 `#[unsafe(no_mangle)]` was not detected: `syn` reports the path `unsafe` |
| H6 | an item-position `include!` was outside the private scope |

It also raised M1 to M4 and L3 to L5. The plan's table under The inversion and its reduction says
where each went.

**Kane's decision, 2026-12-04: build the test-only rule only.** Design Measured 25 showed the
production-side rules bought 2 or 3 of rbp's last 20 code merges: R gives 18 `core`-full merges,
or 17 corrected for `62ee212a`, and column T gives 20. The rule is now four parts: the body rule,
the target rule, the package rule, and full (design, Approach, Decision, 2026-12-04). The item,
`use` and doc rules, the name search and item identity by text are deleted from the design and the
plan. None of them was built. The plan's Tasks 24 to 27 build the reduced rule in four dispatches.
Design Measured 26 holds the new tests' REDs at `557b6e2`. No code changed.

## Task 24: the tree partition and the new types

Batch L, on 2026-12-04. Kane's answers to Open questions 13, 15 and 16 went into the design first,
in `31a37fe`.

| Change | Commit |
|---|---|
| `Place`, `Tree::place`, `macro_names`, `roots_of` and `includers`. `CrateRoot::test_only`. `FnItem`'s `body`, `const_fn`, `support` and `opaque`. `src/scope/rules.rs` with `Mark` and `Resolution`. `Cause`, the `package` and `target` reasons, and the `unreached_file` and `base_differs` inputs | `4a8ab9e` |

Every item that nothing calls yet carries the bridge allow, which names Task 25 or Task 26.
`git grep -n "coverage-scope bridge"` lists them.

### Tests

| Test | RED | GREEN |
|---|---|---|
| `scope::tree::test::each_line_sits_in_one_place`, the plan's | 7 errors: E0433 for `Place`, E0599 for `place` and `macro_names`. With the stubs: `left: "unreached"`, `right: "outside"`, `src/lib.rs:3`, as predicted | passes |
| `scope::tree::test::an_item_of_any_kind_under_cfg_test_is_test_only` | passed at once, because the code was there. With `ImplItem::Const`'s arm deleted by hand: `src/lib.rs:29 is Some(OutsideBody)` | passes, arm restored by an edit |
| `scope::tree::test::a_file_takes_test_code_support_and_roots_from_every_way_a_root_reaches_it` | passed at once. With `Reach::under` dropping the parent's `support`: `"d": false`. Dropping the parent's `test`: `src/helpers/sub.rs:2`. With `named != file` in `includers`: `left: ["p", "other"]` | passes, each line restored by an edit |
| `scope::test::only_a_test_bench_or_example_root_is_test_only` | passed at once. With `TargetKind::Example` taken out of `is_test_only`: `"examples/e.rs": false` | passes, restored by an edit |

The last three are not in the plan. The targeted mutation run found misses on contracts this task
owns, and no test of Tasks 25 or 26 reaches them: the partition by item kind, a file's test code
and test support through a `mod` or an `include!` in another file, both roots of a file two roots
reach, the three include macros, and the target kinds. `scope::tree::test::` runs 7 tests, not
the plan's 5.

### Departures

| The plan says | The code does | Why |
|---|---|---|
| `roots_of` returns "the roots the reach walk already records" | the walk records every way a root reaches a file (`Reached`: the root, a `#[cfg(test)]` module on the way, a support `cfg` on the way). When a new way reaches a file already indexed, the walk follows the file's `mod` and `include!` items again that way | the walk recorded only the first root. A test-only line belongs to every root that reaches its file, and a file below a shared file kept only the first root |
| a file is test-only when a `mod` under `is_cfg_test` declares it, or when every root that reaches it has `test_only` | a file is test-only when every way a root reaches it goes through a `#[cfg(test)]` module or starts at a `test_only` root | the plan's rule calls a file test-only when a test reaches it through `#[cfg(test)]` and a library reaches it through a plain `mod`. The library compiles it into production code |
| `support` comes from a `cfg` on the function or on an item or module around it | a `mod` or `include!` under such a `cfg` carries `support` into the file it reaches, and into every file below it. A file is support when any way reaches it so, or when it is test-only | the module around a function can be a file module, declared in another file. Without this, the functions of a support file read as production to the verdict (adversarial MEDIUM 2) |
| `place` reads `body` and `opaque` | as planned. `body` is built as the lines strictly between the braces and kept only if that range is not empty | the plan's guard `close > open + 1` gave three mutants that change nothing `place` reads. An empty range already says the same |

**Changes to older code that keep the outcome.** Each has a one-line reason. The whole suite
passed after them, with the old resolver's tests among the 772.

| Change | Reason |
|---|---|
| The predicate in `Indexer::function`'s `test` flag moved to `is_test_attribute`, which `Indexer::attributed` reads too | a move. No serialized name or output changes |
| `crate_of` and `files_under` read the first reach through `IndexedFile::krate()`, where they read a `krate` field | the first reach is the one that indexed the file, which is what the field held |
| The indexer records each child file with no root and only its own `#[cfg(test)]`. The walk adds the parent's root and `test` in `Reach::under` | the first reach gives the child the same root and the same flag as before. `Reach::under`'s `delete field krate` mutant then fails every test that reaches a file module, where before it was equivalent |
| `IndexedFile::krates` collects into a `BTreeSet`. `includers` takes a set difference | new code. The hand-written dedupe and its `!` gave three mutants that only the order of a `Vec` told apart |

### Targeted mutation run

The regex names every function Task 24 wrote or changed in `src/scope/tree.rs`, and
`is_test_only`, `Cause::kind`, `Reason::kind` and `FullInput::kind` in `src/scope/mod.rs`. It ran
with CI's flags and the unit tests only, with cargo-mutants `27.1.0+omnith.3`:

```
cargo mutants -vV --re "$RE" --timeout=500 --build-timeout=500 \
  --exclude=windows.rs --exclude=console.rs -o <dir> -- --bin cargo-mutants
```

| Run | Mutants | Caught | Missed | Unviable | Timeouts |
|---|---|---|---|---|---|
| First, on the plan's code | 184 | 75 | 94 | 15 | 0 |
| After the three root-removing changes and the three tests | 178 | 151 | 12 | 15 | 0 |
| After two rows in the file test's fixture | 178 | 153 | 10 | 15 | 0 |

**The 10 misses left:**

| Mutant | Why it stays |
|---|---|
| `Cause::kind` → `""` and `"xyzzy"` | new, and nothing outside test code calls it yet. `Reason::rendered` reads it, and Task 26's selection tests compare that. Run again after Task 26 |
| `Reason::kind` → `""` and `"xyzzy"` | older (`a422396`). Only `by_reason`, the `scope` count in `schemata.json`, reads it, and only integration tests read that count. This task added two arms |
| `Indexer::function`: `\|\|` → `&&` three times, and `self.test_depth > 0` → `<` | older (`9a9744a`). They build `ItemKind::Function`'s `test` flag, which only the old resolver reads. Task 27 deletes both. This task named the predicate on the right of the last `\|\|` and changed no operator |
| `visit_item_mod`: `self.mod_dirs.len() == 1` → `!=` | older (`e27612c`): a `#[path]` inside an inline module |
| `visit_item_macro`: the guard `is_ident("macro_rules")` → `true` | older (`65040bd`). The mutant makes an item-position invocation that has an ident, such as `foo! bar {}`, read as a definition. Its name then joins `macro_names`, and a line that invokes it takes the package rule. That only widens a selection |

### Gates

At the tree of `4a8ab9e`, on 2026-12-04, with 21 GiB free.

| Gate | Result |
|---|---|
| Step 1, the whole suite at `31a37fe`, before any code | 768 passed, 3 skipped (`#[ignore]`d), 0 failed. `SKIPPED` 0 |
| `cargo fmt --all --check` | clean |
| `cargo clippy --all-targets --all-features -- -D warnings`, rustc 1.100.1 | clean |
| `cargo +1.88 check --all-targets`, and with `--all-features` | clean |
| `cargo nextest run --all-features --test-threads 2` | 772 passed, 3 skipped (`#[ignore]`d), 0 failed. `SKIPPED` 0, with `llvm-tools` installed. 772 is 768 and the 4 tests of this task |

**One run failed on load, and is not this task's.** The first whole run on the changed tree
stopped at its first failure:
`schemata_outcomes_match_classic_in_schemata_tree_with_dropped_mutants_recorded_unviable`. Its
classic run timed out on `evens` where the schemata run caught it. That test passes no
`--base-coverage`, so it runs none of this task's code. Alone it passed in 78 s. The load average
was 12 a few minutes before. The rerun with `--no-fail-fast` passed 769 of 769, before the fold.

## Task 25: the resolver

Batch M, on 2026-12-04, on Task 24's tree at `1637924`.

| Change | Commit |
|---|---|
| `rules::resolve` and `rules::verdict_holds`. `display_dir` in `src/scope/mod.rs`. The test renderers. `edited`, `as_refs` and `diff_of` in `test_util.rs` | `b8bef3b` |

`resolve` and `verdict_holds` carry the bridge allow, which names Task 26. Every item they reach is
live through them, so the 15 Task 25 bridge allows of Task 24 are gone. `git grep -n
"coverage-scope bridge: Task 25"` lists none.

### Tests

| Test | RED | GREEN |
|---|---|---|
| `scope::rules::test::a_changed_line_marks_its_function_its_package_or_its_test_targets`, the plan's | with the stubs: the first row, `left: {}`, `right: {"body src/lib.rs: f"}`, as predicted | passes |
| `scope::rules::test::the_map_s_concurrency_verdict_holds_only_for_edits_inside_production_function_bodies`, the plan's | with the stubs: the second assertion, `!holds("        3\n", "        4\n")`, the `cfg(any(test, …))` one, as predicted | passes |
| `scope::rules::test::a_rust_file_that_another_crate_includes_marks_that_crate_s_package` | passed at once. With `Rules::included` returning at once by a hand edit: `left: {"body src/generated.rs: g"}`, `right` also holding `"package checker included_file"` | passes, the edit reversed |
| `scope::rules::test::an_inserted_line_marks_its_own_function_of_two_with_one_path` | passed at once. With `&&` as `\|\|` in `Rules::base_function` by a hand edit: `left: [("p", 1..=4)]`, `right: [("p", 5..=8)]` | passes, the edit reversed |

The last two are not in the plan. The first targeted mutation run found them as misses on
contracts this task owns, and no test of Task 26 reaches them. The included-file rule is
soundness: a crate that reads a `.rs` file as data sees every change to it. The base function is
the s2 probe's case: with `||`, a head line in the second of two `cfg` twins took the first twin's
lines, and Task 26 looks a body mark up by its lines. `scope::rules::test::` runs 4 tests, not the
plan's 2.

### Departures

| The plan says | The code does | Why |
|---|---|---|
| step 7 is listed after the line steps, with no word on a renamed file | step 7 runs for every `.rs` file that reaches steps 4 and 5, a renamed one included, after its lines or its rename marks. It reads both trees' `includers`, at the first base line, or else the first head line | a renamed file's includer in another package does not reach it, so the rename's package marks do not cover it. Running it after keeps the plan's order for which cause a package keeps |
| one `Body` mark per function, one `Package` mark per package, one `Target` mark per target, each with its first cause | three `BTreeMap`s with `entry().or_insert_with`, keyed by base file, path and lines, by package directory, and by package directory and source. `Marked` lists the bodies, then the packages, then the targets, each in key order | the first one is kept by construction, with no predicate to mutate. Task 26 names "the first marked package, by directory order", which is the map's order |
| Files: `rules.rs`, `test_util.rs`, `mod.rs` | `tree.rs` too | it held 11 of the 15 Task 25 bridge allows, each naming a reader that now exists |

**A pure rename runs every mutant.** Step 3 comes before step 4, so a renamed `.rs` file whose patch
has no hunks is `base_text`. Probed on this tree: `Changes::parse` of
`diff --git a/src/old.rs b/src/new.rs`, `similarity index 100%`, `rename from`, `rename to` gives
`whole_file: true`, with no lines. Its base text is the head text, so the package rule for both
paths would hold it. The plan says "as today", and the code follows the plan. It is an open question
for the design, not a departure.

**Changes to older code that keep the outcome.**

| Change | Reason |
|---|---|
| `test_util::resolve_both` diffs through `diff_of` | a move. Its body was `diff_of`'s, line for line |

### Targeted mutation run

The regex is `src/scope/rules\.rs:|display_dir`: every function this task wrote. It ran with CI's
flags and the unit tests only, with cargo-mutants `27.1.0+omnith.3`:

```
cargo mutants -vV --re 'src/scope/rules\.rs:|display_dir' --timeout=500 --build-timeout=500 \
  --exclude=windows.rs --exclude=console.rs -o <dir> -- --bin cargo-mutants
```

| Run | Mutants | Caught | Missed | Unviable | Timeouts |
|---|---|---|---|---|---|
| First, with the included-file test | 35 | 26 | 2 | 7 | 0 |
| After the base-function test | 35 | 27 | 1 | 7 | 0 |

Of the 7 unviable mutants, 4 build a `Default` of a type that has none: `Resolution`, `Tree`,
`FnItem` and `Mark`. The other 3 return an `anyhow` error where the error type is `FullInput`.

**The miss left:**

| Mutant | Why it stays |
|---|---|
| `resolve`: `\|` → `&` on the two trees' `macro_names` | no outcome-keeping edit removes it: the union is the design's "a macro either tree defines". The two differ only for a macro that one tree alone defines. Its definition then sits on a changed line, or in a file that a changed `mod` line newly reaches. That line marks the macro's package or target, and a `#[macro_export]` macro reaches only that package's dependents, which its package mark selects. So a body mark the intersection would add instead of an `item_in_body` mark selects nothing the package mark does not. A test would pin the marks, not a selection |

### Gates

At the tree of `b8bef3b`, on 2026-12-04.

| Gate | Result |
|---|---|
| `cargo fmt --all --check` | clean |
| `cargo clippy --all-targets --all-features -- -D warnings`, rustc 1.100.1 | clean |
| `cargo +1.88 check --all-targets`, and with `--all-features` | clean |
| `cargo nextest run --all-features --test-threads 2` | 776 passed, 3 skipped (`#[ignore]`d), 0 failed, 2 slow. `SKIPPED` 0. 776 is Task 24's 772 and the 4 tests of this task. No test failed under load |

Two test doc comments were reworded while the whole run was in progress. After them,
`cargo nextest run --all-features -E 'test(/scope::/)'` passed 69 of 69, and clippy and fmt were
clean again.

## Task 26: the selection, the base check, and the switch

Batch N, on 2026-12-04, on Task 25's tree at `0bc5493`.

| Change | Commit |
|---|---|
| `select` and `select_located` take `rules::Resolution`: the base check, the body, package and target rules, then the plan reasons. `scope_mutants` calls `rules::resolve` and sets `ScopeRecord::verdict_holds`, which `map_verdict` reads. `Trees::read` parses every workspace member. `Reason::Test` loses `because` | `f6c2e25` |

The bridge allows that named Task 26 are gone. `git grep -n "coverage-scope bridge: Task 26"`
lists none. Each item the switch leaves dead carries the bridge allow, which names Task 27: the
`mod` declarations of `resolve`, `lines`, `callers`, `displace`, `foreign`, `paths` and
`typename`, `Because`, `Reason::ChangedSinceMap`, `Displaced` and `NewlyViable`, the `FullInput`
variants `LaggedSpan`, `TestNotInTree`, `UnmappedPackage` and `CompileTimePackage`, `sysroot`,
`PROBED` and `Tree::functions`.

### Tests

The RED column for the plan's selection tests is the run after Step 1, against Task 25's code.
Ten failed and two passed, as the plan predicted.

| Test | RED | GREEN |
|---|---|---|
| `a_change_outside_a_function_body_selects_every_mutant_of_its_package` | the first shape, `p11`: `left: [None, None, None]`. The loop stops there, so `p3`'s row did not run | passes |
| `a_none_plan_mutant_beside_a_changed_signature_or_field_type_is_selected` | `s2`: `left: [None]` | passes |
| `a_changed_file_no_crate_root_reaches_runs_every_mutant_whatever_it_is` | `fixtures/a.json`: `left: None`, `right: Some("unreached_file")` | passes |
| `a_change_outside_a_body_selects_its_package_its_dependents_and_what_their_tests_executed` | `left: [None, None, None]` | passes |
| `a_body_edit_of_a_function_the_map_holds_no_record_of_selects_its_package` | `left: [None, None, None]` | passes |
| `a_map_that_names_no_file_selects_every_candidate` | `left: Some("lagged_span")`, `right: Some("base_differs")` | passes |
| `the_diff_starts_at_the_map_s_tree_and_any_other_base_runs_every_mutant` | the first assertion, the control, passed. The second: `left: None` | passes |
| `a_test_only_change_selects_what_its_own_target_s_tests_executed` | the first row: `left: [None, None, None, None]` | passes |
| `a_package_mark_reaches_a_test_of_no_named_package_and_an_all_plan_beside_it` | `left: [None, None, None]` | passes |
| `a_file_another_crate_includes_as_data_selects_that_crate_s_package` | `left: [None, None, None]` | passes |
| `mutants_with_equal_descriptions_bind_to_their_own_plans_by_position` | passed at once, as predicted. With the position lookup matching on the description alone: `left: [None, None]`, `right: [None, Some("test p::tests::t1 src/lib.rs: d")]` | passes, the lookup restored by an edit |
| `a_none_plan_mutant_in_a_function_whose_body_changed_is_selected` | passed at once, as predicted. With the `unreached` arm giving `None`: `left: [Some("in_diff"), None]` | passes, the arm restored by an edit |
| `schemata::test::a_scoped_run_takes_the_map_s_concurrent_verdict_only_when_the_verdict_holds` | the field was renamed in the same edit, so the E0560 was reproduced by naming the field `tests_changed` again for one build: `struct ScopeRecord has no field named verdict_holds`. With `map_verdict`'s `.filter` dropped: `left: Some((true, 4))`, `right: None` | passes, both restored by an edit |
| `coverage_scope_list_runs_a_proc_macro_s_package_and_its_dependents_in_schemata_compile_time_dependency_tree` | the plan's RED is at `557b6e2`. On this tree, with `package_reason` returning `None` by a hand edit: it fails at `assert_ne!(packaged, [])`, `tests/main.rs:5353` | passes, the edit reversed |
| `coverage_scope_map_links_a_killer_that_ran_where_coverage_could_not_see_to_its_function_in_schemata_env_cleared_tree` | passed at once, as predicted. With the `link_plan_tests` call in `build_map` commented out: it fails at its `assert!`, `tests/main.rs:5253` | passes, the call restored by an edit |
| `a_mark_no_test_executed_runs_full_only_in_an_incomplete_selection_and_selects_an_all_plan`, one new assertion | not in the plan. With `record.target == DOCTESTS` as `!=` by a hand edit: `left: [None]`, `right: [Some("test rustdoc::tests::t1 src/lib.rs: a")]` | passes, the edit reversed |

The last row answers a mutation miss: a doctest of an incomplete selection may have executed a
marked function, and no test asserted it. The `NoProfile` half of the same line was pinned
already.

Step 2 deleted its seven tests, and Step 1 replaced two by their new versions.
`scope::select::test::` runs 15 tests: Task 25's 12, less 9, plus the block's 12. The other
`coverage_scope_` tests passed unchanged, as Step 6 predicted.

### Departures

| The plan says | The code does | Why |
|---|---|---|
| leave each dead item with the bridge allow. Task 27's table names `Via`, `Reached::viable`, `Selector::hunks`, `functions`, `changed_since_map`, `lines`, `check_test`, `mapped`, `instrumented` and `in_crates` | `select.rs`'s selection is written whole, and none of those is left | Step 3 also says `LineMap` leaves `select.rs` and `mod lines;` is dead. `Selector::lines` holds a `LineMap`, and `changed_since_map` and `check_test` read it. The rest served only the old `reach`, `reason` and `locate`. Task 27's `select.rs` row has nothing left |
| Step 4 names what `scope_mutants` calls | it also drops the `ForeignNames::scan` call, so `ScopeRecord::method_callers` stays `None` | only the old `resolve` read the scan. Task 27 deletes the field |
| a body mark the map holds no record of gives a `Package` mark per root | that mark joins the one map of marked packages, where the first cause is kept. Marks list bodies first, so `unknown_function` is kept for a package that a package mark also names | one map, with no second precedence rule. The cause only says why a package runs |
| the bridge allow on `Cause::kind` says the selection reads it | `Cause::kind` is under `#[cfg(test)]` | serde writes the `kind` tag, so only the test renderers call the method |
| `unreached`: a `none`-plan mutant inside a marked function, by the candidate's base line | reads the map mutant's own file and first line, from body marks kept by file | `position` already proved that the map mutant's position is the base position. A recomputed base line and an `&&` go. The `&&` gave a mutant to `\|\|` that only widened a selection |
| the base check: the first line whose hash differs, or the first past the shorter list | numbers the lines with `(1..).zip(…zip_longest(…))` | no `index + 1`, whose two mutants no test saw. A hand probe in `the_diff_starts_…` asserted `BaseDiffers { file: "src/lib.rs", line: 8 }`, the first line that differs, and passed. The probe is removed |

**Two findings for the orchestrator** are in the design's Open questions: 18, the lookup by
extent that no map `build_map` writes can reach, and 19, step (c) still collecting new tests. Open
question 17 holds Task 25's pure-rename question, as the dispatch asked.

### Targeted mutation run

The regex names every function this task wrote or changed: all of `src/scope/select.rs`,
`scope_mutants`, `Trees::read` and `map_verdict`. It ran with CI's flags and the unit tests only,
with cargo-mutants `27.1.0+omnith.3`:

```
cargo mutants -vV --re 'src/scope/select\.rs:|scope_mutants|Trees::read|map_verdict' \
  --timeout=500 --build-timeout=500 --exclude=windows.rs --exclude=console.rs -o <dir> \
  -- --bin cargo-mutants
```

| Run | Mutants | Caught | Missed | Unviable | Timeouts |
|---|---|---|---|---|---|
| First, on the plan's code | 77 | 48 | 14 | 15 | 0 |
| After the base check, the `unreached` lookup and the doctest assertion | 73 | 48 | 10 | 15 | 0 |

Of the 15 unviable mutants, most build a `Default` of a type that has none, or return an
`anyhow` error where the error type is `FullInput`.

**The 10 misses left:**

| Mutant | Why it stays |
|---|---|
| `Trees::read`: the whole body as `Err`, `==` as `!=` at `mod.rs:889`, `&&` as `\|\|` twice and `delete !` at `mod.rs:904-906` | only the integration tests reach `Trees::read`, which reads the workspace from disk. A second run with `-- --test main coverage_scope_list_selects_across_files_and_packages_in_coverage_scope_tree` caught all five: 8 mutants, 5 caught, 1 missed, 2 unviable |
| `Trees::read`: `==` as `!=` in `change.path.extension() == Some("rs")`, `mod.rs:905` | missed by the integration run too, because no `coverage_scope_` diff deletes a file. Older code (`a422396`). This task changed only the `parsed` set above it. The mutant leaves a deleted `.rs` file out of the base, so its lines reach no root and run every mutant (`unreached_file`). It fails closed |
| `reach`: `&&` as `\|\|` in `krate.root == root && !krate.test_only` | it only widens. It gives a test-only target the `none`-plan rule of a unit-test target, for the files its root reaches. Those are test files, or a production file that the root also reaches by a `mod`, whose `none`-plan mutants the target's code can make compile. No outcome-keeping edit removes it: `find` then `is_some_and` differs when two targets share a root, which Cargo allows with a warning |
| `map_functions`: `delete !` on `by_path.is_empty()`, and `<=` as `>` and `>=` as `<` in the extent overlap | the fallback by extent. Open question 18 shows that no map `build_map` writes reaches it, and recommends deleting it in Task 27. A test of it would pin a map shape that does not occur |

### Gates

At the tree of `f6c2e25`, on 2026-12-04, with 15 GiB free.

| Gate | Result |
|---|---|
| `cargo fmt --all --check` | clean |
| `cargo clippy --all-targets --all-features -- -D warnings`, rustc 1.100.1, with a source file touched first | clean |
| `cargo +1.88 check --all-targets`, and with `--all-features`, each after a touch | clean |
| Step 7's filter, `test(/scope::/) \| test(/coverage_scope_/) \| test(/schemata::test::a_scoped/)` | 91 passed, 0 failed, before the mutation answers. `SKIPPED` 0 |
| `cargo nextest run --all-features --test-threads 2 --no-fail-fast` | 779 passed, 3 skipped (`#[ignore]`d), 0 failed, 2 slow. `SKIPPED` 0. 779 is Task 25's 776 with `scope::select::test::` at 15 tests, where it had 12. The integration and verdict tests were replaced one for one. No test failed under load |

The whole suite ran twice. The first run, before the mutation answers, gave the same counts.

## Task 27: delete what the reduction leaves dead

Batch O, on 2026-12-04, on Task 26's tree at `ef6ff95`.

| Change | Commit |
|---|---|
| Delete `resolve.rs`, `callers.rs`, `foreign.rs`, `displace.rs`, `typename.rs`, `paths.rs` and `lines.rs`, every item only they read, and every bridge allow. Delete the body rule's lookup by extent (Open question 18). Replace the outside-package reader test with the dependents reader test | `5a09221` |

`git grep -n "coverage-scope bridge" -- src` prints nothing. The phrase stays in `plan.md` and in
this file, where the tasks name the gate.

`git diff --stat ef6ff95..HEAD -- src` reports 15 files changed, 134 insertions and 5,414 deletions: 5,280 lines fewer.

### What went

| Where | Deleted |
|---|---|
| files | `resolve.rs`, `callers.rs`, `foreign.rs`, `displace.rs`, `typename.rs`, `paths.rs`, `lines.rs`, with their 37 unit tests |
| `scope/mod.rs` | the seven `mod` items and `pub(crate) use foreign::ForeignNames`. `Because`, `Probed`, `PROBED`, `sysroot`. `Reason::ChangedSinceMap`, `Displaced` and `NewlyViable`. `ScopeRecord::method_callers` and `ScopeReport::method_callers`. `Packages::depended_on` and `outside`. `WorkspacePackages::foreign_dirs` and `outside`, and `overriding_paths`. The argument of `WorkspacePackages::packages`. The 15 `FullInput` variants the plan lists, and their `kind` arms |
| `scope/tree.rs` | `Item`, `ItemKind`, `MacroItem`, `Emits`, `TypeDef`, `UseBinding`, `Refers` and `impl Item`. `IndexedFile`'s `items`, `cfg_lines`, `module`, `types` and `uses`, and `IndexedFile::krate`. `Tree::reaches`, `item_at`, `item_by_path`, `items`, `in_cfg`, `line`, `types`, `type_by_path`, `uses`, `file_module`, `files_under`, `crate_of` and `package_of`. The indexer's `items`, `cfg_lines`, `types`, `uses`, `fn_depth` and `self_types`, its `record`, `named`, `type_def` and `inner_attributes`, and the 21 visitor overrides that only recorded items or `cfg` lines. The free functions `idents`, `paths`, `calls`, `field_paths`, `value`, `derive_names`, `use_bindings`, `type_segments`, `FieldDeserialize`, `deserializes`, `DESERIALIZERS`, `emits`, `Emitted`, `derived_items`, `bindable_name`, `is_meta_attribute`, `fragment`, `head_ident` and `use_renames`. The `tests` directory check, which built the old `test` flag |
| `scope/literals.rs` | `Literal`, `Literal::names` and `literals`. The module doc now says what the file holds |
| `scope/diff.rs` | `Changes::replaced` and its test `an_inserted_line_replaced_the_base_lines_its_run_of_changes_deleted` |
| `scope/select.rs` | the lookup by extent in `map_functions`, and its `lines` argument |
| `scope/test_util.rs` | `resolved`, `resolved_with`, `resolved_probed`, `NOT_PROBED`, `default_foreign` and `resolve_both`, and their imports |
| `schemata/mod.rs` | the two `method_callers: None` lines in the tests |

**No kept code reads a built-in list.** `BUILT_IN` in `typename.rs` had one reader, `macro_read`,
which the reduced rule deleted. `git grep -n -i "built.in\|builtin" -- src` names no list after
the deletion. So nothing moved.

`similar` stays where it is. `src/mutant.rs` uses it outside the tests, so `Cargo.toml` and
`Cargo.lock` are unchanged.

### Tests

| Test | RED | GREEN |
|---|---|---|
| `scope::test::every_member_that_depends_on_a_package_directly_or_not_is_its_dependent`, the plan's | `error[E0061]: this method takes 1 argument but 0 arguments were supplied`, at `src/scope/mod.rs`, as predicted. After Step 2 it passed at once, as predicted. With `with_dependencies` stopped after one hop by a hand edit: `left: Some({"mid"})`, `right: Some({"mid", "top"})`, the `leaf` assertion | passes, the edit reversed |

Two kept tests read a deleted accessor, and now read a kept one.

| Test | Change | Reason |
|---|---|---|
| `scope::tree::test::only_files_a_crate_root_reaches_are_indexed_and_an_unreachable_one_may_fail_to_parse` | drops `assert!(!tree.reaches("src/orphan.rs"))` | `Tree::reaches` is dead. The function list beside it already asserts that `src/orphan.rs`'s `c` is not indexed |
| `scope::tree::test::a_file_a_map_names_keeps_the_module_a_crate_root_gives_it` | `tree.crate_of("src/pack.rs")` becomes `tree.roots_of("src/pack.rs")`, which names `["p"]` | `Tree::crate_of` is dead. `roots_of` is what the rules read |

### Departures

| The plan says | The code does | Why |
|---|---|---|
| keep `Tree::functions`, `crate_of`, `reaches` and `line` | `crate_of`, `reaches` and `line` are deleted. `functions` is under `#[cfg(test)]` | none of the four has a reader outside the tests. `build_map` reads `function_at`. `functions` lists the whole index for five `tree.rs` tests, as `Cause::kind` and `Reason::rendered` serve the selection tests |
| delete `type_name` | kept | `visit_item_impl` builds a function's path segment `<Square as Shape>` from it, and `build_map` writes that path |
| `literals.rs`, `select.rs`, `tree.rs`, `mod.rs`, `test_util.rs`, `schemata/mod.rs`, `list.rs` | `diff.rs` too. `list.rs` is unchanged | `Changes::replaced` had one reader, `resolve.rs`. `list.rs` names no deleted item |
| `functions_in(file, module)` stays | `functions_in(file)` | its one caller, `Rules::base_function`, passes `""`, for which the module filter is always true |
| `with_dependencies(names)` | `with_dependencies(name)` | its one caller passes one name |

**Changes that keep the outcome.** Each has a one-line reason.

| Change | Reason |
|---|---|
| each deleted item and file | nothing outside the deleted code and the tests deleted with it read it. The compiler named each one once its reader went |
| the indexer's visitor overrides that only recorded an item | each called the default `syn::visit` walk after the record. The default `Visit` method does the same walk |
| `visit_item_mod` reads `node.content.is_some()` where it bound the braces | the braces were read only by `record` |
| `visit_item_impl` and `visit_item_trait` keep `within` and the walk, and drop `record`, `self_types` and `inner_attributes` | the namespace segment is what `FnItem::path` reads. The rest built `Item`s |
| `Indexer::function` drops `self_type`, the `test` flag, the call scan, the field scan and the `Item` it pushed | only `ItemKind::Function` read them |
| `visit_item_macro` inserts a `macro_rules!` name under the same guard, and drops the `Item` | `macro_names` is all `place` reads from it |
| `map_functions` without the lookup by extent | changes the outcome, by the orchestrator's answer to Open question 18. A function the map holds no record of by path takes the package rule, which selects more, never less |
| `functions_in` and `with_dependencies` lose a parameter | a narrowing to the one value their one caller passes |
| `literals.rs`'s module doc | the file no longer resolves a file by the literals that name it |

### Open questions 18 and 19

**Open question 18 is answered and done.** The design records the orchestrator's answer and that
this task deleted the fallback. Part 2's body rule now says the lookup is by path, and that it
said otherwise until this task.

**Open question 19 is not done, and this task stopped on it as the dispatch asked.** The
orchestrator's answer was conditional: make `wanted_test` stop collecting new tests, if no
selection decision reads coverage from a new test. One does. `scoped_plan` builds each mutant's
plan from the collected tests that execute it, and for a mutant with no map record or a `none`
plan those tests are the whole plan. The probe: `wanted_test` returning `false` for a test the map
does not list, by a hand edit, then
`coverage_scope_run_collects_coverage_only_for_changed_new_and_marked_tests_in_coverage_scope_tree`.
It failed at `tests/main.rs:5764`, collection `tests` 1 where it asserts 2. Its report showed each
of the four `add` mutants with `selected_tests` 1, where the test asserts 2: the new
`add_large_numbers` left their plans. The edit is reversed. `wanted_test`, the test and its name are
unchanged. The design's Open question 19 holds the finding, and corrects its own claim that the
collection "never" costs a kill. Open question 17 stays open, as Task 26 recorded it.

### Targeted mutation run

The regex names every kept function this task changed: the indexer and its visitors in
`src/scope/tree.rs`, `Tree::parse`, `Tree::functions_in`, `WorkspacePackages`'s methods,
`scope_mutants`, `ScopeRecord::report`, `Reason::kind`, `FullInput::kind` and `map_functions`.
It ran with CI's flags and the unit tests only, with cargo-mutants `27.1.0+omnith.3`:

```
cargo mutants -vV --re 'src/scope/tree\.rs:.*(Tree::parse|Tree::functions_in|Indexer|visit_)|WorkspacePackages::|scope_mutants|ScopeRecord::report|Reason::kind|FullInput::kind|map_functions' \
  --timeout=500 --build-timeout=500 --exclude=windows.rs --exclude=console.rs -o <dir> \
  -- --bin cargo-mutants
```

| Run | Mutants | Caught | Missed | Unviable | Timeouts |
|---|---|---|---|---|---|
| First, on the deletion | 115 | 88 | 9 | 18 | 0 |
| `--re 'Reason::kind'`, after the report test | 2 | 2 | 0 | 0 | 0 |
| `--re 'WorkspacePackages::read'`, with `-- --test main coverage_scope_list_runs_a_proc_macro_s_package_and_its_dependents_in_schemata_compile_time_dependency_tree` | 3 | 2 | 0 | 1 | 0 |

Every `select.rs` `map_functions` mutant was caught. The lookup by extent and its three misses
from Task 26 are gone with the code.

**The 9 misses of the first run, and each answer:**

| Mutant | Answer |
|---|---|
| `Reason::kind` → `""` and `"xyzzy"` | a wire field: `scope.selected_by_reason` in `schemata.json` keys its counts by this method, and no test read it. Task 24 left it for after Task 26. The new test below compares each key with the `kind` serde writes for the same reason. Both mutants are caught |
| `WorkspacePackages::read`: `\|=` as `&=` on `proc_macro`, and `\|\|` as `&&` on `proc_macro \|\| compile_time_names.contains(&name)` | older code (`a422396`), not changed here. Soundness: a proc-macro's package must be compile-time. Only the integration test reads a real proc-macro workspace, and it catches both, as the third run shows |
| `visit_item_mod`: `self.mod_dirs.len() == 1` → `!=` | older (`e27612c`): a `#[path]` inside an inline module. Task 24 recorded it. This task changed no operator in it |
| `schemata/coverage/collect.rs`: `map_functions` → `Ok(vec![])` and `Err`, and `delete !` twice | the regex's `map_functions` also names this function, which this task did not change. Not this task's. Left as found |

| Test | RED | GREEN |
|---|---|---|
| `scope::test::the_report_counts_selected_mutants_by_the_kind_each_reason_serializes_as` | passed at once, because the code was there. With `Reason::Unreached`'s arm as `"xyzzy"` by a hand edit: `left` held `"xyzzy": 1` | passes, the edit reversed |

The suite count below includes it.

### Gates

At the tree of `5a09221`, on 2026-12-04.

| Gate | Result |
|---|---|
| `cargo fmt --all --check` | clean |
| `cargo clippy --all-targets --all-features -- -D warnings`, rustc 1.100.1, with a source file touched first | clean |
| `cargo +1.88 check --all-targets`, and with `--all-features`, each after a touch | clean, 0 warnings |
| `cargo nextest run --all-features --test-threads 2 --no-fail-fast` | 742 passed, 3 skipped (`#[ignore]`d), 0 failed, 2 slow. `SKIPPED` 0. 742 is Task 26's 779, less the 38 tests this task deleted (34 in `resolve.rs`, 2 in `foreign.rs`, 1 in `lines.rs`, 1 in `diff.rs`), plus the report test. The dependents reader test replaced the outside-package test one for one. A run before the report test gave 741. No test failed under load |

Disk fell below 12 GiB three times. `cargo clean` on this worktree ran before the first whole
suite and before the first mutation run. The second and third mutation runs started at 9.4 GiB
before a clean, which broke the dispatch's rule. The clean ran after them.

## Task 28: delete the body rule

On 2026-12-07, on `10654df`. Design, Approach, Decision, 2026-12-07: no body rule.

| Change | Commit |
|---|---|
| Kane's answers of 2026-12-07 to Open questions 11, 20, 22 and 24, in the design | `a98db2c` |
| Delete the body rule: every production change takes the package rule | `25ccf0c` |

`git diff --stat 10654df -- src tests` reports 7 files changed, 347 insertions and 1,257
deletions: 910 lines fewer. `git grep -n -e 'verdict_holds' -e 'marked_tests' -e
'UnobservedChange' -e 'OutsideBody' -e 'macro_names' -- src` prints nothing.

### What went

`graft callers <symbol> --depth all` named no reader of a deleted function outside the deleted code
and its tests. `git grep` checked the fields, which graft does not index.

| Where | Deleted |
|---|---|
| `scope/tree.rs` | `Place`'s lifetime, and `Body`, `InBodyItem` and `OutsideBody`, which become `Production`. `Tree::macro_names` and its field, the walk's `macro_names`, and the indexer's `macro_names` and its insert in `visit_item_macro`. `Opaque`. `FnItem`'s `body`, `const_fn`, `support` and `opaque`. `Tree::functions_in`. `is_cfg_support`, the indexer's `support_depth`, `test_item_depth` and `in_support`, `Reach::support`, `Reached::support`, and the loop in `Tree::parse` that set `support`. `Indexer::function`'s `const_fn` and `body` parameters |
| `scope/rules.rs` | `Mark::Body`, `verdict_holds`, `Rules::macros`, `Rules::changes`, `Rules::packages`, `Rules::body`, `Rules::base_function`, `Marks::bodies` and `Marks::body`. `resolve`'s `packages` parameter |
| `scope/mod.rs` | `Reason::Test`, `Unplanned` and `Unreached`. `Cause::OutsideBody`, `ItemInBody`, `CompileTime` and `UnknownFunction`, which become `Cause::Production`. `Cause::kind`. `FullInput::UnobservedChange`. `Packages::compile_time`, `WorkspacePackages::compile_time`, its fill and the `compile_time_packages` import. `ScopeRecord::marked_tests` and `verdict_holds`. `FrontHalf::concurrent_baseline` and `Source` |
| `scope/select.rs` | `DOCTESTS`. `Located::marked_tests`. `Reached`'s `tests`, `selections` and `bodies`. The `incomplete` scan and the `Mark::Body` arm of `reach`, which now returns `Reached`. `map_functions`. The plan-reason match at the end of `reason`. `test_name`. `select` is private |
| `schemata/mod.rs` | `map_verdict`, the branch that took the map's verdict, and the two lines that set `front_half.concurrent_baseline`. `wanted_test`'s `marked_tests` parameter. The `from_map` field of the `schemata.jobs.chosen` event |

`FnItem`, `Tree::function_at` and `Tree::functions` stay: `build_map` reads them until Task 29.
`CrateRoot::name` and `CrateRoot::proc_macro` stay for Task 29, which deletes them.

### Tests

The filter `test(/scope::/) | test(/coverage_scope_/) | test(/schemata::test::a_scoped/)` named
54 tests before Step 1 and 47 after Step 6, 7 fewer, as the plan predicts. The `--list` diff names
the 8 deletions the plan lists, F1's test, and four renames.

| Test | RED | GREEN |
|---|---|---|
| `scope::select::test::a_body_edit_selects_a_mutant_whose_tests_never_executed_the_edited_function`, F1 | at `10654df`'s code: `left: [None, Some("test p::tests::t1 src/lib.rs: g")]`, as predicted. `h`'s mutant is the one the soundness probe showed missed | passes |
| `scope::rules::test::a_changed_line_marks_its_package_or_its_test_targets` | `left: {"body src/lib.rs: f"}`, the first row, as predicted | passes |
| `scope::rules::test::a_rust_file_that_another_crate_includes_marks_that_crate_s_package` | `left: {"body src/generated.rs: g", "package checker included_file"}`, as predicted | passes |
| `scope::tree::test::each_line_sits_in_one_place`, `an_item_of_any_kind_under_cfg_test_is_test_only` and `a_file_takes_test_code_and_roots_from_every_way_a_root_reaches_it` | does not compile: no variant `Place::Production` (2), and `place` takes 3 arguments (3), as predicted | pass |
| `scope::select::test::a_mutant_the_map_does_not_hold_runs_every_mutant` | could not run at `10654df`: Step 3 had broken the test build. With `reason` reading `position(…).ok()` and returning `Ok(None)` on `None`, by a hand edit: `left: None`, `right: Some("mutant_not_in_map")` | passes, the edit reversed |
| `scope::select::test::mutants_with_equal_descriptions_bind_to_their_own_plans_by_position` | as above. With `position` matching on the description alone: `left: [None, None]` | passes, the edit reversed |
| `coverage_scope_list_runs_a_changed_package_its_dependents_and_what_their_tests_executed_in_coverage_scope_tree` | at `10654df`'s binary: `assert_ne!(kinds, [])` fails, as predicted | passes |
| `coverage_scope_list_runs_a_proc_macro_s_package_and_its_dependents_in_schemata_compile_time_dependency_tree` | at `10654df`'s binary: the cause kind is `compile_time` | passes |
| `coverage_scope_run_records_why_a_mutant_run_the_classic_way_was_selected_in_coverage_scope_tree` | at `10654df`'s binary: the reason kind is `test` | passes |
| `coverage_scope_run_collects_coverage_for_the_tests_the_map_does_not_list_in_coverage_scope_tree` | passed at once at `10654df`'s binary, as the plan allows. With `wanted_test` returning `false`, by a hand edit: the collection count, `left: 0`, `right: 1` | passes, the edit reversed |
| `coverage_scope_run_retests_missed_mutants_classically_when_an_env_cleared_executable_appears_in_schemata_env_cleared_tree` | passed at `10654df`'s binary. After Step 6 it failed at its last assertion until `-j1` (Departures). With `-j1` and without the loop that empties the plans, by a hand edit: the last assertion fails, as the plan predicts | passes |
| `coverage_scope_run_proves_each_killer_s_command_once_in_coverage_scope_tree` | passed at `10654df`'s binary. After Step 6 its `lazy_baselines == 1` failed with 5 (Departures). With the lazy baseline's deduplication removed by a hand edit (`prove` and `needs_proof` stop reading `proven`), the new `all_unique` assertion fails | passes, the edit reversed |

### Departures

| The plan says | The code does | Why |
|---|---|---|
| `the_diff_starts_at_the_map_s_tree…`'s doc comment: its "third sentence" becomes the new one | the fourth sentence, "Read from the map's tree, `g`'s edit reaches `t1`.", is replaced | the new text starts "Read from the map's tree", and replaces the sentence that starts the same way. Replacing the third would have left the two contradicting each other |
| `coverage_scope_run_proves_each_killer_s_command_once…` keeps `lazy_baselines == 1` | it asserts the property: each `scope.lazy_baseline.done` event names a distinct command, there is at least one, and `lazy_baselines` equals their count. Its comment says why several commands are proven | the plan's 1 was read from the code, not run. The package rule now selects all 25 other mutants of `app` and `util`. Five distinct commands are proven, each once: the whole unit-test binary for `add`'s kills, `zz_limit`'s plan test, and three plan tests of `app`. A probe of `debug.log` showed them |
| `coverage_scope_run_retests_missed_mutants_classically…`: the plan predicted that emptying the plans is enough | it also passes `-j1`, and its comment says why | before this task, the run reused the map's concurrency verdict and ran no jobs probe. Now the jobs probe runs the CLI test with no mutant active. The probe finds the env-cleared executable before the mutants run, so the fallback reason is `environment_cleared`, not `environment_cleared_during_mutants`. `-j1` runs no probe. The plan's reading looked at the narrowed baseline only |
| `the_report_counts_selected_mutants_by_the_kind_each_reason_serializes_as`: only the cause changes | the `Test`, `Unplanned` and `Unreached` reasons leave its list too | the variants are deleted |
| `Rules` keeps `changes` and `packages`, and `resolve` keeps its `packages` parameter | both fields and the parameter are deleted. The rules tests' `marked` helper loses its `packages` parameter, so its verbatim calls lose `&Packages::default()` | Step 6: "let the compiler name what each deletion leaves dead". It named the two fields, then the parameter. **Tasks 32 and 33's verbatim calls `rules::resolve(&base, &head, &changes, &Packages::default())` now take three arguments.** Task 32 adds a read of `Changes::base_line` to `resolve`, so it may add `changes` back to `Rules` |
| delete `in_support` and `support_depth` | `test_item_depth` goes too | `in_support` was its only reader |
| `a_change_outside_a_body_selects_its_package…` is unchanged but for the cause | `..Packages::default()` leaves its `Packages` literal | `Packages` has one field now, so clippy's `needless_update` refuses it |
| the `a_file_takes_test_code_and_roots…` `names` closure as written | `rustfmt` puts it on one line | formatting |
| `mod.rs`'s module doc and `Reason::Package`'s doc are not named | each no longer names the body rule | they described the deleted rule |

**Changes that keep the outcome.** Each has its reason.

| Change | Reason |
|---|---|
| each deleted item | nothing outside the deleted code and the tests deleted with it read it. The compiler named each one once its reader went |
| `wanted_test` finds the selection with `find` and asks `!any` | with no `marked_tests`, the old `Some(index)` arm always returned `false`, so the answer is `true` exactly when the map does not list the test |
| `wanted` in `test_mutants` maps `base_map` alone, not `scope.zip(base_map)` | `base_map` is `scope.and_then(|scope| scope.base.as_ref())`, so it is `Some` only when `scope` is, and the closure no longer reads `scope` |
| `visit_trait_item_fn` tests `node.default.is_some()` | `function` no longer takes the body, so the binding had no reader |
| `Resolution::marked` renders `Unresolved` as `full <kind>` | a deliberate behaviour change of a test helper, as the plan states: an expected empty set now fails on an unresolved input. The `// a note` rows test it |

The body rule's removal is a deliberate behaviour change. F1's test, the rules test and the
integration tests above pin it.

### Finding: the lazy baseline proves kills by tests the narrowed baseline passed

Found while working out the `proves_each_killer` departure, and not fixed here. In that run the
narrowed baseline ran four plan tests, `tests::total_doubles_and_adds_one`,
`pack::tests::pack_offsets_the_kind`, `tests::greeting_is_hello` and
`nine_is_under_the_limit_and_ten_is_not`, and `baseline_tests` is 4. Kills by each of them were
then proven again, one `scope.lazy_baseline.done` per command. `LazyBaselines::needs_proof`
should skip a kill by a test the narrowed baseline passed. `app` has no binary target, so the
two-programs rule in `from_passed` does not explain it. Not probed further: either the passed
set's `(target, name)` keys differ from the kill's `FailedTest`, or the kill names no test. It
fails safe: a needless proof costs one run of the command, never a kill. Before this task no
integration test ran this path, because the narrowed baseline ran no test in it. Owner: the
orchestrator.

### Gates

At the tree of `25ccf0c`, on 2026-12-07.

| Gate | Result |
|---|---|
| `cargo fmt --all --check` | clean |
| `cargo clippy --all-targets -- -D warnings`, and with `--all-features`, rustc 1.100.1, each after a touch | clean |
| `cargo nextest run --all-features --test-threads 2 --no-fail-fast` | 735 passed, 3 skipped (`#[ignore]`d), 0 failed, 2 slow. 735 is Task 27's 742, less the 8 tests this task deleted, plus F1's test. The other changed tests were renamed or replaced one for one |
