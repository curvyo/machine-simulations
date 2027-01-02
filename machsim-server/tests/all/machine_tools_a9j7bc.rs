//! Spec a9j7 parts B and C on the server: the memory file of a machine (criteria 25 to 31), the slots of a magazine (34 to 38) and
//! the reference case of the customer's Volksfräse. The files are those of a copy of `config/` in the scratch folder, so that
//! saving never touches the repository. Recorded runs: no firmware is needed.

use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

use machsim_core::ToolNumber;
use machsim_core::changer::Slot;
use machsim_core::stream::{
    Available, ClientMessage, ErrorCode, LibraryInfo, MachineToolsInfo, ServerMessage, WarningCode,
    WarningLine,
};

use crate::support::{Client, Server, fixture, root, scratch};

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
    crate::support::overlay_ed3f_atc(&config);
    (dir, config)
}

fn memory(config: &Path, key: &str, text: &str) {
    let path = config.join(format!("machine-tools/{key}.toml"));
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, text).unwrap();
}

fn read_memory(config: &Path, key: &str) -> Option<String> {
    std::fs::read_to_string(config.join(format!("machine-tools/{key}.toml"))).ok()
}

fn slot(slot: u32, tool: u32) -> Slot {
    Slot {
        slot,
        tool: ToolNumber(tool),
    }
}

/// What a `Hello` says about the tools of the machine.
struct Seen {
    tools: Option<String>,
    library: Option<LibraryInfo>,
    machine_tools: Option<MachineToolsInfo>,
    warnings: Vec<WarningLine>,
    available: Available,
    slots: Vec<Slot>,
}

impl Seen {
    fn of(message: &ServerMessage) -> Seen {
        let ServerMessage::Hello {
            config,
            library,
            machine_tools,
            warnings,
            available,
            changer,
            ..
        } = message
        else {
            panic!("not a Hello: {message:?}");
        };
        Seen {
            tools: config.tools.clone(),
            library: library.clone(),
            machine_tools: machine_tools.clone(),
            warnings: warnings.clone(),
            available: available.clone(),
            slots: changer.slots.clone(),
        }
    }

    fn codes(&self) -> Vec<WarningCode> {
        self.warnings.iter().map(|warning| warning.code).collect()
    }
}

fn settle(client: &mut Client) {
    while client.read_within(Duration::from_millis(150)).is_some() {}
}

/// A recorded server on `3axis-lines` with the copy of `config/` and these flags.
fn recorded_with(
    name: &str,
    events: &str,
    extra: &[&str],
) -> (Server, Client, ServerMessage, PathBuf) {
    let (dir, config) = config_copy(name);
    let events = fixture(events);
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

fn recorded(name: &str, extra: &[&str]) -> (Server, Client, ServerMessage, PathBuf) {
    recorded_with(name, "3axis-lines.events.txt.gz", extra)
}

/// A recorded server whose config copy was changed by `prepare` before the server started.
fn recorded_after(
    name: &str,
    extra: &[&str],
    prepare: impl FnOnce(&Path),
) -> (Server, Client, ServerMessage, PathBuf) {
    let (dir, config) = config_copy(name);
    prepare(&config);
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

/// A recorded server on `3axis-fast-a` (two tool changes) whose client has read nothing yet.
fn unsettled(name: &str, extra: &[&str], prepare: impl FnOnce(&Path)) -> (Server, Client) {
    let (dir, config) = config_copy(name);
    prepare(&config);
    let events = fixture("3axis-fast-a.events.txt.gz");
    let mut args = vec![
        "--events",
        events.to_str().unwrap(),
        "--config",
        config.to_str().unwrap(),
    ];
    args.extend(extra);
    let mut server = Server::start(&dir, &args);
    let client = server.connect();
    (server, client)
}

fn configure(machine: Option<&str>, tools: Option<&str>) -> ClientMessage {
    ClientMessage::Configure {
        machine: machine.map(str::to_owned),
        tools: tools.map(str::to_owned),
        material: None,
        job: None,
    }
}

/// The `Hello` that answers a message that restarts the run.
fn restart(client: &mut Client, message: &ClientMessage) -> Seen {
    client.send(message);
    loop {
        let reply = client.read();
        match reply {
            ServerMessage::Hello { .. } => {
                let seen = Seen::of(&reply);
                settle(client);
                return seen;
            }
            ServerMessage::Error { .. } => panic!("{reply:?}"),
            _ => {}
        }
    }
}

fn error_of(message: &ServerMessage) -> (ErrorCode, String) {
    match message {
        ServerMessage::Error { code, text } => (*code, text.clone()),
        other => panic!("not an error: {other:?}"),
    }
}

// ---- criterion 26: which library a run uses -------------------------------------------------------------------------------

#[test]
fn c26_a_machine_alone_uses_what_it_remembers_and_the_flag_and_the_job_win() {
    let hobby = "format_version = 1\ntools = \"hobby-tools\"\n";
    let prepare = |config: &Path| memory(config, "hobby-router", hobby);
    let (_s, _c, hello, _) = recorded_after("m26-alone", &["--machine", "hobby-router"], prepare);
    let seen = Seen::of(&hello);
    assert_eq!(seen.tools.as_deref(), Some("hobby-tools"));
    assert_eq!(
        seen.library.as_ref().map(|l| l.name.clone()),
        Some(Some("hobby-tools".to_owned()))
    );
    assert!(seen.warnings.is_empty(), "{:?}", seen.warnings);
    let info = seen.machine_tools.unwrap();
    assert_eq!(
        (info.key.as_str(), info.tools.as_deref()),
        ("hobby-router", Some("hobby-tools"))
    );

    let (_s, _c, hello, _) = recorded_after(
        "m26-flag",
        &["--machine", "hobby-router", "--tools", "probe-tools"],
        prepare,
    );
    assert_eq!(Seen::of(&hello).tools.as_deref(), Some("probe-tools"));

    let (_s, _c, hello, _) = recorded_after("m26-job", &["--job", "probe-demo"], |config| {
        memory(config, "probe-router", hobby);
    });
    // The job names its machine `probe-router` and its tools `probe-tools`: the job wins over what the machine remembers.
    assert_eq!(Seen::of(&hello).tools.as_deref(), Some("probe-tools"));
}

#[test]
fn c26_configure_brings_the_library_of_the_machine_and_a_machine_without_memory_keeps_the_one_chosen()
 {
    let (_s, mut client, hello, _) = recorded_after("m26-configure", &[], |config| {
        memory(
            config,
            "hobby-router",
            "format_version = 1\ntools = \"hobby-tools\"\n",
        );
    });
    assert_eq!(Seen::of(&hello).tools, None);
    let seen = restart(&mut client, &configure(Some("hobby-router"), None));
    assert_eq!(seen.tools.as_deref(), Some("hobby-tools"));
    // Another machine without a memory keeps the library in use.
    let seen = restart(&mut client, &configure(Some("limits-router"), None));
    assert_eq!(seen.tools.as_deref(), Some("hobby-tools"));
    assert_eq!(seen.machine_tools.unwrap().tools, None);
    // A library the request names beats the memory.
    let seen = restart(
        &mut client,
        &configure(Some("hobby-router"), Some("probe-tools")),
    );
    assert_eq!(seen.tools.as_deref(), Some("probe-tools"));
    // From a library chosen by hand, the machine that remembers one replaces it.
    let seen = restart(&mut client, &configure(Some("limits-router"), None));
    assert_eq!(seen.tools.as_deref(), Some("probe-tools"));
    let seen = restart(&mut client, &configure(Some("hobby-router"), None));
    assert_eq!(seen.tools.as_deref(), Some("hobby-tools"));
}

#[test]
fn c26_a_flag_pins_the_library_against_a_later_machine_choice() {
    let (_s, mut client, hello, _) =
        recorded_after("m26-pinned", &["--tools", "probe-tools"], |config| {
            memory(
                config,
                "hobby-router",
                "format_version = 1\ntools = \"hobby-tools\"\n",
            );
        });
    assert_eq!(Seen::of(&hello).tools.as_deref(), Some("probe-tools"));
    let seen = restart(&mut client, &configure(Some("hobby-router"), None));
    assert_eq!(seen.tools.as_deref(), Some("probe-tools"));
}

#[test]
fn c26_a_scenario_without_tools_uses_the_memory_and_the_printed_scenario_names_it() {
    let (dir, config) = config_copy("m26-scenario");
    memory(
        &config,
        "hobby-router",
        "format_version = 1\ntools = \"hobby-tools\"\n",
    );
    let scenario = dir.join("s.toml");
    std::fs::write(
        &scenario,
        "format_version = 1\nconfig = \"cfg\"\nmachine = \"hobby-router\"\n",
    )
    .unwrap();
    std::fs::write(
        &scenario,
        format!(
            "format_version = 1\nconfig = \"{}\"\nmachine = \"hobby-router\"\n",
            config.display()
        ),
    )
    .unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_machsim-server"))
        .arg("--scenario")
        .arg(&scenario)
        .arg("--print-scenario")
        .output()
        .unwrap();
    let printed = String::from_utf8(out.stdout).unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(printed.contains("tools = \"hobby-tools\""), "{printed}");
    // The printed file gives the same `Hello` as the file it came from.
    let again = dir.join("printed.toml");
    std::fs::write(&again, &printed).unwrap();
    let events = fixture("3axis-lines.events.txt.gz");
    let mut server = Server::start(
        &dir,
        &[
            "--scenario",
            again.to_str().unwrap(),
            "--events",
            events.to_str().unwrap(),
        ],
    );
    let mut client = server.connect();
    assert_eq!(
        Seen::of(&client.read()).tools.as_deref(),
        Some("hobby-tools")
    );
}

// ---- criterion 27: a stale memory never stops a machine -------------------------------------------------------------------

#[test]
fn c27_a_missing_library_and_a_broken_file_are_warnings_and_the_machine_opens() {
    let (_s, _c, hello, _) = recorded_after("m27-gone", &["--machine", "hobby-router"], |config| {
        memory(
            config,
            "hobby-router",
            "format_version = 1\ntools = \"gone\"\n",
        );
    });
    let seen = Seen::of(&hello);
    assert_eq!(seen.tools, None);
    assert_eq!(seen.codes(), [WarningCode::RememberedToolsMissing]);
    let text = &seen.warnings[0].text;
    assert!(
        text.contains("machine-tools/hobby-router.toml") && text.contains("gone"),
        "{text}"
    );

    let (_s, mut client, hello, config) =
        recorded_after("m27-broken", &["--machine", "hobby-router"], |config| {
            memory(config, "hobby-router", "format_version = 1\ntools = \n");
        });
    let seen = Seen::of(&hello);
    assert_eq!(seen.tools, None);
    assert_eq!(seen.codes(), [WarningCode::RememberedFileInvalid]);
    let line = &seen.warnings[0].text;
    assert!(
        line.starts_with(&format!(
            "{}:",
            config.join("machine-tools/hobby-router.toml").display()
        )),
        "{line}"
    );
    // Configure and Open of such a machine do not fail either.
    let seen = restart(&mut client, &configure(Some("limits-router"), None));
    assert!(seen.warnings.is_empty());
    let seen = restart(&mut client, &configure(Some("hobby-router"), None));
    assert_eq!(seen.codes(), [WarningCode::RememberedFileInvalid]);
}

// ---- criteria 28 to 31: UseTools, ForgetTools, SaveTools, the list -----------------------------------------------------------

#[test]
fn c28_use_tools_writes_the_memory_file_and_a_fresh_server_opens_with_it() {
    let (_s, mut client, _hello, config) = recorded(
        "m28-use",
        &[
            "--machine",
            "db:sienci-longmill-mk2-30x30",
            "--tools",
            "hobby-tools",
        ],
    );
    client.send(&ClientMessage::UseTools);
    let reply = client.read();
    let ServerMessage::MachineTools {
        machine_tools,
        available,
    } = reply
    else {
        panic!("{reply:?}");
    };
    assert_eq!(machine_tools.key, "db/sienci-longmill-mk2-30x30");
    assert_eq!(machine_tools.tools.as_deref(), Some("hobby-tools"));
    assert_eq!(available.len(), 1);
    assert_eq!(available[0].machine, "db:sienci-longmill-mk2-30x30");
    assert_eq!(
        read_memory(&config, "db/sienci-longmill-mk2-30x30").unwrap(),
        "format_version = 1\ntools = \"hobby-tools\"\n"
    );
    assert!(
        client.read_within(Duration::from_millis(200)).is_none(),
        "no Reset follows"
    );
    assert!(
        !config
            .join("machine-tools/db/.sienci-longmill-mk2-30x30.toml.tmp")
            .exists()
    );
    // A fresh server that is told the machine only has the library.
    let events = fixture("3axis-lines.events.txt.gz");
    let dir = scratch("m28-fresh");
    let mut fresh = Server::start(
        &dir,
        &[
            "--events",
            events.to_str().unwrap(),
            "--config",
            config.to_str().unwrap(),
            "--machine",
            "db:sienci-longmill-mk2-30x30",
        ],
    );
    let hello = fresh.connect().read();
    let seen = Seen::of(&hello);
    assert_eq!(seen.tools.as_deref(), Some("hobby-tools"));
    assert_eq!(seen.available.machine_tools.len(), 1);
}

#[test]
fn c28_a_library_that_is_not_saved_or_not_there_is_refused() {
    let (_s, mut client, _hello, config) = recorded("m28-refused", &["--machine", "hobby-router"]);
    client.send(&ClientMessage::UseTools);
    assert_eq!(
        error_of(&client.read()),
        (ErrorCode::Save, "no tool library to remember".to_owned())
    );
    client.send(&ClientMessage::NewTools);
    settle(&mut client);
    client.send(&ClientMessage::UseTools);
    assert_eq!(
        error_of(&client.read()),
        (ErrorCode::Save, "save the tool library first".to_owned())
    );
    assert_eq!(read_memory(&config, "hobby-router"), None);
}

#[test]
fn c28_an_unwritable_folder_says_the_systems_reason() {
    let (_s, mut client, _hello, config) = recorded(
        "m28-unwritable",
        &["--machine", "hobby-router", "--tools", "hobby-tools"],
    );
    std::fs::create_dir_all(config.join("machine-tools")).unwrap();
    std::fs::set_permissions(
        config.join("machine-tools"),
        std::fs::Permissions::from_mode(0o555),
    )
    .unwrap();
    client.send(&ClientMessage::UseTools);
    let (code, text) = error_of(&client.read());
    std::fs::set_permissions(
        config.join("machine-tools"),
        std::fs::Permissions::from_mode(0o755),
    )
    .unwrap();
    assert_eq!(code, ErrorCode::Save);
    assert!(
        text.contains("hobby-router.toml") && text.contains("denied"),
        "{text}"
    );
}

#[test]
fn c25_a_laser_has_no_memory_file_and_use_tools_says_so() {
    let (_s, mut client, hello, _config) = recorded("m25-laser", &["--machine", "diode-laser-10w"]);
    assert_eq!(Seen::of(&hello).machine_tools, None);
    client.send(&ClientMessage::UseTools);
    assert_eq!(
        error_of(&client.read()),
        (ErrorCode::Unsupported, "a laser has no tools".to_owned())
    );
}

#[test]
fn c29_forget_tools_deletes_only_the_memory_file_and_asking_twice_is_no_error() {
    let (_s, mut client, hello, config) =
        recorded_after("m29-forget", &["--machine", "hobby-router"], |config| {
            memory(
                config,
                "hobby-router",
                "format_version = 1\ntools = \"hobby-tools\"\n",
            );
            memory(
                config,
                "limits-router",
                "format_version = 1\ntools = \"probe-tools\"\n",
            );
        });
    assert_eq!(Seen::of(&hello).tools.as_deref(), Some("hobby-tools"));
    for _ in 0..2 {
        client.send(&ClientMessage::ForgetTools);
        let reply = client.read();
        let ServerMessage::MachineTools {
            machine_tools,
            available,
        } = reply
        else {
            panic!("{reply:?}");
        };
        assert_eq!(machine_tools.tools, None);
        assert_eq!(available.len(), 1);
        assert_eq!(available[0].machine, "limits-router");
    }
    assert_eq!(read_memory(&config, "hobby-router"), None);
    assert!(read_memory(&config, "limits-router").is_some());
    assert!(config.join("tools/hobby-tools.toml").is_file());
    assert!(client.read_within(Duration::from_millis(200)).is_none());
}

#[test]
fn c30_save_for_the_machine_writes_the_library_then_the_memory_file() {
    let (_s, mut client, _hello, config) = recorded(
        "m30-both",
        &["--machine", "hobby-router", "--tools", "hobby-tools"],
    );
    client.send(&ClientMessage::SaveTools {
        name: "my-tools".to_owned(),
        replace: false,
        use_for_machine: true,
    });
    let first = client.read();
    assert!(
        matches!(&first, ServerMessage::Library { library, .. } if library.name.as_deref() == Some("my-tools")),
        "{first:?}"
    );
    let mut next = client.read();
    if matches!(next, ServerMessage::Job { .. }) {
        next = client.read();
    }
    assert!(
        matches!(&next, ServerMessage::MachineTools { machine_tools, .. } if machine_tools.tools.as_deref() == Some("my-tools")),
        "{next:?}"
    );
    assert!(config.join("tools/my-tools.toml").is_file());
    assert_eq!(
        read_memory(&config, "hobby-router").unwrap(),
        "format_version = 1\ntools = \"my-tools\"\n"
    );
}

#[test]
fn c30_a_failing_library_write_writes_no_memory_file_and_a_failing_memory_write_keeps_the_library()
{
    let (_s, mut client, _hello, config) = recorded(
        "m30-fail",
        &["--machine", "hobby-router", "--tools", "hobby-tools"],
    );
    let read_only = |path: PathBuf, on: bool| {
        std::fs::set_permissions(
            path,
            std::fs::Permissions::from_mode(if on { 0o555 } else { 0o755 }),
        )
        .unwrap();
    };
    read_only(config.join("tools"), true);
    client.send(&ClientMessage::SaveTools {
        name: "my-tools".to_owned(),
        replace: false,
        use_for_machine: true,
    });
    let (code, _) = error_of(&client.read());
    read_only(config.join("tools"), false);
    assert_eq!(code, ErrorCode::Save);
    assert_eq!(read_memory(&config, "hobby-router"), None);

    std::fs::create_dir_all(config.join("machine-tools")).unwrap();
    read_only(config.join("machine-tools"), true);
    client.send(&ClientMessage::SaveTools {
        name: "my-tools".to_owned(),
        replace: false,
        use_for_machine: true,
    });
    let mut texts = Vec::new();
    while let Some(message) = client.read_within(Duration::from_millis(300)) {
        if let ServerMessage::Error { code, text } = message {
            assert_eq!(code, ErrorCode::Save);
            texts.push(text);
        }
    }
    read_only(config.join("machine-tools"), false);
    assert_eq!(texts.len(), 1, "{texts:?}");
    assert!(
        texts[0].starts_with("the library was saved; remembering it failed: "),
        "{}",
        texts[0]
    );
    assert!(config.join("tools/my-tools.toml").is_file());
}

#[test]
fn c31_the_machines_that_remember_a_library_are_listed_sorted_and_a_broken_file_is_left_out() {
    let (_s, _c, hello, _) = recorded_after("m31-list", &[], |config| {
        memory(
            config,
            "hobby-router",
            "format_version = 1\ntools = \"hobby-tools\"\n",
        );
        memory(
            config,
            "db/sienci-longmill-mk2-30x30",
            "format_version = 1\ntools = \"my-tools\"\n",
        );
        memory(config, "limits-router", "format_version = 1\n");
    });
    let list: Vec<(String, String)> = Seen::of(&hello)
        .available
        .machine_tools
        .into_iter()
        .map(|entry| (entry.machine, entry.tools))
        .collect();
    assert_eq!(
        list,
        [
            (
                "db:sienci-longmill-mk2-30x30".to_owned(),
                "my-tools".to_owned()
            ),
            ("hobby-router".to_owned(), "hobby-tools".to_owned()),
        ]
    );
}

// ---- the reference case: the customer's two Volksfräsen ---------------------------------------------------------------------

#[test]
fn the_machine_file_and_the_catalog_volksfraese_each_remember_their_own_library() {
    let (_s, mut client, _hello, config) =
        recorded_after("m-vf1", &["--machine", "volksfraese-vf1"], |_| {});
    let seen = restart(&mut client, &configure(None, Some("hobby-tools")));
    assert_eq!(seen.tools.as_deref(), Some("hobby-tools"));
    client.send(&ClientMessage::UseTools);
    let reply = client.read();
    assert!(
        matches!(&reply, ServerMessage::MachineTools { machine_tools, .. } if machine_tools.key == "volksfraese-vf1"),
        "{reply:?}"
    );
    let seen = restart(
        &mut client,
        &configure(Some("db:unclephil-volksfraese-vf1"), Some("atc-tools")),
    );
    assert_eq!(seen.tools.as_deref(), Some("atc-tools"));
    client.send(&ClientMessage::UseTools);
    let reply = client.read();
    assert!(
        matches!(&reply, ServerMessage::MachineTools { machine_tools, .. } if machine_tools.key == "db/unclephil-volksfraese-vf1"),
        "{reply:?}"
    );
    assert!(
        read_memory(&config, "volksfraese-vf1")
            .unwrap()
            .contains("hobby-tools")
    );
    assert!(
        read_memory(&config, "db/unclephil-volksfraese-vf1")
            .unwrap()
            .contains("atc-tools")
    );
    // Choosing either machine brings its own library (from the other one's).
    let seen = restart(&mut client, &configure(Some("volksfraese-vf1"), None));
    assert_eq!(seen.tools.as_deref(), Some("hobby-tools"));
    let seen = restart(
        &mut client,
        &configure(Some("db:unclephil-volksfraese-vf1"), None),
    );
    assert_eq!(seen.tools.as_deref(), Some("atc-tools"));
    let seen = restart(&mut client, &configure(Some("volksfraese-vf1"), None));
    assert_eq!(seen.tools.as_deref(), Some("hobby-tools"));
    assert_eq!(
        seen.available
            .machine_tools
            .iter()
            .map(|entry| entry.machine.as_str())
            .collect::<Vec<_>>(),
        ["db:unclephil-volksfraese-vf1", "volksfraese-vf1"]
    );
}

// ---- part C: the slots of a magazine ---------------------------------------------------------------------------------------

const ATC: [&str; 6] = [
    "--machine",
    "atc-router",
    "--tools",
    "atc-tools",
    "--material",
    "acrylic",
];

#[test]
fn c34_a_remembered_slot_changes_the_magazine_and_the_slot_a_tool_goes_to() {
    let slots_of = |out: &[ServerMessage]| -> Vec<Option<u32>> {
        out.iter()
            .filter_map(|message| match message {
                ServerMessage::ToolChange { slot, .. } => Some(*slot),
                _ => None,
            })
            .collect()
    };
    // The program changes to T1 and T2: the machine file puts them in slots 1 and 2.
    let atc = ["--machine", "atc-router", "--material", "acrylic"];
    let (_s, mut client) = unsettled("m34-slots", &atc, |_| {});
    let hello = client.read();
    assert_eq!(Seen::of(&hello).tools, None);
    client.max_and_play();
    assert_eq!(slots_of(&client.until_ended()), [Some(1), Some(2)]);

    // The memory moves T2 to slot 3 (and puts T5 in slot 2): `T2 M6` goes to slot 3 and nothing is missing from the magazine.
    let (_s, mut client) = unsettled("m34-memory", &atc, |config| {
        memory(
            config,
            "atc-router",
            "format_version = 1\ntools = \"atc-tools\"\n\n[[slot]]\nslot = 2\ntool = 5\n\n[[slot]]\nslot = 3\ntool = 2\n",
        );
    });
    let seen = Seen::of(&client.read());
    assert_eq!(seen.tools.as_deref(), Some("atc-tools"));
    let tools: Vec<u32> = seen.slots.iter().map(|slot| slot.tool.0).collect();
    assert_eq!(tools, [1, 5, 2, 4, 5, 6]);
    assert!(
        !seen.codes().contains(&WarningCode::UnknownSlotTool),
        "{:?}",
        seen.warnings
    );
    client.max_and_play();
    let out = client.until_ended();
    assert_eq!(slots_of(&out), [Some(1), Some(3)]);
    assert!(!out.iter().any(|message| matches!(
        message,
        ServerMessage::Warning {
            code: WarningCode::NotInMagazine,
            ..
        }
    )));
}

#[test]
fn c35_a_remembered_slot_the_magazine_lacks_is_a_warning_and_the_rest_applies() {
    let (_s, _c, hello, _) = recorded_after("m35-unknown", &ATC, |config| {
        memory(
            config,
            "atc-router",
            "format_version = 1\ntools = \"atc-tools\"\n\n[[slot]]\nslot = 9\ntool = 5\n\n[[slot]]\nslot = 3\ntool = 5\n",
        );
    });
    let seen = Seen::of(&hello);
    assert_eq!(seen.codes(), [WarningCode::RememberedSlotUnknown]);
    let text = &seen.warnings[0].text;
    assert!(
        text.contains("atc-router.toml") && text.contains("slot 9"),
        "{text}"
    );
    assert_eq!(seen.slots[2].tool, ToolNumber(5));
    // A manual machine has no slot at all.
    let (_s, _c, hello, _) =
        recorded_after("m35-manual", &["--machine", "hobby-router"], |config| {
            memory(
                config,
                "hobby-router",
                "format_version = 1\ntools = \"hobby-tools\"\n\n[[slot]]\nslot = 1\ntool = 2\n",
            );
        });
    let seen = Seen::of(&hello);
    assert_eq!(seen.codes(), [WarningCode::RememberedSlotUnknown]);
    assert_eq!(seen.tools.as_deref(), Some("hobby-tools"));
}

#[test]
fn c36_set_slots_restarts_the_run_and_is_dirty_until_it_is_remembered() {
    let (_s, mut client, hello, config) = recorded("m36-set", &ATC);
    let info = Seen::of(&hello).machine_tools.unwrap();
    assert!(!info.slots_dirty);
    let seen = restart(
        &mut client,
        &ClientMessage::SetSlots {
            slots: vec![slot(3, 5)],
        },
    );
    let tools: Vec<u32> = seen.slots.iter().map(|slot| slot.tool.0).collect();
    assert_eq!(tools, [1, 2, 5, 4, 5, 6]);
    let info = seen.machine_tools.unwrap();
    assert!(info.slots_dirty);
    // The remembered magazine is still the machine file's.
    let remembered: Vec<u32> = info.slots.iter().map(|slot| slot.tool.0).collect();
    assert_eq!(remembered, [1, 2, 3, 4, 5, 6]);
    // The same assignment again changes nothing.
    client.send(&ClientMessage::SetSlots {
        slots: vec![slot(3, 5)],
    });
    assert!(client.read_within(Duration::from_millis(200)).is_none());
    // A slot the magazine lacks and a tool outside 1 to 99 are named.
    client.send(&ClientMessage::SetSlots {
        slots: vec![slot(9, 1)],
    });
    let (code, text) = error_of(&client.read());
    assert_eq!(code, ErrorCode::Tools);
    assert!(text.contains("slot 9"), "{text}");
    client.send(&ClientMessage::SetSlots {
        slots: vec![slot(1, 100)],
    });
    let (code, text) = error_of(&client.read());
    assert_eq!(code, ErrorCode::Tools);
    assert!(text.contains("slot 1") && text.contains("100"), "{text}");
    // A tool the library lacks is accepted: the existing warning shows.
    let seen = restart(
        &mut client,
        &ClientMessage::SetSlots {
            slots: vec![slot(3, 99)],
        },
    );
    assert!(
        seen.codes().contains(&WarningCode::UnknownSlotTool),
        "{:?}",
        seen.warnings
    );
    // Configure drops the assignment.
    let seen = restart(&mut client, &configure(None, None));
    assert!(!seen.machine_tools.unwrap().slots_dirty);
    assert_eq!(read_memory(&config, "atc-router"), None);
}

#[test]
fn c36_a_manual_machine_has_no_slot_to_assign() {
    let (_s, mut client, _hello, _) = recorded("m36-manual", &["--machine", "hobby-router"]);
    client.send(&ClientMessage::SetSlots {
        slots: vec![slot(1, 2)],
    });
    assert_eq!(error_of(&client.read()).0, ErrorCode::Tools);
}

#[test]
fn c38_use_tools_remembers_the_slots_that_differ_and_forget_removes_them_with_the_library() {
    let (_s, mut client, _hello, config) = recorded("m38-use", &ATC);
    // An assignment equal to the machine file's writes no `[[slot]]`.
    client.send(&ClientMessage::UseTools);
    assert!(matches!(client.read(), ServerMessage::MachineTools { .. }));
    assert_eq!(
        read_memory(&config, "atc-router").unwrap(),
        "format_version = 1\ntools = \"atc-tools\"\n"
    );
    let seen = restart(
        &mut client,
        &ClientMessage::SetSlots {
            slots: vec![slot(3, 5), slot(6, 6)],
        },
    );
    assert!(seen.machine_tools.unwrap().slots_dirty);
    client.send(&ClientMessage::UseTools);
    let reply = client.read();
    let ServerMessage::MachineTools { machine_tools, .. } = reply else {
        panic!("{reply:?}");
    };
    assert!(!machine_tools.slots_dirty);
    assert_eq!(
        read_memory(&config, "atc-router").unwrap(),
        "format_version = 1\ntools = \"atc-tools\"\n\n[[slot]]\nslot = 3\ntool = 5\n"
    );
    // Forget removes the file; the magazine in force stays as it is, as an unsaved assignment.
    client.send(&ClientMessage::ForgetTools);
    let reply = client.read();
    let ServerMessage::MachineTools { machine_tools, .. } = reply else {
        panic!("{reply:?}");
    };
    assert_eq!(machine_tools.tools, None);
    assert!(machine_tools.slots_dirty);
    assert_eq!(read_memory(&config, "atc-router"), None);
    // Reading the files again drops it.
    let seen = restart(&mut client, &ClientMessage::Reload);
    let tools: Vec<u32> = seen.slots.iter().map(|slot| slot.tool.0).collect();
    assert_eq!(tools, [1, 2, 3, 4, 5, 6]);
}

// ---- criterion 32: Open brings the library of the machine -------------------------------------------------------------------

fn open_recording(machine: &str, tools: Option<&str>) -> ClientMessage {
    ClientMessage::Open {
        machine: machine.to_owned(),
        controller: None,
        program: None,
        recording: Some("3axis-lines.events.txt.gz".to_owned()),
        sender: None,
        pace: None,
        job: None,
        tools: tools.map(str::to_owned),
    }
}

/// An idle server on a copy of `config/` and its client past `Hello`.
fn idle(name: &str, prepare: impl FnOnce(&Path)) -> (Server, Client, PathBuf) {
    let (dir, config) = config_copy(name);
    prepare(&config);
    let firmware = crate::support::stand_in();
    let mut server = Server::start(
        &dir,
        &[
            "--config",
            config.to_str().unwrap(),
            "--firmware",
            firmware.to_str().unwrap(),
        ],
    );
    let mut client = server.connect();
    let hello = client.read();
    assert!(matches!(hello, ServerMessage::Hello { .. }));
    settle(&mut client);
    (server, client, config)
}

#[test]
fn c32_open_without_tools_brings_the_machines_library_and_open_with_tools_names_one() {
    let (_s, mut client, _config) = idle("m32-open", |config| {
        memory(
            config,
            "hobby-router",
            "format_version = 1\ntools = \"hobby-tools\"\n",
        );
    });
    let seen = restart(&mut client, &open_recording("hobby-router", None));
    assert_eq!(seen.tools.as_deref(), Some("hobby-tools"));
    assert_eq!(
        seen.machine_tools.and_then(|info| info.tools).as_deref(),
        Some("hobby-tools")
    );
    // A library named in the `Open` is for this run only: the memory is untouched.
    let seen = restart(
        &mut client,
        &open_recording("hobby-router", Some("probe-tools")),
    );
    assert_eq!(seen.tools.as_deref(), Some("probe-tools"));
    assert_eq!(
        seen.machine_tools.and_then(|info| info.tools).as_deref(),
        Some("hobby-tools")
    );
    // A machine without a memory keeps the library chosen so far.
    let seen = restart(&mut client, &open_recording("limits-router", None));
    assert_eq!(seen.tools.as_deref(), Some("probe-tools"));
}

#[test]
fn c32_open_with_a_library_that_does_not_exist_is_a_config_error_and_the_old_run_stays() {
    let (_s, mut client, _config) = idle("m32-nope", |_| {});
    client.send(&open_recording("hobby-router", Some("nope")));
    let (code, text) = error_of(&client.read());
    assert_eq!(code, ErrorCode::Config);
    assert!(text.contains("nope"), "{text}");
    assert!(client.read_within(Duration::from_millis(200)).is_none());
    // The server is still idle and accepts the next `Open`.
    let seen = restart(&mut client, &open_recording("hobby-router", None));
    assert_eq!(seen.tools, None);
}
