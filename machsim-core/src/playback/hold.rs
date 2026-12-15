//! The holds of a playback (spec hzak, part C): the clock of a recorded run stops at a manual tool change that asks for
//! `Continue`, and the messages of the holds of a live run.

use crate::changer::{Change, Changer, ChangerKind};
use crate::mount::{ToolPlan, suggested};
use crate::stream::{ClientMessage, Control, ErrorCode, HoldReason, ServerMessage};
use crate::{Ns, ToolNumber, lines};

use super::Playback;

/// Why a tool cannot be mounted.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum ToolCheckError {
    /// The run has a tool library and the tool is not in it.
    #[error("tool {0} is not in the tool library")]
    NotInLibrary(u32),
    /// The run has no tool library and the number is not one a job may name.
    #[error("tool {0} is not a tool number (1 to 99)")]
    OutOfRange(u32),
}

/// The tools a job may name.
const TOOLS: std::ops::RangeInclusive<u32> = 1..=99;

/// Which changes of a recorded run stop the clock, and how far the clock has come.
#[derive(Clone, Debug, Default)]
pub(super) struct Holds {
    /// The job asks to stop at a manual tool change.
    confirm: bool,
    /// The machine's changer is manual.
    manual: bool,
    /// Changes before this index have been passed (their `Continue` is given, or a seek went beyond them).
    next: usize,
    /// The clock stands at the change `next`.
    held: bool,
}

impl Holds {
    pub(super) fn of(plan: &ToolPlan, changer: &Changer) -> Holds {
        Holds {
            confirm: plan.confirm,
            manual: changer.kind() == ChangerKind::Manual,
            next: 0,
            held: false,
        }
    }

    fn enabled(&self) -> bool {
        self.confirm && self.manual
    }
}

/// The hold a recorded run stands at.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HoldInfo {
    /// When the clock stopped.
    pub at: Ns,
    /// The tool in the spindle.
    pub from: Option<ToolNumber>,
    /// The tool the program asks for.
    pub programmed: ToolNumber,
    /// The tool the mount table puts in.
    pub suggested: ToolNumber,
}

impl Playback {
    /// The control messages the source accepts.
    pub(super) fn controls(&self) -> Vec<Control> {
        if self.idle {
            return Vec::new();
        }
        if self.live {
            let mut controls = vec![Control::Start, Control::Stop];
            if self.sender.is_some() {
                controls.push(Control::Mount);
            } else if self.live_holds {
                controls.push(Control::Continue);
            }
            return controls;
        }
        let mut controls = vec![Control::Play, Control::Pause, Control::Speed, Control::Seek];
        if lines::has_lines(&self.events) {
            controls.push(Control::SeekLine);
        }
        if self.holds.enabled() {
            controls.push(Control::Continue);
        }
        controls
    }

    /// The change the clock must not pass yet: the next one of a run that holds at its changes.
    fn gate(&self) -> Option<&Change> {
        if self.live || !self.holds.enabled() {
            return None;
        }
        self.changes.get(self.holds.next)
    }

    /// Whether the event at `index` waits for a `Continue`.
    pub(super) fn blocked(&self, index: usize) -> bool {
        self.gate().is_some_and(|change| index >= change.event)
    }

    /// Whether the change at `index` has not been passed because it waits for a `Continue`.
    pub(super) fn change_blocked(&self, index: usize) -> bool {
        self.gate().is_some() && index >= self.holds.next
    }

    /// `target` cut at the next hold, and whether the clock reaches it.
    pub(super) fn cap_at_hold(&self, target: Ns) -> (Ns, bool) {
        match self.gate() {
            Some(change) if target >= change.at && !self.holds.held => {
                (change.at.max(self.now), true)
            }
            _ => (target, false),
        }
    }

    /// The clock stands at the hold: it stops, and the client is told.
    pub(super) fn reach_hold(&mut self, out: &mut Vec<ServerMessage>) {
        self.playing = false;
        self.holds.held = true;
        if let Some(info) = self.hold() {
            out.push(ServerMessage::Hold {
                at_ns: info.at,
                reason: HoldReason::ToolChange,
                from: info.from,
                to: Some(info.programmed),
                suggested: Some(info.suggested),
                line: None,
            });
        }
        out.push(self.state_message());
    }

    /// The hold the clock stands at, if any.
    #[must_use]
    pub fn hold(&self) -> Option<HoldInfo> {
        if !self.holds.held {
            return None;
        }
        let change = self.changes.get(self.holds.next)?;
        Some(HoldInfo {
            at: change.at,
            from: change.from,
            programmed: change.programmed.unwrap_or(change.to),
            suggested: change.to,
        })
    }

    /// Whether `tool` can be mounted: a number of a job, in the library when there is one.
    ///
    /// # Errors
    /// [`ToolCheckError`]: the tool is not in the library, or (without a library) not a tool number.
    pub fn check_tool(&self, tool: u32) -> Result<(), ToolCheckError> {
        if self.tools.entries().len() == 0 {
            if TOOLS.contains(&tool) {
                Ok(())
            } else {
                Err(ToolCheckError::OutOfRange(tool))
            }
        } else if self.tools.contains(ToolNumber(tool)) {
            Ok(())
        } else {
            Err(ToolCheckError::NotInLibrary(tool))
        }
    }

    /// `Continue` without a tool: the clock goes on from the hold. `Play` does the same.
    pub(super) fn continue_run(&mut self, tool: Option<u32>) -> Vec<ServerMessage> {
        let Some(info) = self.hold() else {
            return Playback::error(ErrorCode::NotHeld, "nothing is held");
        };
        if let Some(tool) = tool {
            if let Err(error) = self.check_tool(tool) {
                return Playback::error(ErrorCode::BadMessage, &error.to_string());
            }
            if tool != info.suggested.0 {
                return Playback::error(
                    ErrorCode::Unsupported,
                    "another tool is mounted by the server, which starts the run over with it",
                );
            }
        }
        self.holds.held = false;
        self.holds.next += 1;
        self.playing = true;
        vec![self.state_message()]
    }

    /// The client's run starts over at the hold at `at` and goes on: the path up to the hold as a seek sends it, then the
    /// clock runs (a mount was added, the server made this playback with it).
    pub fn resume_after_hold(&mut self, at: Ns) -> Vec<ServerMessage> {
        let mut out = self.seek(at);
        self.holds.next += 1;
        self.playing = true;
        out.push(self.state_message());
        out
    }

    /// A `Seek` to `target` puts the clock before the holds at or after it.
    pub(super) fn reset_holds(&mut self, target: Ns) {
        self.holds.held = false;
        self.holds.next = self.changes.partition_point(|change| change.at < target);
    }

    /// The `Tool` of the start tool at time 0; none without one.
    pub(super) fn start_tool_message(&self) -> Option<ServerMessage> {
        self.plan.start.map(|tool| ServerMessage::Tool {
            at_ns: Ns(0),
            tool,
            programmed: None,
        })
    }

    /// The `Hold` of a live run: the sender waits at an `M6` to `to` (line `line`) or at an `M0`.
    #[must_use]
    pub fn live_hold(
        &self,
        reason: HoldReason,
        to: Option<u32>,
        line: Option<u32>,
    ) -> ServerMessage {
        ServerMessage::Hold {
            at_ns: self.now,
            reason,
            from: self.state.tool(),
            to: to.map(ToolNumber),
            suggested: match reason {
                HoldReason::ToolChange => to.map(|to| ToolNumber(suggested(&self.plan.mounts, to))),
                HoldReason::ProgramPause | HoldReason::FeedHold => None,
            },
            line,
        }
    }

    /// Takes the job's `confirm`: whether a manual change stops the clock from now on.
    pub(super) fn follow_confirm(&mut self, confirm: bool) {
        if confirm && !self.holds.confirm {
            // The changes the clock has passed were not asked about; only those ahead are.
            self.holds.next = self.changes.partition_point(|change| change.at < self.now);
            self.holds.held = false;
        }
        self.holds.confirm = confirm;
    }

    /// The tool in the spindle now (mounts applied).
    #[must_use]
    pub fn tool(&self) -> Option<ToolNumber> {
        self.state.tool()
    }

    /// Replaces the mount table (a mount made at a hold of a live run); later changes follow it.
    pub fn set_mounts(&mut self, mounts: Vec<crate::job::Mount>) {
        self.plan.mounts.clone_from(&mounts);
        self.timeline.set_mounts(mounts);
    }

    /// `Play` of a held run goes on like `Continue`; everything else is the control's own answer.
    pub(super) fn play_or_continue(
        &mut self,
        message: &ClientMessage,
    ) -> Option<Vec<ServerMessage>> {
        match message {
            ClientMessage::Continue { tool } => Some(self.continue_run(*tool)),
            ClientMessage::Play if self.holds.held => Some(self.continue_run(None)),
            _ => None,
        }
    }
}
