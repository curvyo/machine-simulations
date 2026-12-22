//! What the app shows of the switches and of homing: derived from the firmware's events alone (spec anjs part A1).
//!
//! A switch is pressed while its axis stands at or beyond it (the integer thresholds of the inputs file); the firmware's
//! state comes from the tap's `R` event; the phase of a homing cycle follows the steps of each axis: toward its switch
//! while it is released is `seek` until the switch was pressed once in this cycle and `locate` after, away from it is
//! `pull_off`. Pure: the state follows the events and nothing else, so a seek to any time gives the state of that time.

use serde::{Deserialize, Serialize};

use crate::alarms::alarm_text;
use crate::stream::{ServerMessage, WarningCode};
use crate::switch::{End, Limit, axis_letter};
use crate::{Axis, FirmwareEvent, Machine, Mm, Ns};

/// The firmware's state, as the tap's `R` event names it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FirmwareState {
    /// Waiting for a command.
    #[default]
    Idle,
    /// A cycle (a program or a move) runs.
    Run,
    /// A feed hold.
    Hold,
    /// A jog.
    Jog,
    /// A homing cycle.
    Home,
    /// An alarm; the machine does not move until it is unlocked.
    Alarm,
    /// The safety door is open.
    Door,
    /// Check mode.
    Check,
    /// A manual tool change waits.
    Tool,
    /// Sleep.
    Sleep,
}

impl FirmwareState {
    /// The name the event file and the stream use.
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            FirmwareState::Idle => "idle",
            FirmwareState::Run => "run",
            FirmwareState::Hold => "hold",
            FirmwareState::Jog => "jog",
            FirmwareState::Home => "home",
            FirmwareState::Alarm => "alarm",
            FirmwareState::Door => "door",
            FirmwareState::Check => "check",
            FirmwareState::Tool => "tool",
            FirmwareState::Sleep => "sleep",
        }
    }

    /// The state of that name.
    #[must_use]
    pub fn parse(name: &str) -> Option<FirmwareState> {
        [
            FirmwareState::Idle,
            FirmwareState::Run,
            FirmwareState::Hold,
            FirmwareState::Jog,
            FirmwareState::Home,
            FirmwareState::Alarm,
            FirmwareState::Door,
            FirmwareState::Check,
            FirmwareState::Tool,
            FirmwareState::Sleep,
        ]
        .into_iter()
        .find(|state| state.name() == name)
    }
}

/// The phase of one axis in a homing cycle.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Phase {
    /// Looking for the switch.
    Seek,
    /// Backing off the switch.
    PullOff,
    /// Approaching it again slowly to find its exact place.
    Locate,
}

impl Phase {
    /// The word the chip shows.
    #[must_use]
    pub fn word(self) -> &'static str {
        match self {
            Phase::Seek => "seek",
            Phase::PullOff => "pull-off",
            Phase::Locate => "locate",
        }
    }
}

/// The text of the warning `homing_without_switch` for one axis.
#[must_use]
pub fn without_switch_text(axis: Axis) -> String {
    let letter = axis_letter(axis).to_uppercase();
    format!(
        "No switch on {letter} in this machine's model: homing cannot find one; the firmware drives {letter} on until it stops with its own alarm."
    )
}

/// One axis's part of the current homing cycle.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Cycle {
    phase: Option<Phase>,
    /// The end whose switch was pressed first in this cycle: the way the axis homes.
    home_end: Option<End>,
    warned: bool,
}

/// The switches, the firmware state and the homing phases of a run, as the events so far leave them.
#[derive(Clone, Debug, PartialEq)]
pub struct HomingRun {
    limits: Vec<Limit>,
    pressed: Vec<bool>,
    steps: Vec<i64>,
    state: FirmwareState,
    cycle: Vec<Cycle>,
    homed: Option<(Vec<Axis>, bool)>,
    alarm: Option<u32>,
    /// Where each axis stands at power-on and its steps per mm: the position of a power cut.
    starts: Vec<(f64, f64)>,
    /// The shut-off switch that took the power from the motors, with the position of its axis (spec anjs part A2).
    power_cut: Option<(Axis, End, Mm)>,
}

impl HomingRun {
    /// The start of a run on `machine`: every switch released as at power-on (the machine stands where it says), the
    /// firmware idle.
    #[must_use]
    pub fn new(machine: &Machine) -> HomingRun {
        let limits = machine.limits();
        let axes = machine.axis_count();
        let pressed = limits.iter().map(|limit| limit.pressed_at(0)).collect();
        HomingRun {
            limits,
            pressed,
            steps: vec![0; axes],
            state: FirmwareState::Idle,
            cycle: vec![Cycle::default(); axes],
            homed: None,
            alarm: None,
            starts: (0..axes)
                .map(|index| {
                    let which = Axis(u8::try_from(index).unwrap_or(0));
                    (
                        machine.start(which).0,
                        machine
                            .axis(which)
                            .map_or(1.0, |config| config.steps_per_mm.0),
                    )
                })
                .collect(),
            power_cut: None,
        }
    }

    /// The shut-off switch that took the power from the motors, and where its axis stands, once one did.
    #[must_use]
    pub fn power_cut(&self) -> Option<(Axis, End, Mm)> {
        self.power_cut
    }

    /// The firmware's state now.
    #[must_use]
    pub fn firmware(&self) -> FirmwareState {
        self.state
    }

    /// The switches that are pressed now, axis by axis.
    #[must_use]
    pub fn pressed(&self) -> Vec<(Axis, End)> {
        self.limits
            .iter()
            .zip(&self.pressed)
            .filter(|(_, pressed)| **pressed)
            .map(|(limit, _)| (limit.axis, limit.end))
            .collect()
    }

    /// The phase of `axis` while the state is `home`.
    #[must_use]
    pub fn phase(&self, axis: Axis) -> Option<Phase> {
        self.cycle.get(usize::from(axis.0)).and_then(|c| c.phase)
    }

    /// Takes one event and returns the messages it makes, in order.
    pub fn apply(&mut self, event: &FirmwareEvent) -> Vec<ServerMessage> {
        let mut out = Vec::new();
        match *event {
            FirmwareEvent::Step { at, axes, negative } => {
                // The phases of every axis of the pulse first, then the switches it pressed or released.
                if self.state == FirmwareState::Home {
                    for axis in axes.axes() {
                        self.homing_step(at, axis, negative.contains(axis), &mut out);
                    }
                }
                for axis in axes.axes() {
                    self.step(at, axis, negative.contains(axis), &mut out);
                }
            }
            FirmwareEvent::State { at, state } => self.enter(at, state, &mut out),
            FirmwareEvent::Homed { at, axes, ok } => {
                let axes: Vec<Axis> = axes.axes().collect();
                // The last successful cycle stays (spec: "axes of the last successful H"), as in the dump and the app.
                if ok {
                    self.homed = Some((axes.clone(), ok));
                }
                out.push(ServerMessage::Homed {
                    at_ns: at,
                    axes,
                    ok,
                });
            }
            FirmwareEvent::PowerCut { at, axis, end } => {
                let (start, per_mm) = self.starts[usize::from(axis.0).min(self.starts.len() - 1)];
                let steps = self.steps.get(usize::from(axis.0)).copied().unwrap_or(0);
                // Step counts stay far below 2^53.
                #[allow(clippy::cast_precision_loss)]
                let position = Mm(start + steps as f64 / per_mm);
                self.power_cut = Some((axis, end, position));
                out.push(ServerMessage::PowerCut {
                    at_ns: at,
                    axis,
                    end,
                    position,
                });
            }
            FirmwareEvent::Alarm { at, code } => {
                self.alarm = Some(code);
                out.push(ServerMessage::Alarm {
                    at_ns: at,
                    code,
                    text: alarm_text(code),
                });
            }
            _ => {}
        }
        out
    }

    fn enter(&mut self, at: Ns, state: FirmwareState, out: &mut Vec<ServerMessage>) {
        if state == self.state {
            return;
        }
        // A cycle's phases belong to it: they start over when one begins and when it ends.
        if state == FirmwareState::Home || self.state == FirmwareState::Home {
            self.cycle.fill(Cycle::default());
        }
        self.state = state;
        out.push(ServerMessage::Firmware { at_ns: at, state });
    }

    fn step(&mut self, at: Ns, axis: Axis, negative: bool, out: &mut Vec<ServerMessage>) {
        let index = usize::from(axis.0);
        if index >= self.steps.len() {
            return;
        }
        self.steps[index] += if negative { -1 } else { 1 };
        let steps = self.steps[index];
        for (limit, was) in self.limits.iter().zip(&mut self.pressed) {
            if limit.axis != axis {
                continue;
            }
            let now = limit.pressed_at(steps);
            if now != *was {
                *was = now;
                out.push(ServerMessage::Switch {
                    at_ns: at,
                    axis,
                    end: limit.end,
                    pressed: now,
                });
                if now && self.cycle[index].home_end.is_none() {
                    self.cycle[index].home_end = Some(limit.end);
                }
            }
        }
    }

    /// The phase an axis is in with this step (taken before the step is counted), and the warning for an axis
    /// that has no switch.
    fn homing_step(&mut self, at: Ns, axis: Axis, negative: bool, out: &mut Vec<ServerMessage>) {
        let index = usize::from(axis.0);
        if index >= self.steps.len() {
            return;
        }
        let own: Vec<usize> = (0..self.limits.len())
            .filter(|&i| self.limits[i].axis == axis)
            .collect();
        let mut warn = false;
        let phase = if own.is_empty() {
            warn = !std::mem::replace(&mut self.cycle[index].warned, true);
            Phase::Seek
        } else {
            let toward = |end: End| (end == End::Min) == negative;
            match self.cycle[index].home_end {
                Some(end) if toward(end) => Phase::Locate,
                Some(_) => Phase::PullOff,
                None => {
                    let released_ahead = own
                        .iter()
                        .any(|&i| !self.pressed[i] && toward(self.limits[i].end));
                    if released_ahead {
                        Phase::Seek
                    } else {
                        Phase::PullOff
                    }
                }
            }
        };
        if self.cycle[index].phase != Some(phase) {
            self.cycle[index].phase = Some(phase);
            // The axes of one phase move together: an axis still in another phase has finished (Z's pull-off before the
            // seek of X and Y), so a client that joins now is not told of it.
            for (other, cycle) in self.cycle.iter_mut().enumerate() {
                if other != index && cycle.phase.is_some_and(|p| p != phase) {
                    cycle.phase = None;
                }
            }
            out.push(ServerMessage::Homing {
                at_ns: at,
                axis,
                phase,
            });
        }
        if warn {
            out.push(ServerMessage::Warning {
                at_ns: at,
                code: WarningCode::HomingWithoutSwitch,
                text: without_switch_text(axis),
            });
        }
    }

    /// What a client that joins now needs to be told: the pressed switches, the firmware state when it is not idle, the
    /// phases of a homing cycle, the last successful `Homed` and the alarm when the firmware is in one.
    #[must_use]
    pub fn snapshot(&self, at: Ns) -> Vec<ServerMessage> {
        let mut out = Vec::new();
        for (axis, end) in self.pressed() {
            out.push(ServerMessage::Switch {
                at_ns: at,
                axis,
                end,
                pressed: true,
            });
        }
        if let Some((axis, end, position)) = self.power_cut {
            out.push(ServerMessage::PowerCut {
                at_ns: at,
                axis,
                end,
                position,
            });
        }
        if let Some((axes, ok)) = &self.homed {
            out.push(ServerMessage::Homed {
                at_ns: at,
                axes: axes.clone(),
                ok: *ok,
            });
        }
        if self.state != FirmwareState::Idle {
            out.push(ServerMessage::Firmware {
                at_ns: at,
                state: self.state,
            });
        }
        if self.state == FirmwareState::Alarm
            && let Some(code) = self.alarm
        {
            out.push(ServerMessage::Alarm {
                at_ns: at,
                code,
                text: alarm_text(code),
            });
        }
        for (index, cycle) in self.cycle.iter().enumerate() {
            if let (Some(phase), Ok(axis)) = (cycle.phase, u8::try_from(index)) {
                out.push(ServerMessage::Homing {
                    at_ns: at,
                    axis: Axis(axis),
                    phase,
                });
            }
        }
        out
    }
}
