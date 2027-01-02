//! The setup of a run: the files and the scenario the flags name, as the rule text, the lines sent first and the machine.
//!
//! Precedence (spec kthx): flags, then the scenario's job, then the files, then the built-ins. The lines sent before a
//! sender can connect are the scenario's settings, the job's start lines, then `--setup`.

mod files;
mod tool_change;

use std::path::PathBuf;

use anyhow::{Result, bail};
use machsim_core::Machine;
use machsim_core::changer::Changer;
use machsim_core::config::{Scenario, ToolsFrom, probes_of};
use machsim_core::cut::ToolTable;
use machsim_core::dose::LaserSheet;
use machsim_core::fault::Fault;
use machsim_core::job::{JobValues, origin_point, start_lines};
use machsim_core::probe::ContactModel;
use machsim_core::stock::StockBox;

use crate::args::{Controller, Run};
use files::{place_pads, read_files, scenario_and_job};

/// What the files and the scenario of a run come to.
pub struct Plan {
    /// The contact rules (`-P`), if the machine has a tool setter or a touch plate.
    pub rules: Option<String>,
    /// The lines the firmware gets before any sender connects, each to be answered `ok`.
    pub setup: Vec<String>,
    /// The scenario's settings with their place in the file, to name the one the firmware rejects.
    pub settings: Vec<(String, (usize, usize))>,
    /// The machine the events run on.
    pub machine: Machine,
    /// The scenario path as given.
    pub scenario: Option<String>,
    /// The job's name.
    pub job: Option<String>,
    /// The machine of the database the run uses, with the lines it sends first (spec 95sn).
    pub db: Option<DbMachine>,
    /// A laser's sheet with the material's `[laser]` (spec qrdr part C); the dump's meter uses it.
    pub sheet: Option<LaserSheet>,
    /// The tool library of the run (the dump's `tool_in_table` needs the gauge lengths).
    pub tools: ToolTable,
    /// The scenario's fault script (spec kthx part B).
    pub faults: Vec<Fault>,
    /// The `$341` the setup selects (the firmware's default, 0, when no line sets it), spec zr2q.
    pub tool_mode: u8,
    /// The machine's tool changer, for the dump's `changer` (spec zr2q part B).
    pub changer: Changer,
    /// The folder of the machine's macro changer, handed to the firmware (spec zr2q part B).
    pub macros: Option<PathBuf>,
}

/// A machine from the machine database.
pub struct DbMachine {
    /// `db:<id>`.
    pub name: String,
    /// The twelve derived lines with the entry's own settings in place.
    pub lines: Vec<String>,
}

/// The plan of `run`. An unknown name or an invalid file is an error (`<file>:<line>:<column>: <message>` for the latter).
pub fn plan_of(run: &Run) -> Result<Plan> {
    let (scenario, job) = scenario_and_job(run)?;
    let (machine_name, tools, material_name) =
        crate::remembered::pick_names(run, job.as_ref().map(|(_, job)| &job.values));
    let tools_name = tools.map(|(name, _)| name);
    let mut files = read_files(run, (&machine_name, &tools_name, &material_name))?;
    let values = job.as_ref().map(|(_, job)| job.clone().fill(&files.blank));
    if let Some((job_file, job)) = &job {
        place_pads(
            files.config.as_mut().map(|(_, c)| c),
            values.as_ref(),
            job_file,
            job,
        )?;
    }
    let stock = values
        .as_ref()
        .and_then(|values| values.stock)
        .map_or(files.blank, |stock| stock.to_box());
    let scenario = scenario.map(|(_, scenario)| scenario);
    let faults = scenario
        .as_ref()
        .map_or_else(Vec::new, |scenario| scenario.faults.clone());
    let machine = files
        .config
        .as_ref()
        .map_or_else(Machine::generic_3axis, |(_, config)| config.machine.clone());
    if let Some(scenario) = &scenario {
        crate::points::check_ranges(run, scenario, &machine)?;
    }
    let sheet = sheet_of(
        files.config.as_ref().map(|(_, config)| &config.machine),
        files.material.as_ref(),
        material_name.as_deref(),
        &stock,
    )?;
    let db = files.db.take();
    if let Some((name, controller, _)) = &db
        && run.controller != Controller::Grblhal
    {
        bail!(
            "{name} runs on grblhal (controller {}), not {}",
            controller.as_str(),
            run.controller.name()
        );
    }
    let db_lines = db
        .as_ref()
        .map_or_else(Vec::new, |(_, _, lines)| lines.clone());
    let mut setup = db_lines;
    if db.is_none() {
        setup.extend(homing_off(
            run,
            files.config.as_ref().map(|(_, config)| &config.machine),
        ));
        setup.extend(laser_lines(
            run,
            files.config.as_ref().map(|(_, config)| &config.machine),
        ));
    }
    setup.extend(setup_lines(run, scenario.as_ref(), values.as_ref(), &stock));
    // Spec zr2q: the core's tool change of `$341` 2 and 3 goes to G59.3, which is the setter's position.
    let tool_change = tool_change::of(
        run,
        scenario.as_ref(),
        files.config.as_ref().map(|(_, config)| config),
        db.as_ref()
            .map(|(name, _, lines)| (name.as_str(), lines.as_slice())),
        &setup,
    )?;
    setup.extend(tool_change.lines);
    let macros = macro_folder_of(run, files.config.as_ref())?;
    let changer = files
        .config
        .as_ref()
        .map_or_else(Changer::default, |(_, config)| config.changer.clone());
    let rules = files.config.as_ref().and_then(|(file, config)| {
        let (probes, _warnings) = probes_of(file, config, Some(stock.top_z));
        ContactModel::new(&config.machine, probes, &files.tools).map(|model| model.rules().text())
    });
    let rules = crate::points::inputs(run, &machine, &faults, rules.as_deref());
    Ok(Plan {
        rules,
        setup,
        settings: scenario
            .as_ref()
            .map_or_else(Vec::new, |scenario| scenario.settings.clone()),
        machine,
        scenario: run.scenario.as_ref().map(|path| path.display().to_string()),
        job: scenario.and_then(|scenario| scenario.job.map(|(name, _)| name)),
        db: db.map(|(name, _, lines)| DbMachine { name, lines }),
        sheet,
        tools: files.tools,
        faults,
        tool_mode: tool_change.mode,
        changer,
        macros,
    })
}

/// The folder of the machine's macro changer (spec zr2q part B), checked; a macro is grblHAL's, so another controller refuses it.
fn macro_folder_of(
    run: &Run,
    config: Option<&(String, machsim_core::config::MachineConfig)>,
) -> Result<Option<PathBuf>> {
    let Some((file, config)) = config else {
        return Ok(None);
    };
    let Some(changer_macro) = &config.changer_macro else {
        return Ok(None);
    };
    if run.controller != Controller::Grblhal {
        bail!(
            "{file}:{}:{}: `macro` is a grblHAL tool changer, not {}'s",
            changer_macro.line,
            changer_macro.column,
            run.controller.name()
        );
    }
    Ok(Some(machsim_firmware_io::macro_folder(
        &run.config,
        file,
        changer_macro,
    )?))
}

/// The tool library `run` uses and where its name comes from: the flag, the job's, the machine's memory.
///
/// # Errors
/// The scenario or its job cannot be read.
pub fn tools_in_force(run: &Run) -> Result<Option<(String, ToolsFrom)>> {
    let (_, job) = scenario_and_job(run)?;
    Ok(crate::remembered::pick_names(run, job.as_ref().map(|(_, job)| &job.values)).1)
}

/// A laser's sheet; a laser run with a material that has no `[laser]` is an error naming the material.
fn sheet_of(
    machine: Option<&Machine>,
    material: Option<&machsim_core::config::Material>,
    name: Option<&str>,
    stock: &StockBox,
) -> Result<Option<LaserSheet>> {
    if machine.and_then(Machine::laser).is_none() {
        return Ok(None);
    }
    let Some(material) = material else {
        return Ok(None);
    };
    let Some(laser) = &material.laser else {
        bail!(
            "material `{}` has no `[laser]` table; a laser run needs one (kerf, mark, dark, mark_color)",
            name.unwrap_or(&material.name)
        );
    };
    Ok(Some(LaserSheet::new(
        *stock,
        material.cell,
        laser.clone(),
        &material.color,
    )))
}

/// `$22=0` for a grblHAL run on a machine without home switches (spec anjs part A1, Frage 8jfp): the built-in machine, or a
/// machine file without switch keys. The firmware then refuses `$H` itself.
fn homing_off(run: &Run, machine: Option<&Machine>) -> Option<String> {
    if run.controller != Controller::Grblhal {
        return None;
    }
    match machine {
        Some(machine) => machsim_core::catalog::homing_off_line(machine),
        None => Some(machsim_core::catalog::HOMING_OFF_LINE.to_owned()),
    }
}

/// The `$` lines of a machine file's laser; they go to grblHAL only (spec qrdr, Setup lines).
fn laser_lines(run: &Run, machine: Option<&Machine>) -> Vec<String> {
    match machine.and_then(Machine::laser) {
        Some(laser) if run.controller == Controller::Grblhal => laser.setup_lines(),
        _ => Vec::new(),
    }
}

/// The lines the firmware gets first: the scenario's settings, the job's start lines, then `--setup`.
fn setup_lines(
    run: &Run,
    scenario: Option<&Scenario>,
    values: Option<&JobValues>,
    stock: &StockBox,
) -> Vec<String> {
    let mut setup: Vec<String> = scenario.map_or_else(Vec::new, |scenario| {
        scenario
            .settings
            .iter()
            .map(|(line, _)| line.clone())
            .collect()
    });
    if let Some(values) = values {
        setup.extend(start_lines(values, origin_point(values.anchor, stock)));
    }
    setup.extend(run.setup.iter().cloned());
    setup
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::args::{Command, parse};
    use std::path::Path;

    fn root() -> std::path::PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("..")
    }

    fn plan(extra: &[&str]) -> Result<Plan> {
        let config = root().join("config");
        let mut args = vec![
            "run".to_owned(),
            "--events".to_owned(),
            "unused.txt".to_owned(),
            "--config".to_owned(),
            config.display().to_string(),
        ];
        args.extend(extra.iter().map(|arg| (*arg).to_owned()));
        let Ok(Command::Run(run)) = parse(args.into_iter()) else {
            panic!("arguments of the test do not parse");
        };
        plan_of(&run)
    }

    fn scenario(name: &str) -> String {
        root()
            .join("tests/fixtures/scenarios")
            .join(name)
            .display()
            .to_string()
    }

    /// A scenario file of the test, written under the target folder.
    fn written(name: &str, text: &str) -> String {
        let dir = root().join("target/tmp/plan-tests");
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join(name);
        std::fs::write(&path, text).unwrap();
        path.display().to_string()
    }

    #[test]
    fn criterion_5_the_rules_of_a_scenario_job_are_those_of_the_job() {
        // The two lines hzak criterion 26 gives for `probe-demo` (plate at X 80 Y 40, setter at X 250 Y 150).
        let plan = plan(&["--scenario", &scenario("settings.toml")]).unwrap();
        let rules = plan.rules.expect("probe-demo has pads");
        let lines: Vec<&str> = rules.lines().collect();
        assert_eq!(lines[0], "machsim-probe 1");
        assert!(
            lines.contains(&"box 1 16250 6250 23750 13750 -2500"),
            "{rules}"
        );
        assert!(
            lines.contains(&"disc 1 62500 37500 1250 1250 -7500"),
            "{rules}"
        );
        assert_eq!(plan.job.as_deref(), Some("probe-demo"));
    }

    #[test]
    fn criterion_4_the_machine_flag_wins_over_the_machine_of_the_scenarios_job() {
        let sign = written("sign.toml", "format_version = 1\njob = \"pine-sign\"\n");
        let own = plan(&["--scenario", &sign]).unwrap();
        assert_eq!(own.rules, None, "the hobby router has no pads");
        let flagged = plan(&["--scenario", &sign, "--machine", "probe-router"]).unwrap();
        let rules = flagged.rules.expect("the probe router has pads");
        assert!(rules.starts_with("machsim-probe 1\n"), "{rules}");
    }

    #[test]
    fn criterion_4_setup_lines_follow_scenario_job_then_flag() {
        let plan = plan(&[
            "--scenario",
            &scenario("settings.toml"),
            "--setup",
            "$110=4000",
        ])
        .unwrap();
        // `$22=0` is the built-in machine's own line (no home switches); the scenario's follow.
        let first: Vec<&str> = plan.setup.iter().map(String::as_str).take(4).collect();
        assert_eq!(first, ["$22=0", "$110=5000", "$111=4000", "$112=3000"]);
        assert_eq!(plan.setup.last().map(String::as_str), Some("$110=4000"));
    }

    /// Spec anjs part A1, Frage 8jfp: a machine without home switches has homing off in the firmware's own settings.
    #[test]
    fn a_machine_without_switches_gets_homing_off_first_on_grblhal_only() {
        let built_in = plan(&[]).unwrap();
        assert_eq!(built_in.setup.first().map(String::as_str), Some("$22=0"));
        let file = plan(&["--machine", "hobby-router"]).unwrap();
        assert_eq!(file.setup.first().map(String::as_str), Some("$22=0"));
        let switches = plan(&["--machine", "limits-router"]).unwrap();
        assert!(
            switches.setup.iter().all(|line| line != "$22=0"),
            "{:?}",
            switches.setup
        );
        let other = plan(&["--controller", "fluidnc"]).unwrap();
        assert!(
            other.setup.iter().all(|line| line != "$22=0"),
            "{:?}",
            other.setup
        );
    }

    #[test]
    fn a_laser_machine_gets_its_dollar_lines_on_grblhal_only() {
        let grbl = plan(&["--machine", "diode-laser-10w"]).unwrap();
        assert!(
            grbl.setup.iter().any(|line| line == "$32=1"),
            "{:?}",
            grbl.setup
        );
        for controller in ["fluidnc", "linuxcnc"] {
            let other =
                plan(&["--machine", "diode-laser-10w", "--controller", controller]).unwrap();
            assert!(
                other.setup.iter().all(|line| !line.starts_with('$')),
                "{controller}: {:?}",
                other.setup
            );
        }
    }

    /// Spec zr2q criterion 6: `$341` 3 on the limits setter router sends the setter's position as G59.3 after every other line.
    #[test]
    fn zr2q_criterion_6_mode_3_gets_g10_l2_p9_after_the_settings() {
        let mode3 = plan(&[
            "--scenario",
            &scenario("tool-change-mode3.toml"),
            "--machine",
            "limits-setter-router",
        ])
        .unwrap();
        assert_eq!(mode3.tool_mode, 3);
        assert_eq!(
            mode3.setup.last().map(String::as_str),
            Some("G10 L2 P9 X250.000 Y150.000 Z-40.000")
        );
        assert!(mode3.setup.contains(&"$341=3".to_owned()));
        // The setup's own `$341=0`, or none: no line.
        for extra in [vec!["--setup", "$341=0"], vec![]] {
            let mut arguments = vec!["--machine", "limits-setter-router"];
            arguments.extend(extra);
            let plain = plan(&arguments).unwrap();
            assert_eq!(plain.tool_mode, 0);
            assert!(plain.setup.iter().all(|line| !line.starts_with("G10")));
        }
    }

    /// Criterion 6 and 8: the refusals name the setting's file, line and column (or the flag).
    #[test]
    fn zr2q_criterion_6_and_8_refusals_name_the_setting() {
        let text = |machine: &str, setting: &str| {
            // `atc-router` of spec ed3f (a magazine without macro): the shipped one has a macro since spec zr2q part B.
            let config = if machine == "atc-router" {
                root().join("tests/fixtures/config-ed3f")
            } else {
                root().join("config")
            };
            written(
                &format!("tc-{machine}.toml"),
                &format!(
                    "format_version = 1\nconfig = \"{}\"\nmachine = \"{machine}\"\nsettings = [\"$22=9\", \"{setting}\"]\n",
                    config.display()
                ),
            )
        };
        let file = text("limits-router", "$341=3");
        let error = plan(&["--scenario", &file, "--machine", "limits-router"])
            .err()
            .unwrap()
            .to_string();
        assert!(
            error.starts_with(&format!("{file}:4:22: ")) && error.contains("no `[tool_setter]`"),
            "{error}"
        );
        let file = text("atc-router", "$341=2");
        let ed3f = root()
            .join("tests/fixtures/config-ed3f")
            .display()
            .to_string();
        let error = plan(&[
            "--scenario",
            &file,
            "--machine",
            "atc-router",
            "--config",
            &ed3f,
        ])
        .err()
        .unwrap()
        .to_string();
        assert!(
            error.starts_with(&format!("{file}:4:22: ")) && error.contains("magazine"),
            "{error}"
        );
        let error = plan(&["--machine", "limits-router", "--setup", "$341=3"])
            .err()
            .unwrap()
            .to_string();
        assert!(error.starts_with("--setup $341=3: "), "{error}");
        // Mode 1 needs no touch-off position.
        assert!(plan(&["--machine", "limits-router", "--setup", "$341=1"]).is_ok());
    }
}
