//! The firmware thread of the sender source: the controller is on, an outside sender drives it through the sender ports, and
//! what the sender does and the holds it causes are written to the run's log (spec 2vw2, part A).

use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use anyhow::Result;
use machsim_core::job::Mount;
use machsim_core::stream::{SenderPeer, SenderVia, ServerMessage};
use machsim_firmware_io::{
    Config, Connected, Event, FluidNcConfig, HoldInfo, Ports, Simulator, Via, locate,
    locate_fluidnc,
};

use crate::args::Controller;
use crate::live::{Log, Plan, lock};
use crate::live_hold::{HoldRecord, Release, extend};
use crate::live_tail::Tail;

const POLL: Duration = Duration::from_millis(10);
const STOP_WAIT: Duration = Duration::from_secs(5);
/// How many lines the server keeps for a client that connects later.
const KEEP_LINES: usize = 1000;
/// The message list is cut when it is this long, down to what a late client needs.
const KEEP_MESSAGES: usize = 4000;

/// What the run of the sender source remembers besides the events and the holds.
#[derive(Default)]
pub(crate) struct SenderLog {
    /// `Sender`, `SenderLine` and `SenderAnswer` messages in order; the index of the first is `base`.
    messages: Vec<ServerMessage>,
    base: usize,
    /// The sender shown as connected.
    pub(crate) connected: Option<SenderPeer>,
    /// A sender has written a line or a realtime byte since power-on.
    pub(crate) wrote: bool,
    /// The firmware runs and the setup lines are answered.
    pub(crate) ready: bool,
    /// The mount table now: what a hold keeps when the sender ends it before any `Mount`.
    pub(crate) mounts: Vec<Mount>,
    /// What the client decided at the hold that is open.
    pub(crate) decided: Option<Release>,
}

/// What a client that follows the run is told next.
pub struct SenderUpdate {
    pub messages: Vec<ServerMessage>,
    /// The absolute index after the last message.
    pub end: usize,
    pub wrote: bool,
    pub connected: Option<SenderPeer>,
}

impl SenderLog {
    fn push(&mut self, message: ServerMessage) {
        self.messages.push(message);
        if self.messages.len() > KEEP_MESSAGES {
            let cut = self.history_start();
            self.messages.drain(..cut);
            self.base += cut;
        }
    }

    /// The index in `messages` of the oldest entry a late client gets: the last [`KEEP_LINES`] lines.
    fn history_start(&self) -> usize {
        let mut lines = 0;
        for (index, message) in self.messages.iter().enumerate().rev() {
            if matches!(message, ServerMessage::SenderLine { .. }) {
                lines += 1;
                if lines == KEEP_LINES {
                    return index;
                }
            }
        }
        0
    }

    /// The messages from the absolute index `from` on.
    pub(crate) fn since(&self, from: usize) -> SenderUpdate {
        let start = from.max(self.base) - self.base;
        SenderUpdate {
            messages: self.messages.get(start..).unwrap_or_default().to_vec(),
            end: self.base + self.messages.len(),
            wrote: self.wrote,
            connected: self.connected.clone(),
        }
    }

    /// The last [`KEEP_LINES`] lines with their answers, as a client that joins now gets them, and the index after them.
    pub(crate) fn history(&self) -> SenderUpdate {
        let start = self.history_start();
        let messages = self
            .messages
            .get(start..)
            .unwrap_or_default()
            .iter()
            .filter(|message| {
                matches!(
                    message,
                    ServerMessage::SenderLine { .. } | ServerMessage::SenderAnswer { .. }
                )
            })
            .cloned()
            .collect();
        SenderUpdate {
            messages,
            end: self.base + self.messages.len(),
            wrote: self.wrote,
            connected: self.connected.clone(),
        }
    }
}

fn peer_of(who: &Connected) -> SenderPeer {
    SenderPeer {
        via: match who.via {
            Via::Tcp => SenderVia::Tcp,
            Via::Pty => SenderVia::Pty,
        },
        peer: who.peer.clone(),
    }
}

/// Starts the firmware of the sender source (its setup lines are sent and answered before this returns).
fn start_firmware(
    (controller, firmware): (Controller, Option<&Path>),
    speed: f64,
    plan: Plan,
    events: &Path,
) -> Result<Simulator> {
    Ok(if controller == Controller::Fluidnc {
        Simulator::start_fluidnc(&FluidNcConfig {
            executable: locate_fluidnc(firmware)?,
            events: events.to_path_buf(),
            program: None,
            setup: Vec::new(),
            tap: None,
        })?
    } else {
        Simulator::start(&Config {
            executable: locate(firmware)?,
            events: events.to_path_buf(),
            speed,
            setup: plan.setup,
            probe_rules: plan.probe_rules,
            program: None,
            macros: plan.macros,
        })?
    })
}

/// Starts the firmware, lets the sender ports in and follows it until `stop`: the soft reset, the shutdown and the power
/// off (the ports disconnect their senders) come last, whatever ended the loop.
pub(crate) fn start_and_work(
    (controller, firmware): (Controller, Option<&Path>),
    speed: f64,
    plan: Plan,
    ports: &Ports,
    events: &Path,
    (log, stop): (&Arc<Mutex<Log>>, &AtomicBool),
) -> Result<()> {
    // `Ports::starting` was called before this thread began: a failed start tells the waiting senders the controller is off.
    let mut simulator = match start_firmware((controller, firmware), speed, plan, events) {
        Ok(simulator) => simulator,
        Err(error) => {
            ports.abandon_start();
            return Err(error);
        }
    };
    // Power belongs to the app: a Ctrl-F from the sender (what `machsim-ctl run` ends a run with) is not passed on.
    simulator.refuse_shutdown_from_senders();
    let mut watch = simulator.watch();
    if controller == Controller::Fluidnc {
        // FluidNC has no `Tool` state and its status line has no firmware name; the broker's own status request is for
        // grblHAL's holds.
        watch.passive();
    }
    ports.attach(&simulator);
    {
        let mut log = lock(log);
        log.rules = Some(simulator.probe_rules_path());
        log.sender.ready = true;
    }
    let result = follow(&mut simulator, &mut watch, events, (log, stop));
    simulator.flush_events();
    let stopped = simulator.stop(STOP_WAIT);
    // Power off: the TCP senders are disconnected, the ports stay bound.
    ports.detach_from(&simulator);
    stopped?;
    result
}

/// The loop: events of the firmware, what the sender did, and the holds.
fn follow(
    simulator: &mut Simulator,
    watch: &mut machsim_firmware_io::Watch,
    events: &Path,
    (log, stop): (&Arc<Mutex<Log>>, &AtomicBool),
) -> Result<()> {
    let mut tail = Tail::new(events, 0);
    let outcome = loop {
        if stop.load(Ordering::Relaxed) {
            // Stop: the firmware gets a soft reset first; what it wrote until then is read after it is shut down.
            simulator.soft_reset();
            break Ok(());
        }
        if let Some(status) = simulator.exited()? {
            break Err(anyhow::anyhow!("firmware exited early ({status})"));
        }
        extend(log, tail.poll()?);
        for event in watch.poll() {
            apply(event, log, simulator, &mut tail)?;
        }
        thread::sleep(POLL);
    };
    simulator.flush_events();
    extend(log, tail.poll()?);
    outcome
}

/// Writes what the watch saw to the log.
fn apply(
    event: Event,
    log: &Arc<Mutex<Log>>,
    simulator: &Simulator,
    tail: &mut Tail,
) -> Result<()> {
    match event {
        Event::Connected(who) => {
            let peer = peer_of(&who);
            let mut log = lock(log);
            log.sender.connected = Some(peer.clone());
            log.sender.push(ServerMessage::Sender {
                connected: Some(peer),
            });
        }
        Event::Left => {
            let mut log = lock(log);
            log.sender.connected = None;
            log.sender.push(ServerMessage::Sender { connected: None });
        }
        Event::Line { n, text } => {
            let mut log = lock(log);
            log.sender.wrote = true;
            log.sender.push(ServerMessage::SenderLine { n, text });
        }
        Event::Answer { n, answer } => {
            lock(log)
                .sender
                .push(ServerMessage::SenderAnswer { n, answer });
        }
        Event::HoldStarted(info) => hold_started(info, log, simulator, tail)?,
        Event::HoldEnded => hold_ended(log),
    }
    Ok(())
}

/// The firmware holds: what it wrote until now is read, and the hold is recorded behind those events.
fn hold_started(
    info: HoldInfo,
    log: &Arc<Mutex<Log>>,
    simulator: &Simulator,
    tail: &mut Tail,
) -> Result<()> {
    simulator.flush_events();
    extend(log, tail.poll()?);
    let mut log = lock(log);
    let at_events = log.events.len();
    log.sender.decided = None;
    log.holds.push(HoldRecord {
        info,
        at_events,
        release: None,
    });
    Ok(())
}

/// The sender ended the hold with its cycle start: the hold's record is closed with what the client decided, or with the
/// mount table as it is.
fn hold_ended(log: &Arc<Mutex<Log>>) {
    let mut log = lock(log);
    let kept = Release {
        mounts: log.sender.mounts.clone(),
        job: None,
        hand: None,
    };
    let release = log.sender.decided.take().unwrap_or(kept);
    if let Some(record) = log
        .holds
        .last_mut()
        .filter(|record| record.release.is_none())
    {
        record.release = Some(release);
    }
}
