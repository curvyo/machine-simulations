//! Spec qrdr part B (criteria 12 to 16 and the Job tab and picker rows of a laser), headless. Expected values are written
//! by hand from the spec.

use machsim_app::laser_head::{self, Solid};
use machsim_app::readout;
use machsim_app::scene::{Head, Machine};
use machsim_core::stream::{AxisTravel, ServerMessage, Source};
use machsim_core::{CurvePoint, LaserSpec, MachineKind, Mm, Ns, SScale, SpindleS, Watts};

use crate::support::{Harness, hello, position};

/// A laser `Hello`: 400 x 400, with a focus axis (`z`) or without one.
fn laser_hello(spec: LaserSpec, with_z: bool) -> ServerMessage {
    let mut message = hello(Source::Recorded, Some(60_000_000_000), &crate::support::ALL);
    let ServerMessage::Hello { machine, .. } = &mut message else {
        unreachable!()
    };
    "Diode laser 10 W".clone_into(&mut machine.name);
    machine.kind = MachineKind::Laser;
    machine.laser = Some(spec);
    machine.phantom_z = !with_z;
    let z = if with_z { (-50.0, 0.0) } else { (0.0, 0.0) };
    machine.axes = [(0.0, 400.0), (0.0, 400.0), z]
        .map(|(min, max)| AxisTravel {
            min: Mm(min),
            max: Mm(max),
        })
        .to_vec();
    message
}

fn diode(air: bool) -> LaserSpec {
    LaserSpec {
        power_w: Watts(10.0),
        s_max: SScale(1000.0),
        curve: None,
        air_assist: air,
        s_max_assumed: false,
        air_assist_assumed: false,
    }
}

fn spindle(on: bool, ccw: bool, s: SpindleS) -> ServerMessage {
    ServerMessage::Spindle {
        at_ns: Ns(1),
        on,
        ccw,
        s,
    }
}

#[test]
fn c12_a_laser_has_the_laser_heads_solids_and_none_of_the_cutters() {
    let mut h = Harness::new();
    h.feed(laser_hello(diode(true), false));
    let machine = h.app.world().resource::<Machine>();
    let shape = machine.0.as_ref().expect("a shape");
    assert!(shape.laser);
    assert!(
        shape.head.is_empty(),
        "no spindle body or Z plate: {:?}",
        shape.head
    );
    assert_eq!(
        laser_head::SOLIDS,
        [
            Solid::Body,
            Solid::Nozzle,
            Solid::Barrel,
            Solid::Fins,
            Solid::Label
        ]
    );
    let body = laser_head::body();
    assert_eq!((body.size.x, body.size.y, body.size.z), (40.0, 40.0, 60.0));

    let mut mill = Harness::new();
    mill.feed(crate::support::recorded_hello());
    let shape = mill.app.world().resource::<Machine>().0.clone().unwrap();
    assert!(!shape.laser);
    assert!(!shape.head.is_empty(), "a mill keeps its spindle body");
}

#[test]
fn c12_the_head_is_at_the_tapped_xy_five_mm_over_the_sheet_without_z() {
    let mut h = Harness::new();
    h.feed(laser_hello(diode(false), false));
    h.feed(position(1, 50.0, 60.0, 0.0));
    let at = h.translation::<Head>();
    assert_eq!((at.x, at.y, at.z), (50.0, 60.0, 5.0));
    assert_eq!(laser_head::lift(h.sim()), 5.0);
}

#[test]
fn c12_the_head_is_at_the_tapped_z_with_a_focus_axis() {
    let mut h = Harness::new();
    h.feed(laser_hello(diode(false), true));
    h.feed(position(1, 50.0, 60.0, -12.0));
    let at = h.translation::<Head>();
    assert_eq!((at.x, at.y, at.z), (50.0, 60.0, -12.0));
    assert_eq!(laser_head::lift(h.sim()), 0.0);
}

#[test]
fn c13_the_beam_is_on_exactly_while_the_output_is_on_and_s_is_above_0() {
    let mut h = Harness::new();
    h.feed(laser_hello(diode(false), false));
    assert_eq!(laser_head::beam_strength(h.sim()), 0.0, "before anything");
    // M4 S500 in laser mode: the output is on with S 0 until the first G1 segment says otherwise.
    h.feed(spindle(true, true, SpindleS(0)));
    assert_eq!(laser_head::beam_strength(h.sim()), 0.0);
    h.feed(ServerMessage::Power {
        at_ns: Ns(2),
        s: SpindleS::whole(500),
        watts: Some(Watts(5.0)),
    });
    assert!((laser_head::beam_strength(h.sim()) - 0.5).abs() < 0.001);
    h.feed(ServerMessage::Power {
        at_ns: Ns(3),
        s: SpindleS(250_125),
        watts: Some(Watts(2.5)),
    });
    assert!((laser_head::beam_strength(h.sim()) - 0.250_125).abs() < 0.001);
    // G0: the firmware writes Q 0.
    h.feed(ServerMessage::Power {
        at_ns: Ns(4),
        s: SpindleS(0),
        watts: Some(Watts(0.0)),
    });
    assert_eq!(laser_head::beam_strength(h.sim()), 0.0);
    // M5.
    h.feed(ServerMessage::Power {
        at_ns: Ns(5),
        s: SpindleS::whole(1000),
        watts: Some(Watts(10.0)),
    });
    assert!((laser_head::beam_strength(h.sim()) - 1.0).abs() < 0.001);
    h.feed(spindle(false, false, SpindleS(0)));
    assert_eq!(laser_head::beam_strength(h.sim()), 0.0);
}

#[test]
fn c13_the_beams_width_and_length_follow_the_strength_and_the_height() {
    assert!(laser_head::beam_width(1.0) > laser_head::beam_width(0.2));
    assert!(laser_head::glow_radius(1.0) > laser_head::glow_radius(0.2));
    assert_eq!(laser_head::glow_radius(1.0), 8.0);
    assert!(laser_head::sheath_width(1.0) > laser_head::beam_width(1.0));
    assert!(laser_head::halo_radius(1.0) > laser_head::glow_radius(1.0));
    assert_eq!(laser_head::beam_length(5.0, 0.0), 5.0);
    assert_eq!(laser_head::beam_length(-1.0, 0.0), 0.0);
}

#[test]
fn c14_m8_lights_the_air_ring_with_air_assist_and_m9_puts_it_out() {
    let mut h = Harness::new();
    h.feed(laser_hello(diode(true), false));
    assert!(!laser_head::air_ring(h.sim()));
    assert_eq!(readout::air_assist(h.sim()), None);
    h.feed(ServerMessage::Coolant {
        at_ns: Ns(1),
        flood: true,
        mist: false,
    });
    assert!(laser_head::air_ring(h.sim()));
    assert_eq!(
        readout::air_assist(h.sim()).as_deref(),
        Some("Air assist on")
    );
    h.feed(ServerMessage::Coolant {
        at_ns: Ns(2),
        flood: false,
        mist: false,
    });
    assert!(!laser_head::air_ring(h.sim()));
    assert_eq!(readout::air_assist(h.sim()), None);
}

#[test]
fn c14_without_air_assist_m8_shows_as_flood_and_no_ring() {
    let mut h = Harness::new();
    h.feed(laser_hello(diode(false), false));
    h.feed(ServerMessage::Coolant {
        at_ns: Ns(1),
        flood: true,
        mist: false,
    });
    assert!(!laser_head::air_ring(h.sim()));
    assert_eq!(
        readout::air_assist(h.sim()).as_deref(),
        Some("Flood (no air assist)")
    );
}

#[test]
fn c15_the_readout_line_names_the_mode_s_the_share_and_the_watts() {
    let mut h = Harness::new();
    h.feed(laser_hello(diode(false), false));
    assert_eq!(readout::spindle(h.sim()), "Laser off");
    h.feed(spindle(true, true, SpindleS::whole(500)));
    assert_eq!(
        readout::spindle(h.sim()),
        "Laser M4 \u{b7} S500 \u{b7} 50 % \u{b7} 5.0 W"
    );
    h.feed(spindle(true, false, SpindleS(250_125)));
    assert_eq!(
        readout::spindle(h.sim()),
        "Laser M3 \u{b7} S250.125 \u{b7} 25 % \u{b7} 2.5 W"
    );
    h.feed(spindle(true, false, SpindleS::whole(1000)));
    assert_eq!(
        readout::spindle(h.sim()),
        "Laser M3 \u{b7} S1000 \u{b7} 100 % \u{b7} 10.0 W"
    );
    h.feed(spindle(false, false, SpindleS(0)));
    assert_eq!(readout::spindle(h.sim()), "Laser off");
}

#[test]
fn c15_a_curve_gives_the_watts_of_its_points() {
    let spec = LaserSpec {
        curve: Some(
            [[0.0, 0.0], [100.0, 0.5], [500.0, 6.0], [1000.0, 10.0]]
                .map(CurvePoint::from)
                .to_vec(),
        ),
        ..diode(false)
    };
    let mut h = Harness::new();
    h.feed(laser_hello(spec, false));
    h.feed(spindle(true, false, SpindleS::whole(500)));
    assert_eq!(
        readout::spindle(h.sim()),
        "Laser M3 \u{b7} S500 \u{b7} 50 % \u{b7} 6.0 W"
    );
}

#[test]
fn c5_a_mill_shows_the_rpm_the_firmware_applies() {
    let mut h = Harness::new();
    h.feed(crate::support::recorded_hello());
    h.feed(spindle(true, false, SpindleS(12_000_000)));
    assert_eq!(readout::spindle(h.sim()), "12000 rpm cw");
    h.feed(ServerMessage::Power {
        at_ns: Ns(2),
        s: SpindleS::whole(8000),
        watts: None,
    });
    assert_eq!(readout::spindle(h.sim()), "8000 rpm cw");
}

#[test]
fn c16_a_laser_has_no_changer_pads_or_tool_rows() {
    let mut h = Harness::new();
    h.feed(laser_hello(diode(false), false));
    let info = h.sim().info.as_ref().unwrap();
    assert!(info.changer.rack.is_none());
    assert!(info.probes.setter.is_none() && info.probes.plate.is_none());
    assert_eq!(machsim_app::job_panel::laser_rows(h.sim()).len(), 4);
    assert_eq!(machsim_app::job_panel::stock_title(h.sim()), "Sheet");
}

#[test]
fn the_job_tabs_laser_rows_tag_what_the_entry_leaves_to_the_simulator() {
    let mut h = Harness::new();
    h.feed(laser_hello(diode(true), false));
    let rows = machsim_app::job_panel::laser_rows(h.sim());
    assert_eq!(
        rows,
        [
            ("Power", "10 W".to_owned(), false),
            ("S max", "1000".to_owned(), false),
            ("Curve", "linear".to_owned(), false),
            ("Air assist", "yes".to_owned(), false),
        ]
    );
    let mut mill = Harness::new();
    mill.feed(crate::support::recorded_hello());
    assert!(machsim_app::job_panel::laser_rows(mill.sim()).is_empty());
    assert_eq!(machsim_app::job_panel::stock_title(mill.sim()), "Stock");
}

#[test]
fn a_laser_machine_file_is_a_laser_row_of_the_picker() {
    let mut h = Harness::new();
    let mut message = crate::support::recorded_hello();
    let ServerMessage::Hello { available, .. } = &mut message else {
        unreachable!()
    };
    available.machines = vec!["diode-laser-10w".to_owned(), "hobby-router".to_owned()];
    available.laser_machines = vec!["diode-laser-10w".to_owned()];
    h.feed(message);
    let rows = machsim_app::start_machines::rows(h.sim());
    let kind = |id: &str| rows.iter().find(|row| row.id == id).unwrap().kind;
    assert_eq!(kind("diode-laser-10w"), machsim_core::catalog::Kind::Laser);
    assert_eq!(kind("hobby-router"), machsim_core::catalog::Kind::Cnc);
    assert!(rows.iter().all(|row| row.runnable));
}

#[test]
fn c13_a_lit_beam_is_drawn_also_with_the_tip_at_or_below_the_sheet() {
    // A laser with a Z axis has its tip at Z <= 0 and the fallback sheet top is 0: the beam is still visible.
    assert_eq!(
        laser_head::drawn_beam_length(0.0, 0.0),
        laser_head::BEAM_MIN_LENGTH
    );
    assert_eq!(
        laser_head::drawn_beam_length(-3.0, 0.0),
        laser_head::BEAM_MIN_LENGTH
    );
    assert_eq!(laser_head::drawn_beam_length(5.0, 0.0), 5.0);
}

/// A laser `Hello` that runs the machine file `diode-laser-10w` and lists it, so the picker's file details describe it.
fn running_laser_file(spec: LaserSpec, with_z: bool) -> Harness {
    let mut message = laser_hello(spec, with_z);
    let ServerMessage::Hello {
        config, available, ..
    } = &mut message
    else {
        unreachable!()
    };
    config.machine = Some("diode-laser-10w".to_owned());
    available.machines = vec!["diode-laser-10w".to_owned()];
    available.laser_machines = vec!["diode-laser-10w".to_owned()];
    let mut h = Harness::new();
    h.feed(message);
    h
}

fn file_details(h: &Harness) -> machsim_app::start_machines::Details {
    let sim = h.sim();
    let row = machsim_app::start_machines::rows(sim)
        .into_iter()
        .find(|row| row.id == "diode-laser-10w")
        .unwrap();
    machsim_app::start_machines::details(&row, sim)
}

fn file_detail_rows(h: &Harness) -> Vec<String> {
    file_details(h)
        .rows
        .into_iter()
        .map(|detail| format!("{}={}", detail.label, detail.value))
        .collect()
}

#[test]
fn a_local_laser_file_without_z_lists_no_z_travel_but_its_laser_rows() {
    let rows = file_detail_rows(&running_laser_file(diode(true), false));
    assert!(
        !rows.iter().any(|row| row.starts_with("Z travel")),
        "a phantom Z has no travel row: {rows:?}"
    );
    for row in [
        "Work area=400 x 400 mm",
        "Laser power=10 W",
        "S max=1000",
        "Air assist=yes",
    ] {
        assert!(rows.contains(&row.to_owned()), "{row} missing: {rows:?}");
    }
}

#[test]
fn a_local_laser_file_with_a_focus_axis_lists_its_z_travel() {
    let rows = file_detail_rows(&running_laser_file(diode(false), true));
    assert!(
        rows.contains(&"Z travel=50 mm".to_owned()),
        "a focus axis has a travel row: {rows:?}"
    );
    assert!(rows.contains(&"Air assist=no".to_owned()), "{rows:?}");
}

#[test]
fn a_file_laser_that_leaves_s_max_and_air_assist_out_tags_them_assumed() {
    use machsim_app::start_machines::Tag;
    let spec = LaserSpec {
        s_max_assumed: true,
        air_assist_assumed: true,
        ..diode(false)
    };
    let shown = file_details(&running_laser_file(spec, false));
    let tag = |label: &str| {
        shown
            .rows
            .iter()
            .find(|d| d.label == label)
            .unwrap()
            .tag
            .clone()
    };
    assert_eq!(tag("S max"), Tag::Assumed);
    assert_eq!(tag("Air assist"), Tag::Assumed);
    assert_eq!(tag("Laser power"), Tag::File);
}
