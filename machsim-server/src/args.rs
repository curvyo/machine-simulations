//! The command line of `machsim-server`.

use std::path::PathBuf;

/// Where the run comes from.
#[derive(Debug, PartialEq)]
pub enum Input {
    /// A recorded event file, plain or `.gz`.
    Events(PathBuf),
    /// A G-code file sent to a live firmware.
    Live {
        /// The program.
        gcode: PathBuf,
        /// The simulator binary, default per `machsim_firmware_io::locate`.
        firmware: Option<PathBuf>,
        /// The firmware's time factor (`-t`): 1 real time, 0 as fast as possible.
        speed: f64,
    },
}

/// What `machsim-server` was asked to do.
#[derive(Debug, PartialEq)]
pub struct Args {
    pub input: Input,
    pub socket: Option<PathBuf>,
}

const USAGE: &str = "usage: machsim-server (--events <file> | --live --gcode <file> [--firmware <path>] [--speed <factor>]) \
[--socket <path>] [--machine generic-3axis]";

/// Parses the arguments after the program name.
pub fn parse(args: impl Iterator<Item = String>) -> Result<Args, String> {
    let mut args = args;
    let (mut events, mut live, mut gcode, mut firmware) = (None, false, None, None);
    let (mut socket, mut speed) = (None, 1.0);
    while let Some(flag) = args.next() {
        let mut value = |name: &str| args.next().ok_or_else(|| format!("{name} needs a value"));
        match flag.as_str() {
            "--events" => events = Some(PathBuf::from(value("--events")?)),
            "--live" => live = true,
            "--gcode" => gcode = Some(PathBuf::from(value("--gcode")?)),
            "--firmware" => firmware = Some(PathBuf::from(value("--firmware")?)),
            "--socket" => socket = Some(PathBuf::from(value("--socket")?)),
            "--speed" => {
                let text = value("--speed")?;
                speed = match text.parse::<f64>() {
                    Ok(speed) if speed.is_finite() && speed >= 0.0 => speed,
                    _ => return Err(format!("--speed `{text}` is not a number of 0 or more")),
                };
            }
            "--machine" => {
                let name = value("--machine")?;
                if name != "generic-3axis" {
                    return Err(format!("--machine `{name}`: only generic-3axis exists"));
                }
            }
            other => return Err(format!("unknown argument `{other}`; {USAGE}")),
        }
    }
    let input = match (events, live, gcode) {
        (Some(events), false, None) => Input::Events(events),
        (None, true, Some(gcode)) => Input::Live {
            gcode,
            firmware,
            speed,
        },
        (None, true, None) => return Err(format!("--live needs --gcode; {USAGE}")),
        (None, false, _) => return Err(format!("--events or --live is required; {USAGE}")),
        _ => return Err(format!("--events and --live exclude each other; {USAGE}")),
    };
    Ok(Args { input, socket })
}
