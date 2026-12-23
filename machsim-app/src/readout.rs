//! The texts of the readout, status chip and timeline, as plain functions of the folded state.

use machsim_core::Ns;
use machsim_core::stream::{LiveState, Source, SpeedFactor};

use crate::model::{Connection, Sim};

/// `mm:ss.s` for a simulated time.
#[must_use]
pub fn clock(at: Ns) -> String {
    let tenths = at.0 / 100_000_000;
    format!(
        "{:02}:{:02}.{}",
        tenths / 600,
        tenths / 10 % 60,
        tenths % 10
    )
}

/// `elapsed / total` for a recorded run, `elapsed` alone for a live one.
#[must_use]
pub fn time_line(sim: &Sim) -> String {
    match sim.info.as_ref().and_then(|info| info.duration) {
        Some(total) => format!("{} / {}", clock(sim.at), clock(total)),
        None => clock(sim.at),
    }
}

/// How far the run is, 0 to 1; 0 for a live run.
#[must_use]
#[allow(clippy::cast_precision_loss)]
pub fn timeline_fraction(sim: &Sim) -> f64 {
    match sim.info.as_ref().and_then(|info| info.duration) {
        Some(total) if total.0 > 0 => (sim.at.0 as f64 / total.0 as f64).clamp(0.0, 1.0),
        _ => 0.0,
    }
}

/// `X`, `Y`, `Z` in mm with three decimals.
#[must_use]
pub fn axes(sim: &Sim) -> [String; 3] {
    let p = sim.position;
    [
        format!("{:.3}", p.x),
        format!("{:.3}", p.y),
        format!("{:.3}", p.z),
    ]
}

/// `off`, or `<rpm> rpm cw` / `ccw`; on a laser the laser line (spec qrdr criterion 15).
#[must_use]
pub fn spindle(sim: &Sim) -> String {
    if let Some(line) = laser(sim) {
        return line;
    }
    let (on, ccw, rpm) = (sim.spindle.0, sim.spindle.1, sim.spindle.2.rounded());
    if on {
        format!("{rpm} rpm {}", if ccw { "ccw" } else { "cw" })
    } else {
        "off".to_owned()
    }
}

/// A laser's line: `Laser off`, or `Laser M4 · S500 · 50 % · 5.0 W` (S to 0.001 with trailing zeros dropped, the share of
/// `s_max`, the watts of the curve to 0.1 W). `None` on a mill.
#[must_use]
pub fn laser(sim: &Sim) -> Option<String> {
    let spec = sim.info.as_ref()?.laser.as_ref()?;
    let (on, ccw, s) = sim.spindle;
    if !on {
        return Some("Laser off".to_owned());
    }
    Some(format!(
        "Laser {} \u{b7} S{s} \u{b7} {:.0} % \u{b7} {:.1} W",
        if ccw { "M4" } else { "M3" },
        spec.fraction(s) * 100.0,
        spec.watts(s).0,
    ))
}

/// What M8 and M7 are on a laser: `Air assist on` with air assist, else `Flood (no air assist)`; `None` while neither is
/// on and on a mill.
#[must_use]
pub fn air_assist(sim: &Sim) -> Option<String> {
    let spec = sim.info.as_ref()?.laser.as_ref()?;
    let (flood, mist) = sim.coolant;
    match (flood, mist) {
        (true, _) if spec.air_assist => Some("Air assist on".to_owned()),
        (true, false) => Some("Flood (no air assist)".to_owned()),
        (true, true) => Some("Flood + mist (no air assist)".to_owned()),
        (false, true) => Some("Mist (no air assist)".to_owned()),
        (false, false) => None,
    }
}

/// `off`, `flood`, `mist` or `flood + mist`.
#[must_use]
pub fn coolant(sim: &Sim) -> String {
    match sim.coolant {
        (false, false) => "off".to_owned(),
        (true, false) => "flood".to_owned(),
        (false, true) => "mist".to_owned(),
        (true, true) => "flood + mist".to_owned(),
    }
}

/// The tool number, or `-` before the first change; `T3 (program T2)` while a tool is mounted instead of the one the
/// program asks for.
#[must_use]
pub fn tool(sim: &Sim) -> String {
    match (sim.tool, sim.programmed) {
        (None, _) => "-".to_owned(),
        (Some(tool), Some(programmed)) => format!("T{tool} (program T{programmed})"),
        (Some(tool), None) => format!("T{tool}"),
    }
}

/// The speed as the selector shows it: `1x`, `0.25x`, `max`.
#[must_use]
pub fn speed(speed: SpeedFactor) -> String {
    match speed {
        SpeedFactor::Max => "max".to_owned(),
        SpeedFactor::Factor(factor) => format!("{factor}x"),
    }
}

/// The text of the status chip and of the waiting, disconnected and format messages.
#[must_use]
pub fn status(sim: &Sim) -> String {
    if let Some((text, _)) = crate::server_state::chip(sim) {
        return text;
    }
    match &sim.connection {
        Connection::Waiting => format!("No server at {}", sim.socket.display()),
        Connection::Disconnected => "Disconnected".to_owned(),
        Connection::Unsupported { found, supported } => {
            let message =
                format!("stream format {found} not supported, this app speaks {supported}");
            match &sim.server_bin {
                Some(bin) => format!("{message} (server binary {})", bin.display()),
                None => message,
            }
        }
        Connection::Connected => match &sim.info {
            Some(info) if info.source == Source::Live && sim.live.is_some() => live_status(sim),
            Some(info) if info.source == Source::None => "No setup".to_owned(),
            Some(info) if sim.start.run.is_some() => setup_status(sim, &info.machine),
            Some(info) => {
                let source = match info.source {
                    Source::Recorded => "Recorded",
                    Source::Live => "Live",
                    Source::None => "No setup",
                };
                // The job's name says more than the machine's; a run without a job is named by its machine.
                let what = match sim.job.name {
                    Some(_) => crate::job_panel::title(sim),
                    None => info.machine.clone(),
                };
                format!("{source}{} \u{b7} {what}", firmware_part(sim))
            }
            None => "Connected".to_owned(),
        },
    }
}

/// The longest file name the chip shows whole; a longer one is cut in the middle.
const FILE_LIMIT: usize = 32;

/// The chip of a run the server says how it was opened (`Hello.run`, spec s9ke part C): the source and state, the machine, the
/// controller (none for a recording: "Recorded" says it), the file and the job with its unsaved dot:
/// `Live · Setup · hobby-router · grblHAL · plate-at-job.nc · probe-demo •`, `Recorded · atc-router · 3axis-lines.events.txt.gz`.
fn setup_status(sim: &Sim, machine: &str) -> String {
    let Some(run) = &sim.start.run else {
        return String::new();
    };
    let head = match sim.info.as_ref().map(|info| info.source) {
        Some(Source::Recorded) => format!("Recorded{}", firmware_part(sim)),
        _ => live_head(sim),
    };
    let mut parts = vec![head, machine.to_owned()];
    parts.extend(run.controller.map(|id| id.label().to_owned()));
    parts.extend(
        run.program
            .iter()
            .chain(&run.recording)
            .map(|name| shortened(name, FILE_LIMIT)),
    );
    if sim.job.name.is_some() {
        parts.push(crate::job_panel::title(sim));
    }
    parts.join(" \u{b7} ")
}

/// `Live · Setup` and the like, without the job.
fn live_head(sim: &Sim) -> String {
    let state = match sim.live {
        Some(LiveState::Setup) | None => "Setup",
        Some(LiveState::Running) => "Running",
        Some(LiveState::Held) => "Held",
        Some(LiveState::Ended) => "Ended",
    };
    format!("Live \u{b7} {state}{}", firmware_part(sim))
}

/// `text` cut in the middle with an ellipsis when it has more than `limit` characters.
#[must_use]
pub fn shortened(text: &str, limit: usize) -> String {
    let chars: Vec<char> = text.chars().collect();
    if chars.len() <= limit {
        return text.to_owned();
    }
    let keep = limit.saturating_sub(1);
    let head: String = chars[..keep.div_ceil(2)].iter().collect();
    let tail: String = chars[chars.len() - keep / 2..].iter().collect();
    format!("{head}\u{2026}{tail}")
}

/// `Live · Setup`, `Live · Running`, `Live · Held` or `Live · Ended`, and the job's name with its unsaved dot.
fn live_status(sim: &Sim) -> String {
    if let (Some(sender), Some(info)) = (&sim.sender, &sim.info) {
        return sender_status(sim, sender, &info.machine);
    }
    if let (Some(info), Some(_)) = (&sim.info, &sim.start.run) {
        return setup_status(sim, &info.machine);
    }
    let state = match sim.live {
        Some(LiveState::Setup) | None => "Setup",
        Some(LiveState::Running) => "Running",
        Some(LiveState::Held) => "Held",
        Some(LiveState::Ended) => "Ended",
    };
    let firmware = firmware_part(sim);
    match &sim.job.name {
        Some(_) => format!(
            "Live \u{b7} {state}{firmware} \u{b7} {}",
            crate::job_panel::title(sim)
        ),
        None => format!("Live \u{b7} {state}{firmware}"),
    }
}

/// ` · Homing Z · seek` or ` · Alarm 1` for the chip when the firmware is in a state worth a word (spec anjs part A1);
/// empty otherwise.
fn firmware_part(sim: &Sim) -> String {
    sim.homing
        .chip_word()
        .map_or_else(String::new, |word| format!(" \u{b7} {word}"))
}

/// The chip of the sender source (spec 2vw2): `Live · Waiting for a sender · <machine> · <address>`, `Sender connected`,
/// `Held` or `Off`; the address is the TCP address, or `pty` for a run without one. The controller (`Hello.run`, spec s9ke part B)
/// stands after the machine when the server names it: `Live · Waiting for a sender · hobby-router · grblHAL · 127.0.0.1:41234`.
fn sender_status(sim: &Sim, sender: &crate::model::SenderShown, machine: &str) -> String {
    let state = match sim.live {
        Some(LiveState::Ended) => "Off",
        Some(LiveState::Held) => "Held",
        _ if sender.connected.is_some() => "Sender connected",
        _ => "Waiting for a sender",
    };
    let address = sender.tcp.as_deref().unwrap_or("pty");
    let controller = sim
        .start
        .run
        .as_ref()
        .and_then(|run| run.controller)
        .map_or_else(String::new, |id| format!(" \u{b7} {}", id.label()));
    let firmware = firmware_part(sim);
    format!("Live \u{b7} {state}{firmware} \u{b7} {machine}{controller} \u{b7} {address}")
}

/// The transport's first button of a live run: its label and whether it can be pressed; `None` for a source without
/// Start and Stop. Start (Space) in Setup and Ended, Stop (no key) while the run runs or is held.
#[must_use]
pub fn start_stop(sim: &Sim) -> Option<(&'static str, bool)> {
    use machsim_core::stream::Control;
    if !sim.supports(Control::Start) {
        return None;
    }
    Some(if sim.stoppable() {
        ("Stop", true)
    } else {
        ("Start", sim.startable())
    })
}

/// The stock line: the removed volume the client estimates from the received heights, or `no stock`.
#[must_use]
pub fn stock(view: &crate::stock::StockView) -> String {
    view.removed_volume().map_or_else(
        || "no stock".to_owned(),
        |volume| {
            format!(
                "removed {:.1} mm^3 (client estimate from the received heights)",
                volume.0
            )
        },
    )
}

/// `Probe: open` or `Probe: triggered`, only for a machine with a tool setter or a touch plate.
#[must_use]
pub fn probe(sim: &Sim) -> Option<String> {
    let info = sim.info.as_ref()?;
    (!info.probes.is_empty()).then(|| {
        if sim.probe {
            "Probe: triggered".to_owned()
        } else {
            "Probe: open".to_owned()
        }
    })
}

/// The rows of the switches and homing under Probe (spec anjs part A1): `Firmware` in a live run or one with state events,
/// `Homed` only for a machine with home (limit) switches, `Switches` and `Motors` for one with any switch, `Homing: no home switches` beside `Firmware` for one without a home switch. Each is the label, the value and the colour it takes.
#[must_use]
pub fn homing_rows(sim: &Sim) -> Vec<(&'static str, String, RowColour)> {
    let Some(info) = &sim.info else {
        return Vec::new();
    };
    let mut rows = Vec::new();
    // Only the grblHAL tap writes the state events: under another controller no `Firmware` message ever comes, and the
    // row would say a default "Idle" the app does not know.
    let grblhal = sim
        .start
        .run
        .as_ref()
        .and_then(|run| run.controller)
        .is_none_or(|controller| controller == machsim_core::stream::ControllerId::Grblhal);
    if (info.source == Source::Live && grblhal) || sim.homing.firmware_seen {
        let colour = if sim.homing.firmware == machsim_core::homing::FirmwareState::Alarm {
            RowColour::Error
        } else {
            RowColour::Text
        };
        rows.push(("Firmware", sim.homing.firmware_text(), colour));
    }
    // The firmware's homing cycle looks for limit switches only; a shut-off switch is not one (`Machine::has_home_switches`).
    let has_home = info
        .switches
        .iter()
        .any(|switch| switch.kind == machsim_core::switch::Kind::Limit);
    if !has_home && !rows.is_empty() {
        // Frage 8jfp: nothing to home on, and the firmware's setting says so (`$22=0`).
        rows.push((
            "Homing",
            "no home switches".to_owned(),
            RowColour::Secondary,
        ));
    }
    if has_home {
        rows.push(match sim.homing.homed_text() {
            Some(text) => ("Homed", text, RowColour::Ok),
            None => ("Homed", "no".to_owned(), RowColour::Secondary),
        });
    }
    if !info.switches.is_empty() {
        rows.push(match sim.homing.switches_text() {
            Some(text) => ("Switches", text, RowColour::Text),
            None => ("Switches", "none".to_owned(), RowColour::Secondary),
        });
        // Spec anjs part A2: a shut-off switch took the power from the motors; they stay off until the run is started again.
        if sim.homing.power_cut.is_some() {
            rows.push(("Motors", "off".to_owned(), RowColour::Error));
        }
    }
    rows
}

/// The colour of a value in the readout.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RowColour {
    /// The text colour.
    Text,
    /// The secondary colour.
    Secondary,
    /// A state that is as it should be.
    Ok,
    /// An alarm.
    Error,
}

/// The axes that are outside their travel now, each as one sentence: `Z 5.000 mm is 5.000 mm above its travel (-60 to 0 mm)`.
/// A program that ends with a retract above the machine's zero is outside the travel, and the machine says so honestly; the
/// sentence says where, instead of a red warning that does not say what is wrong.
#[must_use]
pub fn travel_notes(sim: &Sim) -> Vec<String> {
    const TOLERANCE: f64 = 0.001;
    let Some(info) = &sim.info else {
        return Vec::new();
    };
    let at = [sim.position.x, sim.position.y, sim.position.z].map(f64::from);
    ["X", "Y", "Z"]
        .into_iter()
        .zip(at)
        .zip(&info.travel)
        .enumerate()
        .filter_map(|(index, ((name, value), &(low, high)))| {
            // The switch zone (spec anjs): the axis is not outside its travel up to a switch beyond the travel's end.
            let (mut near, mut far) = (low, high);
            for switch in info
                .switches
                .iter()
                .filter(|s| usize::from(s.axis.0) == index)
            {
                near = near.min(switch.at.0);
                far = far.max(switch.at.0);
            }
            let (distance, side) = if value < near - TOLERANCE {
                (low - value, "below")
            } else if value > far + TOLERANCE {
                (value - high, "above")
            } else {
                return None;
            };
            Some(format!(
                "{name} {value:.3} mm is {distance:.3} mm {side} its travel ({} to {} mm)",
                crate::job_edit::format_mm(low),
                crate::job_edit::format_mm(high)
            ))
        })
        .collect()
}

/// What Continue will mount while the run holds, as `T3 (program T2)` or `T2`; `None` without a hold or a choice.
#[must_use]
pub fn chosen(sim: &Sim, selected: Option<u32>) -> Option<String> {
    let hold = sim.hold?;
    let tool = selected?;
    Some(match hold.to {
        Some(asked) if asked != tool => format!("T{tool} (program T{asked})"),
        _ => format!("T{tool}"),
    })
}
