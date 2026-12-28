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

    /// Every alarm the firmware prints in the second after `first` (the alarm or welcome line `stop_with` returned).
    fn alarms_after(&mut self, first: String) -> Vec<String> {
        let mut alarms: Vec<String> = Some(first)
            .into_iter()
            .filter(|l| l.starts_with("ALARM:"))
            .collect();
        let stream = self.sender.reader.get_ref().try_clone().unwrap();
        stream
            .set_read_timeout(Some(Duration::from_millis(700)))
            .unwrap();
        while let Some(line) = self.sender.try_line() {
            if line.starts_with("ALARM:") {
                alarms.push(line);
            }
        }
        alarms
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

    /// A homing cycle that is under way: the state is `Home`.
    fn homing(&mut self) {
        self.sender.send("$H\n");
        for _ in 0..500 {
            if self.sender.status().starts_with("<Home") {
                // Into the seek: the first moments are the planning, not yet the loop that watches the flags.
                std::thread::sleep(Duration::from_millis(400));
                return;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        panic!("the homing did not start");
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

/// The homing loops of the firmware look at the flags a handler sets while it runs: a stop during the cycle is the homing's own
/// failure (alarm 6), and the handler's later alarm (the e-stop's 10) must not replace it. A controller's handler is atomic for
/// the loop; here the loop would see the reset flag, set its alarm, and leave before the handler has finished, which then raises
/// its alarm 10 on top (`MACHSIM_TAP_HANDLER_GAP_US` makes that order regular). Exactly one alarm, 6, is printed.
#[test]
#[ignore = "issue 127: needs firmware/grblhal-sim/build/grblHAL_sim from scripts/build_grblhal.sh"]
fn a_soft_e_stop_or_reset_during_homing_keeps_alarm_6() {
    for (name, byte, round) in [("estop", 0x9F, 0), ("estop", 0x9F, 1), ("reset", 0x18, 0)] {
        let mut run = Run::start(&format!("{name}-home-{round}"), "1");
        run.homing();
        let first = run.stop_with(byte);
        assert_eq!(run.alarms_after(first), ["ALARM:6"], "{name} round {round}");
        run.end();
    }
}
