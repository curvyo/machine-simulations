//! Acceptance tests of specs b9zd part A and m585 part A for the binary, with a socket client (criteria 3 to 5, 7, 8, 11 to 17).
//! The recorded runs use the w51j fixtures, the live ones the stand-in firmware of spec yq50.

// Helpers in integration tests are not `#[test]` functions, so clippy.toml does not cover them.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::assert_is_empty,
    clippy::cast_precision_loss
)]

mod acceptance_2vw2;
mod acceptance_2vw2_b;
mod acceptance_2vw2_c;
mod acceptance_a9j7_bc;
mod acceptance_a9j7_tester;
mod acceptance_b9zd;
mod acceptance_ed3f;
mod acceptance_hzak;
mod acceptance_mr92a;
mod acceptance_mr92b_tester;
mod acceptance_s9ke;
mod acceptance_s9ke_b;
mod acceptance_s9ke_c_tester;
mod catalog_95sn;
mod catalog_mr92;
mod config_ed3f;
mod dependencies;
mod dose_qrdr;
mod edges_a9j7_bc;
mod hold_hzak;
mod homing_anjs;
mod idle_s9ke;
mod job_hzak;
mod laser_qrdr;
mod lifeline_s9ke;
mod lines_8s5x;
mod live;
mod live_hzak;
mod machine_tools_a9j7bc;
mod open_review_s9ke;
#[path = "../../../tests/support/port.rs"]
mod port;
mod probe_n030;
mod process;
#[path = "../../../tests/support/reap.rs"]
mod reap;
mod recorded;
mod refuse_ds2m;
mod rejection_95sn;
mod review_2vw2;
mod review_a9j7_bc;
mod save_setup_2vw2_c;
mod scenario_2vw2_c;
mod sender_2vw2;
mod sender_2vw2_nightly;
mod shutoff_anjs;
mod slow_client_107;
mod stock_m585;
mod support;
mod switch_s9ke_c;
mod table_edges_83b;
mod table_mr92b;
mod tester_2vw2_c_edges;
mod tester_2vw2_edges;
mod tester_2vw2_support;
mod tester_8s5x;
mod tester_95sn_b;
mod tester_anjs_a1;
mod tester_anjs_a2;
mod tester_hzak;
mod tester_hzak_c;
mod tester_s9ke_c_edges;
mod tool_change_zr2q;
mod tools_a9j7;
