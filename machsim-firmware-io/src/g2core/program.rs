//! What the program text says about the blocks g2core's recording only counts: tool changes and coolant.

/// What one program line does besides moving, from its words.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Effect {
    /// `M6` with the tool of the last `T` word (this line's or an earlier one).
    pub tool: Option<u32>,
    /// `M8` on, `M9` off (also `M2` and `M30`, which g2core ends with the coolant off).
    pub flood: Option<bool>,
    /// `M7` on, `M9` off (also `M2` and `M30`).
    pub mist: Option<bool>,
    /// The line sets the spindle (`M3`, `M4`, `M5` or an `S` word): the recording shows a speed ramp after it.
    pub spindle: bool,
}

/// The effects of every physical line of `program`, index 0 for line 1. Comments (`(...)` and `;`) are ignored.
pub(super) fn effects(program: &str) -> Vec<Effect> {
    let mut pending_tool = None;
    program
        .lines()
        .map(|text| line_effect(text, &mut pending_tool))
        .collect()
}

fn line_effect(text: &str, pending_tool: &mut Option<u32>) -> Effect {
    let mut effect = Effect::default();
    for (letter, value) in words(text) {
        match (letter, value) {
            ('T', value) => *pending_tool = u32::try_from(value).ok(),
            ('M', 6) => effect.tool = *pending_tool,
            ('M', 7) => effect.mist = Some(true),
            ('M', 8) => effect.flood = Some(true),
            ('M', 9 | 2 | 30) => {
                effect.flood = Some(false);
                effect.mist = Some(false);
            }
            ('M', 3..=5) | ('S', _) => effect.spindle = true,
            _ => {}
        }
    }
    effect
}

/// The letter-and-whole-number words of a block (`G1`, `X1.5` is read as `X1`: only M, T and S matter here).
fn words(text: &str) -> Vec<(char, i64)> {
    let mut code = String::new();
    let mut depth = 0_u32;
    for c in text.chars() {
        match c {
            '(' => depth += 1,
            ')' => depth = depth.saturating_sub(1),
            ';' if depth == 0 => break,
            c if depth == 0 => code.push(c.to_ascii_uppercase()),
            _ => {}
        }
    }
    let mut words = Vec::new();
    let mut chars = code.chars().peekable();
    while let Some(letter) = chars.next() {
        if !letter.is_ascii_uppercase() {
            continue;
        }
        let mut digits = String::new();
        while let Some(&next) = chars.peek() {
            if next.is_ascii_digit() || (digits.is_empty() && next == '-') {
                digits.push(next);
                chars.next();
            } else {
                break;
            }
        }
        if let Ok(value) = digits.parse() {
            words.push((letter, value));
        }
    }
    words
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tool_change_takes_the_tool_of_the_line_or_of_an_earlier_one() {
        let found = effects("T1 M6\nT2\nM6\n(T3 M6)\nG1 X1\n");
        assert_eq!(found[0].tool, Some(1));
        assert_eq!(found[1].tool, None);
        assert_eq!(found[2].tool, Some(2));
        assert_eq!(found[3], Effect::default());
        assert_eq!(found[4], Effect::default());
    }

    #[test]
    fn coolant_and_program_end_words_set_the_flags() {
        let found = effects("M8\nM7 ; mist\nM9\nM30\nM3 S1000\nS500\nM5\nG0 X1\n");
        assert_eq!(found[0].flood, Some(true));
        assert_eq!(found[1].mist, Some(true));
        assert_eq!((found[2].flood, found[2].mist), (Some(false), Some(false)));
        assert_eq!((found[3].flood, found[3].mist), (Some(false), Some(false)));
        assert!(found[4].spindle && found[5].spindle && found[6].spindle);
        assert!(!found[7].spindle);
    }

    #[test]
    fn words_split_without_spaces_and_skip_comments() {
        assert_eq!(
            words("g1x1.5m3s12000"),
            [('G', 1), ('X', 1), ('M', 3), ('S', 12000)]
        );
        assert_eq!(words("(m8) G0 ;m9"), [('G', 0)]);
    }
}
