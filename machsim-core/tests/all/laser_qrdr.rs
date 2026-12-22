//! Spec qrdr parts A and B (criteria 4, 7, 8, 10, 11, 13, 15), core side. Expected values are written by hand from the
//! spec; criterion numbers in the names refer to `specs/qrdr-laser-cutter-support/specification.md`.

use machsim_core::config::parse_machine;
use machsim_core::playback::Playback;
use machsim_core::stream::{
    ClientMessage, FORMAT_VERSION, MachineInfo, ServerMessage, SpeedFactor, WarningCode,
};
use machsim_core::{
    AxisMask, ClockRate, CurvePoint, FirmwareEvent, LaserSpec, Machine, MachineKind, Mm, Ns,
    ParseErrorKind, Run, SScale, SpindleS, Watts, parse_events,
};

use crate::support::{fixture, step};

fn events(text: &str) -> Result<Vec<FirmwareEvent>, machsim_core::ParseError> {
    parse_events(text, ClockRate::GRBLHAL_SIM)
}

fn config_fixture(name: &str) -> (String, String) {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/config");
    (
        name.to_owned(),
        std::fs::read_to_string(path.join(name)).unwrap(),
    )
}

fn shipped(stem: &str) -> (String, String) {
    let name = format!("config/machines/{stem}.toml");
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join(&name);
    (name, std::fs::read_to_string(path).unwrap())
}

#[test]
fn c4_q_lines_and_decimal_s_parse_to_thousandths() {
    let a = events("1 M 1 0 12000.000\n").unwrap();
    let b = events("1 M 1 0 12000\n").unwrap();
    assert_eq!(a, b);
    assert!(matches!(a[0], FirmwareEvent::Spindle { s, .. } if s == SpindleS(12_000_000)));
    let q = events("16 Q 1.5 1 2\n").unwrap();
    assert!(matches!(
        q[0],
        FirmwareEvent::Power { s, duty: 1, period: 2, .. } if s == SpindleS(1500)
    ));
    let q = events("16 Q 500.000 100 200\n").unwrap();
    assert!(
        matches!(q[0], FirmwareEvent::Power { s, duty: 100, period: 200, .. } if s == SpindleS(500_000))
    );
}

#[test]
fn c4_bad_q_lines_are_errors_naming_the_line() {
    for (text, kind) in [
        (
            "1 S 1 0\n2 Q 1.0001 1 2\n",
            ParseErrorKind::BadNumber {
                field: "S",
                text: "1.0001".to_owned(),
            },
        ),
        (
            "1 S 1 0\n2 Q 1.5 1\n",
            ParseErrorKind::MissingField("period"),
        ),
        (
            "1 S 1 0\n2 Q -3 1 2\n",
            ParseErrorKind::BadNumber {
                field: "S",
                text: "-3".to_owned(),
            },
        ),
        ("1 S 1 0\n2 Q\n", ParseErrorKind::MissingField("S")),
    ] {
        let error = events(text).expect_err(text);
        assert_eq!((error.line, &error.kind), (2, &kind), "{text}");
        assert!(
            error.to_string().starts_with("event file line 2:"),
            "{error}"
        );
    }
}

#[test]
fn c4_every_recorded_fixture_still_parses_with_whole_s_values() {
    for name in [
        "3axis-fast-a.events.txt.gz",
        "3axis-lines.events.txt.gz",
        "fluidnc-3axis.events.txt.gz",
        "g2core-3axis.events.txt.gz",
        "linuxcnc-3axis.events.txt.gz",
        "linuxcnc-min.events.txt",
    ] {
        let parsed = events(&fixture(name)).expect(name);
        let spindle: Vec<SpindleS> = parsed
            .iter()
            .filter_map(|event| match event {
                FirmwareEvent::Spindle { s, .. } => Some(*s),
                _ => None,
            })
            .collect();
        assert!(!spindle.is_empty(), "{name} has spindle events");
        assert!(
            spindle.iter().all(|s| s.0 % 1000 == 0),
            "{name}: {spindle:?}"
        );
    }
}

#[test]
fn c7_the_shipped_diode_laser_loads_as_a_laser_without_z() {
    let (name, text) = shipped("diode-laser-10w");
    let config = parse_machine(&name, &text).unwrap();
    let machine = config.machine;
    let laser = machine.laser().expect("a laser");
    assert_eq!(
        (
            laser.power_w,
            laser.s_max,
            laser.curve.as_ref(),
            laser.air_assist
        ),
        (Watts(10.0), SScale(1000.0), None, true)
    );
    let axis = |index: u8| machine.axis(machsim_core::Axis(index)).unwrap();
    assert_eq!(
        (axis(0).travel_min, axis(0).travel_max),
        (Mm(0.0), Mm(400.0))
    );
    assert_eq!(
        (axis(1).travel_min, axis(1).travel_max),
        (Mm(0.0), Mm(400.0))
    );
    assert!(machine.is_phantom(machsim_core::Axis(2)), "no Z of its own");
    let info = MachineInfo::from(&machine);
    assert_eq!(info.kind, MachineKind::Laser);
    assert_eq!(info.laser.as_ref(), Some(laser));
    assert!(info.phantom_z);
    let json = serde_json::to_string(&info).unwrap();
    assert!(json.contains(r#""kind":"laser""#), "{json}");
}

#[test]
fn c7_a_laser_with_z_has_it_and_a_mill_has_no_laser() {
    let (name, text) = config_fixture("machine-laser-with-z.toml");
    let machine = parse_machine(&name, &text).unwrap().machine;
    assert!(!machine.is_phantom(machsim_core::Axis(2)));
    assert_eq!(machine.axis_count(), 3);
    let (name, text) = config_fixture("machine-valid.toml");
    let mill = parse_machine(&name, &text).unwrap().machine;
    assert!(mill.laser().is_none());
    assert_eq!(MachineInfo::from(&mill).kind, MachineKind::Mill);
}

#[test]
fn c8_each_bad_laser_file_gives_one_line_naming_the_key() {
    // (fixture, line, column, words); written by hand from the fixture files.
    let cases: [(&str, usize, usize, &[&str]); 9] = [
        (
            "machine-laser-without-laser-table.toml",
            3,
            8,
            &["`[laser]`", "missing"],
        ),
        (
            "machine-mill-with-laser-table.toml",
            19,
            1,
            &["`[laser]`", "only for"],
        ),
        (
            "machine-laser-power-0.toml",
            16,
            11,
            &["`power_w`", "above 0"],
        ),
        (
            "machine-laser-s-max-0.toml",
            17,
            9,
            &["`s_max`", "1 to 100000"],
        ),
        (
            "machine-laser-curve-start.toml",
            18,
            9,
            &["`curve`", "first S must be 0"],
        ),
        (
            "machine-laser-curve-end.toml",
            18,
            9,
            &["`curve`", "`s_max`"],
        ),
        (
            "machine-laser-curve-falling.toml",
            18,
            9,
            &["`curve`", "must not decrease"],
        ),
        (
            "machine-laser-curve-one-point.toml",
            18,
            9,
            &["`curve`", "2 to 64"],
        ),
        (
            "machine-laser-curve-65-points.toml",
            18,
            9,
            &["`curve`", "2 to 64"],
        ),
    ];
    for (name, line, column, words) in cases {
        let (file, text) = config_fixture(name);
        let error = parse_machine(&file, &text).expect_err(name);
        let shown = error.to_string();
        println!("{shown}");
        assert!(!shown.contains('\n'), "{shown}");
        assert_eq!(
            (error.file.as_str(), error.line, error.column),
            (name, line, column),
            "{shown}"
        );
        for word in words {
            assert!(shown.contains(word), "{name}: `{word}` missing in {shown}");
        }
    }
    let (file, text) = config_fixture("machine-laser-with-changer.toml");
    let error = parse_machine(&file, &text).expect_err("changer");
    assert_eq!((error.line, error.column), (19, 1), "{error}");
    assert!(error.to_string().contains("`[changer]`"), "{error}");
}

#[test]
fn c8_the_valid_laser_file_loads_with_its_curve() {
    let (file, text) = config_fixture("machine-laser-valid.toml");
    let machine = parse_machine(&file, &text).unwrap().machine;
    let laser = machine.laser().unwrap();
    assert_eq!(laser.curve.as_ref().unwrap().len(), 4);
}

fn spec(curve: Option<Vec<[f64; 2]>>) -> LaserSpec {
    LaserSpec {
        power_w: Watts(10.0),
        s_max: SScale(1000.0),
        curve: curve.map(|points| points.into_iter().map(CurvePoint::from).collect()),
        air_assist: false,
        s_max_assumed: false,
        air_assist_assumed: false,
    }
}

#[test]
fn c15_watts_follow_the_curve_or_the_line() {
    let linear = spec(None);
    assert_eq!(linear.watts(SpindleS::whole(500)), Watts(5.0));
    assert_eq!(linear.watts(SpindleS(0)), Watts(0.0));
    assert_eq!(
        linear.watts(SpindleS::whole(2000)),
        Watts(10.0),
        "above s_max counts as s_max"
    );
    let curve = spec(Some(vec![
        [0.0, 0.0],
        [100.0, 0.5],
        [500.0, 6.0],
        [1000.0, 10.0],
    ]));
    assert_eq!(curve.watts(SpindleS::whole(100)), Watts(0.5));
    assert_eq!(curve.watts(SpindleS::whole(300)), Watts(3.25));
    assert_eq!(curve.watts(SpindleS::whole(750)), Watts(8.0));
    assert_eq!(curve.watts(SpindleS::whole(1000)), Watts(10.0));
    assert!((linear.fraction(SpindleS::whole(500)) - 0.5).abs() < 1e-9);
}

#[test]
fn c9_the_setup_lines_put_grblhal_in_laser_mode() {
    assert_eq!(spec(None).setup_lines(), ["$32=1", "$30=1000", "$31=0"]);
    let big = LaserSpec {
        s_max: SScale(24_000.0),
        ..spec(None)
    };
    assert_eq!(big.setup_lines()[1], "$30=24000");
}

fn laser_playback(events: Vec<FirmwareEvent>) -> Playback {
    let (name, text) = shipped("diode-laser-10w");
    let machine = parse_machine(&name, &text).unwrap().machine;
    let run = Run::new(machine, events).unwrap();
    Playback::recorded(&run).unwrap()
}

fn play(playback: &mut Playback) -> Vec<ServerMessage> {
    let mut out = playback.handle(&ClientMessage::Speed {
        factor: SpeedFactor::Max,
    });
    out.extend(playback.handle(&ClientMessage::Play));
    for _ in 0..200 {
        out.extend(playback.advance(Ns(100_000_000)));
    }
    out
}

fn warnings(messages: &[ServerMessage]) -> Vec<WarningCode> {
    messages
        .iter()
        .filter_map(|m| match m {
            ServerMessage::Warning { code, .. } => Some(*code),
            _ => None,
        })
        .collect()
}

#[test]
fn c10_z_steps_on_a_laser_without_z_warn_once_and_leave_x_and_y_alone() {
    let steps = vec![
        step(1_000_000, 0b001, 0),
        step(2_000_000, 0b100, 0),
        step(3_000_000, 0b100, 0),
        step(4_000_000, 0b010, 0),
    ];
    let mut playback = laser_playback(steps);
    let messages = play(&mut playback);
    assert_eq!(warnings(&messages), [WarningCode::ZWithoutAxis]);
    let last = messages
        .iter()
        .rev()
        .find_map(|m| match m {
            ServerMessage::Position { x, y, z, .. } => Some((*x, *y, *z)),
            _ => None,
        })
        .unwrap();
    assert_eq!(last, (Mm(0.004), Mm(0.004), Mm(0.0)), "Z stays 0");
}

#[test]
fn c11_a_tool_change_on_a_laser_warns_once() {
    let at = |t| FirmwareEvent::ToolChanged {
        at: Ns(t),
        tool: machsim_core::ToolNumber(2),
    };
    let mut playback = laser_playback(vec![at(1_000_000), at(2_000_000)]);
    let messages = play(&mut playback);
    assert_eq!(warnings(&messages), [WarningCode::ToolChangeOnLaser]);
}

#[test]
fn c13_power_messages_carry_the_watts_of_s() {
    let q = |t, s| FirmwareEvent::Power {
        at: Ns(t),
        s: SpindleS::whole(s),
        duty: 0,
        period: 200,
    };
    let mut playback = laser_playback(vec![
        FirmwareEvent::Spindle {
            at: Ns(1),
            on: true,
            ccw: true,
            s: SpindleS(0),
        },
        q(2_000_000, 500),
        step(3_000_000, 0b001, 0),
        q(4_000_000, 0),
    ]);
    let messages = play(&mut playback);
    let power: Vec<(SpindleS, Option<Watts>)> = messages
        .iter()
        .filter_map(|m| match m {
            ServerMessage::Power { s, watts, .. } => Some((*s, *watts)),
            _ => None,
        })
        .collect();
    assert_eq!(
        power,
        [
            (SpindleS::whole(500), Some(Watts(5.0))),
            (SpindleS(0), Some(Watts(0.0)))
        ]
    );
}

#[test]
fn stream_format_11_names_the_laser_messages() {
    assert_eq!(FORMAT_VERSION, 16);
    let message = ServerMessage::Power {
        at_ns: Ns(5),
        s: SpindleS(500_000),
        watts: Some(Watts(5.0)),
    };
    let line = machsim_core::stream::encode_server(&message);
    assert!(
        line.contains(r#""t":"Power""#) && line.contains(r#""s":500000"#),
        "{line}"
    );
    let spindle = ServerMessage::Spindle {
        at_ns: Ns(5),
        on: true,
        ccw: false,
        s: SpindleS(12_000_000),
    };
    assert!(machsim_core::stream::encode_server(&spindle).contains(r#""s":12000000"#));
    let _ = (AxisMask(0), Machine::generic_3axis());
}

fn db(id: &str) -> machsim_core::catalog::Mapped {
    machsim_core::catalog::Catalog::load()
        .unwrap()
        .resolve(id)
        .unwrap()
}

fn origin_of(
    mapped: &machsim_core::catalog::Mapped,
    key: &str,
) -> (String, machsim_core::stream::Origin) {
    let row = mapped.facts.iter().find(|row| row.key == key).unwrap();
    (row.value.clone(), row.origin)
}

#[test]
fn c17_a_database_laser_runs_as_a_laser_with_assumed_values_where_the_entry_is_silent() {
    use machsim_core::stream::Origin;
    let falcon = db("creality-falcon2-40w");
    let laser = falcon.config.machine.laser().unwrap();
    assert_eq!(
        (laser.power_w, laser.s_max, laser.air_assist),
        (Watts(40.0), SScale(1000.0), true)
    );
    assert_eq!(
        origin_of(&falcon, "optical_power_w"),
        ("40 W".to_owned(), Origin::Vendor)
    );
    assert_eq!(
        origin_of(&falcon, "air_assist"),
        ("yes".to_owned(), Origin::Vendor)
    );
    assert_eq!(
        origin_of(&falcon, "s_max"),
        ("1000".to_owned(), Origin::Assumed)
    );
    let z = falcon.config.machine.axis(machsim_core::Axis(2)).unwrap();
    assert_eq!(
        (z.travel_min, z.travel_max),
        (Mm(-50.0), Mm(0.0)),
        "95sn's focus axis"
    );
    assert!(!falcon.config.machine.is_phantom(machsim_core::Axis(2)));
    let lines = falcon.setup_lines();
    assert_eq!(&lines[lines.len() - 3..], ["$32=1", "$30=1000", "$31=0"]);
    assert_eq!(lines[0], "$100=250.000", "the catalog's lines come first");

    let xtool = db("xtool-d1-pro");
    let laser = xtool.config.machine.laser().unwrap();
    assert_eq!(
        (laser.power_w, laser.s_max, laser.air_assist),
        (Watts(10.0), SScale(1000.0), false)
    );
    assert_eq!(
        origin_of(&xtool, "optical_power_w"),
        ("10 W".to_owned(), Origin::Assumed)
    );
    assert_eq!(
        origin_of(&xtool, "s_max"),
        ("1000".to_owned(), Origin::Vendor)
    );
    assert_eq!(
        origin_of(&xtool, "air_assist"),
        ("no".to_owned(), Origin::Assumed)
    );

    let catalog = machsim_core::catalog::Catalog::load().unwrap();
    let machsim_core::stream::ServerMessage::Catalog { entries, .. } = catalog.message().unwrap()
    else {
        panic!("a Catalog");
    };
    let entry = entries
        .iter()
        .find(|e| e.id == "db:creality-falcon2-40w")
        .unwrap();
    assert!(entry.runnable && entry.why_not.is_none());
}

#[test]
fn c16_laser_keys_a_file_leaves_out_are_listed_as_defaulted() {
    let (name, text) = shipped("diode-laser-10w");
    let stated = parse_machine(&name, &text).unwrap().machine;
    let laser = stated.laser().unwrap();
    assert!(!laser.s_max_assumed && !laser.air_assist_assumed);
    let text = text.replace("s_max = 1000\nair_assist = true\n", "");
    let left_out = parse_machine(&name, &text).unwrap().machine;
    let laser = left_out.laser().unwrap();
    assert!(laser.s_max_assumed && laser.air_assist_assumed);
}
