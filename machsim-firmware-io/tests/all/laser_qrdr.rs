//! Spec qrdr part A against the built simulator (`scripts/build_grblhal.sh`), criteria 1 to 3. Ignored in the gate: the
//! patched firmware is not built on the CI runner. The parsing of `Q` and decimal S (criterion 4) is tested in
//! `machsim-core`, the rebasing of `Q` below on text.

use std::time::Duration;

use machsim_core::{ClockRate, FirmwareEvent, SpindleS, parse_events};
use machsim_firmware_io::{Config, Simulator, locate, rebase_idle};

use crate::support::{Sender, root, scratch};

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
            .unwrap_or_else(|| panic!("no `{tag} {rest}` in {events:?}"))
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
    let last = events.last().unwrap();
    assert_eq!(
        (last.1.as_str(), last.2.as_str()),
        ("M", "0 0 0.000"),
        "{events:?}"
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
    assert_eq!(a, b, "the same S and Q lines, ticks included");
}

#[test]
fn rebasing_moves_a_q_line_in_an_idle_group_like_an_m_line() {
    let text = "16 S 1 0\n32 I 1\n40 Q 5.000 1 2\n48 M 1 0 7.500\n1000 S 1 0\n";
    assert_eq!(
        rebase_idle(text, 16).unwrap(),
        "16 S 1 0\n16 Q 5.000 1 2\n16 M 1 0 7.500\n32 S 1 0\n"
    );
}
