//! The command line of `machsim-server`.

use std::path::PathBuf;

use machsim_core::config::{EffectiveSender, EffectiveSource, is_bare_name};
use machsim_core::open::no_sender_reason;
use machsim_core::stock::{StockBox, Tool};
use machsim_core::stream::{
    ConfigNames, ControllerId, Pace, PaceKind, RunInfo, SenderRequest, Source,
};
use machsim_core::{Degrees, Mm, ToolNumber};

use crate::scenario_args::{Laid, lay, printed};
use crate::setup::Request;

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
    /// `--print-scenario`: the text of the effective setup; the server then starts nothing.
    pub print: Option<String>,
    /// What `--print-scenario` could not print, one line each, for stderr.
    pub notes: Vec<String>,
    pub socket: Option<PathBuf>,
    /// Stop as on SIGTERM when stdin reaches end of file (the app that started this server holds the other end).
    pub exit_on_stdin_eof: bool,
    /// The configuration files and the flags over them.
    pub request: Request,
}

pub const USAGE: &str = "usage: machsim-server [--events <file> | --live --gcode <file> [--controller grblhal|linuxcnc|fluidnc|g2core] [--firmware <path>] [--speed <factor>] | --live [--sender] [--tcp <port|addr:port>] [--pty] [--open-to-network] [--controller grblhal|fluidnc] [--firmware <path>] [--speed <factor>]] \
[--socket <path>] [--exit-on-stdin-eof] [--config <dir>] [--job <name>] [--machine <name>] [--tools <name>] [--material <name>] \
[--setup <line>]... [--scenario <file>] [--print-scenario] \
[--stock <x0>,<y0>,<x1>,<y1>,<thickness> | --no-stock] [--cell <mm>] \
[--tool <n>=flat:<d> | <n>=ball:<d> | <n>=v:<d>:<angle>]...";

/// The flags as given, before the scenario file and the defaults.
#[derive(Default)]
#[allow(clippy::struct_excessive_bools)]
pub(crate) struct Given {
    pub(crate) events: Option<String>,
    pub(crate) live: bool,
    pub(crate) gcode: Option<String>,
    pub(crate) sender: bool,
    pub(crate) tcp: Option<String>,
    pub(crate) pty: bool,
    pub(crate) open_to_network: bool,
    pub(crate) controller: Option<Controller>,
    pub(crate) speed: Option<f64>,
    pub(crate) config: Option<String>,
    pub(crate) names: ConfigNames,
    pub(crate) setup: Vec<String>,
}

/// What `--scenario` and `--print-scenario` came to, besides the setup itself.
pub(crate) struct Extras {
    stock: Option<StockBox>,
    cell: Option<Mm>,
    no_stock: bool,
    tools: Vec<(ToolNumber, Tool)>,
}

/// Parses the arguments after the program name.
pub fn parse(args: impl Iterator<Item = String>) -> Result<Args, String> {
    let mut args = args;
    let mut given = Given::default();
    let (mut firmware, mut socket, mut exit_on_stdin_eof) = (None, None, false);
    let (mut scenario, mut print) = (None, false);
    let mut extras = Extras {
        stock: None,
        cell: None,
        no_stock: false,
        tools: Vec::new(),
    };
    while let Some(flag) = args.next() {
        let mut value = |name: &str| args.next().ok_or_else(|| format!("{name} needs a value"));
        match flag.as_str() {
            "--events" => given.events = Some(value("--events")?),
            "--live" => given.live = true,
            "--sender" => given.sender = true,
            "--tcp" => given.tcp = Some(value("--tcp")?),
            "--pty" => given.pty = true,
            "--open-to-network" => given.open_to_network = true,
            "--gcode" => given.gcode = Some(value("--gcode")?),
            "--firmware" => firmware = Some(PathBuf::from(value("--firmware")?)),
            "--socket" => socket = Some(PathBuf::from(value("--socket")?)),
            "--exit-on-stdin-eof" => exit_on_stdin_eof = true,
            "--controller" => given.controller = Some(controller_named(&value("--controller")?)?),
            "--speed" => given.speed = Some(speed_factor(&value("--speed")?)?),
            "--config" => given.config = Some(value("--config")?),
            "--machine" => given.names.machine = Some(value("--machine")?),
            "--tools" => given.names.tools = Some(value("--tools")?),
            "--material" => given.names.material = Some(value("--material")?),
            "--job" => given.names.job = Some(value("--job")?),
            "--setup" => given.setup.push(value("--setup")?),
            "--scenario" => scenario = Some(PathBuf::from(value("--scenario")?)),
            "--print-scenario" => print = true,
            "--stock" => extras.stock = Some(stock_box(&value("--stock")?)?),
            "--cell" => extras.cell = Some(Mm(millimetres(&value("--cell")?)?)),
            "--no-stock" => extras.no_stock = true,
            "--tool" => extras.tools.push(tool(&value("--tool")?)?),
            other => return Err(format!("unknown argument `{other}`; {USAGE}")),
        }
    }
    if extras.no_stock && (extras.stock.is_some() || extras.cell.is_some()) {
        return Err("--no-stock excludes --stock and --cell".to_owned());
    }
    let laid = lay(&given, scenario.as_deref())?;
    let mut args = build(&laid, &given, firmware, extras)?;
    args.socket = socket;
    args.exit_on_stdin_eof = exit_on_stdin_eof;
    if print {
        args.print = Some(printed(&laid, &args));
    }
    Ok(args)
}

/// The setup the flags and the file come to, with the checks that name a flag.
fn build(
    laid: &Laid,
    given: &Given,
    firmware: Option<PathBuf>,
    extras: Extras,
) -> Result<Args, String> {
    let eff = &laid.overlaid.setup;
    let controller = Controller::from(eff.controller);
    let speed = fixed_speed(controller, eff.speed, laid.overlaid.explicit_speed)?;
    if controller == Controller::Linuxcnc
        && laid.overlaid.explicit_speed
        && (speed - 1.0).abs() > f64::EPSILON
    {
        return Err(
            "--speed must be 1 with --controller linuxcnc: LinuxCNC runs in real time only"
                .to_owned(),
        );
    }
    let dir = PathBuf::from(&eff.config);
    let Sourced {
        input,
        events_text,
        gcode_text,
        sender,
    } = source_of(laid, given, &dir, controller, firmware.clone(), speed)?;
    let run = run_info(
        &input,
        sender,
        events_text.as_deref(),
        gcode_text.as_deref(),
    );
    let mut setup = eff.settings.clone();
    setup.extend(laid.overlaid.other_setup.iter().cloned());
    let names = ConfigNames {
        machine: eff.machine.clone(),
        tools: eff.tools.clone(),
        material: eff.material.clone(),
        job: eff.job.clone(),
    };
    Ok(Args {
        input,
        socket: None,
        exit_on_stdin_eof: false,
        print: None,
        notes: not_printed(&extras, &laid.overlaid.other_setup),
        request: Request {
            dir,
            names,
            stock: extras.stock,
            cell: extras.cell,
            no_stock: extras.no_stock,
            tools: extras.tools,
            job: None,
            saved: None,
            run,
            firmware: firmware.map(|path| (controller, path)),
            setup,
        },
    })
}

/// The input of the effective source with what `Hello.run` says of it.
struct Sourced {
    input: Input,
    events_text: Option<String>,
    gcode_text: Option<String>,
    sender: Option<SenderRequest>,
}

/// The input of the effective source, and what `Hello.run` says of it: the program or recording as the flag gave it, or
/// as the file names it (a bare name stays a name in `programs/`).
fn source_of(
    laid: &Laid,
    given: &Given,
    dir: &std::path::Path,
    controller: Controller,
    firmware: Option<PathBuf>,
    speed: f64,
) -> Result<Sourced, String> {
    let path_of = |flag: &Option<String>, text: &str| match flag {
        Some(flag) => PathBuf::from(flag),
        None if is_bare_name(text) => dir.join("programs").join(text),
        None => PathBuf::from(text),
    };
    let shown = |flag: &Option<String>, text: &str| flag.clone().unwrap_or_else(|| text.to_owned());
    let none = |input| Sourced {
        input,
        events_text: None,
        gcode_text: None,
        sender: None,
    };
    Ok(match &laid.overlaid.setup.source {
        None => none(Input::Idle),
        Some(EffectiveSource::Recording(text)) => Sourced {
            events_text: Some(shown(&given.events, text)),
            ..none(Input::Events(path_of(&given.events, text)))
        },
        Some(EffectiveSource::Program(text)) => Sourced {
            gcode_text: Some(shown(&given.gcode, text)),
            ..none(Input::Live {
                controller,
                gcode: path_of(&given.gcode, text),
                firmware,
                speed,
            })
        },
        Some(EffectiveSource::Sender(sender)) => {
            let ports = ports_of(laid, sender)?;
            Sourced {
                sender: Some(SenderRequest {
                    tcp: sender.tcp.clone(),
                    pty: sender.pty,
                    open_to_network: sender.open_to_network,
                }),
                ..none(sender_input(controller, firmware, speed, ports)?)
            }
        }
    })
}

/// The sender ports of an effective sender; an address that comes from the file is refused with the file's place.
fn ports_of(laid: &Laid, sender: &EffectiveSender) -> Result<SenderPorts, String> {
    let tcp = tcp_address(sender.tcp.as_deref(), sender.pty, sender.open_to_network);
    let tcp = match (tcp, laid.overlaid.tcp_at, &laid.file) {
        (Err(error), Some((line, column)), Some(file)) => {
            return Err(match error {
                machsim_firmware_io::Error::NotLoopback(address) => format!(
                    "{file}:{line}:{column}: tcp {address} is not a loopback address; add open_to_network = true under [sender] (or --open-to-network) to let other computers connect"
                ),
                other => format!("{file}:{line}:{column}: tcp {other}"),
            });
        }
        (tcp, ..) => tcp.map_err(|error| format!("--tcp {error}"))?,
    };
    Ok(SenderPorts {
        tcp,
        pty: sender.pty,
    })
}

/// The flags that no scenario key holds, named when the setup is printed.
fn not_printed(extras: &Extras, other_setup: &[String]) -> Vec<String> {
    let mut notes = Vec::new();
    for (flag, given) in [
        ("--stock", extras.stock.is_some()),
        ("--cell", extras.cell.is_some()),
        ("--no-stock", extras.no_stock),
        ("--tool", !extras.tools.is_empty()),
    ] {
        if given {
            notes.push(format!("{flag} is not printed: a scenario has no key for it (a job holds the stock and the tools)"));
        }
    }
    for line in other_setup {
        notes.push(format!(
            "--setup `{line}` is not printed: a scenario's settings are $<n>=<value> lines"
        ));
    }
    notes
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
