//! Spec mr92 part B criteria 15 to 20 and 24 to 26 (core): the machine file's `[table]`, the stock on the table, the
//! catalog's table rows, `tool_in_table` in the stream and the dump, the stream's `table` and the shipped files.
//! Expected values come from the spec, written by hand.

use std::path::Path;

use machsim_core::config::{ConfigError, parse_job, parse_machine, parse_material, parse_tools};
use machsim_core::cut::ToolTable;
use machsim_core::dump::{self, Input, LineCounts, Reads, Reason, Transport};
use machsim_core::playback::Playback;
use machsim_core::stock::StockBox;
use machsim_core::stream::{
    ClientMessage, MachineInfo, ServerMessage, SpeedFactor, WarningCode, decode_server,
    encode_server,
};
use machsim_core::table::{TABLE_MARGIN, Table};
use machsim_core::table_run::TableRun;
use machsim_core::{FirmwareEvent, Machine, Mm, Ns, Run};

use crate::support::polyline_events;

fn root() -> std::path::PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("..")
}

fn shipped(path: &str) -> (String, String) {
    (
        path.to_owned(),
        std::fs::read_to_string(root().join(path)).unwrap(),
    )
}

fn machine_fixture(name: &str) -> Result<Machine, ConfigError> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/config")
        .join(format!("{name}.toml"));
    let text = std::fs::read_to_string(path).unwrap();
    parse_machine(name, &text).map(|config| config.machine)
}

fn shipped_machine(stem: &str) -> Machine {
    let (name, text) = shipped(&format!("config/machines/{stem}.toml"));
    parse_machine(&name, &text).unwrap().machine
}

fn span(table: &Table) -> ([f64; 2], [f64; 2], Option<f64>) {
    (
        [table.x0.0, table.x1.0],
        [table.y0.0, table.y1.0],
        table.top_z.map(|top| top.0),
    )
}

#[test]
fn c15_the_table_keys_and_their_defaults() {
    let table = |name: &str| machine_fixture(name).unwrap().table();
    // top_z -50 on a Z travel -60..0: the size stays the default (travel + 20 mm), the top moves.
    let top = span(&table("table-top-z"));
    assert_eq!(top, ([-20.0, 580.0], [-20.0, 930.0], Some(-50.0)));
    // size 800 x 1200 on X 0..560, Y 0..910, centred: 120 mm left of X 0 and 145 mm in front of Y 0.
    let sized = span(&table("table-size"));
    assert_eq!(sized, ([-120.0, 680.0], [-145.0, 1055.0], Some(-60.0)));
    // offset [0, 0]: the table's front-left corner is the travel's.
    let corner = span(&table("table-size-offset-zero"));
    assert_eq!(corner, ([0.0, 800.0], [0.0, 1200.0], Some(-60.0)));
    // No [table]: the lowest Z, the travel plus 20 mm on every side.
    let hobby = span(&shipped_machine("hobby-router").table());
    assert_eq!(hobby, ([-20.0, 320.0], [-20.0, 200.0], Some(-60.0)));
    assert_eq!(TABLE_MARGIN, Mm(20.0));
}

#[test]
fn c16_each_bad_table_key_is_one_line_naming_the_key() {
    let bad = |name: &str| machine_fixture(name).unwrap_err();
    let cases = [
        ("table-size-zero", 20, "`size`"),
        ("table-size-one-number", 20, "`size`"),
        ("table-size-too-big", 20, "`size`"),
        ("table-offset-without-size", 20, "`offset`"),
        ("table-offset-too-big", 21, "`offset`"),
        ("table-top-above-travel", 20, "`top_z`"),
        ("table-unknown-key", 20, "`thickness`"),
        ("table-top-on-laser", 21, "`top_z`"),
    ];
    for (name, line, key) in cases {
        let error = bad(name);
        assert_eq!(error.line, line, "{name}: {error}");
        assert!(error.message.contains(key), "{name}: {error}");
        assert_eq!(error.file, name);
        assert!(!error.to_string().contains('\n'), "{name}");
    }
}

#[test]
fn c17_the_built_in_machine_has_its_table_at_minus_20() {
    let table = Machine::generic_3axis().table();
    assert_eq!(span(&table), ([-20.0, 320.0], [-20.0, 220.0], Some(-20.0)));
    let default = StockBox::default_box();
    assert_eq!((default.bottom_z.0, default.top_z.0), (-20.0, 0.0));
    // The default stock lies on the built-in table where it always lay.
    let resting = default.resting_on(table.top_z.unwrap());
    assert_eq!(resting, default);
}

#[test]
fn c18_a_blank_without_top_z_lies_on_the_table() {
    let (name, text) = shipped("config/materials/pine.toml");
    let pine = parse_material(&name, &text).unwrap();
    let hobby = shipped_machine("hobby-router");
    let blank = pine.blank_on(hobby.table().top_z);
    assert_eq!((blank.bottom_z.0, blank.top_z.0), (-60.0, -40.0));
    // A laser's sheet stays where the file says.
    let sheet = pine.blank_on(None);
    assert_eq!((sheet.bottom_z.0, sheet.top_z.0), (-20.0, 0.0));
    // The job `pine-sign` keeps its 18 mm block on the table: Z -60 to -42.
    let (name, text) = shipped("config/jobs/pine-sign.toml");
    let job = parse_job(&name, &text).unwrap().fill(&blank);
    let stock = job.stock.unwrap();
    assert_eq!(
        (stock.top_z.0 - stock.thickness.0, stock.top_z.0),
        (-60.0, -42.0)
    );
    // A blank that states its `top_z` stays.
    let (name, text) = shipped("config/materials/pine-probe.toml");
    let probe = parse_material(&name, &text).unwrap();
    let on_probe = probe.blank_on(shipped_machine("probe-router").table().top_z);
    assert_eq!((on_probe.bottom_z.0, on_probe.top_z.0), (-80.0, -60.0));
}

#[test]
fn c20_the_catalog_rows_of_the_table() {
    let catalog = machsim_core::catalog::Catalog::load().unwrap();
    let row = |mapped: &machsim_core::catalog::Mapped, key: &str| {
        mapped.facts.iter().find(|row| row.key == key).cloned()
    };
    // The pin has the VF1's `cnc.table`: 800 x 1200, the maintainer's own.
    let vf1 = catalog.resolve("unclephil-volksfraese-vf1").unwrap();
    let table = row(&vf1, "table").unwrap();
    assert_eq!(table.value, "800 × 1200 mm");
    assert_eq!(table.origin, machsim_core::catalog::Origin::Own);
    assert!(table.at.is_some());
    assert_eq!(row(&vf1, "table_offset").unwrap().value, "120, 145 mm");
    assert_eq!(
        row(&vf1, "table_offset").unwrap().constant.as_deref(),
        Some("TABLE_CENTRED")
    );
    assert_eq!(row(&vf1, "table_top_z").unwrap().value, "-145 mm");
    assert_eq!(
        span(&vf1.config.machine.table()),
        ([-120.0, 680.0], [-145.0, 1055.0], Some(-145.0))
    );
    // Without `cnc.table` (the entry as the database had it before): 600 x 950 assumed.
    let text = std::fs::read_to_string(
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests/fixtures/catalog/mr92b-vf1-no-table.toml"),
    )
    .unwrap();
    let entry = machsim_core::catalog::Catalog::read_entry("mr92b-vf1-no-table", &text).unwrap();
    let plain = machsim_core::catalog::Mapped::of(&entry).unwrap();
    assert_eq!(row(&plain, "table").unwrap().value, "600 × 950 mm");
    assert_eq!(
        row(&plain, "table").unwrap().origin,
        machsim_core::catalog::Origin::Assumed
    );
    assert_eq!(
        row(&plain, "table").unwrap().constant.as_deref(),
        Some("TABLE_MARGIN")
    );
    assert_eq!(row(&plain, "table_offset").unwrap().value, "20, 20 mm");
    assert_eq!(row(&plain, "table_top_z").unwrap().value, "-145 mm");
    assert_eq!(
        row(&plain, "table_top_z").unwrap().constant.as_deref(),
        Some("TABLE_TOP_AT_TRAVEL_MIN")
    );
    assert_eq!(
        span(&plain.config.machine.table()),
        ([-20.0, 580.0], [-20.0, 930.0], Some(-145.0))
    );
    // The AltMill: 1305 x 2500 assumed, top at its travel minimum.
    let altmill = catalog.resolve("sienci-altmill-4x8").unwrap();
    assert_eq!(row(&altmill, "table").unwrap().value, "1305 × 2500 mm");
    assert_eq!(row(&altmill, "table_top_z").unwrap().value, "-210 mm");
    assert_eq!(altmill.config.machine.table().top_z, Some(Mm(-210.0)));
    // A laser: its bed and the offset, no top.
    let falcon = catalog.resolve("creality-falcon2-40w").unwrap();
    for key in ["table", "table_offset"] {
        let found = row(&falcon, key).unwrap();
        assert_eq!(
            found.origin,
            machsim_core::catalog::Origin::Assumed,
            "{key}"
        );
    }
    assert!(row(&falcon, "table_top_z").is_none());
    assert_eq!(falcon.config.machine.table().top_z, None);
}

fn probe_tools() -> ToolTable {
    let (name, text) = shipped("config/tools/probe-tools.toml");
    parse_tools(&name, &text).unwrap().tools
}

/// The moves of criterion 24: X 100 Y 100, down to machine Z -70, up to -50, down to -65, up to 0.
fn moves() -> Vec<FirmwareEvent> {
    polyline_events(
        &[
            [100.0, 100.0, 0.0],
            [100.0, 100.0, -70.0],
            [100.0, 100.0, -50.0],
            [100.0, 100.0, -65.0],
            [100.0, 100.0, 0.0],
        ],
        1,
    )
}

fn warnings_of(messages: &[ServerMessage]) -> Vec<(Ns, WarningCode, String)> {
    messages
        .iter()
        .filter_map(|message| match message {
            ServerMessage::Warning {
                at_ns, code, text, ..
            } if *code == WarningCode::ToolInTable => Some((*at_ns, *code, text.clone())),
            _ => None,
        })
        .collect()
}

fn play(machine: &Machine, events: Vec<FirmwareEvent>) -> Vec<ServerMessage> {
    let run = Run::new(machine.clone(), events).unwrap();
    let mut playback = Playback::recorded(&run)
        .unwrap()
        .with_cutting(None, probe_tools());
    let mut out = playback.begin();
    out.extend(playback.handle(&ClientMessage::Speed {
        factor: SpeedFactor::Max,
    }));
    out.extend(playback.handle(&ClientMessage::Play));
    for _ in 0..100_000 {
        let batch = playback.advance(Ns(16_666_667));
        let done = batch
            .iter()
            .any(|message| matches!(message, ServerMessage::Ended { .. }));
        out.extend(batch);
        if done {
            return out;
        }
    }
    panic!("no Ended");
}

#[test]
fn c24_tool_in_table_once_per_episode_in_the_stream() {
    let machine = shipped_machine("probe-router");
    let events = moves();
    let found = warnings_of(&play(&machine, events.clone()));
    assert_eq!(found.len(), 2, "{found:?}");
    // The first step whose tip (machine Z minus 40) is below -100.001: Z -60.004, tip -100.004.
    let text = &found[0].2;
    assert!(text.contains("X 100 Y 100"), "{text}");
    assert!(text.contains("-100.004"), "{text}");
    assert!(text.contains("0.004 mm below the table top -100"), "{text}");
    assert!(found[0].0 < found[1].0);
    // Two replays give the same warnings.
    assert_eq!(found, warnings_of(&play(&machine, events)));
}

#[test]
fn c24_a_tip_exactly_at_the_top_gives_none_and_a_laser_never() {
    let machine = shipped_machine("probe-router");
    // Machine Z -60 with the 40 mm tool: the tip is exactly -100.
    let at_top = polyline_events(&[[100.0, 100.0, 0.0], [100.0, 100.0, -60.0]], 1);
    assert!(warnings_of(&play(&machine, at_top)).is_empty());
    // A laser has no table top: nothing to check.
    let laser = shipped_machine("diode-laser-10w");
    assert!(TableRun::new(&laser, ToolTable::new(), None).is_none());
}

#[test]
fn c24_a_position_off_the_table_gives_none() {
    // The same moves where X 100 Y 100 is off the table.
    let machine = machine_fixture("table-off-the-travel").unwrap();
    assert!(warnings_of(&play(&machine, moves())).is_empty());
}

#[test]
fn c24_the_dump_has_the_warnings() {
    let machine = shipped_machine("probe-router");
    let tools = probe_tools();
    let events = moves();
    let reads = Reads::default();
    let dump = dump::build(&Input {
        reason: Reason::Request,
        scenario: None,
        job: None,
        machine: &machine,
        events: &events,
        reads: &reads,
        lines: LineCounts::default(),
        transport: Transport::default(),
        sheet: None,
        tools: &tools,
    });
    let text = dump.to_line();
    assert_eq!(
        text.matches("\"kind\":\"tool_in_table\"").count(),
        2,
        "{text}"
    );
}

#[test]
fn c25_the_table_and_both_warning_codes_round_trip() {
    let machine = Machine::generic_3axis();
    let info = MachineInfo::from(&machine);
    assert_eq!(info.table.top_z, Some(Mm(-20.0)));
    let laser = MachineInfo::from(&shipped_machine("diode-laser-10w"));
    assert_eq!(laser.table.top_z, None);
    let line = serde_json::to_string(&laser).unwrap();
    assert!(line.contains("\"top_z\":null"), "{line}");
    for code in [WarningCode::ToolInTable, WarningCode::StockInTable] {
        let message = ServerMessage::Warning {
            at_ns: Ns(5),
            code,
            text: "x".to_owned(),
        };
        let line = encode_server(&message);
        assert!(!line.contains('\n'));
        assert_eq!(decode_server(1, &line).unwrap(), Some(message));
    }
}

#[test]
fn c26_the_shipped_tables() {
    let table = |stem: &str| span(&shipped_machine(stem).table());
    assert_eq!(
        table("atc-router"),
        ([-40.0, 640.0], [-60.0, 460.0], Some(-120.0))
    );
    assert_eq!(table("hobby-router").2, Some(-60.0));
    assert_eq!(table("probe-router").2, Some(-100.0));
    for stem in ["diode-laser-10w", "diode-laser-curve"] {
        assert_eq!(
            table(stem),
            ([-20.0, 420.0], [-20.0, 420.0], None),
            "{stem}"
        );
    }
    // The rack at Y 380 stands on the ATC router's table.
    assert!(
        shipped_machine("atc-router")
            .table()
            .covers(Mm(150.0), Mm(380.0))
    );
}
