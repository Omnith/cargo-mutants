# cargo-mutants changelog

## Unreleased

- Fixed: A child process that cargo-mutants started, such as a mutant's tests, is now killed when cargo-mutants stops on an error or a panic while the child runs. Before, a child was killed only on a timeout, a failed test or an interrupt, and only when nothing failed first. An interrupt when nothing read cargo-mutants' stderr any more, as on Ctrl-C of `cargo mutants 2>&1 | tee log`, was such a failure: writing the interrupt message panicked, and the child kept running in its own process group after cargo-mutants exited. A `SIGKILL` of cargo-mutants still leaves its child running, because no handler runs.

- Fixed: On Unix, terminating a child sends `SIGTERM` to its process group, then `SIGKILL` to whatever of the group is still there after at least 3 seconds. Before, cargo-mutants sent only `SIGTERM`, then waited with no bound, so a test that ignored `SIGTERM` hung the run. On Windows the child is still killed at once. A group that exits on `SIGTERM` is not held for the grace. On Linux, when PID 1 does not reap, as when cargo-mutants itself is PID 1 in a plain `docker run`, a dead member stays in the group as a zombie. Then every termination waits the whole grace. Use an init that reaps, such as `docker run --init`.

- Changed: With `--schemata`, a mutant that deletes a field from a struct literal with a base is embedded in the schema when no later code can name what the deletion moves: when the base is a call, a method call or a struct literal, or when the literal is its function body's tail expression, alone or as the only argument of `Ok(…)` or `Some(…)`. Before, every such mutant was built separately. A literal with any other base still falls back, with the reason `struct_base`: deleting a field moves it out of the base too, and a later use of the base would fail to build outside the mutant's arm, sending every mutant in its file to a build of its own. A literal in a const context falls back with the reason `const_context`. A missed struct-field mutant is tested again the classic way, with the reason `struct_field_missed_retest`: the schema's original arm can fix a type that the deletion leaves to inference, so such a mutant can build in the schema and not classically. A struct-field mutant that times out is tested again the classic way too, in any file, keeping the reason `source_read_by_tests_missed_retest` in a file that tests might read. That costs a classic build for each such mutant, and a real hang costs one more full timeout; its verdict stays `Timeout`. Each mutant handed to the classic way after a schema test records that test on its `fallback_mutants` entry in `schemata.json`, as `schema_attempt` with its `summary` (`MissedMutant` or `Timeout`) and `seconds`, so a hang with the schema stays visible when the classic way records another outcome. A caught one keeps its schema outcome. So it can be caught where a classic run calls it unviable, or, where the deletion leaves an integer literal's type to its default, where the classic mutant builds with another type and is missed. A literal with an outer attribute falls back as `unsupported_genre`: in the schema the attribute would sit on an expression in parentheses, which doesn't build. Two shapes still keep the schema from building, so their site's or file's mutants fall back, with the right verdicts at the cost of builds: a deleted field that fixes a type another field's code needs, and a field that holds a closure or an `async` block. A known limit, for every embedded mutant and not only these: the schema puts each alternative on one line, the first line of its site, so code in that site that reads its own source position, through `#[track_caller]`, `Location::caller()`, `line!()` or `column!()`, reads another line or column than the classic mutant does. The schema can then catch a mutant the classic way misses. A tree that relies on exact verdicts should keep such reads out of mutated expressions.

- Fixed: With `--schemata`, a mutant whose alternative text would hold a newline, from a string literal that spans lines, falls back with the reason `untokenizable_alternative`. Before, its arm added a line to the schema, which moved every later line and failed the schema's baseline, so every mutant of the package was tested the classic way.

- Fixed: A match whose only wildcard arm has a guard, `_ if cond =>`, no longer gets a mutant that deletes each of its other arms. The guarded arm does not make the match exhaustive, so nearly every such mutant failed to build with `E0004`. A match with a guarded `_` and an unguarded binding catch-all, `x =>`, now also loses its arm deletions, and one of those could build. syn cannot tell a binding from a unit variant or a const, so a binding is not counted as a catch-all. With schemata, one unbuildable mutant drops its whole file from the shared build, so every mutant in that file was built separately. On one package, one such match sent 174 mutants to separate builds, which took half the summed time of the run's mutants. The guard's `true` and `false` replacements are still generated.

- Changed: A function that returns an unrecognized type with one type argument, `T<A>`, is now also replaced with `Default::default()`. Before, cargo-mutants tried only `T::new()`, `T::from_iter`, `T::new(..)` and `T::from(..)`. A type with none of those fails to build with every one, even when it implements `Default`, so no replacement of the whole function body was tested. iced's `Task<T>` is such a type. On one iced application, 3 of 43 functions returning `Task` could return `Task::none()` and still pass every test. For a type that does not implement `Default`, the new mutant is unviable, and with schemata it is usually proven so by the shared build. For some types it repeats a value another replacement already gives, or the original body's: `RwLock<T>` gets both `RwLock::new(Default::default())` and `Default::default()`, and `Weak<T>` and `PhantomData<T>` have only one empty value. Such a mutant cannot be caught. A nested `T<A>` also gets `Default::default()` as its inner value, so each nesting level adds the outer type's `from_iter`, `new` and `from` forms of it.

- Changed: This fork's version carries build metadata, `27.1.0+omnith.6`, so `cargo mutants --version` tells it apart from the upstream release it's based on.

- Changed: In a scratch build dir, cargo commands no longer see `CARGO_INCREMENTAL` or `CARGO_BUILD_INCREMENTAL` from the environment when the value turns incremental compilation off. Cargo config and the profile decide instead. So a mutant tested on its own builds incrementally even where a shell or CI job turns incremental compilation off. On one package, the fallback phase took 0.42 to 0.70 of the time it took with incremental compilation off. Each build dir holds an incremental cache while the run lasts, about 1.5 GB on that package. To keep incremental compilation off, set `incremental = false` in the profile, `CARGO_PROFILE_<NAME>_INCREMENTAL=false`, or `build.incremental = false` in cargo config. CI jobs that set `CARGO_INCREMENTAL=0` to save disk should use one of these. So should CI jobs that set it for sccache, which does not cache incremental crates. A switch set to turn incremental compilation on (`CARGO_INCREMENTAL=1` or `CARGO_BUILD_INCREMENTAL=true`) is kept. `--in-place` keeps the environment. The tests that cargo runs also don't see a removed switch. The coverage build stays non-incremental, because it runs once per run. Seeding a build dir no longer copies the incremental cache. The removal is printed once per run and recorded as `removed_env` in `schemata.json`. See [Incremental compilation](https://mutants.rs/build-dirs.html#incremental-compilation).

- Fixed: A check or build that fails because the disk is full, or a disk quota is exceeded, now stops the run with an error that names the phase's log and quotes the line that says so. The other jobs stop after the mutant each holds. Before, the mutant was recorded as unviable, so a full disk could hide a missed mutant. A source line that rustc quotes in a diagnostic does not trigger the stop, even when it holds the same message. Nor does one that a build script forwards from a C compiler as a warning. The test phase is not checked, because a test's own output can hold the message.

- Changed: cargo-mutants now builds the tree once for all the mutants it can, rather than once per mutant, using *mutant schemata*: all the mutants are compiled into one program, and each is selected at runtime by an environment variable, so each mutant costs only a run of the tests. Mutants that can't be embedded, such as those in `const` contexts or proc-macro crates, are still built and tested separately in the same run, as are missed mutants whose result with the schema might differ, for example because tests read their source file. Mutants whose compile errors prove them unviable are recorded as unviable without building them again. Without `--jobs`, cargo-mutants measures how many mutants to test at once. On one crate with 2,074 mutants, a full run took 9 minutes, against an estimated 5.5 hours before. Schemata don't support `--test-tool=nextest`, `--in-place`, `--check`, or `--baseline=skip`: with any of these, every mutant is built separately, and cargo-mutants says so. Turn schemata off with `--no-schemata` or `schemata = false` in `.cargo/mutants.toml`. Because mutants are tested concurrently, the order of results can vary between runs; use `-j1` for a fixed order. If no test process records running the tree's code with the mutant id, as when a target runner runs tests in a sandbox, every mutant is built separately, with a warning. See [Mutant schemata](https://mutants.rs/schemata.html).

- New: With schemata, if the tests fail with the schema and no mutant selected, and some files are named by string literals so that tests might read them as text, as a test that checks generated code is current does, cargo-mutants leaves those files out of the schema, rebuilds it, and runs the baseline again. If it passes, only the mutants in those files are tested the classic way (reason `source_read_by_tests`), rather than every mutant; if tests read a crate root, every mutant of its package is (reason `crate_root_read_by_tests`). The retry and its cost are recorded as `baseline_retry` in `schemata.json`. See [Mutant schemata](https://mutants.rs/schemata.html#the-whole-run).

- New: With schemata, each mutant runs only the tests that execute its code, according to coverage of the unmutated tree, fastest first, confirming a missed mutant by running all the tests. A mutant whose code no test executes is reported missed without running tests, and listed in `uncovered.txt`, only if the schema also recorded that its code never ran in the baseline; if it ran, for example in a process that a test killed, which writes no coverage, all the tests run for it. This needs the `llvm-tools` rustup component for the toolchain that builds the tree (`rustup component add llvm-tools`); without it, all the tests run, and cargo-mutants says so once. `--test-selection=all` or `test_selection = "all"` runs all the tests. See [Coverage-based test selection](https://mutants.rs/schemata.html#coverage-based-test-selection).

- New: `--test-selection=auto`, the default, collects coverage only when that's expected to take less time than it saves, so that a small run, such as a short `--in-diff`, no longer spends longer collecting coverage than testing its mutants. Coverage is now collected after the schema's baseline, in a copy of the tree seeded from the schema's build, so the choice can use this run's measurements: the schema's build time and the tests' run time, against the number of mutants. The choice and its estimates are recorded in `schemata.json` as `coverage_decision`. `--test-selection=coverage` always collects coverage, and `--test-selection=all` never does. See [Choosing automatically](https://mutants.rs/schemata.html#choosing-automatically).

- New: cargo-mutants stops a mutant's tests as soon as the test harness reports a failed test, rather than waiting for the rest of the tests in that binary, which can make caught mutants much faster to test when some tests are slow. Only failures of tests that passed in the baseline are trusted. The caught mutant's log then names the failing test, and gives a command that reruns just that mutant with the complete output of its tests. `--stop-tests-on-failure=false` or `stop_tests_on_failure = false` in the config turns this off. See [Fail-fast tests](https://mutants.rs/fail-fast.html).

- New: With `--jobs` greater than 1, the extra build directories are seeded with a copy of the baseline build's `target/` directory, so each job no longer builds all dependencies from scratch before testing its first mutant. Workspace packages are still rebuilt in each build directory. The copy uses reflinks where the filesystem supports them. Turn this off with `--seed-target=false` or `seed_target = false` in `.cargo/mutants.toml`.

- Fixed: Copied source files now always get a modification time of now, including when the filesystem doesn't support reflinks. Previously the source file's modification time was sometimes kept.

- New: At the end of a run cargo-mutants prints a short breakdown of where the time went, just before the final summary line: time spent in cargo versus wall-clock time and worker utilization, per-phase median/p95/max times for mutants, the baseline's times, time spent on each outcome (such as unviable mutants and timeouts), and the slowest mutants. It's hidden by `--no-times`, and always written to `mutants.out/debug.log` as structured events. See [Timing breakdown](https://mutants.rs/output.html#timing-breakdown).

- Fixed: `mutants.out/outcomes.json` is now replaced atomically, so it's never left truncated or invalid if cargo-mutants is killed while writing it. While mutants are being tested, it's rewritten at most about once per second rather than after every mutant, which removes several seconds of quadratic serialization cost from large runs. It's still written immediately after the baseline, and brought fully up to date when the run finishes or is interrupted.

- New: `#[mutants::exclude_re("pattern")]` attribute to exclude specific mutations by regex, without disabling all mutations on the function. The attribute can be placed on functions, `impl` blocks, `trait` blocks, modules, files, and on expressions that can carry an attribute (such as `match`, struct literals, call expressions, method calls, and unary expressions). Multiple patterns can be applied. Also supported within `cfg_attr`. Requires the [mutants](https://crates.io/crates/mutants) crate version `0.0.5` or later.

- Fixed: `#[mutants::skip]` (and `#[cfg_attr(..., mutants::skip)]`) is now honoured when placed on `const` and `static` items, including associated constants in `impl` and `trait` blocks. Previously the attribute was silently ignored on these items and operator mutants inside the initializer expression were still generated ([#508](https://github.com/sourcefrog/cargo-mutants/issues/508)).

- Fixed: `--re` and `--exclude-re` (and `examine_re` / `exclude_re` in the config file) now also filter the mutants that delete a field from a struct literal with a `..` base expression. Previously those mutants were always generated, whatever the filters.

- Fixed: Shorter temporary directory names on Windows, to reduce the risk of running into the 260-character path limit.

- Fixed: Support for Illumos, by updating to `fs4`.

- Fixed: The command that a stopped mutant's log gives to rerun it now repeats the options given on the command line, such as `--features`, `--profile`, `--cargo-arg`, `--test-package`, timeouts, and the arguments after `--`, leaving out only those that select mutants or shape the run, so the mutant is built and tested as it was. It writes its output to `mutants.out/rerun/mutants.out`, so running it no longer moves the run's `mutants.out` to `mutants.out.old`. Its PowerShell quoting now also doubles typographic single quotes.

- Docs: Stopping tests at the first failure can record a mutant as caught that would otherwise have timed out, if it makes one test fail and another hang, which can change the exit code. The log of a stopped mutant doesn't have the output that libtest prints after all the tests finish, such as the failing test's panic message.

- Fixed: Options that can't be used together, such as `--schemata --in-place` or `--no-schemata --test-selection=coverage`, and `--test-selection=coverage` without llvm-tools, are rejected before the previous `mutants.out` is moved to `mutants.out.old`.

- Changed: `caught.txt`, `missed.txt`, `timeout.txt`, and `unviable.txt` are rewritten at the end of the run, including an interrupted run, in the order the mutants were discovered, so they don't vary with the order in which concurrent jobs finish. `outcomes.json` keeps the order in which mutants finished.

- Fixed: Each build directory now builds into its own `target/` directory, even if `CARGO_TARGET_DIR`, or `build.target-dir` in cargo config, names a target directory for all builds. Previously, concurrent jobs then built into the same directory, and could test one mutant with another's build products. Build products already in the configured directory aren't reused. With `--in-place`, the configured directory is still used.

## 27.1.0

Released 2026-06-02.

- Fixed: Support the new TOML 1.1 syntax that's supported by Cargo in Rust 1.94. Thanks to @Coruscant11.

- New: Mutate `NonZero<T>` into `1`, and also into `-1` when `T` is or may be signed. Previously, only types like `NonZeroUsize` were mutated.

- Docs: Clarify that `#[mutants::skip]` is honoured at every scope where attributes can be placed, not only on functions: `impl` blocks, `trait` declarations, modules, files (as `#![mutants::skip]`), and expressions that can carry an outer attribute. Only the documentation was misleading; the behaviour is unchanged.

- Fixed: Set the mtime on files copied using reflinks to the scratch directory, so that they're not deleted prematurely by tools that delete old files from `/tmp`.

## 27.0.0

Released 2026-03-07.

- Changed: Command line values for `--file`, `--exclude`, `--examine-re`, and `--exclude-re` are now combined with, rather than replacing, values given in the configuration file, consistently with every other option that takes a list. (Use `--config=OTHER` or `--no-config` to avoid using values in the configuration.) Thanks to @sandersaares for pointing this out.

- New: `--Zmutate-file` lists the mutants generated from a single Rust source file in text or JSON, without reading or requiring a containing package. This is intended as an aid for developing and debugging mutation patterns.

## 26.2.0 - 2026-01-31

- New: Mutation diffs are included in JSON listings and `mutants.json`.

- Fixed: Mutate `NonZeroUsize` into e.g. `1.try_into().unwrap()`: the previously generated mutants were always unviable. Thanks to @sandersaares.

## 26.1.2 - 2026-01-15

- No content changes, just iterating on release automation.

## 26.1.1 - 2026-01-15

- Switch to using release-plz for release automation.
 
## 26.1.0 - 2026-01-15

- New: Added a `name` field in the JSON representation of mutants. Thanks to @0xLoopTheory.

- Changed: Minimum supported Rust version increased to 1.88.

- Fixed: Fix build on musl by disabling, for now, reflink copies.

- Fixed: Don't error on diffs that contain only git file moves, by moving to Flickzeug. Thanks to @eirnym.

## 26.0.0 2025-12-07

- Changed: The default is now *not* to shuffle mutants: they run in the deterministic order they are generated in the source tree. This should give somewhat better locality of reference due to consecutively testing changes in each package or module. The previous behavior can be restored with `--shuffle`.

- New: `--cargo-test-arg` option to pass additional arguments to `cargo test`.

- New: `--sharding` option to control how mutants are distributed across multiple machines, with choices of `slice` or `round-robin`.

- Changed: The default sharding strategy is now `slice`; previously it was `round-robin`. Sliced sharding gives each worker better locality of reference due to testing changes to related packages, but may make the runtime more uneven between workers if some packages are slower to test than others.

- Changed: Tree copying now attempts to use reflinks (copy-on-write) for faster copying on supported filesystems (Btrfs, XFS, APFS), with automatic fallback to regular copying.

- Book: Recommend using the `-Zunstable-options --fail-fast` argument to test targets to speed up mutation testing, on recent nightly toolchains.

- Fixed: Don't error if the `--in-diff` patch file contains non-UTF-8 data in non-Rust files, or contains messages about binary files or git index changes.

- New: `start_time` and `end_time` fields in `outcomes.json`.

- New: Delete individual fields from struct literals that have a base (default) expression like `..Default::default()` or `..base_value`. This checks that tests verify each field is set correctly and not just relying on default values.

- New: `cargo_mutants_version` field in `outcomes.json`.

- Changed: Functions with attributes whose path ends with `test` are now skipped, not just those with the plain `#[test]` attribute. This means functions with `#[tokio::test]`, `#[sqlx::test]`, and similar testing framework attributes are automatically excluded from mutation testing.

- Changed: The bitwise assignment operators `&=` and `|=` are no longer mutated to `^=`. In code that accumulates bits into a bitmap starting from zero (e.g., `bitmap |= new_bits`), `|=` and `^=` produce the same result, making such mutations uninformative.

## 25.3.1 2025-08-10

- Fixed: cargo-mutants' own tests were failing on nightly due to a change in the format of messages emitted by tests.

## 25.3.0 2025-08-10

- New: A specific clearer error if a valid non-empty diff changes no Rust source files, and so matches no mutants. Thanks to @brunoerg.

- New: cargo-mutants can emit GitHub Actions structured annotations for missed mutants, which appear as warnings outside of the log text. This behavior is on by default when the `GITHUB_ACTION` environment variable is set, can be forced on with `--annotations=github` and forced off with `--annotations=none`.

## 25.2.2 2025-07-18

- Changed: The mutant name of "replace match guard" mutations now includes the original match guard, for example `replace match guard path.path.is_ident("str") with true in type_replacements`. Similarly, the "delete match arm" mutation includes the pattern of the arm, for example `delete match arm BinOp::BitOr(_) in ...`.

- Internal: Automatically publish cargo-mutants to crates.io from GitHub Actions.

## 25.2.1 2025-07-10

- Fixed: Updated to `syn` 2.0.104, which understands new Rust syntax including impl trait precise capturing.

## 25.2.0 2025-06-30

- New: `gitignore` config key in `.cargo/mutants.toml` to control whether `.gitignore` patterns are respected when copying source trees, corresponding to `--gitignore`.

- Changed: The mutant name for mutations of `match` statements and guard expressions now includes the enclosing function name, for example `replace match guard with true in find_path_attribute`.

## 25.1.0 2025-06-05

- **Changed**: The `--gitignore` option now defaults to `false`, meaning `.gitignore` patterns are no longer respected when copying source trees by default. The `/target` directory is still excluded by default through explicit filtering. To restore the previous behavior, use `--gitignore=true`.

- New: Mutate `>` to `>=` and `<` to `<=`.

- Changed: Mutate `&T` to `Box::leak(Box::new(...))`, instead of a reference to a value, so that mutants aren't unviable due to returning references to temporary values.

- New: `--copy-target` option allows copying the `/target` directory to build directories. By default, the target directory is excluded to avoid copying large build artifacts, but `--copy-target=true` can be used if tests depend on existing build artifacts.

- New: Feature-related options can now be configured in `.cargo/mutants.toml`: `features`, `all_features`, and `no_default_features`. Command line arguments take precedence over config file settings for boolean options, while features from both sources are combined.

- New: Produce a json schema for the config file with `--emit-schema=config` to support schema-guided editing. The schema has been proposed to SchemaStore so many editors should in future support it automatically.

- New: The config file path can be specified with the `--config` option, overriding the default of `.cargo/mutants.toml`. (The pre-existing `--no-config` option turns it off.)

## 25.0.1 2025-02-08

- New: Additional mutation patterns: delete `match` arms if there is a default arm, and replace `if` guards from match arms with `true` and `false`.

- Changed: Show more type parameters in mutant names, like `impl From<&str> for Foo` rather than `impl From for Foo`.

- Fixed: Support crates that use a non-default Cargo registry. Previously, `cargo metadata` failed with "registry index was not found."

- Improved: Warn if `--jobs` is set higher than 8, which is likely to be too high.

- Improved: Don't warn about expected/harmless exit codes from Nextest.

## 25.0.1-pre3 2025-01-05

- Fixed: Build arm64 binaries for macOS.

## 25.0.1-pre2 2025-01-05

- Fixed: Build binaries into releases.

## 25.0.1-pre1 2025-01-05

- Internal: Change  to `taiki-e/create-gh-release-action`

## 25.0.0 2025-01-04

- Better estimation of time remaining, based on the time taken to test mutants so far, excluding the time for the baseline.

- New: `--copy-vcs` option and config option will copy `.git` and other VCS directories, to accommodate trees whose tests depend on the contents or presence of the VCS directory.

- New: Add `.jj` to the list of known VCS directories. These are excluded by default when copying the tree, but can be included using `--copy-vcs=true`.

- Fixed: `cargo --package` options now include the version number of the targeted package, like `foo@0.1.2`. This avoids cargo failing with an error that the package name is ambiguous in trees whose dependencies include multiple versions of one of the packages being tested.

## 24.11.2

- Changed: `.gitignore` (and other git ignore files) are only consulted when copying the tree if it is contained within a directory with a `.git` directory.

- Fixed: `.gitignore` files above the git root directory are no longer read. In particular this fixes the problem where `.gitignore *` in the home directory would prevent copying any source trees.

## 24.11.1

- Changed: The arguments of calls to functions or methods named `with_capacity` are not mutated by default. This can be turned off with `--skip-calls-defaults=false` on the command line or `skip_calls_defaults = false` in `.cargo/mutants.toml`.

- New: `--skip-calls=NAME,NAME` on the command line or `skip_calls = [NAMES..]` in `.cargo/mutants.toml` allows configuring other functions whose calls should never be mutated.

- Changed: The mutant name for trait impls now includes the path of the trait as it occurs in the source file: for example `impl fmt::Display for Foo`.

## 24.11.0

- New: `--test-workspace` and `--test-package` arguments and config options support projects whose tests live in a different package.

- New: Mutate `proc_macro` targets and functions.

- New: Write diffs to dedicated files under `mutants.out/diff/`. The filename is included in the mutant json output.

- New: The package tarball on `crates.io` now includes all the test data, so that the tests can be run on the unpacked tarball. This may be helpful for people packaging `cargo-mutants` for distributions, and keeps an accurate record of the whole tree separate from the git history.

## 24.9.0

- Fixed: Avoid generating empty string elements in `ENCODED_RUSTFLAGS` when `--cap-lints` is set. In some situations these could cause a compiler error complaining about the empty argument.

- New: `--profile` option allows selecting a Cargo profile. In particular, it's recommended that you can use `--profile=mutants` and configure a custom profile in your `Cargo.toml` to optimize the build for mutants, by turning off debug symbols.

- New: `--iterate` option skips mutants that were previously caught or unviable.

- New: cargo-mutants starts a GNU jobserver, shared across all children, so that running multiple `--jobs` does not spawn an excessive number of compiler processes. The jobserver is on by default and can be turned off with `--jobserver false`.

- Fixed: Don't error on diffs containing a "Binary files differ" message.

## 24.7.1

- Changed: No build timeouts by default. Previously, cargo-mutants set a default build timeout based on the baseline build, but experience showed that this would sometimes make builds flaky, because build times can be quite variable. If mutants cause builds to hang, then you can still set a timeout using `--build-timeout` or `--build-timeout-multiplier`.

- Fixed: Don't error if the `--in-diff` file is empty.

- Changed: cargo-mutants no longer passes `--cap-lints=allow` to rustc. This was previously done so that mutants would not unnecessarily be unviable due to triggering compiler warnings in trees configured to deny some lints, but it had the undesirable effect of disabling rustc's detection of long running const evaluations. If your tree treats some lints as errors then the previous behavior can be restored with `--cap-lints=true` (or the equivalent config option), or you can use `cfg_attr` and a feature flag  to accept those warnings when testing under cargo-mutants.

## 24.7.0

- Fixed: The auto-set timeout for building mutants is now 2 times the baseline build time times the number of jobs, with a minimum of 20 seconds. This was changed because builds of mutants contend with each other for access to CPUs and may be slower than the baseline build.

## 24.5.0

- Fixed: Follow `path` attributes on `mod` statements.

- New: `--build-timeout` and `--build-timeout-multiplier` options for setting timeouts for the `build` and `check` cargo phases.

- Changed: `--timeout-multiplier` now overrides `timeout_multiplier` from `.cargo/mutants.toml`.

- Changed: `--timeout` and `--timeout-multiplier` are now conflicting options.

## 24.4.0

- Changes: Baselines and mutants are now built with `cargo test --no-run` rather than `cargo build --tests` as previously. This avoids wasted build effort if the `dev` and `test` Cargo profiles are not the same, and may better distinguish build failures from test failures. With `--test-tool=nextest`, the corresponding `cargo nextest run --no-run` is used.

- Fixed: `.ignore` files can no longer affect source tree copying, so test files listed in a `.ignore` (e.g. `*.snap` for Insta snapshots) are now correctly copied into temporary build directories.

- Fixed: Don't visit files marked with `#![cfg(test)]` (or other inner attributes that generally cause code to be skipped.)

- Fixed: Paths to module files nested within `mod` blocks are now correctly resolved.

- Added: Document stability policy in the manual.

- New: Generate mutations that delete the `!` and `-` unary operators.

## 24.3.0

- Fixed: `cargo install cargo-mutants` without `--locked` was failing due to breaking API changes in some unstable dependencies.

- Changed: In globs, `*` no longer matches path separators, only parts of a filename. For example, `src/*.rs` will now only match files directly in `src/`, not in subdirectories. To include subdirectories, use `**` as in `src/**/*.rs`.

  And, patterns that do not contain a path separator match directories at any level, and all files within them. For example, `-f db` will match `src/db.rs` and `src/db/mod.rs` and all files in `src/db/` or in `other/db`.

  This may break existing configurations but is considered a bug fix because it brings the behavior in line with other tools and allows more precise expressions.

- Changed: Minimum Rust version (to build cargo-mutants, not to use it) increased to 1.74.

- Changed: Removed the count of `failure` from `mutants.out/outcomes.json`: it was already the case that every outcome received some other classification, so the count was always zero.

## 24.2.1

- New: `--features`, `--no-default-features` and `--all-features` options are passed through to Cargo.

- Changed: Minimum Rust version (to build cargo-mutants, not to use it) increased to 1.73.

- New: Warn if nextest returns an exit code indicating some failure other than test failure, such as an internal error in nextest.

- New: json output includes the exit code of subprocesses, and the signal if it was killed by a signal.

- Changed: Set `INSTA_FORCE_PASS=0` (in addition to previously `INSTA_UPDATE=no`) when running tests, so that tests that use the [Insta](https://insta.rs/) library don't write updates back into the source directory, and so don't falsely pass.

- New: `--timeout-multiplier` option allows setting the timeout for mutants to be a multiple of the baseline timeout, rather than a fixed time.

## 24.2.0

- New: Colored output can be enabled in CI or other noninteractive situations by passing `--colors=always`, or setting `CARGO_TERM_COLOR=always`, or `CLICOLOR_FORCE=1`. Colors can similarly be forced off with `--colors=never`, `CARGO_TERM_COLOR=never`, or `NO_COLOR=1`.

## 24.1.2

- New: `--in-place` option tests mutations in the original source tree, without copying the tree. This is faster and uses less disk space, but it's incompatible with `--jobs`, and you must be careful not to edit or commit the source tree while tests are running.

## 24.1.1

- New: Mutate `+, -, *, /, %, &, ^, |, <<, >>` binary ops, and their corresponding assignment ops like `+=`.

- New: `--baseline=skip` option to skip running tests in an unmutated tree, when they're already been checked externally.

- Changed: Stop generating mutations of `||` and `&&` to `!=` and `||`, because it seems to raise too many low-value false positives that may be hard to test.

- Fixed: Colors in command-line help and error messages.

## 24.1.0

- New! `cargo mutants --test-tool nextest`, or `test_tool = "nextest"` in `.cargo/mutants.toml` runs tests under [Nextest](https://nexte.st/). Some trees have tests that only work under Nextest, and this allows them to be tested. In other cases Nextest may be significantly faster, because it will exit soon after the first test failure.

- Fixed: Fixed spurious "Patch input contains repeated filenames" error when `--in-diff` is given a patch that deletes multiple files.

## 23.12.2

- New: A `--shard k/n` allows you to split the work across n independent parallel `cargo mutants` invocations running on separate machines to get a faster overall solution on large suites. You, or your CI system, are responsible for launching all the shards and checking whether any of them failed.

- Improved: Better documentation about `-j`, with stronger recommendations not to set it too high.

- New: Binary releases on GitHub through cargo-dist.

## 23.12.1

- Improved progress bars and console output, including putting the outcome of each mutant on the left, and the overall progress bar at the bottom. Improved display of estimated remaining time, and other times.

- Fixed: Correctly traverse `mod` statements within package top source files that are not named `lib.rs` or `main.rs`, by following the `path` setting of each target within the manifest.

- Improved: Don't generate function mutants that have the same AST as the code they're replacing.

## 23.12.0

An exciting step forward: cargo-mutants can now generate mutations smaller than a whole function. To start with, several binary operators are mutated.

- New: Mutate `==` to `!=` and vice versa.

- New: Mutate `&&` to `||` and vice versa, and mutate both of them to `==` and `!=`.

- New: Mutate `<`, `<=`, `>`, `>=`.

- Changed: If no mutants are generated then `cargo mutants` now exits successfully, showing a warning. (Previously it would exit with an error.) This works better with `--in-diff` in CI, where it's normal that some changes may not have any mutants.

- Changed: Include column numbers in text listings of mutants and output to disambiguate smaller-than-function mutants, for example if there are several operators that can be changed on one line. This also applies to the names used for regex matching, so may break some regexps that match the entire line (sorry). The new option `--line-col=false` turns them both off in `--list` output.

- Changed: In the mutants.json format, replaced the `function`, `line`, and `return_type` fields with a `function` submessage (including the name and return type) and a `span` indicating the entire replaced region, to better handle smaller-than-function mutants. Also, the `function` includes the line-column span of the entire function.

## 23.11.2

- Changed: If `--file` or `--exclude` are set on the command line, then they replace the corresponding config file options. Similarly, if `--re` is given then the `examine_re` config key is ignored, and if `--exclude-re` is given then `exclude_regex` is ignored. (Previously the values were combined.) This makes it easier to use the command line to test files or mutants that are normally not tested.

- Improved: By default, files matching gitignore patterns (including in parent directories, per-user configuration, and `info/exclude`) are excluded from copying to temporary build directories. This should improve performance in some large trees with many files that are not part of the build. This behavior can be turned off with `--gitignore=false`.

- Improved: Run `cargo metadata` with `--no-deps`, so that it doesn't download and compute dependency information, which can save time in some situations.

- Added: Alternative aliases for command line options, so you don't need to remember if it's "regex" or "re": `--regex`, `--examine-re`, `--examine-regex` (all for names to include) and `--exclude-regex`.

- Added: Accept `--manifest-path` as an alternative to `-d`, for consistency with other cargo commands.

## 23.11.1

- New `--in-diff FILE` option tests only mutants that are in the diff from the
  given file. This is useful to avoid testing mutants from code that has not changed,
  either locally or in CI.

## 23.11.0

- Changed: `cargo mutants` now tries to match the behavior of `cargo test` when run within a workspace. If run in a package directory, it tests only that package. If run in a workspace that is not a package (a "virtual workspace"), it tests the configured default packages, or otherwise all packages. This can all be overridden with the `--package` or `--workspace` options.

- New: generate key-value map values from types like `BTreeMap<String, Vec<u8>>`.

- Changed: Send trace messages to stderr rather stdout, in part so that it won't pollute json output.

## 23.10.0

- The baseline test (with no mutants) now tests only the packages in which
  mutants will be generated, subject to any file or regex filters. This
  should both make baseline tests faster, and allow testing workspaces in
  which some packages have non-hermetic tests.

## 23.9.1

- Mutate the known collection types `BinaryHeap`, `BTreeSet`, `HashSet`,
  `LinkedList`, and `VecDeque` to generate empty and one-element collections
  using `T::new()` and `T::from_iter(..)`.

- Mutate known container types like `Arc`, `Box`, `Cell`, `Mutex`, `Rc`,
  `RefCell` into `T::new(a)`.

- Mutate unknown types that look like containers or collections `T<A>` or
  `T<'a, A>'` and try to construct them from an `A` with `T::from_iter`,
  `T::new`, and `T::from`.

- Minimum Rust version updated to 1.70.

- Mutate `Cow<'_, T>` into `Owned` and `Borrowed` variants.

- Mutate functions returning `&[T]` and `&mut [T]` to return leaked vecs
  of values.

- Mutate `(A, B, C, ...)` into the product of all replacements for
  `a, b, c, ...`

- The combination of options `--list --diff --json` is now supported, and emits
  a `diff` key in the JSON.

- Mutate `-> impl Iterator<Item = A>` to produce empty and one-element iterators
  of the item type.

## 23.9.0

- Fixed a bug causing an assertion failure when cargo-mutants was run from a
  subdirectory of a workspace. Thanks to Adam Chalmers!

- Generate `HttpResponse::Ok().finish()` as a mutation of an Actix `HttpResponse`.

## 23.6.0

- Generate `Box::leak(Box::new(...))` as a mutation of functions returning
  `&mut`.

- Add a concept of mutant "genre", which is included in the json listing of
  mutants. The only genre today is `FnValue`, in which a function body is
  replaced by a value. This will in future allow filtering by genre.

- Recurse into return types, so that for example `Result<bool>` can generate
  `Ok(true)` and `Ok(false)`, and `Some<T>` generates `None` and every generated
  value of `T`. Similarly for `Box<T>`, `Vec<T>`, `Rc<T>`, `Arc<T>`.

- Generate specific values for integers: `[0, 1]` for unsigned integers,
  `[0, 1, -1]` for signed integers; `[1]` for NonZero unsigned integers and
  `[1, -1]` for NonZero signed integers.

- Generate specific values for floats: `[0.0, 1.0, -1.0]`.

- Generate (fixed-length) array values, like `[0; 256], [1; 256]` using every
  recursively generated value for the element type.

## 23.5.0

_"Pickled crab"_

Released 2023-05-27

- `cargo mutants` can now successfully test packages that transitively depend on
  a different version of themselves, such as `itertools`. Previously,
  cargo-mutants used the cargo `--package` option, which is ambiguous in this
  case, and now it uses `--manifest-path` instead.

- Mutate functions returning `&'_ str` (whether a lifetime is named or not) to
  return `"xyzzy"` and `""`.

- Switch to CalVer numbering.

## 1.2.3

Released 2023-05-05

- Mutate functions returning `String` to `String::new()` rather than `"".into()`: same
  result but a bit more idiomatic.

- New `--leak-dirs` option, for debugging cargo-mutants.

- Update to [syn 2.0](https://github.com/dtolnay/syn/releases/tag/2.0.0), adding support for new Rust syntax.

- Minimum supported Rust version increased to 1.65 due to changes in dependencies.

- New `--error` option, to cause functions returning `Result` to be mutated to return the
  specified error.

- New `--no-config` option, to disable reading `.cargo/mutants.toml`.

## 1.2.2

Released 2023-04-01

- Don't mutate `unsafe` fns.

- Don't mutate functions that never return (i.e. `-> !`).

- Minimum supported Rust version increased to 1.64 due to changes in dependencies.

- Some command-line options can now also be configured through environment variables:
  `CARGO_MUTANTS_JOBS`, `CARGO_MUTANTS_TRACE_LEVEL`.

- New command line option `--minimum-test-timeout` and config file variable `minimum_test_timeout`
  join existing environment variable `CARGO_MUTANTS_MINIMUM_TEST_TIMEOUT`, to allow
  boosting the minimum, especially for test environments with poor or uneven throughput.

- Changed: Renamed fields in `outcomes.json` from `cargo_result` to `process_status` and from `command` to `argv`.

- Warn if no mutants were generated or if all mutants were unviable.

## 1.2.1

Released 2023-01-05

- Converted most of the docs to a book available at <https://mutants.rs/>.

- Fixed: Correctly find submodules that don't use mmod.rs`naming, e.g. when
descending from`src/foo.rs`to`src/foo/bar.rs`. Also handle module names that
are raw identifiers using`r#`. (Thanks to @kpreid for the report.)

## 1.2.0

_Thankful mutants!_

- Fixed: Files that are excluded by filters are also excluded from `--list-files`.

- Fixed: `--exclude-re` and `--re` can match against the return type as shown in
  `--list`.

- New: A `.cargo/mutants.toml` file can be used to configure standard filters
  and cargo args for a project.

## 1.1.1

Released 2022-10-31

_Spooky mutants!_

- Fixed support for the Mold linker, or for other options passed via `RUSTFLAGS` or `CARGO_ENCODED_RUSTFLAGS`. (See the instructions in README.md).

- Source trees are walked by following `mod` statements rather than globbing the directory. This is more correct if there are files that are not referenced by `mod` statements. Once attributes on modules are stable in Rust (<https://github.com/rust-lang/rust/issues/54727>) this opens a path to skip mods using attributes.

## 1.1.0

Released 2022-10-30

_Fearless concurrency!_

- cargo-mutants can now run multiple cargo build and test tasks in parallel, to make better use of machine resources and find mutants faster, controlled by `--jobs`.

- The minimum Rust version to build cargo-mutants is now 1.63.0. It can still be used to test code under older toolchains.

## 1.0.3

Released 2022-09-29

- cargo-mutants is now finds no uncaught mutants in itself! Various tests were added and improved, particularly around handling timeouts.

- New: `--re` and `--exclude-re` options to filter by mutant name, including the path. The regexps match against the strings printed by `--list`.

## 1.0.2

Released 2022-09-24

- New: `cargo mutants --completions SHELL` to generate shell completions using `clap_complete`.

- Changed: `cargo-mutants` no longer builds in the source directory, and no longer copies the `target/` directory to the scratch directory. Since `cargo-mutants` now sets `RUSTFLAGS` to avoid false failures from warnings, it is unlikely to match the existing build products in the source directory `target/`, and in fact building there is just likely to cause rebuilds in the source. The behavior now is as if `--no-copy-target` was always passed. That option is still accepted, but it has no effect.

- Changed: `cargo-mutants` finds all possible mutations before doing the baseline test, so that you can see earlier how many there will be.

- New: Set `INSTA_UPDATE=no` so that tests that use the [Insta](https://insta.rs/) library don't write updates back into the source directory, and so don't falsely pass.

## 1.0.1

Released 2022-09-12

- Fixed: Don't try to mutate functions within test targets, e.g. within `tests/**/*.rs`.

- New: `missed.txt`, `caught.txt`, `timeout.txt` and `unviable.txt` files are written in to the output directory to make results easier to review later.

- New: `--output` creates the specified directory if it does not exist.

- Internal: Switched from Argh to Clap for command-line parsing. There may be some small changes in CLI behavior and help formatting.

## 1.0.0

Released 2022-08-21

A 1.0 release to celebrate that with the addition of workspace handling, cargo-mutants gives useful results on many Rust projects.

- New: Supports workspaces containing multiple packages. Mutants are generated for all relevant targets in all packages, and mutants are subject to the tests of their own package. `cargo mutants --list-files --json` and `cargo mutants --list --json` now includes package names for each file or mutant.

- Improved: Generate mutations in `cdylib`, `rlib`, and ever other `*lib` target. For example, this correctly exercises Wasm projects.

- Improved: Write `mutants.out/outcomes.json` after the source-tree build and baseline tests so that it can be observed earlier on.

- Improved: `mutants.out/outcomes.json` includes the commands run.

## 0.2.11

Released 2022-08-20

- New `--exclude` command line option to exclude source files from mutants generation, matching a glob.

- New: `CARGO_MUTANTS_MINIMUM_TEST_TIMEOUT` sets a minimum timeout for cargo tests, in seconds. This can be used to allow more time on slow CI builders. If unset the default is still 20s.

- Added: A new `mutants.out/debug.log` with internal debugging information.

- Improved: The time for check, build, and test is now shown separately in progress bars and output, to give a better indication of which is taking more time in the tree under test. Also, times are show in seconds with one decimal place, and they are styled more consistently.

- Improved: More consistent use of 'unviable' and other terms for outcomes in the UI.

## 0.2.10

Released 2022-08-07

cargo-mutants 0.2.10 comes with improved docs, and the new `-C` option can be used to pass options like `--release` or `--all-features` to `cargo`.

- Added: `--cargo-arg` (or `-C` for short) allows passing arguments to cargo commands (check, build, and test), for example to set `--release` or `--features`.

- Improved: Works properly if run from a subdirectory of a crate, or if `-d` points to a
  subdirectory of a crate.

- Improved: Various docs.

- Improved: Relative dependencies within the source tree are left as relative paths, and will be built within the scratch directory. Relative dependencies outside the source tree are still rewritten as absolute paths.

## 0.2.9

Released 2022-07-30

- Faster: `cargo mutants` no longer runs `cargo check` before building, in cases where the build products are wanted or tests will be run. This saves a significant amount of work in build phases; in some trees `cargo mutants` is now 30% faster. (In trees where most of the time is spent running tests the effect will be less.)

- Fixed: Open log files in append mode to fix messages from other processes
  occasionally being partly overwritten.

- Improved: `cargo mutants` should now give useful results in packages that use `#![deny(unused)]` or other mechanisms to reject warnings. Mutated functions often ignore some parameters, which would previously be rejected by this configuration without proving anything interesting about test coverage. Now, `--cap-lints=allow` is passed in `RUSTFLAGS` while building mutants, so that they're not falsely rejected and the tests can be exercised.

- Improved: The build dir name includes the root package name.

- Improved: The progress bar shows more information.

- Improved: The final message shows how many mutants were tested and how long it took.

## 0.2.8

Released 2022-07-18

- New: Summarize the overall number of mutants generated, caught, missed, etc, at the end.

- Fixed: Works properly with crates that have relative `path` dependencies in `Cargo.toml` or `.cargo/config.toml`, by rewriting them to absolute paths in the scratch directory.

## 0.2.7

Released 2022-07-11

- New: You can skip functions by adding `#[cfg_attr(test, mutants::skip)`, in which case the `mutants` crate can be only a `dev-dependency`.

- Improved: Don't generate pointless mutations of functions with an empty body (ignoring comments.)

- Improved: Remove extra whitespace from the display of function names and return types: the new formatting is closer to the spacing used in idiomatic Rust.

- Improved: Show the last line of compiler/test output while running builds, so that it's more clear where time is being spent.

- Docs: Instructions on how to check for missed mutants from CI.

## 0.2.6

Released 2022-04-17

- Improved: Find source files by looking at `cargo metadata` output, rather than
  assuming they're in `src/**/*.rs`. This makes `cargo mutants` work properly
  on trees where it previously failed to find the source.

- New `--version` option.

- New: Write a `lock.json` into the `mutants.out` directory including the start
  timestamp, cargo-mutants version, hostname and username. Take a lock on this
  file while `cargo mutants` is running, so that it doesn't crash or get
  confused if two tasks try to write to the same directory at the same time.

- New: Restored a `--list-files` option.

- Changed: Error if no mutants are generated, which probably indicates a bug
  or configuration error(?)

## 0.2.5

Released 2022-04-14

- New `--file` command line option to mutate only functions in source files
  matching a glob.

- Improved: Don't attempt to mutate functions called `new` or implementations of
  `Default`. cargo-mutants can not yet generate good mutations for these so they
  are generally false positives.

- Improved: Better display of `<impl Foo for Bar>::foo` and similar type paths.

- New: `--output` directory to write `mutants.out` somewhere other than the
  source directory.

## 0.2.4

Released 2022-03-26

- Fix: Ignore errors setting file mtimes during copies, which can cause failures on
  Windows if some files are readonly.

- Fix: Log file names now include only the source file relative path, the line
  number, and a counter, so they are shorter, and shouldn't cause problems on
  filesystems with length limits.

- Change: version-control directories like `.git` are not copied with the source
  tree: they should have no effect on the build, so copying them is just a
  waste.

- Changed/improved json logs in `mutants.out`:

  - Show durations as fractional seconds.

  - Outcomes include a "summary" field.

## 0.2.3

Released 2022-03-23

- Switch from Indicatif to [Nutmeg](https://github.com/sourcefrog/nutmeg) to
  draw progress bars and output. This fixes a bug where terminal output
  line-wraps badly, and adds a projection for the total estimated time to
  completion.

- Change: Mutants are now tested in random order by default, so that repeated
  runs are more likely to surface interesting new findings early, rather
  than repeating previous results. The previous behavior of testing mutants
  in the deterministic order they're encountered in the tree can be restored
  with `--no-shuffle`.

## 0.2.2

Released 2022-02-16

- The progress bar now shows which mutant is being tested out of how many total.

- The automatic timeout is now set to the minimum of 20 seconds, or 5x the time
  of the tests in a baseline tree, to reduce the incidence of false timeouts on
  machines with variable throughput.

- Ctrl-c (or `SIGINT`) interrupts the program during copying the tree.
  Previously it was not handled until the copy was complete.

- New `--no-copy-target` option.

## 0.2.1

Released 2022-02-10

- Arguments to `cargo test` can be passed on the command line after `--`. This
  allows, for example, skipping doctests or setting the number of test threads.
  <https://github.com/sourcefrog/cargo-mutants/issues/15>

## 0.2.0

Released 2022-02-06

- A new `--timeout SECS` option to limit the runtime of any `cargo test`
  invocation, so that mutations that cause tests to hang don't cause
  `cargo mutants` to hang.

  A default timeout is set based on the time to run tests in an unmutated tree.
  There is no timeout by default on the unmutated tree.

  On Unix, the `cargo` subprocesses run in a new process group. As a consequence
  ctrl-c is explicitly caught and propagated to the child processes.

- Show a progress bar while looking for mutation opportunities, and show the
  total number found.

- Show how many mutation opportunities were found, before testing begins.

- New `--shuffle` option tests mutants in random order.

- By default, the output now only lists mutants that were missed or that timed
  out. Mutants that were caught, and mutants that did not build, can be printed
  with `--caught` and `--unviable` respectively.

## 0.1.0

Released 2021-11-30

- Logs and other information are written into `mutants.out` in the source
  directory, rather than `target/mutants`.

- New `--all-logs` option prints all Cargo output to stdout, which is verbose
  but useful for example in CI, by making all the output directly available in
  captured stdout.

- The output distinguishes check or build failures (probably due to an unviable
  mutant) from test failures (probably due to lacking coverage.)

- A new file `mutants.out/mutants.json` lists all the generated mutants.

- Show function return types in some places, to make it easier to understand
  whether the mutants were useful or viable.

- Run `cargo check --tests` and `cargo build --tests` in the source directory to
  freshen the build and download any dependencies, before copying it to a
  scratch directory.

- New `--check` option runs `cargo check` on generated mutants to see if they
  are viable, without actually running the tests. This is useful in tuning
  cargo-mutants to generate better mutants.

- New `--no-times` output hides times (and tree sizes) from stdout, mostly to
  make the output deterministic and easier to match in tests.

- Mutate methods too!

## 0.0.4

Released 2021-11-10

- Fixed `cargo install cargo-mutants` (sometimes?) failing due to the `derive`
  feature not getting set on the `serde` dependency.

- Show progress while copying the tree.

- Respect the `$CARGO` environment variable so that the same toolchain is used
  to run tests as was used to invoke `cargo mutants`. Concretely,
  `cargo +nightly mutants` should work correctly.

## 0.0.3

Released 2021-11-06

- Skip functions or modules marked `#[test]`, `#[cfg(test)]` or
  `#[mutants::skip]`.

- Early steps towards type-guided mutations:

  - Generate mutations of `true` and `false` for functions that return `bool`
  - Empty and arbitrary strings for functions returning `String`.
  - Return `Ok(Default::default())` for functions that return `Result<_, _>`.

- Rename `--list-mutants` to just `--list`.

- New `--list --json`.

- Colored output makes test names and mutations easier to read (for me at
  least.)

- Return distinct exit codes for different situations including that uncaught
  mutations were found.

## 0.0.2

- Functions that should not be mutated can be marked with `#[mutants::skip]`
  from the [`mutants`](https://crates.io/crates/mutants) helper crate.

## 0.0.1

First release.
