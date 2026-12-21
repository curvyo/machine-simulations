//! Our own words for grblHAL's alarm codes 1 to 22 (`alarms.h` of the pinned core; spec anjs part A1).

/// The highest alarm code the table knows.
pub const ALARM_MAX: u32 = 22;

/// The text of `ALARM:<code>`; an unknown code reads `Alarm <code>`.
#[must_use]
pub fn alarm_text(code: u32) -> String {
    let text = match code {
        1 => "Hard limit: a limit switch was hit during a move.",
        2 => "Soft limit: the target is beyond the travel the firmware knows ($130 to $132).",
        3 => "Aborted during a move: the position may be lost, home the machine again.",
        4 => "Probe failed: the probe was not open before the move started.",
        5 => "Probe failed: the probe made no contact within the move.",
        6 => "Homing failed: the cycle was reset.",
        7 => "Homing failed: the safety door opened.",
        8 => "Homing failed: the switch did not release within the pull-off distance.",
        9 => "Homing failed: the switch was not found within the search distance.",
        10 => "Emergency stop.",
        11 => "Homing required: home the machine ($H) before moving.",
        12 => "A limit switch is engaged: unlock with $X and move off it, or home.",
        13 => "Probe protection: the probe is already triggered.",
        14 => "The spindle did not reach its speed.",
        15 => "Homing failed: a second motor of the axis did not find its switch.",
        16 => "Self-test failed.",
        17 => "Motor fault.",
        18 => "Homing failed.",
        19 => "Modbus exception.",
        20 => "Port expander exception.",
        21 => "Settings storage failed.",
        22 => "Input buffer overflow.",
        other => return format!("Alarm {other}"),
    };
    text.to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_code_has_a_text_and_an_unknown_one_is_named() {
        for code in 1..=ALARM_MAX {
            let text = alarm_text(code);
            assert!(text.len() > 1 && !text.starts_with("Alarm "), "code {code}");
        }
        // Each code has a text of its own, and the two the app shows in its examples read as the ux-notes say.
        let texts: std::collections::BTreeSet<String> = (1..=ALARM_MAX).map(alarm_text).collect();
        assert_eq!(texts.len(), ALARM_MAX as usize, "one text per code");
        assert_eq!(
            alarm_text(9),
            "Homing failed: the switch was not found within the search distance."
        );
        assert_eq!(
            alarm_text(1),
            "Hard limit: a limit switch was hit during a move."
        );
        assert_eq!(alarm_text(0), "Alarm 0");
        assert_eq!(alarm_text(23), "Alarm 23");
    }
}
