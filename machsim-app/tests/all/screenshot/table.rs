//! Spec mr92 part B criterion 27: the pictures of the table and the travel box. Ignored like the other screenshot tests (a
//! display and the built `machsim-server`); the tester and the lead view the PNGs in `target/screenshots/`.

use std::path::Path;

use super::{keep, shoot, shoot_start};

/// Runs the server with `server_args` and the app with `app_args`, keeps the picture as `name` and checks that it is not
/// one colour.
fn take(name: &str, server_args: &[&str], app_args: &[&str]) {
    let (pixels, channels, picture) = shoot(name, server_args, app_args);
    let first = &pixels[..channels];
    assert!(
        pixels.chunks(channels).any(|pixel| pixel != first),
        "{name}: a single colour"
    );
    keep(&picture, name);
    println!("picture: {}", picture.display());
}

const LINES: &str = "tests/fixtures/3axis-lines.events.txt.gz";

#[test]
#[ignore = "needs a display, a GPU or software Vulkan, and the built machsim-server"]
fn c27_the_volksfraese_vf1_shows_its_table_the_travel_on_it_and_the_stock() {
    const SMALL: [&str; 2] = ["--window", "800x500"];
    let server = [
        "--events",
        LINES,
        "--machine",
        "db:unclephil-volksfraese-vf1",
    ];
    // Issue 118: a frame of the VF1 scene costs 1 to 4 s on the software renderer at the default window (1280x800) and the
    // picture waits for 14 of them (6 to settle, 5 idle, 3 to capture): 81 s alone and over 120 s beside two other pictures.
    // At 800x500 a frame costs a fifth of that, and the three pictures take under 30 s. The pictures are smaller, and show
    // what they showed.
    take("table-vf1-default", &server, &SMALL);
    take(
        "table-vf1-framed",
        &server,
        &["--screenshot-key", "f", SMALL[0], SMALL[1]],
    );
    // The low view along Y: the travel box ends at the table top.
    take(
        "table-vf1-low",
        &server,
        &[
            "--screenshot-key",
            "f",
            "--screenshot-key",
            "1",
            SMALL[0],
            SMALL[1],
        ],
    );
}

#[test]
#[ignore = "needs a display, a GPU or software Vulkan, and the built machsim-server"]
fn c27_the_built_in_machine_shows_the_dashed_part_below_the_table() {
    let server = ["--events", LINES];
    take("table-builtin-framed", &server, &["--screenshot-key", "f"]);
    take(
        "table-builtin-low",
        &server,
        &["--screenshot-key", "f", "--screenshot-key", "1"],
    );
}

#[test]
#[ignore = "needs a display, a GPU or software Vulkan, and the built machsim-server"]
fn c27_the_atc_router_shows_its_table_with_the_rack_on_it() {
    take(
        "table-atc",
        &[
            "--events",
            LINES,
            "--config",
            "config",
            "--machine",
            "atc-router",
            "--tools",
            "atc-tools",
            "--material",
            "pine",
        ],
        &["--screenshot-key", "f"],
    );
}

#[test]
#[ignore = "needs a display, a GPU or software Vulkan, and the built machsim-server"]
fn c27_a_machine_file_with_a_table_offset_and_a_stock_sunk_into_the_table() {
    let config = [
        "--events",
        LINES,
        "--config",
        "tests/fixtures/table-config",
        "--machine",
        "offset-router",
    ];
    take("table-offset", &config, &["--screenshot-key", "f"]);
    let sunk = [
        "--events",
        LINES,
        "--config",
        "tests/fixtures/table-config",
        "--machine",
        "offset-router",
        "--material",
        "pine-sunk",
    ];
    take("table-stock-in-table", &sunk, &["--screenshot-key", "f"]);
}

#[test]
#[ignore = "needs a display, a GPU or software Vulkan, and the built machsim-server"]
fn c27_a_program_below_the_table_top_shows_the_warning_and_a_raised_stock_its_risers() {
    take(
        "table-tool-in-table",
        &[
            "--events",
            "tests/fixtures/table-dip.events.txt.gz",
            "--config",
            "tests/fixtures/table-config",
            "--machine",
            "dip-router",
            "--tools",
            "probe-tools",
            "--material",
            "pine-probe",
        ],
        &["--screenshot-key", "f"],
    );
}

#[test]
#[ignore = "needs a display, a GPU or software Vulkan, and the built machsim-server"]
fn c27_a_laser_shows_its_bed_and_the_label_without_z() {
    take(
        "table-laser",
        &[
            "--events",
            "tests/fixtures/laser-square.events.txt.gz",
            "--config",
            "config",
            "--job",
            "laser-demo",
        ],
        &["--screenshot-key", "f"],
    );
}

#[test]
#[ignore = "needs a display, a GPU or software Vulkan, and the built machsim-server"]
fn c27_the_start_screen_shows_the_table_rows_of_the_vf1_and_of_an_assumed_table() {
    shoot_start(
        "table-start-vf1",
        &["kind:cnc", "machine:db:unclephil-volksfraese-vf1"],
        None,
    );
    shoot_start(
        "table-start-assumed",
        &["search:nomad", "machine:db:carbide3d-nomad-3"],
        None,
    );
    assert!(Path::new(env!("CARGO_TARGET_TMPDIR")).exists());
}
