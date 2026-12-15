//! The date of a recent setup as the start screen shows it (UTC; no time zone database without a dependency).

use std::time::SystemTime;

/// Seconds since 1970 now.
#[must_use]
pub fn now_secs() -> i64 {
    SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .map_or(0, |since| {
            i64::try_from(since.as_secs()).unwrap_or(i64::MAX)
        })
}

/// `12-15 16:02` for the seconds since 1970 (UTC); empty for a time before 1970.
#[must_use]
pub fn stamp(at: i64) -> String {
    let Ok(seconds) = u64::try_from(at) else {
        return String::new();
    };
    let (_, month, day) = crate::server_log::civil(seconds / 86_400);
    let rest = seconds % 86_400;
    format!(
        "{month:02}-{day:02} {:02}:{:02}",
        rest / 3600,
        rest % 3600 / 60
    )
}
