//! Tester's black-box checks of spec hzak part B, criteria 25 and 26 (work zero anchors, setup lines, the contact function
//! against the rule lines of `probe-demo`). Expected values come from the spec and the example files, written by hand.

use machsim_core::config::{parse_machine, parse_tools, probes_of};
use machsim_core::job::{Anchor, JobValues, StockValues, origin_point, setup_lines};
use machsim_core::probe::ContactModel;
use machsim_core::{Mm, ToolNumber};

fn read(path: &str) -> String {
    std::fs::read_to_string(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join(path),
    )
    .unwrap()
}

/// The `pine-sign` stock: X 50..210, Y 40..130, thickness 18, top Z -2.
fn pine_sign_stock() -> StockValues {
    StockValues {
        x: Mm(50.0),
        y: Mm(40.0),
        length: Mm(160.0),
        width: Mm(90.0),
        thickness: Mm(18.0),
        top_z: Mm(-2.0),
    }
}

#[test]
fn c25_tester_the_five_anchors_give_the_spec_work_zero_and_g10_line() {
    let cases = [
        (Anchor::FrontLeft, 50.0, 40.0),
        (Anchor::FrontRight, 210.0, 40.0),
        (Anchor::BackLeft, 50.0, 130.0),
        (Anchor::BackRight, 210.0, 130.0),
        (Anchor::Centre, 130.0, 85.0),
    ];
    for (anchor, x, y) in cases {
        let values = JobValues {
            stock: Some(pine_sign_stock()),
            anchor,
            start_tool: Some(2),
            ..JobValues::default()
        };
        let origin = origin_point(anchor, &pine_sign_stock().to_box());
        let at = origin.expect("a corner or the centre has a work zero");
        assert_eq!(
            (at.x.0, at.y.0, at.z.0),
            (x, y, -2.0),
            "work zero of {anchor:?}"
        );
        let lines = setup_lines(&values, origin);
        assert_eq!(
            lines,
            [
                "$341=0".to_owned(),
                "M61 Q2".to_owned(),
                format!("G10 L2 P1 X{x:.3} Y{y:.3} Z-2.000"),
            ],
            "{anchor:?}"
        );
    }
}

#[test]
fn c25_tester_machine_anchor_has_no_work_zero_line() {
    let values = JobValues {
        stock: Some(pine_sign_stock()),
        anchor: Anchor::Machine,
        ..JobValues::default()
    };
    assert!(origin_point(Anchor::Machine, &pine_sign_stock().to_box()).is_none());
    assert_eq!(setup_lines(&values, None), ["$341=0"]);
}

/// The probe-demo pads: the probe-router machine with the plate at X 80 Y 40 and the setter at X 250 Y 150.
fn probe_demo_model() -> ContactModel {
    let base = read("config/machines/probe-router.toml");
    let moved = base
        .replacen("x = 20\ny = 20", "x = 80\ny = 40", 1)
        .replacen("x = 280\ny = 160", "x = 250\ny = 150", 1);
    assert_ne!(moved, base, "the probe-router file changed shape");
    let machine = parse_machine("probe-demo", &moved).unwrap();
    let tools = parse_tools("probe-tools", &read("config/tools/probe-tools.toml"))
        .unwrap()
        .tools;
    // The plate lies on a stock whose top is -60: its top is then -50, the tip height of contact.
    let (probes, _) = probes_of("probe-demo", &machine, Some(Mm(-60.0)));
    ContactModel::new(&machine.machine, probes, &tools).unwrap()
}

/// The rule lines read by hand, the way the patched firmware evaluates them, with 128-bit integers.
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
    let own = rules.iter().any(|(_, v)| v[0] == i64::from(tool));
    let wanted = if own { i64::from(tool) } else { 0 };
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
fn c26_tester_probe_demo_rule_lines_are_the_spec_ones() {
    let text = probe_demo_model().rules().text();
    let lines: Vec<&str> = text.lines().collect();
    assert_eq!(lines[0], "machsim-probe 1");
    assert!(
        lines.contains(&"box 1 16250 6250 23750 13750 -2500"),
        "{text}"
    );
    assert!(
        lines.contains(&"disc 1 62500 37500 1250 1250 -7500"),
        "{text}"
    );
}

#[test]
fn c26_tester_contact_function_agrees_with_rule_lines_on_100000_random_positions_per_tool() {
    let model = probe_demo_model();
    let text = model.rules().text();
    // Fixed-seed xorshift64*, in steps (250 per mm): positions near the plate and the setter, and over the whole travel.
    let mut state: u64 = 0x9E37_79B9_7F4A_7C15;
    let mut next = move |low: i64, high: i64| {
        state ^= state >> 12;
        state ^= state << 25;
        state ^= state >> 27;
        let value = state.wrapping_mul(0x2545_F491_4F6C_DD1D) >> 11;
        low + i64::try_from(value % u64::try_from(high - low + 1).unwrap()).unwrap()
    };
    let mut hits = 0_u32;
    for tool in [None, Some(1), Some(2)] {
        for _ in 0..100_000 {
            let (x, y) = match next(0, 3) {
                0 => (next(14_000, 26_000), next(4_000, 16_000)),
                1 => (next(60_000, 66_000), next(34_000, 40_000)),
                _ => (next(0, 75_000), next(0, 45_000)),
            };
            let z = next(-25_000, 0);
            let expected = reference(&text, tool.unwrap_or(0), [x, y, z]);
            let actual = model.triggered(
                tool.map(ToolNumber),
                [
                    Mm(x as f64 / 250.0),
                    Mm(y as f64 / 250.0),
                    Mm(z as f64 / 250.0),
                ],
            );
            assert_eq!(actual, expected, "tool {tool:?} at steps {x} {y} {z}");
            hits += u32::from(actual);
        }
    }
    // The sample must reach both answers, or the agreement proves nothing.
    assert!(hits > 1_000, "only {hits} triggered samples");
}
