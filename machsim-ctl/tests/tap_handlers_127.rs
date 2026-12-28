//! Issue 127 (the firmware's interrupt handlers run on the simulator thread while the grbl thread goes on): a stop that a handler
//! raises with several flags (a soft e-stop 0x9F, a soft reset 0x18) is seen whole or not at all, never half done. The tests
//! widen the two windows on purpose (`MACHSIM_TAP_HANDLER_GAP_US`: a pause in the handler between its flags;
//! `MACHSIM_TAP_READER_GAP_US`: a pause in the grbl thread between its two looks at the flags), which makes the rare order of
//! events regular. They need `firmware/grblhal-sim/build/grblHAL_sim` from `scripts/build_grblhal.sh`.

#![allow(clippy::unwrap_used, clippy::expect_used)]

mod kbc_support;

use std::path::PathBuf;
use std::time::Duration;

use kbc_support::*;

const GAPS: [(&str, &str); 2] = [
    ("MACHSIM_TAP_HANDLER_GAP_US", "300"),
    ("MACHSIM_TAP_READER_GAP_US", "50"),
];

/// A run on the built simulator, past its welcome, with the sender connected.
struct Run {
    ctl: Ctl,
    sender: Sender,
}

impl Run {
    fn start(name: &str, speed: &str) -> Run {
        let dir = scratch_in("tap-127", name);
        let scenario: PathBuf = root().join("tests/fixtures/scenarios/tool-change-mode3.toml");
        let ctl = Ctl::start_with_env(
            &dir,
            &scenario,
            true,
            &["--tcp", "0", "--speed", speed],
            &GAPS,
        );
        let mut sender = Sender::connect(ctl.tcp());
        // Three answered lines: a welcome or reply that is still on its way can not be taken for the stop's.
        for _ in 0..3 {
            assert_eq!(sender.reply("$G"), "ok");
        }
        Run { ctl, sender }
    }

    /// Sends `byte`, and returns the first alarm or welcome line the firmware prints after it.
    fn stop_with(&mut self, byte: u8) -> String {
        self.sender.raw(&[byte]);
        loop {
            let line = self.sender.line();
            if line.starts_with("ALARM:") || line.starts_with("GrblHAL") {
                return line;
            }
        }
    }

    /// A move that is under way: the state is `Run`.
    fn moving(&mut self) {
        self.sender.send("G91 G1 X60 F600\n");
        for _ in 0..500 {
            if self.sender.status().starts_with("<Run") {
                return;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        panic!("the move did not start");
    }

    fn end(mut self) {
        self.sender.raw(&[0x06]);
        self.ctl.stop();
    }
}

#[test]
#[ignore = "issue 127: needs firmware/grblhal-sim/build/grblHAL_sim from scripts/build_grblhal.sh"]
fn a_soft_e_stop_at_rest_is_alarm_10_whole() {
    for round in 0..3 {
        let mut run = Run::start(&format!("estop-rest-{round}"), "0");
        assert_eq!(run.stop_with(0x9F), "ALARM:10", "round {round}");
        run.end();
    }
}

#[test]
#[ignore = "issue 127: needs firmware/grblhal-sim/build/grblHAL_sim from scripts/build_grblhal.sh"]
fn a_soft_e_stop_in_motion_is_alarm_10_not_alarm_3() {
    for round in 0..2 {
        let mut run = Run::start(&format!("estop-move-{round}"), "1");
        run.moving();
        assert_eq!(run.stop_with(0x9F), "ALARM:10", "round {round}");
        run.end();
    }
}

#[test]
#[ignore = "issue 127: needs firmware/grblhal-sim/build/grblHAL_sim from scripts/build_grblhal.sh"]
fn a_soft_reset_at_rest_is_no_alarm_and_in_motion_alarm_3() {
    for round in 0..2 {
        let mut run = Run::start(&format!("reset-move-{round}"), "1");
        run.moving();
        assert_eq!(run.stop_with(0x18), "ALARM:3", "round {round}");
        run.end();
    }
    for round in 0..2 {
        let mut run = Run::start(&format!("reset-rest-{round}"), "0");
        let line = run.stop_with(0x18);
        assert!(line.starts_with("GrblHAL"), "round {round}: {line}");
        run.end();
    }
}
