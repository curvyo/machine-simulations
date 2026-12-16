//! "Save setup as file" (spec 2vw2 part C): the name row, the replace question and the result the server answered with.
//!
//! Pure state: the UI draws it, the key handler and the buttons send [`SetupIntent`]s, and what goes to the server is a
//! `SaveSetup`. Nothing here knows egui.

use machsim_core::job::{NAME_RULE, valid_name};
use machsim_core::stream::ClientMessage;

/// How long the result stays under the button unless Esc closes it, in seconds.
pub const RESULT_SECONDS: f64 = 10.0;

/// What the customer asked for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SetupIntent {
    /// The button or Ctrl+Alt+S: open the name row.
    Open,
    /// Enter in the name row, or Save.
    Named(String),
    /// "Replace" in the question.
    ConfirmReplace,
    /// Esc, or Cancel: close the row, the question and the result.
    Cancel,
    /// Keep the result on screen (a screenshot run is too slow for the ten seconds).
    Keep,
}

/// The file the server wrote, shown with its start command.
#[derive(Clone, Debug, PartialEq)]
pub struct Saved {
    /// The file.
    pub path: String,
    /// The wall time it was first drawn at; `None` until then.
    pub since: Option<f64>,
}

impl Saved {
    /// The line that starts a server from the file.
    #[must_use]
    pub fn command(&self) -> String {
        format!("machsim-server --scenario {}", self.path)
    }
}

/// Why the button is off, or `Ok` when a run exists to save.
///
/// # Errors
/// The reason, as the button's tooltip.
pub fn can_save(sim: &crate::model::Sim) -> Result<(), &'static str> {
    if sim.info.is_none() || sim.connection != crate::model::Connection::Connected {
        Err("not connected to a server")
    } else if sim.start.run.is_none() {
        Err("no run to save: open one first")
    } else {
        Ok(())
    }
}

/// The state of the row under the button.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SetupSave {
    /// The name being typed; `None` when the row is closed.
    pub row: Option<String>,
    /// The row has just opened and takes the focus once.
    pub focus: bool,
    /// The name rule, after a name that breaks it.
    pub name_error: Option<&'static str>,
    /// A name that exists: "Replace?" is asked.
    pub replace: Option<String>,
    /// The latest result, until Esc or [`RESULT_SECONDS`].
    pub saved: Option<Saved>,
    /// The latest `SetupSaved` the state has taken over (`Sim::start.saved_serial`).
    pub seen: u32,
    /// The name sent without `replace` that the server has not answered yet.
    pub pending: Option<String>,
    /// The latest `StartData::setup_exists` the state has taken over.
    pub seen_exists: u32,
    /// The result does not go after [`RESULT_SECONDS`].
    pub keep: bool,
    /// The text a Copy button put on the clipboard last, and when.
    pub copied: Option<(String, f64)>,
}

impl SetupSave {
    /// Answers an intent; `exists` says whether a setup of that name is already saved. Returns what to send.
    pub fn handle(
        &mut self,
        intent: SetupIntent,
        exists: impl Fn(&str) -> bool,
    ) -> Vec<ClientMessage> {
        match intent {
            SetupIntent::Open => {
                self.row = Some(String::new());
                (self.focus, self.name_error, self.replace, self.saved) = (true, None, None, None);
                Vec::new()
            }
            SetupIntent::Named(name) => {
                if !valid_name(&name) {
                    self.name_error = Some(NAME_RULE);
                    return Vec::new();
                }
                self.name_error = None;
                if exists(&name) {
                    self.replace = Some(name);
                    return Vec::new();
                }
                self.row = None;
                self.pending = Some(name.clone());
                vec![ClientMessage::SaveSetup {
                    name,
                    replace: false,
                }]
            }
            SetupIntent::ConfirmReplace => {
                self.row = None;
                self.replace
                    .take()
                    .map(|name| ClientMessage::SaveSetup {
                        name,
                        replace: true,
                    })
                    .into_iter()
                    .collect()
            }
            SetupIntent::Keep => {
                self.keep = true;
                Vec::new()
            }
            SetupIntent::Cancel => {
                *self = SetupSave {
                    seen: self.seen,
                    seen_exists: self.seen_exists,
                    ..SetupSave::default()
                };
                Vec::new()
            }
        }
    }

    /// Takes over the newest `SetupSaved` (`serial` counts them) and drops the result after [`RESULT_SECONDS`]; true when a
    /// new result has just come. `exists` counts the answers "the file exists": the name that was sent is asked about.
    pub fn tick(&mut self, latest: Option<(u32, &str)>, exists: u32, now: f64) -> bool {
        let mut arrived = false;
        if exists != self.seen_exists {
            self.seen_exists = exists;
            self.replace = self.pending.take();
        }
        if let Some((serial, path)) = latest
            && serial != self.seen
        {
            self.seen = serial;
            self.pending = None;
            self.row = None;
            self.replace = None;
            self.saved = Some(Saved {
                path: path.to_owned(),
                since: None,
            });
            arrived = true;
        }
        if let Some(saved) = &mut self.saved {
            let since = *saved.since.get_or_insert(now);
            if !self.keep && now - since > RESULT_SECONDS {
                self.saved = None;
            }
        }
        arrived
    }

    /// Whether the name row, the question or the result is on screen.
    #[must_use]
    pub fn active(&self) -> bool {
        self.row.is_some() || self.replace.is_some() || self.saved.is_some()
    }

    /// Whether Copy of `text` should say `Copied` at `now`.
    #[must_use]
    pub fn just_copied(&self, text: &str, now: f64) -> bool {
        self.copied
            .as_ref()
            .is_some_and(|(copied, at)| copied == text && now - at < 2.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn none(_: &str) -> bool {
        false
    }

    #[test]
    fn a_valid_new_name_sends_save_setup_and_closes_the_row() {
        let mut save = SetupSave::default();
        save.handle(SetupIntent::Open, none);
        assert!(save.row.is_some() && save.focus);
        let sent = save.handle(SetupIntent::Named("longmill-sender".to_owned()), none);
        assert_eq!(
            sent,
            [ClientMessage::SaveSetup {
                name: "longmill-sender".to_owned(),
                replace: false
            }]
        );
        assert!(save.row.is_none());
    }

    #[test]
    fn a_name_that_breaks_the_rule_sends_nothing_and_shows_the_rule() {
        let mut save = SetupSave::default();
        save.handle(SetupIntent::Open, none);
        assert_eq!(save.handle(SetupIntent::Named("a/b".to_owned()), none), []);
        assert_eq!(save.name_error, Some(NAME_RULE));
        assert!(save.row.is_some());
    }

    #[test]
    fn an_existing_name_asks_replace_first() {
        let mut save = SetupSave::default();
        save.handle(SetupIntent::Open, none);
        let exists = |name: &str| name == "mine";
        assert_eq!(
            save.handle(SetupIntent::Named("mine".to_owned()), exists),
            []
        );
        assert_eq!(save.replace.as_deref(), Some("mine"));
        let sent = save.handle(SetupIntent::ConfirmReplace, exists);
        assert_eq!(
            sent,
            [ClientMessage::SaveSetup {
                name: "mine".to_owned(),
                replace: true
            }]
        );
        assert!(!save.active());
    }

    #[test]
    fn a_refusal_for_a_file_that_appeared_later_asks_replace_then_sends_replace() {
        let mut save = SetupSave::default();
        save.handle(SetupIntent::Open, none);
        let sent = save.handle(SetupIntent::Named("late".to_owned()), none);
        assert_eq!(
            sent,
            [ClientMessage::SaveSetup {
                name: "late".to_owned(),
                replace: false
            }]
        );
        assert!(save.replace.is_none());
        save.tick(None, 1, 1.0);
        assert_eq!(save.replace.as_deref(), Some("late"));
        let sent = save.handle(SetupIntent::ConfirmReplace, none);
        assert_eq!(
            sent,
            [ClientMessage::SaveSetup {
                name: "late".to_owned(),
                replace: true
            }]
        );
        assert!(!save.active());
    }

    #[test]
    fn the_result_shows_the_command_and_goes_after_ten_seconds_or_esc() {
        let mut save = SetupSave::default();
        assert!(save.tick(Some((1, "/c/scenarios/x.toml")), 0, 5.0));
        let saved = save.saved.clone().unwrap();
        assert_eq!(
            saved.command(),
            "machsim-server --scenario /c/scenarios/x.toml"
        );
        save.tick(Some((1, "/c/scenarios/x.toml")), 0, 14.0);
        assert!(save.saved.is_some());
        save.tick(Some((1, "/c/scenarios/x.toml")), 0, 15.5);
        assert!(save.saved.is_none());
        save.tick(Some((2, "/c/y.toml")), 0, 20.0);
        assert!(save.saved.is_some());
        save.handle(SetupIntent::Cancel, none);
        save.tick(Some((2, "/c/y.toml")), 0, 21.0);
        assert!(
            save.saved.is_none(),
            "an answer that was closed does not come back"
        );
    }
}
