//! Play, pause, speed and seek over a run, and the feed of a live run, as stream messages (with the stock they cut).
//!
//! Time is a value: the caller passes the wall time that passed (`advance`) or the events that
//! arrived (`push`); nothing here reads a clock.

use crate::cut::{StockRun, ToolTable};
use crate::stock::{CellRect, Stock};
use crate::stream::{
    ClientMessage, Control, ErrorCode, FORMAT_VERSION, MachineInfo, ServerMessage, Source,
    SpeedFactor, StockInfo, ToolInfo,
};
use crate::{ApplyError, FirmwareEvent, Machine, MachineState, Mm, Ns, Run, Steps};

/// Positions are sampled at most this often in simulated time (10 ms).
const SAMPLE_NS: u64 = 10_000_000;
/// Speed `max` advances this much simulated time per call (1 s).
const MAX_CHUNK_NS: u64 = 1_000_000_000;

/// Why a live feed was refused.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum PlaybackError {
    /// An event does not fit the machine.
    #[error(transparent)]
    Apply(#[from] ApplyError),
    /// An event is earlier than the one before it.
    #[error("an event is earlier than the event before it")]
    OutOfOrder,
}

/// Whether the position at the end of a stretch is sent.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Last {
    /// Only grid points.
    Skip,
    /// Also the end, when the tool moved since the last `Position`.
    IfChanged,
    /// Also the end, always.
    Always,
}

/// A run being played to one client, or a live run being followed.
#[derive(Clone, Debug)]
pub struct Playback {
    machine: Machine,
    events: Vec<FirmwareEvent>,
    live: bool,
    state: MachineState,
    next: usize,
    now: Ns,
    playing: bool,
    speed: SpeedFactor,
    ended: bool,
    sent: Option<Vec<Steps>>,
    /// First and last step of a recorded run: the span in which every wall tick sends a `Position`.
    motion: Option<(Ns, Ns)>,
    tools: ToolTable,
    /// The stock as cut up to `now`, if the run has one.
    stock: Option<StockRun>,
    /// The uncut stock, the start of every seek.
    stock_start: Option<StockRun>,
    /// Events before this index are already in `stock`.
    stock_next: usize,
}

fn check(machine: &Machine, events: &[FirmwareEvent]) -> Result<(), ApplyError> {
    for event in events {
        if let FirmwareEvent::Step { at, axes, .. } = *event
            && let Some(axis) = axes.axes().find(|axis| machine.axis(*axis).is_none())
        {
            return Err(ApplyError::UnknownAxis { at, axis });
        }
    }
    Ok(())
}

impl Playback {
    /// Plays a recorded run, paused at 0 at speed 1.
    ///
    /// # Errors
    /// [`ApplyError`] when an event does not fit the machine.
    pub fn recorded(run: &Run) -> Result<Playback, ApplyError> {
        check(run.machine(), run.events())?;
        Ok(Playback::new(
            run.machine().clone(),
            run.events().to_vec(),
            false,
        ))
    }

    /// Follows a live run on `machine`; events come in through [`Playback::push`].
    #[must_use]
    pub fn live(machine: Machine) -> Playback {
        Playback::new(machine, Vec::new(), true)
    }

    fn new(machine: Machine, events: Vec<FirmwareEvent>, live: bool) -> Playback {
        let state = MachineState::new(&machine);
        let mut steps = events
            .iter()
            .filter(|event| matches!(event, FirmwareEvent::Step { .. }))
            .map(FirmwareEvent::at);
        let first = steps.next();
        let motion = first.map(|first| (first, steps.next_back().unwrap_or(first)));
        Playback {
            motion,
            machine,
            events,
            live,
            state,
            next: 0,
            now: Ns(0),
            playing: false,
            speed: SpeedFactor::Factor(1.0),
            ended: false,
            sent: None,
            tools: ToolTable::new(),
            stock: None,
            stock_start: None,
            stock_next: 0,
        }
    }

    /// The same playback with a tool table and, unless `None`, a stock that the run cuts (call before `begin`).
    #[must_use]
    pub fn with_cutting(mut self, stock: Option<Stock>, tools: ToolTable) -> Playback {
        let run = stock.map(|stock| StockRun::new(&self.machine, stock, tools.clone()));
        self.stock_start.clone_from(&run);
        self.stock = run;
        self.stock_next = 0;
        self.tools = tools;
        self
    }

    /// The stock as cut so far, if the run has one.
    #[must_use]
    pub fn stock(&self) -> Option<&Stock> {
        self.stock.as_ref().map(StockRun::stock)
    }

    /// The `Hello` for this source.
    #[must_use]
    pub fn hello(&self) -> ServerMessage {
        ServerMessage::Hello {
            format_version: FORMAT_VERSION,
            source: if self.live {
                Source::Live
            } else {
                Source::Recorded
            },
            machine: MachineInfo::from(&self.machine),
            duration_ns: (!self.live).then(|| self.duration()),
            controls: if self.live {
                Vec::new()
            } else {
                vec![Control::Play, Control::Pause, Control::Speed, Control::Seek]
            },
            stock: self.stock().map(StockInfo::from),
            tools: self
                .tools
                .entries()
                .map(|(number, tool)| ToolInfo::new(number, &tool))
                .collect(),
        }
    }

    /// A late client of a live run: feeds `history` (the events the next [`Playback::push`] brings) into the stock
    /// at once and returns the whole grid as one `StockDelta`; the push then sends positions without deltas.
    pub fn catch_up_stock(&mut self, history: &[FirmwareEvent]) -> Vec<ServerMessage> {
        let Some(run) = &mut self.stock else {
            return Vec::new();
        };
        // invariant: the live feed checks every event against the machine before it is pushed; a bad event here
        // is refused by that push as well.
        let _ = run.feed(history);
        run.take_changes();
        self.stock_next = self.events.len() + history.len();
        let at = history.last().map_or(self.now, FirmwareEvent::at);
        self.full_grid(at).into_iter().collect()
    }

    fn full_grid(&self, at: Ns) -> Option<ServerMessage> {
        let stock = self.stock()?;
        Some(Playback::delta(stock, stock.full(), at))
    }

    fn delta(stock: &Stock, rect: CellRect, at: Ns) -> ServerMessage {
        ServerMessage::StockDelta {
            at_ns: at,
            i0: rect.i0,
            j0: rect.j0,
            w: rect.w,
            h: rect.h,
            // invariant: the rectangles come from the stock itself and fit its grid.
            heights_um: stock.cells(rect).unwrap_or_default(),
        }
    }

    /// The first messages after `Hello`: `State` (recorded runs only) and `Position` at 0.
    pub fn begin(&mut self) -> Vec<ServerMessage> {
        let mut out = if self.live {
            Vec::new()
        } else {
            vec![self.state_message()]
        };
        out.extend(self.run_to(Ns(0), true, Last::Always));
        out
    }

    /// The time of the last event of a recorded run; 0 for a live run and an empty one.
    #[must_use]
    pub fn duration(&self) -> Ns {
        self.events.last().map_or(Ns(0), FirmwareEvent::at)
    }

    /// The simulated time the playback has reached.
    #[must_use]
    pub fn now(&self) -> Ns {
        self.now
    }

    /// Whether the clock runs.
    #[must_use]
    pub fn is_playing(&self) -> bool {
        self.playing
    }

    /// Playing at speed `max`: the caller should call [`Playback::advance`] again without waiting.
    #[must_use]
    pub fn wants_immediate(&self) -> bool {
        self.playing && self.speed == SpeedFactor::Max
    }

    fn state_message(&self) -> ServerMessage {
        ServerMessage::State {
            playing: self.playing,
            speed: self.speed,
            at_ns: self.now,
        }
    }

    fn error(code: ErrorCode, text: &str) -> Vec<ServerMessage> {
        vec![ServerMessage::Error {
            code,
            text: text.to_owned(),
        }]
    }

    /// Answers one control message.
    pub fn handle(&mut self, message: &ClientMessage) -> Vec<ServerMessage> {
        if self.live {
            return Playback::error(
                ErrorCode::Unsupported,
                "a live run cannot be played, paused, sped up or searched",
            );
        }
        match message {
            ClientMessage::Play => {
                self.playing = !self.ended;
                vec![self.state_message()]
            }
            ClientMessage::Pause => {
                self.playing = false;
                vec![self.state_message()]
            }
            ClientMessage::Speed { factor } => {
                if let SpeedFactor::Factor(value) = factor
                    && !(value.is_finite() && *value > 0.0)
                {
                    return Playback::error(
                        ErrorCode::BadMessage,
                        "speed must be a positive number or \"max\"",
                    );
                }
                self.speed = *factor;
                vec![self.state_message()]
            }
            ClientMessage::Seek { at_ns } => match u64::try_from(*at_ns) {
                Ok(at) => self.seek(Ns(at)),
                Err(_) => Playback::error(ErrorCode::BadMessage, "seek time must not be negative"),
            },
        }
    }

    /// Replays from 0 to `at` (clamped to the end) and sends the path with a `Reset` in front.
    fn seek(&mut self, at: Ns) -> Vec<ServerMessage> {
        let target = at.min(self.duration());
        self.state = MachineState::new(&self.machine);
        self.next = 0;
        self.now = Ns(0);
        self.sent = None;
        self.ended = false;
        let mut out = vec![ServerMessage::Reset { at_ns: target }];
        if let Some(start) = &self.stock_start {
            let mut run = start.clone();
            let count = self.events.partition_point(|event| event.at() <= target);
            // invariant: a recorded run's events were checked against the machine when it was loaded.
            let _ = run.feed(&self.events[..count]);
            run.take_changes();
            self.stock = Some(run);
            self.stock_next = count;
            out.extend(self.full_grid(target));
        }
        out.extend(self.run_to(Ns(0), false, Last::Always));
        if target > Ns(0) {
            out.extend(self.run_to(target, false, Last::Always));
        }
        out.push(self.state_message());
        out
    }

    /// Lets `wall` nanoseconds of wall time pass: advances simulated time by `wall` times the
    /// speed (at `max` by a fixed chunk) while playing.
    #[allow(
        clippy::cast_precision_loss,
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss
    )]
    pub fn advance(&mut self, wall: Ns) -> Vec<ServerMessage> {
        if !self.playing || self.live {
            return Vec::new();
        }
        let wanted = match self.speed {
            // Wall deltas are far below 2^53 ns; the product is positive, `as` saturates.
            SpeedFactor::Factor(factor) => Ns(self.now.0 + (wall.0 as f64 * factor).round() as u64),
            SpeedFactor::Max => Ns(self.now.0 / SAMPLE_NS * SAMPLE_NS + MAX_CHUNK_NS),
        };
        let duration = self.duration();
        let target = wanted.min(duration);
        let at_end = target >= duration;
        let last = if at_end {
            Last::Always
        } else if self.speed == SpeedFactor::Max {
            Last::Skip
        } else if self
            .motion
            .is_some_and(|(first, last)| target >= first && self.now <= last)
        {
            // Slow motion stays smooth: one `Position` per tick even between two step pulses.
            Last::Always
        } else {
            Last::IfChanged
        };
        let mut out = self.run_to(target, true, last);
        if at_end {
            self.ended = true;
            self.playing = false;
            out.push(ServerMessage::Ended { at_ns: duration });
        }
        out
    }

    /// Feeds events of a live run (time order, equal times allowed).
    ///
    /// # Errors
    /// [`PlaybackError`] for an event that does not fit the machine or is out of order; nothing is taken then.
    pub fn push(&mut self, events: &[FirmwareEvent]) -> Result<Vec<ServerMessage>, PlaybackError> {
        let Some(last) = events.last() else {
            return Ok(Vec::new());
        };
        let mut previous = self.events.last().map(FirmwareEvent::at);
        for event in events {
            if previous.is_some_and(|previous| event.at() < previous) {
                return Err(PlaybackError::OutOfOrder);
            }
            previous = Some(event.at());
        }
        check(&self.machine, events)?;
        self.events.extend_from_slice(events);
        Ok(self.run_to(last.at(), true, Last::IfChanged))
    }

    /// The live run is over: `Ended` once.
    pub fn end_live(&mut self) -> Vec<ServerMessage> {
        if self.ended {
            return Vec::new();
        }
        self.ended = true;
        vec![ServerMessage::Ended { at_ns: self.now }]
    }

    /// Plays from `now` to `target`: the grid points in between and, per `last`, the end.
    fn run_to(&mut self, target: Ns, out_of_travel: bool, last: Last) -> Vec<ServerMessage> {
        let mut out = Vec::new();
        loop {
            let grid = Ns((self.now.0 / SAMPLE_NS + 1) * SAMPLE_NS);
            let busy = self
                .events
                .get(self.next)
                .is_some_and(|event| event.at() <= target);
            let stop = if busy { grid.min(target) } else { target };
            self.apply_until(stop, out_of_travel, &mut out);
            self.now = stop;
            if stop == target && last == Last::Always {
                self.position(true, &mut out);
            } else if stop == grid || (stop == target && last == Last::IfChanged) {
                self.position(false, &mut out);
            }
            if stop >= target {
                return out;
            }
        }
    }

    fn apply_until(&mut self, stop: Ns, out_of_travel: bool, out: &mut Vec<ServerMessage>) {
        while let Some(&event) = self.events.get(self.next)
            && event.at() <= stop
        {
            self.next += 1;
            if let Some(run) = &mut self.stock
                && self.next > self.stock_next
            {
                // invariant: every step's axes were checked against the machine when the events came in.
                let _ = run.apply(&event);
                self.stock_next = self.next;
            }
            match event {
                FirmwareEvent::Spindle { at, on, ccw, rpm } => out.push(ServerMessage::Spindle {
                    at_ns: at,
                    on,
                    ccw,
                    rpm,
                }),
                FirmwareEvent::Coolant { at, flood, mist } => out.push(ServerMessage::Coolant {
                    at_ns: at,
                    flood,
                    mist,
                }),
                FirmwareEvent::ToolChanged { at, tool } => {
                    out.push(ServerMessage::Tool { at_ns: at, tool });
                }
                FirmwareEvent::Step { .. } | FirmwareEvent::Idle { .. } => {}
            }
            // invariant: every step's axes were checked against the machine when the events came in.
            if let Ok(reports) = self.state.apply(&event)
                && out_of_travel
            {
                out.extend(
                    reports
                        .into_iter()
                        .map(|report| ServerMessage::OutOfTravel {
                            at_ns: report.at,
                            axis: report.axis,
                            position: report.position,
                        }),
                );
            }
        }
    }

    /// A `Position` (unless nothing moved and `force` is off), then a `StockDelta` if cells changed since the last one.
    fn position(&mut self, force: bool, out: &mut Vec<ServerMessage>) {
        let changed = self
            .stock
            .as_mut()
            .map_or(CellRect::EMPTY, StockRun::take_changes);
        if !force && changed.is_empty() && self.sent.as_deref() == Some(self.state.steps()) {
            return;
        }
        self.sent = Some(self.state.steps().to_vec());
        let position = self.state.position();
        let axis = |index: usize| position.get(index).copied().unwrap_or(Mm(0.0));
        out.push(ServerMessage::Position {
            at_ns: self.now,
            x: axis(0),
            y: axis(1),
            z: axis(2),
        });
        if let Some(stock) = self.stock()
            && !changed.is_empty()
        {
            out.push(Playback::delta(stock, changed, self.now));
        }
    }
}
