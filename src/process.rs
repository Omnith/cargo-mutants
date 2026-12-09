// Copyright 2021-2024 Martin Pool

//! Manage a subprocess, with polling, timeouts, termination, and so on.
//!
//! On Unix, the subprocess runs as its own process group, so that any
//! grandchild processes are also signalled if it's interrupted.

#![warn(clippy::pedantic)]
#![allow(clippy::redundant_else)]

use std::ffi::OsStr;
use std::process::{Child, Command, Stdio};
use std::thread::sleep;
use std::time::{Duration, Instant};

use anyhow::Context;
use camino::Utf8Path;
use serde::Serialize;
use tracing::{Level, debug, span, trace, warn};

use crate::Result;
use crate::console::Console;
use crate::fail_fast::{FailureWatch, KnownTests};
use crate::interrupt::check_interrupted;
use crate::output::ScenarioOutput;

/// How frequently to check if a subprocess finished.
const WAIT_POLL_INTERVAL: Duration = Duration::from_millis(50);

/// The exit code of libtest, and so of `cargo test`, when a test fails.
const TEST_FAILED_EXIT_CODE: i32 = 101;

/// True if terminating a process also terminates its descendants.
///
/// On Unix the child runs in its own process group, which is signalled as a whole.
/// On Windows only the child itself is killed, so killing `cargo test` would leave
/// the test binary running.
pub const TERMINATES_DESCENDANTS: bool = cfg!(unix);

#[cfg(windows)]
mod windows;
#[cfg(windows)]
use windows::{configure_command, terminate_child};

#[cfg(unix)]
mod unix;
#[cfg(unix)]
use unix::{configure_command, terminate_child};

/// Environment changes for a child process, relative to cargo-mutants' own environment.
///
/// `remove` is applied before `set`, so a variable named in both reaches the child with
/// its `set` value. `remove` is for values inherited from cargo-mutants' environment.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Env {
    /// Variables inherited from cargo-mutants' environment that the child must not see.
    pub remove: Vec<String>,
    /// Variables to set.
    pub set: Vec<(String, String)>,
}

pub struct Process {
    child: Child,
    start: Instant,
    timeout: Option<Duration>,
}

impl Process {
    /// Run a subprocess to completion, watching for interrupts, with a timeout, while
    /// ticking the progress bar.
    ///
    /// If `stop_on_failure` is given, the process is killed as soon as it reports that
    /// one of those tests failed, and the result is a failure with exit code 101, as
    /// libtest and `cargo test` would eventually have returned.
    #[allow(clippy::too_many_arguments)]
    pub fn run(
        argv: &[String],
        env: &Env,
        cwd: &Utf8Path,
        timeout: Option<Duration>,
        jobserver: Option<&jobserver::Client>,
        scenario_output: &mut ScenarioOutput,
        console: &Console,
        stop_on_failure: Option<&KnownTests>,
    ) -> Result<Exit> {
        // Start watching before the child can write anything.
        let log_path = scenario_output.output_dir.join(scenario_output.log_path());
        let mut failure_watch = stop_on_failure
            .map(|known_tests| FailureWatch::new(known_tests, &log_path))
            .transpose()?;
        let mut child = Process::start(argv, env, cwd, timeout, jobserver, scenario_output)?;
        let process_status = loop {
            if let Some(exit_status) = child.poll()? {
                break exit_status;
            }
            if let Some(test_name) = failure_watch
                .as_mut()
                .map(FailureWatch::poll)
                .transpose()?
                .flatten()
            {
                let elapsed = child.start.elapsed();
                child.terminate()?;
                debug!(test_name, ?elapsed, "stopped tests after failure");
                let message = match &scenario_output.rerun_command {
                    Some(command) => format!(
                        "stopped tests: {test_name} failed; rerun this mutant with complete output: {command}"
                    ),
                    None => {
                        format!("stopped tests: {test_name} failed (see --stop-tests-on-failure)")
                    }
                };
                scenario_output.message(&message)?;
                break Exit::Failure(TEST_FAILED_EXIT_CODE);
            }
            console.tick();
            sleep(WAIT_POLL_INTERVAL);
        };
        scenario_output.message(&format!("result: {process_status:?}"))?;
        Ok(process_status)
    }

    /// Launch a process, and return an object representing the child.
    pub fn start(
        argv: &[String],
        env: &Env,
        cwd: &Utf8Path,
        timeout: Option<Duration>,
        jobserver: Option<&jobserver::Client>,
        scenario_output: &mut ScenarioOutput,
    ) -> Result<Process> {
        let start = Instant::now();
        let quoted_argv = quote_argv(argv);
        scenario_output.message(&quoted_argv)?;
        debug!(%quoted_argv, "start process");
        let mut command = Command::new(&argv[0]);
        command.args(&argv[1..]);
        // remove first, so that a variable that is also set reaches the child
        for name in &env.remove {
            command.env_remove(name);
        }
        command
            .envs(env.set.iter().map(|(k, v)| (OsStr::new(k), OsStr::new(v))))
            .stdin(Stdio::null())
            .stdout(scenario_output.open_log_append()?)
            .stderr(scenario_output.open_log_append()?)
            .current_dir(cwd);
        if let Some(js) = jobserver {
            js.configure(&mut command);
        }
        configure_command(&mut command);
        let child = command
            .spawn()
            .with_context(|| format!("failed to spawn {}", argv.join(" ")))?;
        Ok(Process {
            child,
            start,
            timeout,
        })
    }

    /// Check if the child process has finished; if so, return its status.
    #[mutants::skip] // It's hard to avoid timeouts if this never works...
    pub fn poll(&mut self) -> Result<Option<Exit>> {
        if self.timeout.is_some_and(|t| self.start.elapsed() > t) {
            debug!("timeout, terminating child process...",);
            self.terminate()?;
            Ok(Some(Exit::Timeout))
        } else if let Err(e) = check_interrupted() {
            debug!("interrupted, terminating child process...");
            self.terminate()?;
            Err(e)
        } else if let Some(status) = self.child.try_wait()? {
            Ok(Some(status.into()))
        } else {
            Ok(None)
        }
    }

    /// Terminate the subprocess, initially gently and then harshly.
    ///
    /// On Unix its process group gets `SIGTERM`, then `SIGKILL` if any of it is still
    /// there after a grace period. On Windows the child is killed at once.
    ///
    /// Blocks until the subprocess is terminated and then returns the exit status.
    ///
    /// The status might not be `Timeout` if this raced with a normal exit.
    #[mutants::skip] // would leak processes from tests if skipped
    fn terminate(&mut self) -> Result<()> {
        let _span = span!(Level::DEBUG, "terminate_child", pid = self.child.id()).entered();
        debug!("terminating child process");
        if let Err(err) = terminate_child(&mut self.child) {
            warn!(?err, "failed to terminate child");
            return Err(err);
        }
        trace!("wait for child after termination");
        match self.child.wait() {
            Err(err) => debug!(?err, "Failed to wait for child after termination"),
            Ok(exit) => debug!("terminated child exit status {exit:?}"),
        }
        Ok(())
    }
}

/// Kill a child that is still running when its `Process` is dropped.
///
/// `std::process::Child` does not kill on drop. Without this, an error or a panic
/// between `start` and the child's exit leaves the child running, and on Unix it
/// outlives cargo-mutants in its own process group. Logging an interrupt to a stderr
/// that nobody reads any more is one such panic.
impl Drop for Process {
    fn drop(&mut self) {
        // a child already waited on gives its saved status here, so a pid that may have
        // been reused is never signalled
        if let Ok(None) = self.child.try_wait() {
            // no logging here, and none in `terminate_child`: a drop while unwinding from
            // a failed write to the terminal would panic again and abort before the child
            // is reaped
            if terminate_child(&mut self.child).is_ok() {
                let _ = self.child.wait();
            }
        }
    }
}

/// The result of running a single child process.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Serialize)]
pub enum Exit {
    /// Exited with status 0.
    Success,
    /// Exited with status non-0.
    Failure(i32),
    /// Exceeded its timeout, and killed.
    Timeout,
    /// Killed by some signal.
    #[cfg(unix)]
    Signalled(i32),
    /// Unknown or unexpected situation.
    Other,
}

impl Exit {
    pub fn is_success(self) -> bool {
        self == Exit::Success
    }

    pub fn is_timeout(self) -> bool {
        self == Exit::Timeout
    }

    pub fn is_failure(self) -> bool {
        matches!(self, Exit::Failure(_))
    }
}

/// Quote an argv slice in Unix shell style.
///
/// This isn't guaranteed to match the interpretation of a shell or to be safe.
/// It's just for debug logs.
fn quote_argv<S: AsRef<str>, I: IntoIterator<Item = S>>(argv: I) -> String {
    let mut r = String::new();
    for s in argv {
        if !r.is_empty() {
            r.push(' ');
        }
        for c in s.as_ref().chars() {
            match c {
                '\t' => r.push_str(r"\t"),
                '\n' => r.push_str(r"\n"),
                '\r' => r.push_str(r"\r"),
                ' ' | '\\' | '\'' | '"' => {
                    r.push('\\');
                    r.push(c);
                }
                _ => r.push(c),
            }
        }
    }
    r
}

#[cfg(test)]
mod test {
    use super::quote_argv;

    #[test]
    fn shell_quoting() {
        assert_eq!(quote_argv(["foo".to_string()]), "foo");
        assert_eq!(
            quote_argv(["foo bar", r"\blah\x", r#""quoted""#]),
            r#"foo\ bar \\blah\\x \"quoted\""#
        );
        assert_eq!(quote_argv([""]), "");
        assert_eq!(
            quote_argv(["with whitespace", "\r\n\t\t"]),
            r"with\ whitespace \r\n\t\t"
        );
    }
}

#[cfg(all(test, unix))]
mod env_test {
    use std::fs::read_to_string;

    use camino::Utf8Path;
    use rusty_fork::rusty_fork_test;

    use super::{Env, Process};
    use crate::console::Console;
    use crate::output::OutputDir;
    use crate::test_util::single_threaded_set_env_var;

    const NAME: &str = "CARGO_MUTANTS_TEST_INHERITED";

    /// The value of [`NAME`] that a child process sees, or `unset`.
    fn child_sees(env: &Env) -> String {
        let tmp = tempfile::tempdir().unwrap();
        let tmp_path = Utf8Path::from_path(tmp.path()).unwrap();
        let mut output_dir = OutputDir::new(tmp_path).unwrap();
        let mut log = output_dir.start_log("env").unwrap();
        let argv = [
            "sh",
            "-c",
            "echo \"seen=${CARGO_MUTANTS_TEST_INHERITED-unset}\"",
        ]
        .map(str::to_owned);
        let exit = Process::run(
            &argv,
            env,
            tmp_path,
            None,
            None,
            &mut log,
            &Console::new(),
            None,
        )
        .unwrap();
        assert!(exit.is_success(), "{exit:?}");
        let text = read_to_string(output_dir.path().join(log.log_path())).unwrap();
        text.lines()
            .find_map(|line| line.strip_prefix("seen="))
            .expect("the child printed what it saw")
            .to_owned()
    }

    rusty_fork_test! {
        #[test]
        fn child_inherits_a_variable_that_remove_does_not_name() {
            single_threaded_set_env_var(NAME, "inherited");
            assert_eq!(child_sees(&Env::default()), "inherited");
        }

        #[test]
        fn child_does_not_see_a_variable_that_remove_names() {
            single_threaded_set_env_var(NAME, "inherited");
            let env = Env {
                remove: vec![NAME.to_owned()],
                set: Vec::new(),
            };
            assert_eq!(child_sees(&env), "unset");
        }

        #[test]
        fn child_sees_the_set_value_of_a_variable_that_is_removed_and_set() {
            single_threaded_set_env_var(NAME, "inherited");
            let env = Env {
                remove: vec![NAME.to_owned()],
                set: vec![(NAME.to_owned(), "set".to_owned())],
            };
            assert_eq!(child_sees(&env), "set");
        }
    }
}

#[cfg(all(test, unix))]
mod terminate_test {
    use std::fs::read_to_string;
    use std::sync::mpsc::channel;
    use std::thread::{sleep, spawn};
    use std::time::{Duration, Instant};

    use camino::Utf8Path;
    use nix::errno::Errno;
    use nix::sys::signal::{SIGKILL, killpg};
    use nix::unistd::Pid;

    use super::{Env, Exit, Process};
    use crate::console::Console;
    use crate::output::OutputDir;

    /// Run `sh -c script` in `dir` with a test timeout, as a mutant's tests are run.
    fn run_shell(script: &str, dir: &Utf8Path, timeout: Duration) -> Exit {
        let mut output_dir = OutputDir::new(dir).unwrap();
        let mut log = output_dir.start_log("shell").unwrap();
        let argv = ["sh", "-c", script].map(str::to_owned);
        Process::run(
            &argv,
            &Env::default(),
            dir,
            Some(timeout),
            None,
            &mut log,
            &Console::new(),
            None,
        )
        .unwrap()
    }

    /// A child that handles `SIGTERM` gets time to run its handler, and one that
    /// outlasts it is killed, so that terminating a child neither cuts its cleanup
    /// short nor waits forever.
    #[test]
    fn timed_out_child_that_traps_sigterm_runs_its_handler_and_is_then_killed() {
        let tmp = tempfile::tempdir().unwrap();
        let tmp_path = Utf8Path::from_path(tmp.path()).unwrap().to_owned();
        let (sender, receiver) = channel();
        let run_path = tmp_path.clone();
        spawn(move || {
            // the handler takes a second, so it finishes only if the group gets time
            // after SIGTERM; then the loop carries on, so only SIGKILL ends it
            let script = "echo $$ > pgid; trap 'sleep 1; echo done > handled' TERM; \
                          while :; do sleep 1; done";
            sender
                .send(run_shell(script, &run_path, Duration::from_secs(1)))
                .unwrap();
        });
        let exit = receiver.recv_timeout(Duration::from_secs(30));
        let pgid = Pid::from_raw(
            read_to_string(tmp_path.join("pgid"))
                .unwrap()
                .trim()
                .parse()
                .unwrap(),
        );
        if exit.is_err() {
            let _ = killpg(pgid, SIGKILL);
        }
        assert_eq!(exit.expect("the child was terminated"), Exit::Timeout);
        assert_eq!(read_to_string(tmp_path.join("handled")).unwrap(), "done\n");
        let deadline = Instant::now() + Duration::from_secs(5);
        while !matches!(killpg(pgid, None), Err(Errno::ESRCH | Errno::EPERM)) {
            assert!(Instant::now() < deadline, "the child's group outlived it");
            sleep(Duration::from_millis(50));
        }
    }

    /// A child that exits on `SIGTERM` is not held for the grace period, so stopping a
    /// mutant's tests, which happens for every caught mutant, stays fast.
    #[test]
    fn timed_out_child_that_exits_on_sigterm_is_not_held_for_the_grace_period() {
        let tmp = tempfile::tempdir().unwrap();
        let tmp_path = Utf8Path::from_path(tmp.path()).unwrap();
        let start = Instant::now();
        let exit = run_shell("sleep 60", tmp_path, Duration::from_millis(500));
        let elapsed = start.elapsed();
        assert_eq!(exit, Exit::Timeout);
        // the grace period is at least 3 s, so this is well clear of both sides
        assert!(elapsed < Duration::from_millis(2500), "took {elapsed:?}");
    }
}
