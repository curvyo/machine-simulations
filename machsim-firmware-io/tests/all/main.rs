//! Acceptance tests of spec yq50 for the library. The gate runs them against the stand-in in
//! `tests/stand-in/`; the tests against the real simulator are `#[ignore]` (`live.rs`).
//! Criterion numbers in the names refer to `specs/yq50-front-ends-run-alone/specification.md`.

#![allow(clippy::unwrap_used, clippy::expect_used)]

mod fluidnc;
mod fluidnc_live;
mod g2core;
mod g2core_live;
mod hzak_live;
mod killed_112;
mod laser_qrdr;
mod linuxcnc;
mod live;
mod ports_2vw2;
mod pty;
mod rebase;
mod repeated_error;
mod run;
mod sender_8s5x;
mod support;
mod tap_latency;
mod td2h_edges;
