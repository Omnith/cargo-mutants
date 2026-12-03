//! Select the mutants a diff can affect, against the coverage map of an earlier run.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::iter::once;
use std::ops::RangeInclusive;

use camino::{Utf8Path, Utf8PathBuf};

use super::diff::Changes;
use super::lines::LineMap;
use super::resolve::{Mark, Resolution, Target, Why};
use super::tree::{FnItem, Tree};
use super::{Because, FullInput, Packages, Reason};
use crate::schemata::coverage::Isolated;
use crate::schemata::coverage::map::{CoverageMap, MapPlan, MapTest};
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
    /// candidate on a line the diff or a change since the map touched, or one the map
    /// does not hold.
    pub at_map: Vec<Option<usize>>,
    /// The map's tests a mark reached, by their selection's index and their index there.
    pub marked_tests: BTreeSet<(usize, u32)>,
}

/// As [`select`], with each candidate's mutant in the map and the tests the marks
/// reached.
pub(crate) fn select_located(
    candidates: &[Candidate],
    resolution: &Resolution,
    changes: &Changes,
    map: &CoverageMap,
    base: &Tree,
    packages: &Packages,
) -> Located {
    let selector = Selector::new(map, base, packages);
    let at_map = candidates
        .iter()
        .map(|candidate| match selector.locate(candidate, changes) {
            Ok(Position::At(index)) => Some(index),
            _ => None,
        })
        .collect();
    let mut marked_tests = BTreeSet::new();
    let selection = match resolution {
        Resolution::Unresolved(input) => Selection::Full(input.clone()),
        Resolution::Marked(marks) => {
            let selected = selector.hunks(changes).and_then(|()| {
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

/// Where a candidate is, as the map sees it.
enum Position {
    /// On a line the diff changed.
    InDiff,
    /// On a line with no counterpart in the map's tree.
    ChangedSinceMap,
    /// The map's mutant with this index.
    At(usize),
}

/// How a mark reached a test. The first variant wins.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
enum Via {
    Rule(Because),
    Displaced(u8),
}

/// How one test or selection was reached: by `Via`, from the marked item named.
type Reach = (Via, String);

/// What the marks reached in the map.
#[derive(Debug, Default)]
struct Reached {
    /// The best reach of each test, by its selection and its index there.
    tests: BTreeMap<(usize, u32), Reach>,
    /// The best reach of each selection a mark found a function of, for its `all` plans.
    selections: BTreeMap<usize, Reach>,
    /// The packages whose `none` plans a new impl or an added derive selects, each with
    /// the first such item by name.
    viable: BTreeMap<Utf8PathBuf, String>,
    /// The base lines of each marked function and line range, by file, with its name.
    /// They select the `none` plans they hold: a change there can make a mutant no test
    /// reached reachable, or one that did not compile viable.
    marked: Vec<(Utf8PathBuf, RangeInclusive<usize>, String)>,
}

/// Keep `reach` for `key` if it is better than the one there.
fn keep<K: Ord>(best: &mut BTreeMap<K, Reach>, key: K, reach: &Reach) {
    match best.get(&key) {
        Some(kept) if kept <= reach => {}
        _ => {
            best.insert(key, reach.clone());
        }
    }
}

/// The map and the base, indexed for one selection.
struct Selector<'a> {
    map: &'a CoverageMap,
    base: &'a Tree,
    packages: &'a Packages,
    /// How each base file the map names pairs its lines with the map's.
    lines: BTreeMap<&'a Utf8Path, LineMap>,
    /// Each base function, by its file and its path in the file.
    functions: HashMap<(&'a Utf8Path, &'a str), &'a FnItem>,
    /// Each base function that a crate root reaches, by its crate root and its path in
    /// its crate.
    in_crates: HashMap<(&'a Utf8Path, &'a str), &'a FnItem>,
    /// Every package directory the base and `packages` know.
    package_dirs: BTreeSet<Utf8PathBuf>,
    /// The packages that hold a file, a function or a mutant of the map. A changed file
    /// in any other package marks nothing.
    mapped: BTreeSet<Utf8PathBuf>,
    /// The packages that hold a function of the map.
    instrumented: BTreeSet<Utf8PathBuf>,
}

impl<'a> Selector<'a> {
    fn new(map: &'a CoverageMap, base: &'a Tree, packages: &'a Packages) -> Selector<'a> {
        let lines = base
            .files()
            .filter_map(|(file, text)| {
                let mapped = map.files.get(file.as_str())?;
                Some((file, LineMap::new(&mapped.lines, text)))
            })
            .collect();
        let functions = base
            .functions()
            .map(|function| ((function.file.as_path(), function.path.as_str()), function))
            .collect();
        let in_crates = base
            .functions()
            .filter_map(|function| {
                let krate = base.crate_of(&function.file)?;
                Some((
                    (krate.root.as_path(), function.crate_path.as_deref()?),
                    function,
                ))
            })
            .collect();
        let package_dirs = base
            .crates()
            .iter()
            .map(|krate| krate.package_dir.clone())
            .chain(packages.compile_time.iter().cloned())
            .chain(packages.depended_on.iter().cloned())
            .chain(packages.dependents.keys().cloned())
            .chain(packages.dependents.values().flatten().cloned())
            .collect();
        let mut selector = Selector {
            map,
            base,
            packages,
            lines,
            functions,
            in_crates,
            package_dirs,
            mapped: BTreeSet::new(),
            instrumented: BTreeSet::new(),
        };
        let extents = map
            .selections
            .iter()
            .flat_map(|selection| &selection.functions)
            .flat_map(|function| &function.extents)
            .map(|extent| extent.file.as_str());
        selector.instrumented = extents
            .clone()
            .filter_map(|file| selector.package_dir(Utf8Path::new(file)))
            .map(Utf8Path::to_owned)
            .collect();
        selector.mapped = map
            .files
            .keys()
            .map(String::as_str)
            .chain(extents)
            .chain(map.mutants.iter().map(|mutant| mutant.file.as_str()))
            .filter_map(|file| selector.package_dir(Utf8Path::new(file)))
            .map(Utf8Path::to_owned)
            .collect();
        selector
    }

    /// The directory of the innermost package that holds `file`.
    fn package_dir(&self, file: &Utf8Path) -> Option<&Utf8Path> {
        self.package_dirs
            .iter()
            .filter(|dir| file.starts_with(dir))
            .max_by_key(|dir| dir.components().count())
            .map(Utf8PathBuf::as_path)
    }

    /// Refuse a changed file that reaches every test through the build: one in a build
    /// script, one in a package whose code runs at compile time, one in a package the
    /// invocation depends on whose code no test of the map executed, and one in a package
    /// outside the workspace that the build reads from a path.
    fn hunks(&self, changes: &Changes) -> Result<(), FullInput> {
        for change in &changes.files {
            for path in once(&change.path).chain(&change.base_path) {
                let file = path.to_string();
                if self
                    .base
                    .crate_of(path)
                    .is_some_and(|krate| krate.build_script)
                {
                    return Err(FullInput::BuildScript { file });
                }
                if let Some(outside) = self
                    .packages
                    .outside
                    .iter()
                    .find(|dir| path.starts_with(dir))
                {
                    return Err(FullInput::UnmappedPackage {
                        file,
                        package: outside.to_string(),
                    });
                }
                let Some(package) = self.package_dir(path) else {
                    continue;
                };
                if self.packages.compile_time.contains(package) {
                    return Err(FullInput::CompileTimePackage {
                        file,
                        package: package.to_string(),
                    });
                }
                if self.packages.depended_on.contains(package)
                    && !self.instrumented.contains(package)
                {
                    return Err(FullInput::UnmappedPackage {
                        file,
                        package: package.to_string(),
                    });
                }
            }
        }
        Ok(())
    }

    /// The tests and selections the marks reach, and the packages whose `none` plans they
    /// make viable.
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
            let via = match &mark.why {
                Why::Changed => Via::Rule(Because::Changed),
                Why::Names(_) => Via::Rule(Because::Names),
                Why::Module(_) => Via::Rule(Because::Module),
                Why::Literal(_) => Via::Rule(Because::Literal),
                Why::Macro(_) => Via::Rule(Because::Macro),
                Why::Derived(_) => Via::Rule(Because::Derived),
                Why::Calls(_) => Via::Rule(Because::Calls),
                Why::Displaced(shape) => Via::Displaced(*shape),
                Why::NewlyViable(item) => {
                    if let Target::NoneMutants { package_dir } = &mark.target {
                        let dependents = self.packages.dependents.get(package_dir);
                        for package in once(package_dir).chain(dependents.into_iter().flatten()) {
                            let kept = reached.viable.entry(package.clone()).or_default();
                            if kept.is_empty() || item < kept {
                                item.clone_into(kept);
                            }
                        }
                    }
                    continue;
                }
            };
            let (file, lines, item) = match &mark.target {
                Target::Function { file, path } => {
                    let Some(function) = self.functions.get(&(file.as_path(), path.as_str()))
                    else {
                        continue;
                    };
                    (file, function.lines.clone(), format!("{file}: {path}"))
                }
                Target::Lines { file, first, last } => {
                    (file, *first..=*last, format!("{file}:{first}-{last}"))
                }
                Target::NoneMutants { .. } => continue,
            };
            reached
                .marked
                .push((file.clone(), lines.clone(), item.clone()));
            // A package the map does not name is new since the map, so no test reached it.
            if !self
                .package_dir(file)
                .is_some_and(|package| self.mapped.contains(package))
            {
                continue;
            }
            if let Some(line) = self.changed_since_map(file, &lines) {
                return Err(FullInput::LaggedSpan {
                    file: file.to_string(),
                    line,
                    item,
                });
            }
            let mut executed = BTreeSet::new();
            for (index, function) in self.map_functions(&mark.target, file, &lines) {
                keep(&mut reached.selections, index, &(via.clone(), item.clone()));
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
            let reach = (via, item);
            for key in executed {
                keep(&mut reached.tests, key, &reach);
            }
        }
        for &(selection, test) in reached.tests.keys() {
            self.check_test(&self.map.selections[selection].tests[test as usize])?;
        }
        Ok(reached)
    }

    /// Find a reached test's function at the base, and refuse one changed since the map.
    fn check_test(&self, test: &MapTest) -> Result<(), FullInput> {
        if test.target == DOCTESTS {
            return Ok(());
        }
        let not_in_tree = || FullInput::TestNotInTree {
            test: test_name(test),
        };
        let package_dir = Utf8Path::new(test.package_dir.as_deref().unwrap_or_default());
        let root = test
            .source
            .as_deref()
            .map(|source| package_dir.join(source));
        let krate = self
            .base
            .crates()
            .iter()
            .find(|krate| {
                krate.name == test.target
                    && root.as_ref().is_none_or(|root| krate.root == *root)
                    && (test.package_dir.is_none() || krate.package_dir == package_dir)
            })
            .ok_or_else(not_in_tree)?;
        // A binary that lists no tests runs as a whole, and has no function to find.
        let Some(name) = &test.name else {
            return Ok(());
        };
        let function = self
            .in_crates
            .get(&(krate.root.as_path(), name.as_str()))
            .ok_or_else(not_in_tree)?;
        match self.changed_since_map(&function.file, &function.lines) {
            Some(line) => Err(FullInput::LaggedSpan {
                file: function.file.to_string(),
                line,
                item: format!("{}: {}", function.file, function.path),
            }),
            None => Ok(()),
        }
    }

    /// The first of `lines` of `file` at the base that changed since the map: every line
    /// of a file the map does not name.
    fn changed_since_map(&self, file: &Utf8Path, lines: &RangeInclusive<usize>) -> Option<usize> {
        match self.lines.get(file) {
            None => Some(*lines.start()),
            Some(map) => lines
                .clone()
                .find(|line| map.changed_base_lines().contains(line)),
        }
    }

    /// The map's functions a mark finds, with their selections' indexes: by path for a
    /// function, else by extents that overlap its base `lines` mapped to the map's.
    fn map_functions(
        &self,
        target: &Target,
        file: &Utf8Path,
        lines: &RangeInclusive<usize>,
    ) -> Vec<(usize, &'a crate::schemata::coverage::map::MapFunction)> {
        let functions = || {
            self.map
                .selections
                .iter()
                .enumerate()
                .flat_map(|(index, selection)| selection.functions.iter().map(move |f| (index, f)))
        };
        if let Target::Function { path, .. } = target {
            let wanted = format!("{file}: {path}");
            let found = functions()
                .filter(|(_, function)| function.path.as_deref() == Some(wanted.as_str()))
                .collect::<Vec<_>>();
            if !found.is_empty() {
                return found;
            }
        }
        let Some(line_map) = self.lines.get(file) else {
            return Vec::new();
        };
        let at_map = lines
            .clone()
            .filter_map(|line| line_map.map_line(line))
            .collect::<Vec<_>>();
        let (Some(&first), Some(&last)) = (at_map.iter().min(), at_map.iter().max()) else {
            return Vec::new();
        };
        functions()
            .filter(|(_, function)| {
                function.extents.iter().any(|extent| {
                    extent.file == file.as_str()
                        && extent.span.start.line <= last
                        && extent.span.end.line >= first
                })
            })
            .collect()
    }

    /// Where `candidate` is, as the map sees it: on a changed line, or the map's mutant
    /// at its position mapped to the map's tree, with its description.
    fn locate(&self, candidate: &Candidate, changes: &Changes) -> Result<Position, FullInput> {
        let file = candidate.file.as_path();
        let lines = candidate.span.start.line..=candidate.span.end.line;
        let in_diff = changes
            .files
            .iter()
            .find(|change| change.path == file)
            .is_some_and(|change| lines.clone().any(|line| change.head_lines.contains(&line)));
        if in_diff {
            return Ok(Position::InDiff);
        }
        let line_map = self.lines.get(file);
        let at_map = lines
            .map(|line| {
                changes
                    .base_line(file, line)
                    .and_then(|base| line_map?.map_line(base))
            })
            .collect::<Option<Vec<_>>>();
        let Some(at_map) = at_map else {
            return Ok(Position::ChangedSinceMap);
        };
        let span = Span::quad(
            at_map[0],
            candidate.span.start.column,
            at_map[at_map.len() - 1],
            candidate.span.end.column,
        );
        self.map
            .mutants
            .iter()
            .position(|m| {
                m.file == file.as_str() && m.span == span && m.description == candidate.description
            })
            .ok_or_else(|| FullInput::MutantNotInMap {
                mutant: format!(
                    "{file}:{}:{}: {}",
                    candidate.span.start.line, candidate.span.start.column, candidate.description
                ),
            })
            .map(Position::At)
    }

    /// Why `candidate` runs, or `None`.
    fn reason(
        &self,
        candidate: &Candidate,
        changes: &Changes,
        reached: &Reached,
    ) -> Result<Option<Reason>, FullInput> {
        let mutant = match self.locate(candidate, changes)? {
            Position::InDiff => return Ok(Some(Reason::InDiff)),
            Position::ChangedSinceMap => return Ok(Some(Reason::ChangedSinceMap)),
            Position::At(index) => &self.map.mutants[index],
        };
        let file = candidate.file.as_path();
        Ok(match (&mutant.plan, mutant.selection) {
            (MapPlan::Tests(tests), Some(selection)) => tests
                .iter()
                .enumerate()
                .filter_map(|(position, &test)| {
                    let reach = reached.tests.get(&(selection, test))?;
                    Some((reach, position, test))
                })
                .min()
                .map(|((via, item), _, test)| {
                    let test = test_name(&self.map.selections[selection].tests[test as usize]);
                    match via {
                        Via::Rule(because) => Reason::Test {
                            test,
                            item: item.clone(),
                            because: *because,
                        },
                        Via::Displaced(shape) => Reason::Displaced {
                            shape: *shape,
                            target: item.clone(),
                            test,
                        },
                    }
                }),
            (MapPlan::Tests(_), None) => None,
            (MapPlan::All, selection) => {
                let reach = match selection {
                    Some(selection) => reached.selections.get(&selection),
                    None => reached.selections.values().min(),
                };
                reach.map(|(_, item)| Reason::Unplanned { item: item.clone() })
            }
            (MapPlan::None, _) => self
                .package_dir(file)
                .and_then(|package| reached.viable.get(package))
                .map(|item| Reason::NewlyViable { item: item.clone() })
                .or_else(|| {
                    let line = changes.base_line(file, candidate.span.start.line)?;
                    reached
                        .marked
                        .iter()
                        .filter(|(marked, lines, _)| marked == file && lines.contains(&line))
                        .min_by_key(|(_, lines, item)| (lines.end() - lines.start(), item))
                        .map(|(_, _, item)| Reason::Unreached { item: item.clone() })
                }),
        })
    }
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
    use crate::schemata::coverage::Isolated;
    use crate::schemata::coverage::map::{
        MapExtent, MapFunction, MapMutant, MapPlan, MapSelection, MapTest, MappedFile, line_hashes,
    };
    use crate::scope::resolve::resolve;
    use crate::scope::test_util::{tree, unified};
    use crate::scope::{ForeignNames, Probed};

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
        select(
            &candidates,
            &resolution,
            &changes,
            map,
            &base_tree,
            packages,
        )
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
        let head = format!(
            "pub fn z() {{}}\n{}",
            leads.replace("    n\n", "    n + 0\n")
        );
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
    fn a_change_the_build_carries_to_every_test_runs_every_mutant_and_one_in_an_unrelated_package_selects_nothing()
     {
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
        assert_eq!(
            full(&packages(&["macros"], &[])),
            Some("compile_time_package")
        );
        assert_eq!(full(&packages(&[], &["macros"])), Some("unmapped_package"));
        // In a virtual workspace, a path dependency outside every member is in no package
        // the tree parses.
        let vendored = [
            ("app/src/lib.rs", macros),
            ("vendor/foo/src/imp.rs", macros),
        ];
        let vendored_changed = [
            ("app/src/lib.rs", macros),
            ("vendor/foo/src/imp.rs", changed),
        ];
        let outside = Packages {
            outside: BTreeSet::from([Utf8PathBuf::from("vendor/foo")]),
            ..Packages::default()
        };
        assert_eq!(
            selected(
                &at_map_mutants(),
                &vendored,
                &vendored_changed,
                &outside,
                &[]
            )
            .full(),
            Some("unmapped_package")
        );
        let unrelated = selected(
            &at_map_mutants(),
            &base,
            &head,
            &packages(&[], &[]),
            &[A, B, C],
        );
        assert_eq!(unrelated.rendered(), [None, None, None]);
        let script = [
            ("src/lib.rs", AT_MAP),
            ("build.rs", "fn main() { let _ = 1; }\n"),
        ];
        let script_changed = [
            ("src/lib.rs", AT_MAP),
            ("build.rs", "fn main() { let _ = 2; }\n"),
        ];
        assert_eq!(
            selected(
                &at_map_mutants(),
                &script,
                &script_changed,
                &Packages::default(),
                &[A, B, C]
            )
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
    }

    #[test]
    fn a_new_impl_for_a_type_the_base_has_selects_the_mutants_no_test_reached() {
        let base = format!("{AT_MAP}pub struct Unit;\n");
        let head =
            format!("{base}impl Default for Unit {{\n    fn default() -> Unit {{ Unit }}\n}}\n");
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

    #[test]
    fn a_none_plan_mutant_in_a_marked_function_is_selected() {
        // `c`'s new signature can make a mutant that no test reached, or that did not
        // compile, reachable or viable.
        let head = AT_MAP.replace("pub fn c(n: u32) -> u32 {", "pub fn c(n: u64) -> u64 {");
        let mut map = at_map_mutants();
        map.mutants[2].plan = MapPlan::None;
        map.mutants[0].plan = MapPlan::None;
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
                None,
                Some("test p::tests::t1 src/lib.rs: c".to_owned()),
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
        // A base file the map does not name changed since the map on every line.
        match &selection {
            Selection::Full(_) => {}
            Selection::Scoped(reasons) => {
                assert!(reasons.iter().all(Option::is_some), "{reasons:?}");
            }
        }
    }

    #[test]
    fn an_added_derive_selects_the_none_plan_mutants_of_the_packages_that_depend_on_its_type() {
        let util = "pub struct Unit;\n";
        let derived = "#[derive(Default)]\npub struct Unit;\n";
        let mut map = at_map_mutants();
        map.mutants[2].plan = MapPlan::None;
        // `p`, at the tree root, depends on `util`, or another package does.
        let dependents = |of_util: &str| Packages {
            dependents: BTreeMap::from([(
                Utf8PathBuf::from("util"),
                BTreeSet::from([Utf8PathBuf::from(of_util)]),
            )]),
            ..Packages::default()
        };
        let select = |packages: &Packages| {
            selected(
                &map,
                &[("src/lib.rs", AT_MAP), ("util/src/lib.rs", util)],
                &[("src/lib.rs", AT_MAP), ("util/src/lib.rs", derived)],
                packages,
                &[A, B, C],
            )
            .rendered()
        };
        assert_eq!(
            select(&dependents("")),
            [None, None, Some("newly_viable Default for Unit".to_owned())]
        );
        assert_eq!(select(&dependents("other")), [None, None, None]);
    }
}
