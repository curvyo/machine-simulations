//! Spec mr92 part A criterion 13: the start screen with the current database (headless, the pure list functions): one row
//! per entry, a selector per variant axis, placeholders as disabled rows, the search over variant names, the controller
//! filter by the names the catalog has.

use std::path::PathBuf;

use machsim_app::model::{Connection, Sim, Trail};
use machsim_app::net::NetEvent;
use machsim_app::start_machines::{
    Filters, controller_names, details_of, matches_search, rows, visible,
};
use machsim_app::start_screen::{Choice, StartScreen};
use machsim_core::catalog::Catalog;
use machsim_core::stream::{
    ClientMessage, ControllerId, ControllerInfo, Programs, ServerMessage, Source,
};

use crate::support::hello;

const ORTUR: &str = "db:ortur-laser-master-3";
const ORTUR_DEFAULT: &str = "db:ortur-laser-master-3--lu2-10a--none";

fn sim_full() -> Sim {
    let mut sim = Sim::new(PathBuf::from("/run/test/machsim.sock"));
    let mut trail = Trail::default();
    sim.apply(NetEvent::Connected, &mut trail);
    let mut message = hello(Source::None, None, &[]);
    if let ServerMessage::Hello {
        available,
        controllers,
        programs,
        ..
    } = &mut message
    {
        available.machines = ["atc-router", "hobby-router", "probe-router"]
            .map(String::from)
            .to_vec();
        *controllers = ControllerId::ALL
            .into_iter()
            .map(|id| {
                ControllerInfo::of(
                    id,
                    if id == ControllerId::Grblhal {
                        Ok(())
                    } else {
                        Err("not built".to_owned())
                    },
                )
            })
            .collect();
        *programs = Programs {
            gcode: vec!["grblhal-3axis.nc".to_owned()],
            recordings: Vec::new(),
        };
    }
    sim.apply(NetEvent::Message(message), &mut trail);
    sim.apply(
        NetEvent::Message(Catalog::load().unwrap().message().unwrap()),
        &mut trail,
    );
    assert_eq!(sim.connection, Connection::Connected);
    sim
}

fn row_named<'a>(
    all: &'a [machsim_app::start_machines::Row],
    id: &str,
) -> &'a machsim_app::start_machines::Row {
    all.iter()
        .find(|row| row.id == id)
        .unwrap_or_else(|| panic!("no row {id}"))
}

#[test]
fn c13_the_list_has_one_row_per_entry_and_the_files() {
    let sim = sim_full();
    let all = rows(&sim);
    assert_eq!(all.len(), 53 + 3, "53 catalog rows plus the three files");
    assert_eq!(all.iter().filter(|row| row.placeholder).count(), 19);
    assert_eq!(all.iter().filter(|row| row.file).count(), 3);
    let ortur = row_named(&all, ORTUR);
    assert_eq!(ortur.name, "Ortur Laser Master 3");
    assert_eq!(ortur.area_text(), "400 x 400");
    assert_eq!(ortur.combos.len(), 12);
    assert!(ortur.runnable && !ortur.placeholder);
    assert!(
        all.iter().all(|row| !row.id.contains("--")),
        "no combination has a row of its own"
    );
}

#[test]
fn c13_the_ortur_row_offers_a_selector_per_axis_in_file_order() {
    let sim = sim_full();
    let ortur = row_named(&rows(&sim), ORTUR).clone();
    let labels: Vec<String> = ortur
        .axes
        .iter()
        .map(machsim_app::start_machines::Axis::label)
        .collect();
    assert_eq!(labels, ["Module", "Extension"]);
    let module: Vec<&str> = ortur.axes[0]
        .variants
        .iter()
        .map(|v| v.name.as_str())
        .collect();
    assert_eq!(
        module,
        [
            "LU2-10A, 10 W",
            "LU3-20A, 20 W",
            "LU3-40A, 40 W mode",
            "LU3-40A, 20 W mode",
            "LR4-1A, 1.3 W infrared",
            "LR4-2B, 2 W infrared"
        ]
    );
    let extension: Vec<&str> = ortur.axes[1]
        .variants
        .iter()
        .map(|v| v.name.as_str())
        .collect();
    assert_eq!(extension, ["no extension", "Y extension kit"]);
}

#[test]
fn c13_choosing_a_combination_changes_the_details_and_what_open_sends() {
    let sim = sim_full();
    let mut screen = StartScreen::default();
    screen.select_machine(ORTUR, &sim);
    assert_eq!(screen.machine.as_deref(), Some(ORTUR_DEFAULT));
    screen.choose(Choice::Controller(ControllerId::Grblhal), &sim);
    screen.choose_file("grblhal-3axis.nc");
    let row = screen.selected_row(&sim).unwrap();
    let work_area = |screen: &StartScreen| {
        let shown = details_of(&row, screen.machine.as_deref(), &sim);
        shown
            .rows
            .iter()
            .find(|d| d.label == "Work area")
            .unwrap()
            .value
            .clone()
    };
    assert_eq!(work_area(&screen), "400 x 400 mm");
    // Module LU2-10A stays, the extension becomes the kit.
    screen.choose_variant(1, "y-850", &sim);
    assert_eq!(
        screen.machine.as_deref(),
        Some("db:ortur-laser-master-3--lu2-10a--y-850")
    );
    assert_eq!(work_area(&screen), "400 x 850 mm");
    let Some(ClientMessage::Open { machine, .. }) = screen.open_message(&sim) else {
        panic!("Open is disabled");
    };
    assert_eq!(machine, "db:ortur-laser-master-3--lu2-10a--y-850");
    assert!(
        screen
            .summary(&sim)
            .starts_with("Ortur Laser Master 3 (LU2-10A, 10 W, Y extension kit) \u{b7} grblHAL"),
        "{}",
        screen.summary(&sim)
    );
    // The list row keeps the default combination's work area.
    assert_eq!(screen.selected_row(&sim).unwrap().area_text(), "400 x 400");
    // LU3-20A with the kit has no work area: Open is disabled with the work-area text, the row stays enabled.
    screen.choose_variant(0, "lu3-20a", &sim);
    assert_eq!(
        screen.machine.as_deref(),
        Some("db:ortur-laser-master-3--lu3-20a--y-850")
    );
    assert!(screen.open_message(&sim).is_none());
    assert!(!screen.can_open(&sim));
    let why = screen.open_blocker(&sim).unwrap();
    assert!(
        why.contains("the work area of this combination is not known"),
        "{why}"
    );
    assert!(screen.selected_row(&sim).unwrap().runnable);
    assert_eq!(work_area(&screen), "-");
    // Back to a combination that has one.
    screen.choose_variant(1, "none", &sim);
    assert!(screen.can_open(&sim));
}

#[test]
fn c13_placeholders_are_disabled_rows_with_their_why_not_and_dashes() {
    let sim = sim_full();
    let all = rows(&sim);
    let xtool = row_named(&all, "db:xtool-s1");
    assert!(xtool.placeholder && !xtool.runnable);
    assert!(
        xtool
            .why_not
            .as_deref()
            .unwrap()
            .starts_with("Known, not yet described: No vendor document")
    );
    assert_eq!(xtool.area_text(), "-");
    assert_eq!(xtool.controller_text(), "-");
    let sculpfun = row_named(&all, "db:sculpfun-s30");
    assert!(sculpfun.placeholder && !sculpfun.runnable);
    assert_eq!(sculpfun.kind_text(), "Laser");
    // A placeholder is not chosen by the keys: it is not runnable.
    let mut screen = StartScreen::default();
    screen.select_machine("db:xtool-s1", &sim);
    assert!(!screen.can_open(&sim));
}

#[test]
fn c13_the_search_matches_variant_names_and_volks_finds_only_the_vf1() {
    let sim = sim_full();
    let all = rows(&sim);
    let find = |search: &str| -> Vec<String> {
        visible(&all, search, &Filters::default())
            .into_iter()
            .map(|row| row.id.clone())
            .collect()
    };
    assert!(find("lu3").contains(&ORTUR.to_owned()));
    assert_eq!(find("volks"), ["db:unclephil-volksfraese-vf1"]);
    assert!(matches_search(row_named(&all, ORTUR), "infrared"));
    // A match on a variant does not change the selection.
    let mut screen = StartScreen::default();
    screen.select_machine(ORTUR, &sim);
    screen.set_search("lr4".to_owned());
    assert_eq!(screen.machine.as_deref(), Some(ORTUR_DEFAULT));
}

#[test]
fn c13_the_controller_filter_offers_the_names_the_catalog_has() {
    let sim = sim_full();
    assert_eq!(
        controller_names(&rows(&sim)),
        [
            "grbl",
            "grblhal",
            "redline",
            "buildbotics",
            "carbide-motion"
        ]
    );
    let all = rows(&sim);
    let redline = Filters {
        controller: Some("redline".to_owned()),
        ..Filters::default()
    };
    let shown: Vec<&str> = visible(&all, "", &redline)
        .into_iter()
        .filter(|row| !row.file)
        .map(|row| row.id.as_str())
        .collect();
    for id in [
        "db:onefinity-elite-foreman",
        "db:onefinity-elite-journeyman",
        "db:onefinity-elite-woodworker",
    ] {
        assert!(shown.contains(&id), "{id}");
    }
    assert!(!shown.contains(&"db:unclephil-volksfraese-vf1"));
    assert!(!shown.contains(&"db:sienci-altmill-4x8"));
}

/// Spec anjs part A1, ux-notes "Facts on the start screen": a catalog mill with home switches shows where they are assumed.
#[test]
fn anjs_a_mill_with_home_switches_shows_their_assumed_positions() {
    let sim = sim_full();
    let all = rows(&sim);
    let vf1 = details_of(row_named(&all, "db:unclephil-volksfraese-vf1"), None, &sim);
    let row = vf1
        .rows
        .iter()
        .find(|detail| detail.label == "Switch positions")
        .unwrap_or_else(|| panic!("{:?}", vf1.rows));
    assert_eq!(row.value, "X \u{2212}1, Y \u{2212}1, Z +1 mm (home)");
    assert_eq!(row.tag, machsim_app::start_machines::Tag::Assumed);
    // A machine without `homing = true` has no such row.
    let plain = all
        .iter()
        .filter(|row| !row.file && row.runnable)
        .map(|row| details_of(row, None, &sim))
        .filter(|shown| {
            shown
                .rows
                .iter()
                .all(|detail| detail.label != "Switch positions")
        })
        .count();
    assert!(plain > 0);
}

#[test]
fn a_machine_without_a_simulator_says_it_runs_on_grblhal() {
    let sim = sim_full();
    let all = rows(&sim);
    let foreman = row_named(&all, "db:onefinity-elite-foreman");
    assert!(foreman.runnable);
    let shown = details_of(foreman, None, &sim);
    assert_eq!(
        shown.stand_in.as_deref(),
        Some("Redline CNC controller, simulated with grblHAL (no simulator for redline)")
    );
    let mut screen = StartScreen::default();
    screen.select_machine("db:onefinity-elite-foreman", &sim);
    let hal = screen
        .controller_rows(&sim)
        .into_iter()
        .find(|row| row.choice == Choice::Controller(ControllerId::Grblhal))
        .unwrap();
    assert_eq!(hal.label, "grblHAL (for redline)");
}

#[test]
fn clicking_the_chosen_row_again_keeps_the_picked_combination() {
    let sim = sim_full();
    let mut screen = StartScreen::default();
    screen.select_machine(ORTUR, &sim);
    screen.choose_variant(0, "lu3-40a-40w", &sim);
    screen.choose_variant(1, "y-850", &sim);
    let picked = screen.machine.clone();
    assert_eq!(
        picked.as_deref(),
        Some("db:ortur-laser-master-3--lu3-40a-40w--y-850")
    );
    // The list sends the row's own id on every click, also on the row that is already chosen.
    screen.select_machine(ORTUR, &sim);
    assert_eq!(screen.machine, picked);
    // Another row and back is a new choice: the default combination.
    screen.select_machine("db:unclephil-volksfraese-vf1", &sim);
    screen.select_machine(ORTUR, &sim);
    assert_eq!(screen.machine.as_deref(), Some(ORTUR_DEFAULT));
}

#[test]
fn the_controller_filter_leaves_out_placeholders_that_name_no_controller() {
    let sim = sim_full();
    let all = rows(&sim);
    let filters = Filters {
        controller: Some("redline".to_owned()),
        ..Filters::default()
    };
    let shown = visible(&all, "", &filters);
    // The three Elite machines, and the machine files, which name no controller and match any.
    let ids: Vec<&str> = shown.iter().map(|row| row.id.as_str()).collect();
    assert_eq!(ids.len(), 6, "{ids:?}");
    assert_eq!(shown.iter().filter(|row| row.file).count(), 3, "{ids:?}");
    assert!(
        shown
            .iter()
            .all(|row| row.file || row.id.contains("onefinity-elite")),
        "{ids:?}"
    );
    assert!(shown.iter().all(|row| !row.placeholder), "{ids:?}");
}

#[test]
fn a_recent_setup_of_a_combination_finds_its_row_and_opens() {
    let sim = sim_full();
    for machine in [
        ORTUR,
        ORTUR_DEFAULT,
        "db:ortur-laser-master-3--lu2-10a--y-850",
    ] {
        let setup = machsim_core::recent::RecentSetup {
            machine: machine.to_owned(),
            controller: Some(ControllerId::Grblhal),
            program: Some("grblhal-3axis.nc".to_owned()),
            recording: None,
            sender: None,
            job: None,
            pace: machsim_core::stream::Pace::RealTime,
            at: 1,
        };
        assert_eq!(
            machsim_app::start_open::recent_missing(&setup, &sim),
            None,
            "{machine}"
        );
        let (name, _) = machsim_app::start_open::recent_lines(&setup, &sim);
        assert_eq!(name, "Ortur Laser Master 3", "{machine}");
    }
}
