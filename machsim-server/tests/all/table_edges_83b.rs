//! Issue 83 part B, edges the tester listed: a stock larger than the table, a sender run and a scenario file with a table.
//! Expected values come from the spec (mr92 part B), written by hand.

use machsim_core::stream::{ServerMessage, WarningCode};

use crate::support::{Server, fixture, root, scratch, stand_in};

fn hello_of(server: &mut Server) -> ServerMessage {
    let mut client = server.connect();
    let message = client.read();
    assert!(
        matches!(message, ServerMessage::Hello { .. }),
        "{message:?}"
    );
    message
}

/// The table (x0, y0, x1, y1, top) and the stock's (bottom, top) of a `Hello`.
type Seen = ((f64, f64, f64, f64, Option<f64>), Option<(f64, f64)>);

fn table_and_stock(message: ServerMessage) -> Seen {
    let ServerMessage::Hello { machine, stock, .. } = message else {
        unreachable!()
    };
    let table = machine.table;
    (
        (
            table.x0.0,
            table.y0.0,
            table.x1.0,
            table.y1.0,
            table.top_z.map(|z| z.0),
        ),
        stock.map(|stock| (stock.bottom_z.0, stock.top_z.0)),
    )
}

#[test]
fn a_stock_larger_than_the_table_leaves_the_table_alone_and_warns_outside_the_travel_only() {
    let events = fixture("3axis-fast-a.events.txt.gz");
    let config = root().join("config");
    let mut server = Server::start(
        &scratch("83b-big-stock"),
        &[
            "--events",
            events.to_str().unwrap(),
            "--config",
            config.to_str().unwrap(),
            "--machine",
            "hobby-router",
            "--stock",
            "0,0,700,500,20",
            "--cell",
            "1",
        ],
    );
    let message = hello_of(&mut server);
    let ServerMessage::Hello { warnings, .. } = &message else {
        unreachable!()
    };
    let codes: Vec<_> = warnings.iter().map(|warning| warning.code).collect();
    assert!(
        codes.contains(&WarningCode::StockOutsideTravel),
        "{codes:?}"
    );
    assert!(!codes.contains(&WarningCode::StockInTable), "{codes:?}");
    let (table, stock) = table_and_stock(message);
    assert_eq!(
        table,
        (-20.0, -20.0, 320.0, 200.0, Some(-60.0)),
        "the table does not grow"
    );
    assert_eq!(stock, Some((-60.0, -40.0)), "it still lies on the table");
}

#[test]
fn a_scenario_file_with_a_machine_has_its_table_and_its_raised_stock() {
    let firmware = stand_in();
    let file = root().join("tests/fixtures/scenarios/sender.toml");
    let mut server = Server::start(
        &scratch("83b-scenario"),
        &[
            "--firmware",
            firmware.to_str().unwrap(),
            "--scenario",
            file.to_str().unwrap(),
        ],
    );
    let (table, stock) = table_and_stock(hello_of(&mut server));
    assert_eq!(table, (-20.0, -20.0, 320.0, 200.0, Some(-100.0)));
    assert_eq!(
        stock,
        Some((-80.0, -60.0)),
        "pine-probe states its top_z: on risers"
    );
}

#[test]
fn a_sender_run_has_the_table_of_its_machine() {
    let firmware = stand_in();
    let config = root().join("config");
    let mut server = Server::sender(
        &scratch("83b-sender"),
        &[
            "--firmware",
            firmware.to_str().unwrap(),
            "--config",
            config.to_str().unwrap(),
            "--machine",
            "hobby-router",
        ],
    );
    let _ = server.stdout_line();
    let (table, _) = table_and_stock(hello_of(&mut server));
    assert_eq!(table, (-20.0, -20.0, 320.0, 200.0, Some(-60.0)));
}
