//! The command line of `machsim-server`.

use std::path::PathBuf;

use machsim_core::cut::ToolTable;
use machsim_core::stock::{DEFAULT_CELL, Stock, StockBox, StockError, Tool};
use machsim_core::{Degrees, Mm, ToolNumber};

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
    /// The stock the run cuts; `None` with `--no-stock`.
    pub stock: Option<Stock>,
    /// The tool table of `--tool` entries.
    pub tools: ToolTable,
}

const USAGE: &str = "usage: machsim-server (--events <file> | --live --gcode <file> [--firmware <path>] [--speed <factor>]) \
[--socket <path>] [--machine generic-3axis] [--stock <x0>,<y0>,<x1>,<y1>,<thickness> | --no-stock] [--cell <mm>] \
[--tool <n>=flat:<d> | <n>=ball:<d> | <n>=v:<d>:<angle>]...";

/// Parses the arguments after the program name.
pub fn parse(args: impl Iterator<Item = String>) -> Result<Args, String> {
    let mut args = args;
    let (mut events, mut live, mut gcode, mut firmware) = (None, false, None, None);
    let (mut socket, mut speed) = (None, 1.0);
    let (mut stock, mut cell, mut no_stock) = (None, None, false);
    let mut tools = ToolTable::new();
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
            "--stock" => stock = Some(stock_box(&value("--stock")?)?),
            "--cell" => {
                let text = value("--cell")?;
                cell = Some(Mm(text
                    .parse::<f64>()
                    .map_err(|_| format!("--cell `{text}` is not a number"))?));
            }
            "--no-stock" => no_stock = true,
            "--tool" => {
                let (number, tool) = tool(&value("--tool")?)?;
                tools.insert(number, tool);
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
    let stock = stock_of(stock, cell, no_stock)?;
    Ok(Args {
        input,
        socket,
        stock,
        tools,
    })
}

/// The stock of `--stock`, `--cell` and `--no-stock` (default box and cell, Frage zfyz).
fn stock_of(
    bounds: Option<StockBox>,
    cell: Option<Mm>,
    no_stock: bool,
) -> Result<Option<Stock>, String> {
    if no_stock {
        if bounds.is_some() || cell.is_some() {
            return Err("--no-stock excludes --stock and --cell".to_owned());
        }
        return Ok(None);
    }
    let bounds = bounds.unwrap_or_else(StockBox::default_box);
    Stock::new(bounds, cell.unwrap_or(DEFAULT_CELL))
        .map(Some)
        .map_err(|error| {
            let flag = match error {
                StockError::Cell(_) => "--cell",
                StockError::TooManyCells { .. } => "--stock and --cell",
                _ => "--stock",
            };
            format!("{flag}: {error}")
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
