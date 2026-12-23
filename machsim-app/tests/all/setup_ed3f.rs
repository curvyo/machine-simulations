//! Spec ed3f part B (criteria 23 to 28): the Setup panel's choices and Reload, the configuration error, the rack in the
//! scene with the highlighted slot, the change countdown, the tool table and the warnings, under `MinimalPlugins`.

use bevy::prelude::{KeyCode, Transform};
use machsim_app::controls::{ConfigKind, Intent, Intents, key_intent};
use machsim_app::model::{Connection, WARNINGS_CAP};
use machsim_app::net::NetEvent;
use machsim_app::rack::RackSlot;
use machsim_app::readout;
use machsim_app::setup_panel::{self, LIVE_ONLY, Status};
use machsim_app::tool_shape::current_tool;
use machsim_core::changer::{ChangerKind, Rack, Slot};
use machsim_core::stock::{Tool, ToolKind};
use machsim_core::stream::{
    Available, ChangerInfo, ClientMessage, ConfigNames, ErrorCode, ServerMessage, Source, ToolInfo,
    ToolShape, WarningCode, WarningLine,
};
use machsim_core::{Degrees, Mm, Ns, ToolNumber};

use crate::support::{ALL, Harness, hello, position};

const S: u64 = 1_000_000_000;

fn tool(number: u32, kind: ToolShape, diameter: f64, angle: Option<f64>) -> ToolInfo {
    ToolInfo {
        number: ToolNumber(number),
        kind,
        diameter: Mm(diameter),
        angle: angle.map(Degrees),
        name: Some(format!("Tool {number}")),
        flutes: Some(2),
        length: Some(Mm(20.0)),
        gauge_length: machsim_core::Mm(0.0),
    }
}

fn atc_tools() -> Vec<ToolInfo> {
    vec![
        // Out of order on purpose: the table sorts by number.
        tool(3, ToolShape::Ball, 6.0, None),
        tool(1, ToolShape::Flat, 6.0, None),
        tool(2, ToolShape::Flat, 3.0, None),
        tool(4, ToolShape::Ball, 3.0, None),
        tool(5, ToolShape::V, 10.0, Some(60.0)),
        tool(6, ToolShape::V, 20.0, Some(90.0)),
    ]
}

fn rack() -> Rack {
    Rack {
        x: Mm(150.0),
        y: Mm(380.0),
        z: Mm(-40.0),
        pitch: Mm(50.0),
    }
}

/// The ATC example's `Hello` of format 3 from `source`.
fn atc_hello(source: Source) -> ServerMessage {
    let controls = if source == Source::Recorded {
        ALL.to_vec()
    } else {
        Vec::new()
    };
    let ServerMessage::Hello {
        format_version,
        machine,
        duration_ns,
        stock,
        ..
    } = hello(source, Some(60 * S), &controls)
    else {
        unreachable!()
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
        tools: atc_tools(),
        config: ConfigNames {
            job: None,
            machine: Some("atc-router".to_owned()),
            tools: Some("atc-tools".to_owned()),
            material: None,
        },
        available: Available {
            laser_machines: Vec::new(),
            jobs: Vec::new(),
            scenarios: Vec::new(),
            machines: vec!["atc-router".to_owned(), "hobby-router".to_owned()],
            tools: vec!["atc-tools".to_owned(), "hobby-tools".to_owned()],
            materials: vec!["acrylic".to_owned(), "pine".to_owned()],
            machine_tools: Vec::new(),
        },
        changer: ChangerInfo {
            kind: ChangerKind::Magazine,
            change_time_ns: Ns(8 * S),
            slots: (1..=6)
                .map(|n| Slot {
                    slot: n,
                    tool: ToolNumber(n),
                })
                .collect(),
            rack: Some(rack()),
        },
        material: None,
        warnings: vec![WarningLine {
            code: WarningCode::UnknownSlotTool,
            text: "atc-router.toml: slot 6 holds tool 9".to_owned(),
        }],
        probes: machsim_core::probe::Probes::default(),
        program: None,
        sheet: None,
        library: None,
        machine_tools: None,
    }
}

fn manual_hello() -> ServerMessage {
    let ServerMessage::Hello {
        format_version,
        source,
        machine,
        duration_ns,
        controls,
        stock,
        ..
    } = atc_hello(Source::Recorded)
    else {
        unreachable!()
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
        tools: Vec::new(),
        config: ConfigNames::default(),
        available: Available::default(),
        changer: ChangerInfo {
            kind: ChangerKind::Manual,
            change_time_ns: Ns(0),
            slots: Vec::new(),
            rack: None,
        },
        material: None,
        warnings: Vec::new(),
        probes: machsim_core::probe::Probes::default(),
        program: None,
        sheet: None,
        library: None,
        machine_tools: None,
    }
}

fn ask(h: &mut Harness, intent: Intent) -> Vec<ClientMessage> {
    h.app.world_mut().resource_mut::<Intents>().0.push(intent);
    h.app.update();
    h.sent()
}

fn slots(h: &mut Harness) -> Vec<(RackSlot, Transform)> {
    h.app.update();
    let world = h.app.world_mut();
    let mut out: Vec<(RackSlot, Transform)> = world
        .query::<(&RackSlot, &Transform)>()
        .iter(world)
        .map(|(slot, transform)| (*slot, *transform))
        .collect();
    out.sort_by_key(|(slot, _)| slot.slot);
    out
}

fn tool_change(at: u64, from: u32, to: u32, slot: Option<u32>, duration: u64) -> ServerMessage {
    ServerMessage::ToolChange {
        programmed: None,
        at_ns: Ns(at),
        from: Some(ToolNumber(from)),
        to: ToolNumber(to),
        slot,
        duration_ns: Ns(duration),
    }
}

#[test]
fn c23_the_drop_downs_come_from_available_and_a_choice_sends_one_configure() {
    let mut h = Harness::new();
    h.event(NetEvent::Connected);
    h.feed(atc_hello(Source::Recorded));
    let sim = h.sim();
    assert_eq!(
        setup_panel::entries(sim, ConfigKind::Machine),
        [
            ("atc-router".to_owned(), true),
            ("hobby-router".to_owned(), false)
        ]
    );
    assert_eq!(setup_panel::choice(sim, ConfigKind::Machine), "atc-router");
    assert_eq!(
        setup_panel::choice(sim, ConfigKind::Material),
        "default stock (built-in)"
    );
    assert_eq!(setup_panel::entries(sim, ConfigKind::Material).len(), 2);

    assert_eq!(
        ask(&mut h, Intent::Choose(ConfigKind::Machine, 1)),
        [ClientMessage::Configure {
            job: None,
            machine: Some("hobby-router".to_owned()),
            tools: None,
            material: None
        }]
    );
    assert_eq!(
        ask(&mut h, Intent::Choose(ConfigKind::Material, 1)),
        [ClientMessage::Configure {
            job: None,
            machine: None,
            tools: None,
            material: Some("pine".to_owned())
        }]
    );
    assert!(
        ask(&mut h, Intent::Choose(ConfigKind::Tools, 0)).is_empty(),
        "the entry in use"
    );
    assert!(
        ask(&mut h, Intent::Choose(ConfigKind::Tools, 9)).is_empty(),
        "no such entry"
    );

    assert_eq!(key_intent(KeyCode::KeyR, false), Some(Intent::Reload));
    assert_eq!(key_intent(KeyCode::KeyP, false), Some(Intent::ToggleSetup));
    assert_eq!(ask(&mut h, Intent::Reload), [ClientMessage::Reload]);
}

#[test]
fn c23_a_live_run_disables_the_choices_and_reload() {
    let mut h = Harness::new();
    h.event(NetEvent::Connected);
    h.feed(atc_hello(Source::Live));
    assert!(!h.sim().configurable());
    assert!(ask(&mut h, Intent::Choose(ConfigKind::Machine, 1)).is_empty());
    assert!(ask(&mut h, Intent::Reload).is_empty());
    assert_eq!(LIVE_ONLY, "live run: not available");
}

#[test]
fn c24_a_config_error_shows_until_the_next_hello_and_keeps_the_scene() {
    let mut h = Harness::new();
    h.event(NetEvent::Connected);
    h.feed(atc_hello(Source::Recorded));
    h.feed(position(S, 10.0, 20.0, -1.0));
    let before = slots(&mut h).len();
    let text = "config/materials/pine.toml:10:13: `thickness` is -3 mm; allowed: above 0 and at most 1000 mm";
    h.feed(ServerMessage::Error {
        code: ErrorCode::Config,
        text: text.to_owned(),
    });
    assert_eq!(
        setup_panel::status(h.sim()),
        (Status::Error, text.to_owned())
    );
    assert_eq!(h.sim().error, None, "not the stream's error chip");
    assert_eq!(slots(&mut h).len(), before);
    assert_eq!(h.sim().position.x, 10.0);
    assert_eq!(
        h.sim().info.as_ref().unwrap().config.machine.as_deref(),
        Some("atc-router")
    );

    h.feed(manual_hello());
    assert_eq!(
        setup_panel::status(h.sim()),
        (Status::Loaded, "loaded".to_owned())
    );
}

#[test]
fn c25_a_magazine_of_six_slots_has_six_markers_at_the_rack_and_manual_has_none() {
    let mut h = Harness::new();
    h.event(NetEvent::Connected);
    h.feed(atc_hello(Source::Recorded));
    let shown = slots(&mut h);
    assert_eq!(shown.len(), 6);
    for (index, (slot, transform)) in shown.iter().enumerate() {
        let n = index as u32 + 1;
        assert_eq!((slot.slot, slot.tool), (n, ToolNumber(n)));
        let expected = [150.0 + 50.0 * index as f32, 380.0, -40.0];
        for (got, want) in transform.translation.to_array().iter().zip(expected) {
            assert!(
                (got - want).abs() <= 0.001,
                "slot {n}: {:?}",
                transform.translation
            );
        }
        assert!(!slot.highlighted);
    }
    assert_eq!(shown[2].0.shape, Tool::ball(Mm(6.0)).unwrap());
    assert_eq!(shown[4].0.shape.kind(), ToolKind::V);
    assert_eq!(shown[4].0.shape.angle(), Some(Degrees(60.0)));
    assert_eq!(shown[1].0.shape.diameter(), Mm(3.0));

    h.feed(manual_hello());
    assert!(slots(&mut h).is_empty(), "a manual changer has no rack");
    assert!(setup_panel::magazine_rows(h.sim()).is_empty());
}

#[test]
fn c26_a_change_highlights_its_slot_counts_down_and_ends_at_the_tool() {
    let mut h = Harness::new();
    h.event(NetEvent::Connected);
    h.feed(atc_hello(Source::Recorded));
    h.feed(ServerMessage::Tool {
        programmed: None,
        at_ns: Ns(S),
        tool: ToolNumber(1),
    });
    h.feed(position(10 * S, 1.0, 1.0, 0.0));
    h.feed(tool_change(10 * S, 1, 3, Some(3), 8 * S));
    let highlighted: Vec<u32> = slots(&mut h)
        .iter()
        .filter(|(slot, _)| slot.highlighted)
        .map(|(slot, _)| slot.slot)
        .collect();
    assert_eq!(highlighted, [3]);
    assert_eq!(
        setup_panel::change_line(h.sim()).as_deref(),
        Some("Tool change T1 -> T3, 8.0 s")
    );
    assert_eq!(
        setup_panel::magazine_rows(h.sim())[2],
        ("3: T3 6 mm ball".to_owned(), true)
    );
    h.feed(position(14_800_000_000, 1.0, 1.0, 0.0));
    assert_eq!(
        setup_panel::change_line(h.sim()).as_deref(),
        Some("Tool change T1 -> T3, 3.2 s")
    );
    assert_eq!(
        current_tool(h.sim()),
        Tool::flat(Mm(6.0)).unwrap(),
        "the old tool while waiting"
    );

    h.feed(ServerMessage::Tool {
        programmed: None,
        at_ns: Ns(18 * S),
        tool: ToolNumber(3),
    });
    assert_eq!(current_tool(h.sim()), Tool::ball(Mm(6.0)).unwrap());
    assert!(slots(&mut h).iter().all(|(slot, _)| !slot.highlighted));
    assert_eq!(setup_panel::change_line(h.sim()), None);
    assert_eq!(readout::tool(h.sim()), "T3");

    // A Reset during a change clears the highlight; the repeated ToolChange of a seek into the wait sets it again.
    h.feed(tool_change(20 * S, 3, 2, Some(2), 8 * S));
    h.feed(ServerMessage::Reset { at_ns: Ns(5 * S) });
    assert!(slots(&mut h).iter().all(|(slot, _)| !slot.highlighted));
    h.feed(ServerMessage::Reset { at_ns: Ns(22 * S) });
    h.feed(tool_change(22 * S, 3, 2, Some(2), 6 * S));
    let highlighted: Vec<u32> = slots(&mut h)
        .iter()
        .filter(|(slot, _)| slot.highlighted)
        .map(|(slot, _)| slot.slot)
        .collect();
    assert_eq!(highlighted, [2]);
}

#[test]
fn c27_the_tool_table_lists_every_tool_by_number_and_warnings_newest_first() {
    let mut h = Harness::new();
    h.event(NetEvent::Connected);
    h.feed(atc_hello(Source::Recorded));
    h.feed(ServerMessage::Tool {
        programmed: None,
        at_ns: Ns(S),
        tool: ToolNumber(5),
    });
    let rows = setup_panel::tool_rows(h.sim());
    let numbers: Vec<&str> = rows.iter().map(|row| row.number.as_str()).collect();
    assert_eq!(numbers, ["T1", "T2", "T3", "T4", "T5", "T6"]);
    let five = &rows[4];
    assert_eq!(
        (
            five.name.as_str(),
            five.kind_and_size.as_str(),
            five.flutes.as_str(),
            five.length.as_str()
        ),
        ("Tool 5", "V 60 deg 10 mm", "2", "20 mm")
    );
    assert_eq!(rows[2].kind_and_size, "ball 6 mm");
    assert_eq!(rows.iter().filter(|row| row.current).count(), 1);
    assert!(rows[4].current);

    // Hello's own warning, then stream warnings, newest first; a warning does not stop playback.
    assert_eq!(
        setup_panel::warning_lines(h.sim()),
        ["00:00.0 atc-router.toml: slot 6 holds tool 9"]
    );
    h.feed(ServerMessage::State {
        playing: true,
        speed: machsim_core::stream::SpeedFactor::Factor(1.0),
        at_ns: Ns(S),
    });
    h.feed(ServerMessage::Warning {
        at_ns: Ns(12 * S),
        code: WarningCode::UnknownTool,
        text: "tool 7 is not in the tool library".to_owned(),
    });
    assert!(h.sim().playing);
    assert_eq!(
        setup_panel::warning_lines(h.sim())[0],
        "00:12.0 tool 7 is not in the tool library"
    );
    assert_eq!(setup_panel::status(h.sim()).0, Status::Warnings);
    for n in 0..60 {
        h.feed(ServerMessage::Warning {
            at_ns: Ns(20 * S + n),
            code: WarningCode::NotInMagazine,
            text: format!("w{n}"),
        });
    }
    let lines = setup_panel::warning_lines(h.sim());
    assert_eq!(lines.len(), WARNINGS_CAP);
    assert!(lines[0].ends_with("w59"), "{}", lines[0]);
}

#[test]
fn c28_the_panels_keep_their_content_when_disconnected_and_the_next_hello_replaces_it() {
    let mut h = Harness::new();
    h.event(NetEvent::Connected);
    h.feed(atc_hello(Source::Recorded));
    assert_eq!(setup_panel::heading(h.sim()), "Setup");
    h.event(NetEvent::Closed);
    assert_eq!(h.sim().connection, Connection::Disconnected);
    assert_eq!(setup_panel::heading(h.sim()), "Setup (Disconnected)");
    assert_eq!(setup_panel::tool_rows(h.sim()).len(), 6);
    assert_eq!(slots(&mut h).len(), 6);

    h.event(NetEvent::Connected);
    h.feed(manual_hello());
    assert_eq!(setup_panel::heading(h.sim()), "Setup");
    assert!(setup_panel::tool_rows(h.sim()).is_empty());
    assert!(slots(&mut h).is_empty());
    assert!(setup_panel::warning_lines(h.sim()).is_empty());

    // Another format: the b9zd message, nothing more interpreted.
    h.event(NetEvent::Unsupported {
        found: 4,
        supported: 18,
    });
    assert_eq!(
        readout::status(h.sim()),
        "stream format 4 not supported, this app speaks 18"
    );
}

#[test]
fn c15_the_stock_is_drawn_in_the_material_colour_and_the_built_in_stock_in_wood() {
    use machsim_app::scene::StockGeometry;
    use machsim_app::stock::material_colour;
    use machsim_app::stock_mesh::TOP_COLOUR;
    use machsim_core::stream::MaterialInfo;

    let with_material = |material: Option<MaterialInfo>| {
        let ServerMessage::Hello {
            format_version,
            source,
            machine,
            duration_ns,
            controls,
            tools,
            config,
            available,
            changer,
            warnings,
            ..
        } = atc_hello(Source::Recorded)
        else {
            unreachable!()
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
            stock: Some(crate::support::default_stock_info()),
            tools,
            config,
            available,
            changer,
            material,
            warnings,
            probes: machsim_core::probe::Probes::default(),
            program: None,
            sheet: None,
            library: None,
            machine_tools: None,
        }
    };
    let top_colour = |h: &mut Harness| {
        h.app.update();
        let geometry = h.app.world().resource::<StockGeometry>();
        let colour = geometry.top.as_ref().unwrap().colours[0];
        let side = geometry.sides.as_ref().unwrap().colours[0];
        (colour, side)
    };
    assert_eq!(
        material_colour("#9fd3e6"),
        Some([159.0 / 255.0, 211.0 / 255.0, 230.0 / 255.0])
    );
    assert_eq!(material_colour("blue"), None);

    let mut h = Harness::new();
    h.event(NetEvent::Connected);
    h.feed(with_material(Some(MaterialInfo {
        name: "Acrylic".to_owned(),
        color: "#9fd3e6".to_owned(),
    })));
    let (top, side) = top_colour(&mut h);
    let acrylic = material_colour("#9fd3e6").unwrap();
    assert_eq!(
        top,
        [acrylic[0], acrylic[1], acrylic[2], 1.0],
        "the uncut top is the material colour"
    );
    assert!(
        side[2] > side[0],
        "the sides are a shade of the blue material: {side:?}"
    );

    h.feed(with_material(None));
    let (top, _) = top_colour(&mut h);
    assert_eq!(
        top,
        [TOP_COLOUR[0], TOP_COLOUR[1], TOP_COLOUR[2], 1.0],
        "built-in stock: wood"
    );
}
