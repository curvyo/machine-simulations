//! The steps a screenshot run takes before the picture, named as the command line names them (spec hzak).

use bevy::prelude::KeyCode;
use machsim_core::job::StockField;

use crate::controls::{Intent, key_intent};
use crate::pad_pick::PadKind;

/// A change of the job the screenshot run makes before the picture (spec hzak), as a person would with the panel.
#[derive(Clone, Debug, PartialEq)]
pub enum JobStep {
    /// Select the stock block.
    Select,
    /// Move the block's corner to X, Y (mm), as a drag would.
    Move(f64, f64),
    /// Give the block this length and width (mm), as the handles would.
    Resize(f64, f64),
    /// Show the ghost of a drag that has moved the block's corner to X, Y (mm), with its snapping, guides and label.
    Ghost(f64, f64),
    /// Type this text into a field and leave it.
    Type(StockField, String),
    /// Select the touch plate or the tool setter (spec hzak, part B).
    SelectPad(PadKind),
    /// Move the pad's centre to X, Y (mm), as a drag would.
    MovePad(PadKind, f64, f64),
    /// Show the ghost of a drag that has moved the pad's centre to X, Y (mm), with its snapping and guides.
    GhostPad(PadKind, f64, f64),
    /// Press Start of a live run and wait until it runs.
    Start,
    /// Press Stop of a live run and wait until it has ended.
    Stop,
    /// Wait this many seconds.
    Wait(f64),
    /// Switch the Laser section's Frame toggle on (spec qrdr criterion 30).
    Frame,
    /// Choose the work-zero anchor.
    Anchor(machsim_core::job::Anchor),
    /// Wait until the run holds (spec hzak, part C).
    WaitHold,
    /// Wait until a tool other than the program's is mounted.
    WaitMounted,
    /// Wait until the switch at this end of the first axis is pressed while a homing phase names the second axis
    /// (issue 90): `wait-pressed:x-min@y`.
    WaitPressed(Pressed),
    /// Open the tool picker's list.
    OpenPicker,
    /// Choose this tool in the picker, at a hold.
    Pick(u32),
    /// Press Continue with the picker's tool (`None`) or with this tool.
    Continue(Option<u32>),
    /// Choose the tool in the spindle before the start.
    StartTool(u32),
    /// Open the "Save setup as file" row (spec 2vw2 part C).
    SetupRow,
    /// Save the setup under this name, as the row would.
    SaveSetup(String),
    /// A request of the Tools tab, as a click or a key would make it (spec a9j7).
    Tools(crate::tools_edit::ToolsIntent),
    /// The text of the open Save as name field of the Tools tab.
    ToolsName(String),
}

/// What a step of a script waits for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Wait {
    /// Only the time.
    Time,
    /// A state of the live run.
    State(machsim_core::stream::LiveState),
    /// A hold.
    Hold,
    /// A mounted tool.
    Mounted,
    /// A pressed switch during homing.
    Pressed(Pressed),
}

/// A switch pressed while homing still drives another axis: `switch` pressed, the firmware homing, `homing` in a phase.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Pressed {
    /// The axis and end of the switch.
    pub switch: (machsim_core::Axis, machsim_core::switch::End),
    /// The axis whose homing phase is still on.
    pub homing: machsim_core::Axis,
}

impl Pressed {
    /// `x-min@y`: the axis letter, `min` or `max`, `@` and the letter of the axis still homing.
    fn named(text: &str) -> Option<Pressed> {
        use machsim_core::switch::End;
        let axis = |letter: &str| {
            ["x", "y", "z"]
                .iter()
                .position(|l| *l == letter)
                .and_then(|i| u8::try_from(i).ok())
                .map(machsim_core::Axis)
        };
        let (switch, homing) = text.trim().split_once('@')?;
        let (letter, end) = switch.split_once('-')?;
        let end = match end {
            "min" => End::Min,
            "max" => End::Max,
            _ => return None,
        };
        Some(Pressed {
            switch: (axis(letter)?, end),
            homing: axis(homing)?,
        })
    }

    /// Whether `homing`, the app's homing state, is at this moment.
    #[must_use]
    pub fn now(self, homing: &crate::homing_view::HomingShown) -> bool {
        homing.firmware == machsim_core::homing::FirmwareState::Home
            && homing.pressed.contains(&self.switch)
            && homing
                .phases
                .get(usize::from(self.homing.0))
                .is_some_and(Option::is_some)
    }
}

/// The step a `--screenshot-job` value names: `select`, `move:<x>,<y>`, `resize:<length>,<width>`,
/// `type:<x|y|length|width|thickness>=<text>`, `wait:<seconds>`, `wait-pressed:<axis>-<min|max>@<axis>`, ...
#[must_use]
pub fn job_step_named(text: &str) -> Option<JobStep> {
    let pair = |value: &str| {
        let (a, b) = value.split_once(',')?;
        Some((a.trim().parse::<f64>().ok()?, b.trim().parse::<f64>().ok()?))
    };
    match text.split_once(':') {
        None if text == "select" => Some(JobStep::Select),
        Some(("move", value)) => pair(value).map(|(x, y)| JobStep::Move(x, y)),
        Some(("resize", value)) => pair(value).map(|(l, w)| JobStep::Resize(l, w)),
        Some(("ghost", value)) => pair(value).map(|(x, y)| JobStep::Ghost(x, y)),
        Some(("plate", value)) => pair(value).map(|(x, y)| JobStep::MovePad(PadKind::Plate, x, y)),
        Some(("setter", value)) => {
            pair(value).map(|(x, y)| JobStep::MovePad(PadKind::Setter, x, y))
        }
        Some(("ghost-plate", value)) => {
            pair(value).map(|(x, y)| JobStep::GhostPad(PadKind::Plate, x, y))
        }
        Some(("ghost-setter", value)) => {
            pair(value).map(|(x, y)| JobStep::GhostPad(PadKind::Setter, x, y))
        }
        Some(("wait", value)) => value.trim().parse::<f64>().ok().map(JobStep::Wait),
        Some(("wait-pressed", value)) => Pressed::named(value).map(JobStep::WaitPressed),
        Some(("anchor", value)) => machsim_core::job::Anchor::from_name(value).map(JobStep::Anchor),
        None if text == "select-plate" => Some(JobStep::SelectPad(PadKind::Plate)),
        None if text == "select-setter" => Some(JobStep::SelectPad(PadKind::Setter)),
        None if text == "frame" => Some(JobStep::Frame),
        None if text == "start" => Some(JobStep::Start),
        None if text == "wait-hold" => Some(JobStep::WaitHold),
        None if text == "wait-mounted" => Some(JobStep::WaitMounted),
        None if text == "open-picker" => Some(JobStep::OpenPicker),
        None if text == "continue" => Some(JobStep::Continue(None)),
        Some(("continue", value)) => value
            .trim()
            .parse()
            .ok()
            .map(|n| JobStep::Continue(Some(n))),
        Some(("pick", value)) => value.trim().parse().ok().map(JobStep::Pick),
        Some(("tool", value)) => value.trim().parse().ok().map(JobStep::StartTool),
        None if text == "stop" => Some(JobStep::Stop),
        None if text == "setup-row" => Some(JobStep::SetupRow),
        Some(("save-setup", name)) => Some(JobStep::SaveSetup(name.to_owned())),
        _ if text.starts_with("tools-") => tools_step(text),
        Some(("type", value)) => {
            let (key, typed) = value.split_once('=')?;
            let field = crate::job_edit::FIELDS
                .into_iter()
                .find(|f| f.key() == key)?;
            Some(JobStep::Type(field, typed.to_owned()))
        }
        _ => None,
    }
}

/// The Tools tab's steps: `tools-select:<n>`, `tools-draft:<field>=<text>` (typed, not committed), `tools-type:<field>=<text>`
/// (typed and committed), `tools-kind:<flat|ball|v>`, `tools-add`, `tools-copy`, `tools-remove`, `tools-undo`, `tools-save`,
/// `tools-save-as`, `tools-name:<text>`, `tools-save-named:<name>`, `tools-load:<name>`, `tools-new`, `tools-slot:<slot>=<tool>`,
/// `tools-use`, `tools-forget`, `tools-tick:<on|off>`.
fn tools_step(text: &str) -> Option<JobStep> {
    use crate::tools_edit::ToolsIntent as T;
    use crate::tools_fields::ToolField;
    use machsim_core::stream::ToolShape;
    let field = |value: &str| {
        let (key, typed) = value.split_once('=')?;
        Some((ToolField::named(key)?, typed.to_owned()))
    };
    let (name, value) = text.split_once(':').unwrap_or((text, ""));
    let intent = match name {
        "tools-select" => T::Select(value.trim().parse().ok()?),
        "tools-draft" => field(value).map(|(f, t)| T::Draft(f, t))?,
        "tools-type" => field(value).map(|(f, t)| T::Typed(f, t))?,
        "tools-kind" => T::Kind(match value {
            "flat" => ToolShape::Flat,
            "ball" => ToolShape::Ball,
            "v" => ToolShape::V,
            _ => return None,
        }),
        "tools-add" => T::Add,
        "tools-copy" => T::Copy,
        "tools-remove" => T::Remove,
        "tools-undo" => T::Undo,
        "tools-save" => T::Save,
        "tools-save-as" => T::SaveAs,
        "tools-save-named" => T::SaveNamed(value.to_owned()),
        "tools-load" => T::Load(value.to_owned()),
        "tools-new" => T::New,
        "tools-slot" => {
            let (slot, tool) = value.split_once('=')?;
            T::Slot(slot.trim().parse().ok()?, tool.trim().parse().ok()?)
        }
        "tools-use" => T::UseForMachine,
        "tools-forget" => T::ForgetForMachine,
        "tools-tick" => T::Tick(match value {
            "on" => true,
            "off" => false,
            _ => return None,
        }),
        "tools-name" => return Some(JobStep::ToolsName(value.to_owned())),
        _ => return None,
    };
    Some(JobStep::Tools(intent))
}

/// The request of a key named on the command line (`f`, `0`, `1`, `3`, `7`, ...: the letter or digit of the key).
#[must_use]
pub fn key_named(name: &str) -> Option<Intent> {
    let key = match name.to_ascii_lowercase().as_str() {
        "log" => return Some(Intent::ToggleLog),
        "enter" => return Some(Intent::ServerPrimary),
        "f" => KeyCode::KeyF,
        "t" => KeyCode::KeyT,
        "s" => KeyCode::KeyS,
        "m" => KeyCode::KeyM,
        "g" => KeyCode::KeyG,
        "p" => KeyCode::KeyP,
        "l" => KeyCode::KeyL,
        "tab" => KeyCode::Tab,
        "0" => KeyCode::Digit0,
        "1" => KeyCode::Digit1,
        "3" => KeyCode::Digit3,
        "7" => KeyCode::Digit7,
        _ => return None,
    };
    key_intent(key, false)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::homing_view::HomingShown;
    use machsim_core::Axis;
    use machsim_core::homing::{FirmwareState, Phase};
    use machsim_core::switch::End;

    #[test]
    fn wait_pressed_names_a_switch_and_the_axis_still_homing() {
        let x_min = Pressed {
            switch: (Axis(0), End::Min),
            homing: Axis(1),
        };
        assert_eq!(
            job_step_named("wait-pressed:x-min@y"),
            Some(JobStep::WaitPressed(x_min))
        );
        for wrong in [
            "wait-pressed:x-min",
            "wait-pressed:a-min@y",
            "wait-pressed:x-low@y",
            "wait-pressed:x-min@w",
        ] {
            assert_eq!(job_step_named(wrong), None, "{wrong}");
        }
        // Pressed while Y seeks: the moment; Y done, the cycle over or the switch released: not.
        let mut homing = HomingShown {
            pressed: vec![(Axis(0), End::Min)],
            firmware: FirmwareState::Home,
            phases: [Some(Phase::Seek), Some(Phase::Seek), None],
            ..HomingShown::default()
        };
        assert!(x_min.now(&homing));
        homing.phases[1] = None;
        assert!(!x_min.now(&homing));
        homing.phases[1] = Some(Phase::Seek);
        homing.firmware = FirmwareState::Idle;
        assert!(!x_min.now(&homing));
        homing.firmware = FirmwareState::Home;
        homing.pressed.clear();
        assert!(!x_min.now(&homing));
    }
}
