//! The control inputs of the firmware that a scenario presses and that its `N` event reports (spec anjs part B, ADR f8dh).

/// A control input of the firmware that a scenario presses (spec anjs part B, ADR f8dh).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pin {
    /// The safety door (`D` in `Pn:`).
    Door,
    /// The emergency stop (`E`).
    Estop,
    /// The reset input (`R`).
    Reset,
    /// The feed hold input (`H`).
    Hold,
    /// The cycle start input (`S`).
    Start,
    /// The probe input (`P`; spec zr2q part A-ii): a fault sets its level whatever the machine model's contact rules say. It is
    /// no control input: it has no place in a [`PinMask`] and no `N` event.
    Probe,
}

impl Pin {
    /// The words of the control inputs, in the order of [`Pin::ALL`].
    pub const NAMES: [&'static str; 5] = ["door", "estop", "reset", "hold", "start"];

    /// The words a scenario may use, and the order messages list them in: the control inputs, then the probe.
    pub const WORDS: [&'static str; 6] = ["door", "estop", "reset", "hold", "start", "probe"];

    /// The control inputs in the order of [`Pin::NAMES`] (the pins of a [`PinMask`]; the probe is not one of them).
    pub const ALL: [Pin; 5] = [Pin::Door, Pin::Estop, Pin::Reset, Pin::Hold, Pin::Start];

    /// The word of the pin, as the scenario and the tap's `input` command write it.
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Pin::Probe => "probe",
            _ => Pin::NAMES[Pin::ALL.iter().position(|pin| *pin == self).unwrap_or(0)],
        }
    }

    /// The pin of a word.
    #[must_use]
    pub fn parse(name: &str) -> Option<Pin> {
        if name == "probe" {
            return Some(Pin::Probe);
        }
        Pin::ALL.into_iter().find(|pin| pin.name() == name)
    }

    /// The letter grblHAL prints for the input in `Pn:`.
    #[must_use]
    pub fn letter(self) -> char {
        match self {
            Pin::Door => 'D',
            Pin::Estop => 'E',
            Pin::Reset => 'R',
            Pin::Hold => 'H',
            Pin::Start => 'S',
            Pin::Probe => 'P',
        }
    }

    /// Whether the firmware handles the input at once, in the tick it changes (a reset and an e-stop stop the machine).
    #[must_use]
    pub fn is_critical(self) -> bool {
        matches!(self, Pin::Reset | Pin::Estop)
    }

    /// The bit of the pin in a [`PinMask`]: the order of grblHAL's control signals, which is the order of `Pn:` (R H S D E).
    /// The probe has none (`None`).
    #[must_use]
    pub fn bit(self) -> Option<u8> {
        Some(match self {
            Pin::Probe => return None,
            Pin::Reset => 0,
            Pin::Hold => 1,
            Pin::Start => 2,
            Pin::Door => 3,
            Pin::Estop => 4,
        })
    }
}

/// A set of control inputs, one bit per pin in the order `Pn:` prints them (R H S D E).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct PinMask(pub u8);

impl PinMask {
    /// The mask of the pins whose letters are `letters` (R H S D E, in that order), or none when something else is there.
    #[must_use]
    pub fn from_letters(letters: &str) -> Option<PinMask> {
        let order = "RHSDE";
        let mut mask = 0_u8;
        let mut last = None;
        for letter in letters.chars() {
            let bit = u8::try_from(order.find(letter)?).ok()?;
            if last.is_some_and(|last| last >= bit) {
                return None;
            }
            last = Some(bit);
            mask |= 1 << bit;
        }
        Some(PinMask(mask))
    }

    /// The pins in the set, in the order `Pn:` prints them (R H S D E), which is the order of the dump's `inputs`.
    pub fn pins(self) -> impl Iterator<Item = Pin> {
        const PRINTED: [Pin; 5] = [Pin::Reset, Pin::Hold, Pin::Start, Pin::Door, Pin::Estop];
        PRINTED
            .into_iter()
            .filter(move |pin| pin.bit().is_some_and(|bit| self.0 >> bit & 1 == 1))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_pins_of_a_mask_come_in_the_order_pn_prints_them() {
        let mask = PinMask::from_letters("RHSDE").unwrap();
        assert_eq!(
            mask.pins().collect::<Vec<_>>(),
            [Pin::Reset, Pin::Hold, Pin::Start, Pin::Door, Pin::Estop]
        );
        let mask = PinMask::from_letters("HD").unwrap();
        assert_eq!(mask.pins().collect::<Vec<_>>(), [Pin::Hold, Pin::Door]);
    }
}
