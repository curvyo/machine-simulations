//! Spec hzak part A for the binary, with a socket client: the job file and `--job` (criteria 1 to 5), `SetJob`,
//! `SaveJob`, `NewJob` and `Configure.job` on a recorded run (7 to 10, 17), and a live run with a job (11).
//! Every test works on its own copy of `config/`, so saving a job never touches the repository.

use std::path::{Path, PathBuf};
use std::time::Duration;

use machsim_core::Mm;
use machsim_core::config::{parse_job, parse_material};
use machsim_core::job::{Anchor, JobInfo, JobValues};
use machsim_core::stream::{
    ClientMessage, ErrorCode, ServerMessage, Source, StockInfo, WarningCode, WarningLine,
};

use crate::support::{Client, Server, fixture, positions, root, scratch, stand_in};

/// A copy of the repository's `config/` below the scratch folder of `name`, plus the job fixtures of the core tests.
fn config_copy(name: &str) -> (PathBuf, PathBuf) {
    let dir = scratch(name);
    let config = dir.join("config");
    copy_dir(&root().join("config"), &config);
    let fixtures = root().join("machsim-core/tests/fixtures/jobs");
    for entry in std::fs::read_dir(fixtures).unwrap() {
        let path = entry.unwrap().path();
        std::fs::copy(&path, config.join("jobs").join(path.file_name().unwrap())).unwrap();
    }
    (dir, config)
}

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

fn start(name: &str, extra: &[&str]) -> (Server, PathBuf) {
    let (dir, config) = config_copy(name);
    let events = fixture("stdin-min.events.txt");
    let mut args = vec![
        "--events".to_owned(),
        events.to_string_lossy().into_owned(),
        "--config".to_owned(),
        config.to_string_lossy().into_owned(),
    ];
    args.extend(extra.iter().map(|s| (*s).to_owned()));
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    (Server::start(&dir, &args), config)
}

/// The parts of a `Hello` these tests look at.
struct Hello {
    stock: Option<StockInfo>,
    job: JobInfo,
    config_job: Option<String>,
    config_machine: Option<String>,
    jobs: Vec<String>,
    warnings: Vec<WarningLine>,
    probes: machsim_core::probe::Probes,
    live: Option<machsim_core::stream::LiveState>,
}

fn hello(message: ServerMessage) -> Hello {
    let ServerMessage::Hello {
        stock,
        job,
        config,
        available,
        warnings,
        probes,
        live,
        ..
    } = message
    else {
        panic!("not a Hello: {message:?}");
    };
    Hello {
        stock,
        job,
        config_job: config.job,
        config_machine: config.machine,
        jobs: available.jobs,
        warnings,
        probes,
        live,
    }
}

fn first_hello(server: &mut Server) -> (Client, Hello) {
    let mut client = server.connect();
    let hello = hello(client.read());
    (client, hello)
}

/// Reads to the first message `stop` accepts, inclusive.
fn until(client: &mut Client, stop: impl Fn(&ServerMessage) -> bool) -> Vec<ServerMessage> {
    let mut out = Vec::new();
    loop {
        let message = client.read();
        let done = stop(&message);
        out.push(message);
        if done {
            return out;
        }
    }
}

/// Reads what the server sends right after `Hello` (the program, `State`, the first `Position`) until it is quiet.
fn settle(client: &mut Client) {
    let _ = until(client, is_state);
    while client.read_within(Duration::from_millis(200)).is_some() {}
}

fn is_state(message: &ServerMessage) -> bool {
    matches!(message, ServerMessage::State { .. })
}

/// The blank of a material on the hobby router's table (top at Z -60; a blank that states `top_z` stays).
fn blank(config: &Path, material: &str) -> machsim_core::stock::StockBox {
    let path = config.join(format!("materials/{material}.toml"));
    parse_material("m", &std::fs::read_to_string(path).unwrap())
        .unwrap()
        .blank_on(Some(Mm(-60.0)))
}

fn stock_x(info: &StockInfo) -> (f64, f64) {
    (info.x0.0, info.x1.0)
}

#[test]
fn c1_c4_pine_sign_gives_the_stock_the_machine_and_the_work_zero() {
    let (mut server, config) = start("c1-job", &["--job", "pine-sign"]);
    let (_client, hello) = first_hello(&mut server);
    let stock = hello.stock.unwrap();
    assert_eq!(
        (stock_x(&stock), stock.y0.0, stock.y1.0),
        ((50.0, 210.0), 40.0, 130.0)
    );
    assert_eq!(
        (stock.top_z, stock.bottom_z, stock.cell),
        // Spec mr92 part B (criterion 18): the block lies on the hobby router's table, Z -60..-42 (was -20..-2).
        (Mm(-42.0), Mm(-60.0), Mm(0.15))
    );
    assert_eq!(hello.config_job.as_deref(), Some("pine-sign"));
    assert_eq!(hello.config_machine.as_deref(), Some("hobby-router"));
    let job = hello.job;
    assert_eq!((job.name.as_deref(), job.dirty), (Some("pine-sign"), false));
    assert_eq!(job.cell, Some(Mm(0.15)));
    let zero = job.origin_point.unwrap();
    // Spec mr92 part B (criterion 18): the work zero is the block's front-left top corner, Z -42 (was -2).
    assert_eq!((zero.x, zero.y, zero.z), (Mm(50.0), Mm(40.0), Mm(-42.0)));
    assert_eq!(job.values.anchor, Anchor::FrontLeft);
    assert_eq!((job.values.start_tool, job.values.confirm), (Some(2), true));
    assert_eq!(hello.jobs, sorted_jobs(&config));
    assert!(hello.jobs.contains(&"pine-sign".to_owned()));
}

/// The names in the copy's `jobs/`, sorted.
fn sorted_jobs(config: &Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(config.join("jobs"))
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|path| path.extension().is_some_and(|e| e == "toml"))
        .map(|path| path.file_stem().unwrap().to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
}

#[test]
fn c1_probe_demo_puts_the_plate_and_the_setter_where_the_job_says() {
    let (mut server, _) = start("c1-probe", &["--job", "probe-demo"]);
    let (_client, hello) = first_hello(&mut server);
    let plate = hello.probes.plate.unwrap();
    assert_eq!((plate.x, plate.y), (Mm(80.0), Mm(40.0)));
    // Size and thickness stay the machine's; the plate lies on the top of pine-probe's blank (Z -60).
    assert_eq!(
        (plate.width, plate.depth, plate.thickness),
        (Mm(30.0), Mm(30.0), Mm(10.0))
    );
    assert_eq!(plate.top_z, Mm(-50.0));
    let setter = hello.probes.setter.unwrap();
    assert_eq!((setter.x, setter.y), (Mm(250.0), Mm(150.0)));
    assert_eq!((setter.diameter, setter.top_z), (Mm(10.0), Mm(-70.0)));
    assert_eq!(hello.config_machine.as_deref(), Some("probe-router"));
    assert_eq!(hello.job.values.start_tool, Some(1));
}

/// One case of criterion 2: the job file `stem` ends the server at startup with `expected` in its message.
fn startup_error(stem: &str, expected: &[&str]) {
    let (dir, config) = config_copy(&format!("c2-{stem}"));
    let events = fixture("stdin-min.events.txt");
    let mut server = Server::start(
        &dir,
        &[
            "--events",
            events.to_str().unwrap(),
            "--config",
            config.to_str().unwrap(),
            "--job",
            stem,
        ],
    );
    let (status, stderr) = server.wait(30);
    assert!(!status.success(), "{stem}: {stderr}");
    for word in expected {
        assert!(stderr.contains(word), "{stem}: {stderr}");
    }
    assert_eq!(stderr.trim().lines().count(), 1, "{stem}: {stderr}");
}

#[test]
fn c2_a_missing_machine_or_a_pad_the_machine_lacks_is_one_error_at_its_key() {
    startup_error(
        "no-machine",
        &[
            "no-machine.toml:2:1:",
            "machine `no-such-machine`",
            "hobby-router",
        ],
    );
    startup_error(
        "plate-without-plate",
        &[
            "plate-without-plate.toml:4:1:",
            "touch_plate",
            "no touch plate",
        ],
    );
    startup_error(
        "setter-without-setter",
        &[
            "setter-without-setter.toml:4:1:",
            "tool_setter",
            "no tool setter",
        ],
    );
    startup_error("length-zero", &["length-zero.toml:6:10:", "`length`"]);
}

#[test]
fn c3_a_big_stock_gets_a_coarser_cell_and_a_small_one_keeps_the_materials() {
    let (mut server, _) = start(
        "c3",
        &[
            "--machine",
            "atc-router",
            "--tools",
            "atc-tools",
            "--material",
            "acrylic",
        ],
    );
    let (mut client, hello) = first_hello(&mut server);
    assert_eq!(hello.stock.unwrap().cell, Mm(0.15));
    let mut values = hello.job.values;
    let stock = values.stock.as_mut().unwrap();
    (stock.length, stock.width) = (Mm(600.0), Mm(400.0));
    client.send(&ClientMessage::SetJob {
        job: values.clone(),
    });
    let after = hello_of_next(&mut client);
    let grid = after.stock.unwrap();
    assert_eq!((grid.cell, grid.nx, grid.ny), (Mm(0.25), 2400, 1600));
    assert_eq!(after.job.cell, Some(Mm(0.25)));
    assert!(after.job.dirty);
    let stock = values.stock.as_mut().unwrap();
    (stock.length, stock.width) = (Mm(100.0), Mm(60.0));
    client.send(&ClientMessage::SetJob { job: values });
    let small = hello_of_next(&mut client);
    assert_eq!(small.stock.unwrap().cell, Mm(0.15));
}

/// The next `Hello` of the connection, skipping what comes before it.
fn hello_of_next(client: &mut Client) -> Hello {
    loop {
        let message = client.read();
        if matches!(message, ServerMessage::Hello { .. }) {
            return hello(message);
        }
        assert!(
            !matches!(message, ServerMessage::Error { .. }),
            "unexpected error: {message:?}"
        );
    }
}

#[test]
fn c4_flags_win_over_the_job_and_the_job_over_the_files() {
    let (mut server, _) = start(
        "c4-stock",
        &["--job", "pine-sign", "--stock", "0,0,50,50,10"],
    );
    let (_client, hello) = first_hello(&mut server);
    let stock = hello.stock.unwrap();
    assert_eq!(
        (stock_x(&stock), stock.y1.0, stock.bottom_z),
        // Spec mr92 part B: the flag's box lies on the hobby router's table (Z -60); it was Z -10.
        ((0.0, 50.0), 50.0, Mm(-60.0))
    );
    assert_eq!(hello.config_job.as_deref(), Some("pine-sign"));
    drop(server);
    let (mut server, _) = start(
        "c4-machine",
        &["--job", "pine-sign", "--machine", "atc-router"],
    );
    let (_client, hello) = first_hello(&mut server);
    assert_eq!(hello.config_machine.as_deref(), Some("atc-router"));
    let stock = hello.stock.unwrap();
    assert_eq!(
        stock_x(&stock),
        (50.0, 210.0),
        "the rest comes from the job"
    );
    assert_eq!(hello.job.values.material.as_deref(), Some("pine"));
}

#[test]
fn c5_without_a_job_the_values_are_those_of_the_files() {
    let (mut server, config) = start(
        "c5",
        &["--machine", "probe-router", "--material", "pine-probe"],
    );
    let (_client, hello) = first_hello(&mut server);
    let job = hello.job;
    assert_eq!((job.name, job.dirty), (None, false));
    let values = job.values;
    let bounds = blank(&config, "pine-probe");
    let stock = values.stock.unwrap();
    assert_eq!(stock.to_box(), bounds);
    assert_eq!(values.anchor, Anchor::Machine);
    assert_eq!(
        (values.start_tool, values.confirm, values.mounts.len()),
        (None, false, 0)
    );
    let plate = values.plate.unwrap();
    assert_eq!(
        (plate.x, plate.y),
        (Mm(20.0), Mm(20.0)),
        "the machine file's plate"
    );
    let setter = values.setter.unwrap();
    assert_eq!((setter.x, setter.y), (Mm(280.0), Mm(160.0)));
    assert_eq!(job.origin_point, None);
    assert_eq!(hello.live, None);
}

#[test]
fn c7_a_moved_stock_restarts_the_run_and_the_path_stays() {
    let (mut server, _) = start("c7", &["--job", "pine-sign"]);
    let (mut client, hello) = first_hello(&mut server);
    let mut values = hello.job.values;
    // The run before the move: every position of the recorded path.
    settle(&mut client);
    client.max_and_play();
    let before = positions(&client.until_ended());
    assert!(!before.is_empty());
    values.stock.as_mut().unwrap().x = Mm(73.0);
    client.send(&ClientMessage::SetJob {
        job: values.clone(),
    });
    let restart = until(&mut client, is_state);
    let ServerMessage::Hello { .. } = &restart[0] else {
        panic!("{restart:?}")
    };
    let after_hello = hello_of_message(restart[0].clone());
    assert!(after_hello.job.dirty);
    let stock = after_hello.stock.unwrap();
    assert_eq!(stock_x(&stock), (73.0, 233.0));
    assert!(
        restart
            .iter()
            .any(|m| matches!(m, ServerMessage::Reset { .. }))
    );
    assert!(
        restart
            .iter()
            .any(|m| matches!(m, ServerMessage::StockDelta { .. }))
    );
    let Some(ServerMessage::State { playing, at_ns, .. }) = restart.last() else {
        panic!("no State at the end")
    };
    assert_eq!((*playing, at_ns.0), (false, 0));
    client.max_and_play();
    let after = positions(&client.until_ended());
    assert_eq!(
        before, after,
        "a moved block is cut wherever the recorded path runs"
    );
}

fn hello_of_message(message: ServerMessage) -> Hello {
    hello(message)
}

#[test]
fn c7_values_outside_their_ranges_are_refused_and_the_old_job_stays() {
    let (mut server, _) = start("c7-bad", &["--job", "pine-sign"]);
    let (mut client, hello) = first_hello(&mut server);
    let values = hello.job.values;
    settle(&mut client);
    for (edit, words) in [
        (
            (|v: &mut JobValues| v.stock.as_mut().unwrap().length = Mm(0.0)) as fn(&mut JobValues),
            ["`length`", "above 0"],
        ),
        (
            |v| v.stock.as_mut().unwrap().x = Mm(200_000.0),
            ["`x`", "100000"],
        ),
    ] {
        let mut bad = values.clone();
        edit(&mut bad);
        client.send(&ClientMessage::SetJob { job: bad });
        let ServerMessage::Error { code, text } = client.read() else {
            panic!("no error")
        };
        assert_eq!(code, ErrorCode::Job);
        for word in words {
            assert!(text.contains(word), "{text}");
        }
    }
    // Nothing restarted: the next Play gives the stream of the old job.
    client.max_and_play();
    let out = client.until_ended();
    assert!(!positions(&out).is_empty());
    assert!(
        !out.iter()
            .any(|m| matches!(m, ServerMessage::Hello { .. } | ServerMessage::Reset { .. }))
    );
}

#[test]
fn c8_a_change_of_confirm_alone_is_one_job_message_and_no_restart() {
    let (mut server, _) = start("c8", &["--job", "pine-sign"]);
    let (mut client, hello) = first_hello(&mut server);
    settle(&mut client);
    let mut values = hello.job.values;
    values.confirm = false;
    client.send(&ClientMessage::SetJob { job: values });
    let ServerMessage::Job { job, jobs } = client.read() else {
        panic!("not a Job message")
    };
    assert!(!job.values.confirm);
    assert!(job.dirty);
    assert!(jobs.contains(&"pine-sign".to_owned()));
    assert!(
        client.read_within(Duration::from_millis(400)).is_none(),
        "no Reset follows"
    );
}

#[test]
fn c9_save_writes_a_job_that_loads_to_the_same_values_and_bad_names_write_nothing() {
    let (mut server, config) = start("c9", &["--job", "pine-sign"]);
    let (mut client, hello) = first_hello(&mut server);
    settle(&mut client);
    let mut values = hello.job.values;
    values.stock.as_mut().unwrap().x = Mm(73.0);
    client.send(&ClientMessage::SetJob {
        job: values.clone(),
    });
    settle(&mut client);
    client.send(&ClientMessage::SaveJob {
        name: "my-sign".to_owned(),
    });
    let ServerMessage::Job { job, jobs } = client.read() else {
        panic!("not a Job message")
    };
    assert_eq!((job.name.as_deref(), job.dirty), (Some("my-sign"), false));
    assert_eq!(job.values, values);
    assert!(
        jobs.windows(2).all(|pair| pair[0] < pair[1]),
        "sorted: {jobs:?}"
    );
    assert!(jobs.contains(&"my-sign".to_owned()));
    let text = std::fs::read_to_string(config.join("jobs/my-sign.toml")).unwrap();
    assert!(
        text.starts_with(
            "format_version = 1
"
        ),
        "{text}"
    );
    let back = parse_job("my-sign.toml", &text)
        .unwrap()
        .fill(&blank(&config, "pine"));
    assert_eq!(back, values);
    let before = sorted_jobs(&config);
    for name in ["../x", "My Sign", "", &"a".repeat(65)] {
        client.send(&ClientMessage::SaveJob {
            name: name.to_owned(),
        });
        let ServerMessage::Error { code, text } = client.read() else {
            panic!("no error for `{name}`")
        };
        assert_eq!(code, ErrorCode::Save, "{name}");
        assert!(text.contains("a-z") && text.contains("1 to 64"), "{text}");
    }
    assert_eq!(sorted_jobs(&config), before, "no file was written");
    assert!(
        std::fs::read_dir(config.join("jobs"))
            .unwrap()
            .all(|entry| !entry
                .unwrap()
                .file_name()
                .to_string_lossy()
                .ends_with(".tmp"))
    );
}

#[test]
fn c9_an_unwritable_folder_is_an_error_with_the_reason_and_the_job_stays_dirty() {
    use std::os::unix::fs::PermissionsExt;
    let (mut server, config) = start("c9-ro", &["--job", "pine-sign"]);
    let (mut client, hello) = first_hello(&mut server);
    settle(&mut client);
    let mut values = hello.job.values;
    values.stock.as_mut().unwrap().y = Mm(41.0);
    client.send(&ClientMessage::SetJob {
        job: values.clone(),
    });
    settle(&mut client);
    let jobs = config.join("jobs");
    std::fs::set_permissions(&jobs, std::fs::Permissions::from_mode(0o555)).unwrap();
    client.send(&ClientMessage::SaveJob {
        name: "nope".to_owned(),
    });
    let answer = client.read();
    std::fs::set_permissions(&jobs, std::fs::Permissions::from_mode(0o755)).unwrap();
    let ServerMessage::Error { code, text } = answer else {
        panic!("{answer:?}")
    };
    assert_eq!(code, ErrorCode::Save);
    assert!(
        text.contains("nope.toml") && text.to_lowercase().contains("permission"),
        "{text}"
    );
    assert!(!jobs.join("nope.toml").exists());
    // The same values again: the job is still unsaved.
    client.send(&ClientMessage::SetJob { job: values });
    let ServerMessage::Job { job, .. } = client.read() else {
        panic!("not a Job message")
    };
    assert!(job.dirty);
}

#[test]
fn c10_configure_with_a_job_loads_it_and_new_job_starts_an_unsaved_one() {
    let (mut server, _) = start("c10", &["--material", "pine"]);
    let (mut client, hello) = first_hello(&mut server);
    assert_eq!(hello.config_job, None);
    settle(&mut client);
    client.send(&ClientMessage::Configure {
        machine: None,
        tools: None,
        material: None,
        job: Some("pine-sign".to_owned()),
    });
    let out = until(&mut client, is_state);
    let loaded = hello_of_message(out[0].clone());
    assert_eq!(loaded.config_job.as_deref(), Some("pine-sign"));
    assert_eq!(loaded.config_machine.as_deref(), Some("hobby-router"));
    assert_eq!(stock_x(&loaded.stock.unwrap()), (50.0, 210.0));
    assert!(!loaded.job.dirty);
    assert!(out.iter().any(|m| matches!(m, ServerMessage::Reset { .. })));
    client.send(&ClientMessage::NewJob);
    let out = until(&mut client, is_state);
    let fresh = hello_of_message(out[0].clone());
    assert_eq!((fresh.job.name.clone(), fresh.job.dirty), (None, true));
    let values = fresh.job.values;
    assert!(values.confirm);
    assert_eq!(values.anchor, Anchor::Machine);
    assert_eq!(
        values.stock.unwrap().to_box(),
        blank(&config_of("c10"), "pine")
    );
    assert_eq!(fresh.config_job, None);
}

fn config_of(name: &str) -> PathBuf {
    scratch_path(name).join("config")
}

fn scratch_path(name: &str) -> PathBuf {
    Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("srv-{name}"))
}

#[test]
fn c10_configure_with_a_missing_job_is_a_config_error_and_changes_nothing() {
    let (mut server, _) = start("c10-missing", &["--job", "pine-sign"]);
    let (mut client, _) = first_hello(&mut server);
    settle(&mut client);
    client.send(&ClientMessage::Configure {
        machine: None,
        tools: None,
        material: None,
        job: Some("no-such-job".to_owned()),
    });
    let ServerMessage::Error { code, text } = client.read() else {
        panic!("no error")
    };
    assert_eq!(code, ErrorCode::Config);
    assert!(
        text.contains("no-such-job") && text.contains("pine-sign"),
        "{text}"
    );
}

#[test]
fn c17_a_stock_outside_the_travel_is_accepted_and_warned_about() {
    let (mut server, _) = start("c17", &["--job", "pine-sign"]);
    let (mut client, hello) = first_hello(&mut server);
    assert!(
        hello
            .warnings
            .iter()
            .all(|w| w.code != WarningCode::StockOutsideTravel)
    );
    settle(&mut client);
    let mut values = hello.job.values;
    values.stock.as_mut().unwrap().x = Mm(-50.0);
    client.send(&ClientMessage::SetJob { job: values });
    let out = until(&mut client, is_state);
    let after = hello_of_message(out[0].clone());
    let lines: Vec<&WarningLine> = after
        .warnings
        .iter()
        .filter(|w| w.code == WarningCode::StockOutsideTravel)
        .collect();
    assert_eq!(lines.len(), 1, "{:?}", after.warnings);
    assert!(
        lines[0].text.contains('X') && !lines[0].text.contains('Y'),
        "{}",
        lines[0].text
    );
    assert_eq!(stock_x(&after.stock.unwrap()), (-50.0, 110.0));
}

#[test]
fn c11_a_live_run_with_a_job_has_its_stock_refuses_set_job_while_running_and_saves() {
    let (dir, config) = config_copy("c11");
    let gcode = fixture("grblhal-3axis.nc");
    let mut server = Server::start(
        &dir,
        &[
            "--live",
            "--gcode",
            gcode.to_str().unwrap(),
            "--firmware",
            stand_in().to_str().unwrap(),
            "--config",
            config.to_str().unwrap(),
            "--job",
            "pine-sign",
        ],
    );
    let (mut client, hello) = first_hello(&mut server);
    // Part B (Frage pke1): the run waits in Setup; once started it keeps its job.
    assert_eq!(hello.live, Some(machsim_core::stream::LiveState::Setup));
    assert_eq!(stock_x(&hello.stock.unwrap()), (50.0, 210.0));
    client.send(&ClientMessage::Start);
    let values = hello.job.values;
    client.send(&ClientMessage::SetJob {
        job: values.clone(),
    });
    let answer = loop {
        let message = client.read();
        if let ServerMessage::Error { code, text } = message {
            break (code, text);
        }
    };
    assert_eq!(answer.0, ErrorCode::Running);
    assert!(
        answer.1.contains("stop the run to change the job"),
        "{}",
        answer.1
    );
    client.send(&ClientMessage::SaveJob {
        name: "live-copy".to_owned(),
    });
    loop {
        match client.read() {
            ServerMessage::Job { job, .. } => {
                assert_eq!(job.name.as_deref(), Some("live-copy"));
                break;
            }
            ServerMessage::Error { text, .. } => panic!("{text}"),
            _ => {}
        }
    }
    assert!(config.join("jobs/live-copy.toml").is_file());
    let _ = Source::Live;
    let _ = Mm(0.0);
}
