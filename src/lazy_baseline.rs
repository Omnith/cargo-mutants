// Copyright 2026 Martin Pool

//! Prove a killer's command green, in a scoped run, the first time a kill rests on it.
//!
//! The narrowed baseline's doc comment, on `schemata::Narrowing`, says when.

use std::collections::{HashMap, HashSet};
use std::sync::Mutex;

use camino::Utf8PathBuf;
use tracing::{debug, error};

use crate::outcome::FailedTest;

/// The commands proven green so far, and the tests the narrowed baseline passed.
#[derive(Debug, Default)]
pub(crate) struct LazyBaselines {
    /// The tests that passed in the narrowed baseline, by binary target and name, that
    /// one program passed.
    passed: HashSet<(String, String)>,
    /// Whether the narrowed baseline passed any test.
    passed_any: bool,
    /// Each command run with no mutant active, by its argv, and whether it passed.
    proven: Mutex<HashMap<Vec<String>, bool>>,
    /// How many commands were run with no mutant active, and their seconds.
    runs: Mutex<(usize, f64)>,
    /// Held while a command runs with no mutant active, so that workers whose kills rest
    /// on one command run it once between them.
    proving: Mutex<()>,
}

/// A command that failed with no mutant active, after a mutant's kill rested on it.
#[derive(Debug, Clone)]
pub(crate) struct RedTree {
    /// The test whose failure killed the mutant, as `<target>::<name>`, if one was named.
    pub test: Option<String>,
    /// The command, as it ran for the mutant.
    pub command: Vec<String>,
    /// The log of the run with no mutant active.
    pub log: Utf8PathBuf,
}

impl LazyBaselines {
    /// Start with the tests the narrowed baseline passed, each as its program, its binary
    /// target and its name.
    ///
    /// A kill names a test by its target and its name only. A library's and a binary's
    /// unit tests share a target, so a target and name that two programs passed proves
    /// neither.
    ///
    /// Not `new`: cargo-mutants generates no mutant for a function named `new`, and this
    /// one decides which kills need a proof.
    pub(crate) fn from_passed(
        passed: impl IntoIterator<Item = (String, String, String)>,
    ) -> LazyBaselines {
        let mut programs: HashMap<(String, String), HashSet<String>> = HashMap::new();
        for (program, target, name) in passed {
            programs.entry((target, name)).or_default().insert(program);
        }
        LazyBaselines {
            passed_any: !programs.is_empty(),
            passed: programs
                .into_iter()
                .filter(|(_, programs)| programs.len() == 1)
                .map(|(test, _)| test)
                .collect(),
            ..LazyBaselines::default()
        }
    }

    /// If a kill by `failed` rests on `command` and that is not proven yet, `run` it with
    /// no mutant active, once for the run, and keep whether it passed.
    ///
    /// Returns `Some(false)` from the call that found the command failing, and `None`
    /// when nothing needed proving, the command passed, or another call found it failing.
    pub(crate) fn prove(
        &self,
        failed: Option<&FailedTest>,
        command: &[String],
        run: impl FnOnce() -> crate::Result<bool>,
    ) -> crate::Result<Option<bool>> {
        if !self.needs_proof(failed, command) {
            return Ok(None);
        }
        let _one_at_a_time = self.proving.lock().expect("lock proving");
        if self.proven(command).is_some() {
            return Ok(None);
        }
        let start = std::time::Instant::now();
        let passed = run()?;
        self.record(command, passed, start.elapsed().as_secs_f64());
        Ok((!passed).then_some(false))
    }

    /// True if a kill by `failed` rests on a command not yet proven: the test is not one
    /// the narrowed baseline passed, or no test was named.
    fn needs_proof(&self, failed: Option<&FailedTest>, command: &[String]) -> bool {
        let passed = failed.is_some_and(|test| {
            self.passed
                .contains(&(test.target.clone(), test.name.clone()))
        });
        !passed && self.proven(command) != Some(true)
    }

    /// Whether `command` passed with no mutant active, if it was run.
    fn proven(&self, command: &[String]) -> Option<bool> {
        self.proven
            .lock()
            .expect("lock proven commands")
            .get(command)
            .copied()
    }

    /// Keep whether `command` passed with no mutant active, for the rest of the run.
    fn record(&self, command: &[String], passed: bool, seconds: f64) {
        debug!(?command, passed, seconds, "scope.lazy_baseline.done");
        self.proven
            .lock()
            .expect("lock proven commands")
            .insert(command.to_vec(), passed);
        let mut runs = self.runs.lock().expect("lock lazy baseline runs");
        runs.0 += 1;
        runs.1 += seconds;
    }

    /// True if the narrowed baseline passed no test, so it ran none.
    pub(crate) fn passed_none(&self) -> bool {
        !self.passed_any
    }

    /// How many commands ran with no mutant active, and their total seconds.
    pub(crate) fn runs(&self) -> (usize, f64) {
        *self.runs.lock().expect("lock lazy baseline runs")
    }
}

impl RedTree {
    /// The run's error line for the red tree.
    pub(crate) fn report(&self) {
        error!(
            test = self.test.as_deref(),
            command = ?self.command,
            log = %self.log,
            "{}",
            self
        );
    }
}

impl std::fmt::Display for RedTree {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "a mutant's kill rested on {}, but `{}` fails with no mutant active too, \
            so the tree is red and no more mutants were tested; see {}",
            self.test
                .as_deref()
                .unwrap_or("a failure that names no test"),
            self.command.join(" "),
            self.log
        )
    }
}

/// The test of `failed`, as `<target>::<name>`.
pub(crate) fn test_name(failed: Option<&FailedTest>) -> Option<String> {
    failed.map(|test| format!("{}::{}", test.target, test.name))
}

#[cfg(test)]
mod test {
    use std::cell::Cell;

    use super::*;

    #[test]
    fn a_test_name_two_programs_share_proves_its_command_and_one_program_s_does_not() {
        // A library's and a binary's unit tests share a target name, so a name that passed
        // in one of them does not prove the other.
        let passed =
            |program: &str, name: &str| (program.to_owned(), "p".to_owned(), name.to_owned());
        let lazy = LazyBaselines::from_passed([
            passed("target/debug/deps/p-aaaa", "tests::shared"),
            passed("target/debug/deps/p-bbbb", "tests::shared"),
            passed("target/debug/deps/p-aaaa", "tests::lib_only"),
            // The same program in a second log of the baseline.
            passed("target/debug/deps/p-aaaa", "tests::lib_only"),
        ]);
        let proved = |name: &str| {
            let ran = Cell::new(false);
            let failed = FailedTest {
                target: "p".to_owned(),
                source: None,
                name: name.to_owned(),
            };
            let command = vec!["cargo".to_owned(), "test".to_owned(), name.to_owned()];
            lazy.prove(Some(&failed), &command, || {
                ran.set(true);
                Ok(true)
            })
            .unwrap();
            ran.get()
        };
        assert!(proved("tests::shared"));
        assert!(!proved("tests::lib_only"));
        // A baseline that passed only a shared name still ran tests.
        let shared = LazyBaselines::from_passed([
            passed("target/debug/deps/p-aaaa", "tests::shared"),
            passed("target/debug/deps/p-bbbb", "tests::shared"),
        ]);
        assert!(!shared.passed_none());
        assert!(LazyBaselines::from_passed([]).passed_none());
    }
}
