//! Spec n030 criterion 17 over the socket: `Hello` with the probes and the gauge lengths, `Probe` at the `P` events of the
//! recorded run of `tool-length.nc`, the stock at `Ended`, and a seek while the probe is triggered.

use machsim_core::config::{parse_machine, parse_material, parse_tools};
use machsim_core::cut::StockRun;
use machsim_core::stock::{CellRect, Stock};
use machsim_core::stream::{ClientMessage, ServerMessage};
use machsim_core::{ClockRate, Mm, Ns, ToolNumber, parse_events};

use crate::support::{Server, fixture, root, scratch};

fn server(name: &str) -> Server {
    let config = root().join("config");
    let events = fixture("tool-length.events.txt.gz");
    Server::start(
        &scratch(name),
        &[
            "--config",
            config.to_str().unwrap(),
            "--machine",
            "probe-router",
            "--tools",
            "probe-tools",
            "--material",
            "pine-probe",
            "--events",
            events.to_str().unwrap(),
        ],
    )
}

fn ns(ticks: u64) -> Ns {
    Ns(ticks * 1_000_000_000 / 16_000_000)
}

/// The core's stock after the whole recorded run.
fn core_stock() -> Stock {
    let read = |path: &str| std::fs::read_to_string(root().join(path)).unwrap();
    let machine = parse_machine("m", &read("config/machines/probe-router.toml")).unwrap();
    let tools = parse_tools("t", &read("config/tools/probe-tools.toml"))
        .unwrap()
        .tools;
    let material = parse_material("p", &read("config/materials/pine-probe.toml")).unwrap();
    let mut run = StockRun::new(
        &machine.machine,
        Stock::new(material.bounds, material.cell).unwrap(),
        tools,
    );
    let text = {
        let mut text = String::new();
        std::io::Read::read_to_string(
            &mut flate2::read::GzDecoder::new(
                std::fs::File::open(fixture("tool-length.events.txt.gz")).unwrap(),
            ),
            &mut text,
        )
        .unwrap();
        text
    };
    run.feed(&parse_events(&text, ClockRate::GRBLHAL_SIM).unwrap())
        .unwrap();
    run.stock().clone()
}

fn apply(grid: &mut Stock, message: &ServerMessage) {
    let ServerMessage::StockDelta {
        i0,
        j0,
        w,
        h,
        heights_um,
        ..
    } = message
    else {
        return;
    };
    assert!(grid.set_cells(
        CellRect {
            i0: *i0,
            j0: *j0,
            w: *w,
            h: *h
        },
        heights_um
    ));
}

#[test]
fn c17_hello_probe_messages_and_the_stock_at_the_end() {
    let mut server = server("n030-c17");
    let mut client = server.connect();
    let ServerMessage::Hello {
        format_version,
        probes,
        tools,
        stock,
        ..
    } = client.read()
    else {
        panic!("not a Hello");
    };
    assert_eq!(format_version, 17);
    let setter = probes.setter.unwrap();
    assert_eq!(
        (setter.x, setter.y, setter.diameter, setter.top_z),
        (Mm(280.0), Mm(160.0), Mm(10.0), Mm(-70.0))
    );
    let plate = probes.plate.unwrap();
    assert_eq!(
        (
            plate.x,
            plate.y,
            plate.width,
            plate.depth,
            plate.thickness,
            plate.top_z
        ),
        (Mm(20.0), Mm(20.0), Mm(30.0), Mm(30.0), Mm(10.0), Mm(-50.0))
    );
    let gauge = |number| {
        tools
            .iter()
            .find(|t| t.number == ToolNumber(number))
            .unwrap()
            .gauge_length
    };
    assert_eq!((gauge(1), gauge(2)), (Mm(40.0), Mm(32.5)));
    let mut grid = stock.unwrap().flat_stock().unwrap();

    client.max_and_play();
    let out = client.until_ended();
    let probes: Vec<(Ns, bool)> = out
        .iter()
        .filter_map(|message| match message {
            ServerMessage::Probe { at_ns, triggered } => Some((*at_ns, *triggered)),
            _ => None,
        })
        .collect();
    // The P events of tests/fixtures/tool-length.events.txt.gz, by their ticks.
    let expected: Vec<(Ns, bool)> = [
        (133_876_081, true),
        (178_731_783, false),
        (884_212_479, true),
        (910_912_839, false),
        (2_368_281_841, true),
        (2_394_950_349, false),
    ]
    .into_iter()
    .map(|(ticks, level)| (ns(ticks), level))
    .collect();
    assert_eq!(probes, expected);
    for message in &out {
        apply(&mut grid, message);
    }
    assert_eq!(grid, core_stock());
}

#[test]
fn c17_a_seek_while_triggered_sends_reset_the_whole_grid_then_probe_true() {
    let mut server = server("n030-c17-seek");
    let mut client = server.connect();
    let ServerMessage::Hello { .. } = client.read() else {
        panic!("not a Hello");
    };
    // Between `P 1` at tick 884 212 479 and `P 0` at 910 912 839.
    let target = ns(900_000_000);
    client.send(&ClientMessage::Seek {
        at_ns: i64::try_from(target.0).unwrap(),
    });
    let mut seen = Vec::new();
    loop {
        let message = client.read();
        if let ServerMessage::Reset { .. } = message {
            seen.push(message);
            break;
        }
    }
    // After the Reset: the whole grid, then the replayed path with its probe changes; the last one is `true`.
    loop {
        let message = client.read();
        let done = matches!(message, ServerMessage::State { .. });
        seen.push(message);
        if done {
            break;
        }
    }
    let first_delta = seen
        .iter()
        .position(|m| matches!(m, ServerMessage::StockDelta { .. }))
        .unwrap();
    let last_probe = seen
        .iter()
        .rposition(|m| matches!(m, ServerMessage::Probe { .. }))
        .unwrap();
    assert!(
        first_delta < last_probe,
        "the grid comes before the probe level"
    );
    assert!(matches!(
        seen[last_probe],
        ServerMessage::Probe {
            triggered: true,
            ..
        }
    ));
}
