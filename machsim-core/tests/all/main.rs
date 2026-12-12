//! Acceptance tests of spec w51j (`specs/w51j-core-step-events-position/`), one module per topic.
//! Criterion numbers in the test names refer to that spec; expected values are written by hand
//! from the spike's transcripts, never computed by the code under test.

// Helpers in integration tests are not `#[test]` functions, so clippy.toml does not cover them.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::assert_is_empty,
    clippy::cast_precision_loss,
    clippy::cast_lossless,
    clippy::needless_pass_by_value
)]

mod acceptance_b9zd;
mod acceptance_w51j;
mod dependencies;
mod fixtures;
mod idle_marker;
mod live_grblhal;
mod machine;
mod parse;
mod playback;
mod stream;
mod support;
mod units;
