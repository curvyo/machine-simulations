//! Runs one G-code program over `linuxcncrsh`, reporting where it ended.

use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::{Duration, Instant};

use super::rsh::Rsh;
use super::{LinuxCnc, Outcome};
use crate::Error;

impl LinuxCnc {
    /// Sends `gcode` over `linuxcncrsh` and waits until the program has run to its end (state idle).
    ///
    /// # Errors
    /// LinuxCNC rejects a command, exits, `cancel` is set, or the program is not over after `timeout`.
    pub fn run_program(
        &mut self,
        gcode: &Path,
        timeout: Duration,
        cancel: &AtomicBool,
    ) -> Result<Outcome, Error> {
        let gcode = std::path::absolute(gcode).map_err(Error::io("resolve the G-code path"))?;
        let mut rsh = Rsh::connect(self.port)?;
        for line in [
            "hello EMC machsim 1.0",
            "set enable EMCTOO",
            "set estop off",
            "set machine on",
            "set mode auto",
            &format!("set open {}", gcode.display()),
            "set run",
        ] {
            rsh.command(line)?;
        }
        let start = Instant::now();
        let mut running = false;
        loop {
            thread::sleep(Duration::from_millis(250));
            if cancel.load(Ordering::Relaxed) {
                return Err(Error::LinuxCnc("interrupted".to_owned()));
            }
            if self.exited()?.is_some() {
                return Err(Error::LinuxCnc(self.log_tail()));
            }
            let status = rsh.query("get program_status")?;
            running |= status.contains("RUNNING");
            // A program shorter than the poll interval may be over before it was seen running.
            if status.contains("IDLE") && (running || start.elapsed() > Duration::from_secs(3)) {
                break;
            }
            if start.elapsed() > timeout {
                return Err(Error::LinuxCnc(format!(
                    "the program is not over after {} s",
                    timeout.as_secs()
                )));
            }
        }
        let position = rsh.query("get abs_act_pos")?;
        let mut numbers = position.split_whitespace().skip(1).map(str::parse::<f64>);
        let mut next = || {
            numbers.next().and_then(Result::ok).ok_or_else(|| {
                Error::LinuxCnc(format!("cannot read the position from `{position}`"))
            })
        };
        Ok(Outcome {
            position_mm: [next()?, next()?, next()?],
        })
    }
}
