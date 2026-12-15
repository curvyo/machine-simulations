//! The recent setups of the start screen as text (spec s9ke part B): the app's own file, `recent.toml`, an
//! unreadable one is an empty list. Pure: the app reads and writes the file.

use serde::Deserialize;

use crate::stream::{ControllerId, Pace, SenderRequest};

/// How many setups are kept.
pub const RECENT_MAX: usize = 8;

/// One setup that was opened.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RecentSetup {
    /// The machine as `Open` names it: a file stem or `db:<id>`.
    pub machine: String,
    /// The controller; `None` for a recording.
    pub controller: Option<ControllerId>,
    /// The program.
    pub program: Option<String>,
    /// The recording.
    pub recording: Option<String>,
    /// The sender request of a sender setup.
    pub sender: Option<SenderRequest>,
    /// The job file, if the setup named one.
    pub job: Option<String>,
    /// Real time or fast.
    pub pace: Pace,
    /// When it was opened, seconds since 1970 (UTC); not part of what makes two setups equal.
    pub at: i64,
}

impl RecentSetup {
    /// Whether both open the same thing (the time is not compared).
    #[must_use]
    pub fn same_setup(&self, other: &RecentSetup) -> bool {
        RecentSetup {
            at: 0,
            ..self.clone()
        } == RecentSetup {
            at: 0,
            ..other.clone()
        }
    }
}

/// `list` with `setup` first: an equal setup is moved up, at most [`RECENT_MAX`] stay.
#[must_use]
pub fn remember(list: &[RecentSetup], setup: RecentSetup) -> Vec<RecentSetup> {
    let mut out = vec![setup];
    let rest: Vec<RecentSetup> = list
        .iter()
        .filter(|old| !old.same_setup(&out[0]))
        .cloned()
        .collect();
    out.extend(rest);
    out.truncate(RECENT_MAX);
    out
}

#[derive(Deserialize)]
struct File {
    #[serde(default)]
    setup: Vec<Entry>,
}

#[derive(Deserialize)]
struct Entry {
    machine: String,
    #[serde(default)]
    controller: Option<ControllerId>,
    #[serde(default)]
    program: Option<String>,
    #[serde(default)]
    recording: Option<String>,
    #[serde(default)]
    sender: Option<SenderRequest>,
    #[serde(default)]
    job: Option<String>,
    #[serde(default)]
    pace: Pace,
    #[serde(default)]
    at: i64,
}

/// Reads the file's text; text that is not a recent file gives an empty list (it is replaced at the next successful Open).
#[must_use]
pub fn parse(text: &str) -> Vec<RecentSetup> {
    let Ok(file) = toml::from_str::<File>(text) else {
        return Vec::new();
    };
    file.setup
        .into_iter()
        .take(RECENT_MAX)
        .map(|entry| RecentSetup {
            machine: entry.machine,
            controller: entry.controller,
            program: entry.program,
            recording: entry.recording,
            sender: entry.sender,
            job: entry.job,
            pace: entry.pace,
            at: entry.at,
        })
        .collect()
}

/// A TOML basic string.
fn quoted(text: &str) -> String {
    let mut out = String::from("\"");
    for c in text.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 || c as u32 == 0x7f => {
                let code = format!("\\u{:04X}", c as u32);
                out.push_str(&code);
            }
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// `key = value` and a line break.
fn line(out: &mut String, key: &str, value: &str) {
    out.push_str(key);
    out.push_str(" = ");
    out.push_str(value);
    out.push('\n');
}

/// The text of the file for `list`, newest first, one `[[setup]]` table each.
#[must_use]
pub fn write(list: &[RecentSetup]) -> String {
    let mut out = String::from(
        "# The setups the start screen opened, newest first. The app rewrites this file.\n",
    );
    for setup in list.iter().take(RECENT_MAX) {
        out.push_str("\n[[setup]]\n");
        line(&mut out, "machine", &quoted(&setup.machine));
        if let Some(controller) = setup.controller {
            line(&mut out, "controller", &quoted(controller.name()));
        }
        for (key, value) in [
            ("program", &setup.program),
            ("recording", &setup.recording),
            ("job", &setup.job),
        ] {
            if let Some(value) = value {
                line(&mut out, key, &quoted(value));
            }
        }
        let pace = match setup.pace {
            Pace::RealTime => "real_time",
            Pace::Fast => "fast",
        };
        line(&mut out, "pace", &quoted(pace));
        if let Some(sender) = &setup.sender {
            let tcp = sender
                .tcp
                .as_ref()
                .map_or(String::new(), |tcp| ["tcp = ", &quoted(tcp), ", "].concat());
            let table = [
                "{ ",
                &tcp,
                "pty = ",
                &sender.pty.to_string(),
                ", open_to_network = ",
                &sender.open_to_network.to_string(),
                " }",
            ]
            .concat();
            line(&mut out, "sender", &table);
        }
        line(&mut out, "at", &setup.at.to_string());
    }
    out
}
