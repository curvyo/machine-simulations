//! Spec m585 criterion 11: CPU-time ceilings of `StockRun`, measured as thread CPU time (CLAUDE.md §5), never wall time.
//!
//! Ceilings are at least five times the first measurement (2026-12-12, this machine): the measured values are
//! printed so that the PR can record them and a regression shows long before the ceiling. Issue 33 (default cell
//! 0.15 mm): the fixture on the default stock measured 82 to 92 ms, the zig-zag (explicit 0.5 mm cell) 154 ms.

#![allow(clippy::unwrap_used, clippy::cast_precision_loss)]

use std::io::Read;
use std::path::Path;
use std::time::Duration;

use machsim_core::cut::{StockRun, ToolTable};
use machsim_core::stock::{DEFAULT_CELL, Stock, StockBox};
use machsim_core::{AxisMask, ClockRate, FirmwareEvent, Machine, Mm, Ns, SpindleS, parse_events};

/// CPU time of the calling thread: the first field of `/proc/thread-self/schedstat` (ns, Linux).
fn thread_cpu() -> Duration {
    let text = std::fs::read_to_string("/proc/thread-self/schedstat").unwrap();
    Duration::from_nanos(text.split_whitespace().next().unwrap().parse().unwrap())
}

fn measure(work: impl FnOnce()) -> Duration {
    let start = thread_cpu();
    work();
    thread_cpu().checked_sub(start).unwrap()
}

fn step(at: u64, axes: u8, negative: u8) -> FirmwareEvent {
    FirmwareEvent::Step {
        at: Ns(at),
        axes: AxisMask(axes),
        negative: AxisMask(negative),
    }
}

/// Spindle on, down to Z -1 at (50, 50), then 40 lines of 100 mm along X, 0.5 mm apart in Y, at 250 steps/mm.
fn zig_zag() -> Vec<FirmwareEvent> {
    let mut events = vec![FirmwareEvent::Spindle {
        at: Ns(0),
        on: true,
        ccw: false,
        s: SpindleS::whole(12_000),
    }];
    let mut at = 0;
    let mut push = |events: &mut Vec<FirmwareEvent>, axes: u8, negative: u8, count: u32| {
        for _ in 0..count {
            at += 1_000;
            events.push(step(at, axes, negative));
        }
    };
    push(&mut events, 0b011, 0, 50 * 250); // diagonal to (50, 50) at Z 0
    push(&mut events, 0b100, 0b100, 250); // Z -1
    for line in 0..40 {
        let negative = u8::from(line % 2 != 0);
        push(&mut events, 0b001, negative, 100 * 250);
        push(&mut events, 0b010, 0, 125);
    }
    events
}

#[test]
fn c11_a_million_steps_of_zig_zag_take_at_most_3_s() {
    let events = zig_zag();
    assert!(events.len() > 1_000_000, "{}", events.len());
    let stock = Stock::new(
        StockBox {
            x0: Mm(0.0),
            y0: Mm(0.0),
            x1: Mm(200.0),
            y1: Mm(150.0),
            top_z: Mm(0.0),
            bottom_z: Mm(-20.0),
        },
        Mm(0.5),
    )
    .unwrap();
    assert_eq!((stock.nx(), stock.ny()), (400, 300));
    let mut run = StockRun::new(&Machine::generic_3axis(), stock, ToolTable::new());
    let used = measure(|| run.feed(&events).unwrap());
    println!(
        "zig-zag: {} steps in {used:?} thread CPU time",
        events.len()
    );
    assert!(run.stock().removed_volume().0 > 2_000.0);
    assert!(used <= Duration::from_secs(3), "{used:?}");
}

#[test]
fn c11_the_recorded_fixture_takes_at_most_half_a_second() {
    let path =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../tests/fixtures/3axis-fast-a.events.txt.gz");
    let mut text = String::new();
    flate2::read::GzDecoder::new(std::fs::File::open(path).unwrap())
        .read_to_string(&mut text)
        .unwrap();
    let events = parse_events(&text, ClockRate::GRBLHAL_SIM).unwrap();
    let stock = Stock::new(StockBox::default_box(), DEFAULT_CELL).unwrap();
    let mut run = StockRun::new(&Machine::generic_3axis(), stock, ToolTable::new());
    let used = measure(|| run.feed(&events).unwrap());
    println!(
        "3axis-fast-a: {} events in {used:?} thread CPU time",
        events.len()
    );
    assert!(used <= Duration::from_millis(500), "{used:?}");
}
