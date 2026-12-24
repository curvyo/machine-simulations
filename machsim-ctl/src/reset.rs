//! `machsim-ctl reset`: the run behind the control socket starts again from its scenario while the senders stay connected
//! (spec kthx part C, ADR kjrm decision 8).

use std::path::{Path, PathBuf};
use std::sync::mpsc::Sender;

use anyhow::{Context, Result, bail};

use machsim_core::dump::Reason;
use machsim_firmware_io::Simulator;

use crate::args::{Controller, Run};
use crate::dump::Dumper;
use crate::plan::{Plan, plan_of};
use crate::scenario_apply;
use crate::{IDLE_WAIT, grblhal_config, parts_of, setup_error};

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

/// Carries out a `reset` of the control socket and answers it. A scenario that cannot be used is refused before anything
/// is stopped; a firmware that does not come up again ends the run with that error (the old one is gone by then).
pub fn serve(
    current: &mut Run,
    (simulator, dumper): (&mut Simulator, &Dumper),
    events: &std::path::Path,
    request: &Request,
) -> Result<()> {
    let say = |text: String| drop(request.answer.send(text));
    let failure = |message: String| serde_json::json!({ "error": message }).to_string();
    let (next, plan) = match prepare(current, request.scenario.as_deref()) {
        Ok(prepared) => prepared,
        Err(error) => {
            say(failure(format!("{error:#}")));
            return Ok(());
        }
    };
    match restart(current, (simulator, dumper), (&next, &plan), events) {
        Ok(()) => {
            *current = next;
            say(serde_json::json!({ "reset": "ok" }).to_string());
            Ok(())
        }
        Err(error) => {
            say(failure(format!("{error:#}")));
            Err(error)
        }
    }
}

/// The reset itself: the run that ends is let finish and dumped (`--dump`, reason `reset`), the firmware is replaced, and
/// the dump follows the new scenario.
fn restart(
    run: &Run,
    (simulator, dumper): (&mut Simulator, &Dumper),
    (next, plan): (&Run, &Plan),
    events: &std::path::Path,
) -> Result<()> {
    // A move that is still on is waited for (the planner's last block may not have started either).
    let _idle = simulator.wait_idle_while_moving(IDLE_WAIT);
    if let Some(path) = &run.dump {
        let text = dumper.dump(Reason::Reset)?.to_pretty();
        std::fs::write(path, text)
            .with_context(|| format!("cannot write the dump {}", path.display()))?;
    }
    let config = grblhal_config(next, plan, events, None)?;
    simulator
        .restart(&config, plan.faults.clone())
        .map_err(|error| setup_error(next, plan, error.into()))?;
    dumper.retarget(parts_of(plan));
    dumper.seed()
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
