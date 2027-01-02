//! Spec qrdr part A against the built simulator (`scripts/build_grblhal.sh`), criteria 1 to 3. Ignored in the gate: the
//! patched firmware is not built on the CI runner. The parsing of `Q` and decimal S (criterion 4) is tested in
//! `machsim-core`, the rebasing of `Q` below on text.

use std::time::Duration;

use machsim_core::{ClockRate, FirmwareEvent, SpindleS, parse_events};
use machsim_firmware_io::{Config, Simulator, locate, rebase_idle};

use crate::support::{Sender, root, scratch, unpatched_simulator};

const REASON: &str = "needs firmware/grblhal-sim/build/grblHAL_sim from scripts/build_grblhal.sh";

/// Runs `lines` on a fresh simulator after `setup`, and returns the raw event text.
fn run(name: &str, setup: &[&str], lines: &[&str]) -> String {
    let events = scratch(name).join("events.txt");
    let mut simulator = Simulator::start(&Config {
        executable: locate(None).unwrap(),
        events: events.clone(),
        speed: 0.0,
        setup: setup.iter().map(|line| (*line).to_owned()).collect(),
        probe_rules: None,
        macros: None,
        program: None,
    })
    .unwrap();
    let mut sender = Sender::connect(simulator.listen_tcp(0).unwrap());
    for line in lines {
        let reply = sender.line(line);
        assert!(reply.last().unwrap().starts_with("ok"), "{line}: {reply:?}");
    }
    while !sender.status().starts_with("<Idle") {}
    drop(sender);
    assert!(simulator.wait_idle(Duration::from_secs(10)));
    simulator.stop(Duration::from_secs(5)).unwrap();
    std::fs::read_to_string(events).unwrap()
}

fn laser_mode_program() -> Vec<String> {
    let text = std::fs::read_to_string(root().join("tests/fixtures/laser-mode.nc")).unwrap();
    text.lines().map(str::to_owned).collect()
}

/// The program of criterion 2 in laser mode, the raw event text.
fn laser_run(name: &str) -> String {
    let program = laser_mode_program();
    let lines: Vec<&str> = program.iter().map(String::as_str).collect();
    run(name, &["$341=0", "$32=1"], &lines)
}

/// The tags of the event lines with the step count so far, for `S` the count itself: `(steps before, tag, rest)`.
fn tagged(text: &str) -> Vec<(usize, String, String)> {
    let mut steps = 0;
    let mut out = Vec::new();
    for line in text.lines() {
        let mut fields = line.splitn(3, ' ');
        let (_, tag, rest) = (
            fields.next(),
            fields.next().unwrap(),
            fields.next().unwrap_or(""),
        );
        if tag == "S" {
            steps += 1;
        } else {
            out.push((steps, tag.to_owned(), rest.to_owned()));
        }
    }
    out
}

#[test]
#[ignore = "needs firmware/grblhal-sim/build/grblHAL_sim from scripts/build_grblhal.sh"]
fn c01_s_in_the_event_file_follows_dollar_30_without_a_restart() {
    let _ = REASON;
    let set = run("qrdr-c1a", &["$341=0", "$30=24000"], &["M3 S12000", "M5"]);
    assert!(
        set.lines().any(|l| l.ends_with(" M 1 0 12000.000")),
        "{set}"
    );
    let default = run("qrdr-c1b", &["$341=0"], &["M3 S12000", "M5"]);
    assert!(
        default.lines().any(|l| l.ends_with(" M 1 0 1000.000")),
        "{default}"
    );
}

#[test]
#[ignore = "needs firmware/grblhal-sim/build/grblHAL_sim from scripts/build_grblhal.sh"]
fn c02_laser_mode_writes_the_power_the_stepper_applies() {
    let text = laser_run("qrdr-c2");
    let events = tagged(&text);
    let find = |tag: &str, rest: &str| {
        events
            .iter()
            .position(|(_, t, r)| t == tag && r == rest)
            .unwrap_or_else(|| panic!("no `{tag} {rest}` in the run"))
    };
    // 250 steps per mm: G1 X1 is steps 1 to 250, G1 X2 251 to 500, G0 X3 501 to 750, G1 X4 751 to 1000, G1 X5 to 1250.
    let q500 = &events[find("Q", "500.000 100 200")];
    assert_eq!(
        q500.0, 0,
        "Q 500.000 100 200 comes before the first step of G1 X1"
    );
    let m250 = &events[find("M", "1 0 250.000")];
    assert_eq!(m250.0, 250, "M 1 0 250.000 follows the last step of G1 X1");
    let q0 = events
        .iter()
        .find(|(steps, tag, rest)| tag == "Q" && rest.starts_with("0.000") && *steps == 500)
        .expect("a Q 0.000 before the first step of G0 X3");
    assert_eq!(q0.0, 500);
    let m4 = &events[find("M", "1 1 0.000")];
    assert_eq!(m4.0, 750, "M4 S800 gives M 1 1 0.000");
    // During G1 X4 the Q values rise and stay above 0 and below 800; during G1 X5 below 400.
    let qs = |from: usize, to: usize| -> Vec<SpindleS> {
        events
            .iter()
            .filter(|(steps, tag, _)| tag == "Q" && (from..to).contains(steps))
            .map(|(_, _, rest)| SpindleS::parse(rest.split(' ').next().unwrap()).unwrap())
            .collect()
    };
    let during_x4 = qs(751, 1000);
    assert!(during_x4.len() >= 3, "{during_x4:?}");
    assert!(
        during_x4.iter().all(|s| s.0 > 0 && s.0 < 800_000),
        "{during_x4:?}"
    );
    assert!(
        during_x4.windows(2).all(|w| w[0] <= w[1]),
        "rising: {during_x4:?}"
    );
    let during_x5 = qs(1001, 1250);
    assert!(during_x5.iter().all(|s| s.0 < 400_000), "{during_x5:?}");
    // A Q 0.000 follows the last step of G1 X5, and M5 gives M 0 0 0.000.
    let last = events.iter().rfind(|(_, tag, _)| tag != "I").unwrap();
    assert_eq!(
        (last.1.as_str(), last.2.as_str()),
        ("M", "0 0 0.000"),
        "the last event of the run"
    );
    assert!(
        events
            .iter()
            .rev()
            .take(4)
            .any(|(steps, tag, rest)| tag == "Q" && rest.starts_with("0.000") && *steps == 1250),
        "{events:?}"
    );
    // The parser reads the whole file.
    let parsed = parse_events(&text, ClockRate::GRBLHAL_SIM).unwrap();
    assert!(
        parsed
            .iter()
            .any(|e| matches!(e, FirmwareEvent::Power { .. }))
    );
}

#[test]
#[ignore = "needs firmware/grblhal-sim/build/grblHAL_sim from scripts/build_grblhal.sh"]
fn c03_two_runs_have_the_same_power_lines_in_the_rebased_files() {
    let power_lines = |text: &str| -> Vec<String> {
        rebase_idle(text, 16_000_000)
            .unwrap()
            .lines()
            .filter(|l| l.split(' ').nth(1) == Some("Q"))
            .map(str::to_owned)
            .collect()
    };
    let a = power_lines(&laser_run("qrdr-c3a"));
    let b = power_lines(&laser_run("qrdr-c3b"));
    assert_ne!(a.len(), 0);
    let first_difference = a.iter().zip(&b).position(|(x, y)| x != y);
    assert_eq!(
        first_difference, None,
        "the same S and Q lines, ticks included"
    );
    assert_eq!(a.len(), b.len());
}

#[test]
fn rebasing_puts_a_q_line_of_an_idle_group_on_the_tick_of_the_step_it_precedes() {
    // An M line of the group goes to the tick of the event before it; the Q line, written by the stepper, to its step.
    let text = "16 S 1 0\n32 I 1\n40 M 1 0 7.500\n44 Q 5.000 1 2\n1000 S 1 0\n";
    assert_eq!(
        rebase_idle(text, 16).unwrap(),
        "16 S 1 0\n16 M 1 0 7.500\n32 Q 5.000 1 2\n32 S 1 0\n"
    );
}

/// CPU time (user plus system) of the children of this test process that have been waited for, from `/proc/self/stat`.
fn child_cpu() -> Duration {
    let stat = std::fs::read_to_string("/proc/self/stat").unwrap();
    let fields: Vec<u64> = stat[stat.rfind(')').unwrap() + 2..]
        .split(' ')
        .skip(1)
        .take(16)
        .filter_map(|f| f.parse().ok())
        .collect();
    Duration::from_millis((fields[12] + fields[13]) * 10)
}

/// Runs the simulator on a program from stdin as fast as possible and returns its CPU time and its block file (the planner's
/// blocks: a changed motion changes it).
fn run_from_stdin(binary: &std::path::Path, tap: bool, name: &str) -> (Duration, Vec<u8>) {
    let dir = scratch(name);
    let program: String = std::fs::read_to_string(root().join("tests/fixtures/grblhal-3axis.nc"))
        .unwrap()
        .lines()
        .filter(|line| !line.contains("M6"))
        .collect::<Vec<_>>()
        .join("\n");
    std::fs::write(dir.join("program.nc"), program).unwrap();
    let mut command = std::process::Command::new(binary);
    command
        .args(["-t", "0", "-b"])
        .arg(dir.join("blocks.txt"))
        .current_dir(&dir)
        .stdin(std::fs::File::open(dir.join("program.nc")).unwrap())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null());
    if tap {
        command.arg("-E").arg(dir.join("events.txt"));
    }
    let before = child_cpu();
    command.status().unwrap();
    (
        child_cpu().saturating_sub(before),
        std::fs::read(dir.join("blocks.txt")).unwrap(),
    )
}

/// The smallest CPU time of `RUNS` runs of the program (a loaded host only adds to it), and the block file of the last run.
fn least_cpu(binary: &std::path::Path, tap: bool, name: &str) -> (Duration, Vec<u8>) {
    const RUNS: usize = 5;
    let mut times = Vec::new();
    let mut blocks = Vec::new();
    for _ in 0..RUNS {
        let (cpu, run_blocks) = run_from_stdin(binary, tap, name);
        times.push(cpu);
        blocks = run_blocks;
    }
    times.sort();
    (times[0], blocks)
}

#[test]
#[ignore = "needs firmware/grblhal-sim/build/grblHAL_sim from scripts/build_grblhal.sh"]
fn c06_the_patch_changes_no_motion() {
    let patched = locate(None).unwrap();
    let (cpu_plain, blocks_plain) = least_cpu(&patched, false, "qrdr-c6a");
    let (cpu_tap, blocks_tap) = least_cpu(&patched, true, "qrdr-c6b");
    assert!(
        blocks_plain.len() > 1000,
        "the planner's blocks were written"
    );
    assert!(blocks_plain == blocks_tap, "the tap changes no block");
    eprintln!("patched, no tap: {cpu_plain:?}; with the tap: {cpu_tap:?}");
    // CPU time (issue 81, lead note at criterion 6): the tap, with events written, stays within 25 percent of the patched
    // simulator without them. It measures 8 percent over unpatched, and the writes are the price of one line per step; the
    // 10 ms granularity of the clock ticks and a loaded host are why the bound is not tighter.
    assert!(
        cpu_tap.as_secs_f64() <= cpu_plain.as_secs_f64() * 1.25 + 0.02,
        "the tap costs too much: {cpu_tap:?} against {cpu_plain:?}"
    );
    // An unpatched build (the pinned commit without the patch), when the machine has one: the same blocks, and its CPU time.
    // `MACHSIM_UNPATCHED_SIM` names it; else `firmware/grblhal-sim-unpatched/build/grblHAL_sim` (gitignored: a copy of the checkout
    // reset to the pinned commit and built as scripts/build_grblhal.sh builds). The patch (the stepper pace, the held line
    // and the tap off) costs about 3 percent over it, the tap on about 8 percent.
    let unpatched = unpatched_simulator();
    if let Some(unpatched) = unpatched {
        let (cpu, blocks) = least_cpu(&unpatched, false, "qrdr-c6c");
        assert!(
            blocks_plain == blocks,
            "the patch changes the planner's blocks"
        );
        eprintln!("unpatched: {cpu:?}");
        assert!(
            cpu_plain.as_secs_f64() <= cpu.as_secs_f64() * 1.25 + 0.02,
            "the patch without the tap costs too much: {cpu_plain:?} against {cpu:?}"
        );
        assert!(
            cpu_tap.as_secs_f64() <= cpu.as_secs_f64() * 1.25 + 0.02,
            "the tap costs too much: {cpu_tap:?} against {cpu:?}"
        );
    }
}
