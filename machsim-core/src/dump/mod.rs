//! The state dump (spec kthx, ADR kjrm M): what a run's events and the firmware's own replies say about the machine,
//! as the JSON object `machsim-dump` 1. Pure: callers pass the events, the replies and the counters in.

mod laser;
mod lost;
mod reply;

pub use reply::{
    Offset, Offsets, Probe, Status, parse_offsets, parse_settings, parse_status, parser_tool,
};

use std::collections::BTreeMap;

use serde::Serialize;

use crate::{Axis, FirmwareEvent, Machine, MachineState, Mm, Ns, SpindleS};

/// The format name and version of the dump; removing a key or changing its meaning bumps the version.
pub const FORMAT: &str = "machsim-dump";
/// See [`FORMAT`].
pub const FORMAT_VERSION: u32 = 1;

/// Why the dump was written.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reason {
    /// The run ended.
    End,
    /// Someone asked while it ran.
    Request,
    /// The run was reset (spec kthx part C).
    Reset,
}

impl Reason {
    fn name(self) -> &'static str {
        match self {
            Reason::End => "end",
            Reason::Request => "request",
            Reason::Reset => "reset",
        }
    }
}

/// What the firmware itself said, as read by the broker; the lines are raw, without line ends.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Reads {
    /// The reply to the last `?`.
    pub status: Option<String>,
    /// The lines of the last `$$` reply, if it was ever read.
    pub settings: Option<Vec<String>>,
    /// The lines of the last `$#` reply.
    pub offsets: Option<Vec<String>>,
    /// The `$G` reply line.
    pub parser: Option<String>,
    /// The run time of the last read of `$$`, `$#`, `$G`.
    pub read_at_ns: Option<Ns>,
    /// The reads are older than the state they stand next to.
    pub stale: bool,
}

/// How many lines of the sender the broker has seen.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
pub struct LineCounts {
    /// Lines the sender began (blank lines left out).
    pub started: u64,
    /// Lines the broker handed to the firmware.
    pub forwarded: u64,
    /// `ok` and `error` replies that went back to the sender.
    pub answered: u64,
}

/// Where the front ends listen.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct Transport {
    /// `127.0.0.1:<port>`.
    pub tcp: Option<String>,
    /// The slave device of the pty.
    pub pty: Option<String>,
}

/// Everything the dump is made from.
pub struct Input<'a> {
    /// Why the dump is written.
    pub reason: Reason,
    /// The scenario path as given.
    pub scenario: Option<&'a str>,
    /// The job's name.
    pub job: Option<&'a str>,
    /// The machine the events ran on.
    pub machine: &'a Machine,
    /// The run's events in the rebased time base.
    pub events: &'a [FirmwareEvent],
    /// The firmware's replies.
    pub reads: &'a Reads,
    /// The broker's counters.
    pub lines: LineCounts,
    /// The front ends.
    pub transport: Transport,
    /// The sheet of a laser run (spec qrdr part C); without it the meter has no marked box and no cut area.
    pub sheet: Option<&'a crate::dose::LaserSheet>,
    /// The tool library of the run: the gauge lengths tell where the tip is (spec mr92 part B).
    pub tools: &'a crate::cut::ToolTable,
}

#[derive(Serialize)]
pub(super) struct Axes<T> {
    pub(super) x: T,
    pub(super) y: T,
    pub(super) z: T,
}

#[derive(Serialize)]
struct Xy {
    x: f64,
    y: f64,
}

#[derive(Serialize)]
struct SpindleOut {
    on: bool,
    ccw: bool,
    /// The S in effect (the latest `M` or `Q`), a whole number when it is one, else with up to three decimals.
    #[serde(serialize_with = "s_number")]
    rpm: SpindleS,
}

// serde hands a field to `serialize_with` by reference.
#[allow(clippy::trivially_copy_pass_by_ref)]
fn s_number<S: serde::Serializer>(s: &SpindleS, out: S) -> Result<S::Ok, S::Error> {
    if s.0.is_multiple_of(1000) {
        out.serialize_u32(s.0 / 1000)
    } else {
        out.serialize_f64(s.as_f64())
    }
}

#[derive(Serialize)]
struct CoolantOut {
    flood: bool,
    mist: bool,
}

#[derive(Serialize)]
struct WarningOut {
    kind: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    axis: Option<String>,
    time_ns: u64,
    /// Where the head was (laser warnings).
    #[serde(skip_serializing_if = "Option::is_none")]
    position: Option<Xy>,
    /// The S in question (`beam_on_still`).
    #[serde(skip_serializing_if = "Option::is_none", serialize_with = "s_opt")]
    s: Option<SpindleS>,
    /// The event file line that was cut short (`event_file_cut`).
    #[serde(skip_serializing_if = "Option::is_none")]
    line: Option<usize>,
    /// What a `near_limit` or `lost_steps` adds (spec ds2m).
    #[serde(flatten)]
    slip: Option<lost::SlipFields>,
}

#[allow(clippy::ref_option, clippy::trivially_copy_pass_by_ref)]
fn s_opt<S: serde::Serializer>(s: &Option<SpindleS>, out: S) -> Result<S::Ok, S::Error> {
    match s {
        Some(s) => s_number(s, out),
        None => out.serialize_none(),
    }
}

#[derive(Serialize)]
struct SettingsOut {
    read_at_ns: Option<Ns>,
    stale: bool,
    values: BTreeMap<u32, String>,
}

#[derive(Serialize)]
struct OffsetsOut {
    #[serde(flatten)]
    entries: Offsets,
    raw: Vec<String>,
}

#[derive(Serialize)]
struct ParserOut {
    raw: String,
    tool: Option<u32>,
}

#[derive(Serialize)]
struct FirmwareOut {
    status: Option<Status>,
    settings: SettingsOut,
    offsets: Option<OffsetsOut>,
    parser: Option<ParserOut>,
}

#[derive(Serialize)]
struct AlarmOut {
    code: u32,
    time_ns: u64,
}

/// A change of the limit inputs the firmware sees (the tap's `N` event; spec anjs part A1).
#[derive(Serialize)]
struct InputOut {
    time_ns: u64,
    active: Vec<String>,
}

/// A change of the firmware's state (the tap's `R` event).
#[derive(Serialize)]
struct StateOut {
    time_ns: u64,
    state: &'static str,
}

/// The shut-off switch that took the power from the motors (spec anjs part A2, the tap's `O` event).
#[derive(Serialize)]
struct PowerCutOut {
    time_ns: u64,
    axis: String,
    end: &'static str,
}

/// The line `machsim-ctl run` ends with after a shut-off switch took the power from the motors (spec anjs part A2, criterion
/// 37): `Power cut: the shut-off switch Y max at Y 911.000`; `None` when no switch did.
#[must_use]
pub fn power_cut_text(machine: &Machine, events: &[FirmwareEvent]) -> Option<String> {
    let mut state = MachineState::new(machine);
    for event in events {
        if let FirmwareEvent::PowerCut { axis, end, .. } = *event {
            let letter = crate::switch::axis_letter(axis).to_uppercase();
            let at = state
                .commanded()
                .get(usize::from(axis.0))
                .map_or(0.0, |position| position.0);
            return Some(format!(
                "Power cut: the shut-off switch {letter} {} at {letter} {at:.3}",
                end.name()
            ));
        }
        // A step that leaves the model's range is the run's own warning, not a reason to stop reading.
        drop(state.apply(event));
    }
    None
}

/// The texts of the firmware's `[MSG:...]` lines in the order it wrote them (spec zr2q part A-iii).
fn messages_of(events: &[FirmwareEvent]) -> Vec<String> {
    events
        .iter()
        .filter_map(|event| match event {
            FirmwareEvent::Message { text, .. } => Some(text.clone()),
            _ => None,
        })
        .collect()
}

/// The inputs, the states, the axes of the last successful homing cycle and the power cut.
fn homing_of(
    events: &[FirmwareEvent],
) -> (
    Vec<InputOut>,
    Vec<StateOut>,
    Vec<String>,
    Option<PowerCutOut>,
) {
    let (mut inputs, mut states, mut homed) = (Vec::new(), Vec::new(), Vec::new());
    let mut power_cut = None;
    for event in events {
        match *event {
            FirmwareEvent::Inputs {
                at,
                limits,
                controls,
            } => inputs.push(InputOut {
                time_ns: at.0,
                active: limits
                    .axes()
                    .map(crate::switch::axis_letter)
                    .chain(controls.pins().map(|pin| pin.name().to_owned()))
                    .collect(),
            }),
            FirmwareEvent::State { at, state } => states.push(StateOut {
                time_ns: at.0,
                state: state.name(),
            }),
            FirmwareEvent::Homed { axes, ok: true, .. } => {
                homed = axes.axes().map(crate::switch::axis_letter).collect();
            }
            FirmwareEvent::PowerCut { at, axis, end } if power_cut.is_none() => {
                power_cut = Some(PowerCutOut {
                    time_ns: at.0,
                    axis: crate::switch::axis_letter(axis),
                    end: end.name(),
                });
            }
            _ => {}
        }
    }
    (inputs, states, homed, power_cut)
}

/// The dump: serialise it with [`Dump::to_line`] or [`Dump::to_pretty`].
#[derive(Serialize)]
pub struct Dump {
    format: &'static str,
    format_version: u32,
    reason: &'static str,
    controller: &'static str,
    scenario: Option<String>,
    job: Option<String>,
    time_ns: Ns,
    steps: Axes<i64>,
    position: Axes<f64>,
    /// Where the firmware's steps alone would put the head; only for a machine with a stall limit (spec ds2m).
    #[serde(skip_serializing_if = "Option::is_none")]
    commanded: Option<Axes<f64>>,
    /// Steps each axis lost, along the firmware's direction; only for a machine with a stall limit.
    #[serde(skip_serializing_if = "Option::is_none")]
    lost_steps: Option<Axes<i64>>,
    tool: Option<u32>,
    spindle: SpindleOut,
    coolant: CoolantOut,
    warnings: Vec<WarningOut>,
    /// The power meter; `null` for a mill (spec qrdr).
    laser: Option<laser::LaserOut>,
    firmware: FirmwareOut,
    alarms: Vec<AlarmOut>,
    /// The limit inputs per change; left out when the run has none (spec anjs part A1).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    inputs: Vec<InputOut>,
    /// The firmware's states per change; left out when the run has none.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    states: Vec<StateOut>,
    /// The axes of the last successful homing cycle; left out when there was none.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    homed: Vec<String>,
    /// The shut-off switch that cut the motors' power; left out when none did (spec anjs part A2).
    #[serde(skip_serializing_if = "Option::is_none")]
    power_cut: Option<PowerCutOut>,
    /// The firmware's `[MSG:...]` texts in the order it wrote them, no time (spec zr2q part A-iii); left out when there is none.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    messages: Vec<String>,
    /// The magazine as the machine file and the `T` events give it (spec zr2q part B); left out for a manual changer.
    #[serde(skip_serializing_if = "Option::is_none")]
    changer: Option<ChangerOut>,
    /// The tool the last change put in the spindle (a `T0` changes nothing); what `changer` is derived from, not written out.
    #[serde(skip)]
    held: Option<u32>,
    /// The fault script in file order, what fired and when (spec kthx part B).
    faults: Vec<crate::fault::FaultReport>,
    lines: LineCounts,
    transport: Transport,
}

/// The dump's `changer`: a model, not firmware state (ADR aafb, spec zr2q D8).
#[derive(Serialize)]
struct ChangerOut {
    in_spindle: Option<u32>,
    slots: Vec<SlotOut>,
    source: &'static str,
}

#[derive(Serialize)]
struct SlotOut {
    slot: u32,
    tool: u32,
    present: bool,
}

impl Dump {
    /// The dump of a run whose event file ended in the middle of line `line`: the warning `event_file_cut` names the line,
    /// at the time of the run's last event.
    #[must_use]
    pub fn cut_short(mut self, line: usize) -> Dump {
        self.warnings.push(WarningOut {
            kind: "event_file_cut",
            axis: None,
            time_ns: self.time_ns.0,
            position: None,
            s: None,
            line: Some(line),
            slip: None,
        });
        self
    }

    /// The dump with the magazine of `changer` (spec zr2q part B): every slot holds its tool except the one the tool in the spindle
    /// was taken from (the first slot that names it). A `T0` runs no change, so it puts nothing back. Nothing is added for a
    /// manual changer.
    #[must_use]
    pub fn with_changer(mut self, changer: &crate::changer::Changer) -> Dump {
        if changer.kind() == crate::changer::ChangerKind::Magazine {
            let held = self.held;
            let taken_from = held.and_then(|tool| changer.slot_of(crate::ToolNumber(tool)));
            self.changer = Some(ChangerOut {
                in_spindle: held,
                slots: changer
                    .slots()
                    .iter()
                    .map(|slot| SlotOut {
                        slot: slot.slot,
                        tool: slot.tool.0,
                        present: Some(slot.slot) != taken_from,
                    })
                    .collect(),
                source: "model",
            });
        }
        self
    }

    /// The dump with the fault script's report (spec kthx part B): the broker knows it, the events do not.
    #[must_use]
    pub fn with_faults(mut self, faults: Vec<crate::fault::FaultReport>) -> Dump {
        self.faults = faults;
        self
    }

    /// The dump as one JSON line without a line end.
    #[must_use]
    pub fn to_line(&self) -> String {
        // invariant: the dump holds only strings, numbers, booleans, arrays and maps with text keys.
        serde_json::to_string(self).unwrap_or_default()
    }

    /// The dump as indented JSON with a final line end, as a file holds it.
    #[must_use]
    pub fn to_pretty(&self) -> String {
        // invariant: as in `to_line`.
        let mut text = collapse_arrays(&serde_json::to_string_pretty(self).unwrap_or_default());
        text.push('\n');
        text
    }
}

/// Puts every array of plain values that fits in 100 columns on one line, so that `[0.0, 0.0, 5.0]` is not five lines.
fn collapse_arrays(pretty: &str) -> String {
    let lines: Vec<&str> = pretty.lines().collect();
    let mut out: Vec<String> = Vec::with_capacity(lines.len());
    let mut index = 0;
    while index < lines.len() {
        let line = lines[index];
        let end = lines[index + 1..]
            .iter()
            .position(|next| next.trim_start().starts_with(']'))
            .map(|offset| index + 1 + offset);
        if line.ends_with('[')
            && let Some(end) = end
            && lines[index + 1..end].iter().all(|item| {
                let item = item.trim();
                !item.ends_with('{') && !item.ends_with('[') && !item.starts_with('{')
            })
        {
            let items: Vec<&str> = lines[index + 1..end]
                .iter()
                .map(|item| item.trim().trim_end_matches(','))
                .collect();
            let tail = lines[end].trim_start().trim_start_matches(']');
            let joined = format!("{line}{}]{tail}", items.join(", "));
            if joined.len() <= 100 {
                out.push(joined);
                index = end + 1;
                continue;
            }
        }
        out.push(line.to_owned());
        index += 1;
    }
    out.join("\n")
}

/// The run time of the dump: the time of the last step, or of the last event when the machine never stepped.
///
/// Only steps stand on the run clock: the tap stamps spindle, coolant and tool events with the clock of the thread that
/// raises them, which differs from run to run by some microseconds (Proposal; the spec says "the last event", which
/// would make two runs of the same job write different dumps).
#[must_use]
pub fn run_time(events: &[FirmwareEvent]) -> Ns {
    events
        .iter()
        .rev()
        .find(|event| matches!(event, FirmwareEvent::Step { .. }))
        .or(events.last())
        .map_or(Ns(0), FirmwareEvent::at)
}

/// A length in mm as the dump holds it: rounded to 0.001, never a negative zero.
pub(super) fn mm3(value: Mm) -> f64 {
    (value.0 * 1000.0).round() / 1000.0 + 0.0
}

/// Builds the dump.
#[must_use]
pub fn build(input: &Input<'_>) -> Dump {
    let (state, mut warnings, alarms) = replay(input.machine, input.events);
    let laser = laser::of(input.machine, input.sheet, input.events);
    if let Some((_, run)) = &laser {
        warnings.extend(run.warnings().iter().map(|w| WarningOut {
            kind: w.kind.name(),
            axis: None,
            time_ns: w.at.0,
            position: Some(Xy {
                x: mm3(w.x),
                y: mm3(w.y),
            }),
            s: w.s,
            line: None,
            slip: None,
        }));
        if let Some(sheet) = input.sheet
            && sheet.cell_coarser_than_kerf()
        {
            warnings.insert(
                0,
                WarningOut {
                    kind: "cell_coarser_than_kerf",
                    axis: None,
                    time_ns: 0,
                    position: None,
                    s: None,
                    line: None,
                    slip: None,
                },
            );
        }
        warnings.sort_by_key(|w| w.time_ns);
    }
    if let Some(extra) = table_warnings(input) {
        warnings.extend(extra);
        warnings.sort_by_key(|w| w.time_ns);
    }
    let position = state.position();
    let at = |index: usize| position.get(index).copied().unwrap_or(Mm(0.0));
    let steps = |index: usize| state.steps().get(index).map_or(0, |steps| steps.0);
    let (commanded, lost_steps) = match lost::keys(input.machine, &state) {
        Some((commanded, lost)) => (Some(commanded), Some(lost)),
        None => (None, None),
    };
    let spindle = state.spindle();
    let coolant = state.coolant();
    let (inputs, states, homed, power_cut) = homing_of(input.events);
    Dump {
        format: FORMAT,
        format_version: FORMAT_VERSION,
        reason: input.reason.name(),
        controller: "grblhal",
        scenario: input.scenario.map(str::to_owned),
        job: input.job.map(str::to_owned),
        time_ns: run_time(input.events),
        steps: Axes {
            x: steps(0),
            y: steps(1),
            z: steps(2),
        },
        position: Axes {
            x: mm3(at(0)),
            y: mm3(at(1)),
            z: mm3(at(2)),
        },
        commanded,
        lost_steps,
        tool: state.tool().map(|tool| tool.0),
        spindle: SpindleOut {
            on: spindle.on,
            ccw: spindle.ccw,
            rpm: spindle.s,
        },
        coolant: CoolantOut {
            flood: coolant.flood,
            mist: coolant.mist,
        },
        warnings,
        laser: laser.map(|(out, _)| out),
        firmware: firmware_of(input.reads),
        alarms,
        inputs,
        states,
        homed,
        power_cut,
        messages: messages_of(input.events),
        changer: None,
        held: state.held().map(|tool| tool.0),
        faults: Vec::new(),
        lines: input.lines,
        transport: input.transport.clone(),
    }
}

/// The state after every event, the first step of every excursion out of the travel, and the alarms.
fn replay(
    machine: &Machine,
    events: &[FirmwareEvent],
) -> (MachineState, Vec<WarningOut>, Vec<AlarmOut>) {
    let mut state = MachineState::new(machine);
    let mut outside = vec![false; machine.axis_count()];
    let (mut z_warned, mut tool_warned) = (false, false);
    let (mut warnings, mut alarms) = (Vec::new(), Vec::new());
    for event in events {
        if let FirmwareEvent::Alarm { at, code } = *event {
            alarms.push(AlarmOut {
                code,
                time_ns: at.0,
            });
        }
        if let FirmwareEvent::Step { axes, .. } = *event
            && axes.axes().any(|axis| machine.is_phantom(axis))
            && !std::mem::replace(&mut z_warned, true)
        {
            warnings.push(WarningOut {
                kind: "z_without_axis",
                axis: Some("z".to_owned()),
                time_ns: event.at().0,
                position: None,
                s: None,
                line: None,
                slip: None,
            });
        }
        if matches!(event, FirmwareEvent::ToolChanged { .. })
            && machine.laser().is_some()
            && !std::mem::replace(&mut tool_warned, true)
        {
            warnings.push(WarningOut {
                kind: "tool_change_on_laser",
                axis: None,
                time_ns: event.at().0,
                position: None,
                s: None,
                line: None,
                slip: None,
            });
        }
        // A step on an axis the machine lacks is left out: the dump shows what the machine can place.
        let Ok(reports) = state.apply(event) else {
            continue;
        };
        warnings.extend(lost::warnings(machine, &state));
        if let FirmwareEvent::Step { axes, .. } = *event {
            for axis in axes.axes() {
                let now = reports.iter().any(|report| report.axis == axis);
                let was = std::mem::replace(&mut outside[usize::from(axis.0)], now);
                if now && !was {
                    warnings.push(WarningOut {
                        kind: "out_of_travel",
                        axis: Some(axis_name(axis)),
                        time_ns: event.at().0,
                        position: None,
                        s: None,
                        line: None,
                        slip: None,
                    });
                }
            }
        }
    }
    (state, warnings, alarms)
}

pub(super) fn axis_name(axis: Axis) -> String {
    match axis.0 {
        0 => "x".to_owned(),
        1 => "y".to_owned(),
        2 => "z".to_owned(),
        other => format!("axis{other}"),
    }
}

fn firmware_of(reads: &Reads) -> FirmwareOut {
    FirmwareOut {
        status: reads.status.as_deref().and_then(parse_status),
        settings: SettingsOut {
            read_at_ns: reads.read_at_ns,
            stale: reads.stale || reads.settings.is_none(),
            values: reads
                .settings
                .as_deref()
                .map_or_else(BTreeMap::new, parse_settings),
        },
        offsets: reads.offsets.as_ref().map(|lines| OffsetsOut {
            entries: parse_offsets(lines),
            raw: lines.clone(),
        }),
        parser: reads.parser.as_ref().map(|line| ParserOut {
            raw: line.trim().to_owned(),
            tool: parser_tool(line),
        }),
    }
}

/// The `tool_in_table` warnings of the run (spec mr92 part B); `None` for a machine without a table.
fn table_warnings(input: &Input<'_>) -> Option<Vec<WarningOut>> {
    let mut run = crate::table_run::TableRun::new(input.machine, input.tools.clone(), None)?;
    for event in input.events {
        run.apply(event);
    }
    Some(
        run.warnings()
            .iter()
            .map(|w| WarningOut {
                kind: "tool_in_table",
                axis: None,
                time_ns: w.at.0,
                position: Some(Xy {
                    x: mm3(w.x),
                    y: mm3(w.y),
                }),
                s: None,
                line: None,
                slip: None,
            })
            .collect(),
    )
}
