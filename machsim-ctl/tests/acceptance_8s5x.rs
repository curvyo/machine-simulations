//! Spec 8s5x criterion 14 for the binary: `machsim-ctl run --gcode` numbers and sends a grblHAL program and the event
//! file starts with the program block. The gate runs the stand-in; the real simulator test is `#[ignore]` (nightly).

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::{Path, PathBuf};
use std::process::Command;

use machsim_core::{ClockRate, FirmwareEvent, parse_event_file};

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("..")
}

fn scratch(name: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("acc-8s5x-{name}"));
    drop(std::fs::remove_dir_all(&dir));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn spike() -> PathBuf {
    root().join("tests/fixtures/grblhal-3axis.nc")
}

/// Runs `machsim-ctl run --gcode` with `firmware` and returns the event file.
fn ctl(name: &str, firmware: &Path, gcode: &Path) -> (std::process::Output, String) {
    let events = scratch(name).join("out.txt");
    let output = Command::new(env!("CARGO_BIN_EXE_machsim-ctl"))
        .args(["run", "--gcode"])
        .arg(gcode)
        .arg("--events")
        .arg(&events)
        .arg("--firmware")
        .arg(firmware)
        .args(["--speed", "0", "--setup", "$341=0", "--config"])
        .arg(root().join("config"))
        .output()
        .unwrap();
    let text = std::fs::read_to_string(&events).unwrap_or_default();
    (output, text)
}

fn marks(events: &[FirmwareEvent]) -> Vec<u32> {
    events
        .iter()
        .filter_map(|event| match event {
            FirmwareEvent::Line { line, .. } => Some(*line),
            _ => None,
        })
        .collect()
}

#[test]
fn c14_the_event_file_starts_with_the_37_program_lines_and_parses() {
    let stand_in = root().join("tests/stand-in/grblhal_stand_in.py");
    let (output, text) = ctl("stand-in", &stand_in, &spike());
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let rows: Vec<&str> = text.lines().collect();
    let program = std::fs::read_to_string(spike()).unwrap();
    for (index, original) in program.lines().enumerate() {
        assert_eq!(rows[index], format!("0 G {} {original}", index + 1));
    }
    let file = parse_event_file(&text, ClockRate::GRBLHAL_SIM).unwrap();
    assert_eq!(file.program.unwrap().len(), 37);
    // The stand-in moves on G0 and G1 only: the lines it can draw.
    assert_eq!(
        marks(&file.events),
        [
            7, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 20, 27, 28, 30, 35
        ]
    );
}

#[test]
fn c3_a_line_that_is_too_long_is_refused_before_any_firmware_starts() {
    let dir = scratch("too-long");
    let gcode = dir.join("long.nc");
    std::fs::write(&gcode, format!("G0 X1\n{}\n", "x".repeat(241))).unwrap();
    let stand_in = root().join("tests/stand-in/grblhal_stand_in.py");
    let (output, text) = ctl("too-long-run", &stand_in, &gcode);
    assert!(!output.status.success());
    let error = String::from_utf8_lossy(&output.stderr);
    assert!(error.contains("line 2") && error.contains("241"), "{error}");
    assert!(text.is_empty(), "no event file content: {text}");
}

#[test]
#[ignore = "needs firmware/grblhal-sim/build/grblHAL_sim from scripts/build_grblhal.sh"]
fn c14_the_real_simulator_writes_the_l_lines_and_nothing_else_differs_from_3axis_fast_a() {
    let firmware = machsim_firmware_io::locate(None).unwrap();
    let (output, text) = ctl("real", &firmware, &spike());
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let file = parse_event_file(&text, ClockRate::GRBLHAL_SIM).unwrap();
    assert_eq!(
        marks(&file.events),
        [
            7, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 20, 22, 23, 24, 27, 28, 29, 30, 35
        ]
    );
    // Without the L lines the step events are those of the run before the lines existed: same count, axes, directions.
    let old = {
        let mut text = String::new();
        let file =
            std::fs::File::open(root().join("tests/fixtures/3axis-fast-a.events.txt.gz")).unwrap();
        std::io::Read::read_to_string(&mut flate2::read::GzDecoder::new(file), &mut text).unwrap();
        parse_event_file(&text, ClockRate::GRBLHAL_SIM)
            .unwrap()
            .events
    };
    let steps = |events: &[FirmwareEvent]| -> Vec<(u8, u8)> {
        events
            .iter()
            .filter_map(|event| match event {
                FirmwareEvent::Step { axes, negative, .. } => Some((axes.0, negative.0)),
                _ => None,
            })
            .collect()
    };
    assert_eq!(steps(&file.events), steps(&old));
}
