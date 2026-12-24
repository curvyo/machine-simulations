//! The command line of `machsim-ctl run` and `machsim-ctl dump`.

use std::path::PathBuf;

/// What `machsim-ctl run` was asked to do.
/// The firmware to run.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Controller {
    Grblhal,
    Linuxcnc,
    Fluidnc,
    G2core,
}

impl Controller {
    /// The word of `--controller`.
    pub fn name(self) -> &'static str {
        match self {
            Controller::Grblhal => "grblhal",
            Controller::Linuxcnc => "linuxcnc",
            Controller::Fluidnc => "fluidnc",
            Controller::G2core => "g2core",
        }
    }
}

/// The flags that have a default, as given (spec 2vw2 part C): the scenario file fills in what no flag said.
#[derive(Clone, Debug, Default)]
pub struct Given {
    /// `--print-scenario`: write the effective setup and exit.
    pub print_scenario: bool,
    /// `--config`.
    pub config: Option<String>,
    /// `--controller`.
    pub controller: Option<Controller>,
    /// `--speed`.
    pub speed: Option<f64>,
    /// `--tcp` as typed.
    pub tcp: Option<String>,
}

impl From<Controller> for machsim_core::stream::ControllerId {
    fn from(controller: Controller) -> Self {
        match controller {
            Controller::Grblhal => Self::Grblhal,
            Controller::Linuxcnc => Self::Linuxcnc,
            Controller::Fluidnc => Self::Fluidnc,
            Controller::G2core => Self::G2core,
        }
    }
}

impl From<machsim_core::stream::ControllerId> for Controller {
    fn from(id: machsim_core::stream::ControllerId) -> Self {
        use machsim_core::stream::ControllerId;
        match id {
            ControllerId::Grblhal => Self::Grblhal,
            ControllerId::Linuxcnc => Self::Linuxcnc,
            ControllerId::Fluidnc => Self::Fluidnc,
            ControllerId::G2core => Self::G2core,
        }
    }
}

#[derive(Clone, Debug)]
pub struct Run {
    /// The flags the scenario file may fill in.
    pub given: Given,
    pub controller: Controller,
    pub gcode: Option<PathBuf>,
    pub events: PathBuf,
    /// The sender port (`--tcp`, spec 2vw2: `<port>` or `<addr:port>`), checked against the loopback rule.
    pub tcp: Option<std::net::SocketAddr>,
    pub pty: bool,
    /// `--open-to-network`: the sender port may listen on a non-loopback address.
    pub open_to_network: bool,
    pub firmware: Option<PathBuf>,
    /// Where to keep FluidNC's raw tap file (`--tap`), for recording fixtures.
    pub tap: Option<PathBuf>,
    /// Where to keep g2core's raw steps file and recording (`--raw`), for recording fixtures.
    pub raw: Option<PathBuf>,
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
    /// The scenario file (`--scenario`, spec kthx).
    pub scenario: Option<PathBuf>,
    /// Where the state dump is written at the end of the run (`--dump`).
    pub dump: Option<PathBuf>,
    /// The control socket (`--control`).
    pub control: Option<PathBuf>,
}

/// What the command line asks for.
#[derive(Debug)]
pub enum Command {
    /// `machsim-ctl run ...`
    Run(Box<Run>),
    /// `machsim-ctl machines`: list the machine database's machines.
    Machines,
    /// `machsim-ctl dump --control <path>`: print the state dump of a running `machsim-ctl run`.
    Dump {
        /// The socket of the run.
        control: PathBuf,
    },
    /// `machsim-ctl reset --control <path> [--scenario <file>]`: start a running `machsim-ctl run` again (spec kthx part C).
    Reset {
        /// The socket of the run.
        control: PathBuf,
        /// The scenario to start from, as an absolute path; the run's own when `None`.
        scenario: Option<PathBuf>,
    },
}

pub const USAGE: &str = "usage: machsim-ctl run --events <file> [--tcp <port|addr:port>] [--pty] [--open-to-network] [--controller grblhal|linuxcnc|fluidnc|g2core] [--gcode <file>] [--firmware <path>] [--tap <file>] [--raw <dir>] [--speed <factor>] \
[--setup <line>]... [--exit-when-idle] [--idle-gap <seconds>] [--rebased <file>] \
[--config <dir>] [--machine <name>] [--tools <name>] [--material <name>] [--scenario <file>] [--print-scenario] [--dump <file>] [--control <path>]
       machsim-ctl dump --control <path>
       machsim-ctl reset --control <path> [--scenario <file>]
       machsim-ctl machines";

/// Parses the arguments after the program name.
pub fn parse(args: impl Iterator<Item = String>) -> Result<Command, String> {
    let mut args = args;
    match args.next().as_deref() {
        Some("run") => parse_run(args).map(|run| Command::Run(Box::new(run))),
        Some("dump") => parse_dump(args),
        Some("reset") => parse_reset(args),
        Some("machines") => match args.next() {
            None => Ok(Command::Machines),
            Some(other) => Err(format!("unknown argument `{other}`; {USAGE}")),
        },
        _ => Err(USAGE.to_owned()),
    }
}

/// `dump --control <path>`.
fn parse_dump(mut args: impl Iterator<Item = String>) -> Result<Command, String> {
    let mut control = None;
    while let Some(flag) = args.next() {
        match flag.as_str() {
            "--control" => {
                control = Some(PathBuf::from(args.next().ok_or("--control needs a value")?));
            }
            other => return Err(format!("unknown argument `{other}`; {USAGE}")),
        }
    }
    control
        .map(|control| Command::Dump { control })
        .ok_or_else(|| format!("--control is required; {USAGE}"))
}

/// `reset --control <path> [--scenario <file>]`.
fn parse_reset(mut args: impl Iterator<Item = String>) -> Result<Command, String> {
    let (mut control, mut scenario) = (None, None);
    while let Some(flag) = args.next() {
        match flag.as_str() {
            "--control" => {
                control = Some(PathBuf::from(args.next().ok_or("--control needs a value")?));
            }
            "--scenario" => {
                let path = args.next().ok_or("--scenario needs a value")?;
                // The run reads the file from its own working directory: the client's path must mean the same there.
                scenario = Some(
                    std::path::absolute(&path)
                        .map_err(|error| format!("--scenario {path}: {error}"))?,
                );
            }
            other => return Err(format!("unknown argument `{other}`; {USAGE}")),
        }
    }
    control
        .map(|control| Command::Reset { control, scenario })
        .ok_or_else(|| format!("--control is required; {USAGE}"))
}

fn parse_run(mut args: impl Iterator<Item = String>) -> Result<Run, String> {
    let mut run = Run {
        given: Given::default(),
        controller: Controller::Grblhal,
        gcode: None,
        events: PathBuf::new(),
        tcp: None,
        pty: false,
        open_to_network: false,
        firmware: None,
        tap: None,
        raw: None,
        speed: 0.0,
        setup: Vec::new(),
        exit_when_idle: false,
        idle_gap: 1.0,
        rebased: None,
        config: PathBuf::from("config"),
        machine: None,
        tools: None,
        material: None,
        scenario: None,
        dump: None,
        control: None,
    };
    let mut have_events = false;
    let mut speed_given = false;
    let mut tcp_text = None;
    while let Some(flag) = args.next() {
        let mut value = |name: &str| args.next().ok_or_else(|| format!("{name} needs a value"));
        match flag.as_str() {
            "--events" => {
                run.events = PathBuf::from(value("--events")?);
                have_events = true;
            }
            "--tcp" => tcp_text = Some(value("--tcp")?),
            "--print-scenario" => run.given.print_scenario = true,
            "--pty" => run.pty = true,
            "--open-to-network" => run.open_to_network = true,
            "--controller" => {
                run.controller = controller_named(&value("--controller")?)?;
                run.given.controller = Some(run.controller);
            }
            "--gcode" => run.gcode = Some(PathBuf::from(value("--gcode")?)),
            "--firmware" => run.firmware = Some(PathBuf::from(value("--firmware")?)),
            "--tap" => run.tap = Some(PathBuf::from(value("--tap")?)),
            "--raw" => run.raw = Some(PathBuf::from(value("--raw")?)),
            "--speed" => {
                run.speed = non_negative(&value("--speed")?, "--speed")?;
                run.given.speed = Some(run.speed);
                speed_given = true;
            }
            "--setup" => run.setup.push(value("--setup")?),
            "--exit-when-idle" => run.exit_when_idle = true,
            "--idle-gap" => run.idle_gap = non_negative(&value("--idle-gap")?, "--idle-gap")?,
            "--rebased" => run.rebased = Some(PathBuf::from(value("--rebased")?)),
            "--config" => {
                let text = value("--config")?;
                run.config = PathBuf::from(&text);
                run.given.config = Some(text);
            }
            "--machine" => run.machine = Some(value("--machine")?),
            "--tools" => run.tools = Some(value("--tools")?),
            "--material" => run.material = Some(value("--material")?),
            "--scenario" => run.scenario = Some(PathBuf::from(value("--scenario")?)),
            "--dump" => run.dump = Some(PathBuf::from(value("--dump")?)),
            "--control" => run.control = Some(PathBuf::from(value("--control")?)),
            other => return Err(format!("unknown argument `{other}`; {USAGE}")),
        }
    }
    run.given.tcp.clone_from(&tcp_text);
    if let Some(text) = tcp_text {
        // With a scenario file the file may grant `open_to_network`: `scenario_apply` checks the address then.
        let address = machsim_firmware_io::checked_address(
            &text,
            run.open_to_network || run.scenario.is_some(),
        )
        .map_err(|error| format!("--tcp {error}"))?;
        run.tcp = Some(address);
    }
    check(&run, have_events, speed_given)?;
    if run.controller != Controller::G2core
        && run.tcp.is_none()
        && (!run.pty || run.gcode.is_some())
    {
        run.tcp = Some(std::net::SocketAddr::from((
            std::net::Ipv4Addr::LOCALHOST,
            0,
        )));
    }
    Ok(run)
}

/// The controller a `--controller` value names.
fn controller_named(text: &str) -> Result<Controller, String> {
    match text {
        "grblhal" => Ok(Controller::Grblhal),
        "linuxcnc" => Ok(Controller::Linuxcnc),
        "fluidnc" => Ok(Controller::Fluidnc),
        "g2core" => Ok(Controller::G2core),
        other => Err(format!(
            "--controller `{other}` is not one of grblhal, linuxcnc, fluidnc, g2core"
        )),
    }
}

/// The checks again, for the setup the scenario file made of the flags.
///
/// # Errors
/// A combination that cannot run together, as `parse` words it.
pub fn recheck(run: &Run) -> Result<(), String> {
    check(run, true, run.given.speed.is_some())
}

/// Refuses the flag combinations that cannot run together.
fn check(run: &Run, have_events: bool, speed_given: bool) -> Result<(), String> {
    if !have_events && !run.given.print_scenario {
        return Err(format!("--events is required; {USAGE}"));
    }
    if run.controller == Controller::Linuxcnc {
        if run.pty {
            return Err(
                "--pty cannot be used with --controller linuxcnc: it has no serial protocol"
                    .to_owned(),
            );
        }
        if run.open_to_network {
            return Err(
                "--open-to-network cannot be used with --controller linuxcnc: linuxcncrsh listens on 127.0.0.1 only"
                    .to_owned(),
            );
        }
        if let Some(address) = run.tcp
            && address.ip() != std::net::Ipv4Addr::LOCALHOST
        {
            return Err(format!(
                "--tcp {address} cannot be used with --controller linuxcnc: linuxcncrsh listens on 127.0.0.1 only; give a port or 127.0.0.1:<port>"
            ));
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
    check_harness(run)?;
    if run.tap.is_some() && run.controller != Controller::Fluidnc {
        return Err("--tap needs --controller fluidnc".to_owned());
    }
    if run.raw.is_some() && run.controller != Controller::G2core {
        return Err("--raw needs --controller g2core".to_owned());
    }
    if run.controller == Controller::G2core {
        check_g2core(run, speed_given)?;
    }
    Ok(())
}

/// The scenario, the dump and the control socket are grblHAL only (spec kthx, ADR kjrm): the other taps have no fault
/// points and no alarm event.
fn check_harness(run: &Run) -> Result<(), String> {
    if run.controller == Controller::Grblhal {
        return Ok(());
    }
    let name = match run.controller {
        Controller::Linuxcnc => "linuxcnc",
        Controller::Fluidnc => "fluidnc",
        Controller::G2core => "g2core",
        Controller::Grblhal => return Ok(()),
    };
    for (flag, given) in [
        ("--scenario", run.scenario.is_some()),
        ("--dump", run.dump.is_some()),
        ("--control", run.control.is_some()),
    ] {
        if given {
            return Err(format!(
                "{flag} cannot be used with --controller {name}: it is for grblhal only"
            ));
        }
    }
    Ok(())
}

/// g2core runs a file to its end (spec avqf, Frage bmbm default A): no sender can talk to it, and its clock is simulated.
fn check_g2core(run: &Run, speed_given: bool) -> Result<(), String> {
    if run.tcp.is_some() || run.pty {
        return Err("--tcp and --pty cannot be used with --controller g2core: it runs a G-code file to its end (batch only)".to_owned());
    }
    if run.gcode.is_none() {
        return Err("--gcode is required with --controller g2core: it runs a G-code file to its end (batch only)".to_owned());
    }
    if speed_given && run.speed != 0.0 {
        return Err("--speed must be 0 with --controller g2core: g2core runs on a simulated clock and has no real-time pacing".to_owned());
    }
    Ok(())
}

fn non_negative(text: &str, name: &str) -> Result<f64, String> {
    match text.parse::<f64>() {
        Ok(value) if value.is_finite() && value >= 0.0 => Ok(value),
        _ => Err(format!("{name} `{text}` is not a number of 0 or more")),
    }
}
