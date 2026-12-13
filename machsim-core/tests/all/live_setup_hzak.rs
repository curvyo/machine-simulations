//! Spec hzak part B (criteria 22, 23, 25, 29): what a live run is sent before its program, and what `Hello` says about
//! a live run in Setup. Expected values are written by hand from the spec.

use machsim_core::job::{Anchor, JobValues, OriginPoint, StockValues, origin_point, setup_lines};
use machsim_core::playback::Playback;
use machsim_core::stream::{Control, LiveState, ServerMessage};
use machsim_core::{Machine, Mm};

fn pine_sign(anchor: Anchor, start_tool: Option<u32>) -> JobValues {
    JobValues {
        stock: Some(StockValues {
            x: Mm(50.0),
            y: Mm(40.0),
            length: Mm(160.0),
            width: Mm(90.0),
            thickness: Mm(18.0),
            top_z: Mm(-2.0),
        }),
        anchor,
        start_tool,
        ..JobValues::default()
    }
}

fn origin(values: &JobValues) -> Option<OriginPoint> {
    origin_point(values.anchor, &values.stock.unwrap().to_box())
}

#[test]
fn c23_the_setup_lines_come_in_the_order_of_the_spec() {
    let values = pine_sign(Anchor::FrontLeft, Some(2));
    assert_eq!(
        setup_lines(&values, origin(&values)),
        ["$341=0", "M61 Q2", "G10 L2 P1 X50.000 Y40.000 Z-2.000"]
    );
}

#[test]
fn c23_anchor_machine_without_a_start_tool_sends_only_the_setting() {
    let values = pine_sign(Anchor::Machine, None);
    assert_eq!(setup_lines(&values, origin(&values)), ["$341=0"]);
}

#[test]
fn c23_a_start_tool_alone_and_an_anchor_alone() {
    let values = pine_sign(Anchor::Machine, Some(1));
    assert_eq!(setup_lines(&values, None), ["$341=0", "M61 Q1"]);
    let values = pine_sign(Anchor::Centre, None);
    assert_eq!(
        setup_lines(&values, origin(&values)),
        ["$341=0", "G10 L2 P1 X130.000 Y85.000 Z-2.000"]
    );
}

#[test]
fn c25_every_anchor_gives_its_corner_in_the_work_zero_and_the_g10_line() {
    let cases = [
        (Anchor::FrontLeft, "X50.000 Y40.000"),
        (Anchor::FrontRight, "X210.000 Y40.000"),
        (Anchor::BackLeft, "X50.000 Y130.000"),
        (Anchor::BackRight, "X210.000 Y130.000"),
        (Anchor::Centre, "X130.000 Y85.000"),
    ];
    for (anchor, xy) in cases {
        let values = pine_sign(anchor, None);
        let lines = setup_lines(&values, origin(&values));
        assert_eq!(lines[1], format!("G10 L2 P1 {xy} Z-2.000"), "{anchor:?}");
    }
}

#[test]
fn c25_a_zero_is_written_without_a_sign() {
    let values = JobValues {
        stock: Some(StockValues {
            x: Mm(0.0),
            y: Mm(0.0),
            length: Mm(10.0),
            width: Mm(10.0),
            thickness: Mm(5.0),
            top_z: Mm(0.0),
        }),
        anchor: Anchor::FrontLeft,
        ..JobValues::default()
    };
    assert_eq!(
        setup_lines(&values, origin(&values))[1],
        "G10 L2 P1 X0.000 Y0.000 Z0.000"
    );
}

#[test]
fn c22_a_live_playback_in_setup_says_so_and_lists_start_and_stop() {
    let playback = Playback::live(Machine::generic_3axis()).with_live_state(LiveState::Setup);
    let ServerMessage::Hello { live, controls, .. } = playback.hello() else {
        panic!("not a Hello");
    };
    assert_eq!(live, Some(LiveState::Setup));
    assert_eq!(controls, [Control::Start, Control::Stop]);
}

#[test]
fn c22_the_state_follows_set_live_state() {
    let mut playback = Playback::live(Machine::generic_3axis());
    for state in [LiveState::Running, LiveState::Ended, LiveState::Setup] {
        playback.set_live_state(state);
        let ServerMessage::Hello { live, .. } = playback.hello() else {
            panic!("not a Hello");
        };
        assert_eq!(live, Some(state));
    }
}

fn read(path: &str) -> String {
    std::fs::read_to_string(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join(path),
    )
    .unwrap()
}

/// The rule lines read as a reference: a position is inside when it is inside a rule of the tool, else of tool 0.
fn reference(text: &str, tool: u32, [x, y, z]: [i64; 3]) -> bool {
    let rules: Vec<(&str, Vec<i64>)> = text
        .lines()
        .skip(1)
        .map(|line| {
            let mut words = line.split_whitespace();
            let kind = words.next().unwrap();
            (kind, words.map(|w| w.parse().unwrap()).collect())
        })
        .collect();
    let number = i64::from(tool);
    let wanted = if rules.iter().any(|(_, v)| v[0] == number) {
        number
    } else {
        0
    };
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
fn c26_the_pads_of_probe_demo_give_the_rule_lines_and_agree_with_the_contact_function() {
    use machsim_core::config::{parse_machine, parse_tools, probes_of};
    use machsim_core::probe::ContactModel;
    use machsim_core::{Steps, ToolNumber};

    let mut machine =
        parse_machine("probe-router", &read("config/machines/probe-router.toml")).unwrap();
    // What the job `probe-demo` does to the machine file: the plate at X 80 Y 40, the setter at X 250 Y 150.
    let plate = machine.plate.as_mut().unwrap();
    (plate.x, plate.y) = (Mm(80.0), Mm(40.0));
    let setter = machine.setter.as_mut().unwrap();
    (setter.x, setter.y) = (Mm(250.0), Mm(150.0));
    let tools = parse_tools("probe-tools", &read("config/tools/probe-tools.toml"))
        .unwrap()
        .tools;
    // The `pine-probe` stock has its top at Z -60: the plate lies on it, 10 mm thick.
    let (probes, _) = probes_of("probe-router", &machine, Some(Mm(-60.0)));
    let model = ContactModel::new(&machine.machine, probes, &tools).unwrap();
    let text = model.rules().text();
    let lines: Vec<&str> = text.lines().collect();
    assert!(
        lines.contains(&"box 1 16250 6250 23750 13750 -2500"),
        "{text}"
    );
    assert!(
        lines.contains(&"disc 1 62500 37500 1250 1250 -7500"),
        "{text}"
    );

    // A fixed-seed generator (xorshift64*): 100 000 positions per tool around the pads and over the travel.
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
            let (x, y) = match next(0, 3) {
                0 => (next(58_000, 67_000), next(33_000, 42_000)),
                1 => (next(15_000, 25_000), next(5_000, 15_000)),
                _ => (next(0, 75_000), next(0, 45_000)),
            };
            let z = next(-25_000, 0);
            let expected = reference(&text, tool.unwrap_or(0), [x, y, z]);
            let position = [
                Mm(x as f64 / 250.0),
                Mm(y as f64 / 250.0),
                Mm(z as f64 / 250.0),
            ];
            assert_eq!(
                model.triggered(tool.map(ToolNumber), position),
                expected,
                "tool {tool:?} at {x} {y} {z}"
            );
            assert_eq!(
                model
                    .rules()
                    .level(tool.map(ToolNumber), [Steps(x), Steps(y), Steps(z)]),
                expected
            );
            triggered += usize::from(expected);
        }
    }
    assert!(triggered > 1_000, "{triggered} triggered samples");
}
