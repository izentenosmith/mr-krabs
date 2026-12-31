//! What the app asks this Mac about itself.

use std::process::Command;
use std::time::Duration;

use mr_krabs_core::run_within;

/// The window waits for the answer, which takes some milliseconds.
const LIMIT: Duration = Duration::from_secs(1);

/// As its person reads it in the system's settings. Empty when it has none, or it isn't known in
/// time: the core has another for that.
pub fn computer_name() -> String {
    said_by(Command::new("/usr/sbin/scutil").args(["--get", "ComputerName"]))
}

fn said_by(command: &mut Command) -> String {
    match run_within(LIMIT, command) {
        Ok(ran) if ran.status.success() => String::from_utf8_lossy(&ran.stdout).into_owned(),
        Ok(ran) => {
            tracing::warn!(code = ?ran.status.code(), "this Mac gave no name");
            String::new()
        }
        Err(e) => {
            tracing::warn!(kind = ?e.kind(), "this Mac's name was not read");
            String::new()
        }
    }
}

#[cfg(test)]
mod tests {
    use std::time::Instant;

    use super::*;

    fn sh(script: &str) -> String {
        said_by(Command::new("/bin/sh").args(["-c", script]))
    }

    /// No failure shows the name: it may be a person's.
    #[test]
    fn it_is_the_one_in_the_settings() {
        let mut profiler = Command::new("/usr/sbin/system_profiler");
        let ran = run_within(Duration::from_secs(60), profiler.arg("SPSoftwareDataType"));
        let settings = String::from_utf8(ran.unwrap().stdout).unwrap();
        let mut lines = settings.lines().map(str::trim);
        let line = lines.find_map(|line| line.strip_prefix("Computer Name:"));
        assert!(line.expect("it names the computer").trim() == computer_name().trim());
    }

    #[test]
    fn with_no_name_or_no_answer_in_time_it_is_empty() {
        assert_eq!(sh("echo 'Mac de José'"), "Mac de José\n");
        assert_eq!(sh("echo 'ComputerName: not set'; exit 1"), "");
        assert_eq!(said_by(&mut Command::new("/nowhere/program")), "");
        let since = Instant::now();
        assert_eq!(sh("sleep 5; echo tarde"), "");
        assert!(since.elapsed() < Duration::from_secs(4));
    }
}
