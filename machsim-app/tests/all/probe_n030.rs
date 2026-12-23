//! Spec n030 part B (criteria 20 to 22): the tool setter and the touch plate in the scene, the tool at its gauge length,
//! and the probe state in the readout, under `MinimalPlugins` without a window.

use bevy::prelude::*;
use machsim_app::pads::{PlatePad, SetterPad};
use machsim_app::readout;
use machsim_app::scene::Head;
use machsim_app::setup_panel::tool_rows;
use machsim_core::probe::{Probes, ToolSetter, TouchPlate};
use machsim_core::stream::{ServerMessage, ToolInfo, ToolShape};
use machsim_core::{Mm, Ns, ToolNumber};

use crate::support::{Harness, position, recorded_hello};

fn tool(number: u32, gauge: f64) -> ToolInfo {
    ToolInfo {
        number: ToolNumber(number),
        kind: ToolShape::Flat,
        diameter: Mm(6.0),
        angle: None,
        name: Some(format!("Flat {number}")),
        flutes: None,
        length: None,
        gauge_length: Mm(gauge),
    }
}

/// The recorded `Hello` with the probe router's pads (as `Hello.probes` carries them) and tools T1 and T2.
fn probe_hello(with_pads: bool) -> ServerMessage {
    let ServerMessage::Hello {
        format_version,
        source,
        machine,
        duration_ns,
        controls,
        stock,
        config,
        available,
        changer,
        material,
        warnings,
        ..
    } = recorded_hello()
    else {
        unreachable!()
    };
    let probes = if with_pads {
        Probes {
            setter: Some(ToolSetter {
                x: Mm(280.0),
                y: Mm(160.0),
                diameter: Mm(10.0),
                top_z: Mm(-70.0),
            }),
            plate: Some(TouchPlate {
                x: Mm(20.0),
                y: Mm(20.0),
                width: Mm(30.0),
                depth: Mm(30.0),
                thickness: Mm(10.0),
                top_z: Mm(-50.0),
            }),
        }
    } else {
        Probes::default()
    };
    ServerMessage::Hello {
        machine_facts: None,
        sender: None,
        run: None,
        controllers: Vec::new(),
        programs: machsim_core::stream::Programs::default(),
        job: machsim_core::job::JobInfo::default(),
        live: None,
        format_version,
        source,
        machine,
        duration_ns,
        controls,
        stock,
        tools: vec![tool(1, 40.0), tool(2, 32.5)],
        config,
        available,
        changer,
        material,
        warnings,
        probes,
        program: None,
        sheet: None,
        library: None,
        machine_tools: None,
    }
}

fn near(a: Vec3, b: Vec3) {
    assert!((a - b).abs().max_element() <= 0.001, "{a} is not {b}");
}

type Placed<P> = Vec<(P, Vec3)>;

fn pads(h: &mut Harness) -> (Placed<SetterPad>, Placed<PlatePad>) {
    h.app.update();
    let world = h.app.world_mut();
    let setters = world
        .query::<(&SetterPad, &GlobalTransform)>()
        .iter(world)
        .map(|(pad, at)| (*pad, at.translation()))
        .collect();
    let plates = world
        .query::<(&PlatePad, &GlobalTransform)>()
        .iter(world)
        .map(|(pad, at)| (*pad, at.translation()))
        .collect();
    (setters, plates)
}

#[test]
fn c20_the_setter_and_the_plate_are_in_the_scene_where_hello_says() {
    let mut h = Harness::new();
    h.feed(probe_hello(true));
    let (setters, plates) = pads(&mut h);
    assert_eq!(setters.len(), 1);
    let (setter, at) = setters[0];
    assert_eq!((setter.diameter, setter.height), (10.0, 20.0));
    // Centre of the body: the top at Z -70, 20 mm tall.
    near(at, Vec3::new(280.0, 160.0, -80.0));
    assert_eq!(plates.len(), 1);
    let (plate, at) = plates[0];
    assert_eq!(plate.size, Vec3::new(30.0, 30.0, 10.0));
    // From Z -60 to -50.
    near(at, Vec3::new(20.0, 20.0, -55.0));

    // A new Hello replaces them; one without pads has none.
    h.feed(probe_hello(false));
    let (setters, plates) = pads(&mut h);
    assert!(setters.is_empty() && plates.is_empty());
}

#[test]
fn c21_the_tool_hangs_its_gauge_length_below_the_head() {
    let mut h = Harness::new();
    h.feed(probe_hello(true));
    h.feed(ServerMessage::Tool {
        programmed: None,
        at_ns: Ns(0),
        tool: ToolNumber(1),
    });
    h.feed(position(1, 10.0, 20.0, -5.0));
    near(h.tip(), Vec3::new(10.0, 20.0, -45.0));
    near(h.translation::<Head>(), Vec3::new(10.0, 20.0, -5.0));
    // T2 hangs 32.5 mm below the head, and the trail follows the tip.
    h.feed(ServerMessage::Tool {
        programmed: None,
        at_ns: Ns(2),
        tool: ToolNumber(2),
    });
    h.feed(position(3, 10.0, 20.0, -6.0));
    near(h.tip(), Vec3::new(10.0, 20.0, -38.5));
    let last = h
        .app
        .world()
        .resource::<machsim_app::model::Trail>()
        .points()
        .last()
        .copied()
        .unwrap();
    near(last, Vec3::new(10.0, 20.0, -38.5));
}

#[test]
fn c21_a_reset_and_a_new_hello_forget_the_tool_and_its_gauge_length() {
    let mut h = Harness::new();
    h.feed(probe_hello(true));
    h.feed(ServerMessage::Tool {
        programmed: None,
        at_ns: Ns(0),
        tool: ToolNumber(1),
    });
    h.feed(position(1, 10.0, 20.0, -5.0));
    near(h.tip(), Vec3::new(10.0, 20.0, -45.0));
    // A seek back before the first tool change: the gauge length of T1 no longer applies.
    h.feed(ServerMessage::Reset { at_ns: Ns(0) });
    h.feed(position(0, 10.0, 20.0, -5.0));
    near(h.tip(), Vec3::new(10.0, 20.0, -5.0));
    near(h.translation::<Head>(), Vec3::new(10.0, 20.0, -5.0));
    // The same for a new Hello.
    h.feed(ServerMessage::Tool {
        programmed: None,
        at_ns: Ns(2),
        tool: ToolNumber(1),
    });
    h.feed(probe_hello(true));
    h.feed(position(3, 10.0, 20.0, -5.0));
    near(h.tip(), Vec3::new(10.0, 20.0, -5.0));
}

#[test]
fn c21_without_a_gauge_length_the_tip_is_the_machine_point() {
    let mut h = Harness::new();
    h.feed(probe_hello(false));
    h.feed(position(1, 10.0, 20.0, -5.0));
    near(h.tip(), Vec3::new(10.0, 20.0, -5.0));
}

#[test]
fn c22_the_readout_shows_the_probe_state_and_the_tool_table_the_gauge_length() {
    let mut h = Harness::new();
    h.feed(probe_hello(true));
    assert_eq!(readout::probe(h.sim()).as_deref(), Some("Probe: open"));
    h.feed(ServerMessage::Probe {
        at_ns: Ns(5),
        triggered: true,
    });
    assert_eq!(readout::probe(h.sim()).as_deref(), Some("Probe: triggered"));
    h.feed(ServerMessage::Probe {
        at_ns: Ns(6),
        triggered: false,
    });
    assert_eq!(readout::probe(h.sim()).as_deref(), Some("Probe: open"));
    // A Reset without a following `Probe true` is open again.
    h.feed(ServerMessage::Probe {
        at_ns: Ns(7),
        triggered: true,
    });
    h.feed(ServerMessage::Reset { at_ns: Ns(8) });
    assert_eq!(readout::probe(h.sim()).as_deref(), Some("Probe: open"));

    let gauges: Vec<String> = tool_rows(h.sim())
        .into_iter()
        .map(|row| row.gauge)
        .collect();
    assert_eq!(gauges, ["40.000 mm", "32.500 mm"]);

    // Without a setter and a plate there is no probe line.
    h.feed(probe_hello(false));
    assert_eq!(readout::probe(h.sim()), None);
}
