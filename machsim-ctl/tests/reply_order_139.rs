//! Issue 139 (a regression of the first fix, found by `c31_at_speed_1_the_reply_comes_at_least_1_5_seconds_of_wall_time_after_line_3`,
//! 6 runs of 70): a status poll `?` that the sender writes in the same packet as a line such as `$112=<n>` is answered after the
//! line's `ok`, in every run. The simulator thread delivers one byte per beat of the grbl thread; a beat that ended a pass which had
//! looked at the receive buffer before the line end came let the `?` follow at once, the `?` was flagged before the grbl thread had
//! taken the line end, and its report was written before the `ok`. The simulator before the fix of #139 had the same order of events
//! at any speed, hidden by the baud pace of the bytes at `--speed 1`. `MACHSIM_TAP_READ_LATE_US` makes the grbl thread stall where a
//! host does that takes it off its core, which makes the rare order regular.
//!
//! The property is that of lines that run no realtime pass between their line end and their reply (a setting, as here and in c31).
//! For a line that does (`G0 X1`: `mc_line` checks the realtime flags before it plans; `G4`, `$H`, a move that waits for room in the
//! planner) either order is right and depends on the host, as on a controller; `c18_a_status_between_line_2_and_its_reply_is_answered_unchanged`
//! (`acceptance_kthx_bc`) accepts both. Needs `firmware/grblhal-sim/build/grblHAL_sim` from `scripts/build_grblhal.sh`.

#![allow(clippy::unwrap_used, clippy::expect_used)]

mod kbc_support;

use kbc_support::*;

/// Settings (lines that plan nothing and make no realtime pass before their reply), each with a `?` right behind it in the same packet.
const ROUNDS: usize = 12;

fn polls_behind_lines(name: &str, speed: &str, stall_us: &str) {
    let dir = scratch_in("order-139", name);
    let scenario = scenario_as(&dir, "scenario.toml", SETTINGS);
    let mut ctl = Ctl::start_with_env(
        &dir,
        &scenario,
        true,
        &["--tcp", "0", "--speed", speed],
        &[("MACHSIM_TAP_READ_LATE_US", stall_us)],
    );
    let mut sender = Sender::connect(ctl.tcp());
    assert_eq!(sender.reply("$110=5001"), "ok");
    for round in 0..ROUNDS {
        sender.send(&format!("$112={}\n?", 3001 + round));
        let first = sender.line();
        assert_eq!(first, "ok", "round {round}: the reply to the line first");
        let second = sender.line();
        assert!(
            second.starts_with("<Idle|"),
            "round {round}: then the status: {second}"
        );
    }
    ctl.stop();
}

#[test]
#[ignore = "issue 139: needs firmware/grblhal-sim/build/grblHAL_sim from scripts/build_grblhal.sh"]
fn a_status_poll_behind_a_line_is_answered_after_the_ok_when_the_grbl_thread_stalls_at_the_line_end()
 {
    polls_behind_lines("stall-speed-0", "0", "300");
}

#[test]
#[ignore = "issue 139: needs firmware/grblhal-sim/build/grblHAL_sim from scripts/build_grblhal.sh"]
fn a_status_poll_behind_a_line_is_answered_after_the_ok_at_speed_1_too() {
    polls_behind_lines("stall-speed-1", "1", "300");
}
