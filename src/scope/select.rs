//! Select the mutants a diff can affect, against the coverage map of an earlier run.

use std::collections::{BTreeMap, BTreeSet};
use std::ops::RangeInclusive;

use camino::{Utf8Path, Utf8PathBuf};
use itertools::Itertools;

use super::diff::Changes;
use super::rules::{Mark, Resolution};
use super::tree::Tree;
use super::{Cause, FullInput, Packages, Reason, display_dir};
use crate::coverage_map::{CoverageMap, Isolated, MapFunction, MapPlan, MapTest, line_hashes};
use crate::span::Span;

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

/// The target a map's doctests have, which names no crate of the tree.
const DOCTESTS: &str = "rustdoc";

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
#[cfg(test)]
pub(crate) fn select(
    candidates: &[Candidate],
    resolution: &Resolution,
    changes: &Changes,
    map: &CoverageMap,
    base: &Tree,
    packages: &Packages,
) -> Selection {
    select_located(candidates, resolution, changes, map, base, packages).selection
}

/// A selection, with what the front half of the run reads from it.
#[derive(Debug)]
pub(crate) struct Located {
    pub selection: Selection,
    /// Each candidate's mutant in the map, by its index in `map.mutants`, or `None` for a
    /// candidate on a changed line, or one the map does not hold.
    pub at_map: Vec<Option<usize>>,
    /// The map's tests a body mark reached, by their selection's index and their index
    /// there.
    pub marked_tests: BTreeSet<(usize, u32)>,
}

/// As [`select`], with each candidate's mutant in the map and the tests the body marks
/// reached.
pub(crate) fn select_located(
    candidates: &[Candidate],
    resolution: &Resolution,
    changes: &Changes,
    map: &CoverageMap,
    base: &Tree,
    packages: &Packages,
) -> Located {
    let selector = Selector {
        map,
        base,
        packages,
    };
    let at_map = candidates
        .iter()
        .map(|candidate| {
            if in_diff(candidate, changes) {
                None
            } else {
                selector.position(candidate, changes).ok()
            }
        })
        .collect();
    let mut marked_tests = BTreeSet::new();
    let selection = match resolution {
        Resolution::Unresolved(input) => Selection::Full(input.clone()),
        Resolution::Marked(marks) => {
            let selected = selector.check_base().and_then(|()| {
                let reached = selector.reach(marks)?;
                marked_tests = reached.tests.keys().copied().collect();
                candidates
                    .iter()
                    .map(|candidate| selector.reason(candidate, changes, &reached))
                    .collect::<Result<Vec<_>, _>>()
            });
            match selected {
                Ok(reasons) => Selection::Scoped(reasons),
                Err(input) => Selection::Full(input),
            }
        }
    };
    Located {
        selection,
        at_map,
        marked_tests,
    }
}

/// Whether `candidate` is on a line the diff changed at the head.
fn in_diff(candidate: &Candidate, changes: &Changes) -> bool {
    let lines = candidate.span.start.line..=candidate.span.end.line;
    changes
        .files
        .iter()
        .find(|change| change.path == candidate.file)
        .is_some_and(|change| lines.clone().any(|line| change.head_lines.contains(&line)))
}

/// What the marks reached in the map.
#[derive(Debug, Default)]
struct Reached {
    /// The tests a body mark reached, by their selection and their index there, each
    /// with the first marked function that reached it.
    tests: BTreeMap<(usize, u32), String>,
    /// The selections a body mark found a function of, for their `all` plans, each with
    /// the first such function.
    selections: BTreeMap<usize, String>,
    /// The base lines of each body mark the map holds a record of, with its function, by
    /// file. They select the `none` plans they hold.
    bodies: BTreeMap<Utf8PathBuf, Vec<(RangeInclusive<usize>, String)>>,
    /// The marked packages, by directory, each with its first cause.
    packages: BTreeMap<Utf8PathBuf, Cause>,
    /// The marked test targets, by package directory and source.
    targets: BTreeMap<(Utf8PathBuf, Utf8PathBuf), MarkedTarget>,
}

/// A marked test target.
#[derive(Debug)]
struct MarkedTarget {
    cause: Cause,
    /// Its crate root, when it is a library's or a binary's own unit-test target, whose
    /// `none`-plan mutants it selects.
    unit_tests: Option<Utf8PathBuf>,
}

/// The map and the base, for one selection.
struct Selector<'a> {
    map: &'a CoverageMap,
    base: &'a Tree,
    packages: &'a Packages,
}

impl<'a> Selector<'a> {
    /// Refuse a diff that does not start at the map's tree: a base file the map does not
    /// name, or a base line whose hash differs from the map's.
    fn check_base(&self) -> Result<(), FullInput> {
        for (file, text) in self.base.files() {
            let differs = |line| FullInput::BaseDiffers {
                file: file.to_string(),
                line,
            };
            let Some(mapped) = self.map.files.get(file.as_str()) else {
                return Err(differs(0));
            };
            // Past the shorter list, one side has a line and the other has none.
            let first = (1..)
                .zip(line_hashes(text).iter().zip_longest(&mapped.lines))
                .find(|(_, pair)| pair.clone().both().is_none_or(|(base, map)| base != map))
                .map(|(line, _)| line);
            if let Some(line) = first {
                return Err(differs(line));
            }
        }
        Ok(())
    }

    /// The tests, selections, bodies, packages and test targets the marks reach.
    fn reach(&self, marks: &[Mark]) -> Result<Reached, FullInput> {
        let mut reached = Reached::default();
        let incomplete = self
            .map
            .selections
            .iter()
            .enumerate()
            .filter(|(_, selection)| !selection.complete)
            .collect::<Vec<_>>();
        for mark in marks {
            match mark {
                Mark::Body {
                    file,
                    path,
                    lines,
                    line,
                    ..
                } => {
                    let item = format!("{file}: {path}");
                    let functions = self.map_functions(file, path, lines);
                    if functions.is_empty() {
                        for root in self.base.roots_of(file) {
                            reached
                                .packages
                                .entry(root.package_dir.clone())
                                .or_insert_with(|| Cause::UnknownFunction {
                                    file: file.to_string(),
                                    line: *line,
                                    item: item.clone(),
                                });
                        }
                        continue;
                    }
                    reached
                        .bodies
                        .entry(file.clone())
                        .or_default()
                        .push((lines.clone(), item.clone()));
                    let mut executed = BTreeSet::new();
                    for (index, function) in functions {
                        reached
                            .selections
                            .entry(index)
                            .or_insert_with(|| item.clone());
                        executed.extend(function.tests.iter().map(|&test| (index, test)));
                    }
                    if executed.is_empty() && !incomplete.is_empty() {
                        return Err(FullInput::UnobservedChange { item });
                    }
                    // A test coverage could not see may have executed what any mark found.
                    for (index, selection) in &incomplete {
                        for (test, record) in (0_u32..).zip(&selection.tests) {
                            if record.result == Isolated::NoProfile || record.target == DOCTESTS {
                                executed.insert((*index, test));
                            }
                        }
                    }
                    for key in executed {
                        reached.tests.entry(key).or_insert_with(|| item.clone());
                    }
                }
                Mark::Package { package_dir, cause } => {
                    reached
                        .packages
                        .entry(package_dir.clone())
                        .or_insert_with(|| cause.clone());
                }
                Mark::Target {
                    package_dir,
                    source,
                    cause,
                } => {
                    let root = package_dir.join(source);
                    let unit_tests = self
                        .base
                        .crates()
                        .iter()
                        .any(|krate| krate.root == root && !krate.test_only)
                        .then_some(root);
                    reached
                        .targets
                        .entry((package_dir.clone(), source.clone()))
                        .or_insert(MarkedTarget {
                            cause: cause.clone(),
                            unit_tests,
                        });
                }
            }
        }
        Ok(reached)
    }

    /// The map's records of the function at `path` of `file`, with their selections'
    /// indexes: by path, else by extents that overlap its base `lines`, which are its
    /// lines at the map.
    fn map_functions(
        &self,
        file: &Utf8Path,
        path: &str,
        lines: &RangeInclusive<usize>,
    ) -> Vec<(usize, &'a MapFunction)> {
        let functions = || {
            self.map
                .selections
                .iter()
                .enumerate()
                .flat_map(|(index, selection)| selection.functions.iter().map(move |f| (index, f)))
        };
        let wanted = format!("{file}: {path}");
        let by_path = functions()
            .filter(|(_, function)| function.path.as_deref() == Some(wanted.as_str()))
            .collect::<Vec<_>>();
        if !by_path.is_empty() {
            return by_path;
        }
        functions()
            .filter(|(_, function)| {
                function.extents.iter().any(|extent| {
                    extent.file == file.as_str()
                        && extent.span.start.line <= *lines.end()
                        && extent.span.end.line >= *lines.start()
                })
            })
            .collect()
    }

    /// The index in `map.mutants` of the map's mutant at `candidate`'s position, mapped
    /// to the base, with its description.
    fn position(&self, candidate: &Candidate, changes: &Changes) -> Result<usize, FullInput> {
        let file = candidate.file.as_path();
        let not_in_map = || FullInput::MutantNotInMap {
            mutant: format!(
                "{file}:{}:{}: {}",
                candidate.span.start.line, candidate.span.start.column, candidate.description
            ),
        };
        let start = changes
            .base_line(file, candidate.span.start.line)
            .ok_or_else(not_in_map)?;
        let end = changes
            .base_line(file, candidate.span.end.line)
            .ok_or_else(not_in_map)?;
        let span = Span::quad(
            start,
            candidate.span.start.column,
            end,
            candidate.span.end.column,
        );
        self.map
            .mutants
            .iter()
            .position(|m| {
                m.file == file.as_str() && m.span == span && m.description == candidate.description
            })
            .ok_or_else(not_in_map)
    }

    /// The `package` reason of the first marked package, by directory, that is a package
    /// `holds` accepts or has a dependent it accepts.
    fn package_reason(
        &self,
        reached: &Reached,
        holds: impl Fn(&Utf8Path) -> bool,
    ) -> Option<Reason> {
        reached
            .packages
            .iter()
            .find(|(marked, _)| {
                holds(marked)
                    || self
                        .packages
                        .dependents
                        .get(*marked)
                        .into_iter()
                        .flatten()
                        .any(|dependent| holds(dependent))
            })
            .map(|(marked, cause)| Reason::Package {
                package: display_dir(marked),
                cause: cause.clone(),
            })
    }

    /// The tests a mutant's plan can be killed by: its plan's tests, or every test of its
    /// selection for an `all` plan, or of every selection when it has none.
    fn plan_tests(&self, plan: &MapPlan, selection: Option<usize>) -> Vec<&'a MapTest> {
        match (plan, selection) {
            (MapPlan::Tests(tests), Some(selection)) => tests
                .iter()
                .filter_map(|&test| self.map.selections[selection].tests.get(test as usize))
                .collect(),
            (MapPlan::All, Some(selection)) => {
                self.map.selections[selection].tests.iter().collect()
            }
            (MapPlan::All, None) => self
                .map
                .selections
                .iter()
                .flat_map(|selection| &selection.tests)
                .collect(),
            (MapPlan::Tests(_), None) | (MapPlan::None, _) => Vec::new(),
        }
    }

    /// Why `candidate` runs, or `None`.
    fn reason(
        &self,
        candidate: &Candidate,
        changes: &Changes,
        reached: &Reached,
    ) -> Result<Option<Reason>, FullInput> {
        if in_diff(candidate, changes) {
            return Ok(Some(Reason::InDiff));
        }
        let file = candidate.file.as_path();
        let roots = self.base.roots_of(file);
        if let Some(reason) = self.package_reason(reached, |dir| {
            roots.iter().any(|root| root.package_dir == dir)
        }) {
            return Ok(Some(reason));
        }
        let mutant = &self.map.mutants[self.position(candidate, changes)?];
        let tests = self.plan_tests(&mutant.plan, mutant.selection);
        let of_package = |dir: &Utf8Path| {
            tests.iter().any(|test| {
                test.package_dir
                    .as_deref()
                    .is_none_or(|package| Utf8Path::new(package) == dir)
            })
        };
        if let Some(reason) = self.package_reason(reached, of_package) {
            return Ok(Some(reason));
        }
        let target = reached
            .targets
            .iter()
            .find(|((package_dir, source), target)| {
                tests
                    .iter()
                    .any(|test| of_target(test, package_dir, source))
                    || (mutant.plan == MapPlan::None
                        && target
                            .unit_tests
                            .as_ref()
                            .is_some_and(|unit| roots.iter().any(|root| root.root == *unit)))
            });
        if let Some(((package_dir, source), target)) = target {
            return Ok(Some(Reason::Target {
                package: display_dir(package_dir),
                source: source.to_string(),
                cause: target.cause.clone(),
            }));
        }
        Ok(match (&mutant.plan, mutant.selection) {
            (MapPlan::Tests(tests), Some(selection)) => tests
                .iter()
                .enumerate()
                .filter_map(|(position, &test)| {
                    let item = reached.tests.get(&(selection, test))?;
                    Some((item, position, test))
                })
                .min()
                .map(|(item, _, test)| Reason::Test {
                    test: test_name(&self.map.selections[selection].tests[test as usize]),
                    item: item.clone(),
                }),
            (MapPlan::Tests(_), None) => None,
            (MapPlan::All, selection) => {
                let item = match selection {
                    Some(selection) => reached.selections.get(&selection),
                    None => reached.selections.values().min(),
                };
                item.map(|item| Reason::Unplanned { item: item.clone() })
            }
            // The map's mutant is at its base position, which is its position at the map.
            (MapPlan::None, _) => reached
                .bodies
                .get(Utf8Path::new(&mutant.file))
                .into_iter()
                .flatten()
                .filter(|(lines, _)| lines.contains(&mutant.span.start.line))
                .map(|(_, item)| item)
                .min()
                .map(|item| Reason::Unreached { item: item.clone() }),
        })
    }
}

/// Whether `test` is a test of the target whose crate root is `source` in the package at
/// `package_dir`. A test whose package or source the map does not name may be.
fn of_target(test: &MapTest, package_dir: &Utf8Path, source: &Utf8Path) -> bool {
    test.package_dir
        .as_deref()
        .is_none_or(|package| Utf8Path::new(package) == package_dir)
        && test
            .source
            .as_deref()
            .is_none_or(|test_source| Utf8Path::new(test_source) == source)
}

/// A map test's name as `<target>::<name>`, or its target for a binary run as a whole.
fn test_name(test: &MapTest) -> String {
    match &test.name {
        Some(name) => format!("{}::{name}", test.target),
        None => test.target.clone(),
    }
}

#[cfg(test)]
impl Selection {
    /// Each candidate's reason as `in_diff`, `test <test> <item>` and so on, or one
    /// `full <kind>` for a full selection.
    pub(crate) fn rendered(&self) -> Vec<Option<String>> {
        match self {
            Selection::Full(input) => vec![Some(format!("full {}", input.kind()))],
            Selection::Scoped(reasons) => reasons
                .iter()
                .map(|reason| reason.as_ref().map(Reason::rendered))
                .collect(),
        }
    }

    /// The kind of the full input, if every candidate runs.
    pub(crate) fn full(&self) -> Option<&'static str> {
        match self {
            Selection::Full(input) => Some(input.kind()),
            Selection::Scoped(_) => None,
        }
    }
}

#[cfg(test)]
mod test {
    use std::collections::{BTreeMap, BTreeSet};

    use indoc::indoc;
    use itertools::Itertools;

    use super::*;
    use crate::coverage_map::{
        MapExtent, MapFunction, MapMutant, MapPlan, MapSelection, MapTest, MappedFile, line_hashes,
    };
    use crate::scope::rules;
    use crate::scope::test_util::{as_refs, diff_of, edited, tree};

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
    #[expect(
        clippy::similar_names,
        reason = "the plan's verbatim helper names a file's `text` and a map `test`"
    )]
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

    const A: (usize, usize, &str) = (2, 7, "replace + with - in a");
    const B: (usize, usize, &str) = (5, 7, "replace * with + in b");
    const C: (usize, usize, &str) = (8, 7, "replace - with + in c");

    fn at_map_mutants() -> CoverageMap {
        map_of(
            AT_MAP,
            AT_MAP_FUNCTIONS,
            &[
                (A.0, A.1, A.2, &[0]),
                (B.0, B.1, B.2, &[0, 1]),
                (C.0, C.1, C.2, &[1]),
            ],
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
            &[
                (A.0, A.1, A.2, &[0]),
                (B.0, B.1, B.2, &[0, 1]),
                (C.0, C.1, C.2, &[]),
            ],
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
        // A doctest of an incomplete selection may have executed it too.
        map.selections[0].tests[1].result = Isolated::Passed;
        map.selections[0].tests[1].target = "rustdoc".to_owned();
        let selection = selected(
            &map,
            &[("src/lib.rs", AT_MAP)],
            &[("src/lib.rs", &head)],
            &Packages::default(),
            &[C],
        );
        assert_eq!(
            selection.rendered(),
            [Some("test rustdoc::tests::t1 src/lib.rs: a".to_owned())]
        );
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
        let resolution = rules::resolve(&base_tree, &head_tree, &changes, packages);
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
}
