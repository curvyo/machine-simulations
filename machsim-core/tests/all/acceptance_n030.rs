//! Black-box acceptance tests of spec n030 (`specs/n030-tool-length-sensor/specification.md`), the core part: criteria
//! 1 to 3 (configuration), 5 to 7 (contact model, rule file, transitions) and 16 (stream format 4). Written from the
//! specification and its example values before the implementation was read; expected values are the spec's numbers,
//! never computed by the code under test.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::float_cmp,
    clippy::cast_possible_truncation,
    clippy::cast_precision_loss,
    clippy::cast_possible_wrap,
    clippy::cast_sign_loss,
    clippy::too_many_lines,
    clippy::many_single_char_names
)]

use std::path::{Path, PathBuf};

use machsim_core::config::{parse_machine, parse_material, parse_tools, probes_of};
use machsim_core::probe::{ContactModel, Probes, Rules, ToolSetter, TouchPlate, transitions};
use machsim_core::stream::{WarningCode, decode_server, encode_server};
use machsim_core::{AxisMask, FirmwareEvent, Machine, Mm, Ns, ToolNumber};

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("..")
}

fn read(relative: &str) -> String {
    std::fs::read_to_string(root().join(relative)).unwrap()
}

fn near(actual: f64, expected: f64) -> bool {
    (actual - expected).abs() < 1e-9
}

/// The probe-router example with one line replaced (`from` must occur once), for the error cases.
fn probe_router_with(from: &str, to: &str) -> String {
    let text = read("config/machines/probe-router.toml");
    assert_eq!(text.matches(from).count(), 1, "{from:?} must occur once");
    text.replacen(from, to, 1)
}

// ---------------------------------------------------------------------------------------------------------------------
// Criterion 1: the example files load with the example values; the shipped files keep gauge 0 and stock top 0.

#[test]
fn c1_the_three_example_files_load_with_the_example_values() {
    let machine = parse_machine(
        "config/machines/probe-router.toml",
        &read("config/machines/probe-router.toml"),
    )
    .unwrap();
    let setter = machine.setter.expect("setter");
    assert!(near(setter.x.0, 280.0) && near(setter.y.0, 160.0));
    assert!(near(setter.diameter.0, 10.0) && near(setter.top_z.0, -70.0));
    let plate = machine.plate.expect("plate");
    assert!(near(plate.x.0, 20.0) && near(plate.y.0, 20.0));
    assert!(
        near(plate.width.0, 30.0) && near(plate.depth.0, 30.0) && near(plate.thickness.0, 10.0)
    );

    let tools = parse_tools(
        "config/tools/probe-tools.toml",
        &read("config/tools/probe-tools.toml"),
    )
    .unwrap()
    .tools;
    assert!(near(tools.gauge_length(Some(ToolNumber(1))).0, 40.0));
    assert!(near(tools.gauge_length(Some(ToolNumber(2))).0, 32.5));

    let material = parse_material(
        "config/materials/pine-probe.toml",
        &read("config/materials/pine-probe.toml"),
    )
    .unwrap();
    assert!(near(material.bounds.x0.0, 0.0) && near(material.bounds.x1.0, 100.0));
    assert!(near(material.bounds.y0.0, 0.0) && near(material.bounds.y1.0, 60.0));
    assert!(near(material.bounds.top_z.0, -60.0));
    assert!(near(material.bounds.bottom_z.0, -80.0));
}

#[test]
fn c1_every_shipped_file_of_the_earlier_stories_keeps_gauge_zero_and_stock_top_zero() {
    for stem in ["atc-tools", "hobby-tools"] {
        let name = format!("config/tools/{stem}.toml");
        let library = parse_tools(&name, &read(&name)).unwrap();
        for (number, _) in library.tools.entries() {
            assert!(
                near(library.tools.gauge_length(Some(number)).0, 0.0),
                "{name}: tool {number:?} has a gauge length"
            );
        }
    }
    for stem in ["pine", "acrylic"] {
        let name = format!("config/materials/{stem}.toml");
        let material = parse_material(&name, &read(&name)).unwrap();
        assert!(near(material.bounds.top_z.0, 0.0), "{name}: top is not 0");
    }
    // Spec zr2q part B gives `atc-router` a tool setter (its macro measures on it); `hobby-router` stays without pads.
    let name = "config/machines/hobby-router.toml";
    let machine = parse_machine(name, &read(name)).unwrap();
    assert!(
        machine.setter.is_none() && machine.plate.is_none(),
        "{name}"
    );
}

// ---------------------------------------------------------------------------------------------------------------------
// Criterion 2: a value out of range, a wrong type or an unknown key is one error naming file, line, key and range.

fn error_line(text: &str) -> (usize, String) {
    let error = parse_machine("bad-probe-router.toml", text).unwrap_err();
    assert!(
        error
            .to_string()
            .starts_with(&format!("bad-probe-router.toml:{}:", error.line)),
        "{error}"
    );
    (error.line, error.message)
}

#[test]
fn c2_setter_diameter_zero_is_an_error_on_line_29() {
    let (line, message) = error_line(&probe_router_with("diameter = 10", "diameter = 0"));
    assert_eq!(line, 29);
    assert!(message.contains("diameter"), "{message}");
}

#[test]
fn c2_plate_width_501_is_an_error_on_line_36() {
    let (line, message) = error_line(&probe_router_with("width = 30", "width = 501"));
    assert_eq!(line, 36);
    assert!(message.contains("width"), "{message}");
}

#[test]
fn c2_plate_thickness_zero_is_an_error_on_line_38() {
    let (line, message) = error_line(&probe_router_with("thickness = 10", "thickness = 0"));
    assert_eq!(line, 38);
    assert!(message.contains("thickness"), "{message}");
}

#[test]
fn c2_setter_x_of_the_wrong_type_is_an_error_on_line_27() {
    let (line, message) = error_line(&probe_router_with("x = 280", "x = \"280\""));
    assert_eq!(line, 27);
    assert!(message.contains('x'), "{message}");
}

#[test]
fn c2_an_unknown_key_in_the_setter_table_is_an_error_on_its_line() {
    let text = probe_router_with("top_z = -70", "top_z = -70\ncolour = \"grey\"");
    let (line, message) = error_line(&text);
    assert_eq!(line, 31);
    assert!(message.contains("colour"), "{message}");
}

fn tools_error(text: &str) -> (usize, String) {
    let error = parse_tools("bad-probe-tools.toml", text).unwrap_err();
    assert!(
        error
            .to_string()
            .starts_with(&format!("bad-probe-tools.toml:{}:", error.line)),
        "{error}"
    );
    (error.line, error.message)
}

#[test]
fn c2_gauge_length_minus_one_is_an_error_on_the_gauge_line() {
    let text =
        read("config/tools/probe-tools.toml").replacen("gauge_length = 40", "gauge_length = -1", 1);
    let (line, message) = tools_error(&text);
    assert_eq!(line, 11);
    assert!(message.contains("gauge_length"), "{message}");
}

#[test]
fn c2_gauge_length_501_is_an_error_on_the_gauge_line() {
    let text = read("config/tools/probe-tools.toml").replacen(
        "gauge_length = 32.5",
        "gauge_length = 501",
        1,
    );
    let (line, message) = tools_error(&text);
    assert_eq!(line, 18);
    assert!(message.contains("gauge_length"), "{message}");
}

// ---------------------------------------------------------------------------------------------------------------------
// Criterion 3: a plate without a stock loads, warns once and never triggers.

#[test]
fn c3_a_plate_without_a_stock_warns_once_and_is_left_out() {
    let machine = parse_machine(
        "config/machines/probe-router.toml",
        &read("config/machines/probe-router.toml"),
    )
    .unwrap();
    let (probes, warnings) = probes_of("probe-router.toml", &machine, None);
    assert!(probes.plate.is_none());
    assert!(probes.setter.is_some(), "the setter stays");
    let plate_warnings = warnings
        .iter()
        .filter(|w| w.code == WarningCode::PlateWithoutStock)
        .count();
    assert_eq!(plate_warnings, 1, "{warnings:?}");
    assert_eq!(warnings.len(), 1, "{warnings:?}");
}

// ---------------------------------------------------------------------------------------------------------------------
// The example machine, tools and stock as the contact model sees them.

struct Example {
    machine: Machine,
    tools: machsim_core::cut::ToolTable,
    rules: Rules,
    model: ContactModel,
}

fn example() -> Example {
    let config = parse_machine(
        "config/machines/probe-router.toml",
        &read("config/machines/probe-router.toml"),
    )
    .unwrap();
    let tools = parse_tools(
        "config/tools/probe-tools.toml",
        &read("config/tools/probe-tools.toml"),
    )
    .unwrap()
    .tools;
    let material = parse_material(
        "config/materials/pine-probe.toml",
        &read("config/materials/pine-probe.toml"),
    )
    .unwrap();
    let (probes, warnings) = probes_of("probe-router.toml", &config, Some(material.bounds.top_z));
    assert!(warnings.is_empty());
    let model = ContactModel::new(&config.machine, probes, &tools).expect("a model");
    Example {
        machine: config.machine,
        tools,
        rules: model.rules(),
        model,
    }
}

fn at(x: f64, y: f64, z: f64) -> [Mm; 3] {
    [Mm(x), Mm(y), Mm(z)]
}

// ---------------------------------------------------------------------------------------------------------------------
// Criterion 5: the contact model's thresholds on the example values.

#[test]
fn c5_setter_triggers_at_the_tool_length_threshold_and_not_one_step_above() {
    let e = example();
    let t1 = Some(ToolNumber(1));
    let t2 = Some(ToolNumber(2));
    assert!(e.model.triggered(t1, at(280.0, 160.0, -30.000)));
    assert!(!e.model.triggered(t1, at(280.0, 160.0, -29.996)));
    assert!(e.model.triggered(t2, at(280.0, 160.0, -37.500)));
    assert!(!e.model.triggered(t2, at(280.0, 160.0, -37.496)));
    assert!(e.model.triggered(None, at(280.0, 160.0, -70.000)));
    assert!(!e.model.triggered(None, at(280.0, 160.0, -69.996)));
}

#[test]
fn c5_plate_triggers_for_t1_at_minus_ten_and_not_one_step_above() {
    let e = example();
    let t1 = Some(ToolNumber(1));
    assert!(e.model.triggered(t1, at(20.0, 20.0, -10.000)));
    assert!(!e.model.triggered(t1, at(20.0, 20.0, -9.996)));
}

#[test]
fn c5_the_setter_edge_is_five_mm_from_its_centre() {
    let e = example();
    let t1 = Some(ToolNumber(1));
    assert!(!e.model.triggered(t1, at(285.004, 160.0, -30.000)));
    assert!(!e.model.triggered(t1, at(285.004, 160.0, -60.000)));
    assert!(e.model.triggered(t1, at(284.996, 160.0, -30.000)));
}

#[test]
fn c5_the_plate_edge_is_at_x_five() {
    let e = example();
    let t1 = Some(ToolNumber(1));
    assert!(e.model.triggered(t1, at(5.0, 20.0, -10.000)));
    assert!(!e.model.triggered(t1, at(4.996, 20.0, -10.000)));
}

#[test]
fn c5_a_triggered_position_with_no_pad_under_it_stays_open() {
    let e = example();
    // Far from both pads, far below both tops.
    assert!(
        !e.model
            .triggered(Some(ToolNumber(1)), at(150.0, 90.0, -90.0))
    );
    assert!(!e.model.triggered(None, at(150.0, 90.0, -90.0)));
}

// ---------------------------------------------------------------------------------------------------------------------
// Criterion 6: the rule file has the expected lines and thresholds, and agrees with the contact function.

#[test]
fn c6_the_rule_file_has_one_disc_and_one_box_per_tool_and_tool_zero_with_the_spec_thresholds() {
    let e = example();
    let text = e.rules.text();
    let mut lines = text.lines();
    assert_eq!(lines.next(), Some("machsim-probe 1"));
    let rule_lines: Vec<&str> = lines.collect();
    let discs: Vec<&&str> = rule_lines
        .iter()
        .filter(|l| l.starts_with("disc "))
        .collect();
    let boxes: Vec<&&str> = rule_lines
        .iter()
        .filter(|l| l.starts_with("box "))
        .collect();
    assert_eq!(discs.len(), 3, "{text}");
    assert_eq!(boxes.len(), 3, "{text}");
    let threshold =
        |line: &str| -> i64 { line.split_whitespace().last().unwrap().parse().unwrap() };
    let tool_of = |line: &str| -> u32 { line.split_whitespace().nth(1).unwrap().parse().unwrap() };
    let disc_z: Vec<(u32, i64)> = discs.iter().map(|l| (tool_of(l), threshold(l))).collect();
    assert!(disc_z.contains(&(1, -7500)), "{disc_z:?}");
    assert!(disc_z.contains(&(2, -9375)), "{disc_z:?}");
    assert!(disc_z.contains(&(0, -17500)), "{disc_z:?}");
    let box_z: Vec<(u32, i64)> = boxes.iter().map(|l| (tool_of(l), threshold(l))).collect();
    assert!(box_z.contains(&(1, -2500)), "{box_z:?}");
}

#[test]
fn c6_the_contact_function_and_the_rule_lines_agree_on_100000_fixed_seed_positions() {
    let e = example();
    // A fixed-seed generator (splitmix64); positions are whole steps at 250 steps/mm, X 0..300, Y 0..180, Z -100..0.
    let mut state: u64 = 0x5EED_0006;
    let mut next = |bound: i64| -> i64 {
        state = state.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = state;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^= z >> 31;
        (z % bound as u64) as i64
    };
    for tool in [None, Some(ToolNumber(1)), Some(ToolNumber(2))] {
        let mut disagreements = 0;
        for _ in 0..100_000 {
            let steps = [
                next(300 * 250 + 1),
                next(180 * 250 + 1),
                -next(100 * 250 + 1),
            ];
            let position = [
                Mm(steps[0] as f64 / 250.0),
                Mm(steps[1] as f64 / 250.0),
                Mm(steps[2] as f64 / 250.0),
            ];
            if e.model.triggered(tool, position)
                != e.rules.level(tool, steps.map(machsim_core::Steps))
            {
                disagreements += 1;
            }
        }
        assert_eq!(disagreements, 0, "tool {tool:?}");
    }
}

// ---------------------------------------------------------------------------------------------------------------------
// Criterion 7: level transitions from an event stream; none without probes.

/// Steps from the current position to `target` (steps), one axis after the other (X, Y, Z), one step per microsecond.
fn move_to(events: &mut Vec<FirmwareEvent>, clock: &mut u64, now: &mut [i64; 3], target: [i64; 3]) {
    for axis in 0..3 {
        while now[axis] != target[axis] {
            let negative = target[axis] < now[axis];
            now[axis] += if negative { -1 } else { 1 };
            *clock += 1_000;
            events.push(FirmwareEvent::Step {
                at: Ns(*clock),
                axes: AxisMask(1 << axis),
                negative: AxisMask(if negative { 1 << axis } else { 0 }),
            });
        }
    }
}

#[test]
fn c7_transitions_give_the_step_index_and_tick_of_each_level_change() {
    let e = example();
    let mut events = vec![FirmwareEvent::ToolChanged {
        at: Ns(0),
        tool: ToolNumber(1),
    }];
    let mut clock = 0_u64;
    let mut now = [0_i64; 3];
    // Over the setter at Z 0 (tip -40, above the pad top -70: no contact), down to Z -100 (tip -140) and up to Z -20.
    move_to(&mut events, &mut clock, &mut now, [70_000, 40_000, 0]);
    move_to(&mut events, &mut clock, &mut now, [70_000, 40_000, -25_000]);
    move_to(&mut events, &mut clock, &mut now, [70_000, 40_000, -5_000]);
    // Z in steps after each event: contact while Z <= -7500 (tip at or below -70), released at the first step above it.
    let mut z = 0_i64;
    let mut z_after = Vec::new();
    for event in &events {
        if let FirmwareEvent::Step { axes, negative, .. } = event
            && axes.0 & 0b100 != 0
        {
            z += if negative.0 & 0b100 != 0 { -1 } else { 1 };
        }
        z_after.push(z);
    }
    let down_trigger = z_after.iter().position(|&z| z == -7_500).unwrap();
    let up_release = (down_trigger..z_after.len())
        .find(|&i| z_after[i] == -7_499)
        .unwrap();
    let found = transitions(&e.rules, &e.machine, &events).unwrap();
    assert_eq!(found.len(), 2, "{found:?}");
    assert!(found[0].triggered && !found[1].triggered);
    assert_eq!(found[0].index, down_trigger);
    assert_eq!(found[0].at, events[down_trigger].at());
    assert_eq!(found[1].index, up_release, "release index");
    assert_eq!(found[1].at, events[up_release].at());
}

#[test]
fn c7_a_stream_without_probes_in_the_config_yields_no_transitions() {
    let e = example();
    let mut events = vec![FirmwareEvent::ToolChanged {
        at: Ns(0),
        tool: ToolNumber(1),
    }];
    let mut clock = 0_u64;
    let mut now = [0_i64; 3];
    move_to(&mut events, &mut clock, &mut now, [70_000, 40_000, -10_000]);
    assert!(ContactModel::new(&e.machine, Probes::default(), &e.tools).is_none());
    assert!(
        transitions(&Rules::default(), &e.machine, &events)
            .unwrap()
            .is_empty()
    );
}

// ---------------------------------------------------------------------------------------------------------------------
// Criterion 16: every format 4 message round-trips as one line; format 1 to 3 fails naming both versions.

fn probes() -> Probes {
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
}

fn hello(format_version: u32) -> machsim_core::stream::ServerMessage {
    use machsim_core::changer::{ChangerKind, Slot};
    use machsim_core::stream::{
        Available, AxisTravel, ChangerInfo, ConfigNames, Control, MachineInfo, ServerMessage,
        Source, ToolInfo, ToolShape,
    };
    ServerMessage::Hello {
        machine_facts: None,
        sender: None,
        run: None,
        controllers: Vec::new(),
        programs: machsim_core::stream::Programs::default(),
        sheet: None,
        library: None,
        job: machsim_core::job::JobInfo::default(),
        live: None,
        format_version,
        source: Source::Live,
        machine: MachineInfo {
            kind: machsim_core::MachineKind::Mill,
            laser: None,
            phantom_z: false,
            table: machsim_core::Machine::generic_3axis().table(),
            switches: Vec::new(),
            name: "Probe router".to_owned(),
            axes: vec![
                AxisTravel {
                    min: Mm(0.0),
                    max: Mm(300.0),
                },
                AxisTravel {
                    min: Mm(0.0),
                    max: Mm(180.0),
                },
                AxisTravel {
                    min: Mm(-100.0),
                    max: Mm(0.0),
                },
            ],
        },
        duration_ns: None,
        controls: vec![Control::Play],
        stock: None,
        tools: vec![
            ToolInfo {
                number: ToolNumber(1),
                kind: ToolShape::Flat,
                diameter: Mm(6.0),
                angle: None,
                name: Some("Flat end mill 6 mm".to_owned()),
                flutes: None,
                length: None,
                gauge_length: Mm(40.0),
            },
            ToolInfo {
                number: ToolNumber(2),
                kind: ToolShape::Flat,
                diameter: Mm(3.0),
                angle: None,
                name: None,
                flutes: None,
                length: None,
                gauge_length: Mm(32.5),
            },
        ],
        config: ConfigNames {
            job: None,
            machine: Some("probe-router".to_owned()),
            tools: Some("probe-tools".to_owned()),
            material: Some("pine-probe".to_owned()),
        },
        available: Available {
            laser_machines: Vec::new(),
            jobs: Vec::new(),
            scenarios: Vec::new(),
            machines: vec!["probe-router".to_owned()],
            tools: vec!["probe-tools".to_owned()],
            materials: vec!["pine-probe".to_owned()],
            machine_tools: Vec::new(),
        },
        changer: ChangerInfo {
            kind: ChangerKind::Manual,
            change_time_ns: Ns(0),
            slots: vec![Slot {
                slot: 1,
                tool: ToolNumber(1),
            }],
            rack: None,
        },
        material: None,
        warnings: Vec::new(),
        probes: probes(),
        program: None,
        machine_tools: None,
    }
}

#[test]
fn c16_every_format_4_message_round_trips_as_one_line() {
    use machsim_core::stream::ServerMessage;
    let messages = [
        hello(18),
        ServerMessage::Probe {
            at_ns: Ns(468_750_000),
            triggered: true,
        },
        ServerMessage::Probe {
            at_ns: Ns(123),
            triggered: false,
        },
        ServerMessage::Reset { at_ns: Ns(0) },
    ];
    for message in messages {
        let line = encode_server(&message);
        assert!(!line.contains('\n'), "{line}");
        let back = decode_server(1, &line).unwrap().expect("a message");
        assert_eq!(back, message, "{line}");
    }
}

#[test]
fn c16_a_hello_of_format_1_to_4_fails_naming_the_found_and_the_supported_version() {
    for found in 1..=4_u32 {
        let line = encode_server(&hello(found));
        let error = decode_server(1, &line).unwrap_err().to_string();
        assert!(error.contains(&format!("format {found}")), "{error}");
        assert!(error.contains("this build speaks 18"), "{error}");
    }
}

// ---------------------------------------------------------------------------------------------------------------------
// Recorded runs (tests/fixtures, README "Tool length"): criteria 10, 11, 13 and 14 on the event files, and the edges of
// the contact model. The stock is the one of `pine-probe`; the library is `probe-tools` unless a test says otherwise.

use crate::support::fixture;
use machsim_core::cut::StockRun;
use machsim_core::stock::Stock;
use machsim_core::{ClockRate, parse_events};

fn machine() -> Machine {
    parse_machine(
        "config/machines/probe-router.toml",
        &read("config/machines/probe-router.toml"),
    )
    .unwrap()
    .machine
}

fn tools(text: &str) -> machsim_core::cut::ToolTable {
    parse_tools("probe-tools.toml", text).unwrap().tools
}

fn probe_tools() -> String {
    read("config/tools/probe-tools.toml")
}

fn pine_stock() -> Stock {
    let material = parse_material(
        "config/materials/pine-probe.toml",
        &read("config/materials/pine-probe.toml"),
    )
    .unwrap();
    Stock::new(material.bounds, material.cell).unwrap()
}

/// The stock after the whole event list, with `library` as the tool table.
fn replay(events: &[FirmwareEvent], library: &str) -> Stock {
    let mut run = StockRun::new(&machine(), pine_stock(), tools(library));
    run.feed(events).unwrap();
    run.stock().clone()
}

fn record(name: &str) -> Vec<FirmwareEvent> {
    parse_events(&fixture(name), ClockRate::GRBLHAL_SIM).unwrap()
}

fn distance_to_segment(px: f64, py: f64, x0: f64, y0: f64, x1: f64, y1: f64) -> f64 {
    let (dx, dy) = (x1 - x0, y1 - y0);
    let t = (((px - x0) * dx + (py - y0) * dy) / (dx * dx + dy * dy)).clamp(0.0, 1.0);
    let (qx, qy) = (x0 + t * dx, y0 + t * dy);
    ((px - qx).powi(2) + (py - qy).powi(2)).sqrt()
}

/// Every cell whose centre is within `reach` mm of the line Y `y` from X 33 to X 67 (away from the run-on ends).
fn cells_along(stock: &Stock, y: f64, reach: f64) -> Vec<(f64, f64, f64)> {
    let mut out = Vec::new();
    for i in 0..stock.nx() {
        for j in 0..stock.ny() {
            let (cx, cy) = stock.cell_centre(i, j);
            if (33.0..=67.0).contains(&cx.0) && (cy.0 - y).abs() <= reach {
                let top = stock.top().to_mm().0;
                out.push((cx.0, cy.0, top - stock.height(i, j).unwrap().to_mm().0));
            }
        }
    }
    out
}

/// Criterion 10: the measuring program on the recorded run cuts 2.000 mm along Y 40 and 1.000 mm along Y 50 and nothing
/// else; the recorded probe transcript holds the three contact heights; six `P` lines.
#[test]
fn c10_the_measuring_program_cuts_two_and_one_mm_and_nothing_else() {
    let events = record("tool-length.events.txt.gz");
    let transcript = fixture("tool-length.transcript.txt");
    for line in ["-10.000", "-30.000", "-37.500"] {
        assert!(transcript.contains(line), "transcript lacks {line}");
    }
    let probes = events
        .iter()
        .filter(|e| matches!(e, FirmwareEvent::Probe { .. }))
        .count();
    assert_eq!(probes, 6);
    let stock = replay(&events, &probe_tools());
    for (x, y, d) in cells_along(&stock, 40.0, 1.0) {
        assert!((d - 2.0).abs() <= 0.01, "cut 1 at ({x}, {y}) is {d}");
    }
    for (x, y, d) in cells_along(&stock, 50.0, 1.0) {
        assert!((d - 1.0).abs() <= 0.01, "cut 2 at ({x}, {y}) is {d}");
    }
    let (mut checked, top) = (0, stock.top().to_mm().0);
    for i in 0..stock.nx() {
        for j in 0..stock.ny() {
            let (cx, cy) = stock.cell_centre(i, j);
            let far = distance_to_segment(cx.0, cy.0, 30.0, 40.0, 70.0, 40.0)
                .min(distance_to_segment(cx.0, cy.0, 30.0, 50.0, 70.0, 50.0));
            if far > 3.1 {
                checked += 1;
                let h = stock.height(i, j).unwrap().to_mm().0;
                assert!((h - top).abs() < 1e-9, "cell ({}, {}) was cut", cx.0, cy.0);
            }
        }
    }
    assert!(checked > 1000, "too few untouched cells checked: {checked}");
}

/// Criterion 11: a T2 gauge of 35.5 cuts cut 2 still 1.000 mm deep with the measuring program, and 4.000 mm with the
/// fixed program, which ignores the measurement; the fixed program with the unchanged library cuts the same stock.
#[test]
fn c11_a_wrong_gauge_shows_as_a_wrong_depth_only_without_measuring() {
    let wrong = probe_tools().replacen("gauge_length = 32.5", "gauge_length = 35.5", 1);
    assert_ne!(wrong, probe_tools());

    let measured = replay(&record("tool-length-t2-35.5.events.txt.gz"), &wrong);
    assert!(fixture("tool-length-t2-35.5.transcript.txt").contains("-34.500"));
    for (x, y, d) in cells_along(&measured, 50.0, 1.0) {
        assert!(
            (d - 1.0).abs() <= 0.01,
            "measured cut 2 at ({x}, {y}) is {d}"
        );
    }

    let fixed_events = record("tool-length-fixed.events.txt.gz");
    let fixed_wrong = replay(&fixed_events, &wrong);
    for (x, y, d) in cells_along(&fixed_wrong, 50.0, 1.0) {
        assert!((d - 4.0).abs() <= 0.01, "fixed cut 2 at ({x}, {y}) is {d}");
    }
    for (x, y, d) in cells_along(&fixed_wrong, 40.0, 1.0) {
        assert!((d - 2.0).abs() <= 0.01, "fixed cut 1 at ({x}, {y}) is {d}");
    }

    let right_fixed = replay(&fixed_events, &probe_tools());
    let right_measured = replay(&record("tool-length.events.txt.gz"), &probe_tools());
    assert_eq!(right_fixed.heights(), right_measured.heights());
}

/// Criterion 13: the `P` transitions in the recorded file are the core's own, at the same ticks, every one.
#[test]
fn c13_the_recorded_p_transitions_equal_the_cores_own() {
    let events = record("tool-length.events.txt.gz");
    let probes =
        ContactModel::new(&machine(), probes_of_example(), &tools(&probe_tools())).unwrap();
    let computed: Vec<(Ns, bool)> = transitions(&probes.rules(), &machine(), &events)
        .unwrap()
        .into_iter()
        .map(|t| (t.at, t.triggered))
        .collect();
    let recorded: Vec<(Ns, bool)> = events
        .iter()
        .filter_map(|e| match e {
            FirmwareEvent::Probe { at, triggered } => Some((*at, *triggered)),
            _ => None,
        })
        .collect();
    assert_eq!(recorded.len(), 6);
    assert_eq!(recorded, computed);
}

fn probes_of_example() -> Probes {
    let config = parse_machine(
        "config/machines/probe-router.toml",
        &read("config/machines/probe-router.toml"),
    )
    .unwrap();
    probes_of("probe-router.toml", &config, Some(Mm(-60.0))).0
}

/// Criterion 14 (recorded part): a run without pads has no `P` line, and an old event file without `P` still parses.
#[test]
fn c14_the_recorded_run_without_pads_has_no_probe_event_and_its_steps_are_as_recorded() {
    let events = record("3axis-fast-a.events.txt.gz");
    assert!(
        !events
            .iter()
            .any(|e| matches!(e, FirmwareEvent::Probe { .. }))
    );
    let steps = events
        .iter()
        .filter(|e| matches!(e, FirmwareEvent::Step { .. }))
        .count();
    assert_eq!(steps, 71_983);
}

/// Edge: a setter outside the table's travel loads and never triggers for a position inside the travel.
#[test]
fn edge_a_setter_outside_the_travel_loads_and_never_triggers_inside_it() {
    let text = read("config/machines/probe-router.toml").replacen("x = 280", "x = 310", 1);
    let config = parse_machine("probe-router-setter-outside.toml", &text).unwrap();
    let setter_only = Probes {
        setter: config.setter,
        plate: None,
    };
    let model = ContactModel::new(&config.machine, setter_only, &tools(&probe_tools())).unwrap();
    let mut state: u64 = 7;
    for _ in 0..20_000 {
        state = state
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        let x = (state >> 33) as f64 / (1_u64 << 31) as f64 * 300.0;
        let y = ((state >> 11) & 0xFFFF_FFFF) as f64 / 4_294_967_296.0 * 180.0;
        let z = -(((state >> 5) % 100_000) as f64) / 1000.0;
        assert!(
            !model.triggered(Some(ToolNumber(1)), at(x, y, z)),
            "({x}, {y}, {z})"
        );
    }
}

/// Edge: a plate thicker than the clearance (plate top above the table) triggers at any height in the travel over it.
#[test]
fn edge_a_plate_thicker_than_the_clearance_triggers_over_its_whole_travel() {
    let text =
        read("config/machines/probe-router.toml").replacen("thickness = 10", "thickness = 100", 1);
    let config = parse_machine("probe-router-thick-plate.toml", &text).unwrap();
    let (probes, _) = probes_of("probe-router-thick-plate.toml", &config, Some(Mm(-60.0)));
    let model = ContactModel::new(&config.machine, probes, &tools(&probe_tools())).unwrap();
    for z in [0.0, -50.0, -100.0] {
        assert!(
            model.triggered(Some(ToolNumber(1)), at(20.0, 20.0, z)),
            "z {z}"
        );
    }
    assert!(!model.triggered(Some(ToolNumber(1)), at(40.0, 20.0, 0.0)));
}

/// Edge: a tool number that is not in the library has gauge 0: the contact is the one of no tool.
#[test]
fn edge_a_tool_outside_the_library_has_gauge_zero() {
    let e = example();
    let missing = Some(ToolNumber(9));
    assert!(e.model.triggered(missing, at(280.0, 160.0, -70.0)));
    assert!(!e.model.triggered(missing, at(280.0, 160.0, -69.996)));
    assert_eq!(
        e.model.triggered(missing, at(20.0, 20.0, -50.0)),
        e.model.triggered(None, at(20.0, 20.0, -50.0))
    );
}

/// Edge: a move that never reaches the pad (tip 60 mm above it) produces no transition at all.
#[test]
fn edge_a_move_that_never_touches_produces_no_transition() {
    let e = example();
    let mut events = vec![FirmwareEvent::ToolChanged {
        at: Ns(0),
        tool: ToolNumber(1),
    }];
    let mut now = [0_i64; 3];
    let mut clock = 0_u64;
    move_to(&mut events, &mut clock, &mut now, [70_000, 40_000, 0]);
    move_to(&mut events, &mut clock, &mut now, [70_000, 40_000, -5_000]);
    assert!(
        transitions(&e.rules, &e.machine, &events)
            .unwrap()
            .is_empty()
    );
}
