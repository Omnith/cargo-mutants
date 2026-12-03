// Copyright 2026 Martin Pool

//! The coverage map: what a run that collected coverage learned, kept on disk so that a
//! later run given a diff can select the mutants the diff can affect.
//!
//! The map holds a hash of each line of each file it names, so a reader maps the map's
//! lines onto its own tree without the commit the map came from.
//!
//! `schemata` builds and writes the map, and `scope` reads it. Both import this module,
//! so `scope` imports nothing of `schemata`.

#![warn(clippy::pedantic)]

use std::collections::BTreeMap;
use std::fmt;

use camino::Utf8Path;
use serde::{Deserialize, Serialize};

use crate::span::Span;
use crate::{Mutant, Result};

/// The map version this cargo-mutants writes. A change to any field of the map's types
/// bumps it. A reader runs every mutant on a map of another version.
pub(crate) const MAP_VERSION: u32 = 1;

/// The map's file name in `mutants.out`.
pub(crate) const COVERAGE_JSON: &str = "coverage.json";

/// What one run that collected coverage learned, written to `mutants.out/coverage.json`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct CoverageMap {
    /// [`MAP_VERSION`] when written. A reader refuses any other.
    pub version: u32,
    pub cargo_mutants_version: String,
    /// The commit cargo-mutants was built from, if its source had `.git`.
    pub cargo_mutants_commit: Option<String>,
    /// The arguments that shape the mutants and the tests, one form each, package
    /// selection excluded (see [`shaping_arguments`]).
    pub arguments: Vec<String>,
    /// The names of the packages the run resolved, sorted. Two spellings of one package
    /// set compare equal.
    pub packages: Vec<String>,
    /// FNV-1a 64 of the configuration file the run loaded, as 16 hex digits.
    pub config_hash: Option<String>,
    pub machine: Machine,
    pub baseline_test_seconds: f64,
    pub test_timeout_seconds: Option<f64>,
    pub test_jobs: usize,
    pub concurrent_baseline_passed: Option<bool>,
    /// Executables that ran schema code without the mutant id, relative to the scratch
    /// target directory when they are under it, so that they compare across runs.
    pub env_cleared_executables: Vec<String>,
    pub outcomes: OutcomeCounts,
    /// For every file the tree indexes (`crate::scope::Tree`), by its path from the tree
    /// root with `/` separators.
    pub files: BTreeMap<String, MappedFile>,
    pub selections: Vec<MapSelection>,
    pub mutants: Vec<MapMutant>,
}

/// The machine a map was collected on, so that a reader can say when its own differs.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Machine {
    pub os: String,
    pub arch: String,
    pub logical_cpus: usize,
}

/// How many mutants of the run had each outcome.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct OutcomeCounts {
    pub caught: usize,
    pub missed: usize,
    pub timeout: usize,
    pub unviable: usize,
    pub success: usize,
}

/// One file as the map saw it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct MappedFile {
    /// [`line_hashes`] of its text.
    pub lines: Vec<String>,
}

/// The tests of one package selection, and the functions they executed.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct MapSelection {
    /// The selection's `cargo test` argv, which identifies it.
    pub key: Vec<String>,
    /// Coverage saw every test that could reach a function: no doctest ran, every test
    /// left a profile, every mutant's file was observed, and every confirm-path killer was
    /// among the tests coverage linked to the mutant it killed. A mark that reaches no test
    /// of an incomplete selection runs every mutant.
    pub complete: bool,
    pub tests: Vec<MapTest>,
    pub functions: Vec<MapFunction>,
}

/// One test, identified so that it is the same test in another build.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct MapTest {
    /// Its package's directory from the tree root, if the test command named one.
    pub package_dir: Option<String>,
    /// Its test binary's file name without the hash.
    pub target: String,
    /// The source path of the binary's target from its package's directory, as cargo's
    /// artifact messages give it, such as `src/lib.rs` or `tests/it.rs`. A library's and
    /// a binary's unit tests have one binary name, so this tells them apart. It also
    /// gives the target's kind.
    pub source: Option<String>,
    /// Its full name, or `None` for a binary that lists no tests and runs as a whole.
    pub name: Option<String>,
    pub seconds: f64,
    pub result: Isolated,
}

/// The result of running one test by itself on the unmutated tree.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Isolated {
    Passed,
    /// The test failed alone although the suite passes, so it's never selected, and
    /// its profile is incomplete: it might have stopped before running code that it
    /// runs in the suite.
    Failed,
    /// The test was killed, so its profile, if any, is incomplete.
    TimedOut,
    /// The test ran but wrote no profile.
    NoProfile,
}

/// One instrumented function, where its code is, and which tests executed it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct MapFunction {
    /// One mangled name of it, as in profiles. Monomorphizations with one path and one
    /// set of extents share a record.
    pub name: String,
    pub extents: Vec<MapExtent>,
    /// `<file>: <path in file>` of the innermost `syn` function that holds its first
    /// extent, or `None` for code no `syn` function holds, such as a macro's.
    pub path: Option<String>,
    /// Indexes into the selection's tests.
    pub tests: Vec<u32>,
}

/// The extent of a function's code in one file: from its first region's start to its
/// last region's end.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct MapExtent {
    pub file: String,
    pub span: Span,
}

/// One mutant, found again by its file, its position and its description.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct MapMutant {
    pub file: String,
    pub span: Span,
    /// Its name without the file and position, such as `replace + with - in add`.
    pub description: String,
    /// Index of its package selection, if the run collected coverage for it.
    pub selection: Option<usize>,
    pub plan: MapPlan,
}

/// Which tests a mutant's outcome rests on.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum MapPlan {
    /// These tests, as indexes into its selection's tests: those that executed its code,
    /// or the test that first failed for it, and any test that caught it when the full
    /// suite confirmed it.
    Tests(Vec<u32>),
    /// Any test might reach it: a mutant that ran the full suite and that no test is known
    /// to have caught.
    All,
    /// No test is known to reach it: a mutant proven unviable, or one whose code no test
    /// executed.
    None,
}

/// Why a map can't be read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum MapError {
    Read(String),
    Json(String),
    /// The map has no numeric `version`, so nothing says how to read it.
    NoVersion,
}

/// What reading a map found.
#[derive(Debug, Clone, PartialEq)]
#[expect(
    clippy::large_enum_variant,
    reason = "a run reads one map, once, so a box saves nothing"
)]
pub(crate) enum MapRead {
    /// A map that this cargo-mutants version wrote.
    Map(CoverageMap),
    /// A map of another map version, or one that another cargo-mutants version wrote.
    /// Its other fields are not read, because they may not parse. A scoped run on it runs
    /// every mutant (`version_differs`).
    OtherVersion {
        version: u64,
        cargo_mutants_version: Option<String>,
    },
}

impl fmt::Display for MapError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            MapError::Read(err) => write!(f, "can't read coverage map: {err}"),
            MapError::Json(err) => write!(f, "can't parse coverage map: {err}"),
            MapError::NoVersion => {
                f.write_str("coverage map has no numeric version, so it can't be read")
            }
        }
    }
}

impl std::error::Error for MapError {}

/// The FNV-1a 64 offset basis, from the FNV specification
/// (<https://datatracker.ietf.org/doc/draft-eastlake-fnv/>).
const FNV64_OFFSET_BASIS: u64 = 0xcbf2_9ce4_8422_2325;

/// The FNV 64 prime, 2^40 + 2^8 + 0xb3, from the same specification.
const FNV64_PRIME: u64 = 0x0000_0100_0000_01b3;

/// FNV-1a 64 of `bytes`.
///
/// A fixed, published hash, so a map's line hashes compare across builds, platforms and
/// Rust versions, which `std`'s hasher does not promise.
pub(crate) fn fnv1a64(bytes: &[u8]) -> u64 {
    bytes.iter().fold(FNV64_OFFSET_BASIS, |hash, &byte| {
        (hash ^ u64::from(byte)).wrapping_mul(FNV64_PRIME)
    })
}

/// One hash per line of `text`, as 16 lowercase hex digits of [`fnv1a64`] of the line
/// without its line ending, so a file checked out with CRLF hashes as with LF.
pub(crate) fn line_hashes(text: &str) -> Vec<String> {
    text.lines()
        .map(|line| format!("{:016x}", fnv1a64(line.as_bytes())))
        .collect()
}

/// Read a map. Its `version` and `cargo_mutants_version` are read first, and a map where
/// either differs from this build's is returned unread. Only unreadable JSON or a missing
/// `version` is an error.
pub(crate) fn read_map(path: &Utf8Path) -> Result<MapRead, MapError> {
    let text =
        std::fs::read_to_string(path).map_err(|err| MapError::Read(format!("{path}: {err}")))?;
    let value: serde_json::Value =
        serde_json::from_str(&text).map_err(|err| MapError::Json(format!("{path}: {err}")))?;
    let version = value
        .get("version")
        .and_then(serde_json::Value::as_u64)
        .ok_or(MapError::NoVersion)?;
    let cargo_mutants_version = value
        .get("cargo_mutants_version")
        .and_then(serde_json::Value::as_str);
    if version != u64::from(MAP_VERSION) || cargo_mutants_version != Some(crate::VERSION) {
        return Ok(MapRead::OtherVersion {
            version,
            cargo_mutants_version: cargo_mutants_version.map(str::to_owned),
        });
    }
    serde_json::from_value(value)
        .map(MapRead::Map)
        .map_err(|err| MapError::Json(format!("{path}: {err}")))
}

/// Write a map atomically, so a reader never sees half of one.
pub(crate) fn write_map(dir: &Utf8Path, map: &CoverageMap) -> Result<()> {
    crate::output::replace_json_file(dir, COVERAGE_JSON, map)
}

/// A mutant's name without its file and position, such as `replace + with - in add`, as
/// the map records it and a scoped run finds it again.
pub(crate) fn description(mutant: &Mutant) -> String {
    let full_name = mutant.name(true);
    let prefix = format!(
        "{}:{}:{}: ",
        mutant.source_file.tree_relative_slashes(),
        mutant.span.start.line,
        mutant.span.start.column
    );
    full_name
        .strip_prefix(&prefix)
        .unwrap_or(&full_name)
        .to_owned()
}

#[cfg(test)]
impl CoverageMap {
    /// A map of this build's version with nothing in it, for tests to fill.
    pub(crate) fn empty() -> CoverageMap {
        CoverageMap {
            version: MAP_VERSION,
            cargo_mutants_version: crate::VERSION.to_owned(),
            cargo_mutants_commit: None,
            arguments: Vec::new(),
            packages: Vec::new(),
            config_hash: None,
            machine: Machine {
                os: String::new(),
                arch: String::new(),
                logical_cpus: 1,
            },
            baseline_test_seconds: 0.0,
            test_timeout_seconds: None,
            test_jobs: 0,
            concurrent_baseline_passed: None,
            env_cleared_executables: Vec::new(),
            outcomes: OutcomeCounts::default(),
            files: BTreeMap::new(),
            selections: Vec::new(),
            mutants: Vec::new(),
        }
    }
}

#[cfg(test)]
mod test {
    use camino::Utf8Path;

    use super::*;

    #[test]
    fn fnv1a64_matches_published_test_vectors() {
        assert_eq!(fnv1a64(b""), 0xcbf2_9ce4_8422_2325);
        assert_eq!(fnv1a64(b"a"), 0xaf63_dc4c_8601_ec8c);
        assert_eq!(fnv1a64(b"foobar"), 0x8594_4171_f739_67e8);
    }

    #[test]
    fn line_hashes_give_equal_lines_equal_hashes_whatever_the_line_ending() {
        let unix = line_hashes("fn a() {}\n\nfn a() {}\n");
        let windows = line_hashes("fn a() {}\r\n\r\nfn a() {}\r\n");
        assert_eq!(unix.len(), 3);
        assert_eq!(unix, windows);
        assert_eq!(unix[0], unix[2]);
        assert_ne!(unix[0], unix[1]);
        assert_eq!(unix[0], format!("{:016x}", fnv1a64(b"fn a() {}")));
    }

    #[test]
    fn read_map_reads_a_map_that_write_map_wrote() {
        let dir = tempfile::tempdir().unwrap();
        let dir = Utf8Path::from_path(dir.path()).unwrap();
        let mut map = CoverageMap::empty();
        map.files.insert(
            "src/lib.rs".to_owned(),
            MappedFile {
                lines: line_hashes("pub fn a() {}\n"),
            },
        );
        write_map(dir, &map).unwrap();
        assert_eq!(
            read_map(&dir.join(COVERAGE_JSON)).unwrap(),
            MapRead::Map(map)
        );
    }

    #[test]
    fn read_map_leaves_a_map_of_another_map_or_cargo_mutants_version_unread() {
        let dir = tempfile::tempdir().unwrap();
        let path = Utf8Path::from_path(dir.path()).unwrap().join(COVERAGE_JSON);
        let cases = [
            (
                r#"{"version": 2, "shape": "unknown"}"#,
                MapRead::OtherVersion {
                    version: 2,
                    cargo_mutants_version: None,
                },
            ),
            (
                r#"{"version": 1, "cargo_mutants_version": "0.0.0-other", "shape": "unknown"}"#,
                MapRead::OtherVersion {
                    version: 1,
                    cargo_mutants_version: Some("0.0.0-other".to_owned()),
                },
            ),
        ];
        for (json, expected) in cases {
            std::fs::write(&path, json).unwrap();
            assert_eq!(read_map(&path).unwrap(), expected, "{json}");
        }
    }

    #[test]
    fn read_map_refuses_only_a_map_with_no_version() {
        let dir = tempfile::tempdir().unwrap();
        let path = Utf8Path::from_path(dir.path()).unwrap().join(COVERAGE_JSON);
        std::fs::write(&path, r#"{"cargo_mutants_version": "27.1.0"}"#).unwrap();
        assert_eq!(read_map(&path).unwrap_err(), MapError::NoVersion);
    }
}
