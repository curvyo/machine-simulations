//! Issue 126, the open question of its diagnosis, answered in the issue's comment: a plain `G38.2` outside a tool change is affected
//! by the probe-contact race too (with the grbl thread held back, the tool overshoots and the ticks are later; the `[PRB:]`
//! position does not differ). Runs of the same probe, with the grbl thread held back at the contact on purpose
//! (`MACHSIM_TAP_GRBL_PAUSE_US`, which makes the rare order regular) and one with eight busy loops beside it, have the same events
//! tick for tick, the same steps and the same `[PRB:]` position as a quiet run. Without the fix in `state_cycle` the held runs
//! fail. Needs `firmware/grblhal-sim/build/grblHAL_sim` from `scripts/build_grblhal.sh`.

#![allow(clippy::unwrap_used, clippy::expect_used)]

mod kbc_support;

use std::path::PathBuf;
use std::time::{Duration, Instant};

use kbc_support::dialog::Load;
use kbc_support::*;

fn scenario() -> PathBuf {
    root().join("tests/fixtures/scenarios/tool-change-mode3.toml")
}

fn tag(line: &str) -> &str {
    line.split_whitespace().nth(1).unwrap_or("")
}

/// Polls `?` until the state is `Idle`.
fn wait_idle(sender: &mut Sender) -> String {
    let end = Instant::now() + WITHIN;
    loop {
        let status = sender.status();
        if status.starts_with("<Idle") {
            return status;
        }
        assert!(Instant::now() < end, "no Idle: last status {status}");
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// The contact, step and position lines of a run, as the tool-change test compares them.
fn comparable(events: &[String]) -> (Vec<String>, usize, [i64; 3]) {
    let mut lines = Vec::new();
    let (mut steps, mut position) = (0, [0_i64; 3]);
    for line in events {
        match tag(line) {
            "P" | "R" | "U" | "T" => lines.push(line.clone()),
            "S" => {
                let f: Vec<&str> = line.split_whitespace().collect();
                let (mask, dir): (u32, u32) = (f[2].parse().unwrap(), f[3].parse().unwrap());
                steps += 1;
                for (axis, at) in position.iter_mut().enumerate() {
                    if mask >> axis & 1 == 1 {
                        *at += if dir >> axis & 1 == 1 { -1 } else { 1 };
                    }
                }
            }
            _ => {}
        }
    }
    (lines, steps, position)
}

/// One plain probe from the setter's top: home, move over the setter, `G38.2` down to it, wait for `Idle`.
/// Returns the comparable events and the `[PRB:]` line of `$#`.
fn probe_run(name: &str, env: &[(&str, &str)]) -> ((Vec<String>, usize, [i64; 3]), Vec<String>) {
    let dir = scratch_in("edges-126", name);
    let rebased = dir.join("rebased.txt");
    let mut ctl = Ctl::start_with_env(
        &dir,
        &scenario(),
        true,
        &[
            "--tcp",
            "0",
            "--speed",
            "0",
            "--rebased",
            rebased.to_str().unwrap(),
        ],
        env,
    );
    let mut sender = Sender::connect(ctl.tcp());
    assert_eq!(sender.command("$H").last().map(String::as_str), Some("ok"));
    assert_eq!(
        sender
            .command("G90 G0 X250 Y150 Z-20")
            .last()
            .map(String::as_str),
        Some("ok")
    );
    assert_eq!(
        sender
            .command("G38.2 Z-100 F100")
            .last()
            .map(String::as_str),
        Some("ok")
    );
    wait_idle(&mut sender);
    let offsets = sender.command("$#");
    sender.raw(&[0x06]);
    ctl.stop();
    (comparable(&read_lines(&rebased)), offsets)
}

#[test]
#[ignore = "issue 126: needs firmware/grblhal-sim/build/grblHAL_sim from scripts/build_grblhal.sh"]
fn a_plain_probe_with_the_grbl_thread_held_back_or_under_load_has_the_same_ticks_and_the_same_prb()
{
    let (quiet, quiet_offsets) = probe_run("plain-quiet", &[]);
    assert!(
        quiet.0.iter().any(|line| tag(line) == "P"),
        "no contact in the quiet run: {:?}",
        quiet.0
    );
    let prb = quiet_offsets
        .iter()
        .find(|line| line.starts_with("[PRB:"))
        .unwrap_or_else(|| panic!("no [PRB:] in {quiet_offsets:?}"));
    assert!(prb.ends_with(":1]"), "the probe did not trigger: {prb}");
    for round in 0..3 {
        let held = probe_run(
            &format!("plain-held-{round}"),
            &[("MACHSIM_TAP_GRBL_PAUSE_US", "400")],
        );
        assert_eq!(held.1, quiet_offsets, "round {round}");
        assert_eq!(held.0, quiet, "round {round}");
    }
    let _load = Load::start(8);
    let loaded = probe_run("plain-load", &[]);
    assert_eq!(loaded.1, quiet_offsets);
    assert_eq!(loaded.0, quiet);
}
