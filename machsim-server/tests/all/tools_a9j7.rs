//! Spec a9j7 part A on the server: criteria 1 and 3 to 11 over the socket. Expected values come from the spec; the files are
//! those of a copy of `config/` in the scratch folder, so that saving never touches the repository.

use std::fmt::Write as _;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::time::Duration;

use machsim_core::Mm;
use machsim_core::ToolNumber;
use machsim_core::stream::{
    ClientMessage, ErrorCode, LibraryInfo, LibraryValues, LiveState, ServerMessage, StockInfo,
    ToolInfo, ToolShape,
};

use crate::support::{Client, Server, fixture, root, scratch, stand_in};

fn copy_dir(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for entry in std::fs::read_dir(from).unwrap() {
        let path = entry.unwrap().path();
        let target = to.join(path.file_name().unwrap());
        if path.is_dir() {
            copy_dir(&path, &target);
        } else {
            std::fs::copy(&path, &target).unwrap();
        }
    }
}

fn config_copy(name: &str) -> (PathBuf, PathBuf) {
    let dir = scratch(name);
    let config = dir.join("config");
    copy_dir(&root().join("config"), &config);
    (dir, config)
}

/// What `Hello` says about the tools.
struct Seen {
    library: Option<LibraryInfo>,
    tools: Vec<ToolInfo>,
    stock: Option<StockInfo>,
    available_tools: Vec<String>,
    job: machsim_core::job::JobInfo,
}

impl Seen {
    fn of(message: &ServerMessage) -> Seen {
        let ServerMessage::Hello {
            library,
            tools,
            stock,
            available,
            job,
            ..
        } = message
        else {
            panic!("not a Hello: {message:?}");
        };
        Seen {
            library: library.clone(),
            tools: tools.clone(),
            stock: *stock,
            available_tools: available.tools.clone(),
            job: job.clone(),
        }
    }

    fn values(&self) -> LibraryValues {
        LibraryValues {
            name: self.library.as_ref().unwrap().title.clone(),
            tools: self.tools.clone(),
        }
    }
}

/// A recorded server on `3axis-lines` with the copy of `config/` and these flags; the client is past `Hello` and what follows.
fn recorded(name: &str, extra: &[&str]) -> (Server, Client, ServerMessage, PathBuf) {
    let (dir, config) = config_copy(name);
    let events = fixture("3axis-lines.events.txt.gz");
    let mut args = vec![
        "--events",
        events.to_str().unwrap(),
        "--config",
        config.to_str().unwrap(),
    ];
    args.extend(extra);
    let mut server = Server::start(&dir, &args);
    let mut client = server.connect();
    let hello = client.read();
    settle(&mut client);
    (server, client, hello, config)
}

/// Reads what follows `Hello` on a connection (the program, `Line`, `Position`, `State`) until the server is quiet.
fn settle(client: &mut Client) {
    while client.read_within(Duration::from_millis(150)).is_some() {}
}

fn until(client: &mut Client, found: impl Fn(&ServerMessage) -> bool) -> Vec<ServerMessage> {
    let mut out = Vec::new();
    loop {
        let message = client.read();
        let done = found(&message);
        out.push(message);
        if done {
            return out;
        }
    }
}

fn names(out: &[ServerMessage]) -> Vec<&'static str> {
    out.iter()
        .map(|message| match message {
            ServerMessage::Hello { .. } => "Hello",
            ServerMessage::Program { .. } => "Program",
            ServerMessage::Reset { .. } => "Reset",
            ServerMessage::StockDelta { .. } => "StockDelta",
            ServerMessage::State { .. } => "State",
            ServerMessage::Library { .. } => "Library",
            ServerMessage::Job { .. } => "Job",
            ServerMessage::Error { .. } => "Error",
            ServerMessage::LiveState { .. } => "LiveState",
            ServerMessage::Position { .. } => "Position",
            _ => "other",
        })
        .collect()
}

fn error_text(message: &ServerMessage, code: ErrorCode) -> String {
    match message {
        ServerMessage::Error { code: seen, text } if *seen == code => text.clone(),
        other => panic!("expected Error {code:?}, got {other:?}"),
    }
}

fn silent(client: &mut Client) {
    assert_eq!(
        client.read_within(Duration::from_millis(200)),
        None,
        "the server sent something"
    );
}

fn set(client: &mut Client, library: &LibraryValues) {
    client.send(&ClientMessage::SetTools {
        library: library.clone(),
    });
}

/// The heights of the stock after the run played to its end, in micrometres, whole grid.
fn end_heights(client: &mut Client, stock: &StockInfo) -> Vec<i64> {
    let cells = (stock.nx * stock.ny) as usize;
    let top = micrometres(stock.top_z.0);
    let mut heights = vec![top; cells];
    client.max_and_play();
    for message in until(client, |m| matches!(m, ServerMessage::Ended { .. })) {
        if let ServerMessage::StockDelta {
            i0,
            j0,
            w,
            h,
            heights_um,
            ..
        } = message
        {
            for row in 0..h {
                for column in 0..w {
                    let at = ((j0 + row) * stock.nx + i0 + column) as usize;
                    heights[at] = i64::from(heights_um[(row * w + column) as usize].0);
                }
            }
        }
    }
    heights
}

/// Millimetres as whole micrometres, as the stream's heights are.
fn micrometres(mm: f64) -> i64 {
    // A stock height is a few hundred millimetres at most.
    #[allow(clippy::cast_possible_truncation)]
    let um = (mm * 1000.0).round() as i64;
    um
}

fn removed(stock: &StockInfo, heights: &[i64]) -> i64 {
    let top = micrometres(stock.top_z.0);
    heights.iter().map(|height| top - height).sum()
}

// ---- criterion 1 -------------------------------------------------------------------------------------------------

#[test]
fn c1_hello_names_the_library_its_title_and_whether_it_is_unsaved() {
    let (_server, _client, hello, _) = recorded("a9j7-c1-hobby", &["--tools", "hobby-tools"]);
    let seen = Seen::of(&hello);
    assert_eq!(
        seen.library,
        Some(LibraryInfo {
            name: Some("hobby-tools".to_owned()),
            title: "Hobby tools".to_owned(),
            dirty: false,
        })
    );
    let (_server, _client, hello, _) = recorded("a9j7-c1-probe", &["--tools", "probe-tools"]);
    assert_eq!(Seen::of(&hello).library.unwrap().title, "Probe tools");
    let (_server, _client, hello, _) = recorded("a9j7-c1-none", &[]);
    assert_eq!(Seen::of(&hello).library, None);
}

type Edit = fn(&mut LibraryValues);

// ---- criterion 3: a refused SetTools leaves everything as it was ---------------------------------------------------

#[test]
#[allow(clippy::too_many_lines)]
fn c3_each_invalid_library_is_refused_with_the_key_and_the_limit_and_nothing_changes() {
    let (mut server, mut client, hello, _) = recorded("a9j7-c3", &["--tools", "hobby-tools"]);
    let first = Seen::of(&hello);
    let base = first.values();
    let cases: Vec<(&str, Edit, &str)> = vec![
        (
            "number 0",
            |l| l.tools[1].number = ToolNumber(0),
            "T0 number: ",
        ),
        (
            "number 100",
            |l| l.tools[1].number = ToolNumber(100),
            "T100 number: ",
        ),
        (
            "duplicate",
            |l| l.tools[1].number = ToolNumber(1),
            "T1 number: ",
        ),
        (
            "diameter 0",
            |l| l.tools[1].diameter = Mm(0.0),
            "T2 diameter: ",
        ),
        (
            "diameter 100.5",
            |l| l.tools[1].diameter = Mm(100.5),
            "T2 diameter: ",
        ),
        (
            "V without angle",
            |l| {
                l.tools[1].kind = ToolShape::V;
                l.tools[1].angle = None;
            },
            "T2 angle: ",
        ),
        (
            "angle 9",
            |l| {
                l.tools[3].angle = Some(machsim_core::Degrees(9.0));
            },
            "T4 angle: ",
        ),
        (
            "angle 171",
            |l| {
                l.tools[3].angle = Some(machsim_core::Degrees(171.0));
            },
            "T4 angle: ",
        ),
        (
            "angle on flat",
            |l| l.tools[1].angle = Some(machsim_core::Degrees(60.0)),
            "T2 angle: ",
        ),
        ("flutes 0", |l| l.tools[1].flutes = Some(0), "T2 flutes: "),
        ("flutes 21", |l| l.tools[1].flutes = Some(21), "T2 flutes: "),
        (
            "length 0",
            |l| l.tools[1].length = Some(Mm(0.0)),
            "T2 length: ",
        ),
        (
            "length 500.1",
            |l| l.tools[1].length = Some(Mm(500.1)),
            "T2 length: ",
        ),
        (
            "gauge -1",
            |l| l.tools[1].gauge_length = Mm(-1.0),
            "T2 gauge_length: ",
        ),
        (
            "gauge 500.1",
            |l| l.tools[1].gauge_length = Mm(500.1),
            "T2 gauge_length: ",
        ),
        (
            "no tool",
            |l| l.tools.clear(),
            "a library needs at least one tool",
        ),
        (
            "name empty",
            |l| l.tools[1].name = Some(String::new()),
            "T2 name: ",
        ),
        (
            "name 65",
            |l| l.tools[1].name = Some("x".repeat(65)),
            "T2 name: ",
        ),
        (
            "name line break",
            |l| l.tools[1].name = Some("a\nb".to_owned()),
            "T2 name: ",
        ),
        ("title empty", |l| l.name = String::new(), "name: "),
        ("title 65", |l| l.name = "x".repeat(65), "name: "),
    ];
    for (what, edit, start) in cases {
        let mut library = base.clone();
        edit(&mut library);
        set(&mut client, &library);
        let text = error_text(&client.read(), ErrorCode::Tools);
        assert!(text.contains(start), "{what}: {text}");
        silent(&mut client);
    }
    // The next client sees the same `Hello`: the working copy and the run stayed as they were.
    drop(client);
    let (_next, hello_again) = server.connect_after_leaving();
    let again = Seen::of(&hello_again);
    assert_eq!(again.library, first.library);
    assert_eq!(again.tools, first.tools);
    assert_eq!(again.stock, first.stock);
}

#[test]
fn c3_a_refused_set_tools_before_a_library_exists_says_to_start_one() {
    let (_server, mut client, _, _) = recorded("a9j7-c3-none", &[]);
    set(
        &mut client,
        &LibraryValues {
            name: "x".to_owned(),
            tools: vec![machsim_core::config::new_tool(ToolNumber(1))],
        },
    );
    let text = error_text(&client.read(), ErrorCode::Tools);
    assert_eq!(text, "no library: start one with New");
}

// ---- criterion 4: a change restarts the run ----------------------------------------------------------------------

#[test]
fn c4_a_wider_tool_restarts_the_playback_and_cuts_more() {
    let (_server, mut client, hello, _) = recorded("a9j7-c4-wide", &["--tools", "hobby-tools"]);
    let first = Seen::of(&hello);
    let stock = first.stock.unwrap();
    let before = removed(&stock, &end_heights(&mut client, &stock));
    let mut library = first.values();
    library.tools[0].diameter = Mm(10.0);
    set(&mut client, &library);
    let out = until(&mut client, |m| matches!(m, ServerMessage::State { .. }));
    let kinds = names(&out);
    assert_eq!(kinds.first(), Some(&"Hello"), "{kinds:?}");
    assert!(
        kinds.contains(&"Reset") && kinds.contains(&"StockDelta"),
        "{kinds:?}"
    );
    let seen = Seen::of(&out[0]);
    assert!(seen.library.as_ref().unwrap().dirty);
    assert_eq!(seen.tools[0].diameter, Mm(10.0));
    let ServerMessage::State { playing, at_ns, .. } = out.last().unwrap() else {
        unreachable!()
    };
    assert_eq!((*playing, at_ns.0), (false, 0));
    let after = removed(&stock, &end_heights(&mut client, &stock));
    assert!(after > before, "{after} should be more than {before}");
}

/// The lowest machine Z of `3axis-lines`: the drill cycle's `Z-3`.
const DRILL_Z: f64 = -3.0;

#[test]
fn c4_a_longer_gauge_length_puts_the_tip_lower_and_cuts_deeper() {
    // Spec criterion 4: gauge length 40 to 45, so the tip is 5 mm lower (machine Z minus 45, within 0.001 mm) and the cut is
    // deeper by that amount. The path never moves, so the lowest cell of the stock is the tip's own height. The test runs on
    // `hobby-router` (table top at Z -60): on the default machine the table is at -20, so a gauge of 40 or 45 mm would put the
    // tip below the table and the table would clamp it; here the tip (Z -48 at most) stays above the table, so nothing clamps it.
    let (_server, mut client, hello, _) = recorded(
        "a9j7-c4-gauge",
        &["--tools", "hobby-tools", "--machine", "hobby-router"],
    );
    let first = Seen::of(&hello);
    let stock = first.stock.unwrap();
    let deepest = |heights: &[i64]| *heights.iter().min().unwrap();
    let mut library = first.values();
    library.tools[0].gauge_length = Mm(40.0);
    set(&mut client, &library);
    let out = until(&mut client, |m| matches!(m, ServerMessage::State { .. }));
    assert_eq!(Seen::of(&out[0]).tools[0].gauge_length, Mm(40.0));
    let at_40 = deepest(&end_heights(&mut client, &stock));
    library.tools[0].gauge_length = Mm(45.0);
    set(&mut client, &library);
    let out = until(&mut client, |m| matches!(m, ServerMessage::State { .. }));
    assert_eq!(Seen::of(&out[0]).tools[0].gauge_length, Mm(45.0));
    let at_45 = deepest(&end_heights(&mut client, &stock));
    // Heights are whole micrometres, so 0.001 mm is one unit.
    assert!(
        (at_40 - at_45 - 5000).abs() <= 1,
        "deepest {at_40} um at 40 mm, {at_45} um at 45 mm"
    );
    // The absolute value: the lowest point of the program is the drill at Z -3, so the tip is at machine Z minus the gauge length.
    assert!(
        (at_45 - micrometres(DRILL_Z - 45.0)).abs() <= 1,
        "deepest {at_45} um, want {} um",
        micrometres(DRILL_Z - 45.0)
    );
}

// ---- criterion 5: a title only, and no change at all ----------------------------------------------------------------

#[test]
fn c5_a_new_title_is_one_library_message_and_equal_values_send_nothing() {
    let (_server, mut client, hello, _) = recorded("a9j7-c5", &["--tools", "hobby-tools"]);
    let first = Seen::of(&hello);
    let mut library = first.values();
    set(&mut client, &library);
    silent(&mut client);
    library.name = "Hobby tools, mine".to_owned();
    set(&mut client, &library);
    match client.read() {
        ServerMessage::Library {
            library: info,
            tools,
        } => {
            assert_eq!(info.title, "Hobby tools, mine");
            assert_eq!(info.name.as_deref(), Some("hobby-tools"));
            assert!(info.dirty);
            assert_eq!(tools, first.available_tools);
        }
        other => panic!("{other:?}"),
    }
    silent(&mut client);
}

// ---- criterion 6: a live run in setup, running and ended ------------------------------------------------------------

fn live(name: &str, extra: &[&str]) -> (Server, Client, ServerMessage) {
    live_program(name, "long-wait.nc", extra)
}

fn live_program(name: &str, program: &str, extra: &[&str]) -> (Server, Client, ServerMessage) {
    let (dir, config) = config_copy(name);
    let gcode = fixture(program);
    let firmware = stand_in();
    let mut args = vec![
        "--live",
        "--gcode",
        gcode.to_str().unwrap(),
        "--config",
        config.to_str().unwrap(),
        "--firmware",
        firmware.to_str().unwrap(),
    ];
    args.extend(extra);
    let mut server = Server::start(&dir, &args);
    let mut client = server.connect();
    let hello = client.read();
    settle(&mut client);
    (server, client, hello)
}

/// The rule file of the server's `number`th run, once the server has written it.
fn rules_of(server: &Server, number: u32) -> Vec<String> {
    let file = std::env::temp_dir()
        .join(format!("machsim-server-{}-{number}", server.child.id()))
        .join("events.txt.rules");
    let end = std::time::Instant::now() + Duration::from_secs(20);
    loop {
        if let Ok(text) = std::fs::read_to_string(&file)
            && text.ends_with('\n')
        {
            return text.lines().map(str::to_owned).collect();
        }
        assert!(
            std::time::Instant::now() < end,
            "no rule file {}",
            file.display()
        );
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// The z of every `box` and `disc` line of `tool`, in steps.
fn rule_zs(rules: &[String], tool: u32) -> Vec<i64> {
    rules
        .iter()
        .filter_map(|line| {
            let words: Vec<&str> = line.split_whitespace().collect();
            (matches!(words.first(), Some(&"box" | &"disc"))
                && words.get(1) == Some(&tool.to_string().as_str()))
            .then(|| words.last().unwrap().parse().unwrap())
        })
        .collect()
}

#[test]
fn c6_set_tools_in_setup_restarts_with_the_new_rules_and_is_refused_while_running() {
    let (server, mut client, hello) = live(
        "a9j7-c6",
        &["--job", "probe-demo", "--controller", "grblhal"],
    );
    let first = Seen::of(&hello);
    let library = first.values();
    assert_eq!(library.tools[1].gauge_length, Mm(32.5));
    // Run 1 with the file's tools: the rule file the firmware gets.
    client.send(&ClientMessage::Start);
    let before = rules_of(&server, 1);
    // Running: refused with the tools' own text, and nothing changes.
    let mut edited = library.clone();
    edited.tools[1].gauge_length = Mm(35.0);
    set(&mut client, &edited);
    let refused = until(&mut client, |m| matches!(m, ServerMessage::Error { .. }));
    assert_eq!(
        error_text(refused.last().unwrap(), ErrorCode::Running),
        "stop the run to change the tools"
    );
    client.send(&ClientMessage::NewTools);
    let refused = until(&mut client, |m| matches!(m, ServerMessage::Error { .. }));
    assert_eq!(
        error_text(refused.last().unwrap(), ErrorCode::Running),
        "stop the run to change the tools"
    );
    // A library can still be copied with Save as while the run runs.
    client.send(&ClientMessage::SaveTools {
        name: "copy-tools".to_owned(),
        replace: false,
        use_for_machine: false,
    });
    let saved = until(&mut client, |m| matches!(m, ServerMessage::Library { .. }));
    assert!(
        matches!(saved.last(), Some(ServerMessage::Library { library, .. }) if library.name.as_deref() == Some("copy-tools") && !library.dirty)
    );
    // Ended: it works as in setup.
    client.send(&ClientMessage::Stop);
    until(&mut client, |m| matches!(m, ServerMessage::Ended { .. }));
    set(&mut client, &edited);
    let out = until(&mut client, |m| {
        matches!(
            m,
            ServerMessage::LiveState {
                state: LiveState::Setup,
                ..
            }
        )
    });
    let seen = Seen::of(&out[0]);
    assert_eq!(seen.tools[1].gauge_length, Mm(35.0));
    assert!(seen.library.unwrap().dirty);
    client.send(&ClientMessage::Start);
    let after = rules_of(&server, 2);
    // 2.5 mm longer at 250 steps per mm: 625 steps higher for T2, nothing else moves.
    let (old, new) = (rule_zs(&before, 2), rule_zs(&after, 2));
    assert!(
        !old.is_empty() && old.len() == new.len(),
        "{before:?} {after:?}"
    );
    for (old, new) in old.iter().zip(&new) {
        assert_eq!(new - old, 625, "{before:?} {after:?}");
    }
    assert_eq!(rule_zs(&before, 1), rule_zs(&after, 1));
    assert_eq!(rule_zs(&before, 0), rule_zs(&after, 0));
    client.send(&ClientMessage::Stop);
    drop(client);
}

#[test]
fn c6_set_tools_and_new_tools_are_refused_while_the_run_is_held() {
    // `pine-sign` has `confirm` on, so the first manual tool change of `grblhal-3axis.nc` holds the run (hzak).
    let (_server, mut client, hello) =
        live_program("a9j7-c6-held", "grblhal-3axis.nc", &["--job", "pine-sign"]);
    let first = Seen::of(&hello);
    client.send(&ClientMessage::Start);
    until(&mut client, |m| {
        matches!(
            m,
            ServerMessage::LiveState {
                state: LiveState::Held,
                ..
            }
        )
    });
    let mut edited = first.values();
    edited.tools[0].diameter = Mm(first.tools[0].diameter.0 + 1.0);
    set(&mut client, &edited);
    let refused = until(&mut client, |m| matches!(m, ServerMessage::Error { .. }));
    assert_eq!(
        error_text(refused.last().unwrap(), ErrorCode::Running),
        "stop the run to change the tools"
    );
    client.send(&ClientMessage::NewTools);
    let refused = until(&mut client, |m| matches!(m, ServerMessage::Error { .. }));
    assert_eq!(
        error_text(refused.last().unwrap(), ErrorCode::Running),
        "stop the run to change the tools"
    );
    // Nothing changed: no restart, no `Library`, and the working copy is the file's.
    assert!(
        !names(&refused).contains(&"Reset") && !names(&refused).contains(&"Library"),
        "{:?}",
        names(&refused)
    );
    client.send(&ClientMessage::Stop);
}

// ---- criterion 7: a new library ---------------------------------------------------------------------------------------

#[test]
fn c7_new_tools_starts_a_library_of_one_flat_tool_and_restarts() {
    let (_server, mut client, _hello, _) = recorded("a9j7-c7", &["--tools", "hobby-tools"]);
    client.send(&ClientMessage::NewTools);
    let out = until(&mut client, |m| matches!(m, ServerMessage::State { .. }));
    let kinds = names(&out);
    assert_eq!(kinds.first(), Some(&"Hello"), "{kinds:?}");
    assert!(kinds.contains(&"Reset"), "{kinds:?}");
    let seen = Seen::of(&out[0]);
    assert_eq!(
        seen.library,
        Some(LibraryInfo {
            name: None,
            title: "New library".to_owned(),
            dirty: true
        })
    );
    assert_eq!(seen.tools.len(), 1);
    let tool = &seen.tools[0];
    assert_eq!(
        (tool.number, tool.kind, tool.diameter, tool.name.as_deref()),
        (
            ToolNumber(1),
            ToolShape::Flat,
            Mm(6.0),
            Some("Flat end mill 6 mm")
        )
    );
}

#[test]
fn c7_with_no_library_new_is_the_way_in() {
    let (_server, mut client, _hello, _) = recorded("a9j7-c7-none", &[]);
    client.send(&ClientMessage::NewTools);
    let out = until(&mut client, |m| matches!(m, ServerMessage::State { .. }));
    assert_eq!(Seen::of(&out[0]).library.unwrap().title, "New library");
}

// ---- criteria 8 and 9: Save -----------------------------------------------------------------------------------------

fn saved_hello(client: &mut Client) -> (LibraryInfo, Vec<String>) {
    match client.read() {
        ServerMessage::Library { library, tools } => (library, tools),
        other => panic!("{other:?}"),
    }
}

fn edited_library(client: &mut Client, seen: &Seen) -> LibraryValues {
    let mut library = seen.values();
    library.tools[1].diameter = Mm(4.0);
    set(client, &library);
    until(client, |m| matches!(m, ServerMessage::State { .. }));
    library
}

#[test]
fn c8_save_writes_the_file_from_the_working_copy_and_lists_it() {
    let (_server, mut client, hello, config) = recorded("a9j7-c8", &["--tools", "hobby-tools"]);
    let seen = Seen::of(&hello);
    let library = edited_library(&mut client, &seen);
    client.send(&ClientMessage::SaveTools {
        name: "my-tools".to_owned(),
        replace: false,
        use_for_machine: false,
    });
    let (info, tools) = saved_hello(&mut client);
    assert_eq!(
        info,
        LibraryInfo {
            name: Some("my-tools".to_owned()),
            title: "Hobby tools".to_owned(),
            dirty: false
        }
    );
    assert_eq!(
        tools,
        ["atc-tools", "hobby-tools", "my-tools", "probe-tools"]
    );
    // Criterion 10: the job's `tools` becomes the new name and the job is dirty, also for a run without a job file.
    match client.read() {
        ServerMessage::Job { job, .. } => {
            assert_eq!(job.values.tools.as_deref(), Some("my-tools"));
            assert_eq!(job.name, None);
            assert!(job.dirty);
        }
        other => panic!("{other:?}"),
    }
    silent(&mut client);
    let file = config.join("tools/my-tools.toml");
    let text = std::fs::read_to_string(&file).unwrap();
    assert_eq!(text, machsim_core::config::tools_toml(&library));
    assert!(text.contains("diameter = 4\n"), "{text}");
    assert!(!config.join("tools/.my-tools.toml.tmp").exists());
    // `Configure` loads equal values.
    client.send(&ClientMessage::Configure {
        machine: None,
        tools: Some("my-tools".to_owned()),
        material: None,
        job: None,
    });
    let out = until(&mut client, |m| matches!(m, ServerMessage::State { .. }));
    let loaded = Seen::of(&out[0]);
    assert_eq!(loaded.values().tools, library.tools);
    assert!(!loaded.library.unwrap().dirty);
}

#[test]
fn c8_a_bad_name_writes_nothing_and_an_unwritable_folder_keeps_the_copy_dirty() {
    let (_server, mut client, hello, config) = recorded("a9j7-c8-bad", &["--tools", "hobby-tools"]);
    let seen = Seen::of(&hello);
    edited_library(&mut client, &seen);
    let before = std::fs::read_dir(config.join("tools")).unwrap().count();
    for name in ["../x", "My Tools", "", &"a".repeat(65)] {
        client.send(&ClientMessage::SaveTools {
            name: name.to_owned(),
            replace: false,
            use_for_machine: false,
        });
        let text = error_text(&client.read(), ErrorCode::Save);
        assert!(text.contains("a-z, 0-9"), "{name:?}: {text}");
    }
    assert_eq!(
        std::fs::read_dir(config.join("tools")).unwrap().count(),
        before
    );
    assert!(!config.join("x.toml").exists());
    // An unwritable folder: the system's reason, and the copy is still unsaved.
    let folder = config.join("tools");
    std::fs::set_permissions(&folder, std::fs::Permissions::from_mode(0o555)).unwrap();
    client.send(&ClientMessage::SaveTools {
        name: "my-tools".to_owned(),
        replace: false,
        use_for_machine: false,
    });
    let refused = client.read();
    std::fs::set_permissions(&folder, std::fs::Permissions::from_mode(0o755)).unwrap();
    // Running as root can write anyway; the test only holds for the person who cannot.
    if let ServerMessage::Error { text, .. } = &refused {
        assert!(
            text.contains("my-tools.toml") && text.contains("denied"),
            "{text}"
        );
        client.send(&ClientMessage::SaveJob {
            name: "j".to_owned(),
        });
        let text = error_text(&client.read(), ErrorCode::Save);
        assert!(text.contains("unsaved changes"), "{text}");
    }
}

#[test]
fn c9_an_existing_file_is_only_replaced_with_replace_and_never_by_a_late_save_without_it() {
    let (_server, mut client, hello, config) = recorded("a9j7-c9", &["--tools", "hobby-tools"]);
    let seen = Seen::of(&hello);
    let library = edited_library(&mut client, &seen);
    let file = config.join("tools/my-tools.toml");
    std::fs::write(&file, "not a library\n").unwrap();
    client.send(&ClientMessage::SaveTools {
        name: "my-tools".to_owned(),
        replace: false,
        use_for_machine: false,
    });
    let text = error_text(&client.read(), ErrorCode::Save);
    assert!(text.ends_with("the file exists"), "{text}");
    assert_eq!(std::fs::read_to_string(&file).unwrap(), "not a library\n");
    assert!(!config.join("tools/.my-tools.toml.tmp").exists());
    client.send(&ClientMessage::SaveTools {
        name: "my-tools".to_owned(),
        replace: true,
        use_for_machine: false,
    });
    let (info, _) = saved_hello(&mut client);
    assert!(!info.dirty);
    assert_eq!(
        std::fs::read_to_string(&file).unwrap(),
        machsim_core::config::tools_toml(&library)
    );
}

#[test]
fn c9_save_on_the_librarys_own_file_keeps_its_comments() {
    let (_server, mut client, hello, config) = recorded("a9j7-c9-own", &["--tools", "probe-tools"]);
    let seen = Seen::of(&hello);
    let mut library = seen.values();
    library.tools[0].diameter = Mm(8.0);
    set(&mut client, &library);
    until(&mut client, |m| matches!(m, ServerMessage::State { .. }));
    client.send(&ClientMessage::SaveTools {
        name: "probe-tools".to_owned(),
        replace: true,
        use_for_machine: false,
    });
    saved_hello(&mut client);
    let text = std::fs::read_to_string(config.join("tools/probe-tools.toml")).unwrap();
    let golden = std::fs::read_to_string(
        root().join("tests/fixtures/tool-library/probe-tools.diameter-8.toml"),
    )
    .unwrap();
    assert_eq!(text, golden);
}

// ---- criterion 10: jobs and setups need a saved library -----------------------------------------------------------------

#[test]
fn c10_save_job_and_save_setup_wait_for_the_library_and_the_job_follows_its_name() {
    let (_server, mut client, hello, config) = recorded("a9j7-c10", &["--job", "pine-sign"]);
    let seen = Seen::of(&hello);
    assert_eq!(seen.job.values.tools.as_deref(), Some("hobby-tools"));
    let library = edited_library(&mut client, &seen);
    for message in [
        ClientMessage::SaveJob {
            name: "my-job".to_owned(),
        },
        ClientMessage::SaveSetup {
            name: "my-setup".to_owned(),
            replace: false,
        },
    ] {
        client.send(&message);
        let text = error_text(&client.read(), ErrorCode::Save);
        assert_eq!(text, "the tool library has unsaved changes: save it first");
    }
    assert!(!config.join("jobs/my-job.toml").exists());
    assert!(!config.join("scenarios/my-setup.toml").exists());
    client.send(&ClientMessage::SaveTools {
        name: "my-tools".to_owned(),
        replace: false,
        use_for_machine: false,
    });
    let first = client.read();
    assert!(matches!(first, ServerMessage::Library { .. }), "{first:?}");
    // The job names the new library and is unsaved (spec hzak).
    match client.read() {
        ServerMessage::Job { job, .. } => {
            assert_eq!(job.values.tools.as_deref(), Some("my-tools"));
            assert!(job.dirty);
        }
        other => panic!("{other:?}"),
    }
    client.send(&ClientMessage::SaveJob {
        name: "my-job".to_owned(),
    });
    match client.read() {
        ServerMessage::Job { job, .. } => assert!(!job.dirty),
        other => panic!("{other:?}"),
    }
    let text = std::fs::read_to_string(config.join("jobs/my-job.toml")).unwrap();
    assert!(text.contains("tools = \"my-tools\""), "{text}");
    drop(library);
}

#[test]
fn c10_a_setup_that_cannot_be_read_is_said_and_not_taken_for_a_saved_library() {
    // Not in the spec: `SaveJob` asks the setup whether the library is unsaved; when the files cannot be read for that, the
    // answer is the reading error (once it read as "saved" and the save went on).
    let (_server, mut client, hello, config) =
        recorded("a9j7-c10-unreadable", &["--job", "pine-sign"]);
    let seen = Seen::of(&hello);
    edited_library(&mut client, &seen);
    std::fs::remove_file(config.join("jobs/pine-sign.toml")).unwrap();
    client.send(&ClientMessage::SaveJob {
        name: "my-job".to_owned(),
    });
    let text = error_text(&client.read(), ErrorCode::Save);
    assert_ne!(text, "the tool library has unsaved changes: save it first");
    assert!(text.contains("pine-sign"), "{text}");
    assert!(!config.join("jobs/my-job.toml").exists());
}

// ---- criterion 11: reading the files again drops the copy ---------------------------------------------------------------

#[test]
fn c11_reload_and_configure_replace_the_working_copy_by_the_files() {
    let (_server, mut client, hello, _) = recorded("a9j7-c11", &["--tools", "hobby-tools"]);
    let seen = Seen::of(&hello);
    for message in [
        ClientMessage::Reload,
        ClientMessage::Configure {
            machine: None,
            tools: Some("atc-tools".to_owned()),
            material: None,
            job: None,
        },
    ] {
        edited_library(&mut client, &seen);
        client.send(&message);
        let out = until(&mut client, |m| matches!(m, ServerMessage::State { .. }));
        let after = Seen::of(&out[0]);
        let library = after.library.unwrap();
        assert!(!library.dirty, "{library:?}");
        assert!(
            after
                .tools
                .iter()
                .all(|tool| tool.diameter != Mm(4.0) || tool.number != ToolNumber(2))
        );
    }
}

#[test]
fn c10_a_library_that_was_never_saved_blocks_save_job_and_an_unedited_one_can_be_copied() {
    let (_server, mut client, hello, config) =
        recorded("a9j7-c10-new", &["--tools", "hobby-tools"]);
    client.send(&ClientMessage::NewTools);
    until(&mut client, |m| matches!(m, ServerMessage::State { .. }));
    client.send(&ClientMessage::SaveJob {
        name: "j".to_owned(),
    });
    let text = error_text(&client.read(), ErrorCode::Save);
    assert_eq!(text, "the tool library has unsaved changes: save it first");
    // Back to the file's library, unedited: Save as another name copies it.
    client.send(&ClientMessage::Configure {
        machine: None,
        tools: Some("hobby-tools".to_owned()),
        material: None,
        job: None,
    });
    until(&mut client, |m| matches!(m, ServerMessage::State { .. }));
    client.send(&ClientMessage::SaveTools {
        name: "copy".to_owned(),
        replace: false,
        use_for_machine: false,
    });
    let (info, _) = saved_hello(&mut client);
    assert_eq!(info.name.as_deref(), Some("copy"));
    let text = std::fs::read_to_string(config.join("tools/copy.toml")).unwrap();
    let seen = Seen::of(&hello);
    assert_eq!(text, machsim_core::config::tools_toml(&seen.values()));
}

// ---- the order of the tools is not a difference (criteria 5, 10 and 19) -------------------------------------------------

const COMMENTED: &str = "format_version = 1\nname = \"Commented\"\n\n# about this file\n\n# the big one\n[[tool]]\nnumber = 1\nname = \"A\"\nkind = \"flat\"\ndiameter = 6 # mm\n\n# the small one\n[[tool]]\nnumber = 3\nname = \"C\"\nkind = \"flat\"\ndiameter = 2\n";

const BACKWARDS: &str = "format_version = 1\nname = \"Backwards\"\n\n# two first\n[[tool]]\nnumber = 2\nname = \"B\"\nkind = \"flat\"\ndiameter = 3\n\n# then one\n[[tool]]\nnumber = 1\nname = \"A\"\nkind = \"flat\"\ndiameter = 6\n";

fn with_file(name: &str, stem: &str, text: &str) -> (Server, Client, ServerMessage, PathBuf) {
    let (dir, config) = config_copy(name);
    std::fs::write(config.join(format!("tools/{stem}.toml")), text).unwrap();
    let events = fixture("3axis-lines.events.txt.gz");
    let mut server = Server::start(
        &dir,
        &[
            "--events",
            events.to_str().unwrap(),
            "--config",
            config.to_str().unwrap(),
            "--tools",
            stem,
        ],
    );
    let mut client = server.connect();
    let hello = client.read();
    settle(&mut client);
    (server, client, hello, config)
}

fn sorted(mut library: LibraryValues) -> LibraryValues {
    library.tools.sort_by_key(|tool| tool.number);
    library
}

#[test]
fn c19_a_save_keeps_the_comments_when_the_files_order_is_not_the_number_order() {
    let (_server, mut client, hello, config) = with_file("a9j7-c19-order", "commented", COMMENTED);
    // The app adds T2 and saves: the file is T1, T3, T2.
    let mut library = sorted(Seen::of(&hello).values());
    let mut two = library.tools[0].clone();
    two.number = ToolNumber(2);
    two.name = Some("B".to_owned());
    library.tools.push(two);
    set(&mut client, &sorted(library.clone()));
    until(&mut client, |m| matches!(m, ServerMessage::State { .. }));
    client.send(&ClientMessage::SaveTools {
        name: "commented".to_owned(),
        replace: true,
        use_for_machine: false,
    });
    saved_hello(&mut client);
    let text = std::fs::read_to_string(config.join("tools/commented.toml")).unwrap();
    assert!(
        text.contains("# about this file") && text.contains("# the big one"),
        "{text}"
    );
    // The next edit comes in number order again, and the comments must survive it.
    let mut library = sorted(library);
    library.tools[0].diameter = Mm(8.0);
    set(&mut client, &library);
    until(&mut client, |m| matches!(m, ServerMessage::State { .. }));
    client.send(&ClientMessage::SaveTools {
        name: "commented".to_owned(),
        replace: true,
        use_for_machine: false,
    });
    saved_hello(&mut client);
    let text = std::fs::read_to_string(config.join("tools/commented.toml")).unwrap();
    assert!(text.contains("# about this file"), "{text}");
    assert!(text.contains("# the big one"), "{text}");
    assert!(text.contains("# the small one"), "{text}");
    assert!(text.contains("diameter = 8"), "{text}");
}

#[test]
fn c19_a_renumbered_tool_keeps_the_comments_of_the_others() {
    let (_server, mut client, hello, config) =
        with_file("a9j7-c19-renumber", "commented", COMMENTED);
    let mut library = sorted(Seen::of(&hello).values());
    library.tools[0].number = ToolNumber(5);
    // The app renumbers in place: the tools stay in the order they were in.
    set(&mut client, &library);
    until(&mut client, |m| matches!(m, ServerMessage::State { .. }));
    client.send(&ClientMessage::SaveTools {
        name: "commented".to_owned(),
        replace: true,
        use_for_machine: false,
    });
    saved_hello(&mut client);
    let text = std::fs::read_to_string(config.join("tools/commented.toml")).unwrap();
    assert!(text.contains("# the small one"), "{text}");
    assert!(text.contains("# about this file"), "{text}");
    assert!(text.contains("number = 5"), "{text}");
}

#[test]
fn c5_with_the_tools_in_the_files_order_a_title_is_one_library_message_and_an_undo_is_clean() {
    let (_server, mut client, hello, _) = with_file("a9j7-c5-order", "backwards", BACKWARDS);
    let first = Seen::of(&hello);
    let library = sorted(first.values());
    // The same tools in number order are no change at all.
    set(&mut client, &library);
    silent(&mut client);
    let mut titled = library.clone();
    titled.name = "Backwards, mine".to_owned();
    set(&mut client, &titled);
    match client.read() {
        ServerMessage::Library { library: info, .. } => assert!(info.dirty),
        other => panic!("{other:?}"),
    }
    silent(&mut client);
    // Edit, then undo to the file's values: not dirty, so a job can be saved.
    let mut edited = library.clone();
    edited.tools[0].diameter = Mm(9.0);
    set(&mut client, &edited);
    until(&mut client, |m| matches!(m, ServerMessage::State { .. }));
    set(&mut client, &library);
    let out = until(&mut client, |m| matches!(m, ServerMessage::State { .. }));
    let after = Seen::of(&out[0]);
    assert!(!after.library.unwrap().dirty);
}

#[test]
fn c10_after_an_undo_to_the_files_values_a_library_named_by_the_job_does_not_block_save_job() {
    let (_server, mut client, hello, config) = recorded("a9j7-c10-undo", &["--job", "pine-sign"]);
    let seen = Seen::of(&hello);
    let original = seen.values();
    let mut edited = original.clone();
    edited.tools[0].diameter = Mm(8.0);
    set(&mut client, &edited);
    until(&mut client, |m| matches!(m, ServerMessage::State { .. }));
    set(&mut client, &original);
    let out = until(&mut client, |m| matches!(m, ServerMessage::State { .. }));
    assert!(!Seen::of(&out[0]).library.unwrap().dirty);
    for message in [
        ClientMessage::SaveSetup {
            name: "my-setup".to_owned(),
            replace: false,
        },
        ClientMessage::SaveJob {
            name: "my-job".to_owned(),
        },
    ] {
        client.send(&message);
        let answer = client.read();
        assert!(
            !matches!(answer, ServerMessage::Error { .. }),
            "refused: {answer:?}"
        );
    }
    assert!(config.join("jobs/my-job.toml").exists());
}

#[test]
fn c10_another_library_named_by_set_job_is_that_librarys_file_not_the_working_copy() {
    let (_server, mut client, hello, config) =
        recorded("a9j7-c10-setjob", &["--tools", "hobby-tools"]);
    let seen = Seen::of(&hello);
    let original = seen.values();
    let mut edited = original.clone();
    edited.tools[0].diameter = Mm(8.0);
    set(&mut client, &edited);
    until(&mut client, |m| matches!(m, ServerMessage::State { .. }));
    set(&mut client, &original);
    until(&mut client, |m| matches!(m, ServerMessage::State { .. }));
    let mut job = seen.job.values.clone();
    job.tools = Some("atc-tools".to_owned());
    client.send(&ClientMessage::SetJob { job });
    let out = until(&mut client, |m| matches!(m, ServerMessage::State { .. }));
    let after = Seen::of(&out[0]);
    let library = after.library.unwrap();
    assert_eq!(library.name.as_deref(), Some("atc-tools"));
    let file = std::fs::read_to_string(config.join("tools/atc-tools.toml")).unwrap();
    let want = machsim_core::config::parse_tools_values("atc-tools", &file).unwrap();
    assert_eq!(library.title, want.name);
    assert!(
        after
            .tools
            .iter()
            .map(|t| t.number)
            .eq(want.tools.iter().map(|t| t.number))
    );
}

#[test]
fn c10_another_library_named_by_set_job_is_refused_while_the_working_copy_is_unsaved() {
    let (_server, mut client, hello, _) =
        recorded("a9j7-c10-setjob-dirty", &["--tools", "hobby-tools"]);
    let seen = Seen::of(&hello);
    let mut edited = seen.values();
    edited.tools[0].diameter = Mm(8.0);
    set(&mut client, &edited);
    until(&mut client, |m| matches!(m, ServerMessage::State { .. }));
    let mut job = seen.job.values.clone();
    job.tools = Some("atc-tools".to_owned());
    client.send(&ClientMessage::SetJob { job });
    let text = error_text(&client.read(), ErrorCode::Job);
    assert_eq!(text, "the tool library has unsaved changes: save it first");
}

// ---- criterion 23: a library of 99 tools costs a lookup per tool change, nothing per event ----------------------------------

#[test]
fn c23_a_library_of_99_tools_streams_within_the_ceiling_of_the_changer() {
    let (dir, config) = config_copy("a9j7-c23");
    let mut text = String::from("format_version = 1\nname = \"Ninety-nine\"\n");
    for number in 1..=99 {
        write!(
            text,
            "\n[[tool]]\nnumber = {number}\nname = \"Tool {number}\"\nkind = \"flat\"\ndiameter = 6\ngauge_length = {number}\n"
        )
        .unwrap();
    }
    std::fs::write(config.join("tools/ninety-nine.toml"), text).unwrap();
    let events = fixture("3axis-fast-a.events.txt.gz");
    let mut server = Server::start(
        &dir,
        &[
            "--events",
            events.to_str().unwrap(),
            "--config",
            config.to_str().unwrap(),
            "--tools",
            "ninety-nine",
        ],
    );
    let mut client = server.connect();
    let hello = client.read();
    assert_eq!(Seen::of(&hello).tools.len(), 99);
    settle(&mut client);
    let before = server.cpu_seconds();
    client.max_and_play();
    client.until_ended();
    let cpu = server.cpu_seconds() - before;
    // ed3f criterion 22: m585 criterion 14's 4 s of thread CPU time at `Speed max` with stock, plus 10 percent = 4.4 s (both
    // specs re-read for this test, 2026-12-22).
    println!("99 tools: {cpu:.3} s of server CPU time");
    assert!(cpu <= 4.4, "{cpu} s");
}
