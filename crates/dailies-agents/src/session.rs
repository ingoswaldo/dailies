//! The session a terminal's program leads, and everything still in it. A process the program
//! started stays in its session unless it calls `setsid` itself, even after it left the
//! program's process group (a job of an interactive shell) and ignores SIGHUP (`nohup`, or
//! `disown`). Signalling the program's process group alone would miss those, so stopping a
//! terminal's program signals every process left in its session too.
//!
//! The processes are listed with `ps`, there and on Linux alike, and each one's session read
//! with `getsid`. A process that calls `setsid` leaves the session, and is left running.

use std::process::{Command, Stdio};
use std::thread;
use std::time::Duration;

use nix::errno::Errno;
use nix::sys::signal::{Signal, kill};
use nix::unistd::{Pid, getsid};
use tracing::{debug, warn};

/// How many times to list the session again while SIGKILL leaves processes in it: one may
/// have started another as it was killed.
const KILL_ROUNDS: usize = 5;
/// How long to wait between those rounds, for the killed processes to go.
const KILL_PAUSE: Duration = Duration::from_millis(20);

/// Sends `signal` to every process in the session `leader` leads, the leader included.
/// Blocks while `ps` lists the processes.
pub(crate) fn signal(leader: u32, signal: Signal) {
    for member in members(leader) {
        send(member, signal);
    }
}

/// Kills every process in the session `leader` led, until none is left, or after a few
/// rounds. Blocks while `ps` lists the processes.
pub(crate) fn kill_all(leader: u32) {
    for round in 0..KILL_ROUNDS {
        let members = members(leader);
        if members.is_empty() {
            return;
        }
        debug!(
            leader,
            round,
            left = members.len(),
            "killing what a terminal's program left in its session"
        );
        for member in members {
            send(member, Signal::SIGKILL);
        }
        thread::sleep(KILL_PAUSE);
    }
    warn!(leader, "processes are still left in a terminal's session");
}

/// The processes whose session `leader` leads.
fn members(leader: u32) -> Vec<Pid> {
    let Ok(leader) = i32::try_from(leader).map(Pid::from_raw) else {
        return Vec::new();
    };
    listed()
        .into_iter()
        .filter(|&pid| getsid(Some(pid)) == Ok(leader))
        .collect()
}

/// Every process `ps` lists; none when it can't run.
fn listed() -> Vec<Pid> {
    let output = Command::new("ps")
        .args(["-A", "-o", "pid="])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output();
    match output {
        Ok(output) if output.status.success() => String::from_utf8_lossy(&output.stdout)
            .split_whitespace()
            .filter_map(|pid| pid.parse().ok())
            .filter(|&pid: &i32| pid > 0)
            .map(Pid::from_raw)
            .collect(),
        Ok(output) => {
            warn!(status = %output.status, "could not list the processes to stop");
            Vec::new()
        }
        Err(error) => {
            warn!(%error, "could not list the processes to stop");
            Vec::new()
        }
    }
}

fn send(pid: Pid, signal: Signal) {
    match kill(pid, signal) {
        // It is gone already.
        Ok(()) | Err(Errno::ESRCH) => {}
        Err(error) => {
            warn!(%pid, %signal, %error, "could not signal a process in a terminal's session");
        }
    }
}
