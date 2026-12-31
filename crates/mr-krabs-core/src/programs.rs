//! The system's programs that the app runs, each for no longer than its limit.

use std::io::{self, ErrorKind, Read};
use std::process::{Child, Command, Output, Stdio};
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

/// More than any of them says. The rest isn't read.
const MOST: u64 = 65_536;
/// Between looks at whether it has ended.
const LOOK: Duration = Duration::from_millis(5);

/// Runs it with no input and waits for it. At its limit it is ended, and the error is `TimedOut`.
/// What it complains of isn't kept: it may name a path.
pub fn run_within(limit: Duration, command: &mut Command) -> io::Result<Output> {
    let end = Instant::now() + limit;
    let silent = command.stdin(Stdio::null()).stderr(Stdio::null());
    let mut child = silent.stdout(Stdio::piped()).spawn()?;
    let output = wait(&mut child, end);
    if output.is_err() {
        let _ = child.kill();
        // Even a killed one may take long to go, as when a disk doesn't answer.
        let _ = thread::Builder::new().spawn(move || child.wait());
    }
    output
}

fn wait(child: &mut Child, end: Instant) -> io::Result<Output> {
    let stdout = child.stdout.take().ok_or(ErrorKind::BrokenPipe)?;
    let (tell, said) = mpsc::channel();
    thread::Builder::new().spawn(move || {
        let mut bytes = Vec::new();
        let read = stdout.take(MOST).read_to_end(&mut bytes);
        tell.send(read.map(|_| bytes))
    })?;
    let status = loop {
        if let Some(status) = child.try_wait()? {
            break status;
        }
        if Instant::now() >= end {
            return Err(ErrorKind::TimedOut.into());
        }
        thread::sleep(LOOK);
    };
    // Something that it left running may still hold its output.
    let left = end.saturating_duration_since(Instant::now());
    let stdout = said.recv_timeout(left).map_err(|_| ErrorKind::TimedOut)??;
    Ok(Output {
        status,
        stdout,
        stderr: Vec::new(),
    })
}

#[cfg(test)]
mod tests {
    use pretty_assertions::assert_eq;

    use super::*;

    const SHORT: Duration = Duration::from_millis(300);
    const LONG: Duration = Duration::from_secs(30);

    fn sh(script: &str) -> Command {
        let mut command = Command::new("/bin/sh");
        command.args(["-c", script]);
        command
    }

    /// Fails at its limit, and not much later.
    fn times_out(script: &str) {
        let since = Instant::now();
        let error = run_within(SHORT, &mut sh(script)).unwrap_err();
        assert_eq!(error.kind(), ErrorKind::TimedOut);
        assert!(since.elapsed() >= SHORT && since.elapsed() < Duration::from_secs(4));
    }

    #[test]
    fn it_gives_what_the_program_said_and_how_it_ended() {
        let ran = run_within(LONG, &mut sh("echo hola; echo oculto >&2; exit 3")).unwrap();
        assert_eq!(ran.status.code(), Some(3));
        assert_eq!((ran.stdout, ran.stderr), (b"hola\n".to_vec(), Vec::new()));
        // It has nothing to read, so it doesn't wait for a person.
        assert!(run_within(LONG, &mut sh("cat")).unwrap().status.success());
        let missing = run_within(LONG, &mut Command::new("/nowhere/program"));
        assert_eq!(missing.unwrap_err().kind(), ErrorKind::NotFound);
    }

    #[test]
    fn one_that_hangs_is_ended_at_its_limit() {
        let mark = std::env::temp_dir().join(format!("mrk-programs-{}", std::process::id()));
        let _ = std::fs::remove_file(&mark);
        times_out(&format!("sleep 5; touch '{}'", mark.display()));
        std::thread::sleep(Duration::from_secs(6));
        assert!(!mark.exists(), "it went on by itself");
    }

    /// Its output stays open for as long as the other one runs.
    #[test]
    fn what_it_leaves_running_does_not_hold_the_app() {
        times_out("sleep 5 & echo hola");
    }

    #[test]
    fn one_that_never_stops_talking_is_cut() {
        let ran = run_within(LONG, &mut sh("exec yes")).unwrap();
        assert_eq!(ran.stdout.len(), 65_536);
        assert!(!ran.status.success());
    }
}
