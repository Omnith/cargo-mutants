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

/// How long a child's process group has to exit after `SIGTERM`, before `SIGKILL`.
///
/// A test that handles `SIGTERM` gets this long to clean up. One that ignores it, or
/// whose handler does not exit, is killed after it.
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
#[mutants::skip] // hard to exercise the ESRCH and EPERM edge cases
fn signal_group(pgid: Pid, signal: Option<Signal>) -> Result<bool> {
    match killpg(pgid, signal) {
        Ok(()) => Ok(true),
        Err(Errno::ESRCH) => Ok(false),
        // macOS can return EPERM for a group that no longer exists
        Err(Errno::EPERM) if cfg!(target_os = "macos") => Ok(false),
        Err(errno) => bail!("failed to signal child process group: error {errno}"),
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
