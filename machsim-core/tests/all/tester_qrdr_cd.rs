//! Tester's black-box acceptance tests of spec qrdr Parts C and D that `machsim-core` can see: the dose map, the colour
//! function, the meter, the warnings and the edge cases of the brief. Runs are the recorded event files of `tests/fixtures/`
//! and a few synthetic event texts; expected values are the spec's numbers, never the code's. Criteria that need the
//! app, the dump or the real simulator are in `machsim-ctl/tests/tester_qrdr_cd.rs` or are named as uncovered there.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::too_many_lines,
    clippy::float_cmp,
    clippy::cast_precision_loss,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    clippy::cast_lossless,
    clippy::needless_pass_by_value,
    clippy::many_single_char_names,
    clippy::similar_names,
    clippy::uninlined_format_args
)]

use std::fmt::Write as _;
use std::fs;
use std::io::Read;
use std::path::Path;
use std::time::Duration;

use machsim_core::dose::{CellLook, LaserRun, LaserSheet, LaserWarningKind, look};
use machsim_core::stock::StockBox;
use machsim_core::{
    AxisConfig, ClockRate, CurvePoint, FirmwareEvent, JPerMm2, LaserSpec, Machine, MaterialLaser,
    Mm, MmPerJPerMm2, SScale, SpindleS, StepsPerMm, Watts, parse_event_file,
};

// ---- helpers ------------------------------------------------------------------------------------------------------------

fn fixture_text(name: &str) -> String {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../tests/fixtures")
        .join(name);
    if Path::new(name)
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("gz"))
    {
        let file = fs::File::open(&path).unwrap();
        let mut text = String::new();
        flate2::read::GzDecoder::new(file)
            .read_to_string(&mut text)
            .unwrap();
        text
    } else {
        fs::read_to_string(&path).unwrap()
    }
}

fn events_of_text(text: &str) -> Vec<FirmwareEvent> {
    parse_event_file(text, ClockRate::GRBLHAL_SIM)
        .unwrap()
        .events
}

fn events(name: &str) -> Vec<FirmwareEvent> {
    events_of_text(&fixture_text(name))
}

/// The 10 W diode of `config/machines/diode-laser-10w.toml`: X and Y 0..400 at 250 steps/mm, no Z, linear to S 1000,
/// air assist on M8.
fn diode(curve: Option<Vec<CurvePoint>>) -> Machine {
    let axis = AxisConfig {
        steps_per_mm: StepsPerMm(250.0),
        travel_min: Mm(0.0),
        travel_max: Mm(400.0),
    };
    Machine::new("diode-laser-10w", vec![axis, axis])
        .unwrap()
        .with_laser(LaserSpec {
            power_w: Watts(10.0),
            s_max: SScale(1000.0),
            curve,
            air_assist: true,
            s_max_assumed: false,
            air_assist_assumed: false,
        })
}

fn curve_diode() -> Machine {
    diode(Some(vec![
        CurvePoint {
            s: SScale(0.0),
            w: Watts(0.0),
        },
        CurvePoint {
            s: SScale(100.0),
            w: Watts(0.5),
        },
        CurvePoint {
            s: SScale(500.0),
            w: Watts(6.0),
        },
        CurvePoint {
            s: SScale(1000.0),
            w: Watts(10.0),
        },
    ]))
}

/// `config/materials/plywood-3mm.toml`: 300 x 200 x 3 mm, cell 0.1, kerf 0.15, mark 0.1, dark 1.0, removed from 1.0 at 0.15
/// mm per J/mm², colour `#d9b98c`, mark colour `#3b2a1a`. Cut dose = 1 + 3 / 0.15 = 21 J/mm².
fn plywood() -> LaserSheet {
    plywood_with_cell(0.1)
}

fn plywood_with_cell(asked: f64) -> LaserSheet {
    LaserSheet::new(
        StockBox {
            x0: Mm(0.0),
            y0: Mm(0.0),
            x1: Mm(300.0),
            y1: Mm(200.0),
            top_z: Mm(0.0),
            bottom_z: Mm(-3.0),
        },
        Mm(asked),
        MaterialLaser {
            kerf: Mm(0.15),
            mark: JPerMm2(0.1),
            dark: JPerMm2(1.0),
            mark_color: "#3b2a1a".to_owned(),
            ablate: Some(JPerMm2(1.0)),
            depth_per_dose: Some(MmPerJPerMm2(0.15)),
        },
        "#d9b98c",
    )
}

/// `config/materials/anodised-aluminium.toml`: marking only, no removal, kerf 0.08, colour `#1d1d1f`, mark `#f2f2f2`.
fn anodised(x1: f64, y1: f64) -> LaserSheet {
    LaserSheet::new(
        StockBox {
            x0: Mm(0.0),
            y0: Mm(0.0),
            x1: Mm(x1),
            y1: Mm(y1),
            top_z: Mm(0.0),
            bottom_z: Mm(-1.0),
        },
        Mm(0.1),
        MaterialLaser {
            kerf: Mm(0.08),
            mark: JPerMm2(0.5),
            dark: JPerMm2(2.0),
            mark_color: "#f2f2f2".to_owned(),
            ablate: None,
            depth_per_dose: None,
        },
        "#1d1d1f",
    )
}

fn run_over(machine: &Machine, sheet: LaserSheet, events: &[FirmwareEvent]) -> LaserRun {
    let mut run =
        LaserRun::new(machine, Some(sheet)).expect("a laser machine with a sheet has a dose run");
    for event in events {
        run.apply(event);
    }
    run
}

fn dose_at(run: &LaserRun, i: u32, j: u32) -> u32 {
    run.map().expect("the run has a map").get(i, j)
}

/// Thread CPU time read from `/proc/thread-self/stat` (utime + stime; the clock is 100 Hz on Linux).
fn thread_cpu() -> Duration {
    let text = fs::read_to_string("/proc/thread-self/stat").unwrap();
    let rest = &text[text.rfind(')').unwrap() + 2..];
    let fields: Vec<&str> = rest.split_whitespace().collect();
    let ticks = fields[11].parse::<u64>().unwrap() + fields[12].parse::<u64>().unwrap();
    Duration::from_millis(ticks * 10)
}

/// `count` X steps (or Y, with `bits`) every `spacing` ticks from `start`, `dir` 1 for negative, as `S` lines.
fn steps_text(out: &mut String, start: u64, spacing: u64, count: u32, bits: u8, dir: u8) -> u64 {
    let mut at = start;
    for _ in 0..count {
        writeln!(out, "{at} S {bits} {dir}").unwrap();
        at += spacing;
    }
    at
}

fn colour_channels(text: &str) -> [i32; 3] {
    let channel = |at: usize| i32::from_str_radix(&text[at..at + 2], 16).unwrap();
    [channel(1), channel(3), channel(5)]
}

fn sum_energy_j(run: &LaserRun, cell: f64) -> f64 {
    let map = run.map().unwrap();
    map.values()
        .iter()
        .map(|v| f64::from(*v) * 1e-6)
        .sum::<f64>()
        * cell
        * cell
}

// ---- criterion 19: the dose of one line and of two passes ---------------------------------------------------------------

#[test]
fn c19_one_pass_gives_13_33_j_per_mm2_on_the_centre_row_within_one_percent() {
    let run = run_over(&diode(None), plywood(), &events("laser-line.events.txt.gz"));
    for i in 100..500 {
        let v = f64::from(dose_at(&run, i, 100));
        assert!(
            (v - 13_333_333.0).abs() <= 0.01 * 13_333_333.0,
            "cell ({i}, 100) dose {v} µJ/mm² is not 13.33 J/mm² within 1 %"
        );
    }
}

#[test]
fn c19_the_neighbour_rows_together_get_half_within_two_percent() {
    let run = run_over(&diode(None), plywood(), &events("laser-line.events.txt.gz"));
    for i in 100..500 {
        let both = f64::from(dose_at(&run, i, 99)) + f64::from(dose_at(&run, i, 101));
        assert!(
            (both - 6_666_667.0).abs() <= 0.02 * 6_666_667.0,
            "cell column {i}: rows 99 and 101 together {both} µJ/mm², expected half the centre within 2 %"
        );
    }
}

#[test]
fn c19_the_centre_row_depth_is_1_85_mm_and_nothing_is_cut_through() {
    let run = run_over(&diode(None), plywood(), &events("laser-line.events.txt.gz"));
    let sheet = run.sheet().unwrap();
    for i in 100..500 {
        let v = dose_at(&run, i, 100);
        let depth = sheet.laser().depth(JPerMm2(f64::from(v) / 1e6)).0;
        assert!(
            (depth - 1.85).abs() <= 0.01,
            "cell ({i}, 100) depth {depth} mm, expected 1.85"
        );
    }
    // Criterion 19 scopes "nothing is cut through" to X 10..50: the M3 start over-burns the first 0.5 mm (spec deviation).
    for j in 99..=101 {
        for i in 100..500 {
            assert!(
                dose_at(&run, i, j) < 21_000_000,
                "cell ({i}, {j}) reaches the cut dose of 21 J/mm² after one pass"
            );
        }
    }
}

#[test]
fn c19_a_second_pass_cuts_the_centre_row_and_not_its_neighbours() {
    let run = run_over(
        &diode(None),
        plywood(),
        &events("laser-line-2pass.events.txt.gz"),
    );
    let sheet = run.sheet().unwrap();
    for i in 100..500 {
        assert_eq!(
            look(sheet, dose_at(&run, i, 100)),
            CellLook::Hole,
            "centre cell {i} must be a hole"
        );
        assert_ne!(
            look(sheet, dose_at(&run, i, 99)),
            CellLook::Hole,
            "neighbour cell {i} must stay uncut"
        );
        assert_ne!(
            look(sheet, dose_at(&run, i, 101)),
            CellLook::Hole,
            "neighbour cell {i} must stay uncut"
        );
    }
}

// ---- criterion 20: the dose adds up to the counted watts times time -----------------------------------------------------

#[test]
fn c20_the_sum_of_dose_times_cell_area_equals_the_meter_energy_within_half_a_percent() {
    for name in ["laser-line.events.txt.gz", "laser-line-2pass.events.txt.gz"] {
        let run = run_over(&diode(None), plywood(), &events(name));
        let summed = sum_energy_j(&run, run.map().unwrap().cell().0);
        let meter = run.meter();
        assert!(
            (summed - meter.energy_j.0).abs() <= 0.005 * meter.energy_j.0,
            "{name}: dose sums to {summed} J, the meter says {} J",
            meter.energy_j.0
        );
    }
}

#[test]
fn c20_the_meter_energy_is_watts_times_counted_time_at_one_power() {
    let run = run_over(
        &diode(None),
        plywood(),
        &events("laser-line-2pass.events.txt.gz"),
    );
    let meter = run.meter();
    let expected = 10.0 * meter.beam_ns.0 as f64 * 1e-9;
    assert!(
        (meter.energy_j.0 - expected).abs() <= 0.005 * expected,
        "energy {} J, 10 W x {} ns = {expected} J",
        meter.energy_j.0,
        meter.beam_ns.0
    );
}

// ---- criterion 21: M3 over-burns the start, M4 does not -----------------------------------------------------------------

#[test]
fn c21_m3_over_burns_the_start_and_m4_scales_with_speed() {
    let m3 = run_over(&diode(None), plywood(), &events("laser-line.events.txt.gz"));
    let m4 = run_over(
        &diode(None),
        plywood(),
        &events("laser-line-m4.events.txt.gz"),
    );
    let (start_m3, middle_m3) = (
        f64::from(dose_at(&m3, 55, 100)),
        f64::from(dose_at(&m3, 300, 100)),
    );
    assert!(
        start_m3 >= 1.2 * middle_m3,
        "M3: the cell 0.5 mm after the start is {start_m3}, the middle {middle_m3}; expected at least 20 % above"
    );
    let (start_m4, middle_m4) = (
        f64::from(dose_at(&m4, 55, 100)),
        f64::from(dose_at(&m4, 300, 100)),
    );
    assert!(
        (start_m4 - middle_m4).abs() <= 0.10 * middle_m4,
        "M4: the cell 0.5 mm after the start is {start_m4}, the middle {middle_m4}; expected within 10 %"
    );
}

// ---- criterion 22: a raster reaches the dose it is meant to ------------------------------------------------------------

#[test]
fn c22_every_raster_cell_in_the_middle_has_1_0_j_per_mm2_and_is_drawn_near_the_mark_colour() {
    let sheet = plywood();
    let run = run_over(
        &diode(None),
        plywood(),
        &events("laser-raster.events.txt.gz"),
    );
    let sheet_ref = run.sheet().unwrap();
    let base = colour_channels(sheet.colour());
    let mark = colour_channels(&sheet.laser().mark_color);
    for i in 250..350 {
        for j in 220..280 {
            let v = dose_at(&run, i, j);
            assert!(
                (950_000..=1_050_000).contains(&v),
                "cell ({i}, {j}) dose {v} µJ/mm², expected 1.0 J/mm² within 5 %"
            );
            let CellLook::Surface(drawn) = look(sheet_ref, v) else {
                panic!("cell ({i}, {j}) is a hole at 1.0 J/mm²");
            };
            let drawn = colour_channels(&format!(
                "#{:02x}{:02x}{:02x}",
                drawn[0], drawn[1], drawn[2]
            ));
            for c in 0..3 {
                if base[c] != mark[c] {
                    let share = f64::from(base[c] - drawn[c]) / f64::from(base[c] - mark[c]);
                    assert!(
                        share >= 0.9,
                        "cell ({i}, {j}) channel {c} only {share:.3} of the way to mark_color"
                    );
                }
            }
        }
    }
}

// ---- criterion 23: the colour function is pure and as specified ---------------------------------------------------------

#[test]
fn c23_below_mark_the_colour_is_the_material_colour() {
    let sheet = plywood();
    assert_eq!(look(&sheet, 50_000), CellLook::Surface([0xd9, 0xb9, 0x8c]));
    assert_eq!(look(&sheet, 0), CellLook::Surface([0xd9, 0xb9, 0x8c]));
}

#[test]
fn c23_between_mark_and_dark_the_colour_is_the_linear_blend() {
    // (0.55 - 0.1) / (1.0 - 0.1) = 0.5: halfway between #d9b98c and #3b2a1a, i.e. about #9e7d59 (channels within 1).
    let CellLook::Surface(mid) = look(&plywood(), 550_000) else {
        panic!("a dose of 0.55 J/mm² is not a hole");
    };
    let expect = [
        (0xd9 + 0x3b) as f64 / 2.0,
        (0xb9 + 0x2a) as f64 / 2.0,
        (0x8c + 0x1a) as f64 / 2.0,
    ];
    for c in 0..3 {
        assert!(
            (f64::from(mid[c]) - expect[c]).abs() <= 1.0,
            "channel {c}: {} expected {}",
            mid[c],
            expect[c]
        );
    }
}

#[test]
fn c23_at_and_above_dark_the_colour_is_the_mark_colour_and_a_cut_cell_is_a_hole() {
    let sheet = plywood();
    assert_eq!(
        look(&sheet, 1_000_000),
        CellLook::Surface([0x3b, 0x2a, 0x1a])
    );
    assert_eq!(
        look(&sheet, 3_000_000),
        CellLook::Surface([0x3b, 0x2a, 0x1a])
    );
    assert_eq!(
        look(&sheet, 20_900_000),
        CellLook::Surface([0x3b, 0x2a, 0x1a])
    );
    assert_eq!(
        look(&sheet, 21_000_000),
        CellLook::Hole,
        "depth reaches 3 mm at 21 J/mm²"
    );
    assert_eq!(look(&sheet, 4_000_000_000), CellLook::Hole);
}

// ---- criterion 24: a marking material is never removed ------------------------------------------------------------------

#[test]
fn c24_anodised_aluminium_has_no_depth_and_no_cut_at_any_dose() {
    let sheet = anodised(150.0, 100.0);
    assert!(sheet.cut_dose().is_none(), "no ablate, so no cut dose");
    for dose in [0.0, 0.5, 2.0, 50.0, 4294.0] {
        assert_eq!(
            sheet.laser().depth(JPerMm2(dose)).0,
            0.0,
            "depth at {dose} J/mm²"
        );
    }
    for v in [0_u32, 600_000, 2_000_000, u32::MAX] {
        assert_ne!(
            look(&sheet, v),
            CellLook::Hole,
            "dose {v} µJ/mm² must not cut"
        );
    }
    let run = run_over(
        &diode(None),
        anodised(150.0, 100.0),
        &events("laser-line.events.txt.gz"),
    );
    let sheet_ref = run.sheet().unwrap();
    assert!(
        run.map()
            .unwrap()
            .values()
            .iter()
            .all(|v| look(sheet_ref, *v) != CellLook::Hole),
        "anodised aluminium never gets a hole"
    );
}

// ---- criterion 25: replays are byte-identical (seek is not covered here) ------------------------------------------------

#[test]
fn c25_two_replays_of_the_same_events_give_identical_dose_maps_and_meters() {
    let events = events("laser-line-2pass.events.txt.gz");
    let a = run_over(&diode(None), plywood(), &events);
    let b = run_over(&diode(None), plywood(), &events);
    assert_eq!(a.map().unwrap().values(), b.map().unwrap().values());
    assert_eq!(
        a.meter().energy_j.0.to_bits(),
        b.meter().energy_j.0.to_bits()
    );
    assert_eq!(a.meter().beam_ns, b.meter().beam_ns);
    assert_eq!(a.warnings(), b.warnings());
}

// ---- criterion 26: the power table of the curve machine -----------------------------------------------------------------

#[test]
fn c26_the_power_table_has_five_rows_with_the_curve_watts_and_about_two_seconds_each() {
    let run = run_over(
        &curve_diode(),
        plywood(),
        &events("laser-power-grid.events.txt.gz"),
    );
    let rows = run.meter().by_s;
    let s: Vec<u32> = rows.iter().map(|r| r.s.0).collect();
    assert_eq!(
        s,
        vec![100_000, 250_000, 500_000, 750_000, 1_000_000],
        "by_s holds the five S values in thousandths, ascending"
    );
    let watts: Vec<f64> = rows.iter().map(|r| r.watts.0).collect();
    for (got, want) in watts.iter().zip([0.5, 2.5625, 6.0, 8.0, 10.0]) {
        assert!((got - want).abs() <= 0.001, "watts {got}, expected {want}");
    }
    for row in &rows {
        let seconds = row.time_ns.0 as f64 * 1e-9;
        assert!(
            (1.8..=2.2).contains(&seconds),
            "S {} lasts {seconds} s, expected about 2 s",
            row.s.0
        );
        let energy = row.watts.0 * seconds;
        assert!(
            (row.energy_j.0 - energy).abs() <= 0.001 * energy,
            "S {}: energy {} J, watts x time {energy} J",
            row.s.0,
            row.energy_j.0
        );
    }
}

#[test]
fn c26_a_mill_has_no_laser_run_and_so_no_power_table() {
    let mill = Machine::generic_3axis();
    assert!(LaserRun::new(&mill, Some(plywood())).is_none());
}

// ---- criterion 28: the cell size and its warning, and the processing time -----------------------------------------------

#[test]
fn c28_a_400_mm_sheet_keeps_the_0_1_mm_cell_and_a_450_mm_sheet_gets_0_15() {
    let fine = LaserSheet::new(
        StockBox {
            x0: Mm(0.0),
            y0: Mm(0.0),
            x1: Mm(400.0),
            y1: Mm(400.0),
            top_z: Mm(0.0),
            bottom_z: Mm(-3.0),
        },
        Mm(0.1),
        plywood().laser().clone(),
        "#d9b98c",
    );
    assert!(
        (fine.cell().0 - 0.1).abs() < 1e-9,
        "400 x 400 at 0.1 mm is 16 000 000 cells"
    );
    let (nx, ny) = fine.counts();
    assert!(u64::from(nx) * u64::from(ny) <= 16_000_000);

    let coarse = LaserSheet::new(
        StockBox {
            x0: Mm(0.0),
            y0: Mm(0.0),
            x1: Mm(450.0),
            y1: Mm(400.0),
            top_z: Mm(0.0),
            bottom_z: Mm(-1.0),
        },
        Mm(0.1),
        anodised(1.0, 1.0).laser().clone(),
        "#1d1d1f",
    );
    assert!(
        (coarse.cell().0 - 0.15).abs() < 1e-9,
        "450 x 400 needs 0.15 mm, got {}",
        coarse.cell().0
    );
    assert!(
        coarse.cell_coarser_than_kerf(),
        "0.15 mm is above anodised kerf 0.08: warn"
    );

    let plywood_coarse = plywood_with_cell(0.15);
    assert!(
        !plywood_coarse.cell_coarser_than_kerf(),
        "0.15 mm is not above plywood kerf 0.15: no warning"
    );
}

#[test]
fn c28_a_cell_larger_than_the_spot_is_flagged() {
    let wide = plywood_with_cell(0.2);
    assert!((wide.cell().0 - 0.2).abs() < 1e-9);
    assert!(wide.cell_coarser_than_kerf());
}

#[test]
fn c28_the_dose_processing_of_the_raster_takes_at_most_two_seconds_of_cpu() {
    let events = events("laser-raster.events.txt.gz");
    let machine = diode(None);
    let before = thread_cpu();
    let run = run_over(&machine, plywood(), &events);
    let used = thread_cpu().checked_sub(before).unwrap();
    assert!(
        used <= Duration::from_secs(2),
        "dose processing took {used:?} of CPU time"
    );
    assert!(run.map().is_some());
}

// ---- criterion 29: the frame is beam-off travel and does not mark ------------------------------------------------------

#[test]
fn c29_the_frame_does_not_mark_and_the_boxes_enclose_the_work() {
    let run = run_over(
        &diode(None),
        plywood(),
        &events("laser-frame.events.txt.gz"),
    );
    let meter = run.meter();
    let travel = meter.travel.expect("the frame moved with the beam off");
    for (got, want) in [
        (travel.x0.0, 0.0),
        (travel.y0.0, 0.0),
        (travel.x1.0, 260.0),
        (travel.y1.0, 180.0),
    ] {
        assert!((got - want).abs() <= 0.001, "travel {got} expected {want}");
    }
    let marked = meter.marked.expect("the raster marks cells");
    // "Within one cell": 0.1 mm, plus float slack.
    let one_cell = 0.1 + 1e-6;
    assert!(
        (marked.x0.0 - 20.0).abs() <= one_cell && (marked.x1.0 - 40.0).abs() <= one_cell,
        "marked X {marked:?}"
    );
    assert!(
        (marked.y0.0 - 20.0).abs() <= one_cell && (marked.y1.0 - 30.1).abs() <= one_cell,
        "marked Y {marked:?}"
    );
    assert!(
        travel.x0.0 <= marked.x0.0
            && travel.y0.0 <= marked.y0.0
            && travel.x1.0 >= marked.x1.0
            && travel.y1.0 >= marked.y1.0,
        "travel {travel:?} must enclose marked {marked:?}"
    );
    let map = run.map().unwrap();
    for j in 0..map.ny() {
        for i in 0..map.nx() {
            let x = (i as f64 + 0.5) * map.cell().0;
            let y = (j as f64 + 0.5) * map.cell().0;
            let outside = !(19.9..=40.1).contains(&x) || !(19.9..=30.2).contains(&y);
            if outside {
                assert!(
                    map.get(i, j) < 100_000,
                    "cell ({x:.2}, {y:.2}) outside the raster reaches the mark ({} µJ/mm²)",
                    map.get(i, j)
                );
            }
        }
    }
}

// ---- criterion 31: power while still and motion that ends lit -----------------------------------------------------------

fn kinds(run: &LaserRun, kind: LaserWarningKind) -> Vec<machsim_core::dose::LaserWarning> {
    run.warnings()
        .iter()
        .copied()
        .filter(|w| w.kind == kind)
        .collect()
}

#[test]
fn c31_s300_on_its_own_line_gives_one_beam_on_still_warning_with_s_300_at_x_1() {
    let run = run_over(
        &diode(None),
        plywood(),
        &events("laser-still.events.txt.gz"),
    );
    let still = kinds(&run, LaserWarningKind::BeamOnStill);
    assert_eq!(still.len(), 1, "warnings: {:?}", run.warnings());
    assert_eq!(still[0].s, Some(SpindleS(300_000)));
    assert!(
        (still[0].x.0 - 1.0).abs() <= 0.01,
        "warning at X {}",
        still[0].x.0
    );
}

#[test]
fn c31_a_lit_g1_followed_by_dwell_and_m5_gives_one_beam_on_still_warning() {
    let run = run_over(
        &diode(None),
        plywood(),
        &events("laser-dwell.events.txt.gz"),
    );
    assert_eq!(
        kinds(&run, LaserWarningKind::BeamOnStill).len(),
        1,
        "warnings: {:?}",
        run.warnings()
    );
}

#[test]
fn c31_the_programs_of_criteria_19_22_and_26_give_no_beam_on_still_warning() {
    for name in [
        "laser-line.events.txt.gz",
        "laser-line-2pass.events.txt.gz",
        "laser-raster.events.txt.gz",
    ] {
        let run = run_over(&diode(None), plywood(), &events(name));
        assert!(
            kinds(&run, LaserWarningKind::BeamOnStill).is_empty(),
            "{name} gives a beam_on_still warning"
        );
    }
    let run = run_over(
        &curve_diode(),
        plywood(),
        &events("laser-power-grid.events.txt.gz"),
    );
    assert!(
        kinds(&run, LaserWarningKind::BeamOnStill).is_empty(),
        "laser-power-grid gives a beam_on_still warning"
    );
}

// ---- criterion 32: the beam outside the sheet and cut without air -------------------------------------------------------

#[test]
fn c32_a_lit_line_at_y_205_gives_one_outside_warning_at_the_first_lit_position() {
    let run = run_over(
        &diode(None),
        plywood(),
        &events("laser-outside.events.txt.gz"),
    );
    let outside = kinds(&run, LaserWarningKind::BeamOutsideSheet);
    assert_eq!(outside.len(), 1, "warnings: {:?}", run.warnings());
    assert!(
        (outside[0].y.0 - 205.0).abs() <= 0.01,
        "Y {}",
        outside[0].y.0
    );
    assert!(
        (outside[0].x.0 - 10.0).abs() <= 0.05,
        "X {}",
        outside[0].x.0
    );
}

#[test]
fn c32_two_passes_without_m8_give_one_cut_without_air_and_m8_first_gives_none() {
    let without = run_over(
        &diode(None),
        plywood(),
        &events("laser-line-2pass.events.txt.gz"),
    );
    assert_eq!(
        kinds(&without, LaserWarningKind::CutWithoutAir).len(),
        1,
        "warnings: {:?}",
        without.warnings()
    );

    // The fixture's own tick-0 `C 0 0` lines (startup coolant off) must come before the M8: insert it just before the
    // first beam-on event, after them.
    let text = fixture_text("laser-line-2pass.events.txt.gz");
    let mut lines: Vec<&str> = text.lines().collect();
    let first_beam = lines.iter().position(|l| l.contains(" M 1 ")).unwrap();
    lines.insert(first_beam, "0 C 1 0");
    let with = run_over(&diode(None), plywood(), &events_of_text(&lines.join("\n")));
    assert!(
        kinds(&with, LaserWarningKind::CutWithoutAir).is_empty(),
        "M8 first: no warning"
    );
}

// ---- criterion 33: the warnings of each recorded run of part D are identical on replay ----------------------------------

#[test]
fn c33_each_recorded_run_of_part_d_replays_to_identical_warnings_and_meter() {
    for name in [
        "laser-frame.events.txt.gz",
        "laser-still.events.txt.gz",
        "laser-dwell.events.txt.gz",
        "laser-outside.events.txt.gz",
        "laser-line-2pass.events.txt.gz",
    ] {
        let events = events(name);
        let a = run_over(&diode(None), plywood(), &events);
        let b = run_over(&diode(None), plywood(), &events);
        assert_eq!(
            a.warnings(),
            b.warnings(),
            "{name}: warnings differ on replay"
        );
        assert_eq!(a.meter().travel, b.meter().travel, "{name}: travel differs");
        assert_eq!(a.meter().marked, b.meter().marked, "{name}: marked differs");
    }
}

// ---- edge cases of the brief -------------------------------------------------------------------------------------------

#[test]
fn edge_power_zero_with_m3_on_deposits_nothing() {
    let mut text = String::from("0 M 1 0 0.000\n");
    steps_text(&mut text, 1000, 64_000, 250, 1, 0);
    let run = run_over(&diode(None), plywood(), &events_of_text(&text));
    assert!(
        run.map().unwrap().values().iter().all(|v| *v == 0),
        "S 0 burns nothing"
    );
    assert_eq!(run.meter().energy_j.0, 0.0);
    assert!(run.meter().marked.is_none());
}

#[test]
fn edge_very_slow_feed_at_full_power_saturates_and_cuts_without_overflow() {
    // 1 mm at 0.01 mm/s (250 steps over 100 s) at S 1000: about 6 700 J/mm² on the strip, more than a u32 holds in µJ/mm².
    let mut text = String::from("0 M 1 0 1000.000\n");
    steps_text(&mut text, 1000, 6_400_000, 250, 1, 0);
    let run = run_over(&diode(None), plywood(), &events_of_text(&text));
    let map = run.map().unwrap();
    assert_eq!(
        *map.values().iter().max().unwrap(),
        u32::MAX,
        "the dose saturates at u32::MAX"
    );
    let sheet = run.sheet().unwrap();
    assert_eq!(look(sheet, dose_at(&run, 5, 0)), CellLook::Hole);
}

#[test]
fn edge_very_fast_feed_leaves_no_visible_mark() {
    // 1 mm at 1 000 mm/s at S 1000: 0.067 J/mm² on the strip, below the mark of 0.1 J/mm².
    let mut text = String::from("0 M 1 0 1000.000\n");
    steps_text(&mut text, 1000, 64, 250, 1, 0);
    let run = run_over(&diode(None), plywood(), &events_of_text(&text));
    assert!(run.meter().marked.is_none(), "nothing reaches the mark");
    assert!(run.map().unwrap().values().iter().all(|v| *v < 100_000));
    assert!(
        run.map().unwrap().values().iter().any(|v| *v > 0),
        "the beam did deposit something"
    );
}

#[test]
fn edge_a_long_raster_of_thousands_of_short_lines_processes_in_bounded_cpu() {
    // 2 000 lines of 0.1 mm at 0.1 mm pitch over the sheet's 200 mm, beam on for each, as one event text.
    let mut text = String::new();
    let mut at = 1000_u64;
    for line in 0..2000_u32 {
        writeln!(text, "{at} M 1 0 1000.000").unwrap();
        let dir = u8::from(line % 2 == 1);
        at = steps_text(&mut text, at + 100, 1600, 25, 1, dir);
        writeln!(text, "{at} M 0 0 0.000").unwrap();
        at = steps_text(&mut text, at + 100, 1600, 25, 2, 0);
    }
    // Y moves between lines; the line itself is the `bits = 1` steps (X). The Y steps above are `bits = 2`.
    let events = events_of_text(&text);
    let machine = diode(None);
    let before = thread_cpu();
    let run = run_over(&machine, plywood(), &events);
    let used = thread_cpu().checked_sub(before).unwrap();
    assert!(
        used <= Duration::from_secs(2),
        "2 000 lines took {used:?} of CPU time"
    );
    assert!(
        run.map().unwrap().values().iter().any(|v| *v > 0),
        "the raster deposited dose"
    );
}

#[test]
fn edge_the_laser_run_of_a_recorded_program_is_the_same_as_before_on_reload() {
    // Parsing the same text twice is the same run (no state kept between runs).
    let text = fixture_text("laser-raster.events.txt.gz");
    let a = run_over(&diode(None), plywood(), &events_of_text(&text));
    let b = run_over(&diode(None), plywood(), &events_of_text(&text));
    assert_eq!(a.map().unwrap().values(), b.map().unwrap().values());
}
