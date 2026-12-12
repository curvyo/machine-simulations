//! Reaping of test child processes together with everything they started, also when a test panics.
//!
//! Included by the integration tests of several crates with `#[path = "..."] mod reap;`. The children stay in the
//! process group of the test, so nextest's own timeout kill still reaches them; this module covers the grandchildren
//! (the firmware under a server or a command) that a plain `Child::kill` leaves behind.

#![allow(dead_code)]

use std::process::{Child, Command};
use std::time::{Duration, Instant};

/// All descendants of `pid` (children, grandchildren, ...), found with `pgrep -P`.
pub fn descendants(pid: u32) -> Vec<u32> {
    let mut found = Vec::new();
    let mut queue = vec![pid];
    while let Some(parent) = queue.pop() {
        let Ok(output) = Command::new("pgrep")
            .args(["-P", &parent.to_string()])
            .output()
        else {
            continue;
        };
        for child in String::from_utf8_lossy(&output.stdout)
            .split_whitespace()
            .filter_map(|word| word.parse::<u32>().ok())
        {
            found.push(child);
            queue.push(child);
        }
    }
    found
}

/// SIGKILL to each pid; a pid that is already gone is not an error.
pub fn kill_all(pids: &[u32]) {
    if pids.is_empty() {
        return;
    }
    let mut command = Command::new("kill");
    command.arg("-KILL").arg("--");
    for pid in pids {
        command.arg(pid.to_string());
    }
    drop(command.output());
}

/// Kills `child` and every process it started, and reaps it. The tree is read first: once the parent is dead its
/// children belong to init and can no longer be found.
pub fn kill_tree(child: &mut Child) {
    let tree = descendants(child.id());
    drop(child.kill());
    drop(child.wait());
    kill_all(&tree);
}

/// SIGTERM first, so that a server stops its own firmware, then `kill_tree` for whatever is left after `grace`.
pub fn stop_tree(child: &mut Child, grace: Duration) {
    let tree = descendants(child.id());
    if child.try_wait().ok().flatten().is_none() {
        drop(
            Command::new("kill")
                .arg("-TERM")
                .arg(child.id().to_string())
                .status(),
        );
        let end = Instant::now() + grace;
        while child.try_wait().ok().flatten().is_none() && Instant::now() < end {
            std::thread::sleep(Duration::from_millis(20));
        }
    }
    drop(child.kill());
    drop(child.wait());
    kill_all(&tree);
}

/// A child that is stopped with its whole tree when dropped, also while a test unwinds.
pub struct Reaped(pub Child);

impl Drop for Reaped {
    fn drop(&mut self) {
        stop_tree(&mut self.0, Duration::from_secs(10));
    }
}
