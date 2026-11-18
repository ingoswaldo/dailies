//! A terminal's program and everything it started: a job that left its process group and
//! ignores SIGHUP, as `nohup` with job control leaves one, still ends with the program.

#![allow(
    clippy::unwrap_used,
    reason = "test helpers panic like tests do; clippy counts only #[test] code"
)]

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::time::Duration;

use dailies_agents::pty::PtyCommand;
use dailies_agents::runner::{TerminalChunk, TerminalRunner};
use nix::sys::signal::kill;
use nix::unistd::{Pid, getpgid};

/// Starts a job that leaves for a process group of its own and ignores SIGHUP, then prints
/// its id; then waits for a line, and exits once it gets one.
const STARTS_A_NOHUP_JOB: &str = "\
perl -e 'setpgrp(0, 0); $SIG{HUP} = \"IGNORE\"; print \"job: $$\\n\"; sleep 60' &
read line
";

fn start(script: &str) -> TerminalRunner {
    let command = PtyCommand {
        program: PathBuf::from("/bin/sh"),
        arguments: vec!["-c".to_owned(), script.to_owned()],
        dir: std::env::temp_dir(),
        env: std::env::vars_os().collect::<BTreeMap<_, _>>(),
    };
    TerminalRunner::start(&command).unwrap()
}

/// The id of the job the program printed, within ten seconds.
async fn job(runner: &TerminalRunner) -> Pid {
    let mut viewer = runner.attach();
    let mut output = String::new();
    let read = tokio::time::timeout(Duration::from_secs(10), async {
        loop {
            if let Some(pid) = output
                .split("job: ")
                .nth(1)
                .and_then(|rest| rest.split_whitespace().next())
                .filter(|_| output.ends_with('\n'))
            {
                return pid.parse().unwrap();
            }
            match viewer.next().await {
                Some(TerminalChunk::Bytes(bytes)) => {
                    output.push_str(&String::from_utf8_lossy(&bytes));
                }
                other => panic!("no job id; got {other:?} after {output:?}"),
            }
        }
    })
    .await;
    let job = Pid::from_raw(read.expect("the program never printed its job's id"));
    assert!(kill(job, None).is_ok(), "the job {job} isn't running");
    let group = getpgid(Some(job)).unwrap();
    assert_ne!(
        group.as_raw().unsigned_abs(),
        runner.pid(),
        "the job is in the program's group"
    );
    job
}

/// Waits up to ten seconds for `pid` to be gone.
async fn assert_gone(pid: Pid) {
    for _ in 0..200 {
        if kill(pid, None).is_err() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    panic!("process {pid} is still running");
}

#[tokio::test]
async fn stopping_a_program_also_ends_a_nohup_job_in_another_process_group() {
    let runner = start(STARTS_A_NOHUP_JOB);
    let job = job(&runner).await;

    runner.stop().await;

    assert_gone(job).await;
}

#[tokio::test]
async fn a_program_that_exits_on_its_own_leaves_no_nohup_job_behind() {
    let runner = start(STARTS_A_NOHUP_JOB);
    let job = job(&runner).await;

    runner.write(b"bye\r".to_vec()).await.unwrap();
    runner.exited().await;

    assert_gone(job).await;
}
