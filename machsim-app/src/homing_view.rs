//! What the app shows of the switches and of homing: the folded `Switch`, `Firmware`, `Homing`, `Homed`, `Alarm` and
//! `PowerCut` messages, and the words made of them (spec anjs parts A1 and A2, ux-notes "Chip", "Lines under the chip",
//! "Readout").

use machsim_core::homing::{FirmwareState, Phase};
use machsim_core::stream::ServerMessage;
use machsim_core::switch::{End, Kind, Switch, axis_letter};
use machsim_core::{Axis, Mm};

/// The switches that are pressed, the firmware's state, the phase of each axis, the axes homed, and the alarm.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct HomingShown {
    /// The pressed switches.
    pub pressed: Vec<(Axis, End)>,
    /// The firmware's state.
    pub firmware: FirmwareState,
    /// A `Firmware` message came since the last `Hello`.
    pub firmware_seen: bool,
    /// The phase of each of X, Y, Z while a homing cycle runs.
    pub phases: [Option<Phase>; 3],
    /// The phase of the latest `Homing` message.
    pub latest: Option<Phase>,
    /// The axes of the last successful cycle.
    pub homed: Vec<Axis>,
    /// The latest alarm: code and text.
    pub alarm: Option<(u32, String)>,
    /// The axes of this cycle that have no switch in the machine model, in the order their cycle reached them.
    pub unswitched: Vec<Axis>,
    /// The shut-off switch that took the power from the motors, and where its axis stands (spec anjs part A2).
    pub power_cut: Option<(Axis, End, Mm)>,
}

impl HomingShown {
    /// Folds one message; `switches` are the machine's. Other messages change nothing.
    pub fn fold(&mut self, message: &ServerMessage, switches: &[Switch]) {
        match message {
            ServerMessage::Switch {
                axis, end, pressed, ..
            } => {
                self.pressed.retain(|(a, e)| (a, e) != (axis, end));
                if *pressed {
                    self.pressed.push((*axis, *end));
                    self.pressed.sort_by_key(|(a, e)| (*a, *e));
                }
            }
            ServerMessage::Firmware { state, .. } => {
                self.firmware_seen = true;
                if *state == FirmwareState::Home {
                    self.phases = [None; 3];
                    self.latest = None;
                    self.unswitched.clear();
                } else if self.firmware == FirmwareState::Home {
                    self.phases = [None; 3];
                    self.latest = None;
                }
                if *state != FirmwareState::Alarm {
                    self.alarm = None;
                }
                self.firmware = *state;
            }
            ServerMessage::Homing { axis, phase, .. } => {
                // The axes of one phase move together: an axis in another phase has finished (Z's pull-off before the
                // seek of X and Y) and no longer belongs to the chip.
                for (index, slot) in self.phases.iter_mut().enumerate() {
                    if index != usize::from(axis.0) && slot.is_some_and(|other| other != *phase) {
                        *slot = None;
                    }
                }
                if let Some(slot) = self.phases.get_mut(usize::from(axis.0)) {
                    *slot = Some(*phase);
                }
                self.latest = Some(*phase);
                let has_switch = switches.iter().any(|switch| switch.axis == *axis);
                if !has_switch && !self.unswitched.contains(axis) {
                    self.unswitched.push(*axis);
                }
            }
            ServerMessage::Homed { axes, ok, .. } if *ok => self.homed.clone_from(axes),
            ServerMessage::Alarm { code, text, .. } => self.alarm = Some((*code, text.clone())),
            ServerMessage::PowerCut {
                axis,
                end,
                position,
                ..
            } => self.power_cut = Some((*axis, *end, *position)),
            _ => {}
        }
    }

    /// A `Reset` or a `Hello`: everything starts over (the replay that follows tells it again).
    pub fn clear(&mut self) {
        *self = HomingShown::default();
    }

    /// The word the chip adds after its state, `None` while the firmware is idle or running; `Motors off` once a shut-off
    /// switch took the power from the motors (spec anjs part A2), after the state's word.
    #[must_use]
    pub fn chip_word(&self) -> Option<String> {
        match (self.state_word(), self.power_cut) {
            (Some(word), Some(_)) => Some(format!("{word} \u{b7} Motors off")),
            (None, Some(_)) => Some("Motors off".to_owned()),
            (word, None) => word,
        }
    }

    fn state_word(&self) -> Option<String> {
        match self.firmware {
            FirmwareState::Idle | FirmwareState::Run => None,
            FirmwareState::Home => {
                let Some(latest) = self.latest else {
                    return Some("Homing".to_owned());
                };
                let axes: Vec<String> = self
                    .phases
                    .iter()
                    .enumerate()
                    .filter(|(_, phase)| **phase == Some(latest))
                    .map(|(index, _)| letter(index))
                    .collect();
                Some(format!(
                    "Homing {} \u{b7} {}",
                    axes.join(" "),
                    latest.word()
                ))
            }
            FirmwareState::Alarm => Some(match &self.alarm {
                Some((code, _)) => format!("Alarm {code}"),
                None => "Alarm".to_owned(),
            }),
            other => {
                let name = other.name();
                let mut chars = name.chars();
                chars
                    .next()
                    .map(|first| first.to_uppercase().chain(chars).collect())
            }
        }
    }

    /// The line under the chip, if there is one: the motors' power cut, no switch for a homing axis, or the alarm. `live`:
    /// the run is one the app can stop and start again (the power cut says so).
    #[must_use]
    pub fn line(&self, live: bool) -> Option<Line> {
        if let Some((axis, end, position)) = self.power_cut {
            return Some(self.power_cut_line(axis, end, position, live));
        }
        if self.firmware == FirmwareState::Alarm
            && let Some((code, text)) = &self.alarm
        {
            return Some(Line {
                error: true,
                text: format!("ALARM {code} \u{b7} {text}"),
            });
        }
        if self.firmware == FirmwareState::Home && !self.unswitched.is_empty() {
            let names: Vec<String> = self
                .unswitched
                .iter()
                .map(|axis| axis_letter(*axis).to_uppercase())
                .collect();
            let text = if let [only] = self.unswitched.as_slice() {
                machsim_core::homing::without_switch_text(*only)
            } else if let [first @ .., last] = names.as_slice() {
                format!(
                    "No switch on {} and {last} in this machine's model: homing cannot find one; the firmware drives them on until each stops with its own alarm.",
                    first.join(", ")
                )
            } else {
                return None;
            };
            return Some(Line { error: false, text });
        }
        None
    }

    /// The line of a power cut: what happened, the firmware's own alarm when it raised one, and what to do next.
    fn power_cut_line(&self, axis: Axis, end: End, position: Mm, live: bool) -> Line {
        let letter = axis_letter(axis).to_uppercase();
        let cut = format!(
            "Motor power cut: the shut-off switch {letter} {} at {letter} {:.3}.",
            end.name(),
            position.0
        );
        let next = if live {
            " Stop, then Start switches the machine on again."
        } else {
            ""
        };
        let text = match (self.firmware, &self.alarm) {
            (FirmwareState::Alarm, Some((code, text))) => {
                format!("ALARM {code} \u{b7} {text} {cut}{next}")
            }
            _ => {
                format!("{cut} The controller is still on and believes the machine moved on.{next}")
            }
        };
        Line { error: true, text }
    }

    /// The Homed row: `X Y Z`, or `no` until a cycle succeeded.
    #[must_use]
    pub fn homed_text(&self) -> Option<String> {
        if self.homed.is_empty() {
            return None;
        }
        Some(
            self.homed
                .iter()
                .map(|axis| axis_letter(*axis).to_uppercase())
                .collect::<Vec<_>>()
                .join(" "),
        )
    }

    /// The Switches row: the pressed ones in axis order (`X\u{2212}`, `Z+`), or `None` for none.
    #[must_use]
    pub fn switches_text(&self) -> Option<String> {
        if self.pressed.is_empty() {
            return None;
        }
        Some(
            self.pressed
                .iter()
                .map(|(axis, end)| {
                    format!(
                        "{}{}",
                        axis_letter(*axis).to_uppercase(),
                        if *end == End::Min { '\u{2212}' } else { '+' }
                    )
                })
                .collect::<Vec<_>>()
                .join(" "),
        )
    }

    /// The Firmware row: `Idle`, `Run`, `Home`, `Alarm 9`.
    #[must_use]
    pub fn firmware_text(&self) -> String {
        match (self.firmware, &self.alarm) {
            (FirmwareState::Alarm, Some((code, _))) => format!("Alarm {code}"),
            (state, _) => {
                let name = state.name();
                let mut chars = name.chars();
                chars.next().map_or_else(String::new, |first| {
                    first.to_uppercase().chain(chars).collect()
                })
            }
        }
    }
}

fn letter(index: usize) -> String {
    u8::try_from(index).map_or_else(
        |_| String::new(),
        |index| axis_letter(Axis(index)).to_uppercase(),
    )
}

/// The firmware's answer to `$H` when homing is off (Grbl error 5, "homing cycle is not enabled").
const HOMING_OFF_ANSWER: &str = "error:5";

/// The line for a `$H` the firmware refused on a machine without home switches (Frage 8jfp): `text` is the latest line of
/// the sender, `answer` what the firmware said to it.
#[must_use]
pub fn refused_line(text: &str, answer: Option<&str>, switches: &[Switch]) -> Option<Line> {
    let homing = text
        .trim()
        .get(..2)
        .is_some_and(|start| start.eq_ignore_ascii_case("$H"));
    let has_home_switch = switches.iter().any(|switch| switch.kind == Kind::Limit);
    (homing && answer == Some(HOMING_OFF_ANSWER) && !has_home_switch).then(|| Line {
        error: false,
        text: format!(
            "The firmware refused $H ({HOMING_OFF_ANSWER}): this machine has no home switches, so homing is off ($22=0)."
        ),
    })
}

/// The line under the chip now: the alarm or the missing switch of a running cycle, else the refused `$H` while it is the
/// sender's latest line.
#[must_use]
pub fn line_of(sim: &crate::model::Sim) -> Option<Line> {
    let live = sim
        .info
        .as_ref()
        .is_some_and(|info| info.source == machsim_core::stream::Source::Live);
    sim.homing.line(live).or_else(|| {
        let row = sim.received.back()?;
        let info = sim.info.as_ref()?;
        refused_line(&row.text, row.answer.as_deref(), &info.switches)
    })
}

/// A line under the chip.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Line {
    /// Error colour and icon (an alarm), else the warning's.
    pub error: bool,
    /// The words.
    pub text: String,
}

/// The tooltip of a switch marker: `Home switch X− at X −1 mm (assumed)`.
#[must_use]
pub fn tooltip(switch: &Switch, assumed: bool) -> String {
    machsim_core::switch::describe(switch, assumed)
}

#[cfg(test)]
mod tests {
    use super::*;
    use machsim_core::Ns;

    #[test]
    fn a_refused_homing_line_names_the_answer_and_the_missing_switches() {
        let line = refused_line("$H", Some("error:5"), &[]).unwrap();
        assert!(!line.error);
        assert_eq!(
            line.text,
            "The firmware refused $H (error:5): this machine has no home switches, so homing is off ($22=0)."
        );
        assert!(refused_line(" $hx ", Some("error:5"), &[]).is_some());
        // Another answer, another line, or a machine with switches: nothing to say.
        assert_eq!(refused_line("$H", Some("error:9"), &[]), None);
        assert_eq!(refused_line("$H", None, &[]), None);
        assert_eq!(refused_line("G0 X1", Some("error:5"), &[]), None);
        let switch = Switch::home(Axis(0), End::Min, machsim_core::Mm(-1.0));
        assert_eq!(refused_line("$H", Some("error:5"), &[switch]), None);
    }

    fn homing(axis: u8, phase: Phase) -> ServerMessage {
        ServerMessage::Homing {
            at_ns: Ns(0),
            axis: Axis(axis),
            phase,
        }
    }

    fn firmware(state: FirmwareState) -> ServerMessage {
        ServerMessage::Firmware {
            at_ns: Ns(0),
            state,
        }
    }

    #[test]
    fn the_chip_names_the_axes_in_the_latest_phase() {
        let mut shown = HomingShown::default();
        assert_eq!(shown.chip_word(), None);
        shown.fold(&firmware(FirmwareState::Home), &[]);
        assert_eq!(shown.chip_word().as_deref(), Some("Homing"));
        shown.fold(&homing(2, Phase::Seek), &[]);
        assert_eq!(shown.chip_word().as_deref(), Some("Homing Z \u{b7} seek"));
        shown.fold(&homing(0, Phase::Seek), &[]);
        shown.fold(&homing(1, Phase::Seek), &[]);
        assert_eq!(
            shown.chip_word().as_deref(),
            Some("Homing X Y Z \u{b7} seek")
        );
        shown.fold(&firmware(FirmwareState::Idle), &[]);
        assert_eq!(shown.chip_word(), None);
    }

    #[test]
    fn the_chip_does_not_name_an_axis_that_finished_in_an_earlier_phase() {
        // VF1's `$H`: Z seek, pull-off, locate, pull-off; then X and Y.
        let mut shown = HomingShown::default();
        shown.fold(&firmware(FirmwareState::Home), &[]);
        for phase in [Phase::Seek, Phase::PullOff, Phase::Locate, Phase::PullOff] {
            shown.fold(&homing(2, phase), &[]);
        }
        shown.fold(&homing(0, Phase::Seek), &[]);
        shown.fold(&homing(1, Phase::Seek), &[]);
        assert_eq!(shown.chip_word().as_deref(), Some("Homing X Y \u{b7} seek"));
        shown.fold(&homing(0, Phase::PullOff), &[]);
        assert_eq!(
            shown.chip_word().as_deref(),
            Some("Homing X \u{b7} pull-off")
        );
        shown.fold(&homing(1, Phase::PullOff), &[]);
        assert_eq!(
            shown.chip_word().as_deref(),
            Some("Homing X Y \u{b7} pull-off")
        );
    }

    #[test]
    fn the_missing_switch_line_reads_as_a_sentence_for_one_two_and_three_axes() {
        let mut shown = HomingShown::default();
        shown.fold(&firmware(FirmwareState::Home), &[]);
        shown.fold(&homing(2, Phase::Seek), &[]);
        assert_eq!(
            shown.line(true).unwrap().text,
            machsim_core::homing::without_switch_text(Axis(2))
        );
        shown.fold(&homing(0, Phase::Seek), &[]);
        shown.fold(&homing(1, Phase::Seek), &[]);
        assert_eq!(
            shown.line(true).unwrap().text,
            "No switch on Z, X and Y in this machine's model: homing cannot find one; the firmware drives them on until each stops with its own alarm."
        );
    }

    #[test]
    fn an_alarm_is_a_line_until_the_state_leaves_it() {
        let mut shown = HomingShown::default();
        shown.fold(
            &ServerMessage::Alarm {
                at_ns: Ns(0),
                code: 1,
                text: "Hard limit".to_owned(),
            },
            &[],
        );
        shown.fold(&firmware(FirmwareState::Alarm), &[]);
        assert_eq!(shown.chip_word().as_deref(), Some("Alarm 1"));
        let line = shown.line(true).unwrap();
        assert!(line.error && line.text == "ALARM 1 \u{b7} Hard limit");
        shown.fold(&firmware(FirmwareState::Idle), &[]);
        assert_eq!(shown.line(true), None);
    }

    #[test]
    fn an_axis_without_a_switch_makes_the_warning_line_until_the_cycle_ends() {
        let mut shown = HomingShown::default();
        shown.fold(&firmware(FirmwareState::Home), &[]);
        shown.fold(&homing(2, Phase::Seek), &[]);
        shown.fold(&homing(0, Phase::Seek), &[]);
        let line = shown.line(true).unwrap();
        assert!(
            !line.error
                && line
                    .text
                    .starts_with("No switch on Z and X in this machine's model")
        );
        shown.fold(&firmware(FirmwareState::Idle), &[]);
        assert_eq!(shown.line(true), None);
    }

    #[test]
    fn the_rows_say_pressed_switches_and_homed_axes() {
        let mut shown = HomingShown::default();
        assert_eq!((shown.homed_text(), shown.switches_text()), (None, None));
        shown.fold(
            &ServerMessage::Switch {
                at_ns: Ns(0),
                axis: Axis(2),
                end: End::Max,
                pressed: true,
            },
            &[],
        );
        shown.fold(
            &ServerMessage::Switch {
                at_ns: Ns(0),
                axis: Axis(0),
                end: End::Min,
                pressed: true,
            },
            &[],
        );
        assert_eq!(shown.switches_text().as_deref(), Some("X\u{2212} Z+"));
        shown.fold(
            &ServerMessage::Homed {
                at_ns: Ns(0),
                axes: vec![Axis(0), Axis(1), Axis(2)],
                ok: true,
            },
            &[],
        );
        assert_eq!(shown.homed_text().as_deref(), Some("X Y Z"));
        assert_eq!(shown.firmware_text(), "Idle");
    }
}
