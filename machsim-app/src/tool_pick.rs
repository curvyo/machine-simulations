//! The tool picker of spec hzak part C as plain functions of the folded state: which tools it offers, which one it
//! shows, what it may do now, and the keys that move it. The Hold card and the Tool section draw it.

use bevy::prelude::Resource;
use machsim_core::job::JobValues;
use machsim_core::stream::{HoldReason, LiveState, Source, ToolShape};

use crate::model::{HoldShown, Sim};

/// The tooltip of the picker while the tool cannot change (spec hzak criterion 39).
pub const FIXED: &str = "the tool changes at a hold or before the start";
/// Tools a run without a tool library offers: every number is the default flat 6 mm end mill.
const BUILT_IN_TOOLS: u32 = 9;

/// One tool the picker offers.
#[derive(Clone, Debug, PartialEq)]
pub struct Choice {
    /// The tool number.
    pub number: u32,
    /// `T3  ball 3 mm`.
    pub label: String,
    /// `T3  ball 3 mm  Ball end mill 3 mm`, for the line that names the tool the program asks for.
    pub full: String,
    /// The tip shape, for the silhouette.
    pub shape: ToolShape,
}

/// What the picker does now.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    /// At a hold: it chooses what `Continue` mounts.
    Hold,
    /// Before the start: it sets the job's start tool.
    Start,
    /// Otherwise: shown, and disabled with [`FIXED`] (or the reason the job cannot change).
    Fixed(&'static str),
}

/// The picker's own state: whether its list is open, and the tool chosen for the hold that is open now.
#[derive(Resource, Clone, Debug, Default, PartialEq)]
pub struct ToolPicker {
    /// The list is open.
    pub open: bool,
    /// The tool chosen at the hold; `None` shows the preset.
    pub chosen: Option<u32>,
    seen: Option<HoldShown>,
}

/// The tools the picker offers: the library's, lowest number first.
#[must_use]
pub fn choices(sim: &Sim) -> Vec<Choice> {
    let Some(info) = &sim.info else {
        return Vec::new();
    };
    if info.tools.is_empty() {
        return (1..=BUILT_IN_TOOLS)
            .map(|number| Choice {
                number,
                label: format!("T{number}  flat 6 mm"),
                full: format!("T{number}  flat 6 mm  default"),
                shape: ToolShape::Flat,
            })
            .collect();
    }
    let mut tools: Vec<_> = info.tools.iter().collect();
    tools.sort_by_key(|tool| tool.number);
    tools
        .into_iter()
        .map(|tool| Choice {
            number: tool.number.0,
            label: format!(
                "T{}  {}",
                tool.number.0,
                crate::setup_panel::kind_and_size(tool)
            ),
            full: format!(
                "T{}  {}  {}",
                tool.number.0,
                crate::setup_panel::kind_and_size(tool),
                tool.name.as_deref().unwrap_or("")
            )
            .trim_end()
            .to_owned(),
            shape: tool.kind,
        })
        .collect()
}

/// What the picker does in this state of the run.
#[must_use]
pub fn mode(sim: &Sim) -> Mode {
    if sim.hold.is_some() {
        return Mode::Hold;
    }
    if let Err(reason) = sim.job_editable() {
        // A live run that runs: the tool changes at a hold; the job's own reason otherwise.
        return Mode::Fixed(if sim.live.is_some() && sim.info.is_some() {
            FIXED
        } else {
            reason
        });
    }
    let recorded_at_start = sim
        .info
        .as_ref()
        .is_some_and(|info| info.source == Source::Recorded)
        && sim.at.0 == 0
        && !sim.playing;
    let live_before_start = matches!(sim.live, Some(LiveState::Setup | LiveState::Ended));
    if recorded_at_start || live_before_start {
        Mode::Start
    } else {
        Mode::Fixed(FIXED)
    }
}

/// The tool a hold presets: the one the mount table puts in, or at a program pause the one in the spindle.
#[must_use]
pub fn preset(hold: &HoldShown) -> Option<u32> {
    match hold.reason {
        HoldReason::ToolChange => hold.suggested.or(hold.to),
        HoldReason::ProgramPause => hold.from,
        HoldReason::FeedHold => None,
    }
}

/// Whether the choice differs from what the program asks for: the run will now differ from the program.
#[must_use]
pub fn differs(hold: &HoldShown, tool: Option<u32>) -> bool {
    match hold.reason {
        HoldReason::ToolChange => tool != hold.to,
        HoldReason::ProgramPause => tool != hold.from,
        HoldReason::FeedHold => false,
    }
}

/// The job with `tool` as the start tool.
#[must_use]
pub fn with_start_tool(values: &JobValues, tool: u32) -> JobValues {
    JobValues {
        start_tool: Some(tool),
        ..values.clone()
    }
}

/// The tool in the spindle as the Tools tab names it at a hold: `T1  flat 6 mm`, or `none` before the first tool.
#[must_use]
pub fn mounted_label(sim: &Sim) -> String {
    let Some(tool) = sim.tool else {
        return "none".to_owned();
    };
    choices(sim)
        .into_iter()
        .find(|choice| choice.number == tool)
        .map_or_else(|| format!("T{tool}"), |choice| choice.label)
}

impl ToolPicker {
    /// A new hold starts over: the list is closed and the preset shows.
    pub fn sync(&mut self, sim: &Sim) {
        if self.seen != sim.hold {
            self.seen = sim.hold;
            self.chosen = None;
            self.open = false;
        }
    }

    /// The tool the picker shows: the choice, else the hold's preset, else the tool in the spindle.
    #[must_use]
    pub fn selected(&self, sim: &Sim) -> Option<u32> {
        match &sim.hold {
            Some(hold) => self.chosen.or_else(|| preset(hold)),
            // The open start-tool list: the row the keys moved to, else the tool in the spindle.
            None if self.open => self.chosen.or(sim.tool),
            None => sim.tool,
        }
    }

    /// Up (`-1`) or Down (`1`): the neighbouring tool of the list, staying at its ends.
    pub fn step(&mut self, sim: &Sim, delta: i32) {
        let list = choices(sim);
        let current = self.selected(sim);
        let at = list
            .iter()
            .position(|choice| Some(choice.number) == current);
        let next = match at {
            Some(at) => at
                .saturating_add_signed(delta.signum() as isize)
                .min(list.len().saturating_sub(1)),
            None => 0,
        };
        if let Some(choice) = list.get(next) {
            self.chosen = Some(choice.number);
        }
    }

    /// A digit key: the tool with that number, if the picker offers it.
    pub fn digit(&mut self, sim: &Sim, digit: u32) {
        if choices(sim).iter().any(|choice| choice.number == digit) {
            self.chosen = Some(digit);
        }
    }
}

/// The keys of the picker (spec hzak criteria 38 and 39): at a hold Enter continues with the picker's tool; with the
/// start-tool list open Enter sets the start tool; Up and Down and the digits choose a tool, Esc closes the list.
pub fn picker_keys(
    keys: bevy::prelude::Res<bevy::prelude::ButtonInput<bevy::prelude::KeyCode>>,
    hover: bevy::prelude::Res<crate::scene::UiHover>,
    sim: bevy::prelude::Res<Sim>,
    column: bevy::prelude::Res<crate::left_column::LeftColumn>,
    mut picker: bevy::prelude::ResMut<ToolPicker>,
    mut intents: bevy::prelude::ResMut<crate::controls::Intents>,
    mut job_intents: bevy::prelude::ResMut<crate::stock_edit::JobIntents>,
) {
    use bevy::prelude::KeyCode;
    picker.sync(&sim);
    let at_hold = sim.hold.is_some();
    // The start-tool list is drawn in the Tools tab: another tab (key or click) or a hidden column closes it.
    if picker.open && !at_hold && !column.shows(&sim, crate::left_column::LeftTab::Tools) {
        picker.open = false;
        picker.chosen = None;
    }
    if !at_hold && !picker.open && picker.chosen.is_some() {
        picker.chosen = None;
    }
    let listing = !at_hold && picker.open && mode(&sim) == Mode::Start;
    if !(at_hold || listing) {
        // The list belongs to a state that is over (the run started, a hold went): it is closed with it.
        if picker.open && !matches!(mode(&sim), Mode::Start) {
            picker.open = false;
            picker.chosen = None;
        }
        return;
    }
    if hover.keyboard {
        return;
    }
    for key in keys.get_just_pressed() {
        match key {
            KeyCode::Enter | KeyCode::NumpadEnter if at_hold && sim.sender.is_some() => {
                // Cycle start belongs to the sender: Enter says which tool is mounted.
                if let Some(tool) = picker.selected(&sim) {
                    intents.0.push(crate::controls::Intent::Mount(tool));
                }
            }
            KeyCode::Enter | KeyCode::NumpadEnter if at_hold => {
                intents
                    .0
                    .push(crate::controls::Intent::Continue(picker.selected(&sim)));
            }
            KeyCode::Enter | KeyCode::NumpadEnter => {
                if let Some(tool) = picker.selected(&sim) {
                    job_intents
                        .0
                        .push(crate::job_edit::JobIntent::StartTool(tool));
                }
                picker.open = false;
                picker.chosen = None;
            }
            KeyCode::Escape => {
                picker.open = false;
                if listing {
                    picker.chosen = None;
                }
            }
            KeyCode::ArrowUp => picker.step(&sim, -1),
            KeyCode::ArrowDown => picker.step(&sim, 1),
            KeyCode::Digit1 | KeyCode::Numpad1 => picker.digit(&sim, 1),
            KeyCode::Digit2 | KeyCode::Numpad2 => picker.digit(&sim, 2),
            KeyCode::Digit3 | KeyCode::Numpad3 => picker.digit(&sim, 3),
            KeyCode::Digit4 | KeyCode::Numpad4 => picker.digit(&sim, 4),
            KeyCode::Digit5 | KeyCode::Numpad5 => picker.digit(&sim, 5),
            KeyCode::Digit6 | KeyCode::Numpad6 => picker.digit(&sim, 6),
            KeyCode::Digit7 | KeyCode::Numpad7 => picker.digit(&sim, 7),
            KeyCode::Digit8 | KeyCode::Numpad8 => picker.digit(&sim, 8),
            KeyCode::Digit9 | KeyCode::Numpad9 => picker.digit(&sim, 9),
            _ => {}
        }
    }
}
