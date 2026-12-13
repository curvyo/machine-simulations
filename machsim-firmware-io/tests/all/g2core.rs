//! Spec avqf at the level of the library: the adapter on recorded files and the launcher on the stand-in; no g2core and
//! no 32-bit library in the gate (the tests against the real one are `#[ignore]` in `g2core_live.rs`). Criterion numbers
//! refer to `specs/avqf-g2core-controller/specification.md`.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use machsim_core::{ClockRate, FirmwareEvent, parse_event_file, parse_events};
use machsim_firmware_io::{
    Error, G2CoreConfig, g2core_to_events, locate_g2core, rebase_idle, run_g2core,
};

use crate::support::{g2core_stand_in, gunzip, root, scratch};

const SECOND: u64 = 16_000_000;

fn fixture_program() -> String {
    std::fs::read_to_string(root().join("tests/fixtures/fluidnc-3axis.nc")).unwrap()
}

fn setup() -> String {
    std::fs::read_to_string(root().join("firmware-configs/g2core/setup.gcode")).unwrap()
}

fn recorded() -> machsim_firmware_io::Converted {
    g2core_to_events(
        &fixture_program(),
        &setup(),
        &gunzip("g2core-3axis.steps.txt.gz"),
        &gunzip("g2core-3axis.recording.jsonl.gz"),
    )
    .unwrap()
}

/// Per axis: the steps taken, the net position and the lowest and highest position, all in steps.
struct Axes {
    count: [u64; 3],
    net: [i64; 3],
    low: [i64; 3],
    high: [i64; 3],
    /// Time of every step of the axis, in nanoseconds.
    ticks: [Vec<u64>; 3],
}

fn axes(events: &str) -> Axes {
    let mut found = Axes {
        count: [0; 3],
        net: [0; 3],
        low: [0; 3],
        high: [0; 3],
        ticks: [vec![], vec![], vec![]],
    };
    for event in parse_events(events, ClockRate::GRBLHAL_SIM).unwrap() {
        if let FirmwareEvent::Step { at, axes, negative } = event {
            for axis in 0..3 {
                if axes.0 >> axis & 1 == 1 {
                    found.count[axis] += 1;
                    found.net[axis] += if negative.0 >> axis & 1 == 1 { -1 } else { 1 };
                    found.low[axis] = found.low[axis].min(found.net[axis]);
                    found.high[axis] = found.high[axis].max(found.net[axis]);
                    found.ticks[axis].push(at.0);
                }
            }
        }
    }
    found
}

/// The `pos` of the recording's `end` record.
fn end_position(recording: &str) -> Vec<i64> {
    let end = recording.lines().last().unwrap();
    assert!(end.contains("\"t\":\"end\""), "{end}");
    let pos = end
        .split("\"pos\":[")
        .nth(1)
        .unwrap()
        .split(']')
        .next()
        .unwrap();
    pos.split(',').map(|n| n.parse().unwrap()).collect()
}

fn run(name: &str, program: &str) -> (String, Vec<machsim_firmware_io::Rejection>) {
    let events = scratch(name).join("events.txt");
    let rejections = run_g2core(
        &G2CoreConfig {
            executable: g2core_stand_in(),
            events: events.clone(),
            program: program.to_owned(),
            raw: None,
        },
        &AtomicBool::new(false),
    )
    .unwrap();
    (std::fs::read_to_string(events).unwrap(), rejections)
}

#[test]
fn c04_the_recorded_run_converts_to_the_recorded_events_byte_for_byte() {
    let converted = recorded();
    assert_eq!(converted.events, gunzip("g2core-3axis.events.txt.gz"));
    assert_eq!(converted.rejections, Vec::new());
}

#[test]
fn c04_the_events_parse_sum_to_the_recordings_final_position_and_keep_to_three_axes() {
    let converted = recorded();
    parse_event_file(&converted.events, ClockRate::GRBLHAL_SIM).unwrap();
    let found = axes(&converted.events);
    let end = end_position(&gunzip("g2core-3axis.recording.jsonl.gz"));
    assert_eq!(found.net, [end[0], end[1], end[2]]);
    // The recording has pulses on no other motor, but the steps file would be read the same: bits above Z do not occur.
    for line in converted.events.lines().filter(|line| line.contains(" S ")) {
        let bits: u8 = line.split(' ').nth(2).unwrap().parse().unwrap();
        assert!((1..=7).contains(&bits), "{line}");
    }
    let ticks: Vec<u64> = converted
        .events
        .lines()
        .map(|line| line.split(' ').next().unwrap().parse().unwrap())
        .collect();
    assert!(ticks.windows(2).all(|pair| pair[0] <= pair[1]));
}

#[test]
fn c05_the_run_ends_one_step_over_as_g2core_wrote_it_and_the_adapter_keeps_the_pulses() {
    let found = axes(&recorded().events);
    assert_eq!(found.count, [33_001, 20_503, 7_255]);
    assert_eq!(found.net, [1, 1, 1_251]);
}

#[test]
fn c06_the_close_pulses_are_the_three_the_recording_has() {
    let found = axes(&recorded().events);
    // Times are in nanoseconds: one DDA tick is 2 500 ns, the feed limit's 40 us is 40 000.
    let minimum: Vec<u64> = found
        .ticks
        .iter()
        .map(|ticks| {
            ticks
                .windows(2)
                .map(|pair| pair[1] - pair[0])
                .min()
                .unwrap()
        })
        .collect();
    let close: Vec<usize> = found
        .ticks
        .iter()
        .map(|ticks| {
            ticks
                .windows(2)
                .filter(|pair| pair[1] - pair[0] < 40_000)
                .count()
        })
        .collect();
    assert_eq!(minimum, [62_500, 2_500, 2_500]);
    assert_eq!(close, [0, 2, 1]);
}

#[test]
fn c07_the_run_ends_within_one_step_of_grblhal_and_the_extremes_agree_within_five() {
    let (g2core, grblhal) = (
        axes(&recorded().events),
        axes(&gunzip("grblhal-3axis-nog81.events.txt.gz")),
    );
    for axis in 0..3 {
        assert!(
            (g2core.net[axis] - grblhal.net[axis]).abs() <= 1,
            "final {axis}"
        );
        assert!(
            (g2core.low[axis] - grblhal.low[axis]).abs() <= 5,
            "low {axis}"
        );
        assert!(
            (g2core.high[axis] - grblhal.high[axis]).abs() <= 5,
            "high {axis}"
        );
    }
}

#[test]
fn c08_the_spindle_lines_carry_s_within_one_percent_and_the_run_ends_with_the_spindle_off() {
    let events = recorded().events;
    let spindle: Vec<Vec<u64>> = events
        .lines()
        .filter(|line| line.split(' ').nth(1) == Some("M"))
        .map(|line| {
            line.split(' ')
                .skip(2)
                .map(|n| n.parse().unwrap())
                .collect()
        })
        .collect();
    assert_eq!(spindle.last().unwrap(), &[0, 0, 0]);
    for wanted in [12_000_u64, 8_000] {
        assert!(
            spindle.iter().any(|line| line[0] == 1
                && line[1] == 0
                && line[2].abs_diff(wanted) * 100 <= wanted),
            "no line near S{wanted}"
        );
    }
    let coolant: Vec<&str> = events
        .lines()
        .filter(|line| line.split(' ').nth(1) == Some("C"))
        .collect();
    assert_eq!(coolant.len(), 2);
    assert!(
        coolant[0].ends_with(" C 1 0") && coolant[1].ends_with(" C 0 0"),
        "{coolant:?}"
    );
}

#[test]
fn c09_the_ramp_is_not_collapsed() {
    let events = recorded().events;
    let ramp: Vec<u64> = events
        .lines()
        .filter(|line| line.split(' ').nth(1) == Some("M"))
        .map(|line| line.split(' ').nth(4).unwrap().parse().unwrap())
        .take_while(|&rpm| rpm < 12_000)
        .collect();
    // 5 rpm per millisecond from 0 to 12 000 rpm: 2 400 lines, one per millisecond, each 5 rpm above the one before.
    assert_eq!(ramp.len(), 2_400);
    assert!(ramp.windows(2).all(|pair| pair[1] == pair[0] + 5));
}

#[test]
fn c10_the_tool_changes_come_from_the_program_text_at_the_moment_of_the_command() {
    let events = recorded().events;
    let tools: Vec<&str> = events
        .lines()
        .filter(|line| line.split(' ').nth(1) == Some("T"))
        .collect();
    assert_eq!(tools.len(), 2);
    assert!(
        tools[0].ends_with(" T 1") && tools[1].ends_with(" T 2"),
        "{tools:?}"
    );
    // T1 is before the first step, T2 between the last step of the pocket and the first step of the last move.
    let first_step = events
        .lines()
        .position(|line| line.split(' ').nth(1) == Some("S"))
        .unwrap();
    let t1 = events.lines().position(|line| line == tools[0]).unwrap();
    assert!(t1 < first_step);
}

#[test]
fn c11_the_program_block_is_first_and_there_are_no_line_markers() {
    let events = recorded().events;
    let program = fixture_program();
    for (index, line) in program.lines().enumerate() {
        assert_eq!(
            events.lines().nth(index).unwrap(),
            format!("0 G {} {line}", index + 1)
        );
    }
    assert_eq!(
        events.lines().nth(program.lines().count()).unwrap(),
        "0 I 1"
    );
    assert!(
        events
            .lines()
            .all(|line| line.split(' ').nth(1) != Some("L"))
    );
}

#[test]
fn c12_a_rejected_line_is_reported_with_its_number_and_nothing_is_invented_for_it() {
    let (events, rejections) = run("avqf-c12", "G1 X1\nG98 G81 X5 Z-3 R2 F200\nG1 X0\n");
    assert_eq!(rejections.len(), 1);
    assert_eq!(rejections[0].line, 2);
    assert_eq!(
        rejections[0].describe(),
        "g2core rejected line 2 `G98 G81 X5 Z-3 R2 F200`: Gcode command unsupported (status 131)"
    );
    assert_eq!(axes(&events).net, [0, 0, 0]);
    assert_eq!(axes(&events).count, [500, 0, 0]);
}

#[test]
fn c12_a_program_that_g2core_rejects_whole_is_an_error_and_writes_nothing() {
    let events = scratch("avqf-c12b").join("events.txt");
    let error = run_g2core(
        &G2CoreConfig {
            executable: g2core_stand_in(),
            events: events.clone(),
            program: "G81 X1\nG81 X2\n".to_owned(),
            raw: None,
        },
        &AtomicBool::new(false),
    )
    .unwrap_err();
    assert!(error.to_string().contains("rejected every line"), "{error}");
    assert!(!events.exists());
}

#[test]
fn c13_two_runs_of_the_same_program_give_the_same_file() {
    let program = "T1 M6\nM3 S600\nM8\nG1 X0.04 Y0.02 F600\nG4 P0.1\nM9\nM5\nG0 X0 Y0\nM30\n";
    assert_eq!(run("avqf-c13a", program).0, run("avqf-c13b", program).0);
}

#[test]
fn c14_the_events_start_with_an_idle_marker_and_a_dwell_keeps_its_two_seconds() {
    let program = "G1 X0.004 F600\nG4 P2\nG1 X0 F600\n";
    let (events, _) = run("avqf-c14", program);
    assert!(events.lines().nth(3).unwrap() == "0 I 1", "{events}");
    for gap in [0, SECOND] {
        let rebased = rebase_idle(&events, gap).unwrap();
        let ticks: Vec<u64> = rebased
            .lines()
            .filter(|line| line.split(' ').nth(1) == Some("S"))
            .map(|line| line.split(' ').next().unwrap().parse().unwrap())
            .collect();
        assert_eq!(ticks.len(), 2);
        assert!(ticks[1] - ticks[0] >= 2 * SECOND, "gap {gap}: {ticks:?}");
    }
}

#[test]
fn c14_a_dwell_before_the_first_move_survives_rebasing_with_a_gap_of_zero() {
    let (events, _) = run("avqf-c14b", "G4 P2\nG1 X0.004 F600\n");
    let first = rebase_idle(&events, 0)
        .unwrap()
        .lines()
        .find(|line| line.split(' ').nth(1) == Some("S"))
        .map(|line| line.split(' ').next().unwrap().parse::<u64>().unwrap())
        .unwrap();
    assert!(
        (2 * SECOND..2 * SECOND + SECOND / 10).contains(&first),
        "{first}"
    );
}

#[test]
fn c16_a_missing_build_names_the_script() {
    let error = locate_g2core(Some(&scratch("avqf-c16").join("nope"))).unwrap_err();
    assert!(matches!(error, Error::G2CoreMissing(_)));
    assert!(
        error.to_string().contains("scripts/build_g2core.sh"),
        "{error}"
    );
}

/// An executable shell script in a scratch directory.
fn script(name: &str, body: &str) -> PathBuf {
    use std::os::unix::fs::PermissionsExt;
    let path = scratch(name).join("g2core-sim");
    std::fs::write(&path, format!("#!/bin/sh\n{body}\n")).unwrap();
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
    path
}

fn config(executable: PathBuf, name: &str) -> G2CoreConfig {
    G2CoreConfig {
        executable,
        events: scratch(&format!("{name}-events")).join("events.txt"),
        program: "G1 X1\n".to_owned(),
        raw: None,
    }
}

#[test]
fn c16_a_failing_simulator_is_an_error_with_its_last_words_and_writes_no_events() {
    let config = config(
        script("avqf-c16-fail", "echo boom >&2; exit 3"),
        "avqf-c16-fail",
    );
    let error = run_g2core(&config, &AtomicBool::new(false)).unwrap_err();
    assert!(
        error.to_string().contains("boom") && error.to_string().contains("exit"),
        "{error}"
    );
    assert!(!config.events.exists());
}

#[test]
fn c16_a_program_that_cannot_start_leaves_no_run_directory_behind() {
    use std::os::unix::fs::PermissionsExt;
    let path = script("avqf-c16-noexec", "exit 0");
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o644)).unwrap();
    let config = config(path, "avqf-c16-noexec");
    let error = run_g2core(&config, &AtomicBool::new(false)).unwrap_err();
    assert!(error.to_string().contains("start g2core"), "{error}");
    let prefix = format!("machsim-{}-", std::process::id());
    let left: Vec<_> = std::fs::read_dir(std::env::temp_dir())
        .unwrap()
        .filter_map(|entry| entry.ok()?.file_name().into_string().ok())
        .filter(|name| name.starts_with(&prefix))
        .collect();
    assert!(left.is_empty(), "{left:?}");
}

#[test]
fn c16_a_run_without_an_end_record_is_an_error() {
    let config = config(
        script(
            "avqf-c16-noend",
            "echo '{\"t\":\"header\"}' > recording.jsonl; : > steps.txt",
        ),
        "avqf-c16-noend",
    );
    let error = run_g2core(&config, &AtomicBool::new(false)).unwrap_err();
    assert!(error.to_string().contains("incomplete"), "{error}");
    assert!(!config.events.exists());
}

#[test]
fn c16_cancel_kills_the_process_group_and_leaves_no_file() {
    let marker = format!("avqf-cancel-{}", std::process::id());
    let config = config(
        script(
            "avqf-c16-cancel",
            &format!("sleep 600 & echo $! > pid.txt; exec sleep 601 # {marker}"),
        ),
        "avqf-c16-cancel",
    );
    let cancel = std::sync::Arc::new(AtomicBool::new(false));
    let handle = {
        let (config, cancel) = (config.clone(), cancel.clone());
        std::thread::spawn(move || run_g2core(&config, &cancel))
    };
    std::thread::sleep(Duration::from_millis(500));
    cancel.store(true, Ordering::Relaxed);
    assert!(matches!(
        handle.join().unwrap().unwrap_err(),
        Error::Cancelled
    ));
    assert!(!config.events.exists());
    std::thread::sleep(Duration::from_millis(300));
    let left = std::process::Command::new("pgrep")
        .args(["-f", "sleep 60[01]"])
        .output()
        .unwrap();
    assert!(
        String::from_utf8_lossy(&left.stdout).trim().is_empty(),
        "left over"
    );
}
