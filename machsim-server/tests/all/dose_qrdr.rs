//! Spec qrdr parts C and D for `machsim-server`: the sheet of a laser run, the dose in the stream, the error for a material
//! without `[laser]` (criteria 18, 25, 27, 28). Recorded runs only; no firmware.

use machsim_core::stream::{ServerMessage, WarningCode};

use crate::support::{Server, fixture, root, scratch};

fn start(name: &str, events: &str, extra: &[&str]) -> Server {
    let dir = scratch(name);
    let events = fixture(events);
    let config = root().join("config");
    let mut args = vec![
        "--events",
        events.to_str().unwrap(),
        "--config",
        config.to_str().unwrap(),
        "--job",
        "laser-demo",
    ];
    args.extend(extra);
    Server::start(&dir, &args)
}

#[test]
fn c28_the_laser_demo_hello_names_the_sheet_and_sends_no_heightmap() {
    let mut server = start("qrdr-c28", "laser-line.events.txt.gz", &[]);
    let mut client = server.connect();
    let ServerMessage::Hello {
        sheet, warnings, ..
    } = client.read()
    else {
        panic!("Hello first");
    };
    let sheet = sheet.expect("a laser run with a material has a sheet");
    assert_eq!((sheet.nx, sheet.ny), (3000, 2000));
    assert!((sheet.cell.0 - 0.1).abs() < 1e-9);
    assert!(
        warnings
            .iter()
            .all(|w| w.code != WarningCode::CellCoarserThanKerf)
    );
    client.max_and_play();
    let out = client.until_ended();
    assert!(
        !out.iter()
            .any(|m| matches!(m, ServerMessage::StockDelta { .. })),
        "no heightmap for a laser"
    );
    assert!(
        out.iter()
            .any(|m| matches!(m, ServerMessage::DoseDelta { .. }))
    );
    let ServerMessage::Meter { meter, .. } = out
        .iter()
        .rev()
        .find(|m| matches!(m, ServerMessage::Meter { .. }))
        .unwrap()
    else {
        unreachable!()
    };
    assert_eq!(meter.by_s.len(), 1);
    assert!(meter.energy_j.0 > 40.0, "{}", meter.energy_j.0);
}

#[test]
fn c28_a_large_sheet_gets_a_coarser_cell_and_the_warning() {
    let mut server = start(
        "qrdr-c28-big",
        "laser-line.events.txt.gz",
        &[
            "--material",
            "anodised-aluminium",
            "--stock",
            "0,0,450,400,1",
        ],
    );
    let mut client = server.connect();
    let ServerMessage::Hello {
        sheet, warnings, ..
    } = client.read()
    else {
        panic!("Hello first");
    };
    let sheet = sheet.unwrap();
    assert!((sheet.cell.0 - 0.15).abs() < 1e-9, "{:?}", sheet.cell);
    assert!(
        warnings
            .iter()
            .any(|w| w.code == WarningCode::CellCoarserThanKerf),
        "{warnings:?}"
    );
}

#[test]
fn c18_a_laser_run_with_a_material_without_laser_is_an_error_naming_the_material() {
    let dir = scratch("qrdr-c18");
    let events = fixture("laser-line.events.txt.gz");
    let config = root().join("config");
    let mut server = Server::start(
        &dir,
        &[
            "--events",
            events.to_str().unwrap(),
            "--config",
            config.to_str().unwrap(),
            "--machine",
            "diode-laser-10w",
            "--material",
            "pine",
        ],
    );
    let (status, stderr) = server.wait(30);
    assert!(!status.success(), "{stderr}");
    assert!(
        stderr.contains("material `pine`") && stderr.contains("[laser]"),
        "{stderr}"
    );
}

/// The laser presets state the fine dose cell (0.1 mm on 300 x 200 mm: 6 000 000 cells); a mill that uses one as its
/// material ignores `[laser]` and its heightmap gets a coarser cell instead of an error naming flags nobody gave.
#[test]
fn c28_a_mill_with_a_laser_preset_material_gets_a_heightmap_within_the_cell_limit() {
    let events = fixture("3axis-fast-a.events.txt.gz");
    let config = root().join("config");
    for material in ["plywood-3mm", "acrylic-3mm", "cardboard-2mm"] {
        let dir = scratch(&format!("qrdr-mill-{material}"));
        let mut server = Server::start(
            &dir,
            &[
                "--events",
                events.to_str().unwrap(),
                "--config",
                config.to_str().unwrap(),
                "--machine",
                "hobby-router",
                "--material",
                material,
            ],
        );
        let mut client = server.connect();
        let ServerMessage::Hello { stock, sheet, .. } = client.read() else {
            panic!("Hello first");
        };
        assert!(sheet.is_none(), "{material}: a mill has no laser sheet");
        let stock = stock.unwrap_or_else(|| panic!("{material}: a stock"));
        assert!(
            u64::from(stock.nx) * u64::from(stock.ny) <= 4_000_000,
            "{material}: {} x {}",
            stock.nx,
            stock.ny
        );
    }
}
