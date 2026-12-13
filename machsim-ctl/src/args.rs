//! The command line of `machsim-ctl run`.

use std::path::PathBuf;

/// What `machsim-ctl run` was asked to do.
/// The firmware to run.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Controller {
    Grblhal,
    Linuxcnc,
    Fluidnc,
}

#[derive(Debug)]
pub struct Run {
    pub controller: Controller,
    pub gcode: Option<PathBuf>,
    pub events: PathBuf,
    pub tcp: Option<u16>,
    pub pty: bool,
    pub firmware: Option<PathBuf>,
    /// Where to keep FluidNC's raw tap file (`--tap`), for recording fixtures.
    pub tap: Option<PathBuf>,
    pub speed: f64,
    pub setup: Vec<String>,
    pub exit_when_idle: bool,
    pub idle_gap: f64,
    pub rebased: Option<PathBuf>,
    /// The configuration folder (`--config`).
    pub config: PathBuf,
    /// The machine file stem (`--machine`).
    pub machine: Option<String>,
    /// The tool library file stem (`--tools`).
    pub tools: Option<String>,
    /// The material file stem (`--material`).
    pub material: Option<String>,
}

pub const USAGE: &str = "usage: machsim-ctl run --events <file> [--tcp <port>] [--pty] [--controller grblhal|linuxcnc|fluidnc] [--gcode <file>] [--firmware <path>] [--tap <file>] [--speed <factor>] \
[--setup <line>]... [--exit-when-idle] [--idle-gap <seconds>] [--rebased <file>] \
[--config <dir>] [--machine <name>] [--tools <name>] [--material <name>]";

/// Parses the arguments after the program name.
pub fn parse(args: impl Iterator<Item = String>) -> Result<Run, String> {
    let mut args = args;
    if args.next().as_deref() != Some("run") {
        return Err(USAGE.to_owned());
    }
    let mut run = Run {
        controller: Controller::Grblhal,
        gcode: None,
        events: PathBuf::new(),
        tcp: None,
        pty: false,
        firmware: None,
        tap: None,
        speed: 0.0,
        setup: Vec::new(),
        exit_when_idle: false,
        idle_gap: 1.0,
        rebased: None,
        config: PathBuf::from("config"),
        machine: None,
        tools: None,
        material: None,
    };
    let mut have_events = false;
    let mut speed_given = false;
    while let Some(flag) = args.next() {
        let mut value = |name: &str| args.next().ok_or_else(|| format!("{name} needs a value"));
        match flag.as_str() {
            "--events" => {
                run.events = PathBuf::from(value("--events")?);
                have_events = true;
            }
            "--tcp" => run.tcp = Some(number(&value("--tcp")?, "--tcp")?),
            "--pty" => run.pty = true,
            "--controller" => run.controller = controller_named(&value("--controller")?)?,
            "--gcode" => run.gcode = Some(PathBuf::from(value("--gcode")?)),
            "--firmware" => run.firmware = Some(PathBuf::from(value("--firmware")?)),
            "--tap" => run.tap = Some(PathBuf::from(value("--tap")?)),
            "--speed" => {
                run.speed = non_negative(&value("--speed")?, "--speed")?;
                speed_given = true;
            }
            "--setup" => run.setup.push(value("--setup")?),
            "--exit-when-idle" => run.exit_when_idle = true,
            "--idle-gap" => run.idle_gap = non_negative(&value("--idle-gap")?, "--idle-gap")?,
            "--rebased" => run.rebased = Some(PathBuf::from(value("--rebased")?)),
            "--config" => run.config = PathBuf::from(value("--config")?),
            "--machine" => run.machine = Some(value("--machine")?),
            "--tools" => run.tools = Some(value("--tools")?),
            "--material" => run.material = Some(value("--material")?),
            other => return Err(format!("unknown argument `{other}`; {USAGE}")),
        }
    }
    check(&run, have_events, speed_given)?;
    if run.tcp.is_none() && (!run.pty || run.gcode.is_some()) {
        run.tcp = Some(0);
    }
    Ok(run)
}

/// The controller a `--controller` value names.
fn controller_named(text: &str) -> Result<Controller, String> {
    match text {
        "grblhal" => Ok(Controller::Grblhal),
        "linuxcnc" => Ok(Controller::Linuxcnc),
        "fluidnc" => Ok(Controller::Fluidnc),
        other => Err(format!(
            "--controller `{other}` is not one of grblhal, linuxcnc, fluidnc"
        )),
    }
}

/// Refuses the flag combinations that cannot run together.
fn check(run: &Run, have_events: bool, speed_given: bool) -> Result<(), String> {
    if !have_events {
        return Err(format!("--events is required; {USAGE}"));
    }
    if run.controller == Controller::Linuxcnc {
        if run.pty {
            return Err(
                "--pty cannot be used with --controller linuxcnc: it has no serial protocol"
                    .to_owned(),
            );
        }
        if speed_given && (run.speed - 1.0).abs() > f64::EPSILON {
            return Err(
                "--speed must be 1 with --controller linuxcnc: LinuxCNC runs in real time only"
                    .to_owned(),
            );
        }
    }
    if run.controller == Controller::Fluidnc && speed_given && run.speed != 0.0 {
        return Err(
            "--speed must be 0 with --controller fluidnc: FluidNC runs on a simulated clock and has no real-time pacing"
                .to_owned(),
        );
    }
    if run.tap.is_some() && run.controller != Controller::Fluidnc {
        return Err("--tap needs --controller fluidnc".to_owned());
    }
    Ok(())
}

fn number(text: &str, name: &str) -> Result<u16, String> {
    text.parse()
        .map_err(|_| format!("{name} `{text}` is not a port"))
}

fn non_negative(text: &str, name: &str) -> Result<f64, String> {
    match text.parse::<f64>() {
        Ok(value) if value.is_finite() && value >= 0.0 => Ok(value),
        _ => Err(format!("{name} `{text}` is not a number of 0 or more")),
    }
}
