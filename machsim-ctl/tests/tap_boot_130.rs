//! Issue 130 (the idle mark that ends the start-up's busy stretch): the first `SysTick` opens the stretch (`I 0`) and the second one,
//! 15 999 ticks later, closes it (`I 1`). The grbl thread must not close it earlier, which it did through its first coolant or
//! spindle call of the start-up whenever the simulator thread lost its core between the two `SysTick`s (the mark then stood at
//! whatever tick the clock had reached). `MACHSIM_TAP_BOOT_PAUSE_MS` makes the simulator thread sleep right after the first
//! `SysTick`, which makes that rare order regular. Needs `firmware/grblhal-sim/build/grblHAL_sim` from `scripts/build_grblhal.sh`.

#![allow(clippy::unwrap_used, clippy::expect_used)]

mod kbc_support;

use std::path::PathBuf;

use kbc_support::*;

/// The ticks of the first `I 0` and the `I 1` after it in the raw event file of a boot.
fn boot_span(name: &str, speed: &str, pause_ms: &str) -> (u64, u64) {
    let dir = scratch_in("tap-130", name);
    let scenario: PathBuf = root().join("tests/fixtures/scenarios/tool-change-mode3.toml");
    let mut ctl = Ctl::start_with_env(
        &dir,
        &scenario,
        true,
        &["--tcp", "0", "--speed", speed],
        &[("MACHSIM_TAP_BOOT_PAUSE_MS", pause_ms)],
    );
    let mut sender = Sender::connect(ctl.tcp());
    assert_eq!(sender.reply("$G"), "ok");
    ctl.stop();
    let tick_of = |line: &String| -> Option<(u64, String)> {
        let (tick, rest) = line.split_once(' ')?;
        Some((tick.parse().ok()?, rest.to_owned()))
    };
    let marks: Vec<(u64, String)> = read_lines(&ctl.events)
        .iter()
        .filter_map(tick_of)
        .filter(|(_, rest)| rest == "I 0" || rest == "I 1")
        .collect();
    let (open, _) = marks.iter().find(|(_, m)| m == "I 0").expect("no I 0");
    let (close, _) = marks
        .iter()
        .find(|(t, m)| m == "I 1" && t >= open)
        .expect("no I 1 after the I 0");
    (*open, *close)
}

#[test]
#[ignore = "issue 130: needs firmware/grblhal-sim/build/grblHAL_sim from scripts/build_grblhal.sh"]
fn the_boot_span_is_one_systick_even_when_the_simulator_thread_pauses() {
    for (round, speed) in ["0", "0", "1"].into_iter().enumerate() {
        let (open, close) = boot_span(&format!("boot-{round}"), speed, "200");
        assert_eq!(
            close - open,
            15_999,
            "round {round}: I 0 at {open}, I 1 at {close}"
        );
    }
}
