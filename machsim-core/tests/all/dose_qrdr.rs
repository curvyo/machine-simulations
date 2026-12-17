//! Spec qrdr parts C and D, core side (criteria 18 to 24, 26, 28, 29, 31 to 33). Expected values are written by hand
//! from the spec; the event files are recorded runs of the real simulator (`tests/fixtures/README.md`).

use machsim_core::config::{parse_machine, parse_material};
use machsim_core::dose::{CellLook, LaserRun, LaserSheet, LaserWarningKind, look};
use machsim_core::stock::{CellRect, StockBox};
use machsim_core::{ClockRate, FirmwareEvent, JPerMm2, Machine, Mm, SpindleS, parse_events};

use crate::support::fixture;

fn root(path: &str) -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join(path)
}

fn material_text(name: &str) -> (String, String) {
    let file = format!("config/materials/{name}.toml");
    let text = std::fs::read_to_string(root(&file)).unwrap();
    (file, text)
}

pub(crate) fn machine(stem: &str) -> Machine {
    let file = format!("config/machines/{stem}.toml");
    let text = std::fs::read_to_string(root(&file)).unwrap();
    parse_machine(&file, &text).unwrap().machine
}

pub(crate) fn sheet(material: &str) -> LaserSheet {
    let (file, text) = material_text(material);
    let material = parse_material(&file, &text).unwrap();
    LaserSheet::new(
        material.bounds,
        material.cell,
        material.laser.expect("the preset has [laser]"),
        &material.color,
    )
}

pub(crate) fn events(name: &str) -> Vec<FirmwareEvent> {
    parse_events(&fixture(name), ClockRate::GRBLHAL_SIM).unwrap()
}

pub fn run_of(name: &str, machine: &str, material: &str) -> LaserRun {
    let mut run = LaserRun::new(&machine_of(machine), Some(sheet(material))).unwrap();
    for event in &events(name) {
        run.apply(event);
    }
    run
}

fn machine_of(stem: &str) -> Machine {
    machine(stem)
}

fn config_error(name: &str) -> String {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/config");
    let text = std::fs::read_to_string(path.join(name)).unwrap();
    parse_material(name, &text).expect_err(name).to_string()
}

/// The dose (J/mm²) of the cell at column `i`, row `j`.
fn dose(run: &LaserRun, i: u32, j: u32) -> f64 {
    f64::from(run.map().unwrap().get(i, j)) / 1e6
}

/// The column of X and the row of Y on a 0.1 mm grid from 0 (the cell whose centre is nearest).
fn at(x: f64) -> u32 {
    (x / 0.1).floor() as u32
}

fn near(value: f64, wanted: f64, percent: f64, what: &str) {
    assert!(
        (value - wanted).abs() <= wanted.abs() * percent / 100.0,
        "{what}: {value} is not {wanted} within {percent} percent"
    );
}

// ---- criterion 18: the material file's [laser] ---------------------------------------------------------------------------

#[test]
fn c18_a_valid_laser_table_reads_into_the_materials_values() {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/config");
    let text = std::fs::read_to_string(path.join("material-laser-valid.toml")).unwrap();
    let laser = parse_material("material-laser-valid.toml", &text)
        .unwrap()
        .laser
        .unwrap();
    assert_eq!(laser.kerf, Mm(0.15));
    assert_eq!(laser.mark, JPerMm2(0.1));
    assert_eq!(laser.dark, JPerMm2(1.0));
    assert_eq!(laser.mark_color, "#3b2a1a");
    assert_eq!(laser.ablate, Some(JPerMm2(1.0)));
    assert_eq!(laser.depth_per_dose.map(|d| d.0), Some(0.15));
    // 100 x 100 x 3 mm at 0.1 mm is 1 000 000 cells, more than the heightmap's limit does not matter for a laser.
    let without = std::fs::read_to_string(path.join("material-without-laser.toml")).unwrap();
    assert!(parse_material("x", &without).unwrap().laser.is_none());
}

#[test]
fn c18_every_bad_laser_table_fails_with_one_line_naming_the_key() {
    for (file, key) in [
        ("material-laser-no-kerf.toml", "kerf"),
        ("material-laser-no-mark.toml", "mark"),
        ("material-laser-no-dark.toml", "dark"),
        ("material-laser-no-color.toml", "mark_color"),
        ("material-laser-dark-at-mark.toml", "dark"),
        ("material-laser-dark-below-mark.toml", "dark"),
        ("material-laser-ablate-alone.toml", "depth_per_dose"),
        ("material-laser-depth-alone.toml", "ablate"),
        ("material-laser-ablate-below-mark.toml", "ablate"),
        ("material-laser-kerf-0.toml", "kerf"),
        ("material-laser-kerf-3.toml", "kerf"),
        ("material-laser-bad-colour.toml", "mark_color"),
        ("material-laser-unknown-key.toml", "glow"),
        ("material-laser-negative-mark.toml", "mark"),
        ("material-laser-depth-too-big.toml", "depth_per_dose"),
    ] {
        let message = config_error(file);
        assert!(!message.contains('\n'), "{file}: {message}");
        assert!(message.starts_with(&format!("{file}:")), "{message}");
        assert!(message.contains(&format!("`{key}`")), "{file}: {message}");
    }
}

#[test]
fn c18_the_four_presets_hold_the_specs_table() {
    // name, sheet, kerf, mark, dark, ablate, depth per dose, colour, mark colour
    type Row = (
        &'static str,
        (f64, f64, f64),
        (f64, f64, f64),
        Option<(f64, f64)>,
        &'static str,
        &'static str,
    );
    let rows: [Row; 4] = [
        (
            "plywood-3mm",
            (300.0, 200.0, 3.0),
            (0.15, 0.1, 1.0),
            Some((1.0, 0.15)),
            "#d9b98c",
            "#3b2a1a",
        ),
        (
            "acrylic-3mm",
            (300.0, 200.0, 3.0),
            (0.2, 0.5, 2.0),
            Some((0.8, 0.16)),
            "#202020",
            "#e8e8e8",
        ),
        (
            "cardboard-2mm",
            (300.0, 200.0, 2.0),
            (0.2, 0.05, 0.5),
            Some((0.3, 0.5)),
            "#b08a5a",
            "#2a1d10",
        ),
        (
            "anodised-aluminium",
            (150.0, 100.0, 1.0),
            (0.08, 0.5, 2.0),
            None,
            "#1d1d1f",
            "#f2f2f2",
        ),
    ];
    for (name, size, (kerf, mark, dark), removal, colour, mark_colour) in rows {
        let (file, text) = material_text(name);
        let material = parse_material(&file, &text).unwrap();
        let laser = material.laser.unwrap();
        let b = material.bounds;
        assert_eq!(
            (b.x1.0 - b.x0.0, b.y1.0 - b.y0.0, b.top_z.0 - b.bottom_z.0),
            size,
            "{name}"
        );
        assert_eq!(
            (laser.kerf.0, laser.mark.0, laser.dark.0),
            (kerf, mark, dark),
            "{name}"
        );
        assert_eq!(
            laser
                .ablate
                .zip(laser.depth_per_dose)
                .map(|(a, d)| (a.0, d.0)),
            removal,
            "{name}"
        );
        assert_eq!(
            (material.color.as_str(), laser.mark_color.as_str()),
            (colour, mark_colour),
            "{name}"
        );
        assert_eq!(material.cell, Mm(0.1), "{name}");
    }
}

// ---- criteria 19 and 20: one line, two passes ----------------------------------------------------------------------------

#[test]
fn c19_a_line_at_5_mm_per_s_gives_13_33_j_per_mm2_on_its_row_and_half_of_it_beside() {
    let run = run_of("laser-line.events.txt.gz", "diode-laser-10w", "plywood-3mm");
    let row = at(10.0);
    // Cells with centres X 10 to 50: columns 100 to 499.
    for i in 100..500 {
        near(dose(&run, i, row), 13.333, 1.0, &format!("cell {i}"));
    }
    for i in (100..500).step_by(37) {
        let beside = dose(&run, i, row - 1) + dose(&run, i, row + 1);
        near(beside, 13.333 / 2.0, 2.0, &format!("beside {i}"));
    }
    let sheet = sheet("plywood-3mm");
    let middle = JPerMm2(dose(&run, 300, row));
    near(sheet.laser().depth(middle).0, 1.85, 0.6, "depth");
    // Nothing along the line is cut through (M3 over-burns the first half millimetre while the head is slow: criterion 21).
    let cut = sheet.cut_dose().unwrap().0;
    for i in 100..500 {
        assert!(
            dose(&run, i, row) < cut
                && dose(&run, i, row - 1) < cut
                && dose(&run, i, row + 1) < cut,
            "cell {i}"
        );
    }
}

#[test]
fn c19_a_second_pass_opens_the_row_and_leaves_its_neighbours() {
    let run = run_of(
        "laser-line-2pass.events.txt.gz",
        "diode-laser-10w",
        "plywood-3mm",
    );
    let row = at(10.0);
    let sheet = sheet("plywood-3mm");
    let cut_dose = sheet.cut_dose().unwrap().0;
    for i in (110..490).step_by(7) {
        assert!(
            dose(&run, i, row) >= cut_dose,
            "cell {i} is cut through: {}",
            dose(&run, i, row)
        );
        assert!(
            dose(&run, i, row - 1) < cut_dose && dose(&run, i, row + 1) < cut_dose,
            "neighbours of {i}"
        );
    }
    let area = run.map().unwrap().cut_area();
    // 40 mm of 0.1 mm wide row, give or take the ends: more than 30 mm², less than 60 mm².
    assert!((3.0..6.0).contains(&area), "{area} mm2 cut");
}

#[test]
fn c20_the_sum_of_dose_times_cell_area_is_the_energy_the_meter_counts() {
    for name in [
        "laser-line",
        "laser-line-2pass",
        "laser-line-m4",
        "laser-power-grid",
    ] {
        let machine = if name == "laser-power-grid" {
            "diode-laser-curve"
        } else {
            "diode-laser-10w"
        };
        let run = run_of(&format!("{name}.events.txt.gz"), machine, "plywood-3mm");
        let map = run.map().unwrap();
        let cell = map.cell().0;
        let sum: f64 = map
            .values()
            .iter()
            .map(|v| f64::from(*v) / 1e6)
            .sum::<f64>()
            * cell
            * cell;
        let meter = run.meter();
        near(sum, meter.energy_j.0, 0.5, name);
        assert!(meter.energy_j.0 > 1.0, "{name}: {}", meter.energy_j.0);
    }
}

// ---- criterion 21: M3 against M4 at a line's start --------------------------------------------------------------------------

#[test]
fn c21_m3_over_burns_the_start_and_m4_scales_power_with_speed() {
    let row = at(10.0);
    // 0.5 mm after the start (X 5): column 55; the middle: column 300.
    let m3 = run_of("laser-line.events.txt.gz", "diode-laser-10w", "plywood-3mm");
    let (start, middle) = (dose(&m3, 55, row), dose(&m3, 300, row));
    assert!(start >= middle * 1.2, "M3: {start} against {middle}");
    let m4 = run_of(
        "laser-line-m4.events.txt.gz",
        "diode-laser-10w",
        "plywood-3mm",
    );
    let (start, middle) = (dose(&m4, 55, row), dose(&m4, 300, row));
    near(start, middle, 10.0, "M4 start");
}

// ---- criterion 22: a raster -------------------------------------------------------------------------------------------------

#[test]
fn c22_a_raster_at_pitch_0_1_gives_1_j_per_mm2_and_is_drawn_dark() {
    let run = run_of(
        "laser-raster.events.txt.gz",
        "diode-laser-10w",
        "plywood-3mm",
    );
    let sheet = sheet("plywood-3mm");
    let (mut min, mut max) = (f64::MAX, 0.0_f64);
    for j in at(22.0)..at(28.0) {
        for i in at(25.0)..at(35.0) {
            let d = dose(&run, i, j);
            near(d, 1.0, 5.0, &format!("cell {i},{j}"));
            min = min.min(d);
            max = max.max(d);
            // 90 percent of the way from the material's colour to the mark colour.
            let CellLook::Surface(rgb) = look(&sheet, run.map().unwrap().get(i, j)) else {
                panic!("a hole at {i},{j}");
            };
            let (base, mark) = ([0xd9, 0xb9, 0x8c], [0x3b, 0x2a, 0x1a]);
            for c in 0..3 {
                let share = (f64::from(rgb[c]) - f64::from(base[c]))
                    / (f64::from(mark[c]) - f64::from(base[c]));
                assert!(share >= 0.9, "cell {i},{j} channel {c}: {share}");
            }
        }
    }
    println!("raster dose {min} to {max} J/mm2");
}

// ---- criterion 23: the colour function --------------------------------------------------------------------------------------

#[test]
fn c23_the_colour_is_the_material_a_blend_and_the_mark_colour_and_a_hole_when_cut_through() {
    let sheet = sheet("plywood-3mm");
    let ujmm2 = |j: f64| (j * 1e6).round() as u32;
    // Below mark (0.1 J/mm2): the material's colour #d9b98c.
    assert_eq!(
        look(&sheet, ujmm2(0.0)),
        CellLook::Surface([0xd9, 0xb9, 0x8c])
    );
    assert_eq!(
        look(&sheet, ujmm2(0.05)),
        CellLook::Surface([0xd9, 0xb9, 0x8c])
    );
    assert_eq!(
        look(&sheet, ujmm2(0.1)),
        CellLook::Surface([0xd9, 0xb9, 0x8c])
    );
    // Half way between mark and dark (0.55): the middle of #d9b98c and #3b2a1a.
    assert_eq!(
        look(&sheet, ujmm2(0.55)),
        CellLook::Surface([0x8a, 0x71, 0x53])
    );
    // From dark (1.0) on, up to the cut-through dose (21 J/mm2): the mark colour.
    assert_eq!(
        look(&sheet, ujmm2(1.0)),
        CellLook::Surface([0x3b, 0x2a, 0x1a])
    );
    assert_eq!(
        look(&sheet, ujmm2(20.9)),
        CellLook::Surface([0x3b, 0x2a, 0x1a])
    );
    assert_eq!(look(&sheet, ujmm2(21.0)), CellLook::Hole);
    assert_eq!(look(&sheet, ujmm2(100.0)), CellLook::Hole);
}

// ---- criterion 24: the aluminium is only marked ---------------------------------------------------------------------------------

#[test]
fn c24_anodised_aluminium_never_has_a_depth_nor_a_hole() {
    let sheet = sheet("anodised-aluminium");
    assert!(sheet.cut_dose().is_none());
    for dose in [0.0, 0.5, 2.0, 50.0, 4000.0] {
        assert_eq!(sheet.laser().depth(JPerMm2(dose)), Mm(0.0));
    }
    assert!(matches!(look(&sheet, u32::MAX), CellLook::Surface(_)));
    let mut run = LaserRun::new(&machine("diode-laser-10w"), Some(sheet)).unwrap();
    for event in &events("laser-line-2pass.events.txt.gz") {
        run.apply(event);
    }
    assert!(run.map().unwrap().cut_area().abs() < f64::EPSILON);
}

// ---- criterion 26: the power meter ---------------------------------------------------------------------------------------------

#[test]
fn c26_the_meter_lists_the_five_s_values_with_their_watts_and_counted_time() {
    let events = events("laser-power-grid.events.txt.gz");
    let run = run_of(
        "laser-power-grid.events.txt.gz",
        "diode-laser-curve",
        "plywood-3mm",
    );
    let meter = run.meter();
    let s: Vec<SpindleS> = meter.by_s.iter().map(|row| row.s).collect();
    assert_eq!(s, [100, 250, 500, 750, 1000].map(SpindleS::whole));
    let watts: Vec<f64> = meter
        .by_s
        .iter()
        .map(|row| (row.watts.0 * 1000.0).round() / 1000.0)
        .collect();
    assert_eq!(watts, [0.5, 2.563, 6.0, 8.0, 10.0]);
    // Each time is that from the `Q` that starts the line to the `Q 0.000` that ends it.
    let q: Vec<(u64, u32)> = events
        .iter()
        .filter_map(|e| match e {
            FirmwareEvent::Power { at, s, .. } => Some((at.0, s.0)),
            _ => None,
        })
        .collect();
    for (row, pair) in meter.by_s.iter().zip(q.chunks(2)) {
        assert_eq!(pair[1].1, 0, "a Q 0.000 ends the line");
        assert_eq!(row.time_ns.0, pair[1].0 - pair[0].0, "S {}", row.s);
        assert!(
            (1.9e9..2.3e9).contains(&(row.time_ns.0 as f64)),
            "about 2 s: {}",
            row.time_ns.0
        );
    }
    let energy: f64 = meter
        .by_s
        .iter()
        .map(|row| row.watts.0 * row.time_ns.0 as f64 / 1e9)
        .sum();
    assert!((meter.energy_j.0 - energy).abs() < 1e-9);
    assert_eq!(
        meter.beam_ns.0,
        meter.by_s.iter().map(|row| row.time_ns.0).sum::<u64>()
    );
}

// ---- criterion 28: the cell in use and the cost -----------------------------------------------------------------------------------

fn bounds(x: f64, y: f64) -> StockBox {
    StockBox {
        x0: Mm(0.0),
        y0: Mm(0.0),
        x1: Mm(x),
        y1: Mm(y),
        top_z: Mm(0.0),
        bottom_z: Mm(-3.0),
    }
}

#[test]
fn c28_a_400_by_400_sheet_keeps_0_1_and_a_450_by_400_sheet_gets_0_15() {
    let laser = |name: &str| sheet(name).laser().clone();
    let small = LaserSheet::new(
        bounds(400.0, 400.0),
        Mm(0.1),
        laser("plywood-3mm"),
        "#d9b98c",
    );
    assert_eq!(small.cell(), Mm(0.1));
    assert_eq!(small.counts(), (4000, 4000));
    let big = LaserSheet::new(
        bounds(450.0, 400.0),
        Mm(0.1),
        laser("anodised-aluminium"),
        "#1d1d1f",
    );
    assert!((big.cell().0 - 0.15).abs() < 1e-9, "{:?}", big.cell());
    assert!(
        big.cell_coarser_than_kerf(),
        "0.15 mm above the aluminium's 0.08"
    );
    let wood = LaserSheet::new(
        bounds(450.0, 400.0),
        Mm(0.1),
        laser("plywood-3mm"),
        "#d9b98c",
    );
    assert!((wood.cell().0 - 0.15).abs() < 1e-9);
    assert!(
        !wood.cell_coarser_than_kerf(),
        "0.15 mm is not above the plywood's 0.15"
    );
}

#[test]
fn c28_the_dose_processing_of_the_raster_takes_at_most_2_s_of_cpu_time() {
    let events = events("laser-raster.events.txt.gz");
    let mut run = LaserRun::new(&machine("diode-laser-10w"), Some(sheet("plywood-3mm"))).unwrap();
    let start = thread_cpu();
    for event in &events {
        run.apply(event);
    }
    let spent = thread_cpu() - start;
    println!(
        "dose of the raster: {} events in {spent:?} of CPU time",
        events.len()
    );
    assert!(spent.as_secs_f64() <= 2.0, "{spent:?}");
}

/// CPU time of the calling thread: the first field of `/proc/thread-self/schedstat` (ns, Linux).
fn thread_cpu() -> std::time::Duration {
    let text = std::fs::read_to_string("/proc/thread-self/schedstat").unwrap();
    std::time::Duration::from_nanos(text.split_whitespace().next().unwrap().parse().unwrap())
}

// ---- criterion 29: framing --------------------------------------------------------------------------------------------------

#[test]
fn c29_the_frames_leave_no_mark_and_the_boxes_nest() {
    let run = run_of(
        "laser-frame.events.txt.gz",
        "diode-laser-10w",
        "plywood-3mm",
    );
    let map = run.map().unwrap();
    let mark = 100_000;
    let raster = CellRect {
        i0: 195,
        j0: 195,
        w: 215,
        h: 110,
    };
    for j in 0..map.ny() {
        for i in (0..map.nx()).step_by(1) {
            let inside = i >= raster.i0
                && i < raster.i0 + raster.w
                && j >= raster.j0
                && j < raster.j0 + raster.h;
            if !inside && map.get(i, j) >= mark {
                panic!(
                    "cell {i},{j} has {} uJ/mm2 outside the raster",
                    map.get(i, j)
                );
            }
        }
    }
    // The S10 frame at 50 mm/s gives 0.013 J/mm2 on its sides.
    near(
        dose(&run, 1300, 0) + dose(&run, 1300, 1),
        0.0133,
        40.0,
        "frame side",
    );
    let meter = run.meter();
    let (travel, marked) = (meter.travel.unwrap(), meter.marked.unwrap());
    let close = |value: f64, wanted: f64| {
        assert!((value - wanted).abs() < 0.001, "{value} is not {wanted}")
    };
    close(travel.x0.0, 0.0);
    close(travel.y0.0, 0.0);
    close(travel.x1.0, 260.0);
    close(travel.y1.0, 180.0);
    let cell = 0.1;
    assert!(
        (marked.x0.0 - 20.0).abs() <= cell + 0.2 && (marked.x1.0 - 40.0).abs() <= cell + 0.2,
        "{marked:?}"
    );
    assert!(
        (marked.y0.0 - 20.0).abs() <= cell + 0.2 && (marked.y1.0 - 30.1).abs() <= cell + 0.2,
        "{marked:?}"
    );
    assert!(
        travel.x0.0 <= marked.x0.0
            && travel.y0.0 <= marked.y0.0
            && travel.x1.0 >= marked.x1.0
            && travel.y1.0 >= marked.y1.0
    );
}

// ---- criteria 31 to 33: warnings --------------------------------------------------------------------------------------------------

fn warnings(
    name: &str,
    machine_name: &str,
    material: &str,
) -> Vec<(LaserWarningKind, f64, f64, Option<SpindleS>)> {
    run_of(name, machine_name, material)
        .warnings()
        .iter()
        .map(|w| (w.kind, w.x.0, w.y.0, w.s))
        .collect()
}

fn still_warnings(name: &str) -> Vec<(LaserWarningKind, f64, f64, Option<SpindleS>)> {
    let mut found = warnings(name, "diode-laser-10w", "plywood-3mm");
    found.retain(|w| w.0 == LaserWarningKind::BeamOnStill);
    found
}

#[test]
fn c31_an_s_on_a_line_of_its_own_while_g1_is_modal_burns_a_spot() {
    let found = still_warnings("laser-still.events.txt.gz");
    assert_eq!(found.len(), 1, "{found:?}");
    let (kind, x, y, s) = found[0];
    assert_eq!(kind, LaserWarningKind::BeamOnStill);
    assert_eq!(s, Some(SpindleS::whole(300)));
    assert!((x - 1.0).abs() < 0.01 && y.abs() < 0.01, "at X{x} Y{y}");
}

#[test]
fn c31_a_lit_motion_that_ends_before_the_m5_warns() {
    let found = still_warnings("laser-dwell.events.txt.gz");
    assert_eq!(found.len(), 1, "{found:?}");
    assert_eq!(found[0].0, LaserWarningKind::BeamOnStill);
    assert_eq!(found[0].3, Some(SpindleS::whole(500)));
}

#[test]
fn c31_the_programs_of_criteria_19_22_and_26_give_no_beam_on_still() {
    for (name, machine) in [
        ("laser-line", "diode-laser-10w"),
        ("laser-line-2pass", "diode-laser-10w"),
        ("laser-raster", "diode-laser-10w"),
        ("laser-power-grid", "diode-laser-curve"),
        ("laser-frame", "diode-laser-10w"),
    ] {
        let found = warnings(&format!("{name}.events.txt.gz"), machine, "plywood-3mm");
        assert!(
            found.iter().all(|w| w.0 != LaserWarningKind::BeamOnStill),
            "{name}: {found:?}"
        );
    }
}

#[test]
fn c32_a_lit_line_beyond_the_sheet_warns_once_with_the_first_position() {
    let found = warnings(
        "laser-outside.events.txt.gz",
        "diode-laser-10w",
        "plywood-3mm",
    );
    let outside: Vec<_> = found
        .iter()
        .filter(|w| w.0 == LaserWarningKind::BeamOutsideSheet)
        .collect();
    assert_eq!(outside.len(), 1, "{found:?}");
    assert!((outside[0].2 - 205.0).abs() < 0.01, "Y {}", outside[0].2);
    assert!(
        outside[0].1 >= 10.0 && outside[0].1 < 10.5,
        "X {}",
        outside[0].1
    );
}

#[test]
fn c32_two_passes_without_m8_warn_about_air_once_and_with_m8_not() {
    let found = warnings(
        "laser-line-2pass.events.txt.gz",
        "diode-laser-10w",
        "plywood-3mm",
    );
    let air: Vec<_> = found
        .iter()
        .filter(|w| w.0 == LaserWarningKind::CutWithoutAir)
        .collect();
    assert_eq!(air.len(), 1, "{found:?}");
    // With M8 first (a `C 1 0` event before the motion) none.
    let mut run = LaserRun::new(&machine("diode-laser-10w"), Some(sheet("plywood-3mm"))).unwrap();
    let mut with_air = events("laser-line-2pass.events.txt.gz");
    let first_step = with_air
        .iter()
        .position(|e| matches!(e, FirmwareEvent::Step { .. }))
        .unwrap();
    with_air.insert(
        first_step,
        FirmwareEvent::Coolant {
            at: machsim_core::Ns(0),
            flood: true,
            mist: false,
        },
    );
    for event in &with_air {
        run.apply(event);
    }
    assert!(
        run.warnings()
            .iter()
            .all(|w| w.kind != LaserWarningKind::CutWithoutAir)
    );
}

#[test]
fn c33_two_runs_of_the_same_events_give_the_same_warnings_and_dose() {
    let a = run_of(
        "laser-line-2pass.events.txt.gz",
        "diode-laser-10w",
        "plywood-3mm",
    );
    let b = run_of(
        "laser-line-2pass.events.txt.gz",
        "diode-laser-10w",
        "plywood-3mm",
    );
    assert_eq!(a.warnings(), b.warnings());
    assert_eq!(a.map().unwrap().values(), b.map().unwrap().values());
    assert_eq!(a.meter(), b.meter());
}
