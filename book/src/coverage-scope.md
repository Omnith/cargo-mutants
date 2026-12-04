# Scoping a diff with a coverage map

`--in-diff` tests the mutants on the lines a diff changed. A change can also weaken the tests of
code it did not touch. `--base-coverage` adds those mutants. It reads a *coverage map* that an
earlier full run wrote, and selects every mutant whose tests executed code the diff changed.

The map comes from [coverage-based test selection](schemata.md#coverage-based-test-selection),
which needs `llvm-tools`. Install the tools with `rustup component add llvm-tools`. A scoped run
also collects coverage when the tools are present, for the tests the map can't answer for.

## The map

A run that collects coverage writes `mutants.out/coverage.json` at its end. The map holds:

- each test, with the functions it executed;
- each mutant's plan: the tests that execute its code, `all` when coverage could not say, or
  `none` when no test executed it or it was proven unviable;
- a hash of each line of each file the tree's crates reach;
- the arguments that shape the mutants and the tests, the hash of the config file, the packages
  the run tested, and the machine's OS and architecture;
- the baseline's timings, the verdict on running tests at once, and the outcome counts.

Only a full run writes a map. A run with `--in-diff`, `--base-coverage`, `--shard` or `--iterate`
writes none, because each of those cuts the mutants. A run cut short writes none. A file or
function filter, such as `--file` or `--re`, is kept in the map's arguments, so the map applies
only to a run with the same filter.

To write a map, run with coverage on:

```sh
cargo mutants --test-selection=coverage
```

Keep `mutants.out/coverage.json` beside the commit it was written on. The map does not record the
commit.

## Scoping a run

Pass the diff and the map:

```sh
git diff main.. > branch.diff
cargo mutants --in-diff branch.diff --base-coverage coverage.json
```

`--base-coverage` requires `--in-diff`, and refuses `--test-selection=all`. With `--list`, it
prints the selection. With `--list --json`, each mutant gains `selection_reason`.

The map's tree can be older than the diff's base. Each line's hash maps the map's lines onto the
base, so a map from an earlier commit still scopes a run.

A scoped run also starts faster. It takes the verdict on running tests at once from the map, unless the diff changes or adds a test. Its
baseline runs only the tests of the selected mutants. It collects coverage only for the tests the
diff changed or added, and for the tests whose code the diff changed. A test outside the baseline
that kills a mutant counts only after its command passes with no mutant active.

## Why a mutant was selected

`schemata.json` records `selection_reason` on each mutant, and `scope` for the run: the map, the
mode (`scoped` or `full`), the count of mutants for each reason, and what the front half skipped.
A run without schemata writes no `schemata.json`. Use `--list --json` to see its reasons.

| `kind` | Meaning |
|---|---|
| `in_diff` | the mutant is on a line the diff changed |
| `changed_since_map` | the mutant is on a line that differs between the map's tree and the base |
| `test` | a test in the mutant's plan executed `item`, which the diff reached. `because` says how: `changed`, `names`, `module`, `calls`, `macro`, `derived` or `literal` |
| `displaced` | a new item takes over `target`, which `test` executed |
| `unplanned` | the mutant's plan is `all`, and the diff reached `item` in the same test selection |
| `newly_viable` | the mutant's plan is `none`, and `item` is a new impl or an added derive that can make it build or reach it |
| `unreached` | the mutant's plan is `none`, and the diff reached `item`, which holds it |
| `full` | every mutant runs, because of `input` |

A change to a derived type, such as a field of a `#[derive(Serialize)]` struct, reaches no code
that coverage can see, because derived impls are not instrumented. So the run reaches it by name:
it selects through every function that names the type, or a type that holds it.

## When every mutant runs

An input the rules cannot resolve runs every mutant, and `scope.full_input` names it with its file,
line or item. The inputs are:

| Input | Cause |
|---|---|
| `version_differs` | another cargo-mutants version, another map version, or a build of another commit wrote the map |
| `arguments_differ` | the arguments or packages differ from the map's |
| `config_differs` | the config file differs from the map's |
| `machine_differs` | the map was written on another OS or architecture |
| `base_text` | the diff does not match the tree, or a `.rs` patch has no hunks |
| `parse` | a file the crates reach does not parse |
| `renamed_file` | a `.rs` file was renamed |
| `unheld_line` | a changed line that is not blank or a comment is in no item |
| `cfg_changed` | a `cfg` or `cfg_attr` line changed |
| `lagged_span` | the lines of a reached function or test changed since the map |
| `test_not_in_tree` | a reached test is not in the base, such as one a macro generates |
| `unobserved_change` | no test executed a reached item, and coverage of its tests is incomplete |
| `mutant_not_in_map` | a mutant matches no mutant of the map |
| `unattributed_derive` | a changed `derive(` line is in no type the run parsed |
| `unknown_generator` | a changed type carries an attribute macro that can generate other types |
| `macro_derived_type` | a `macro_rules!` emits a derived type under a name the run can't read |
| `new_drop_impl` | a new `impl Drop` for an existing type |
| `item_macro` | a changed or new item-position macro that the tree does not define |
| `glob_reexport` | a changed exported glob `use`, such as `pub use a::*;` |
| `unnamed_package_file` | a changed non-Rust file in a package that no string literal names |
| `unmapped_package` | a changed file in a package whose code no test of the map executed, or in a path dependency or `[patch]` path outside the workspace |
| `compile_time_package` | a changed file in a proc-macro, or in a package a build script or proc-macro uses |
| `build_script` | a changed file in a build script, or one a build script names |
| `build_input` | a changed `Cargo.lock`, `Cargo.toml`, toolchain file, Cargo config file or `.config/nextest.toml` |

A renamed function runs every mutant too. Its mutants' names change, so they match nothing in the
map (`mutant_not_in_map`).

## Method calls and `rust-src`

When a method changes, the run selects the tests of the functions that call it. A call is resolved
by its method's name. A name that a dependency or the standard library also defines is ambiguous,
and an ambiguous call reaches nothing. The run reads the standard library's names from the
`rust-src` component. Install it with `rustup component add rust-src`.

Without `rust-src`, every method call is ambiguous. A changed method still selects the mutants of
the tests that executed it. It does not select the mutants of the tests of its callers.
`scope.method_callers` says whether method calls were resolved, and why not.

## What it does not detect

- a new by-value method beside an `&self` one, an impl for `&T` or a smart pointer, and dispatch
  from outside the workspace;
- inference into a derived type through `into`, `collect`, `default`, `parse` or a chain of fields,
  where the function names no derived type;
- a derive that generates a type, such as `strum`'s `EnumIter`. The run treats a derive as one
  that generates impls only.

Run without `--base-coverage` on your main branch from time to time. A full run finds what a
scoped run missed, and writes a fresh map.

## How wide a selection is

A change to a derived type selects through every function that names it. On one large
workspace, a wide selection came from test fixtures that bundle many types, and not from types
that many functions name. A fixture that holds every in-memory adapter of a program names each
adapter's types. So a change to any one of them selects every test that builds the fixture.
Fixtures that hold only what a test needs keep a selection narrow.
