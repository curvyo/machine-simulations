//! Issue 136: every recorded grblHAL fixture in `tests/fixtures/` has a row in `FIXTURES`: the command that records it again, or the
//! reason it cannot be compared. The ignored test runs each command once with the built simulator and compares the rebased file line
//! by line with the committed one; the test in the normal suite (no simulator) fails for a fixture without a row, a row without a
//! fixture, a missing program or scenario and a row without a reason. The tests only compare: a fixture is replaced by hand with
//! `tests/fixtures/README.md` updated (spec w51j); the fresh file of a case that differs is kept below the target temporary
//! directory for that.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeSet;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Instant;

/// How a fixture is recorded again.
enum Kind {
    /// `machsim-ctl run <args> --speed <speed> --exit-when-idle`: the program is given with `--gcode`.
    Run(&'static str, &'static [&'static str]),
    /// `tests/support/send_program.py`: the program is sent from outside (`--tcp 0`), at `speed`.
    Tcp(&'static str, &'static str, &'static [&'static str]),
    /// `tests/support/record_manual_tool_change.py <mode>`: a test sender over TCP with the scenarios of the two manual modes.
    Script(&'static str),
    /// Cannot be compared line by line, with the reason.
    NotCompared(&'static str),
}
use Kind::{NotCompared, Run, Script, Tcp};

const LASER_DOSE: &str = "tests/fixtures/scenarios/laser-dose.toml";
const LASER: &str = "tests/fixtures/scenarios/laser.toml";
const LASER_FAST: &str = "tests/fixtures/scenarios/laser-fast.toml";
const LASER_CURVE: &str = "tests/fixtures/scenarios/laser-curve.toml";
const TOOL_CHANGE_MODE3: &str = "tests/fixtures/scenarios/tool-change-mode3.toml";
const PROBE: &[&str] = &[
    "--config",
    "config",
    "--machine",
    "probe-router",
    "--tools",
    "probe-tools",
    "--material",
    "pine-probe",
    "--setup",
    "$341=0",
];
const AXES: &[&str] = &["--setup", "$341=0"];
/// Curvyo's setup-test pattern on the stalling model machine, one program per level (spec ds2m, criterion 6a).
const PATTERN_781: &[&str] = &[
    "--config",
    "tests/fixtures/lost-steps-config",
    "--machine",
    "model",
    "--gcode",
    "tests/fixtures/lost-steps-pattern-781.nc",
];
const PATTERN_976: &[&str] = &[
    "--config",
    "tests/fixtures/lost-steps-config",
    "--machine",
    "model",
    "--gcode",
    "tests/fixtures/lost-steps-pattern-976.nc",
];
const PATTERN_1220: &[&str] = &[
    "--config",
    "tests/fixtures/lost-steps-config",
    "--machine",
    "model",
    "--gcode",
    "tests/fixtures/lost-steps-pattern-1220.nc",
];

/// One row per file `tests/fixtures/<name>.events.txt[.gz]`.
const FIXTURES: &[(&str, Kind)] = &[
    (
        "3axis-fast-a",
        Tcp("0", "tests/fixtures/grblhal-3axis.nc", AXES),
    ),
    (
        "3axis-fast-b",
        Tcp("0", "tests/fixtures/grblhal-3axis.nc", AXES),
    ),
    (
        "3axis-realtime",
        Tcp("1", "tests/fixtures/grblhal-3axis.nc", AXES),
    ),
    (
        "3axis-lines",
        Run(
            "0",
            &[
                "--gcode",
                "tests/fixtures/grblhal-3axis.nc",
                "--setup",
                "$341=0",
            ],
        ),
    ),
    (
        "grblhal-3axis-nog81",
        Run(
            "0",
            &[
                "--gcode",
                "tests/fixtures/fluidnc-3axis.nc",
                "--setup",
                "$341=0",
            ],
        ),
    ),
    (
        "tool-length",
        Tcp("0", "tests/fixtures/tool-length.nc", PROBE),
    ),
    (
        "tool-length-fixed",
        Tcp("0", "tests/fixtures/tool-length-fixed.nc", PROBE),
    ),
    (
        "hold-start",
        Run(
            "0",
            &[
                "--scenario",
                "tests/fixtures/scenarios/input-hold-start.toml",
                "--gcode",
                "tests/fixtures/hold-start.nc",
            ],
        ),
    ),
    (
        "tool-length-t2-35.5",
        NotCompared(
            "sent by an outside sender over a config whose T2 has gauge_length 35.5; that config is not in the repository",
        ),
    ),
    ("tool-change-mode1", Script("1")),
    ("tool-change-mode2", Script("2")),
    (
        "tool-change-mode3",
        Run(
            "0",
            &[
                "--scenario",
                TOOL_CHANGE_MODE3,
                "--gcode",
                "tests/fixtures/tool-change-mode3.nc",
            ],
        ),
    ),
    (
        "tool-change-macro",
        Run(
            "0",
            &[
                "--scenario",
                "tests/fixtures/scenarios/tool-change-macro.toml",
                "--gcode",
                "tests/fixtures/tool-change-macro.nc",
            ],
        ),
    ),
    (
        "tool-change-macro-closed",
        Run(
            "0",
            &[
                "--scenario",
                "tests/fixtures/scenarios/tool-change-macro-closed.toml",
                "--gcode",
                "tests/fixtures/tool-change-macro.nc",
            ],
        ),
    ),
    (
        "tool-change-macro-open",
        Run(
            "0",
            &[
                "--scenario",
                "tests/fixtures/scenarios/tool-change-macro-open.toml",
                "--gcode",
                "tests/fixtures/tool-change-macro.nc",
            ],
        ),
    ),
    (
        "tool-change-probe-closed",
        Run(
            "0",
            &[
                "--scenario",
                "tests/fixtures/scenarios/tool-change-probe-closed.toml",
                "--gcode",
                "tests/fixtures/tool-change-fail.nc",
            ],
        ),
    ),
    (
        "tool-change-probe-open",
        Run(
            "0",
            &[
                "--scenario",
                "tests/fixtures/scenarios/tool-change-probe-open.toml",
                "--gcode",
                "tests/fixtures/tool-change-fail.nc",
            ],
        ),
    ),
    (
        "tool-change-probe-box",
        Run(
            "0",
            &[
                "--scenario",
                "tests/fixtures/scenarios/tool-change-probe-box.toml",
                "--gcode",
                "tests/fixtures/tool-change-mode3.nc",
            ],
        ),
    ),
    (
        "laser-line",
        Run(
            "0",
            &[
                "--scenario",
                LASER_DOSE,
                "--gcode",
                "tests/fixtures/laser-line.nc",
            ],
        ),
    ),
    (
        "laser-line-2pass",
        Run(
            "0",
            &[
                "--scenario",
                LASER_DOSE,
                "--gcode",
                "tests/fixtures/laser-line-2pass.nc",
            ],
        ),
    ),
    (
        "laser-line-m4",
        Run(
            "0",
            &[
                "--scenario",
                LASER_DOSE,
                "--gcode",
                "tests/fixtures/laser-line-m4.nc",
            ],
        ),
    ),
    (
        "laser-still",
        Run(
            "0",
            &[
                "--scenario",
                LASER_DOSE,
                "--gcode",
                "tests/fixtures/laser-still.nc",
            ],
        ),
    ),
    (
        "laser-dwell",
        Run(
            "0",
            &[
                "--scenario",
                LASER_DOSE,
                "--gcode",
                "tests/fixtures/laser-dwell.nc",
            ],
        ),
    ),
    (
        "laser-outside",
        Run(
            "0",
            &[
                "--scenario",
                LASER_DOSE,
                "--gcode",
                "tests/fixtures/laser-outside.nc",
            ],
        ),
    ),
    (
        "laser-square",
        Run(
            "0",
            &[
                "--scenario",
                LASER,
                "--gcode",
                "config/programs/laser-square.nc",
            ],
        ),
    ),
    (
        "laser-cnc-program",
        Run(
            "0",
            &[
                "--scenario",
                LASER,
                "--gcode",
                "tests/fixtures/laser-cnc-program.nc",
            ],
        ),
    ),
    (
        "laser-power-grid",
        Run(
            "0",
            &[
                "--scenario",
                LASER_CURVE,
                "--gcode",
                "tests/fixtures/laser-power-grid.nc",
            ],
        ),
    ),
    (
        "laser-raster",
        Run(
            "0",
            &[
                "--scenario",
                LASER_FAST,
                "--gcode",
                "tests/fixtures/laser-raster.nc",
            ],
        ),
    ),
    (
        "laser-frame",
        Run(
            "0",
            &[
                "--scenario",
                LASER_FAST,
                "--gcode",
                "tests/fixtures/laser-frame.nc",
            ],
        ),
    ),
    (
        "laser-engrave-cut",
        Run(
            "0",
            &[
                "--scenario",
                LASER_FAST,
                "--gcode",
                "config/programs/laser-engrave-cut.nc",
            ],
        ),
    ),
    (
        "lost-steps-levels",
        Run(
            "0",
            &[
                "--scenario",
                "tests/fixtures/scenarios/lost-steps-levels.toml",
                "--gcode",
                "tests/fixtures/lost-steps-levels.nc",
            ],
        ),
    ),
    ("lost-steps-pattern-781", Run("0", PATTERN_781)),
    ("lost-steps-pattern-976", Run("0", PATTERN_976)),
    ("lost-steps-pattern-1220", Run("0", PATTERN_1220)),
    (
        "stdin-min",
        NotCompared(
            "raw absolute ticks from the simulator binary on stdin (`-n -t 0 -E`), not rebased, and today's simulator also writes `I` lines: comparable only as a step sequence",
        ),
    ),
    (
        "probe-and-hold",
        NotCompared(
            "driven by hand and by wall time (probe pin on stdin, then `!` and `~`), so the number of steps varies from run to run",
        ),
    ),
    (
        "door-open",
        NotCompared(
            "cut by hand at `Door:1` from a run of `door.toml`; the committed file is a prefix of a fresh run",
        ),
    ),
    (
        "estop-alarm",
        NotCompared(
            "cut by hand at the alarm from a run of `estop.toml`; the committed file is a prefix of a fresh run",
        ),
    ),
    (
        "fluidnc-3axis",
        NotCompared("recorded from FluidNC, not grblHAL"),
    ),
    (
        "g2core-3axis",
        NotCompared("recorded from g2core, not grblHAL"),
    ),
    (
        "linuxcnc-3axis",
        NotCompared("recorded from LinuxCNC, not grblHAL"),
    ),
    (
        "linuxcnc-min",
        NotCompared("recorded from LinuxCNC, not grblHAL"),
    ),
    (
        "table-dip",
        NotCompared("made by hand, not recorded (tests/fixtures/README.md)"),
    ),
];

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("..")
}

/// The names of the `*.events.txt[.gz]` files in `tests/fixtures/`.
fn fixture_files() -> BTreeSet<String> {
    std::fs::read_dir(root().join("tests/fixtures"))
        .unwrap()
        .filter_map(|entry| {
            let name = entry.unwrap().file_name().into_string().unwrap();
            name.strip_suffix(".events.txt.gz")
                .or_else(|| name.strip_suffix(".events.txt"))
                .map(str::to_owned)
        })
        .collect()
}

fn fixture_path(name: &str) -> PathBuf {
    let gz = root().join(format!("tests/fixtures/{name}.events.txt.gz"));
    if gz.exists() {
        gz
    } else {
        root().join(format!("tests/fixtures/{name}.events.txt"))
    }
}

fn committed(name: &str) -> String {
    let path = fixture_path(name);
    if path.extension().is_some_and(|e| e == "gz") {
        let out = Command::new("gzip").arg("-dc").arg(&path).output().unwrap();
        assert!(out.status.success(), "gzip -dc {}", path.display());
        String::from_utf8(out.stdout).unwrap()
    } else {
        std::fs::read_to_string(path).unwrap()
    }
}

/// The paths a row names, relative to the repository root.
fn named_paths(kind: &Kind) -> Vec<&'static str> {
    let args: &[&str] = match kind {
        Run(_, args) | Tcp(_, _, args) => args,
        _ => &[],
    };
    let mut paths: Vec<&str> = args
        .iter()
        .copied()
        .filter(|a| a.starts_with("tests/") || a.starts_with("config/programs/"))
        .collect();
    if let Tcp(_, program, _) = kind {
        paths.push(program);
    }
    paths
}

/// Spec w51j: a new grblHAL fixture without a row fails here, with the command to add.
#[test]
fn every_fixture_has_a_recording_command_or_a_reason() {
    let files = fixture_files();
    let rows: BTreeSet<String> = FIXTURES.iter().map(|(n, _)| (*n).to_owned()).collect();
    assert_eq!(rows.len(), FIXTURES.len(), "a name is in the table twice");
    let mut problems = String::new();
    for name in files.difference(&rows) {
        let _ = writeln!(
            problems,
            "new fixture {name} has no recording command: add a row in FIXTURES of machsim-ctl/tests/fixtures_136.rs (the command that records it again, or why it cannot be compared)"
        );
    }
    for name in rows.difference(&files) {
        let _ = writeln!(
            problems,
            "row {name} has no file tests/fixtures/{name}.events.txt[.gz]"
        );
    }
    for (name, kind) in FIXTURES {
        for path in named_paths(kind) {
            if !root().join(path).exists() {
                let _ = writeln!(problems, "row {name} names {path}, which does not exist");
            }
        }
        match kind {
            NotCompared(reason) if reason.trim().is_empty() => {
                let _ = writeln!(problems, "row {name} is not compared and has no reason");
            }
            Tcp(_, _, _) | Script(_) if !root().join("tests/support").is_dir() => {
                let _ = writeln!(problems, "row {name}: tests/support is missing");
            }
            _ => {}
        }
    }
    assert!(problems.is_empty(), "\n{problems}");
}

/// The two copies of a recording the app reads from `config/programs/` are byte for byte the fixtures.
#[test]
fn the_copies_in_config_programs_are_the_fixtures() {
    for name in ["3axis-fast-a", "3axis-lines"] {
        let copy =
            std::fs::read(root().join(format!("config/programs/{name}.events.txt.gz"))).unwrap();
        let fixture = std::fs::read(fixture_path(name)).unwrap();
        assert!(
            copy == fixture,
            "config/programs/{name}.events.txt.gz differs from tests/fixtures/{name}.events.txt.gz"
        );
    }
}

/// The script a row runs exists and is not empty: the ignored test would only find a missing `send_program.py` or
/// `record_manual_tool_change.py` after a build, and the guard of `tests/support` alone does not name the script.
#[test]
fn the_scripts_of_the_rows_exist() {
    let mut problems = String::new();
    for (name, kind) in FIXTURES {
        let script = match kind {
            Tcp(_, _, _) => "tests/support/send_program.py",
            Script(_) => "tests/support/record_manual_tool_change.py",
            _ => continue,
        };
        match std::fs::metadata(root().join(script)) {
            Ok(meta) if meta.is_file() && meta.len() > 0 => {}
            _ => {
                let _ = writeln!(
                    problems,
                    "row {name} runs {script}, which is missing or empty"
                );
            }
        }
    }
    assert!(problems.is_empty(), "\n{problems}");
}

/// Runs one recording; returns the rebased file.
fn record(name: &str, kind: &Kind, dir: &Path) -> Result<String, String> {
    let out = dir.join("rebased.txt");
    let _ = std::fs::remove_file(&out);
    let ctl = env!("CARGO_BIN_EXE_machsim-ctl");
    let mut command = match kind {
        Run(speed, args) => {
            let mut c = Command::new(ctl);
            c.args(["run", "--speed", speed, "--events"])
                .arg(dir.join("raw.txt"))
                .arg("--rebased")
                .arg(&out)
                .args(*args)
                .arg("--exit-when-idle");
            c
        }
        Tcp(speed, program, args) => {
            let mut c = Command::new("python3");
            c.env("MACHSIM_CTL", ctl)
                .arg(root().join("tests/support/send_program.py"))
                .arg(&out)
                .arg(speed)
                .arg(root().join(program))
                .args(*args);
            c
        }
        Script(mode) => {
            let mut c = Command::new("python3");
            c.env("MACHSIM_CTL", ctl)
                .arg(root().join("tests/support/record_manual_tool_change.py"))
                .arg(mode)
                .arg(dir.join("run"));
            c
        }
        NotCompared(_) => unreachable!("{name} is not recorded"),
    };
    let status = command
        .current_dir(root())
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .output()
        .map_err(|e| e.to_string())?;
    if !status.status.success() {
        return Err(format!(
            "the command failed: {:?}\n{}",
            status.status,
            String::from_utf8_lossy(&status.stderr)
        ));
    }
    if matches!(kind, Script(_)) {
        let gz = dir.join("run.events.txt.gz");
        let text = Command::new("gzip")
            .arg("-dc")
            .arg(&gz)
            .output()
            .map_err(|e| e.to_string())?;
        return String::from_utf8(text.stdout).map_err(|e| e.to_string());
    }
    std::fs::read_to_string(&out).map_err(|e| e.to_string())
}

/// The first line that differs, the number of lines that differ and the line counts.
fn describe(old: &str, new: &str) -> String {
    let (a, b): (Vec<&str>, Vec<&str>) = (old.lines().collect(), new.lines().collect());
    let differing = a.iter().zip(&b).filter(|(x, y)| x != y).count();
    let first = (0..a.len().min(b.len()))
        .find(|&i| a[i] != b[i])
        .unwrap_or(a.len().min(b.len()));
    let end = if a.len() == b.len() {
        ""
    } else {
        " (the fresh run ends early or late)"
    };
    format!(
        "{differing} of {} lines differ, {} lines committed, {} fresh{end}; first difference at line {}: committed `{}`, fresh `{}`",
        a.len().max(b.len()),
        a.len(),
        b.len(),
        first + 1,
        a.get(first).unwrap_or(&"<end>"),
        b.get(first).unwrap_or(&"<end>"),
    )
}

/// Issue 136: a fresh run of every reproducible grblHAL fixture equals the committed file.
#[test]
#[ignore = "issue 136: needs firmware/grblhal-sim/build/grblHAL_sim from scripts/build_grblhal.sh"]
fn a_fresh_run_of_every_reproducible_fixture_equals_the_committed_file() {
    let base = Path::new(env!("CARGO_TARGET_TMPDIR")).join("fixtures-136");
    let mut failures = String::new();
    let mut report = String::new();
    for (name, kind) in FIXTURES {
        if let NotCompared(reason) = kind {
            let _ = writeln!(report, "{name}: not compared: {reason}");
            continue;
        }
        let dir = base.join(name);
        drop(std::fs::remove_dir_all(&dir));
        std::fs::create_dir_all(&dir).unwrap();
        let old = committed(name);
        let equal = |new: &str| old == new;
        let started = Instant::now();
        // One run per fixture, never a second try: a host that is busy must not make a case pass that a run at rest does not
        // (issue 136: the steps of a few programs shifted by a few ticks under load, a hole in the tap, which a retry would hide).
        let last = record(name, kind, &dir);
        let passed = last.as_ref().is_ok_and(|new| equal(new));
        let _ = writeln!(
            report,
            "{name}: {} after 1 run, {:.0} s",
            if passed { "equal" } else { "DIFFERS" },
            started.elapsed().as_secs_f64()
        );
        if !passed {
            let what = match &last {
                Ok(new) => {
                    let kept = dir.join("fresh.events.txt");
                    std::fs::write(&kept, new).unwrap();
                    format!(
                        "{}; the fresh file is {}",
                        describe(&old, new),
                        kept.display()
                    )
                }
                Err(e) => format!("no file: {e}"),
            };
            let _ = write!(
                failures,
                "\nfixture {name}: {what}\n  command: {}\n",
                command_text(kind)
            );
        }
    }
    println!("{report}");
    assert!(failures.is_empty(), "{failures}\n{report}");
}

fn command_text(kind: &Kind) -> String {
    match kind {
        Run(speed, args) => format!(
            "machsim-ctl run --speed {speed} {} --events <raw> --rebased <file> --exit-when-idle",
            args.join(" ")
        ),
        Tcp(speed, program, args) => format!(
            "python3 tests/support/send_program.py <file> {speed} {program} {}",
            args.join(" ")
        ),
        Script(mode) => {
            format!("python3 tests/support/record_manual_tool_change.py {mode} <prefix>")
        }
        NotCompared(_) => String::new(),
    }
}
