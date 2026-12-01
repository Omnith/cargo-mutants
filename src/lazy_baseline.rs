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
    /// The tests that passed in the narrowed baseline, by binary target and name.
    passed: HashSet<(String, String)>,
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
    /// Start with the tests the narrowed baseline passed.
    pub(crate) fn new(passed: impl IntoIterator<Item = (String, String)>) -> LazyBaselines {
        LazyBaselines {
            passed: passed.into_iter().collect(),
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
        self.passed.is_empty()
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
