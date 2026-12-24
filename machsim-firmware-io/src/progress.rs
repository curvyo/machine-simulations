//! The stall rule of the wait for a moving firmware.

use std::time::{Duration, Instant};

/// The wait for a moving firmware: it ends when the reported position has not changed for `stall`.
pub(crate) struct Progress {
    stall: Duration,
    position: Option<String>,
    since: Instant,
}

impl Progress {
    pub(crate) fn new(stall: Duration, now: Instant) -> Progress {
        Progress {
            stall,
            position: None,
            since: now,
        }
    }

    /// Takes the position of a status report at `now`; true when it has been the same for `stall` (or never reported).
    pub(crate) fn stalled(&mut self, position: Option<String>, now: Instant) -> bool {
        if position.is_some() && position != self.position {
            self.position = position;
            self.since = now;
        }
        now.duration_since(self.since) >= self.stall
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(start: Instant, ms: u64) -> Instant {
        start + Duration::from_millis(ms)
    }

    #[test]
    fn a_position_that_keeps_changing_never_stalls_however_long_it_takes() {
        let start = Instant::now();
        let mut progress = Progress::new(Duration::from_millis(500), start);
        for step in 1..=100u64 {
            let position = Some(format!("MPos:0.000,{step}.000,0.000"));
            assert!(!progress.stalled(position, at(start, step * 400)));
        }
    }

    #[test]
    fn a_position_that_stands_still_stalls_after_the_stall_time() {
        let start = Instant::now();
        let mut progress = Progress::new(Duration::from_millis(500), start);
        let position = Some("MPos:0.000,5.000,0.000".to_owned());
        assert!(!progress.stalled(position.clone(), at(start, 100)));
        assert!(!progress.stalled(position.clone(), at(start, 599)));
        assert!(progress.stalled(position, at(start, 600)));
    }

    #[test]
    fn no_report_at_all_stalls_after_the_stall_time() {
        let start = Instant::now();
        let mut progress = Progress::new(Duration::from_millis(500), start);
        assert!(!progress.stalled(None, at(start, 499)));
        assert!(progress.stalled(None, at(start, 500)));
    }
}
