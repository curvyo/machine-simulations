//! Spec hzak part A in the core, criteria 1, 2 and 3: the shipped jobs, one error fixture per case with its line written
//! by hand, the cell that grows with the stock, and writing a job as a file that reads back to the same values.

use std::path::{Path, PathBuf};

use machsim_core::Mm;
use machsim_core::config::{ConfigError, JobFile, job_toml, parse_job, parse_material};
use machsim_core::job::{
    Anchor, JobValues, Mount, Point, StockValues, effective_cell, origin_point,
    stock_outside_travel,
};
use machsim_core::stock::{Stock, StockBox};

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("..")
}

fn shipped(stem: &str) -> JobFile {
    let name = format!("config/jobs/{stem}.toml");
    let text = std::fs::read_to_string(root().join(&name)).unwrap();
    parse_job(&name, &text).unwrap()
}

fn blank(stem: &str) -> StockBox {
    let name = format!("config/materials/{stem}.toml");
    let text = std::fs::read_to_string(root().join(&name)).unwrap();
    parse_material(&name, &text).unwrap().bounds
}

fn fixture(name: &str) -> Result<JobFile, ConfigError> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/jobs")
        .join(name);
    parse_job(name, &std::fs::read_to_string(path).unwrap())
}

fn assert_stock(values: &JobValues, expected: [f64; 6]) {
    let stock = values.stock.unwrap();
    let [x, y, length, width, thickness, top_z] = expected;
    assert_eq!(
        (
            stock.x,
            stock.y,
            stock.length,
            stock.width,
            stock.thickness,
            stock.top_z
        ),
        (
            Mm(x),
            Mm(y),
            Mm(length),
            Mm(width),
            Mm(thickness),
            Mm(top_z)
        )
    );
}

#[test]
fn c1_pine_sign_loads_with_the_values_of_the_spec() {
    let file = shipped("pine-sign");
    let values = file.fill(&blank("pine"));
    assert_eq!(values.machine.as_deref(), Some("hobby-router"));
    assert_eq!(values.tools.as_deref(), Some("hobby-tools"));
    assert_eq!(values.material.as_deref(), Some("pine"));
    // Pine's blank is 20 mm thick with its top at 0; 18 mm moves only the top: bottom -20, top -2.
    assert_stock(&values, [50.0, 40.0, 160.0, 90.0, 18.0, -2.0]);
    let bounds = values.stock.unwrap().to_box();
    assert_eq!(
        (bounds.x0, bounds.x1, bounds.y0, bounds.y1),
        (Mm(50.0), Mm(210.0), Mm(40.0), Mm(130.0))
    );
    assert_eq!((bounds.top_z, bounds.bottom_z), (Mm(-2.0), Mm(-20.0)));
    assert_eq!(effective_cell(&bounds, Mm(0.15)), Mm(0.15));
    assert_eq!(values.anchor, Anchor::FrontLeft);
    let zero = origin_point(values.anchor, &bounds).unwrap();
    assert_eq!((zero.x, zero.y, zero.z), (Mm(50.0), Mm(40.0), Mm(-2.0)));
    assert_eq!(values.start_tool, Some(2));
    assert!(values.confirm);
    assert!(values.mounts.is_empty());
    assert_eq!((values.plate, values.setter), (None, None));
}

#[test]
fn c1_probe_demo_moves_the_plate_and_the_setter() {
    let values = shipped("probe-demo").fill(&blank("pine-probe"));
    assert_eq!(values.machine.as_deref(), Some("probe-router"));
    assert_eq!(
        values.plate,
        Some(Point {
            x: Mm(80.0),
            y: Mm(40.0)
        })
    );
    assert_eq!(
        values.setter,
        Some(Point {
            x: Mm(250.0),
            y: Mm(150.0)
        })
    );
    assert_eq!(values.anchor, Anchor::Machine);
    assert_eq!(origin_point(values.anchor, &blank("pine-probe")), None);
    assert_eq!(values.start_tool, Some(1));
    assert!(!values.confirm);
    assert_eq!(values.stock, None, "no [stock]: the material's blank");
}

/// (fixture, line, column, words the message must hold)
const ERRORS: [(&str, usize, usize, &[&str]); 8] = [
    ("unknown-key.toml", 3, 1, &["shape"]),
    ("wrong-type.toml", 4, 5, &["x"]),
    (
        "length-zero.toml",
        6,
        10,
        &["`length`", "above 0", "100000"],
    ),
    (
        "thickness-1001.toml",
        8,
        13,
        &["`thickness`", "1001", "1000"],
    ),
    (
        "anchor-middle.toml",
        4,
        10,
        &["`anchor`", "middle", "front-left"],
    ),
    (
        "start-tool-100.toml",
        4,
        14,
        &["`start_tool`", "100", "1 to 99"],
    ),
    (
        "mount-program-0.toml",
        7,
        11,
        &["`program`", "0", "1 to 99"],
    ),
    (
        "version-2.toml",
        1,
        18,
        &["`format_version`", "2", "reads 1"],
    ),
];

#[test]
fn c2_every_bad_file_gives_one_error_at_its_key() {
    for (name, line, column, words) in ERRORS {
        let error = fixture(name).unwrap_err();
        assert_eq!(
            (error.line, error.column),
            (line, column),
            "{name}: {error}"
        );
        assert_eq!(error.file, name);
        for word in words {
            assert!(error.message.contains(word), "{name}: {error}");
        }
        let text = error.to_string();
        assert!(
            text.starts_with(&format!("{name}:{line}:{column}: ")),
            "{text}"
        );
        assert_eq!(text.lines().count(), 1, "{text}");
    }
}

#[test]
fn c2_two_mounts_of_one_program_name_the_second() {
    let error = fixture("mounts-duplicate.toml").unwrap_err();
    assert_eq!((error.line, error.column), (8, 11), "{error}");
    assert!(error.message.contains("`program` 2"), "{error}");
}

#[test]
fn c2_the_key_positions_of_names_and_pads_are_kept_for_the_server() {
    let file = fixture("plate-without-plate.toml").unwrap();
    assert_eq!(file.keys.machine, Some((2, 1)));
    assert_eq!(file.keys.touch_plate, Some((4, 1)));
    assert_eq!(file.keys.tool_setter, None);
    let file = fixture("setter-without-setter.toml").unwrap();
    assert_eq!(file.keys.tool_setter, Some((4, 1)));
}

#[test]
fn c3_the_cell_grows_to_the_next_multiple_of_005_that_fits_4_million_cells() {
    let big = StockBox {
        x0: Mm(0.0),
        y0: Mm(0.0),
        x1: Mm(600.0),
        y1: Mm(400.0),
        top_z: Mm(0.0),
        bottom_z: Mm(-10.0),
    };
    // 0.15 mm gives 4000 x 2667 cells, 0.20 gives 3000 x 2000 (6 000 000), 0.25 gives 2400 x 1600 (3 840 000).
    let cell = effective_cell(&big, Mm(0.15));
    assert_eq!(cell, Mm(0.25));
    let stock = Stock::new(big, cell).unwrap();
    assert_eq!((stock.nx(), stock.ny()), (2400, 1600));
    let small = StockBox {
        x1: Mm(100.0),
        y1: Mm(60.0),
        ..big
    };
    assert_eq!(effective_cell(&small, Mm(0.15)), Mm(0.15));
    let huge = StockBox {
        x1: Mm(100_000.0),
        y1: Mm(100_000.0),
        ..big
    };
    // Corrected 2026-12-13: the first version expected an error here, but the spec says a large block never fails,
    // it gets coarser: 100 000 x 100 000 mm fits 4 000 000 cells at 50 mm (2000 x 2000).
    let cell = effective_cell(&huge, Mm(0.15));
    assert_eq!(cell, Mm(50.0));
    let stock = Stock::new_coarse(huge, cell).unwrap();
    assert_eq!((stock.nx(), stock.ny()), (2000, 2000));
}

#[test]
fn c9_a_written_job_reads_back_to_the_same_values() {
    let values = JobValues {
        machine: Some("hobby-router".to_owned()),
        tools: Some("hobby-tools".to_owned()),
        material: Some("pine".to_owned()),
        stock: Some(StockValues {
            x: Mm(73.4),
            y: Mm(-0.25),
            length: Mm(120.5),
            width: Mm(90.0),
            thickness: Mm(18.0),
            top_z: Mm(-2.0),
        }),
        anchor: Anchor::BackRight,
        plate: Some(Point {
            x: Mm(80.0),
            y: Mm(40.0),
        }),
        setter: Some(Point {
            x: Mm(250.0),
            y: Mm(150.0),
        }),
        start_tool: Some(3),
        confirm: true,
        mounts: vec![
            Mount {
                program: 2,
                tool: 3,
            },
            Mount {
                program: 5,
                tool: 1,
            },
        ],
    };
    let text = job_toml(&values);
    assert!(text.starts_with("format_version = 1\n"), "{text}");
    let back = parse_job("my-sign.toml", &text)
        .unwrap()
        .fill(&blank("pine"));
    assert_eq!(back, values, "{text}");
    // A job with nothing set writes only the version, the anchor and `confirm`.
    let bare = job_toml(&JobValues::default());
    assert_eq!(
        parse_job("bare.toml", &bare).unwrap().fill(&blank("pine")),
        JobValues::default(),
        "{bare}"
    );
}

#[test]
fn c17_a_stock_outside_the_travel_names_the_axes() {
    let inside = StockBox {
        x0: Mm(0.0),
        y0: Mm(0.0),
        x1: Mm(100.0),
        y1: Mm(60.0),
        top_z: Mm(0.0),
        bottom_z: Mm(-20.0),
    };
    let (x, y) = ((Mm(0.0), Mm(300.0)), (Mm(0.0), Mm(180.0)));
    assert!(stock_outside_travel(&inside, x, y).is_empty());
    let left = StockBox {
        x0: Mm(-50.0),
        x1: Mm(50.0),
        ..inside
    };
    assert_eq!(stock_outside_travel(&left, x, y), ["X"]);
    let both = StockBox {
        x1: Mm(301.0),
        y1: Mm(181.0),
        ..inside
    };
    assert_eq!(stock_outside_travel(&both, x, y), ["X", "Y"]);
}

type Edit = fn(&mut StockValues);

#[test]
fn c2_values_outside_their_ranges_name_the_field() {
    let mut values = JobValues {
        stock: Some(StockValues {
            x: Mm(0.0),
            y: Mm(0.0),
            length: Mm(10.0),
            width: Mm(10.0),
            thickness: Mm(5.0),
            top_z: Mm(0.0),
        }),
        ..JobValues::default()
    };
    assert_eq!(values.validate(), Ok(()));
    let edits: [(Edit, &str); 5] = [
        (|s| s.length = Mm(0.0), "length"),
        (|s| s.width = Mm(100_001.0), "width"),
        (|s| s.thickness = Mm(1001.0), "thickness"),
        (|s| s.x = Mm(200_000.0), "x"),
        (|s| s.y = Mm(f64::NAN), "y"),
    ];
    for (edit, word) in edits {
        let mut changed = values.clone();
        edit(changed.stock.as_mut().unwrap());
        let error = changed.validate().unwrap_err();
        assert_eq!(error.field, word, "{error}");
        assert!(error.to_string().contains(&format!("`{word}`")), "{error}");
    }
    values.start_tool = Some(100);
    assert_eq!(values.validate().unwrap_err().field, "start_tool");
    values.start_tool = None;
    values.mounts = vec![
        Mount {
            program: 2,
            tool: 3,
        },
        Mount {
            program: 2,
            tool: 4,
        },
    ];
    assert_eq!(values.validate().unwrap_err().field, "program");
}
