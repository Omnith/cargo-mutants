# coverage-scope: what shipped

A run that collects coverage now writes a coverage map, `mutants.out/coverage.json`. A later run
given the map and a diff, `--in-diff <diff> --base-coverage <map>`, selects the mutants the diff
can affect, records why it selected each, and runs every mutant when an input can't be resolved.
A scoped run also takes the concurrent-baseline verdict from the map, baselines only its plan
tests, and collects coverage only for the tests the diff reaches. Step (d), a dependency build
kept across runs, is not built: its probe saved about 1.5% of the front half.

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
