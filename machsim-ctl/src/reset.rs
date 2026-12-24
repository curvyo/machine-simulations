//! `machsim-ctl reset`: the run behind the control socket starts again from its scenario while the senders stay connected
//! (spec kthx part C, ADR kjrm decision 8).

use std::path::{Path, PathBuf};
use std::sync::mpsc::Sender;

use anyhow::{Result, bail};

use crate::args::{Controller, Run};
use crate::plan::{Plan, plan_of};
use crate::scenario_apply;

/// A `reset` the control socket received, for the main loop to carry out: the main loop owns the simulator.
pub struct Request {
    /// The scenario to start from; the run's own when `None`.
    pub scenario: Option<PathBuf>,
    /// Where the one-line JSON answer goes.
    pub answer: Sender<String>,
}

/// The command `reset` or `reset <scenario file>`.
#[derive(Debug, PartialEq, Eq)]
pub struct Command {
    /// The scenario named, if any.
    pub scenario: Option<PathBuf>,
}

/// The reset the command line asks for; `None` when it is another command.
pub fn parse(command: &str) -> Option<Command> {
    if command == "reset" {
        return Some(Command { scenario: None });
    }
    let path = command.strip_prefix("reset ")?.trim();
    Some(Command {
        scenario: (!path.is_empty()).then(|| PathBuf::from(path)),
    })
}

/// The run and the plan a reset starts from, read and checked before anything is stopped: the scenario of the request (or
/// the run's own, read again) laid under the run's flags. An error leaves the running firmware as it is.
///
/// # Errors
/// The scenario cannot be read or has an error (`<file>:<line>:<column>: <message>`), names another controller or a
/// program, or its settings cannot be planned.
pub fn prepare(run: &Run, scenario: Option<&Path>) -> Result<(Run, Plan)> {
    let mut next = run.clone();
    if let Some(path) = scenario {
        next.scenario = Some(std::path::absolute(path)?);
    }
    let applied = scenario_apply::apply(&next)?;
    if applied.controller != Controller::Grblhal {
        bail!(
            "reset keeps the controller grblhal; the scenario names {}",
            applied.controller.name()
        );
    }
    if applied.gcode.is_some() && run.gcode.is_none() {
        bail!("reset starts a run that waits for senders; the scenario names a program");
    }
    // The sender ports stay as they are: a scenario cannot move them.
    let mut kept = applied;
    kept.tcp = run.tcp;
    kept.pty = run.pty;
    kept.open_to_network = run.open_to_network;
    let plan = plan_of(&kept)?;
    Ok((kept, plan))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_command_is_reset_with_an_optional_path() {
        let bare = Some(Command { scenario: None });
        assert_eq!(parse("reset"), bare);
        assert_eq!(
            parse("reset /tmp/a b.toml"),
            Some(Command {
                scenario: Some(PathBuf::from("/tmp/a b.toml"))
            })
        );
        assert_eq!(parse("reset "), bare);
        assert_eq!(parse("dump"), None);
        assert_eq!(parse("resetx"), None);
    }
}
