//! Spec mr92 part B criteria 17 to 20 and 24 for the binary: the stock lies on the table, `--stock` states no Z,
//! `stock_in_table` at `Hello`, the table in `Hello`, and `tool_in_table` in the stream.
//! Expected values come from the spec, written by hand.

use machsim_core::stream::{ServerMessage, WarningCode};

use crate::support::{Client, Server, fixture, root, scratch};

fn config() -> String {
    root().join("config").to_string_lossy().into_owned()
}

fn fixture_config() -> String {
    root()
        .join("tests/fixtures/table-config")
        .to_string_lossy()
        .into_owned()
}

fn events() -> String {
    fixture("3axis-fast-a.events.txt.gz")
        .to_string_lossy()
        .into_owned()
}

fn dip() -> String {
    root()
        .join("tests/fixtures/table-dip.events.txt.gz")
        .to_string_lossy()
        .into_owned()
}

struct Seen {
    table: machsim_core::table::Table,
    stock: Option<(f64, f64)>,
    warnings: Vec<(WarningCode, String)>,
}

fn hello(name: &str, args: &[&str]) -> Seen {
    let mut server = Server::start(&scratch(name), args);
    let mut client = server.connect();
    let ServerMessage::Hello {
        machine,
        stock,
        warnings,
        ..
    } = client.read()
    else {
        panic!("not a Hello");
    };
    Seen {
        table: machine.table,
        stock: stock.map(|stock| (stock.bottom_z.0, stock.top_z.0)),
        warnings: warnings
            .into_iter()
            .map(|warning| (warning.code, warning.text))
            .collect(),
    }
}

#[test]
fn c17_the_built_in_machine_keeps_its_stock_at_minus_20_to_0() {
    let seen = hello("mr92b-builtin", &["--events", &events()]);
    assert_eq!(seen.stock, Some((-20.0, 0.0)));
    assert_eq!(seen.table.top_z, Some(machsim_core::Mm(-20.0)));
    assert!(seen.warnings.is_empty(), "{:?}", seen.warnings);
}

#[test]
fn c18_a_blank_lies_on_the_table_flags_and_job_included() {
    let hobby = [
        "--events",
        &events(),
        "--config",
        &config(),
        "--machine",
        "hobby-router",
    ];
    let with = |name: &str, extra: &[&str]| {
        let args: Vec<&str> = hobby.iter().chain(extra).copied().collect();
        hello(name, &args)
    };
    let pine = with("mr92b-pine", &["--material", "pine"]);
    assert_eq!(pine.stock, Some((-60.0, -40.0)));
    assert_eq!(pine.table.top_z, Some(machsim_core::Mm(-60.0)));
    let flag = with("mr92b-flag", &["--stock", "0,0,100,60,20"]);
    assert_eq!(flag.stock, Some((-60.0, -40.0)));
    let job = hello(
        "mr92b-job",
        &[
            "--events",
            &events(),
            "--config",
            &config(),
            "--job",
            "pine-sign",
        ],
    );
    assert_eq!(job.stock, Some((-60.0, -42.0)));
}

#[test]
fn c19_a_raised_stock_has_no_warning_and_one_sunk_into_the_table_has_one() {
    let probe = [
        "--events",
        &events(),
        "--config",
        &config(),
        "--machine",
        "probe-router",
        "--material",
        "pine-probe",
    ];
    let raised = hello("mr92b-raised", &probe);
    assert_eq!(raised.stock, Some((-80.0, -60.0)));
    assert!(raised.warnings.is_empty(), "{:?}", raised.warnings);
    let sunk = hello(
        "mr92b-sunk",
        &[
            "--events",
            &events(),
            "--config",
            &fixture_config(),
            "--machine",
            "offset-router",
            "--material",
            "pine-sunk",
        ],
    );
    assert_eq!(sunk.stock, Some((-90.0, -70.0)));
    let found: Vec<_> = sunk
        .warnings
        .iter()
        .filter(|(code, _)| *code == WarningCode::StockInTable)
        .collect();
    assert_eq!(found.len(), 1, "{:?}", sunk.warnings);
    assert_eq!(
        found[0].1,
        "The stock's bottom Z -90 is 30 mm below the table top -60"
    );
}

#[test]
fn c20_a_database_machine_has_its_table_and_the_stock_on_it() {
    let seen = hello(
        "mr92b-vf1",
        &[
            "--events",
            &events(),
            "--machine",
            "db:unclephil-volksfraese-vf1",
        ],
    );
    assert_eq!(
        (
            seen.table.x0.0,
            seen.table.x1.0,
            seen.table.y0.0,
            seen.table.y1.0
        ),
        (-120.0, 680.0, -145.0, 1055.0)
    );
    assert_eq!(seen.table.top_z, Some(machsim_core::Mm(-145.0)));
    // The default stock lies on it: Z -145..-125.
    assert_eq!(seen.stock, Some((-145.0, -125.0)));
}

fn warnings_in(client: &mut Client) -> Vec<(u64, String)> {
    client.max_and_play();
    client
        .until_ended()
        .into_iter()
        .filter_map(|message| match message {
            ServerMessage::Warning {
                at_ns,
                code: WarningCode::ToolInTable,
                text,
            } => Some((at_ns.0, text)),
            _ => None,
        })
        .collect()
}

#[test]
fn c24_the_dip_gives_two_warnings_and_a_second_connection_the_same() {
    let mut server = Server::start(
        &scratch("mr92b-dip"),
        &[
            "--events",
            &dip(),
            "--config",
            &config(),
            "--machine",
            "probe-router",
            "--tools",
            "probe-tools",
            "--material",
            "pine-probe",
        ],
    );
    let first = warnings_in(&mut server.connect());
    assert_eq!(first.len(), 2, "{first:?}");
    assert!(first[0].1.contains("X 100 Y 100"), "{}", first[0].1);
    assert!(first[0].1.contains("-100.004"), "{}", first[0].1);
    let second = warnings_in(&mut server.connect());
    assert_eq!(first, second);
}

/// Sends `Configure` with a machine and returns the stock and table of the `Hello` that answers.
fn configure_machine(client: &mut Client, machine: &str) -> Seen {
    client.send(&machsim_core::stream::ClientMessage::Configure {
        machine: Some(machine.to_owned()),
        tools: None,
        material: None,
        job: None,
    });
    loop {
        if let ServerMessage::Hello {
            machine,
            stock,
            warnings,
            ..
        } = client.read()
        {
            return Seen {
                table: machine.table,
                stock: stock.map(|stock| (stock.bottom_z.0, stock.top_z.0)),
                warnings: warnings
                    .into_iter()
                    .map(|warning| (warning.code, warning.text))
                    .collect(),
            };
        }
    }
}

#[test]
fn c18_a_job_stock_without_top_z_follows_a_machine_change_to_the_new_table() {
    // pine-sign on hobby-router rests at Z -60..-42; the same job file on VF1 rests at -145..-127.
    let args = [
        "--events",
        &events(),
        "--config",
        &config(),
        "--job",
        "pine-sign",
    ];
    let mut server = Server::start(&scratch("mr92b-follow-job"), &args);
    let mut client = server.connect();
    assert!(matches!(client.read(), ServerMessage::Hello { .. }));
    let first = configure_machine(&mut client, "db:unclephil-volksfraese-vf1");
    assert_eq!(first.stock, Some((-145.0, -127.0)));
    assert!(first.warnings.is_empty(), "{:?}", first.warnings);
    let back = configure_machine(&mut client, "probe-router");
    assert_eq!(back.stock, Some((-100.0, -82.0)));
}

fn explicit_job_stays(top_z: f64, expected: (f64, f64), dir_name: &str) {
    let dir = scratch(dir_name);
    std::fs::create_dir_all(dir.join("jobs")).unwrap();
    let source = root().join("config");
    let copy = dir.join("config");
    for sub in ["machines", "tools", "materials", "jobs"] {
        std::fs::create_dir_all(copy.join(sub)).unwrap();
        for entry in std::fs::read_dir(source.join(sub)).unwrap() {
            let entry = entry.unwrap();
            std::fs::copy(entry.path(), copy.join(sub).join(entry.file_name())).unwrap();
        }
    }
    std::fs::write(
        copy.join("jobs/raised.toml"),
        format!("format_version = 1\nmachine = \"hobby-router\"\n\n[stock]\nx = 0\ny = 0\nlength = 100\nwidth = 60\nthickness = 18\ntop_z = {top_z}\n"),
    )
    .unwrap();
    let copy = copy.to_string_lossy().into_owned();
    let mut server = Server::start(
        &dir,
        &["--events", &events(), "--config", &copy, "--job", "raised"],
    );
    let mut client = server.connect();
    assert!(matches!(client.read(), ServerMessage::Hello { .. }));
    let moved = configure_machine(&mut client, "probe-router");
    assert_eq!(moved.stock, Some(expected), "explicit top_z stays");
}

#[test]
fn c18_an_explicit_top_z_of_a_job_stays_when_the_machine_changes() {
    explicit_job_stays(-30.0, (-48.0, -30.0), "mr92b-explicit-job");
}

#[test]
fn c18_an_explicit_top_z_that_rests_on_the_old_table_stays_too() {
    // hobby-router's table top is -60: -42 - 18 rests on it, yet the job file says -42 (spec part B: explicit stays).
    explicit_job_stays(-42.0, (-60.0, -42.0), "mr92b-explicit-resting-job");
}

#[test]
fn c18_a_default_stock_after_set_job_follows_a_machine_change() {
    // atc-router: table top -120, default stock -120..-100; an edited anchor keeps the values in the request.
    let args = [
        "--events",
        &events(),
        "--config",
        &config(),
        "--machine",
        "atc-router",
    ];
    let mut server = Server::start(&scratch("mr92b-follow-setjob"), &args);
    let mut client = server.connect();
    assert!(matches!(client.read(), ServerMessage::Hello { .. }));
    client.send_raw(r#"{"t":"SetJob","job":{"anchor":"front-left","stock":{"x":0,"y":0,"length":100,"width":60,"thickness":20,"top_z":-100}}}"#);
    // The edit restarts the run with a Hello of its own; the machine change answers with the next one.
    while !matches!(client.read(), ServerMessage::Hello { .. }) {}
    let moved = configure_machine(&mut client, "hobby-router");
    assert_eq!(moved.stock.map(|(bottom, _)| bottom), Some(-60.0));
    assert!(moved.warnings.is_empty(), "{:?}", moved.warnings);
}

#[test]
fn c18_a_stock_from_set_job_on_a_machine_without_a_table_follows_to_the_new_table() {
    // The laser has no table, so nothing says where the stock lay; with no job file it was never positioned in Z
    // either, and lies on the new machine's table (hobby-router: top -60).
    let args = [
        "--events",
        &events(),
        "--config",
        &config(),
        "--machine",
        "diode-laser-10w",
    ];
    let mut server = Server::start(&scratch("mr92b-follow-tableless"), &args);
    let mut client = server.connect();
    assert!(matches!(client.read(), ServerMessage::Hello { .. }));
    client.send_raw(r#"{"t":"SetJob","job":{"anchor":"front-left","stock":{"x":0,"y":0,"length":100,"width":60,"thickness":20,"top_z":-100}}}"#);
    while !matches!(client.read(), ServerMessage::Hello { .. }) {}
    let moved = configure_machine(&mut client, "hobby-router");
    assert_eq!(moved.stock, Some((-60.0, -40.0)));
}
