//! `machsim-ctl reset`: the run behind the control socket starts again from its scenario while the senders stay connected
//! (spec kthx part C, ADR kjrm decision 8).

use std::path::PathBuf;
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

/// The reset the command line asks for; `None` when it is another command, the reason when the command is a reset the run
/// refuses: a scenario name with a control character (a line break would be the start of another command on the wire, and no
/// file name is meant to hold one) is not opened. `machsim-ctl` never sends one; a hand-written client can.
pub fn parse(command: &str) -> Option<Result<Command, String>> {
    if command == "reset" {
        return Some(Ok(Command { scenario: None }));
    }
    let path = command.strip_prefix("reset ")?.trim();
    if let Some(bad) = path.chars().find(|c| c.is_control()) {
        return Some(Err(format!(
            "the scenario name `{}` has a control character ({}); the control socket takes plain names",
            path.escape_debug(),
            bad.escape_debug()
        )));
    }
    Some(Ok(Command {
        scenario: (!path.is_empty()).then(|| PathBuf::from(path)),
    }))
}

/// The run and the plan a reset starts from, read and checked before anything is stopped: the scenario of the request (or
/// the run's own, read again) laid under the flags as they were typed (`base`: the values of an earlier scenario are no
/// flags), the sender ports of `running`. An error leaves the running firmware as it is.
///
/// # Errors
/// The scenario cannot be read or has an error (`<file>:<line>:<column>: <message>`), names another controller or a
/// program, or its settings cannot be planned.
pub fn prepare(base: &Run, running: &Run) -> Result<(Run, Plan)> {
    let applied = scenario_apply::apply(base)?;
    if applied.controller != Controller::Grblhal {
        bail!(
            "reset keeps the controller grblhal; the scenario names {}",
            applied.controller.name()
        );
    }
    if applied.gcode.is_some() && base.gcode.is_none() {
        bail!("reset starts a run that waits for senders; the scenario names a program");
    }
    // The sender ports stay as they are (`running` is the run as it started): a scenario cannot move them.
    let mut kept = applied;
    kept.tcp = running.tcp;
    kept.pty = running.pty;
    kept.open_to_network = running.open_to_network;
    let plan = plan_of(&kept)?;
    Ok((kept, plan))
}

/// Carries out a `reset` of the control socket and answers it. A scenario that cannot be used is refused before anything
/// is stopped; a firmware that does not come up again ends the run with that error (the old one is gone by then).
pub fn serve(
    (current, running): (&mut Run, &Run),
    (simulator, dumper): (&mut Simulator, &Dumper),
    events: &std::path::Path,
    request: &Request,
) -> Result<()> {
    let say = |text: String| drop(request.answer.send(text));
    let failure = |message: String| serde_json::json!({ "error": message }).to_string();
    // `current` is the flags as typed, with the scenario of the run; a scenario of the request replaces it.
    let mut base = current.clone();
    if let Some(path) = &request.scenario {
        match std::path::absolute(path) {
            Ok(path) => base.scenario = Some(path),
            Err(error) => {
                say(failure(format!("{}: {error}", path.display())));
                return Ok(());
            }
        }
    }
    let (next, plan) = match prepare(&base, running) {
        Ok(prepared) => prepared,
        Err(error) => {
            say(failure(format!("{error:#}")));
            return Ok(());
        }
    };
    match restart(current, (simulator, dumper), (&next, &plan), events) {
        Ok(()) => {
            *current = base;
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
        let bare = Some(Ok(Command { scenario: None }));
        assert_eq!(parse("reset"), bare);
        assert_eq!(
            parse("reset /tmp/a b.toml"),
            Some(Ok(Command {
                scenario: Some(PathBuf::from("/tmp/a b.toml"))
            }))
        );
        assert_eq!(parse("reset "), bare);
        assert_eq!(parse("dump"), None);
        assert_eq!(parse("resetx"), None);
    }

    /// A hand-written client (same user, socket 0600) can send what `machsim-ctl` refuses: the run refuses it as well.
    #[test]
    fn a_name_with_a_control_character_is_refused_not_opened() {
        for name in [
            "/a\r/b.toml",
            "/a\u{0}b.toml",
            "/a\tb.toml",
            "/a\u{1b}[2J.toml",
            "/a\nreset /b.toml",
            "/a\u{85}b.toml",
        ] {
            let Some(Err(reason)) = parse(&format!("reset {name}")) else {
                panic!("{name:?} was not refused");
            };
            assert!(reason.contains("control character"), "{reason}");
            assert!(
                !reason.contains('\r') && !reason.contains('\n'),
                "one line: {reason:?}"
            );
        }
        // Blanks inside a name and other text are names.
        assert!(matches!(parse("reset /a b/ü.toml"), Some(Ok(_))));
    }

    /// Review finding: the values of the first scenario were laid under the second one as if they were flags.
    #[test]
    fn the_other_scenarios_machine_and_speed_replace_the_first_ones() {
        let dir = std::env::temp_dir().join(format!("machsim-reset-unit-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let (a, b) = (dir.join("a.toml"), dir.join("b.toml"));
        std::fs::write(
            &a,
            "format_version = 1\nmachine = \"hobby-router\"\nspeed = 1\n",
        )
        .unwrap();
        std::fs::write(
            &b,
            "format_version = 1\nmachine = \"volksfraese-vf1\"\nspeed = 4\n",
        )
        .unwrap();
        let config = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../config");
        let typed = |scenario: &std::path::Path| {
            let args = [
                "run",
                "--config",
                config.to_str().unwrap(),
                "--events",
                "e.txt",
                "--scenario",
                scenario.to_str().unwrap(),
            ];
            match crate::args::parse(args.iter().map(ToString::to_string)) {
                Ok(crate::args::Command::Run(run)) => *run,
                _ => panic!("not a run"),
            }
        };
        let first = typed(&a);
        let (running, _) = prepare(&first, &first).unwrap();
        assert_eq!(running.machine.as_deref(), Some("hobby-router"));
        // The run keeps the flags as typed; the request names the other file.
        let mut base = first.clone();
        base.scenario = Some(b.clone());
        let (next, _) = prepare(&base, &running).unwrap();
        assert_eq!(next.machine.as_deref(), Some("volksfraese-vf1"));
        assert!((next.speed - 4.0).abs() < 1e-9, "speed {}", next.speed);
        assert!(
            first.machine.is_none(),
            "the flags as typed stay without a machine"
        );
        drop(std::fs::remove_dir_all(&dir));
    }
}
