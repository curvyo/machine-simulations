//! Acceptance tests of spec b9zd part B (criteria 18 to 26) and spec m585 part B (19 to 24): the scene logic under `MinimalPlugins`
//! with an in-process stream, no window and no GPU. Criterion numbers are in the test names.

// Helpers in integration tests are not `#[test]` functions, so clippy.toml does not cover them.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::float_cmp,
    clippy::assert_is_empty,
    clippy::similar_names,
    clippy::cast_precision_loss,
    clippy::cast_possible_truncation
)]

mod acceptance_a9j7_tester;
mod acceptance_b9zd;
mod acceptance_mr92a;
mod acceptance_mr92b_tester;
mod acceptance_s9ke;
mod acceptance_s9ke_b;
mod acceptance_s9ke_c_tester;
mod camera;
mod connection;
mod controls;
mod cutter_issue32;
mod dose_qrdr;
mod gcode_8s5x;
mod homing_anjs;
mod job_hzak;
mod job_ui_hzak;
mod laser_qrdr;
mod live_hzak;
mod machine_tools_a9j7bc;
mod probe_n030;
mod rack_zr2q_b;
mod readout;
#[path = "../../../tests/support/reap.rs"]
mod reap;
mod save_setup_2vw2;
mod scene;
mod screenshot;
mod sender_2vw2;
mod server_s9ke;
mod server_ui_s9ke;
mod setup_ed3f;
mod shutoff_anjs;
mod start_mr92;
mod start_s9ke;
mod start_s9ke_c;
mod start_ui_s9ke;
mod stock_issue33;
mod stock_m585;
mod support;
mod table_mr92b;
mod tester_8s5x;
mod tester_hzak;
mod tester_hzak_d;
mod tester_s9ke;
mod tester_s9ke_c_edges;
mod tester_s9ke_support;
mod tool_change_hzak;
mod tools_a9j7;
mod view_issue21;
mod visual_hzak;
