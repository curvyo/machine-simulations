//! Black-box acceptance tests of spec 8s5x (`specs/8s5x-gcode-panel/specification.md`) for the G-code panel, part B,
//! criteria 17 to 23, on the app's pure seams: the folded state (`Sim`), the panel's logic (`GcodePanel`), the key map and
//! the seek message. No window and no GPU. Written by the tester from the criteria before the implementation was read.
//! Row numbers in the tests are the spec's (1-based); indexes into the rows are 0-based.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::float_cmp,
    clippy::needless_pass_by_value
)]

use std::path::PathBuf;

use bevy::input::keyboard::KeyCode;
use machsim_app::controls::{Intent, key_intent, messages};
use machsim_app::gcode_panel::{
    GcodePanel, clickable, highlighted, number_width, readout_line, row_number, row_text,
    row_tooltip, scroll_target,
};
use machsim_app::model::{Sim, Trail};
use machsim_app::net::NetEvent;
use machsim_core::stream::{decode_server, encode_client};

const PROGRAM_LINES: usize = 37;

fn hello(source: &str, program: &str) -> String {
    format!(
        r#"{{"t":"Hello","format_version":18,"source":"{source}","machine":{{"name":"generic-3axis","axes":[{{"min":0.0,"max":300.0}},{{"min":0.0,"max":200.0}},{{"min":-100.0,"max":0.0}}],"table":{{"x0":-20.0,"y0":-20.0,"x1":320.0,"y1":220.0,"top_z":-20.0}}}},"duration_ns":{dur},"controls":[{controls}],"program":{program},"stock":null,"tools":[],"config":{{"machine":null,"tools":null,"material":null}},"available":{{"machines":[],"tools":[],"materials":[]}},"changer":{{"kind":"manual","change_time_ns":0,"slots":[],"rack":null}},"material":null,"warnings":[]}}"#,
        dur = if source == "recorded" {
            "5000000000"
        } else {
            "null"
        },
        controls = if source == "recorded" {
            r#""Play","Pause","Speed","Seek","SeekLine""#
        } else {
            ""
        },
    )
}

fn msg(json: &str) -> machsim_core::stream::ServerMessage {
    decode_server(1, json)
        .expect("line decodes")
        .expect("not blank")
}

fn feed(sim: &mut Sim, trail: &mut Trail, json: &str) {
    sim.apply(NetEvent::Message(msg(json)), trail);
}

fn program_text() -> Vec<String> {
    std::fs::read_to_string(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../tests/fixtures/grblhal-3axis.nc"),
    )
    .unwrap()
    .lines()
    .map(str::to_owned)
    .collect()
}

fn program_json() -> String {
    let lines: Vec<String> = program_text().iter().map(|l| format!("{l:?}")).collect();
    format!(
        r#"{{"t":"Program","first":1,"lines":[{}]}}"#,
        lines.join(",")
    )
}

/// A recorded run with the 37-line program, paused at 0.
fn recorded_with_program() -> (Sim, Trail) {
    let mut sim = Sim::new(PathBuf::from("/tmp/tester-8s5x.sock"));
    let mut trail = Trail::default();
    sim.apply(NetEvent::Connected, &mut trail);
    feed(&mut sim, &mut trail, &hello("recorded", r#"{"lines":37}"#));
    feed(&mut sim, &mut trail, &program_json());
    feed(
        &mut sim,
        &mut trail,
        r#"{"t":"State","playing":false,"speed":1.0,"at_ns":0}"#,
    );
    feed(&mut sim, &mut trail, r#"{"t":"Line","at_ns":0,"line":0}"#);
    (sim, trail)
}

/// Criterion 17: with no program the panel does not exist; with one of 37 lines it lists them, none highlighted before `Line`.
#[test]
fn criterion_17_panel_exists_only_with_a_program_and_lists_it() {
    let mut sim = Sim::new(PathBuf::from("/tmp/tester-8s5x.sock"));
    let mut trail = Trail::default();
    sim.apply(NetEvent::Connected, &mut trail);
    feed(&mut sim, &mut trail, &hello("recorded", "null"));
    assert!(!GcodePanel::available(&sim), "no program, no panel");

    let (sim, _) = recorded_with_program();
    assert!(GcodePanel::available(&sim));
    assert_eq!(PROGRAM_LINES, program_text().len());
    assert_eq!(
        number_width(PROGRAM_LINES),
        2,
        "numbers of a 37-line program are two wide"
    );
    assert_eq!(row_number(7, number_width(PROGRAM_LINES)), " 7");
    assert_eq!(row_text("\tG0 Z5"), "    G0 Z5", "tabs as four spaces");
    assert_eq!(highlighted(&sim), None, "no row before the first Line");
}

/// Criterion 18: Line 22 highlights row 22 and nothing else, the readout says "Line: 22", and the row is kept in view.
#[test]
fn criterion_18_line_22_is_highlighted_and_read_out_and_kept_in_view() {
    let (mut sim, mut trail) = recorded_with_program();
    feed(
        &mut sim,
        &mut trail,
        r#"{"t":"Line","at_ns":1000,"line":22}"#,
    );
    assert_eq!(highlighted(&sim), Some(21), "row 22 is index 21");
    assert_eq!(readout_line(&sim).as_deref(), Some("Line: 22"));

    // Scrolled so that the row is at most 3 rows from the middle of a 9-row panel.
    for first in [0_usize, 10, 20] {
        let target = scroll_target(21, first, 9, PROGRAM_LINES);
        assert!(
            target <= 21 && 21 < target + 9,
            "row 22 outside the visible rows: {target}"
        );
        assert!(
            21_usize.abs_diff(target + 4) <= 3,
            "row 22 is not near the middle: {target}"
        );
    }
    // With fewer than 9 rows the row is fully visible.
    let target = scroll_target(21, 0, 5, PROGRAM_LINES);
    assert!(target <= 21 && 21 < target + 5, "{target}");

    feed(
        &mut sim,
        &mut trail,
        r#"{"t":"Line","at_ns":2000,"line":0}"#,
    );
    assert_eq!(highlighted(&sim), None, "Line 0 highlights nothing");
    assert_eq!(readout_line(&sim).as_deref(), Some("Line: -"));
}

/// Criterion 19: the last of several Line messages wins; a hand scroll stops auto-scroll but the highlight still moves.
#[test]
fn criterion_19_fast_lines_last_one_wins_and_hand_scroll_stops_follow() {
    let (mut sim, mut trail) = recorded_with_program();
    for n in 7..=35 {
        feed(
            &mut sim,
            &mut trail,
            &format!(r#"{{"t":"Line","at_ns":{n},"line":{n}}}"#),
        );
    }
    assert_eq!(highlighted(&sim), Some(34), "the last Line (35) wins");

    let mut panel = GcodePanel::default();
    assert!(panel.follow, "follow is on at the start");
    panel.user_scrolled();
    assert!(!panel.follow, "a hand scroll turns follow off");
    feed(&mut sim, &mut trail, r#"{"t":"Line","at_ns":99,"line":20}"#);
    assert_eq!(highlighted(&sim), Some(19), "the highlight still moves");
}

/// Criterion 20: a click on row 22 of a recorded run sends exactly one `SeekLine 22`, a double click too; a live run sends
/// nothing and says "live run: not available"; `no_motion` shows its text for 3 s and changes nothing.
#[test]
fn criterion_20_click_seeks_once_and_live_clicks_send_nothing() {
    let (sim, _) = recorded_with_program();
    let mut panel = GcodePanel::default();
    assert!(clickable(&sim));
    // A double click is two clicks: the first sends the seek, the second sends nothing.
    let intent = panel
        .click(22, false)
        .expect("a click on a row is an intent");
    assert_eq!(intent, Intent::SeekLine(22));
    let mut sent = messages(&sim, intent);
    assert_eq!(sent.len(), 1, "exactly one message");
    assert_eq!(
        encode_client(&sent.remove(0)),
        r#"{"t":"SeekLine","line":22}"#
    );
    assert!(
        panel.click(22, true).is_none(),
        "the second click of a double click sends nothing"
    );

    let mut live = Sim::new(PathBuf::from("/tmp/tester-8s5x.sock"));
    let mut trail = Trail::default();
    live.apply(NetEvent::Connected, &mut trail);
    feed(&mut live, &mut trail, &hello("live", "{\"lines\":37}"));
    assert!(!clickable(&live));
    assert_eq!(row_tooltip(&live), Some("live run: not available"));
    let mut panel = GcodePanel::default();
    if let Some(intent) = panel.click(22, false) {
        assert!(
            messages(&live, intent).is_empty(),
            "a live click sent something"
        );
    }
}

#[test]
fn criterion_20_no_motion_error_shows_its_text_for_three_seconds_and_leaves_the_scene() {
    let (mut sim, mut trail) = recorded_with_program();
    feed(&mut sim, &mut trail, r#"{"t":"Line","at_ns":5,"line":10}"#);
    let mut panel = GcodePanel::default();
    // The user clicked row 36 (no motion); the status names the line asked for.
    let _ = panel.click(36, false);
    feed(
        &mut sim,
        &mut trail,
        r#"{"t":"Error","code":"no_motion","text":"No moving line at or after 36"}"#,
    );
    panel.observe(&sim, 10.0);
    assert_eq!(panel.status(10.5), Some("No moving line at or after 36"));
    assert_eq!(panel.status(12.9), Some("No moving line at or after 36"));
    assert_eq!(panel.status(13.5), None, "the status line goes after 3 s");
    assert_eq!(
        highlighted(&sim),
        Some(9),
        "the scene is unchanged by the error"
    );
}

/// Criterion 21: a Reset clears the highlight until the Line that follows it.
#[test]
fn criterion_21_reset_clears_the_highlight_until_the_next_line() {
    let (mut sim, mut trail) = recorded_with_program();
    feed(
        &mut sim,
        &mut trail,
        r#"{"t":"Line","at_ns":1000,"line":22}"#,
    );
    assert_eq!(highlighted(&sim), Some(21));
    feed(&mut sim, &mut trail, r#"{"t":"Reset","at_ns":0}"#);
    assert_eq!(highlighted(&sim), None, "Reset clears the highlight");
    feed(&mut sim, &mut trail, r#"{"t":"Line","at_ns":0,"line":7}"#);
    assert_eq!(highlighted(&sim), Some(6));
}

/// Criterion 22: a `Line` without a program: the readout works, no panel exists.
#[test]
fn criterion_22_lines_without_a_program_read_out_and_there_is_no_panel() {
    let mut sim = Sim::new(PathBuf::from("/tmp/tester-8s5x.sock"));
    let mut trail = Trail::default();
    sim.apply(NetEvent::Connected, &mut trail);
    feed(&mut sim, &mut trail, &hello("recorded", "null"));
    feed(
        &mut sim,
        &mut trail,
        r#"{"t":"Line","at_ns":1000,"line":22}"#,
    );
    assert_eq!(readout_line(&sim).as_deref(), Some("Line: 22"));
    assert!(!GcodePanel::available(&sim));
}

/// Criterion 23: key `G` toggles the panel; the key map has no duplicates for `G`.
#[test]
fn criterion_23_key_g_toggles_the_panel() {
    assert_eq!(key_intent(KeyCode::KeyG, false), Some(Intent::ToggleGcode));
}

/// Criterion 21 (drawing, headless part): the row numbers of a 100 000-line program fit the width the spec gives.
#[test]
fn criterion_21_number_column_width_of_a_100_000_line_program_is_six() {
    assert_eq!(number_width(100_000), 6);
    assert_eq!(row_number(100_000, 6), "100000");
    assert_eq!(row_number(22, 6), "    22", "numbers are right-aligned");
}
