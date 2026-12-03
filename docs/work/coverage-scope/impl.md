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

**The mutation line tested one mutant at a time.** Its jobs probe passed at 1 and 2 jobs, and
failed at 4 at 500.06 s, the `--timeout` value. The concurrent baseline failed too. The run then
warned that the tests interfere, and set 1 worker. The baseline took 406 s on the shared machine,
so a mutant whose plan is the whole suite can reach the 500 s timeout. That is the likely cause of
the 3 timeouts. It is not shown. They are:

```
src/output.rs:578:9: replace ScenarioOutput::take_failed_test -> Option<String> with Some("xyzzy".into())
src/output.rs:592:9: replace ScenarioOutput::log_since -> Result<String> with Ok("xyzzy".into())
src/schemata/mod.rs:579:9: replace Report::record_lazy_baselines with ()
```

Re-derive the counts from the run's `mutants.out`:

```
jq -c '{total_mutants, caught, missed, timeout, unviable}' outcomes.json
jq -c '{mutants, embedded, fallback, jobs, test_jobs, concurrent_baseline_passed, jobs_probe}' schemata.json
```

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

**Open question 7 is still open.** No task in Batches H to J builds `markers_recorded`.

**`rust-src` is installed on Kane's machine now.** Another process installed it into the 1.100.1
toolchain during Batch H. The first map run of probe (d) failed on that install. Design Measured
14 records the state on 2026-12-01, when it was not installed.
