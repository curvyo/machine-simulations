//! Criterion 1: ticks to nanoseconds.

use machsim_core::{ClockRate, Ns, Ticks};

#[test]
fn c1_ticks_convert_by_integer_division_of_the_absolute_tick() {
    let clock = ClockRate::GRBLHAL_SIM;
    assert_eq!(Ticks(0).to_ns(clock), Ns(0));
    assert_eq!(Ticks(1).to_ns(clock), Ns(62));
    assert_eq!(Ticks(16).to_ns(clock), Ns(1000));
    assert_eq!(Ticks(16_869_819_941).to_ns(clock), Ns(1_054_363_746_312));
}

#[test]
fn c1_ticks_above_two_to_the_34_do_not_overflow() {
    // 2^34 ticks * 1e9 would overflow 2^64 / 1e9 in u64 arithmetic.
    let clock = ClockRate::GRBLHAL_SIM;
    assert_eq!(Ticks(1 << 40).to_ns(clock), Ns(68_719_476_736_000));
    assert_eq!(
        Ticks(u64::MAX).to_ns(clock),
        Ns(u64::MAX),
        "saturates instead of wrapping"
    );
}

#[test]
fn c1_the_clock_rate_is_a_parameter() {
    assert_eq!(
        Ticks(1_000).to_ns(ClockRate::from_hz(1_000_000)),
        Ns(1_000_000)
    );
}
