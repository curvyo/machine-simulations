//! The texts of g2core's status codes (`error.h` of the pinned commit): its recording carries only the number.

/// The message g2core prints for `status`, `None` for a code without a text of its own.
pub(super) fn message(status: u8) -> Option<&'static str> {
    MESSAGES
        .binary_search_by_key(&status, |&(code, _)| code)
        .ok()
        .map(|index| MESSAGES[index].1)
}

/// Sorted by code; the codes from 100 on that have a text.
const MESSAGES: &[(u8, &str)] = &[
    (100, "Unrecognized command or config name"),
    (101, "Invalid or malformed command"),
    (102, "Bad number format"),
    (103, "Unsupported number or JSON type"),
    (104, "Parameter is read-only"),
    (105, "Parameter cannot be read"),
    (106, "Command not accepted"),
    (107, "Input exceeds max length"),
    (108, "Input less than minimum value"),
    (109, "Input exceeds maximum value"),
    (110, "Input value range error"),
    (111, "JSON syntax error"),
    (112, "JSON has too many pairs"),
    (113, "JSON string too long"),
    (114, "JSON txt fields cannot be nested"),
    (115, "JSON maximum nesting depth exceeded"),
    (116, "JSON value does not agree with variable type"),
    (117, "Input from a muted channel was ignored"),
    (118, "The provided checksum didn't match"),
    (119, "The provided line number was out of sequence"),
    (130, "Generic Gcode input error"),
    (131, "Gcode command unsupported"),
    (132, "M code unsupported"),
    (133, "Gcode modal group violation"),
    (134, "Axis word missing"),
    (135, "Axis cannot be present"),
    (136, "Axis invalid for this command"),
    (137, "Axis disabled"),
    (138, "Axis target position missing"),
    (139, "Axis target position invalid"),
    (140, "Selected plane missing"),
    (141, "Selected plane invalid"),
    (142, "Feedrate not specified"),
    (143, "Inverse time mode cannot be used with this command"),
    (144, "Rotary axes cannot be used with this command"),
    (145, "G0 or G1 must be active for G53"),
    (146, "Requested velocity exceeds limits"),
    (147, "Cutter compensation cannot be enabled"),
    (148, "Programmed point same as current point"),
    (149, "Spindle speed below minimum"),
    (150, "Spindle speed exceeded maximum"),
    (151, "Spindle must be off for this command"),
    (152, "Spindle must be turning for this command"),
    (153, "Arc specification error"),
    (154, "Arc specification error - impossible center point"),
    (155, "Arc specification error - arc has rotary axis(es)"),
    (156, "Arc specification error - missing axis(es)"),
    (157, "Arc specification error - missing offset(s)"),
    (158, "Arc specification error - radius arc out of tolerance"),
    (159, "Arc specification error - endpoint is starting point"),
    (160, "P word missing"),
    (161, "P word invalid"),
    (162, "P word zero"),
    (163, "P word negative"),
    (164, "P word not an integer"),
    (165, "P word not a valid tool number"),
    (166, "D word missing"),
    (167, "D word invalid"),
    (168, "E word missing"),
    (169, "E word invalid"),
    (170, "H word missing"),
    (171, "H word invalid"),
    (172, "L word missing"),
    (173, "L word invalid"),
    (174, "Q word missing"),
    (175, "Q word invalid"),
    (176, "R word missing"),
    (177, "R word invalid"),
    (178, "S word missing"),
    (179, "S word invalid"),
    (180, "T word missing"),
    (181, "T word invalid"),
    (200, "Generic error"),
    (201, "Move < min length"),
    (202, "Move < min time"),
    (203, "Limit hit [$clear to reset, $lim=0 to override]"),
    (204, "Command rejected by ALARM [$clear to reset]"),
    (205, "Command rejected by SHUTDOWN [$clear to reset]"),
    (206, "Command rejected by PANIC [^x to reset]"),
    (207, "Kill job"),
    (208, "No GPIO for this value"),
    (210, "Marlin G29 command was not configured at compile-time"),
    (220, "Soft limit"),
    (221, "Soft limit - X min"),
    (222, "Soft limit - X max"),
    (223, "Soft limit - Y min"),
    (224, "Soft limit - Y max"),
    (225, "Soft limit - Z min"),
    (226, "Soft limit - Z max"),
    (227, "Soft limit - A min"),
    (228, "Soft limit - A max"),
    (229, "Soft limit - B min"),
    (230, "Soft limit - B max"),
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn known_codes_have_their_text_and_the_table_is_sorted() {
        assert_eq!(message(131), Some("Gcode command unsupported"));
        assert_eq!(
            message(154),
            Some("Arc specification error - impossible center point")
        );
        assert_eq!(message(0), None);
        assert!(MESSAGES.windows(2).all(|pair| pair[0].0 < pair[1].0));
    }
}
