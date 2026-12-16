//! The command line of `machsim-server`.

use std::path::PathBuf;

use machsim_core::open::no_sender_reason;
use machsim_core::stock::{StockBox, Tool};
use machsim_core::stream::{
    ConfigNames, ControllerId, Pace, PaceKind, RunInfo, SenderRequest, Source,
};
use machsim_core::{Degrees, Mm, ToolNumber};

use crate::setup::Request;

/// The configuration folder when `--config` is not given.
const DEFAULT_CONFIG: &str = "config";

/// Which firmware a live run uses.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Controller {
    /// The grblHAL simulator.
    Grblhal,
    /// LinuxCNC in sim mode (spec td2h).
    Linuxcnc,
    /// FluidNC's POSIX build (spec 08pf).
    Fluidnc,
    /// g2core's host simulator, batch only (spec avqf).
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

/// Where the run comes from.
#[derive(Debug, PartialEq)]
pub enum Input {
    /// A recorded event file, plain or `.gz`.
    Events(PathBuf),
    /// A G-code file sent to a live firmware.
    Live {
        /// The firmware.
        controller: Controller,
        /// The program.
        gcode: PathBuf,
        /// The simulator binary, default per `machsim_firmware_io::locate`.
        firmware: Option<PathBuf>,
        /// The firmware's time factor (`-t`): 1 real time, 0 as fast as possible.
        speed: f64,
    },
    /// No run: the server waits for `Open` (spec s9ke part B).
    Idle,
    /// A firmware that an outside sender drives through the sender ports (spec 2vw2).
    Sender {
        /// The firmware (grblHAL or FluidNC).
        controller: Controller,
        /// The simulator binary, default per `machsim_firmware_io::locate`.
        firmware: Option<PathBuf>,
        /// The firmware's time factor (`-t`).
        speed: f64,
        /// Where the sender connects.
        ports: SenderPorts,
    },
}

/// The sender ports of the sender source (spec 2vw2).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SenderPorts {
    /// The TCP address, already checked against the loopback rule.
    pub tcp: Option<std::net::SocketAddr>,
    /// A pty as well.
    pub pty: bool,
}

/// What `machsim-server` was asked to do.
#[derive(Debug, PartialEq)]
pub struct Args {
    pub input: Input,
    pub socket: Option<PathBuf>,
    /// Stop as on SIGTERM when stdin reaches end of file (the app that started this server holds the other end).
    pub exit_on_stdin_eof: bool,
    /// The configuration files and the flags over them.
    pub request: Request,
}

pub const USAGE: &str = "usage: machsim-server [--events <file> | --live --gcode <file> [--controller grblhal|linuxcnc|fluidnc|g2core] [--firmware <path>] [--speed <factor>] | --live [--sender] [--tcp <port|addr:port>] [--pty] [--open-to-network] [--controller grblhal|fluidnc] [--firmware <path>] [--speed <factor>]] \
[--socket <path>] [--exit-on-stdin-eof] [--config <dir>] [--job <name>] [--machine <name>] [--tools <name>] [--material <name>] \
[--stock <x0>,<y0>,<x1>,<y1>,<thickness> | --no-stock] [--cell <mm>] \
[--tool <n>=flat:<d> | <n>=ball:<d> | <n>=v:<d>:<angle>]...";

/// Parses the arguments after the program name.
pub fn parse(args: impl Iterator<Item = String>) -> Result<Args, String> {
    let mut args = args;
    let (mut events, mut live, mut gcode, mut firmware) = (None, false, None, None);
    let (mut sender, mut tcp_text, mut pty, mut open_to_network) = (false, None, false, false);
    let (mut socket, mut speed, mut speed_given) = (None, 1.0, false);
    let (mut events_text, mut gcode_text) = (None, None);
    let mut exit_on_stdin_eof = false;
    let mut controller = Controller::Grblhal;
    let (mut stock, mut cell, mut no_stock) = (None, None, false);
    let mut tools = Vec::new();
    let (mut dir, mut names) = (PathBuf::from(DEFAULT_CONFIG), ConfigNames::default());
    while let Some(flag) = args.next() {
        let mut value = |name: &str| args.next().ok_or_else(|| format!("{name} needs a value"));
        match flag.as_str() {
            "--events" => {
                let text = value("--events")?;
                events = Some(PathBuf::from(&text));
                events_text = Some(text);
            }
            "--live" => live = true,
            "--sender" => sender = true,
            "--tcp" => tcp_text = Some(value("--tcp")?),
            "--pty" => pty = true,
            "--open-to-network" => open_to_network = true,
            "--gcode" => {
                let text = value("--gcode")?;
                gcode = Some(PathBuf::from(&text));
                gcode_text = Some(text);
            }
            "--firmware" => firmware = Some(PathBuf::from(value("--firmware")?)),
            "--socket" => socket = Some(PathBuf::from(value("--socket")?)),
            "--exit-on-stdin-eof" => exit_on_stdin_eof = true,
            "--controller" => controller = controller_named(&value("--controller")?)?,
            "--speed" => {
                speed_given = true;
                speed = speed_factor(&value("--speed")?)?;
            }
            "--config" => dir = PathBuf::from(value("--config")?),
            "--machine" => names.machine = Some(value("--machine")?),
            "--tools" => names.tools = Some(value("--tools")?),
            "--material" => names.material = Some(value("--material")?),
            "--job" => names.job = Some(value("--job")?),
            "--stock" => stock = Some(stock_box(&value("--stock")?)?),
            "--cell" => cell = Some(Mm(millimetres(&value("--cell")?)?)),
            "--no-stock" => no_stock = true,
            "--tool" => tools.push(tool(&value("--tool")?)?),
            other => return Err(format!("unknown argument `{other}`; {USAGE}")),
        }
    }
    let speed = fixed_speed(controller, speed, speed_given)?;
    let wants_sender = sender || tcp_text.is_some() || pty;
    let sender_request = wants_sender.then(|| SenderRequest {
        tcp: tcp_text.clone(),
        pty,
        open_to_network,
    });
    let firmware_flag = firmware.clone().map(|path| (controller, path));
    let ports = sender_ports(
        (sender, tcp_text.as_deref(), pty, open_to_network),
        (events.is_some(), gcode.is_some()),
    )?;
    let input = if wants_sender || (live && gcode.is_none() && events.is_none()) {
        sender_input(controller, firmware, speed, ports)?
    } else {
        input(events, live, gcode, controller, firmware, speed)?
    };
    let run = run_info(
        &input,
        sender_request,
        events_text.as_deref(),
        gcode_text.as_deref(),
    );
    if controller == Controller::Linuxcnc && speed_given && (speed - 1.0).abs() > f64::EPSILON {
        return Err(
            "--speed must be 1 with --controller linuxcnc: LinuxCNC runs in real time only"
                .to_owned(),
        );
    }
    if no_stock && (stock.is_some() || cell.is_some()) {
        return Err("--no-stock excludes --stock and --cell".to_owned());
    }
    Ok(Args {
        input,
        socket,
        exit_on_stdin_eof,
        request: Request {
            dir,
            names,
            stock,
            cell,
            no_stock,
            tools,
            job: None,
            saved: None,
            run,
            firmware: firmware_flag,
        },
    })
}

/// The time factor of a controller that has no real-time pacing (FluidNC and g2core run on a simulated clock): 0, and a
/// `--speed` that asks for another one is an error.
fn fixed_speed(controller: Controller, speed: f64, speed_given: bool) -> Result<f64, String> {
    if ControllerId::from(controller).pace() != PaceKind::FastOnly {
        return Ok(speed);
    }
    let name = controller.name();
    if speed_given && speed != 0.0 {
        return Err(format!(
            "--speed must be 0 with --controller {name}: {name} runs on a simulated clock and has no real-time pacing"
        ));
    }
    Ok(speed_for(controller, Pace::Fast))
}

/// What `Hello.run` says for the run the flags name; `None` for the idle server.
fn run_info(
    input: &Input,
    sender: Option<SenderRequest>,
    events: Option<&str>,
    gcode: Option<&str>,
) -> Option<RunInfo> {
    let pace = |speed: f64| {
        if speed == 0.0 {
            Pace::Fast
        } else {
            Pace::RealTime
        }
    };
    match input {
        Input::Idle => None,
        Input::Events(_) => Some(RunInfo {
            source: Source::Recorded,
            controller: None,
            program: None,
            recording: events.map(str::to_owned),
            pace: Pace::RealTime,
            sender: None,
        }),
        Input::Live {
            controller, speed, ..
        } => Some(RunInfo {
            source: Source::Live,
            controller: Some((*controller).into()),
            program: gcode.map(str::to_owned),
            recording: None,
            pace: pace(*speed),
            sender: None,
        }),
        Input::Sender {
            controller, speed, ..
        } => Some(RunInfo {
            source: Source::Live,
            controller: Some((*controller).into()),
            program: None,
            recording: None,
            pace: pace(*speed),
            sender,
        }),
    }
}

/// The sender flags: the ports they name. `--tcp` and `--pty` and `--sender` exclude a program and a recording; without
/// `--tcp` and `--pty` the TCP port is `127.0.0.1` with a free port, with `--pty` alone there is no TCP port.
fn sender_ports(
    (sender, tcp_text, pty, open_to_network): (bool, Option<&str>, bool, bool),
    (events, gcode): (bool, bool),
) -> Result<SenderPorts, String> {
    let named = [
        ("--sender", sender),
        ("--tcp", tcp_text.is_some()),
        ("--pty", pty),
        ("--open-to-network", open_to_network),
    ];
    for (flag, given) in named {
        if given && gcode {
            return Err(format!(
                "{flag} cannot be used with --gcode: the sender source has no program of its own"
            ));
        }
        if given && events {
            return Err(format!(
                "{flag} cannot be used with --events: a recorded run has no sender"
            ));
        }
    }
    let tcp =
        tcp_address(tcp_text, pty, open_to_network).map_err(|error| format!("--tcp {error}"))?;
    Ok(SenderPorts { tcp, pty })
}

/// The TCP address of the sender ports for a text (`--tcp`, or the `tcp` of an `Open`): the checked address, none with a
/// pty alone, else `127.0.0.1` with a free port. The one rule of the flags and of `Open`.
///
/// # Errors
/// The text is no address, or not a loopback one without `open_to_network`.
pub(crate) fn tcp_address(
    text: Option<&str>,
    pty: bool,
    open_to_network: bool,
) -> Result<Option<std::net::SocketAddr>, machsim_firmware_io::Error> {
    match text {
        Some(text) => machsim_firmware_io::checked_address(text, open_to_network).map(Some),
        None if pty => Ok(None),
        None => Ok(Some(std::net::SocketAddr::from((
            std::net::Ipv4Addr::LOCALHOST,
            0,
        )))),
    }
}

/// The time factor a controller runs with for a pace: real time only where the controller has it and the pace asks for it.
pub(crate) fn speed_for(controller: Controller, pace: Pace) -> f64 {
    match ControllerId::from(controller).pace() {
        PaceKind::Free if pace == Pace::RealTime => 1.0,
        PaceKind::RealTimeOnly => 1.0,
        PaceKind::Free | PaceKind::FastOnly => 0.0,
    }
}

/// The sender source; LinuxCNC and g2core have none.
fn sender_input(
    controller: Controller,
    firmware: Option<PathBuf>,
    speed: f64,
    ports: SenderPorts,
) -> Result<Input, String> {
    match controller {
        Controller::Linuxcnc | Controller::G2core => {
            // invariant: both are controllers without a sender, the core names why
            Err(no_sender_reason(controller.into())
                .unwrap_or_default()
                .to_owned())
        }
        Controller::Grblhal | Controller::Fluidnc => Ok(Input::Sender {
            controller,
            firmware,
            speed,
            ports,
        }),
    }
}

/// A `--speed` value: a number of 0 or more.
fn speed_factor(text: &str) -> Result<f64, String> {
    match text.parse::<f64>() {
        Ok(speed) if speed.is_finite() && speed >= 0.0 => Ok(speed),
        _ => Err(format!("--speed `{text}` is not a number of 0 or more")),
    }
}

/// A `--cell` value: a number of millimetres.
fn millimetres(text: &str) -> Result<f64, String> {
    text.parse::<f64>()
        .map_err(|_| format!("--cell `{text}` is not a number"))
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

/// The input the flags name: a recorded file or a live run, never both.
fn input(
    events: Option<PathBuf>,
    live: bool,
    gcode: Option<PathBuf>,
    controller: Controller,
    firmware: Option<PathBuf>,
    speed: f64,
) -> Result<Input, String> {
    Ok(match (events, live, gcode) {
        (Some(events), false, None) => Input::Events(events),
        (None, true, Some(gcode)) => Input::Live {
            controller,
            gcode,
            firmware,
            speed,
        },
        (None, true, None) => return Err(format!("--live needs --gcode; {USAGE}")),
        (None, false, None) => Input::Idle,
        (None, false, Some(_)) => return Err(format!("--gcode needs --live; {USAGE}")),
        _ => return Err(format!("--events and --live exclude each other; {USAGE}")),
    })
}

/// `<x0>,<y0>,<x1>,<y1>,<thickness>`: the box in machine coordinates with its top at Z 0.
fn stock_box(text: &str) -> Result<StockBox, String> {
    let numbers: Vec<f64> = text
        .split(',')
        .map(|part| part.trim().parse::<f64>())
        .collect::<Result<_, _>>()
        .map_err(|_| format!("--stock `{text}`: needs five numbers x0,y0,x1,y1,thickness"))?;
    let [x0, y0, x1, y1, thickness] = numbers[..] else {
        return Err(format!(
            "--stock `{text}`: needs five numbers x0,y0,x1,y1,thickness"
        ));
    };
    Ok(StockBox {
        x0: Mm(x0),
        y0: Mm(y0),
        x1: Mm(x1),
        y1: Mm(y1),
        top_z: Mm(0.0),
        bottom_z: Mm(-thickness),
    })
}

/// `<n>=flat:<d>`, `<n>=ball:<d>` or `<n>=v:<d>:<angle>`.
fn tool(text: &str) -> Result<(ToolNumber, Tool), String> {
    let bad = |why: &str| format!("--tool `{text}`: {why}");
    let (number, shape) = text
        .split_once('=')
        .ok_or_else(|| bad("expected <n>=flat:<d>, <n>=ball:<d> or <n>=v:<d>:<angle>"))?;
    let number = number
        .trim()
        .parse::<u32>()
        .map_err(|_| bad("the tool number is not a whole number"))?;
    let parts: Vec<&str> = shape.split(':').collect();
    let real = |part: &str, what: &str| {
        part.trim()
            .parse::<f64>()
            .map_err(|_| bad(&format!("the {what} `{part}` is not a number")))
    };
    let tool = match parts[..] {
        ["flat", d] => Tool::flat(Mm(real(d, "diameter")?)),
        ["ball", d] => Tool::ball(Mm(real(d, "diameter")?)),
        ["v", d, angle] => Tool::v(Mm(real(d, "diameter")?), Degrees(real(angle, "angle")?)),
        _ => return Err(bad("the kind is flat:<d>, ball:<d> or v:<d>:<angle>")),
    }
    .map_err(|error| bad(&error.to_string()))?;
    Ok((ToolNumber(number), tool))
}
