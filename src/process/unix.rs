use std::os::unix::process::{CommandExt, ExitStatusExt};
use std::process::{Child, Command, ExitStatus};
use std::thread::sleep;
use std::time::Duration;

use anyhow::bail;
use nix::errno::Errno;
use nix::sys::signal::{Signal, killpg};
use nix::unistd::Pid;

use crate::Result;

use super::Exit;

/// How long a child's process group has at least to exit after `SIGTERM`, before
/// `SIGKILL`.
///
/// The grace is counted in polls of [`GRACE_POLL_INTERVAL`], and each sleep overshoots,
/// so the real grace is somewhat longer.
///
/// A test that handles `SIGTERM` gets this long to clean up: to remove its files or
/// stop its own children. One that ignores it, or whose handler does not exit, is
/// killed after it. A second is tight for such a handler on a loaded machine. Ten
/// seconds would add that much to every termination of a test that ignores `SIGTERM`,
/// and `--stop-tests-on-failure` terminates once per caught mutant.
///
/// A group that exits on `SIGTERM` is not held for the grace: the poll sees it gone.
/// But on Linux a member that died stays in the group as a zombie until its parent
/// reaps it. An orphaned member's parent is PID 1. If PID 1 never reaps, every
/// termination waits the whole grace. That costs time, not verdicts. It happens when
/// cargo-mutants runs as PID 1, as in a plain `docker run`, or under an init that does
/// not reap, such as `tail -f /dev/null` as a container's command. The remedy is an
/// init that reaps, such as `docker run --init`, or making cargo-mutants a subreaper
/// that reaps the group with `waitpid(-pgid, WNOHANG)`.
const TERMINATE_GRACE: Duration = Duration::from_secs(3);

/// How often to check, during [`TERMINATE_GRACE`], whether the group has exited.
const GRACE_POLL_INTERVAL: Duration = Duration::from_millis(10);

/// Send `SIGTERM` to the child's process group, then `SIGKILL` to whatever of the group
/// is still there after [`TERMINATE_GRACE`].
///
/// Reaps the child, the group's leader, if it exits during the grace period.
///
/// Never logs: this runs from `Process`'s `Drop`, perhaps while unwinding from a failed
/// write to the terminal, where a second panic would abort.
pub(super) fn terminate_child(child: &mut Child) -> Result<()> {
    let pgid = Pid::from_raw(child.id().try_into().unwrap());
    if !signal_group(pgid, Some(Signal::SIGTERM))? {
        return Ok(());
    }
    let polls = TERMINATE_GRACE.as_millis() / GRACE_POLL_INTERVAL.as_millis();
    for _ in 0..polls {
        // a leader that exited holds the group open as a zombie until it is reaped
        child.try_wait()?;
        if !signal_group(pgid, None)? {
            return Ok(());
        }
        sleep(GRACE_POLL_INTERVAL);
    }
    signal_group(pgid, Some(Signal::SIGKILL)).map(|_exists| ())
}

/// Send `signal` to a process group, or with `None` only check it; return whether the
/// group exists.
fn signal_group(pgid: Pid, signal: Option<Signal>) -> Result<bool> {
    match killpg(pgid, signal) {
        Ok(()) => Ok(true),
        Err(errno) => group_exists_after_refusal(errno, signal),
    }
}

/// Whether a process group exists, given that `killpg` refused `signal` with `errno`.
///
/// `ESRCH` means the group is gone. `EPERM` means no member could be signalled. On
/// macOS that happens for a group of zombies only, so the group is gone. Elsewhere it
/// means the live members belong to another user: the group still exists, and a
/// `SIGKILL` can do no more. A refused first `SIGTERM` is an error: then not even the
/// child could be signalled.
// ESRCH is the normal end of every termination, and `process::terminate_test` covers
// it through `terminate_child`. The
// EPERM arms need another user's processes, or on macOS a group of zombies caught
// between polls, which tests cannot arrange. Their platform switch would also be an
// equivalent mutant on the platform that runs the tests.
#[mutants::skip]
fn group_exists_after_refusal(errno: Errno, signal: Option<Signal>) -> Result<bool> {
    match errno {
        Errno::ESRCH => Ok(false),
        Errno::EPERM if cfg!(target_os = "macos") => Ok(false),
        Errno::EPERM if signal != Some(Signal::SIGTERM) => Ok(true),
        errno => bail!("failed to signal child process group: error {errno}"),
    }
}

#[mutants::skip]
pub(super) fn configure_command(command: &mut Command) {
    command.process_group(0);
}

impl From<ExitStatus> for Exit {
    fn from(status: ExitStatus) -> Self {
        if let Some(code) = status.code() {
            if code == 0 {
                Exit::Success
            } else {
                Exit::Failure(code)
            }
        } else if let Some(signal) = status.signal() {
            Exit::Signalled(signal)
        } else {
            Exit::Other
        }
    }
}
