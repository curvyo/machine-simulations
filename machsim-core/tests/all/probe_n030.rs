//! Spec n030 criteria 5 to 7 and the `P` event: the contact model and the rule file. Expected values are written by hand
//! from the example values of the spec.

use machsim_core::config::{parse_machine, parse_tools, probes_of};
use machsim_core::probe::ProbeError;
use machsim_core::probe::{ContactModel, transitions};
use machsim_core::{ClockRate, FirmwareEvent, Mm, Ns, Steps, ToolNumber, parse_events};

use crate::support::step;

fn model() -> ContactModel {
    let read = |path: &str| {
        std::fs::read_to_string(
            std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("..")
                .join(path),
        )
        .unwrap()
    };
    let machine =
        parse_machine("probe-router", &read("config/machines/probe-router.toml")).unwrap();
    let tools = parse_tools("probe-tools", &read("config/tools/probe-tools.toml"))
        .unwrap()
        .tools;
    let (probes, _) = probes_of("probe-router", &machine, Some(Mm(-60.0)));
    ContactModel::new(&machine.machine, probes, &tools).unwrap()
}

fn at(model: &ContactModel, tool: Option<u32>, x: f64, y: f64, z: f64) -> bool {
    model.triggered(tool.map(ToolNumber), [Mm(x), Mm(y), Mm(z)])
}

#[test]
fn c5_the_setter_triggers_at_the_tip_height_of_each_tool() {
    let m = model();
    assert!(at(&m, Some(1), 280.0, 160.0, -30.0));
    assert!(!at(&m, Some(1), 280.0, 160.0, -29.996));
    assert!(at(&m, Some(2), 280.0, 160.0, -37.5));
    assert!(!at(&m, Some(2), 280.0, 160.0, -37.496));
    assert!(at(&m, None, 280.0, 160.0, -70.0));
    assert!(!at(&m, None, 280.0, 160.0, -69.996));
    // A tool the library does not have has gauge 0, as no tool.
    assert!(at(&m, Some(9), 280.0, 160.0, -70.0));
    assert!(!at(&m, Some(9), 280.0, 160.0, -69.996));
}

#[test]
fn c5_the_plate_and_the_edges() {
    let m = model();
    assert!(at(&m, Some(1), 20.0, 20.0, -10.0));
    assert!(!at(&m, Some(1), 20.0, 20.0, -9.996));
    // 5.004 mm from the setter's centre is outside its 5 mm radius, 4.996 inside.
    assert!(!at(&m, Some(1), 285.004, 160.0, -30.0));
    assert!(at(&m, Some(1), 284.996, 160.0, -30.0));
    // The plate's edge at X 5 is in, 4.996 is out.
    assert!(at(&m, Some(1), 5.0, 20.0, -10.0));
    assert!(!at(&m, Some(1), 4.996, 20.0, -10.0));
    assert!(at(&m, Some(1), 35.0, 35.0, -10.0));
    assert!(!at(&m, Some(1), 35.004, 35.0, -10.0));
    // Nothing under the tool.
    assert!(!at(&m, Some(1), 150.0, 100.0, -100.0));
}

/// Reads the rule text the way the patched simulator does, and evaluates it with 128-bit arithmetic.
fn reference(text: &str, tool: u32, [x, y, z]: [i64; 3]) -> bool {
    let mut lines = text.lines();
    assert_eq!(lines.next(), Some("machsim-probe 1"));
    let rules: Vec<(&str, Vec<i64>)> = lines
        .map(|line| {
            let mut words = line.split_whitespace();
            let kind = words.next().unwrap();
            (kind, words.map(|w| w.parse().unwrap()).collect())
        })
        .collect();
    let number = i64::from(tool);
    let own = rules.iter().any(|(_, v)| v[0] == number);
    let wanted = if own { number } else { 0 };
    rules
        .iter()
        .filter(|(_, v)| v[0] == wanted)
        .any(|(kind, v)| {
            let inside = if *kind == "disc" {
                let (dx, dy) = (i128::from(x - v[1]), i128::from(y - v[2]));
                let (rx, ry) = (i128::from(v[3]), i128::from(v[4]));
                (dx * ry) * (dx * ry) + (dy * rx) * (dy * rx) <= (rx * ry) * (rx * ry)
            } else {
                v[1] <= x && x <= v[3] && v[2] <= y && y <= v[4]
            };
            inside && z <= v[5]
        })
}

#[test]
fn c6_the_rule_file_has_the_hand_computed_thresholds() {
    let text = model().rules().text();
    let lines: Vec<&str> = text.lines().collect();
    assert_eq!(lines[0], "machsim-probe 1");
    // One disc and one box line per tool (0, 1, 2).
    assert_eq!(lines.iter().filter(|l| l.starts_with("disc ")).count(), 3);
    assert_eq!(lines.iter().filter(|l| l.starts_with("box ")).count(), 3);
    for expected in [
        "disc 0 70000 40000 1250 1250 -17500",
        "disc 1 70000 40000 1250 1250 -7500",
        "disc 2 70000 40000 1250 1250 -9375",
        "box 0 1250 1250 8750 8750 -12500",
        "box 1 1250 1250 8750 8750 -2500",
        "box 2 1250 1250 8750 8750 -4375",
    ] {
        assert!(lines.contains(&expected), "{expected} not in {text}");
    }
}

#[test]
fn c6_the_contact_function_and_the_rule_lines_agree_on_random_positions() {
    let m = model();
    let text = m.rules().text();
    // A fixed-seed generator (xorshift64*), positions in steps around the pads and over the whole travel.
    let mut state: u64 = 0x2545_F491_4F6C_DD1D;
    let mut next = move |low: i64, high: i64| {
        state ^= state >> 12;
        state ^= state << 25;
        state ^= state >> 27;
        let value = state.wrapping_mul(0x2545_F491_4F6C_DD1D) >> 11;
        low + i64::try_from(value % u64::try_from(high - low + 1).unwrap()).unwrap()
    };
    let mut triggered = 0;
    for tool in [None, Some(1), Some(2)] {
        for _ in 0..100_000 {
            // Every second sample is near a pad: X, Y within 12 mm of the setter or the plate, Z near the threshold.
            let near = next(0, 3);
            let (x, y) = match near {
                0 => (next(66_000, 74_000), next(36_000, 44_000)),
                1 => (next(0, 10_000), next(0, 10_000)),
                _ => (next(0, 75_000), next(0, 45_000)),
            };
            let z = next(-25_000, 0);
            let number = tool.unwrap_or(0);
            let expected = reference(&text, number, [x, y, z]);
            let actual = m.triggered(
                tool.map(ToolNumber),
                [
                    Mm(x as f64 / 250.0),
                    Mm(y as f64 / 250.0),
                    Mm(z as f64 / 250.0),
                ],
            );
            assert_eq!(actual, expected, "tool {tool:?} at {x} {y} {z}");
            // The rules type itself must agree with the reference as well.
            assert_eq!(
                m.rules()
                    .level(tool.map(ToolNumber), [Steps(x), Steps(y), Steps(z)]),
                expected
            );
            triggered += usize::from(expected);
        }
    }
    assert!(
        triggered > 1_000,
        "{triggered} triggered samples is too few to mean anything"
    );
}

fn events() -> Vec<FirmwareEvent> {
    // T1, then X 70000 steps, Y 40000, Z down 7500: the last Z step touches the setter; one step up leaves it.
    let mut out = vec![FirmwareEvent::ToolChanged {
        at: Ns(0),
        tool: ToolNumber(1),
    }];
    let mut at = 0;
    for (axis, count) in [(0_u8, 70_000), (1, 40_000)] {
        for _ in 0..count {
            at += 1;
            out.push(step(at, 1 << axis, 0));
        }
    }
    for _ in 0..7_500 {
        at += 1;
        out.push(step(at, 4, 4));
    }
    at += 1;
    out.push(step(at, 4, 0));
    out
}

#[test]
fn c7_transitions_follow_steps_and_tool_changes() {
    let m = model();
    let list = events();
    let found = transitions(&m.rules(), &machsim_core::Machine::generic_3axis(), &list).unwrap();
    assert_eq!(found.len(), 2, "{found:?}");
    assert!(found[0].triggered && !found[1].triggered);
    // The 7500th Z step is event index 1 + 70000 + 40000 + 7500 - 1 + 1; the step back up is the next one.
    assert_eq!(found[0].index, 117_500);
    assert_eq!(found[1].index, 117_501);
    assert_eq!(found[0].at, list[117_500].at());
}

#[test]
fn c7_a_tool_change_can_trigger_and_a_run_without_probes_has_none() {
    let m = model();
    // At the setter over X 280 Y 160 with Z -35: T2 (tip -67.5) is below -70? No: -67.5 > -70, open. Then T1 changes
    // the gauge: tip -75 at the same position, triggered by the change alone.
    let mut list = vec![FirmwareEvent::ToolChanged {
        at: Ns(0),
        tool: ToolNumber(2),
    }];
    let mut at = 0;
    for (axis, count, negative) in [(0_u8, 70_000, 0), (1, 40_000, 0), (2, 8_750, 4)] {
        for _ in 0..count {
            at += 1;
            list.push(step(at, 1 << axis, negative));
        }
    }
    list.push(FirmwareEvent::ToolChanged {
        at: Ns(at + 1),
        tool: ToolNumber(1),
    });
    let found = transitions(&m.rules(), &machsim_core::Machine::generic_3axis(), &list).unwrap();
    assert_eq!(found.len(), 1, "{found:?}");
    assert_eq!(found[0].index, list.len() - 1);
    assert!(found[0].triggered);

    // No probes in the config: no model, so no rules and no transitions.
    let machine = parse_machine("m", "format_version = 1\nname = \"m\"\n[axis.x]\nsteps_per_mm = 250\ntravel_min = 0\ntravel_max = 1\n[axis.y]\nsteps_per_mm = 250\ntravel_min = 0\ntravel_max = 1\n[axis.z]\nsteps_per_mm = 250\ntravel_min = 0\ntravel_max = 1\n").unwrap();
    let (probes, _) = probes_of("m", &machine, Some(Mm(0.0)));
    assert!(
        ContactModel::new(
            &machine.machine,
            probes,
            &machsim_core::cut::ToolTable::new()
        )
        .is_none()
    );
}

#[test]
fn the_p_event_parses_and_rebases_like_m_and_c() {
    let text = "0 T 1\n10 S 4 4\n10 P 1\n20 S 4 0\n20 P 0\n";
    let events = parse_events(text, ClockRate::GRBLHAL_SIM).unwrap();
    assert!(matches!(
        events[2],
        FirmwareEvent::Probe {
            triggered: true,
            ..
        }
    ));
    assert!(matches!(
        events[4],
        FirmwareEvent::Probe {
            triggered: false,
            ..
        }
    ));
    assert_eq!(events[2].at(), events[1].at());
    assert!(parse_events("5 P 2\n", ClockRate::GRBLHAL_SIM).is_err());
}

#[test]
fn a_disc_with_a_zero_radius_is_an_empty_area() {
    use machsim_core::probe::{Probes, ToolSetter};
    // 0.002 mm across at 250 steps/mm rounds to a radius of 0 steps: nothing is inside, not even the centre.
    let machine = machsim_core::Machine::generic_3axis();
    let setter = ToolSetter {
        x: Mm(10.0),
        y: Mm(10.0),
        diameter: Mm(0.002),
        top_z: Mm(0.0),
    };
    let probes = Probes {
        setter: Some(setter),
        plate: None,
    };
    let m = ContactModel::new(&machine, probes, &machsim_core::cut::ToolTable::new()).unwrap();
    let rules = m.rules();
    let steps = |x: i64, y: i64| [Steps(x), Steps(y), Steps(-1000)];
    let (cx, cy) = (2_500, 2_500);
    for (x, y) in [(cx, cy), (cx + 1, cy), (cx, cy + 1), (0, 0)] {
        assert!(!rules.level(None, steps(x, y)), "{x} {y}");
    }
}

#[test]
fn the_disc_test_handles_the_largest_radius_without_overflow() {
    let machine = machsim_core::Machine::generic_3axis();
    // 65535 steps at 250 steps/mm: a radius of 262.14 mm.
    let setter = machsim_core::probe::ToolSetter {
        x: Mm(0.0),
        y: Mm(0.0),
        diameter: Mm(524.28),
        top_z: Mm(0.0),
    };
    let probes = machsim_core::probe::Probes {
        setter: Some(setter),
        plate: None,
    };
    let m = ContactModel::new(&machine, probes, &machsim_core::cut::ToolTable::new()).unwrap();
    let text = m.rules().text();
    assert!(text.contains("disc 0 0 0 65535 65535 0"), "{text}");
    let rules = m.rules();
    let at = |x: i64, y: i64| rules.level(None, [Steps(x), Steps(y), Steps(0)]);
    assert!(at(65_535, 0) && at(0, -65_535) && at(0, 0));
    assert!(!at(65_536, 0) && !at(46_341, 46_341));
    assert!(at(46_340, 46_340));
    assert!(!at(i64::MAX / 2, 0));
}

#[test]
fn a_machine_with_fewer_than_three_axes_is_rejected() {
    let m = model();
    let axis = machsim_core::AxisConfig {
        steps_per_mm: machsim_core::StepsPerMm(250.0),
        travel_min: Mm(0.0),
        travel_max: Mm(10.0),
    };
    let machine = machsim_core::Machine::new("two", vec![axis, axis]).unwrap();
    assert_eq!(
        transitions(&m.rules(), &machine, &events()),
        Err(ProbeError::FewerThanThreeAxes(2))
    );
}
