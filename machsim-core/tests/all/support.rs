//! Shared helpers: reading fixtures and building events.

use std::io::Read;
use std::path::{Path, PathBuf};

use machsim_core::{AxisMask, FirmwareEvent, Mm, Ns};

/// The cell of the m585 golden cuts on the default box (criteria 10, 14, 15, 17): their cell indexes and rectangles
/// are written for 0.5 mm, whatever the default cell is (issue 33 made it finer).
pub const GOLDEN_CELL: Mm = Mm(0.5);

/// The repository-root `tests/fixtures/` folder.
pub fn fixture_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../tests/fixtures")
}

/// Text of a fixture; `.gz` files are decompressed.
pub fn fixture(name: &str) -> String {
    let path = fixture_dir().join(name);
    if Path::new(name)
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("gz"))
    {
        let file = std::fs::File::open(&path).unwrap();
        let mut text = String::new();
        flate2::read::GzDecoder::new(file)
            .read_to_string(&mut text)
            .unwrap();
        text
    } else {
        std::fs::read_to_string(&path).unwrap()
    }
}

/// A step event on `axes` (bit mask), `negative` the axes that go backwards.
pub fn step(at: u64, axes: u8, negative: u8) -> FirmwareEvent {
    FirmwareEvent::Step {
        at: Ns(at),
        axes: AxisMask(axes),
        negative: AxisMask(negative),
    }
}

/// Steps per mm of the golden cuts (the generic machine's).
pub const STEPS_PER_MM: f64 = 250.0;

/// The golden helper of spec m585: `ToolChanged` to `tool` and the spindle on at 0, then step events from the
/// machine origin through every point of `points` (mm) at 250 steps/mm, one step instant per microsecond.
pub fn polyline_events(points: &[[f64; 3]], tool: u32) -> Vec<FirmwareEvent> {
    let mut events = vec![
        FirmwareEvent::ToolChanged {
            at: Ns(0),
            tool: machsim_core::ToolNumber(tool),
        },
        FirmwareEvent::Spindle {
            at: Ns(0),
            on: true,
            ccw: false,
            s: machsim_core::SpindleS::whole(12_000),
        },
    ];
    let mut at = 0_u64;
    let mut current = [0_i64; 3];
    for point in points {
        let target = point.map(|v| (v * STEPS_PER_MM).round() as i64);
        let start = current;
        let n = (0..3).map(|a| (target[a] - start[a]).abs()).max().unwrap();
        for k in 1..=n {
            let mut axes = 0_u8;
            let mut negative = 0_u8;
            for a in 0..3 {
                let next =
                    start[a] + ((target[a] - start[a]) as f64 * k as f64 / n as f64).round() as i64;
                if next != current[a] {
                    axes |= 1 << a;
                    if next < current[a] {
                        negative |= 1 << a;
                    }
                    current[a] = next;
                }
            }
            at += 1_000;
            events.push(step(at, axes, negative));
        }
    }
    events
}
