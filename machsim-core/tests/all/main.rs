//! Acceptance tests of specs w51j, b9zd and m585 (`specs/`), one module per topic.
//! Criterion numbers in the test names refer to that spec; expected values are written by hand
//! from the spike's transcripts, never computed by the code under test.

// Helpers in integration tests are not `#[test]` functions, so clippy.toml does not cover them.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::assert_is_empty,
    clippy::cast_precision_loss,
    clippy::cast_lossless,
    clippy::needless_pass_by_value,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    clippy::cast_possible_wrap,
    clippy::float_cmp,
    clippy::many_single_char_names,
    clippy::too_many_lines
)]

mod acceptance_2vw2_c;
mod acceptance_a9j7_bc;
mod acceptance_a9j7_tester;
mod acceptance_b9zd;
mod acceptance_ed3f;
mod acceptance_m585;
mod acceptance_mr92a;
mod acceptance_mr92b_tester;
mod acceptance_n030;
mod acceptance_w51j;
mod alarm_kthx;
mod catalog_95sn;
mod catalog_mr92;
mod changer_ed3f;
mod config_ed3f;
mod config_n030;
mod cut_m585;
mod dependencies;
mod dose_qrdr;
mod dump_dose_qrdr;
mod dump_kthx;
mod event_file_cut_112;
mod fixtures;
mod golden_m585;
mod idle_marker;
mod job_hzak;
mod laser_qrdr;
mod lines_8s5x;
mod live_grblhal;
mod live_setup_hzak;
mod machine;
mod machine_tools_a9j7bc;
mod macro_zr2q_b;
mod messages_zr2q_a3;
mod parse;
mod playback;
mod playback_dose_qrdr;
mod playback_m585;
mod points_kthx_d;
mod probe_n030;
mod review_95sn;
mod review_anjs_a1;
mod review_zr2q_b;
mod scenario_2vw2;
mod scenario_anjs_b;
mod scenario_kthx;
mod scenario_kthx_b;
mod scenario_kthx_d;
mod scenario_zr2q_a2;
mod scripts_95sn;
mod shutoff_anjs;
mod slip_ds2m;
mod slip_ds2m_fixtures;
mod stock;
mod stock_issue33;
mod stream;
mod stream_2vw2;
mod stream_95sn;
mod stream_ed3f;
mod stream_hzak;
mod stream_n030;
mod stream_s9ke;
mod support;
mod switches_anjs;
mod table_edge_83b;
mod table_mr92b;
mod tester_8s5x;
mod tester_95sn_a;
mod tester_95sn_edges;
mod tester_95sn_scripts;
mod tester_anjs_a1;
mod tester_anjs_a2;
mod tester_anjs_b;
mod tester_hzak;
mod tester_kthx_a;
mod tester_qrdr_cd;
mod tester_qrdr_parse;
mod tool_change_hzak;
mod tool_change_zr2q;
mod tool_change_zr2q_a2;
mod tool_length_n030;
mod tools_a9j7;
mod units;
