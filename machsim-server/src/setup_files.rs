//! Reads the files a setup request names.

use crate::files::{Kind, read};
use crate::library::LibraryState;
use crate::setup::Request;
use crate::setup_db::{DbMachine, db_machine};
use machsim_core::Machine;
use machsim_core::catalog::{MachineFacts, db_id};
use machsim_core::changer::Changer;
use machsim_core::config::{
    ConfigError, JobFile, MachineConfig, Material, Pad, check_library, parse_job, parse_machine,
    parse_material, parse_tools, table_of,
};
use machsim_core::cut::ToolTable;
use machsim_core::job::JobValues;
use machsim_core::stream::ConfigNames;

/// The job a load starts from: a file just read, edited values, or nothing.
pub(crate) enum JobInput {
    File(String, JobFile),
    Values(JobValues),
    None,
}

impl JobInput {
    pub(crate) fn of(request: &Request) -> Result<JobInput, String> {
        match (&request.job, &request.names.job) {
            (Some(values), _) => Ok(JobInput::Values(values.clone())),
            (None, Some(name)) => {
                let (file, text) = read(&request.dir, Kind::Job, name)?;
                let parsed = parse_job(&file, &text).map_err(|e| e.to_string())?;
                Ok(JobInput::File(file, parsed))
            }
            (None, None) => Ok(JobInput::None),
        }
    }

    pub(crate) fn names(&self) -> Option<&JobValues> {
        match self {
            JobInput::File(_, file) => Some(&file.values),
            JobInput::Values(values) => Some(values),
            JobInput::None => None,
        }
    }

    /// An error in the job: in the file at `at` when the job comes from one, else a plain text.
    pub(crate) fn error(
        &self,
        at: impl Fn(&JobFile) -> Option<(usize, usize)>,
        message: &str,
    ) -> String {
        match self {
            JobInput::File(file, parsed) => {
                at(parsed).map_or(message.to_owned(), |(line, column)| {
                    ConfigError {
                        file: file.clone(),
                        line,
                        column,
                        message: message.to_owned(),
                    }
                    .to_string()
                })
            }
            _ => format!("job: {message}"),
        }
    }
}

/// The names in use. A job read from its file yields to an explicit choice (a flag, the client's `Configure`); edited
/// values are what the client sees in force, so their names win and an explicit choice only fills a name they lack.
pub(crate) fn effective_names(request: &Request, job: &JobInput) -> ConfigNames {
    let from_job = job.names();
    let pick = |explicit: &Option<String>, of_job: fn(&JobValues) -> &Option<String>| {
        let named = from_job.and_then(|values| of_job(values).clone());
        match job {
            JobInput::Values(_) => named.or_else(|| explicit.clone()),
            _ => explicit.clone().or(named),
        }
    };
    ConfigNames {
        machine: pick(&request.names.machine, |values| &values.machine),
        tools: pick(&request.names.tools, |values| &values.tools),
        material: pick(&request.names.material, |values| &values.material),
        job: request.names.job.clone(),
    }
}

/// The tool library and the material the names ask for; the library comes with its working-copy state.
pub(crate) fn libraries(
    request: &Request,
    names: &ConfigNames,
    job: &JobInput,
) -> Result<(ToolTable, Option<LibraryState>, Option<Material>), String> {
    let (tools, library) = match (&request.library, &names.tools) {
        (Some(work), _) => {
            check_library(&work.values).map_err(|issue| issue.text(&work.values))?;
            let state = LibraryState {
                values: work.values.clone(),
                saved: work.saved.clone(),
            };
            (table_of(&work.values), Some(state))
        }
        (None, None) => (ToolTable::new(), None),
        (None, Some(name)) => {
            let (file, text) = named(request, Kind::Tools, name, job, |keys| keys.tools)?;
            let library = parse_tools(&file, &text).map_err(|e| e.to_string())?;
            let state = LibraryState {
                values: library.values.clone(),
                saved: Some(library.values),
            };
            (library.tools, Some(state))
        }
    };
    let material = match &names.material {
        None => None,
        Some(name) => {
            let (file, text) = named(request, Kind::Material, name, job, |keys| keys.material)?;
            Some(parse_material(&file, &text).map_err(|e| e.to_string())?)
        }
    };
    Ok((tools, library, material))
}

/// The text of a file named by the job file: a missing one is reported at the key that names it.
pub(crate) fn named(
    request: &Request,
    kind: Kind,
    name: &str,
    job: &JobInput,
    key: fn(&machsim_core::config::JobKeys) -> Option<(usize, usize)>,
) -> Result<(String, String), String> {
    read(&request.dir, kind, name).map_err(|message| blame(request, kind, job, key, message))
}

/// An error about a named file: plain when the name was chosen explicitly (a flag, `Configure`), else at the job
/// file's key that names it.
pub(crate) fn blame(
    request: &Request,
    kind: Kind,
    job: &JobInput,
    key: fn(&machsim_core::config::JobKeys) -> Option<(usize, usize)>,
    message: String,
) -> String {
    let explicit = match kind {
        Kind::Machine => request.names.machine.is_some(),
        Kind::Tools => request.names.tools.is_some(),
        Kind::Material => request.names.material.is_some(),
        Kind::Job => true,
    };
    if explicit {
        message
    } else {
        job.error(|file| key(&file.keys), &message)
    }
}

pub(crate) type MachineParts = (
    Machine,
    Changer,
    Option<String>,
    Option<(String, MachineConfig)>,
    Option<(MachineFacts, DbMachine)>,
);

/// The machine of the names, with its changer and the file it came from.
pub(crate) fn machine_of(
    request: &Request,
    names: &ConfigNames,
    job: &JobInput,
) -> Result<MachineParts, String> {
    match &names.machine {
        None => Ok((
            Machine::generic_3axis(),
            Changer::default(),
            None,
            None,
            None,
        )),
        Some(name) if db_id(name).is_some() => {
            let grblhal = request
                .run
                .as_ref()
                .and_then(|run| run.controller)
                .is_none_or(|controller| controller == machsim_core::stream::ControllerId::Grblhal);
            let (machine, changer, facts, db) = db_machine(name, grblhal, |message| {
                blame(request, Kind::Machine, job, |keys| keys.machine, message)
            })?;
            Ok((machine, changer, None, None, Some((facts, db))))
        }
        Some(name) => {
            let (file, text) = named(request, Kind::Machine, name, job, |keys| keys.machine)?;
            let config = parse_machine(&file, &text).map_err(|e| e.to_string())?;
            if let Some(changer_macro) = &config.changer_macro {
                // A macro is grblHAL's: another controller refuses it as `machsim-ctl` does.
                if let Some(controller) = request
                    .run
                    .as_ref()
                    .and_then(|run| run.controller)
                    .filter(|controller| *controller != machsim_core::stream::ControllerId::Grblhal)
                {
                    return Err(format!(
                        "{file}:{}:{}: `macro` is a grblHAL tool changer, not {}'s",
                        changer_macro.line,
                        changer_macro.column,
                        controller.label()
                    ));
                }
                machsim_firmware_io::macro_folder(&request.dir, &file, changer_macro)
                    .map_err(|e| e.to_string())?;
            }
            Ok((
                config.machine.clone(),
                config.changer.clone(),
                Some(file.clone()),
                Some((file, config)),
                None,
            ))
        }
    }
}

/// Moves the plate and the setter to the job's positions; the job names a pad the machine lacks: an error.
pub(crate) fn place_pads(
    config: &mut MachineConfig,
    wanted: &JobValues,
    job: &JobInput,
) -> Result<(), String> {
    config
        .place_pads(wanted.plate, wanted.setter)
        .map_err(|pad| match pad {
            Pad::TouchPlate => missing_pad(job, "touch_plate", "touch plate"),
            Pad::ToolSetter => missing_pad(job, "tool_setter", "tool setter"),
        })
}

/// A machine without a machine file has no pads at all.
pub(crate) fn reject_pads(wanted: &JobValues, job: &JobInput) -> Result<(), String> {
    if wanted.plate.is_some() {
        return Err(missing_pad(job, "touch_plate", "touch plate"));
    }
    if wanted.setter.is_some() {
        return Err(missing_pad(job, "tool_setter", "tool setter"));
    }
    Ok(())
}

fn missing_pad(job: &JobInput, table: &str, what: &str) -> String {
    let message = format!("`[{table}]`: the machine has no {what}");
    match table {
        "touch_plate" => job.error(|file| file.keys.touch_plate, &message),
        _ => job.error(|file| file.keys.tool_setter, &message),
    }
}
