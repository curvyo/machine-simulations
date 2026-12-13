//! Spec avqf against the real g2core built by `scripts/build_g2core.sh` (criteria 1 to 3, 5, 6, 8, 10, 11, 13, 14). Ignored
//! in the gate; run them alone, one after the other (`--run-ignored only`). Criterion numbers refer to
//! `specs/avqf-g2core-controller/specification.md`.

use std::collections::BTreeSet;
use std::path::Path;
use std::process::Command;
use std::sync::atomic::AtomicBool;
use std::time::Instant;

use machsim_firmware_io::{G2CoreConfig, g2core_to_events, locate_g2core, rebase_idle, run_g2core};

use crate::support::{gunzip, root, scratch};

const REASON: &str = "needs firmware/g2core from scripts/build_g2core.sh";

fn program() -> String {
    std::fs::read_to_string(root().join("tests/fixtures/fluidnc-3axis.nc")).unwrap()
}

/// One real run of `text` with the raw files kept in `dir/raw`: the events text and the raw steps and recording.
fn run(dir: &Path, text: &str) -> (String, String, String) {
    let events = dir.join("events.txt");
    let rejections = run_g2core(
        &G2CoreConfig {
            executable: locate_g2core(None).expect(REASON),
            events: events.clone(),
            program: text.to_owned(),
            raw: Some(dir.join("raw")),
        },
        &AtomicBool::new(false),
    )
    .unwrap();
    assert!(rejections.is_empty(), "{rejections:?}");
    (
        std::fs::read_to_string(events).unwrap(),
        std::fs::read_to_string(dir.join("raw/steps.txt")).unwrap(),
        std::fs::read_to_string(dir.join("raw/recording.jsonl")).unwrap(),
    )
}

/// `g2core-sim` on a program file with the shipped setup; the recording text.
fn sim(dir: &Path, name: &str, text: &str, extra: &[&str]) -> String {
    let file = dir.join(format!("{name}.nc"));
    std::fs::write(&file, text).unwrap();
    let out = dir.join(format!("{name}.jsonl"));
    let status = Command::new(locate_g2core(None).expect(REASON))
        .arg(&file)
        .args(["--setup"])
        .arg(root().join("firmware-configs/g2core/setup.gcode"))
        .arg("--out")
        .arg(&out)
        .args(extra)
        .status()
        .unwrap();
    assert!(status.success());
    std::fs::read_to_string(out).unwrap()
}

fn end_pos(recording: &str) -> Vec<i64> {
    let end = recording.lines().last().unwrap();
    let pos = end
        .split("\"pos\":[")
        .nth(1)
        .unwrap()
        .split(']')
        .next()
        .unwrap();
    pos.split(',').map(|n| n.parse().unwrap()).collect()
}

fn script(root_dir: &Path, env: &[(&str, &str)]) -> std::process::Output {
    Command::new("/usr/bin/bash")
        .arg(root_dir.join("scripts/build_g2core.sh"))
        .env_clear()
        .envs(env.iter().copied())
        .output()
        .unwrap()
}

#[test]
#[ignore = "needs firmware/g2core from scripts/build_g2core.sh (criterion 1)"]
fn c01_the_script_prints_commit_and_path_a_second_run_is_quick_and_the_checkout_stays_clean() {
    let started = Instant::now();
    let path = std::env::var("PATH").unwrap();
    let output = script(&root(), &[("PATH", &path), ("HOME", "/nonexistent")]);
    assert!(started.elapsed().as_secs() < 10, "{:?}", started.elapsed());
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let text = String::from_utf8_lossy(&output.stdout).into_owned();
    assert!(
        text.contains("g2core commit 2007f9bd9b0d0a2509cceeb148203d284fac6809"),
        "{text}"
    );
    assert!(
        text.contains("firmware/g2core/sim/build/g2core-sim"),
        "{text}"
    );
    assert!(
        root()
            .join("firmware/g2core/sim/build/g2core-sim")
            .is_file()
    );
    let status = Command::new("git")
        .args(["-C"])
        .arg(root().join("firmware/g2core"))
        .args(["status", "--porcelain"])
        .output()
        .unwrap();
    assert_eq!(String::from_utf8_lossy(&status.stdout), "");
    let patches: Vec<String> = std::fs::read_dir(root().join("firmware-patches"))
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    assert!(
        patches.iter().all(|name| !name.contains("g2core")),
        "{patches:?}"
    );
    assert!(
        !std::fs::read_to_string(root().join("scripts/build_g2core.sh"))
            .unwrap()
            .contains("sudo")
    );
}

#[test]
#[ignore = "needs firmware/g2core from scripts/build_g2core.sh (criterion 1)"]
fn c01_a_missing_tool_is_one_line_naming_it() {
    // A PATH with an empty directory only: nothing but the shell's builtins is found, and git is the first tool checked.
    let empty = scratch("avqf-c01-path");
    let output = script(&root(), &[("PATH", empty.to_str().unwrap())]);
    assert!(!output.status.success());
    let text = String::from_utf8_lossy(&output.stderr).into_owned();
    assert_eq!(text.trim().lines().count(), 1, "{text}");
    assert!(text.contains("git is not installed"), "{text}");
}

#[test]
#[ignore = "needs firmware/g2core from scripts/build_g2core.sh (criterion 2)"]
fn c02_the_program_is_static_when_the_32_bit_libraries_were_unpacked_and_a_changed_checksum_stops_with_the_package()
 {
    let stamp = std::fs::read_to_string(root().join("firmware/g2core.build-stamp")).unwrap();
    let ldd = Command::new("ldd")
        .arg(root().join("firmware/g2core/sim/build/g2core-sim"))
        .output()
        .unwrap();
    let text =
        String::from_utf8_lossy(&ldd.stdout).into_owned() + &String::from_utf8_lossy(&ldd.stderr);
    if stamp.contains("lib32") {
        assert!(text.contains("not a dynamic executable"), "{text}");
        // A copy of the script in a scratch tree, with the first package's checksum changed.
        let dir = scratch("avqf-c02");
        std::fs::create_dir_all(dir.join("scripts")).unwrap();
        std::fs::create_dir_all(dir.join("firmware")).unwrap();
        let changed = std::fs::read_to_string(root().join("scripts/build_g2core.sh"))
            .unwrap()
            .replacen("ab5dd83028d0", "000000000000", 1);
        std::fs::write(dir.join("scripts/build_g2core.sh"), changed).unwrap();
        std::os::unix::fs::symlink(
            root().join("firmware/lib32-pkgs"),
            dir.join("firmware/lib32-pkgs"),
        )
        .unwrap();
        let path = std::env::var("PATH").unwrap();
        let output = script(&dir, &[("PATH", &path)]);
        assert!(!output.status.success());
        let message = String::from_utf8_lossy(&output.stderr).into_owned();
        assert!(
            message.contains("lib32-glibc-2.44+r95+ga19add984c22-1"),
            "{message}"
        );
        assert!(
            !dir.join("firmware/lib32-root").exists(),
            "nothing was unpacked"
        );
    }
}

#[test]
#[ignore = "needs firmware/g2core from scripts/build_g2core.sh (criterion 3)"]
fn c03_the_program_runs_to_its_end_without_a_rejected_line_and_ends_within_one_step() {
    let (events, steps, recording) = run(&scratch("avqf-live-c03"), &program());
    assert!(recording.lines().last().unwrap().contains("\"t\":\"end\""));
    let end = end_pos(&recording);
    for (found, expected) in end.iter().zip([0_i64, 0, 1250]) {
        assert!((found - expected).abs() <= 1, "{end:?}");
    }
    // The converter reads the same files to the same events as the launcher wrote.
    let setup =
        std::fs::read_to_string(root().join("firmware-configs/g2core/setup.gcode")).unwrap();
    assert_eq!(
        g2core_to_events(&program(), &setup, &steps, &recording)
            .unwrap()
            .events,
        events
    );
}

#[test]
#[ignore = "needs firmware/g2core from scripts/build_g2core.sh (criteria 5, 8, 9, 13)"]
fn c13_two_runs_give_the_same_recording_steps_and_events_and_they_are_the_recorded_fixtures() {
    let first = run(&scratch("avqf-live-c13a"), &program());
    let second = run(&scratch("avqf-live-c13b"), &program());
    assert!(first == second, "two runs differ");
    assert_eq!(first.0, gunzip("g2core-3axis.events.txt.gz"));
    assert_eq!(first.1, gunzip("g2core-3axis.steps.txt.gz"));
    assert_eq!(first.2, gunzip("g2core-3axis.recording.jsonl.gz"));
}

#[test]
#[ignore = "needs firmware/g2core from scripts/build_g2core.sh (criterion 5)"]
fn c05_the_extra_step_is_g2cores_own_a_positive_single_axis_move_lands_one_over_and_its_status_report_says_zero()
 {
    let dir = scratch("avqf-live-c05");
    let cases = [
        ("G1 X1 F600", [251, 0, 0]),
        ("G1 X-1 F600", [-250, 0, 0]),
        ("G1 X2.5 F600", [626, 0, 0]),
        ("G1 X1 Y1 F600", [250, 250, 0]),
        ("G1 X1 F600\nG1 X0 F600", [0, 0, 0]),
        ("G1 X-1 F600\nG1 X0 F600", [1, 0, 0]),
    ];
    for (index, (text, expected)) in cases.into_iter().enumerate() {
        let recording = sim(&dir, &format!("one-{index}"), text, &[]);
        assert_eq!(end_pos(&recording)[..3], expected, "{text}");
    }
    // The 3-axis run: pulses end at 1, 1, 1251 while g2core's own last status report says 0, 0 and Z 5 mm.
    let recording = gunzip("g2core-3axis.recording.jsonl.gz");
    assert_eq!(end_pos(&recording)[..3], [1, 1, 1251]);
    let last = |axis: &str| -> f64 {
        let key = format!("\\\"pos{axis}\\\":");
        let line = recording
            .lines()
            .rev()
            .find(|line| line.contains(&key))
            .unwrap();
        let rest = line.split(&key).nth(1).unwrap();
        rest.split([',', '}', '\\'])
            .next()
            .unwrap()
            .parse()
            .unwrap()
    };
    assert!(last("x").abs() < 1e-9 && last("y").abs() < 1e-9 && (last("z") - 5.0).abs() < 1e-9);
}

#[test]
#[ignore = "needs firmware/g2core from scripts/build_g2core.sh (criterion 6)"]
fn c06_the_close_pulses_sit_on_block_boundaries() {
    let dir = scratch("avqf-live-c06");
    let meta = dir.join("meta.jsonl");
    let steps = dir.join("steps.txt");
    sim(
        &dir,
        "run",
        &program(),
        &[
            "--meta",
            meta.to_str().unwrap(),
            "--steps",
            steps.to_str().unwrap(),
        ],
    );
    // The first tick of every segment whose block differs from the one before.
    let mut boundaries = Vec::new();
    let mut previous_block = None;
    for line in std::fs::read_to_string(&meta).unwrap().lines() {
        if !line.contains("\"t\":\"lifecycle\"") || line.contains("\"load_k\":null") {
            continue;
        }
        let number = |key: &str| -> u64 {
            let rest = line.split(&format!("\"{key}\":")).nth(1).unwrap();
            rest.split([',', '}']).next().unwrap().parse().unwrap()
        };
        let block = number("block");
        if previous_block.is_some_and(|before| before != block) {
            boundaries.push(number("load_k"));
        }
        previous_block = Some(block);
    }
    let text = std::fs::read_to_string(&steps).unwrap();
    let mut by_motor: [Vec<u64>; 3] = [vec![], vec![], vec![]];
    for line in text.lines() {
        let fields: Vec<u64> = line.split(' ').map(|n| n.parse().unwrap()).collect();
        if fields[1] < 3 {
            by_motor[usize::try_from(fields[1]).unwrap()].push(fields[0]);
        }
    }
    let mut close = 0;
    for ticks in &by_motor {
        for pair in ticks.windows(2).filter(|pair| pair[1] - pair[0] < 16) {
            close += 1;
            assert!(
                boundaries.iter().any(|&b| (pair[0]..=pair[1]).contains(&b)),
                "pulses {pair:?} are not on a block boundary"
            );
        }
    }
    assert_eq!(close, 3);
}

#[test]
#[ignore = "needs firmware/g2core from scripts/build_g2core.sh (criteria 10, 11)"]
fn c10_c11_the_recording_has_no_tool_record_no_coolant_pin_and_no_program_line_in_its_segments() {
    let recording = gunzip("g2core-3axis.recording.jsonl.gz");
    let kinds: BTreeSet<&str> = recording
        .lines()
        .map(|line| {
            line.split("\"t\":\"")
                .nth(1)
                .unwrap()
                .split('"')
                .next()
                .unwrap()
        })
        .collect();
    let known: BTreeSet<&str> = ["header", "pm", "out", "tx", "seg", "cmd", "en", "end"].into();
    assert_eq!(kinds, known);
    let pins: BTreeSet<&str> = recording
        .lines()
        .filter(|line| line.contains("\"t\":\"out\""))
        .map(|line| {
            line.split("\"pin\":")
                .nth(1)
                .unwrap()
                .split(',')
                .next()
                .unwrap()
        })
        .collect();
    assert_eq!(
        pins,
        BTreeSet::from(["4", "5", "6"]),
        "spindle enable, direction and PWM only"
    );
    let seg = recording
        .lines()
        .find(|line| line.contains("\"t\":\"seg\""))
        .unwrap();
    assert!(!seg.contains("line") && !seg.contains("\"n\""), "{seg}");
}

#[test]
#[ignore = "needs firmware/g2core from scripts/build_g2core.sh (criterion 14)"]
fn c14_a_dwell_of_two_seconds_keeps_its_length_with_and_without_a_gap() {
    let (events, ..) = run(&scratch("avqf-live-c14"), "G1 X1 F600\nG4 P2\nG1 X0 F600\n");
    let widest = |text: &str| {
        let ticks: Vec<u64> = text
            .lines()
            .filter(|line| line.split(' ').nth(1) == Some("S"))
            .map(|line| line.split(' ').next().unwrap().parse().unwrap())
            .collect();
        ticks
            .windows(2)
            .map(|pair| pair[1] - pair[0])
            .max()
            .unwrap()
    };
    for gap in [0_u64, 16_000_000] {
        assert!(
            widest(&rebase_idle(&events, gap).unwrap()) >= 32_000_000,
            "gap {gap}"
        );
    }
    assert!(widest(&events) >= 32_000_000);
}

#[test]
#[ignore = "needs firmware/g2core from scripts/build_g2core.sh (criteria 3, 14)"]
fn c14_fractional_dwells_a_tape_percent_and_a_settings_line_run_like_any_other_line() {
    // `G4 P0.05` is recorded as `"ms":49.9999962`; a leading `%` would make g2core-sim run nothing; `$$` is answered
    // with dozens of replies, and a rejection after it still names its own line.
    let dir = scratch("avqf-live-oddities");
    let text = "%\nG21 G90\nG4 P0.05\n$$\nG4 P1.2345\nG98 G81 X5\nG1 X1 F600\nM30\n%\n";
    let events = dir.join("events.txt");
    let rejections = run_g2core(
        &G2CoreConfig {
            executable: locate_g2core(None).expect(REASON),
            events,
            program: text.to_owned(),
            raw: Some(dir.join("raw")),
        },
        &AtomicBool::new(false),
    )
    .unwrap();
    assert_eq!(rejections.len(), 1, "{rejections:?}");
    assert_eq!(rejections[0].line, 6);
    let steps = std::fs::read_to_string(dir.join("raw/steps.txt")).unwrap();
    assert!(steps.lines().count() > 200, "the move did not run");
}
