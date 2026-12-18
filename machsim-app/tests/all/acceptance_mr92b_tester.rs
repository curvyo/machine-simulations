//! Tester's black-box acceptance tests of spec mr92 part B, criteria 22 and 23 (the travel box's dashed part and its
//! label), written from the spec before reading the implementation. The pure functions `travel_edges` and
//! `travel_label` are the seams; the headless scene check of criterion 21 is not written here.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use bevy::math::Vec3;
use machsim_app::travel_box::{EdgeSegment, travel_edges, travel_label};

/// VF1: travel X 0..560, Y 0..910, Z -145..0; its table top at the lowest Z (-145).
const VF1_MIN: Vec3 = Vec3::new(0.0, 0.0, -145.0);
const VF1_MAX: Vec3 = Vec3::new(560.0, 910.0, 0.0);

/// The built-in machine: travel X 0..300, Y 0..200, Z -100..0; its table top at -20.
const BUILTIN_MIN: Vec3 = Vec3::new(0.0, 0.0, -100.0);
const BUILTIN_MAX: Vec3 = Vec3::new(300.0, 200.0, 0.0);

fn dashed(edges: &[EdgeSegment]) -> Vec<&EdgeSegment> {
    edges.iter().filter(|e| e.below_table).collect()
}

// Criterion 22

#[test]
fn c22_vf1_with_its_table_top_at_the_travel_minimum_has_no_dashed_edge() {
    let edges = travel_edges(VF1_MIN, VF1_MAX, Some(-145.0));
    assert!(dashed(&edges).is_empty(), "{:?}", dashed(&edges));
    assert!(!edges.is_empty());
}

#[test]
fn c22_builtin_machine_edges_below_minus_20_are_dashed_and_those_above_are_solid() {
    let edges = travel_edges(BUILTIN_MIN, BUILTIN_MAX, Some(-20.0));
    let below = dashed(&edges);
    assert!(
        !below.is_empty(),
        "the 80 mm below the table must show dashed"
    );
    for edge in &below {
        assert!(
            edge.from.z <= -20.0 + 1e-3 && edge.to.z <= -20.0 + 1e-3,
            "dashed piece above the table: {edge:?}"
        );
    }
    for edge in edges.iter().filter(|e| !e.below_table) {
        assert!(
            edge.from.z >= -20.0 - 1e-3 && edge.to.z >= -20.0 - 1e-3,
            "solid piece below the table: {edge:?}"
        );
    }
}

#[test]
fn c22_edge_a_laser_without_a_table_top_has_nothing_below() {
    let edges = travel_edges(Vec3::new(0.0, 0.0, 0.0), Vec3::new(400.0, 400.0, 0.0), None);
    assert!(dashed(&edges).is_empty());
}

#[test]
fn c22_edge_twelve_edges_of_the_box_are_drawn_when_the_table_is_at_the_bottom() {
    // The vertical edges of the box that cross the table top are split there; a box wholly above it is not split.
    let edges = travel_edges(BUILTIN_MIN, BUILTIN_MAX, Some(-20.0));
    let total: f32 = edges.iter().map(|e| (e.to - e.from).length()).sum();
    let expected = 4.0 * 300.0 + 4.0 * 200.0 + 4.0 * 100.0;
    assert!(
        (total - expected).abs() < 1e-2,
        "total length {total} expected {expected}"
    );
}

// Criterion 23

#[test]
fn c23_vf1_label_reads_travel_560_by_910_by_145() {
    assert_eq!(
        travel_label(VF1_MIN, VF1_MAX, Some(-145.0), true),
        "Travel 560 × 910 × 145 mm"
    );
}

#[test]
fn c23_builtin_label_says_80_below_the_table() {
    assert_eq!(
        travel_label(BUILTIN_MIN, BUILTIN_MAX, Some(-20.0), true),
        "Travel 300 × 200 × 100 mm · 80 below the table"
    );
}

#[test]
fn c23_diode_laser_label_has_no_z() {
    let min = Vec3::new(0.0, 0.0, 0.0);
    let max = Vec3::new(400.0, 400.0, 0.0);
    assert_eq!(travel_label(min, max, None, false), "Travel 400 × 400 mm");
}

#[test]
fn c23_nomad_label_drops_trailing_zeros_and_keeps_one_decimal() {
    let min = Vec3::new(0.0, 0.0, -76.2);
    let max = Vec3::new(203.2, 203.2, 0.0);
    assert_eq!(
        travel_label(min, max, Some(-76.2), true),
        "Travel 203.2 × 203.2 × 76.2 mm"
    );
}

#[test]
fn c23_edge_a_whole_number_travel_has_no_decimal_point() {
    let min = Vec3::new(0.0, 0.0, -100.0);
    let max = Vec3::new(300.0, 200.0, 0.0);
    assert_eq!(
        travel_label(min, max, Some(-100.0), true),
        "Travel 300 × 200 × 100 mm"
    );
}

#[test]
fn c23_edge_a_travel_wholly_above_the_table_top_has_no_below_part() {
    // Table top at the travel minimum: nothing of the travel lies under it, so no " · d below the table" suffix.
    assert!(!travel_label(VF1_MIN, VF1_MAX, Some(-145.0), true).contains("below"));
}
