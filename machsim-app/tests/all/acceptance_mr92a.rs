//! Tester's black-box acceptance test of spec mr92 part A criterion 13 (the start screen's rows and search, headless) and
//! the edge "search text matching only a variant name". Written from the spec; the expected values are hand-written.

use std::path::PathBuf;

use machsim_app::model::{Sim, Trail};
use machsim_app::net::NetEvent;
use machsim_app::start_machines::{Filters, Row, matches_search, rows, visible};
use machsim_core::catalog::Catalog;
use machsim_core::stream::{ServerMessage, Source};

use crate::support::hello;

fn sim_with_snapshot() -> Sim {
    let mut sim = Sim::new(PathBuf::from("/run/test/machsim.sock"));
    let mut trail = Trail::default();
    sim.apply(NetEvent::Connected, &mut trail);
    sim.apply(
        NetEvent::Message(hello(Source::None, None, &[])),
        &mut trail,
    );
    let message: ServerMessage = Catalog::load().unwrap().message().unwrap();
    sim.apply(NetEvent::Message(message), &mut trail);
    sim
}

fn catalog_rows(all: &[Row]) -> Vec<&Row> {
    all.iter().filter(|row| row.id.starts_with("db:")).collect()
}

#[test]
fn c13_the_list_has_one_row_per_catalog_entry_and_the_files() {
    let sim = sim_with_snapshot();
    let all = rows(&sim);
    // 53 entries, one row each: the Ortur with its modules is one row, placeholders are rows too.
    assert_eq!(catalog_rows(&all).len(), 53);
    assert_eq!(
        all.iter()
            .filter(|row| row.name.contains("Ortur Laser Master 3"))
            .count(),
        1
    );
}

#[test]
fn c13_the_search_volks_keeps_only_the_vf1() {
    let sim = sim_with_snapshot();
    let all = rows(&sim);
    let found: Vec<&Row> = visible(&all, "volks", &Filters::default())
        .into_iter()
        .filter(|row| row.id.starts_with("db:"))
        .collect();
    assert_eq!(
        found.len(),
        1,
        "{:?}",
        found.iter().map(|r| &r.id).collect::<Vec<_>>()
    );
    assert_eq!(found[0].id, "db:unclephil-volksfraese-vf1");
}

#[test]
fn c13_the_search_lu3_keeps_the_ortur_row_by_its_variant_name_only() {
    // edge: the search text matches a variant name only (the row's own name has no "lu3").
    let sim = sim_with_snapshot();
    let all = rows(&sim);
    let ortur = all
        .iter()
        .find(|row| row.name.contains("Ortur Laser Master 3"))
        .expect("the Ortur row");
    assert!(!ortur.name.to_lowercase().contains("lu3"), "{}", ortur.name);
    assert!(matches_search(ortur, "lu3"));
    let found = visible(&all, "lu3", &Filters::default());
    assert!(
        found
            .iter()
            .any(|row| row.name.contains("Ortur Laser Master 3"))
    );
}

#[test]
fn c13_a_placeholder_row_is_found_by_its_name() {
    let sim = sim_with_snapshot();
    let all = rows(&sim);
    let found = visible(&all, "xtool-s1", &Filters::default());
    assert!(found.iter().any(|row| row.id == "db:xtool-s1"));
}

#[test]
fn c13_edge_a_search_matching_nothing_shows_no_catalog_row() {
    // edge: a search text that matches no catalog entry, variant or name.
    let sim = sim_with_snapshot();
    let all = rows(&sim);
    let found = visible(&all, "zz-no-such-machine-qq", &Filters::default());
    assert!(catalog_rows_owned(&found).is_empty());
}

fn catalog_rows_owned<'a>(list: &[&'a Row]) -> Vec<&'a Row> {
    list.iter()
        .copied()
        .filter(|row| row.id.starts_with("db:"))
        .collect()
}
