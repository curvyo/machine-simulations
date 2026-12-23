//! `UseTools`, `ForgetTools` and `SetSlots` (spec a9j7 parts B and C): what the machine remembers of its tools. The memory file is
//! written only here and by `SaveTools` with `use_for_machine`; the run does not restart for `UseTools` and `ForgetTools`.

use machsim_core::changer::{ChangerKind, Slot};
use machsim_core::config::MachineTools;
use machsim_core::playback::Playback;
use machsim_core::stream::{ErrorCode, MachineToolsInfo, ServerMessage};

use crate::change::{Current, How, Run, apply};
use crate::memory;
use crate::setup::Setup;

/// Why a request about the memory is refused: the code of `Error` and its text.
pub type Refusal = (ErrorCode, String);

fn refused(refusal: Refusal) -> Vec<ServerMessage> {
    vec![ServerMessage::Error {
        code: refusal.0,
        text: refusal.1,
    }]
}

/// The setup in force and the key of its memory file.
fn loaded(current: &Current) -> Result<(Setup, String), Refusal> {
    let setup = Setup::load(&current.request).map_err(|text| (ErrorCode::Save, text))?;
    let key = setup.memory_key.clone().ok_or_else(|| {
        let text = if setup.machine.laser().is_some() {
            "a laser has no tools"
        } else {
            // The memory file is named by the machine file's name; only letters, digits, `-`, `_` and `.` make a safe file name.
            "this machine's file name has characters other than letters, digits, - _ . so it cannot remember tools; rename the machine file"
        };
        (ErrorCode::Unsupported, text.to_owned())
    })?;
    Ok((setup, key))
}

/// Tells both playbacks and the client what the machine remembers now.
fn announce(
    current: &mut Current,
    playback: &mut Playback,
    info: MachineToolsInfo,
) -> ServerMessage {
    let available = memory::listing(&current.request.dir);
    playback.set_machine_tools(info.clone(), available.clone());
    current
        .playback
        .set_machine_tools(info.clone(), available.clone());
    ServerMessage::MachineTools {
        machine_tools: info,
        available,
    }
}

/// Writes the memory file of the machine: the library in force (saved and clean) and the slots that differ from the machine file.
///
/// # Errors
/// A laser, no library, a library that is not saved, or the system's reason that the file could not be written.
pub fn remember(current: &mut Current, playback: &mut Playback) -> Result<ServerMessage, Refusal> {
    let (setup, key) = loaded(current)?;
    let Some(library) = setup.hello.library.clone() else {
        return Err((ErrorCode::Save, "no tool library to remember".to_owned()));
    };
    let Some(name) = library.name.clone().filter(|_| !library.dirty) else {
        return Err((ErrorCode::Save, "save the tool library first".to_owned()));
    };
    let memory = MachineTools {
        tools: name.clone(),
        slots: setup.changer.slots_differing(&setup.file_changer),
    };
    memory::write(&current.request.dir, &key, &memory).map_err(|text| (ErrorCode::Save, text))?;
    // The file holds the assignment now.
    current.request.slots = None;
    let info = MachineToolsInfo {
        key,
        tools: Some(name),
        slots: setup.changer.slots().to_vec(),
        slots_dirty: false,
        tools_from: setup.hello.machine_tools.and_then(|info| info.tools_from),
    };
    Ok(announce(current, playback, info))
}

/// `UseTools`: the library in use becomes the machine's, together with its changed slots.
pub fn use_tools(current: &mut Current, playback: &mut Playback) -> Vec<ServerMessage> {
    match remember(current, playback) {
        Ok(message) => vec![message],
        Err(refusal) => refused(refusal),
    }
}

/// `ForgetTools`: the memory file is deleted; the run keeps the library and the slots it has, as unsaved values.
pub fn forget_tools(current: &mut Current, playback: &mut Playback) -> Vec<ServerMessage> {
    let (setup, key) = match loaded(current) {
        Ok(loaded) => loaded,
        Err(refusal) => return refused(refusal),
    };
    if let Err(text) = memory::delete(&current.request.dir, &key) {
        return refused((ErrorCode::Save, text));
    }
    // What was remembered stays in force until the setup is read again: the names are the run's own now.
    current
        .request
        .names
        .tools
        .clone_from(&setup.hello.config.tools);
    let differs = setup.changer.slots() != setup.file_changer.slots();
    current.request.slots = differs.then(|| setup.changer.slots().to_vec());
    let info = MachineToolsInfo {
        key,
        tools: None,
        slots: setup.file_changer.slots().to_vec(),
        slots_dirty: differs,
        tools_from: setup.hello.machine_tools.and_then(|info| info.tools_from),
    };
    vec![announce(current, playback, info)]
}

/// `SetSlots`: the assignment of the magazine, laid over the machine file's slots; the run restarts with it.
pub fn set_slots(
    current: &mut Current,
    run: &Run<'_>,
    slots: &[Slot],
    playback: &mut Playback,
) -> Vec<ServerMessage> {
    let setup = match Setup::load(&current.request) {
        Ok(setup) => setup,
        Err(text) => return refused((ErrorCode::Tools, text)),
    };
    let file = &setup.file_changer;
    if file.kind() != ChangerKind::Magazine {
        return refused((
            ErrorCode::Tools,
            "this machine has no magazine: there is no slot to assign".to_owned(),
        ));
    }
    for (at, slot) in slots.iter().enumerate() {
        if !(1..=99).contains(&slot.tool.0) {
            return refused((
                ErrorCode::Tools,
                format!(
                    "slot {}: tool {} is outside 1 to 99",
                    slot.slot, slot.tool.0
                ),
            ));
        }
        if !file.slots().iter().any(|held| held.slot == slot.slot) {
            return refused((
                ErrorCode::Tools,
                format!(
                    "slot {}: the magazine has {} slots, numbered from 1",
                    slot.slot,
                    file.slots().len()
                ),
            ));
        }
        if slots[..at].iter().any(|seen| seen.slot == slot.slot) {
            return refused((
                ErrorCode::Tools,
                format!("slot {} is given twice", slot.slot),
            ));
        }
    }
    let (assigned, _) = file.with_slots(slots);
    if assigned.slots() == setup.changer.slots() {
        return Vec::new();
    }
    let mut request = current.request.clone();
    request.slots = Some(assigned.slots().to_vec());
    apply(current, run, request, How::Tools, playback)
}
