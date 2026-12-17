//! What the start screen sends: the controller and play rows, the sender fields, the summary line and the `Open` message
//! (spec s9ke part B criteria 31 to 33, spec 2vw2 part B criteria 28 and 29), and what a recent setup needs to open.
//!
//! Pure, like [`crate::start_screen`].

use machsim_core::open::{OpenField, listen_address, no_sender_reason};
use machsim_core::recent::RecentSetup;
use machsim_core::stream::{ClientMessage, ControllerId, Pace, PaceKind, SenderRequest};

use crate::model::Sim;
use crate::start_screen::{Choice, Play, StartScreen};

/// The tooltip of a controller that cannot take the machine's setter and plate.
pub const NEEDS_GRBLHAL: &str = "this machine's setter and plate need grblHAL";
/// The state of a controller that is not built.
pub const NOT_BUILT: &str = "not built";
/// The state of the machine's own controller.
pub const MACHINES_OWN: &str = "machine's";
/// The error under the TCP field.
pub const NOT_LOOPBACK: &str = "not a loopback address: tick Reachable from the network";
/// The warning under the checkbox, as the Connect strip words it.
#[must_use]
pub fn network_warning(address: &str) -> String {
    crate::ui::strip::warning_text(address)
}

/// One radio row of the controller section.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ControllerRow {
    /// What choosing it means.
    pub choice: Choice,
    /// `grblHAL`, `grblHAL (for GRBL)`, `Recording`.
    pub label: String,
    /// `machine's`, `not built`, or nothing.
    pub state: Option<String>,
    /// Can be chosen.
    pub enabled: bool,
    /// The tooltip of a disabled row.
    pub tooltip: Option<String>,
    /// It is the chosen one.
    pub selected: bool,
    /// What the pace of a controller that fixes it reads (`Real time`, `Fast`); `None` for the free one and Recording.
    pub fixed_pace: Option<&'static str>,
}

/// One row of the play section.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlayRow {
    /// What choosing it means.
    pub play: Play,
    /// The text.
    pub label: String,
    /// Can be chosen.
    pub enabled: bool,
    /// The tooltip of a disabled row.
    pub tooltip: Option<String>,
    /// It is the chosen one.
    pub selected: bool,
}

impl StartScreen {
    /// Whether the selected machine has a tool setter or a touch plate the server told of (only the machine it runs now).
    fn needs_setup_controller(&self, sim: &Sim) -> bool {
        let Some(info) = &sim.info else { return false };
        self.machine.is_some()
            && self.machine == info.config.machine
            && (info.probes.setter.is_some() || info.probes.plate.is_some())
    }

    /// The controller section: four controllers, then Recording.
    #[must_use]
    pub fn controller_rows(&self, sim: &Sim) -> Vec<ControllerRow> {
        let own = self.selected_row(sim).and_then(|row| row.controller);
        let own = own.as_deref();
        let setup_needed = self.needs_setup_controller(sim);
        let mut out: Vec<ControllerRow> = sim
            .start
            .controllers
            .iter()
            .map(|info| {
                let mut label = info.name.label().to_owned();
                let mut state = None;
                let mut tooltip = None;
                if info.name == ControllerId::Grblhal && own.is_some() {
                    state = Some(MACHINES_OWN.to_owned());
                    match own {
                        Some("grbl") => label.push_str(" (for GRBL)"),
                        Some(name) if name != "grblhal" => {
                            label.push_str(" (for ");
                            label.push_str(name);
                            label.push(')');
                        }
                        _ => {}
                    }
                }
                let mut enabled = info.available;
                if !info.available {
                    state = Some(NOT_BUILT.to_owned());
                    tooltip.clone_from(&info.reason);
                } else if setup_needed && !info.setup {
                    enabled = false;
                    tooltip = Some(NEEDS_GRBLHAL.to_owned());
                }
                ControllerRow {
                    choice: Choice::Controller(info.name),
                    label,
                    state,
                    enabled,
                    tooltip,
                    selected: self.choice == Some(Choice::Controller(info.name)),
                    fixed_pace: match info.pace {
                        PaceKind::Free => None,
                        PaceKind::FastOnly => Some("Fast"),
                        PaceKind::RealTimeOnly => Some("Real time"),
                    },
                }
            })
            .collect();
        out.push(ControllerRow {
            choice: Choice::Recording,
            label: "Recording".to_owned(),
            state: None,
            enabled: true,
            tooltip: None,
            selected: self.choice == Some(Choice::Recording),
            fixed_pace: None,
        });
        out
    }

    /// The play section for the chosen controller: the sender row first, then the files; for Recording the recordings.
    #[must_use]
    pub fn play_rows(&self, sim: &Sim) -> Vec<PlayRow> {
        let programs = &sim.start.programs;
        match self.choice {
            None => Vec::new(),
            Some(Choice::Recording) => programs
                .recordings
                .iter()
                .map(|name| self.file_row(name))
                .collect(),
            Some(Choice::Controller(id)) => {
                let mut out = vec![PlayRow {
                    play: Play::Sender,
                    label: "Nothing: a sender connects".to_owned(),
                    enabled: id.sender(),
                    tooltip: no_sender_reason(id).map(str::to_owned),
                    selected: self.play == Play::Sender,
                }];
                out.extend(programs.gcode.iter().map(|name| self.file_row(name)));
                out
            }
        }
    }

    fn file_row(&self, name: &str) -> PlayRow {
        PlayRow {
            play: Play::File(name.to_owned()),
            label: name.to_owned(),
            enabled: true,
            tooltip: None,
            selected: self.play == Play::File(name.to_owned()),
        }
    }

    /// The pace is the customer's choice for the chosen controller.
    #[must_use]
    pub fn pace_is_free(&self, sim: &Sim) -> bool {
        matches!(self.choice, Some(Choice::Controller(id)) if sim
            .start
            .controllers
            .iter()
            .any(|info| info.name == id && info.pace == PaceKind::Free))
    }

    /// The sender section is shown: a controller with "Nothing: a sender connects" chosen.
    #[must_use]
    pub fn sender_chosen(&self) -> bool {
        self.play == Play::Sender && matches!(self.choice, Some(Choice::Controller(_)))
    }

    /// What is wrong with the TCP field, if anything.
    #[must_use]
    pub fn tcp_problem(&self) -> Option<String> {
        if !self.sender_chosen() {
            return None;
        }
        tcp_problem(&self.tcp, self.network)
    }

    /// The file or path to open: the Path field wins over the list row.
    fn file(&self) -> Option<String> {
        let path = self.path.trim();
        if path.is_empty() {
            match &self.play {
                Play::File(name) => Some(name.clone()),
                _ => None,
            }
        } else {
            Some(path.to_owned())
        }
    }

    /// The machine as the row of the selected id names it, if it can be chosen: the chosen combination for an entry
    /// with variants.
    fn machine_ok(&self, sim: &Sim) -> bool {
        self.machine_refusal(sim).is_none()
    }

    /// Why the selected machine cannot be opened, if it cannot (the combination's own text for an entry with variants).
    fn machine_refusal(&self, sim: &Sim) -> Option<String> {
        let machine = self.machine.as_deref()?;
        let Some(row) = self.selected_row(sim) else {
            return Some("this machine cannot be opened: see its row".to_owned());
        };
        let (runnable, why) = row.runnable_as(machine);
        (!runnable)
            .then(|| why.unwrap_or_else(|| "this machine cannot be opened: see its row".to_owned()))
    }

    /// Open is enabled: a machine, a controller or Recording, and a file or a valid sender.
    #[must_use]
    pub fn can_open(&self, sim: &Sim) -> bool {
        if self.opening || !self.machine_ok(sim) {
            return false;
        }
        match self.choice {
            None => false,
            Some(Choice::Controller(_)) if self.sender_chosen() => self.tcp_problem().is_none(),
            Some(_) => self.file().is_some(),
        }
    }

    /// What is missing for Open, as the tooltip of the disabled button; `None` while it is enabled.
    #[must_use]
    pub fn open_blocker(&self, sim: &Sim) -> Option<String> {
        if self.can_open(sim) {
            return None;
        }
        Some(match self.choice {
            _ if self.machine.is_none() => "choose a machine".to_owned(),
            _ if !self.machine_ok(sim) => self.machine_refusal(sim).unwrap_or_default(),
            None => "choose a controller, or Recording".to_owned(),
            Some(Choice::Controller(_)) if self.sender_chosen() => {
                self.tcp_problem().unwrap_or_default()
            }
            Some(Choice::Recording) => "choose a recording".to_owned(),
            Some(Choice::Controller(_)) => "choose a program".to_owned(),
        })
    }

    /// The sender request the fields make.
    fn sender_request(&self) -> SenderRequest {
        SenderRequest {
            tcp: Some(self.tcp.trim().to_owned()).filter(|text| !text.is_empty()),
            pty: self.pty,
            open_to_network: self.network,
        }
    }

    /// The `Open` the choices make; `None` while Open is disabled.
    #[must_use]
    pub fn open_message(&self, sim: &Sim) -> Option<ClientMessage> {
        if !self.can_open(sim) {
            return None;
        }
        let machine = self.machine.clone()?;
        Some(match self.choice? {
            Choice::Recording => ClientMessage::Open {
                machine,
                controller: None,
                program: None,
                recording: self.file(),
                sender: None,
                pace: None,
                job: None,
            },
            Choice::Controller(id) => {
                let sender = self.sender_chosen().then(|| self.sender_request());
                ClientMessage::Open {
                    machine,
                    controller: Some(id),
                    program: if sender.is_some() { None } else { self.file() },
                    recording: None,
                    sender,
                    pace: self.pace_is_free(sim).then_some(self.pace),
                    job: None,
                }
            }
        })
    }

    /// The setup an `Open` was made for, as the recent file keeps it.
    #[must_use]
    pub fn setup_of(message: &ClientMessage, job: Option<String>, at: i64) -> Option<RecentSetup> {
        let ClientMessage::Open {
            machine,
            controller,
            program,
            recording,
            sender,
            pace,
            ..
        } = message
        else {
            return None;
        };
        Some(RecentSetup {
            machine: machine.clone(),
            controller: *controller,
            program: program.clone(),
            recording: recording.clone(),
            sender: sender.clone(),
            job,
            pace: pace.unwrap_or_default(),
            at,
        })
    }

    /// The line left of the Open button: what Open will do.
    #[must_use]
    pub fn summary(&self, sim: &Sim) -> String {
        let Some(row) = self.selected_row(sim) else {
            return String::new();
        };
        let name = match self
            .machine
            .as_deref()
            .and_then(|machine| row.combination(machine))
        {
            Some(combo) => format!("{} ({})", row.name, combo.names.join(", ")),
            None => row.name.clone(),
        };
        let mut parts = vec![name];
        match self.choice {
            None => {}
            Some(Choice::Recording) => {
                parts.push("Recording".to_owned());
                parts.extend(self.file());
            }
            Some(Choice::Controller(id)) => {
                parts.push(id.label().to_owned());
                if self.sender_chosen() {
                    let address = if self.tcp.trim().is_empty() {
                        "127.0.0.1"
                    } else {
                        self.tcp.trim()
                    };
                    parts.push(format!("sender on {address}"));
                    if self.pty {
                        parts.push("pty".to_owned());
                    }
                    if self.network {
                        parts.push("network".to_owned());
                    }
                } else {
                    parts.extend(self.file());
                }
            }
        }
        parts.join(" \u{b7} ")
    }

    /// Shows a refusal: the server's text and the field it names.
    pub fn refuse(&mut self, text: &str) {
        self.opening = false;
        self.pending = None;
        self.refused = Some(crate::start_screen::Refused {
            field: OpenField::of_text(text),
            text: text.to_owned(),
        });
    }

    /// Takes a recent setup over into the choices; the machine must be in the lists (see [`recent_missing`]).
    pub fn take_recent(&mut self, setup: &RecentSetup) {
        self.machine = Some(setup.machine.clone());
        self.choice = Some(match setup.controller {
            Some(id) => Choice::Controller(id),
            None => Choice::Recording,
        });
        self.pace = setup.pace;
        self.path.clear();
        self.play = match (
            &setup.sender,
            setup.program.as_ref().or(setup.recording.as_ref()),
        ) {
            (Some(sender), _) => {
                self.tcp = sender.tcp.clone().unwrap_or_default();
                self.pty = sender.pty;
                self.network = sender.open_to_network;
                Play::Sender
            }
            (None, Some(file)) => Play::File(file.clone()),
            (None, None) => Play::Nothing,
        };
    }
}

/// What is wrong with a TCP address text: not a port or address, or not a loopback address without the checkbox.
#[must_use]
pub fn tcp_problem(text: &str, network: bool) -> Option<String> {
    let text = text.trim();
    if text.is_empty() {
        return None;
    }
    let Some(address) = listen_address(text) else {
        return Some("not a port, <ip>:<port>, [<ipv6>]:<port> or localhost:<port>".to_owned());
    };
    (!address.ip().is_loopback() && !network).then(|| NOT_LOOPBACK.to_owned())
}

/// What a recent setup lacks on this server, as the tooltip of its disabled row; `None` when it can be opened.
#[must_use]
pub fn recent_missing(setup: &RecentSetup, sim: &Sim) -> Option<String> {
    let rows = crate::start_machines::rows(sim);
    match rows.iter().find(|row| row.id == setup.machine) {
        None => {
            return Some(format!(
                "the machine {} is not in the server's lists",
                setup.machine
            ));
        }
        Some(row) if !row.runnable => {
            return Some(
                row.why_not
                    .clone()
                    .unwrap_or_else(|| "this machine cannot run".to_owned()),
            );
        }
        Some(_) => {}
    }
    if let Some(id) = setup.controller
        && let Some(info) = sim.start.controllers.iter().find(|info| info.name == id)
        && !info.available
    {
        return Some(
            info.reason
                .clone()
                .unwrap_or_else(|| format!("{} is not built", id.label())),
        );
    }
    let programs = &sim.start.programs;
    let listed =
        |file: &str, list: &[String]| file.contains('/') || list.iter().any(|name| name == file);
    if let Some(file) = &setup.program
        && !listed(file, &programs.gcode)
    {
        return Some(format!("{file} is not in programs/"));
    }
    if let Some(file) = &setup.recording
        && !listed(file, &programs.recordings)
    {
        return Some(format!("{file} is not in programs/"));
    }
    None
}

/// The two lines of a recent setup: the machine, then `controller · file · date`.
#[must_use]
pub fn recent_lines(setup: &RecentSetup, sim: &Sim) -> (String, String) {
    let name = crate::start_machines::rows(sim)
        .into_iter()
        .find(|row| row.id == setup.machine)
        .map_or_else(|| setup.machine.clone(), |row| row.name);
    let mut parts = vec![match setup.controller {
        Some(id) => id.label().to_owned(),
        None => "Recording".to_owned(),
    }];
    match (&setup.sender, &setup.program, &setup.recording) {
        (Some(_), _, _) => parts.push("sender".to_owned()),
        (None, Some(file), _) | (None, None, Some(file)) => parts.push(shortened(file)),
        _ => {}
    }
    parts.push(crate::clock::stamp(setup.at));
    (name, parts.join(" \u{b7} "))
}

/// A long file name cut in the middle: `plate-at-…ob.nc`.
#[must_use]
pub fn shortened(text: &str) -> String {
    const LIMIT: usize = 24;
    let chars: Vec<char> = text.chars().collect();
    if chars.len() <= LIMIT {
        return text.to_owned();
    }
    let head: String = chars[..LIMIT / 2 - 1].iter().collect();
    let tail: String = chars[chars.len() - (LIMIT / 2 - 1)..].iter().collect();
    format!("{head}\u{2026}{tail}")
}

/// The `Open` that reopens a recent setup, with its job.
#[must_use]
pub fn recent_open(setup: &RecentSetup) -> ClientMessage {
    ClientMessage::Open {
        machine: setup.machine.clone(),
        controller: setup.controller,
        program: setup.program.clone(),
        recording: setup.recording.clone(),
        sender: setup.sender.clone(),
        pace: setup.controller.and_then(|id| pace_for(id, setup.pace)),
        job: setup.job.clone(),
    }
}

/// The wire pace for a controller: only a controller whose pace is free gets one.
#[must_use]
pub fn pace_for(id: ControllerId, pace: Pace) -> Option<Pace> {
    (id.pace() == PaceKind::Free).then_some(pace)
}
