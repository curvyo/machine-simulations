//! Shared helpers: reading fixtures and building events.

use std::io::Read;
use std::path::{Path, PathBuf};

use machsim_core::{AxisMask, FirmwareEvent, Ns};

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
