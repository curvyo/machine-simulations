//! The tool changer: the machine stands still for the change time after every `ToolChanged`, which delays the rest of the run.
//!
//! A change at firmware time t is a wait from t to t + change time; every event after it (in file order) is moved
//! later by that time, in integer nanoseconds, so playback, seeking and the run's duration need no special case
//! (spec ed3f, ADR whf1). The `ToolChanged` itself moves to the end of the wait: the new tool is in the spindle when
//! the machine continues (Frage bm1h, default A).

use serde::{Deserialize, Serialize};

use crate::cut::ToolTable;
use crate::job::Mount;
use crate::mount::ToolPlan;
use crate::stream::WarningCode;
use crate::{FirmwareEvent, Mm, Ns, ToolNumber};

/// How the machine changes tools.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ChangerKind {
    /// By hand: no magazine, no rack.
    Manual,
    /// From a magazine of numbered slots.
    Magazine,
}

/// One magazine slot and the tool it holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Slot {
    /// The slot number, from 1.
    pub slot: u32,
    /// The tool in it.
    pub tool: ToolNumber,
}

/// Where the magazine is drawn: slot n sits at `x + (n - 1) * pitch`, `y`, `z` (mm, machine coordinates).
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Rack {
    /// X of slot 1.
    pub x: Mm,
    /// Y of every slot.
    pub y: Mm,
    /// Z of every slot.
    pub z: Mm,
    /// Distance between two slots along X.
    pub pitch: Mm,
}

impl Rack {
    /// The position of slot `slot` (1-based).
    #[must_use]
    pub fn slot_position(&self, slot: u32) -> [Mm; 3] {
        let index = f64::from(slot.saturating_sub(1));
        [Mm(self.x.0 + index * self.pitch.0), self.y, self.z]
    }
}

/// The machine's tool changer.
#[derive(Clone, Debug, PartialEq)]
pub enum Changer {
    /// Changes by hand, taking `change_time`.
    Manual {
        /// How long the machine stands still per change.
        change_time: Ns,
    },
    /// Changes from a magazine, taking `change_time`.
    Magazine {
        /// How long the machine stands still per change.
        change_time: Ns,
        /// The slots, in slot order.
        slots: Vec<Slot>,
        /// Where the magazine is drawn.
        rack: Rack,
    },
}

impl Default for Changer {
    /// The changer of a machine without a file: manual, no wait (spec m585's behaviour).
    fn default() -> Self {
        Changer::Manual { change_time: Ns(0) }
    }
}

impl Changer {
    /// The kind.
    #[must_use]
    pub fn kind(&self) -> ChangerKind {
        match self {
            Changer::Manual { .. } => ChangerKind::Manual,
            Changer::Magazine { .. } => ChangerKind::Magazine,
        }
    }

    /// How long one change takes.
    #[must_use]
    pub fn change_time(&self) -> Ns {
        match self {
            Changer::Manual { change_time } | Changer::Magazine { change_time, .. } => *change_time,
        }
    }

    /// The magazine slots; none for a manual changer.
    #[must_use]
    pub fn slots(&self) -> &[Slot] {
        match self {
            Changer::Manual { .. } => &[],
            Changer::Magazine { slots, .. } => slots,
        }
    }

    /// The rack of a magazine.
    #[must_use]
    pub fn rack(&self) -> Option<Rack> {
        match self {
            Changer::Manual { .. } => None,
            Changer::Magazine { rack, .. } => Some(*rack),
        }
    }

    /// The magazine with the tools of `assigned` laid over its slots, and the numbers of the assigned slots it does not have
    /// (spec a9j7 part C). A manual changer has no slots, so every assigned slot is unknown.
    #[must_use]
    pub fn with_slots(&self, assigned: &[Slot]) -> (Changer, Vec<u32>) {
        let mut out = self.clone();
        let mut unknown = Vec::new();
        for slot in assigned {
            match &mut out {
                Changer::Magazine { slots, .. } => {
                    match slots.iter_mut().find(|s| s.slot == slot.slot) {
                        Some(held) => held.tool = slot.tool,
                        None => unknown.push(slot.slot),
                    }
                }
                Changer::Manual { .. } => unknown.push(slot.slot),
            }
        }
        (out, unknown)
    }

    /// The slots of this magazine whose tool differs from the one `base` holds in the same slot, in slot order (spec a9j7
    /// part C): what a memory file records of an assignment.
    #[must_use]
    pub fn slots_differing(&self, base: &Changer) -> Vec<Slot> {
        self.slots()
            .iter()
            .filter(|slot| {
                base.slots()
                    .iter()
                    .find(|other| other.slot == slot.slot)
                    .is_none_or(|other| other.tool != slot.tool)
            })
            .copied()
            .collect()
    }

    /// The slot that holds `tool`, if the magazine has it.
    #[must_use]
    pub fn slot_of(&self, tool: ToolNumber) -> Option<u32> {
        self.slots()
            .iter()
            .find(|slot| slot.tool == tool)
            .map(|slot| slot.slot)
    }
}

/// Something worth telling about a change; the run goes on.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChangeWarning {
    /// What kind.
    pub code: WarningCode,
    /// For people.
    pub text: String,
}

/// One tool change on the delayed timeline.
#[derive(Clone, Debug, PartialEq)]
pub struct Change {
    /// When the machine stops for it.
    pub at: Ns,
    /// How long it stands still; the new tool is current at `at + duration`.
    pub duration: Ns,
    /// The tool before, if any.
    pub from: Option<ToolNumber>,
    /// The new tool.
    pub to: ToolNumber,
    /// The magazine slot of `to` (`None` for a manual changer or a tool outside the magazine).
    pub slot: Option<u32>,
    /// Warnings first raised by this change.
    pub warnings: Vec<ChangeWarning>,
    /// The tool the program asked for, set only when another one is mounted (spec hzak, part C).
    pub programmed: Option<ToolNumber>,
    /// The index of the change's `ToolChanged` among the delayed events.
    pub event: usize,
}

impl Change {
    /// When the new tool is current.
    #[must_use]
    pub fn end(&self) -> Ns {
        Ns(self.at.0.saturating_add(self.duration.0))
    }

    /// Whether the machine is waiting for this change at `t`.
    #[must_use]
    pub fn is_running_at(&self, t: Ns) -> bool {
        self.at <= t && t < self.end()
    }
}

/// What the customer decided at a hold of a live run, between two events (spec hzak, part C).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Intervention {
    /// The mount table from here on.
    Mounts(Vec<Mount>),
    /// This tool was put in by hand at an `M0`: no mount applies to it and the firmware's tool number stays.
    ByHand(ToolNumber),
}

/// Firmware events in, the delayed events and the changes out; fed one event at a time, so it serves a live run too.
#[derive(Clone, Debug, PartialEq)]
pub struct Timeline {
    changer: Changer,
    /// The library's tool numbers, sorted; `None` for the built-in table, where every number is the default tool.
    known: Option<Vec<ToolNumber>>,
    offset: Ns,
    /// The tool in the spindle (mounts applied).
    current: Option<ToolNumber>,
    /// The tool number the firmware has, as the program asks for it; tracked only with a start tool.
    firmware: Option<ToolNumber>,
    plan: ToolPlan,
    warned: Vec<(WarningCode, ToolNumber)>,
}

impl Default for Timeline {
    fn default() -> Self {
        Timeline::new(Changer::default(), &ToolTable::new())
    }
}

impl Timeline {
    /// A timeline at 0 for `changer` with the tools of `tools` (an empty table warns about no tool).
    #[must_use]
    pub fn new(changer: Changer, tools: &ToolTable) -> Timeline {
        let known = (tools.entries().len() > 0)
            .then(|| tools.entries().map(|(number, _)| number).collect());
        Timeline {
            changer,
            known,
            offset: Ns(0),
            current: None,
            firmware: None,
            plan: ToolPlan::default(),
            warned: Vec::new(),
        }
    }

    /// The same timeline for a run that starts with `plan.start` in the spindle and mounts tools by `plan.mounts`.
    #[must_use]
    pub fn with_plan(mut self, plan: ToolPlan) -> Timeline {
        self.current = plan.start;
        self.firmware = plan.start;
        self.plan = plan;
        self
    }

    /// The tool plan.
    #[must_use]
    pub fn plan(&self) -> &ToolPlan {
        &self.plan
    }

    /// Replaces the mount table; the next change on follows it (a mount made at a hold of a live run).
    pub fn set_mounts(&mut self, mounts: Vec<Mount>) {
        self.plan.mounts = mounts;
    }

    /// The changer.
    #[must_use]
    pub fn changer(&self) -> &Changer {
        &self.changer
    }

    /// Moves `event` by the waits so far into `events`; a `ToolChanged` also adds its change to `changes`.
    pub fn push(
        &mut self,
        event: &FirmwareEvent,
        events: &mut Vec<FirmwareEvent>,
        changes: &mut Vec<Change>,
    ) {
        let at = Ns(event.at().0.saturating_add(self.offset.0));
        let FirmwareEvent::ToolChanged {
            tool: programmed, ..
        } = *event
        else {
            events.push(event.at_time(at));
            return;
        };
        if self.plan.start.is_some() && self.firmware == Some(programmed) {
            // The firmware has this tool already: it holds no change and no tool is mounted (a recording made without
            // the start tool still has the event; it changes nothing).
            let tool = self.current.unwrap_or(programmed);
            events.push(FirmwareEvent::ToolChanged { at, tool });
            return;
        }
        self.firmware = Some(programmed);
        let tool = self.plan.mounted(programmed);
        let duration = self.changer.change_time();
        let slot = self.changer.slot_of(tool);
        let mut warnings = Vec::new();
        if self
            .known
            .as_ref()
            .is_some_and(|known| known.binary_search(&tool).is_err())
        {
            self.warn(
                WarningCode::UnknownTool,
                tool,
                format!(
                    "tool {} is not in the tool library; it cuts as a flat 6 mm end mill",
                    tool.0
                ),
                &mut warnings,
            );
        }
        if self.changer.kind() == ChangerKind::Magazine && slot.is_none() {
            self.warn(
                WarningCode::NotInMagazine,
                tool,
                format!(
                    "tool {} is in no magazine slot; it is changed by hand",
                    tool.0
                ),
                &mut warnings,
            );
        }
        changes.push(Change {
            at,
            duration,
            from: self.current,
            to: tool,
            slot,
            warnings,
            programmed: (tool != programmed).then_some(programmed),
            event: events.len(),
        });
        self.offset = Ns(self.offset.0.saturating_add(duration.0));
        self.current = Some(tool);
        events.push(FirmwareEvent::ToolChanged {
            at: Ns(at.0.saturating_add(duration.0)),
            tool,
        });
    }

    fn warn(
        &mut self,
        code: WarningCode,
        tool: ToolNumber,
        text: String,
        out: &mut Vec<ChangeWarning>,
    ) {
        if !self.warned.contains(&(code, tool)) {
            self.warned.push((code, tool));
            out.push(ChangeWarning { code, text });
        }
    }

    /// The tool in the spindle (mounts applied).
    #[must_use]
    pub fn current(&self) -> Option<ToolNumber> {
        self.current
    }

    /// Applies what the customer decided at a hold; a tool put in by hand is a change at the end of `events` (none when
    /// it is the tool in the spindle already), taking the change time like any other.
    pub fn intervene(
        &mut self,
        step: &Intervention,
        events: &mut Vec<FirmwareEvent>,
        changes: &mut Vec<Change>,
    ) {
        let tool = match step {
            Intervention::Mounts(mounts) => {
                self.set_mounts(mounts.clone());
                return;
            }
            Intervention::ByHand(tool) => *tool,
        };
        if self.current == Some(tool) {
            return;
        }
        let at = events.last().map_or(Ns(0), FirmwareEvent::at);
        let duration = self.changer.change_time();
        let slot = self.changer.slot_of(tool);
        let mut warnings = Vec::new();
        if self
            .known
            .as_ref()
            .is_some_and(|known| known.binary_search(&tool).is_err())
        {
            self.warn(
                WarningCode::UnknownTool,
                tool,
                format!(
                    "tool {} is not in the tool library; it cuts as a flat 6 mm end mill",
                    tool.0
                ),
                &mut warnings,
            );
        }
        changes.push(Change {
            at,
            duration,
            from: self.current,
            to: tool,
            slot,
            warnings,
            programmed: None,
            event: events.len(),
        });
        self.offset = Ns(self.offset.0.saturating_add(duration.0));
        self.current = Some(tool);
        events.push(FirmwareEvent::ToolChanged {
            at: Ns(at.0.saturating_add(duration.0)),
            tool,
        });
    }

    /// [`Timeline::rebase`] with the decisions of the customer: each `(index, step)` is applied before the event at
    /// `index` of `events` (those at or past the end, after the last).
    #[must_use]
    pub fn rebase_with(
        self,
        events: &[FirmwareEvent],
        steps: &[(usize, Intervention)],
    ) -> (Vec<FirmwareEvent>, Vec<Change>) {
        let (out, changes, _) = self.replay(events, steps);
        (out, changes)
    }

    /// [`Timeline::rebase_with`], and the timeline as it stands after the last event.
    #[must_use]
    pub fn replay(
        mut self,
        events: &[FirmwareEvent],
        steps: &[(usize, Intervention)],
    ) -> (Vec<FirmwareEvent>, Vec<Change>, Timeline) {
        let mut out = Vec::with_capacity(events.len());
        let mut changes = Vec::new();
        let mut steps = steps.iter().peekable();
        for (index, event) in events.iter().enumerate() {
            while let Some((_, step)) = steps.next_if(|(at, _)| *at <= index) {
                self.intervene(step, &mut out, &mut changes);
            }
            self.push(event, &mut out, &mut changes);
        }
        for (_, step) in steps {
            self.intervene(step, &mut out, &mut changes);
        }
        (out, changes, self)
    }

    /// The delayed events and the changes of a whole run.
    #[must_use]
    pub fn rebase(mut self, events: &[FirmwareEvent]) -> (Vec<FirmwareEvent>, Vec<Change>) {
        let mut out = Vec::with_capacity(events.len());
        let mut changes = Vec::new();
        for event in events {
            self.push(event, &mut out, &mut changes);
        }
        (out, changes)
    }
}
