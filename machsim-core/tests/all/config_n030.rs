//! Spec n030 criteria 1 to 4: the example files, one error fixture per case with its position written by hand, the
//! plate without stock, and the gauge length in cutting.

use std::path::{Path, PathBuf};

use machsim_core::config::{ConfigError, parse_machine, parse_material, parse_tools, probes_of};
use machsim_core::cut::StockRun;
use machsim_core::stock::Stock;
use machsim_core::stream::WarningCode;
use machsim_core::{FirmwareEvent, Mm, Ns, SpindleS, ToolNumber};

use crate::support::step;

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("..")
}

fn shipped(folder: &str, stem: &str) -> (String, String) {
    let name = format!("config/{folder}/{stem}.toml");
    (
        name.clone(),
        std::fs::read_to_string(root().join(&name)).unwrap(),
    )
}

fn fixture(name: &str) -> (String, String) {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/config")
        .join(name);
    (name.to_owned(), std::fs::read_to_string(path).unwrap())
}

#[test]
fn c1_the_example_files_load_with_the_values_of_the_spec() {
    let (name, text) = shipped("machines", "probe-router");
    let machine = parse_machine(&name, &text).unwrap();
    let setter = machine.setter.unwrap();
    assert_eq!(
        (setter.x, setter.y, setter.diameter, setter.top_z),
        (Mm(280.0), Mm(160.0), Mm(10.0), Mm(-70.0))
    );
    let plate = machine.plate.unwrap();
    assert_eq!(
        (plate.x, plate.y, plate.width, plate.depth, plate.thickness),
        (Mm(20.0), Mm(20.0), Mm(30.0), Mm(30.0), Mm(10.0))
    );

    let (name, text) = shipped("tools", "probe-tools");
    let tools = parse_tools(&name, &text).unwrap().tools;
    assert_eq!(tools.gauge_length(Some(ToolNumber(1))), Mm(40.0));
    assert_eq!(tools.gauge_length(Some(ToolNumber(2))), Mm(32.5));
    assert_eq!(tools.gauge_length(Some(ToolNumber(3))), Mm(0.0));
    assert_eq!(tools.gauge_length(None), Mm(0.0));

    let (name, text) = shipped("materials", "pine-probe");
    let bounds = parse_material(&name, &text).unwrap().bounds;
    assert_eq!((bounds.top_z, bounds.bottom_z), (Mm(-60.0), Mm(-80.0)));
}

#[test]
fn c1_the_files_of_ed3f_keep_gauge_0_and_stock_top_0() {
    // Spec zr2q part B gives `atc-router` a tool setter (its macro measures on it); `hobby-router` stays without pads.
    let (name, text) = shipped("machines", "hobby-router");
    let machine = parse_machine(&name, &text).unwrap();
    assert!(
        machine.setter.is_none() && machine.plate.is_none(),
        "hobby-router"
    );
    for stem in ["atc-tools", "hobby-tools"] {
        let (name, text) = shipped("tools", stem);
        let tools = parse_tools(&name, &text).unwrap().tools;
        for number in 1..=6 {
            assert_eq!(tools.gauge_length(Some(ToolNumber(number))), Mm(0.0));
        }
    }
    for stem in ["acrylic", "pine"] {
        let (name, text) = shipped("materials", stem);
        let bounds = parse_material(&name, &text).unwrap().bounds;
        assert_eq!(bounds.top_z, Mm(0.0), "{stem}");
    }
}

fn load(name: &str) -> Result<(), ConfigError> {
    let (name, text) = fixture(name);
    if name.starts_with("machine") {
        parse_machine(&name, &text).map(drop)
    } else {
        parse_tools(&name, &text).map(drop)
    }
}

#[test]
fn c2_each_error_fixture_gives_one_line_with_the_hand_written_position() {
    // (fixture, line, column, words the message must hold), written by hand from the fixture files.
    let cases: [(&str, usize, usize, &[&str]); 9] = [
        (
            "machine-setter-diameter-0.toml",
            22,
            12,
            &["`diameter`", "above 0", "100"],
        ),
        (
            "machine-setter-radius-under-one-step.toml",
            22,
            12,
            &["`diameter`", "under one step", "X"],
        ),
        (
            "machine-setter-radius-over-limit.toml",
            22,
            12,
            &["`diameter`", "65535", "X"],
        ),
        (
            "machine-plate-width-501.toml",
            22,
            9,
            &["`width`", "501", "500"],
        ),
        (
            "machine-plate-thickness-0.toml",
            24,
            13,
            &["`thickness`", "above 0", "100"],
        ),
        (
            "machine-setter-unknown-key.toml",
            24,
            1,
            &["`height`", "unknown"],
        ),
        ("machine-plate-wrong-type.toml", 20, 5, &["`x`"]),
        (
            "tools-gauge-length-minus-1.toml",
            9,
            16,
            &["`gauge_length`", "-1", "0 to 500"],
        ),
        (
            "tools-gauge-length-501.toml",
            9,
            16,
            &["`gauge_length`", "501", "0 to 500"],
        ),
    ];
    for (name, line, column, words) in cases {
        let error = load(name).expect_err(name);
        let text = error.to_string();
        assert!(!text.contains('\n'), "{name}: more than one line: {text}");
        assert_eq!(
            (error.file.as_str(), error.line, error.column),
            (name, line, column),
            "{text}"
        );
        for word in words {
            assert!(text.contains(word), "{text} lacks {word}");
        }
    }
}

#[test]
fn c3_a_plate_without_stock_warns_once_and_is_left_out() {
    let (name, text) = shipped("machines", "probe-router");
    let machine = parse_machine(&name, &text).unwrap();
    let (probes, warnings) = probes_of(&name, &machine, None);
    assert!(probes.plate.is_none());
    assert_eq!(probes.setter, machine.setter);
    assert_eq!(warnings.len(), 1);
    assert_eq!(warnings[0].code, WarningCode::PlateWithoutStock);
    assert!(warnings[0].text.contains("probe-router"), "{warnings:?}");

    let (probes, warnings) = probes_of(&name, &machine, Some(Mm(-60.0)));
    assert!(warnings.is_empty());
    let plate = probes.plate.unwrap();
    assert_eq!(plate.top_z, Mm(-50.0));
}

/// A run on the probe router with `tool` current, spindle on, and a cut at machine Z `z` along Y 40 from X 30 to 70.
fn cut_line(gauge_of_two: &str, tool: u32, z: f64) -> Stock {
    let (name, text) = shipped("machines", "probe-router");
    let machine = parse_machine(&name, &text).unwrap().machine;
    let (name, text) = shipped("tools", "probe-tools");
    let text = text.replace(
        "gauge_length = 32.5",
        &format!("gauge_length = {gauge_of_two}"),
    );
    let tools = parse_tools(&name, &text).unwrap().tools;
    let (name, text) = shipped("materials", "pine-probe");
    let material = parse_material(&name, &text).unwrap();
    let stock = Stock::new(material.bounds, material.cell).unwrap();
    let mut run = StockRun::new(&machine, stock, tools);
    let mut events = vec![
        FirmwareEvent::ToolChanged {
            at: Ns(0),
            tool: ToolNumber(tool),
        },
        FirmwareEvent::Spindle {
            at: Ns(0),
            on: true,
            ccw: false,
            s: SpindleS::whole(12_000),
        },
    ];
    let mut at = 0;
    let mut next = |axes: u8, negative: u8| {
        at += 1_000;
        step(at, axes, negative)
    };
    // Z down to `z`, X to 30, Y to 40, then X to 70 (250 steps/mm).
    let target = |mm: f64| (mm * 250.0).round() as i64;
    for (axis, mm) in [(2_u8, z), (0, 30.0), (1, 40.0), (0, 70.0)] {
        let from = match (axis, mm) {
            (0, 70.0) => target(30.0),
            _ => 0,
        };
        let to = target(mm);
        for _ in 0..(to - from).abs() {
            events.push(next(1 << axis, if to < from { 1 << axis } else { 0 }));
        }
    }
    run.feed(&events).unwrap();
    run.stock().clone()
}

/// The depth below the stock top in the cell holding (x, y) in mm.
fn depth(stock: &Stock, x: f64, y: f64) -> f64 {
    let bounds = stock.bounds();
    let cell = stock.cell().0;
    let (i, j) = (
        ((x - bounds.x0.0) / cell).floor() as u32,
        ((y - bounds.y0.0) / cell).floor() as u32,
    );
    f64::from(stock.top().0 - stock.height(i, j).unwrap().0) / 1000.0
}

#[test]
fn c4_the_tip_cuts_at_machine_z_minus_the_gauge_length() {
    let t1 = cut_line("32.5", 1, -22.0);
    for x in [32.0, 50.0, 68.0] {
        let d = depth(&t1, x, 40.0);
        assert!((d - 2.0).abs() < 0.01, "T1 at x {x}: {d}");
    }
    let t2 = cut_line("32.5", 2, -22.0);
    for x in [32.0, 50.0, 68.0] {
        assert!(depth(&t2, x, 40.0).abs() < 0.001, "T2 cut at x {x}");
    }
}
