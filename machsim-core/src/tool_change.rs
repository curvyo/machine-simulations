//! What the tool change of grblHAL asks of a setup (spec zr2q): the mode the setup lines select and the `G10 L2 P9` line that
//! gives the core's own handler (`$341` 1 to 3) the setter's position, or the parameter lines a macro changer reads.

use crate::Mm;
use crate::changer::ChangerKind;
use crate::config::MachineConfig;

/// The coordinate system number of G59.3 for `G10 L2 P<n>` (G54 is 1; `P8` is G59.2).
const G59_3: u32 = 9;

/// Why a mode cannot run on a machine file.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum Refusal {
    /// The machine has no tool setter to touch off on.
    #[error(
        "`$341={0}` needs a tool setter: the machine file has no `[tool_setter]` with a `touch_off_z`"
    )]
    NoSetter(u8),
    /// The setter has no `touch_off_z`.
    #[error(
        "`$341={0}` needs the key `touch_off_z` in `[tool_setter]` of the machine file (machine Z of the setter's touch-off position, mm)"
    )]
    NoTouchOffZ(u8),
    /// The machine has a magazine; the core's handler has none (a macro changer is spec zr2q part B).
    #[error(
        "`$341={0}` is the firmware's tool change without a magazine, and the machine file has a magazine without a `macro`"
    )]
    Magazine(u8),
    /// The machine changes tools with a macro; the firmware answers a `$341` line there with `error:53`.
    #[error(
        "`$341={0}` is the firmware's own tool change; this machine changes tools with a macro (`[changer] macro`), and the firmware refuses that setting with error:53"
    )]
    Macro(u8),
}

/// The mode a setup selects: the value of the last line `$341=<n>` in `lines`, and the index of that line. `None` when no
/// line sets it (the firmware's own default, 0, stays).
#[must_use]
pub fn mode_of<'a>(lines: impl IntoIterator<Item = &'a str>) -> Option<(u8, usize)> {
    let mut found = None;
    for (index, line) in lines.into_iter().enumerate() {
        let compact: String = line.chars().filter(|c| !c.is_whitespace()).collect();
        if let Some(value) = compact.strip_prefix("$341=")
            && let Ok(mode) = value.parse::<u8>()
        {
            found = Some((mode, index));
        }
    }
    found
}

/// The setup line that gives G59.3 the setter's position for `mode`, if `mode` is 2 or 3 (the modes that go there); `None` for
/// every other mode (no line).
///
/// # Errors
/// [`Refusal`]: `mode` 1 to 3 on a magazine machine, or 2 and 3 without a setter or its `touch_off_z`. `config` is `None`
/// for a machine without a machine file.
pub fn setup_line(config: Option<&MachineConfig>, mode: u8) -> Result<Option<String>, Refusal> {
    if !(1..=3).contains(&mode) {
        return Ok(None);
    }
    if config.is_some_and(|config| config.changer.kind() == ChangerKind::Magazine) {
        return Err(Refusal::Magazine(mode));
    }
    if mode == 1 {
        return Ok(None);
    }
    let setter = config
        .and_then(|config| config.setter)
        .ok_or(Refusal::NoSetter(mode))?;
    let Mm(z) = config
        .and_then(|config| config.touch_off_z)
        .ok_or(Refusal::NoTouchOffZ(mode))?;
    // Adding 0.0 turns a negative zero into a plain one.
    let [x, y, z] = [setter.x.0, setter.y.0, z].map(|value| value + 0.0);
    Ok(Some(format!("G10 L2 P{G59_3} X{x:.3} Y{y:.3} Z{z:.3}")))
}

/// The setup lines of a macro changer (spec zr2q part B, Frage wap6 default D): the rack's numbers as named global parameters and,
/// for every tool, `#<1000 + tool>` = its slot number (the first slot that holds it), which the hand-written `tc.macro` reads.
///
/// `found` is the `$341` the setup lines select, if one does. `Ok(None)` for a machine that has no macro (the core's own modes
/// apply, see [`setup_line`]).
///
/// # Errors
/// [`Refusal::Macro`]: the machine has a macro and a line sets `$341`.
pub fn macro_setup(
    config: Option<&MachineConfig>,
    found: Option<u8>,
) -> Result<Option<Vec<String>>, Refusal> {
    let Some(config) = config.filter(|config| config.changer_macro.is_some()) else {
        return Ok(None);
    };
    if let Some(mode) = found {
        return Err(Refusal::Macro(mode));
    }
    let mut lines = Vec::new();
    if let Some(rack) = config.changer.rack() {
        // Adding 0.0 turns a negative zero into a plain one.
        for (name, Mm(value)) in [
            ("_tc_rack_x", rack.x),
            ("_tc_rack_y", rack.y),
            ("_tc_rack_z", rack.z),
            ("_tc_pitch", rack.pitch),
        ] {
            lines.push(format!("#<{name}>={}", value + 0.0));
        }
    }
    // A tool may stand in two slots (a spare); the first one is its slot, as `Changer::slot_of` says, so a later line would
    // only win over it in the firmware.
    let mut seen = Vec::new();
    for slot in config.changer.slots() {
        if !seen.contains(&slot.tool) {
            seen.push(slot.tool);
            lines.push(format!("#{}={}", 1000 + slot.tool.0, slot.slot));
        }
    }
    Ok(Some(lines))
}
