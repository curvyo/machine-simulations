//! What `Hello` and `Catalog` told for the start screen (spec s9ke part B, spec 95sn part C): the machines of the catalog,
//! the controllers, the programs, how the run was opened, and the last `Error open`.

use machsim_core::stream::{
    CatalogEntry, ControllerInfo, Programs, RunInfo, ServerMessage, SnapshotInfo,
};

/// The machine database as the server sent it, once per connection.
#[derive(Clone, Debug, PartialEq)]
pub struct CatalogShown {
    /// The pinned copy.
    pub snapshot: SnapshotInfo,
    /// Every machine, sorted by id.
    pub entries: Vec<CatalogEntry>,
}

/// The start screen's view of the stream.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct StartData {
    /// The last `Catalog`; kept when the server goes away (the screen marks it Disconnected).
    pub catalog: Option<CatalogShown>,
    /// The controllers and whether each is built.
    pub controllers: Vec<ControllerInfo>,
    /// The files of `programs/`.
    pub programs: Programs,
    /// What the run was opened with; `None` for an idle server.
    pub run: Option<RunInfo>,
    /// The latest `Error open` text, until the next `Hello`.
    pub open_error: Option<String>,
    /// Counts the `Error open` answers, so that the screen notices a new one.
    pub open_errors: u32,
    /// The latest `Error running` text: the answer to an `Open` while a live run runs or holds.
    pub running_error: Option<String>,
    /// Counts the `Error running` answers.
    pub running_errors: u32,
    /// The latest `Error config` text: the answer to a machine switch (`Configure`) the server refuses.
    pub config_error: Option<String>,
    /// Counts the `Error config` answers.
    pub config_errors: u32,
    /// The file of the latest `SetupSaved` and how many came (spec 2vw2 part C).
    pub saved: Option<(u32, String)>,
    /// How many `Error save` answers said that the setup file exists (`SaveSetup` without `replace`).
    pub setup_exists: u32,
    /// The names in `scenarios/` as the latest `SetupSaved` told them; they are newer than `Hello.available`.
    pub scenarios: Vec<String>,
}

impl StartData {
    /// Takes over what a `Hello` says.
    pub fn hello(
        &mut self,
        run: Option<RunInfo>,
        controllers: Vec<ControllerInfo>,
        programs: Programs,
    ) {
        self.run = run;
        self.controllers = controllers;
        self.programs = programs;
        self.open_error = None;
    }

    /// Whether a setup `name` is saved: in `Hello.available` (`listed`) or in the latest `SetupSaved`.
    #[must_use]
    pub fn scenario_exists(&self, listed: &[String], name: &str) -> bool {
        listed
            .iter()
            .chain(&self.scenarios)
            .any(|other| other == name)
    }

    /// Folds `Catalog`, `Error open` and `SetupSaved`; false for any other message.
    pub fn message(&mut self, message: &ServerMessage) -> bool {
        match message {
            ServerMessage::Catalog { snapshot, entries } => {
                self.catalog = Some(CatalogShown {
                    snapshot: snapshot.clone(),
                    entries: entries.clone(),
                });
                true
            }
            ServerMessage::Error {
                code: machsim_core::stream::ErrorCode::Open,
                text,
            } => {
                self.open_error = Some(text.clone());
                self.open_errors += 1;
                true
            }
            ServerMessage::Error {
                code: machsim_core::stream::ErrorCode::Save,
                text,
            } if text.ends_with(machsim_core::stream::SETUP_EXISTS) => {
                self.setup_exists += 1;
                true
            }
            ServerMessage::SetupSaved { path, scenarios } => {
                let count = self.saved.as_ref().map_or(0, |(count, _)| *count) + 1;
                self.saved = Some((count, path.clone()));
                self.scenarios.clone_from(scenarios);
                true
            }
            // Other parts of the app show it as well; the screen only needs to know that an `Open` came back.
            ServerMessage::Error {
                code: machsim_core::stream::ErrorCode::Running,
                text,
            } => {
                self.running_error = Some(text.clone());
                self.running_errors += 1;
                false
            }
            ServerMessage::Error {
                code: machsim_core::stream::ErrorCode::Config,
                text,
            } => {
                self.config_error = Some(text.clone());
                self.config_errors += 1;
                false
            }
            _ => false,
        }
    }
}
