//! Spec qrdr parts C and D in the app, headless: the dose map folded from the stream, the sheet's colour, the power table of
//! the Laser section, beam-off travel and the Frame boxes (criteria 23, 27, 30). Expected values are written by hand.

use machsim_app::job_panel;
use machsim_app::laser_view::LaserView;
use machsim_app::sheet_draw::texel_factor;
use machsim_core::dose::{CellLook, LaserSheet, Meter, MeterRow, Rect, look};
use machsim_core::stock::StockBox;
use machsim_core::stream::{ServerMessage, Source};
use machsim_core::{
    JPerMm2, Joules, LaserSpec, MachineKind, MaterialLaser, Mm, MmPerJPerMm2, Ns, SScale, SpindleS,
    Watts,
};

use crate::support::{Harness, hello, position};

fn plywood() -> MaterialLaser {
    MaterialLaser {
        kerf: Mm(0.15),
        mark: JPerMm2(0.1),
        dark: JPerMm2(1.0),
        mark_color: "#3b2a1a".to_owned(),
        ablate: Some(JPerMm2(1.0)),
        depth_per_dose: Some(MmPerJPerMm2(0.15)),
    }
}

fn sheet() -> LaserSheet {
    let bounds = StockBox {
        x0: Mm(0.0),
        y0: Mm(0.0),
        x1: Mm(30.0),
        y1: Mm(20.0),
        top_z: Mm(0.0),
        bottom_z: Mm(-3.0),
    };
    LaserSheet::new(bounds, Mm(0.1), plywood(), "#d9b98c")
}

fn laser_hello() -> ServerMessage {
    let mut message = hello(Source::Recorded, Some(60_000_000_000), &crate::support::ALL);
    let ServerMessage::Hello {
        machine,
        sheet: info,
        ..
    } = &mut message
    else {
        unreachable!()
    };
    machine.kind = MachineKind::Laser;
    machine.laser = Some(LaserSpec {
        power_w: Watts(10.0),
        s_max: SScale(1000.0),
        curve: None,
        air_assist: true,
        s_max_assumed: false,
        air_assist_assumed: false,
    });
    machine.phantom_z = true;
    *info = Some(sheet().info());
    message
}

fn view(h: &Harness) -> &LaserView {
    h.app.world().resource::<LaserView>()
}

#[test]
fn the_dose_delta_is_folded_into_the_received_map_and_reset_clears_it() {
    let mut h = Harness::new();
    h.feed(laser_hello());
    assert_eq!(
        view(&h).map.as_ref().map(|m| (m.nx(), m.ny())),
        Some((300, 200))
    );
    h.feed(ServerMessage::DoseDelta {
        at_ns: Ns(1),
        i0: 10,
        j0: 20,
        w: 2,
        h: 1,
        ujmm2: vec![1_000_000, 2_000_000],
    });
    assert_eq!(view(&h).map.as_ref().unwrap().get(11, 20), 2_000_000);
    assert!(!view(&h).dirty.is_empty());
    h.feed(ServerMessage::Reset { at_ns: Ns(0) });
    assert_eq!(view(&h).map.as_ref().unwrap().get(11, 20), 0);
    // A delta outside the sheet is ignored.
    h.feed(ServerMessage::DoseDelta {
        at_ns: Ns(1),
        i0: 299,
        j0: 0,
        w: 5,
        h: 1,
        ujmm2: vec![1; 5],
    });
    assert_eq!(view(&h).map.as_ref().unwrap().get(299, 0), 0);
}

#[test]
fn c23_the_texture_of_a_sheet_is_a_fraction_of_its_cells_and_follows_their_look() {
    assert_eq!(
        texel_factor(3000, 2000, 0.1),
        3,
        "a texel is at least 0.3 mm"
    );
    assert_eq!(texel_factor(4000, 4000, 0.1), 3);
    assert_eq!(texel_factor(300, 200, 1.0), 1);
    assert_eq!(
        texel_factor(9000, 100, 0.5),
        4,
        "at most 2400 texels along a side"
    );
    assert_eq!(look(&sheet(), 21_000_000), CellLook::Hole);
}

fn meter_with(rows: &[(u32, f64, u64)]) -> Meter {
    Meter {
        beam_ns: Ns(rows.iter().map(|r| r.2).sum()),
        energy_j: Joules(5.0),
        by_s: rows
            .iter()
            .map(|(s, w, ns)| MeterRow {
                s: SpindleS::whole(*s),
                watts: Watts(*w),
                time_ns: Ns(*ns),
                energy_j: Joules(w * *ns as f64 / 1e9),
            })
            .collect(),
        travel: Some(Rect {
            x0: Mm(0.0),
            y0: Mm(0.0),
            x1: Mm(26.0),
            y1: Mm(18.0),
        }),
        marked: None,
        cut_area_mm2: machsim_core::Mm2(0.0),
    }
}

#[test]
fn c27_the_laser_section_lists_the_meters_table_and_follows_it_while_the_run_plays() {
    let mut h = Harness::new();
    h.feed(laser_hello());
    assert!(job_panel::meter_rows(h.sim()).is_empty());
    h.feed(ServerMessage::Meter {
        at_ns: Ns(1),
        meter: meter_with(&[(100, 0.5, 2_004_000_000)]),
    });
    assert_eq!(
        job_panel::meter_rows(h.sim()),
        [["100".to_owned(), "0.5".to_owned(), "2.00".to_owned()]]
    );
    h.feed(ServerMessage::Meter {
        at_ns: Ns(2),
        meter: meter_with(&[(100, 0.5, 2_004_000_000), (250, 2.5625, 1_996_000_000)]),
    });
    let rows = job_panel::meter_rows(h.sim());
    assert_eq!(rows.len(), 2);
    assert_eq!(
        rows[1],
        ["250".to_owned(), "2.563".to_owned(), "2.00".to_owned()]
    );
    assert_eq!(
        job_panel::meter_total(h.sim()).as_deref(),
        Some("Beam 4.00 s \u{b7} 5.0 J")
    );
    // A seek to 0 empties it.
    h.feed(ServerMessage::Reset { at_ns: Ns(0) });
    assert!(job_panel::meter_rows(h.sim()).is_empty());
}

#[test]
fn c30_only_beam_off_motion_is_drawn_as_a_line() {
    let mut h = Harness::new();
    h.feed(laser_hello());
    // Beam off: travel from (0, 0) to (10, 0).
    h.feed(position(1, 0.0, 0.0, 0.0));
    h.feed(position(2, 10.0, 0.0, 0.0));
    let runs = &view(&h).travel;
    assert_eq!(runs.len(), 1, "{runs:?}");
    assert_eq!(runs[0].len(), 2);
    // The beam goes on (M3 S500): the next move leaves no line.
    h.feed(ServerMessage::Spindle {
        at_ns: Ns(3),
        on: true,
        ccw: false,
        s: SpindleS::whole(500),
    });
    h.feed(position(4, 20.0, 0.0, 0.0));
    h.feed(position(5, 20.0, 5.0, 0.0));
    let total: usize = view(&h).travel.iter().map(Vec::len).sum();
    assert_eq!(total, 2, "{:?}", view(&h).travel);
    // Off again: a new run starts at the last point.
    h.feed(ServerMessage::Spindle {
        at_ns: Ns(6),
        on: false,
        ccw: false,
        s: SpindleS(0),
    });
    h.feed(position(7, 20.0, 15.0, 0.0));
    let runs: Vec<_> = view(&h).travel.iter().filter(|run| run.len() > 1).collect();
    assert_eq!(runs.len(), 2, "{:?}", view(&h).travel);
    assert!((runs[1][0].y - 5.0).abs() < 1e-3 && (runs[1][1].y - 15.0).abs() < 1e-3);
    // A seek clears the lines.
    h.feed(ServerMessage::Reset { at_ns: Ns(0) });
    assert!(view(&h).travel.is_empty());
}

#[test]
fn c30_the_meters_travel_and_marked_boxes_are_what_the_frame_toggle_draws() {
    let mut h = Harness::new();
    h.feed(laser_hello());
    let mut meter = meter_with(&[(100, 0.5, 1_000_000_000)]);
    meter.marked = Some(Rect {
        x0: Mm(2.0),
        y0: Mm(2.0),
        x1: Mm(10.0),
        y1: Mm(8.0),
    });
    h.feed(ServerMessage::Meter {
        at_ns: Ns(1),
        meter,
    });
    let sim = h.sim();
    let (travel, marked) = (sim.meter.travel.unwrap(), sim.meter.marked.unwrap());
    assert!(
        travel.x0.0 <= marked.x0.0 && travel.y1.0 >= marked.y1.0,
        "travel encloses marked"
    );
    assert!(
        !h.app
            .world()
            .resource::<machsim_app::job_edit::JobUi>()
            .frame_boxes,
        "the toggle starts off"
    );
}
