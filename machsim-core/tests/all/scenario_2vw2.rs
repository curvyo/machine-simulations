//! Spec 2vw2 part C, criterion 33: the scenario file grown by the machine, the controller, the speed and the source.

use machsim_core::config::{ConfigError, Scenario, ScenarioSource, parse_scenario};
use machsim_core::stream::ControllerId;

use crate::support::fixture_dir;

fn read(name: &str) -> Result<Scenario, ConfigError> {
    let path = fixture_dir().join("scenarios").join(name);
    parse_scenario(name, &std::fs::read_to_string(path).unwrap())
}

fn error_of(name: &str) -> String {
    read(name).unwrap_err().to_string()
}

#[test]
fn c33_the_sender_example_parses_with_every_key() {
    let scenario = read("sender.toml").unwrap();
    assert_eq!(scenario.config.as_ref().unwrap().0, "../../../config");
    assert_eq!(scenario.machine.as_ref().unwrap().0, "probe-router");
    assert_eq!(scenario.tools.as_ref().unwrap().0, "probe-tools");
    assert_eq!(scenario.material.as_ref().unwrap().0, "pine-probe");
    assert_eq!(scenario.job.as_ref().unwrap().0, "probe-demo");
    assert_eq!(scenario.controller.unwrap().0, ControllerId::Grblhal);
    assert!((scenario.speed.unwrap().0 - 1.0).abs() < 1e-9);
    assert_eq!(scenario.settings[0].0, "$110=5000");
    let Some((ScenarioSource::Sender(sender), _)) = scenario.source else {
        panic!("the example has a [sender] table");
    };
    assert_eq!(sender.tcp.unwrap().0, "127.0.0.1:0");
    assert!(!sender.pty && !sender.open_to_network);
}

#[test]
fn c33_a_speed_may_be_a_whole_number_and_a_db_machine_a_machine() {
    let text = "format_version = 1\nmachine = \"db:sienci-longmill-mk2-30x30\"\nspeed = 0\nprogram = \"plate-at-job.nc\"\n";
    let scenario = parse_scenario("x.toml", text).unwrap();
    assert_eq!(scenario.speed.unwrap().0, 0.0);
    assert_eq!(scenario.machine.unwrap().0, "db:sienci-longmill-mk2-30x30");
    assert!(matches!(
        scenario.source,
        Some((ScenarioSource::Program(_), _))
    ));
}

#[test]
fn c33_program_and_sender_together_are_named_at_the_later_one() {
    assert_eq!(
        error_of("bad-sender-and-program.toml"),
        "bad-sender-and-program.toml:4:1: `[sender]` and `program` exclude each other: a setup has one source"
    );
}

#[test]
fn c33_program_and_recording_together_are_named_at_the_later_one() {
    assert_eq!(
        error_of("bad-program-and-recording.toml"),
        "bad-program-and-recording.toml:3:13: `recording` and `program` exclude each other: a setup has one source"
    );
}

#[test]
fn c33_tcp_outside_the_sender_table_is_an_unknown_key() {
    let line = error_of("bad-tcp-outside-sender.toml");
    assert!(
        line.starts_with("bad-tcp-outside-sender.toml:3:1: unknown key `tcp`"),
        "{line}"
    );
}

#[test]
fn c33_an_unknown_key_in_the_sender_table_is_named_at_its_line() {
    let line = error_of("bad-sender-unknown-key.toml");
    assert!(
        line.starts_with("bad-sender-unknown-key.toml:4:1: unknown key `port`"),
        "{line}"
    );
}

#[test]
fn c33_an_unknown_controller_lists_the_four() {
    assert_eq!(
        error_of("bad-controller-unknown.toml"),
        "bad-controller-unknown.toml:2:14: `controller` \"marlin\" is not one of grblhal, linuxcnc, fluidnc, g2core"
    );
}

#[test]
fn c33_a_negative_speed_is_named_at_its_value() {
    assert_eq!(
        error_of("bad-speed-negative.toml"),
        "bad-speed-negative.toml:2:9: `speed` is -1; it must be 0 or more (1 real time, 0 as fast as possible)"
    );
}

#[test]
fn c33_wrong_types_are_named_at_their_values() {
    assert_eq!(
        error_of("bad-speed-type.toml"),
        "bad-speed-type.toml:2:9: `speed` must be a number: 1 real time, 0 as fast as possible"
    );
    assert_eq!(
        error_of("bad-machine-type.toml"),
        "bad-machine-type.toml:2:11: `machine` must be a string, a machine file stem or db:<id>"
    );
    assert_eq!(
        error_of("bad-sender-tcp-type.toml"),
        "bad-sender-tcp-type.toml:3:7: `tcp` must be a string"
    );
    assert_eq!(
        error_of("bad-sender-pty-type.toml"),
        "bad-sender-pty-type.toml:3:7: `pty` must be true or false"
    );
    assert_eq!(
        error_of("bad-config-empty.toml"),
        "bad-config-empty.toml:2:10: `config` must be non-empty, printable, on one line"
    );
}

#[test]
fn c33_kthx_fixtures_parse_and_fail_as_before() {
    let settings = read("settings.toml").unwrap();
    assert_eq!(settings.job.unwrap().0, "probe-demo");
    assert!(settings.machine.is_none() && settings.source.is_none());
    // The `[[fault]]` table of part A's fixture is read since part B (2026-12-25 dated note).
    assert_eq!(read("fault-error-3.toml").unwrap().faults.len(), 1);
}

mod overlay {
    use std::path::Path;

    use machsim_core::config::{
        EffectiveSource, FlagPorts, Flags, absolute, overlay, parse_scenario, scenario_toml,
    };
    use machsim_core::stream::ControllerId;

    const CWD: &str = "/work/repo";

    fn file(text: &str) -> machsim_core::config::Scenario {
        parse_scenario("x.toml", &format!("format_version = 1\n{text}")).unwrap()
    }

    #[test]
    fn c38_paths_fold_dots_and_a_file_path_is_relative_to_the_file() {
        assert_eq!(
            absolute(Path::new("/a/config/scenarios"), ".."),
            "/a/config"
        );
        assert_eq!(
            absolute(Path::new("/a/config"), "../../tests/fixtures/m0-change.nc"),
            "/tests/fixtures/m0-change.nc"
        );
        let scenario = file("config = \"..\"\nprogram = \"plate-at-job.nc\"\n");
        let got = overlay(
            Some((Path::new("/a/config/scenarios/x.toml"), &scenario)),
            &Flags::default(),
            Path::new(CWD),
        )
        .unwrap();
        assert_eq!(got.setup.config, "/a/config");
        assert_eq!(
            got.setup.source,
            Some(EffectiveSource::Program("plate-at-job.nc".to_owned()))
        );
        let scenario = file("config = \"..\"\nprogram = \"../../tests/fixtures/m0-change.nc\"\n");
        let got = overlay(
            Some((Path::new("/a/config/scenarios/x.toml"), &scenario)),
            &Flags::default(),
            Path::new(CWD),
        )
        .unwrap();
        assert_eq!(
            got.setup.source,
            Some(EffectiveSource::Program(
                "/a/tests/fixtures/m0-change.nc".to_owned()
            ))
        );
    }

    #[test]
    fn c35_flags_win_and_a_source_flag_replaces_the_files_source() {
        let scenario = file("machine = \"probe-router\"\n[sender]\ntcp = \"127.0.0.1:5000\"\n");
        let path = Path::new("/a/s.toml");
        let flags = Flags {
            machine: Some("hobby-router".to_owned()),
            sender: Some(FlagPorts {
                tcp: Some("127.0.0.1:0".to_owned()),
                pty: true,
            }),
            ..Flags::default()
        };
        let got = overlay(Some((path, &scenario)), &flags, Path::new(CWD)).unwrap();
        assert_eq!(got.setup.machine.as_deref(), Some("hobby-router"));
        let Some(EffectiveSource::Sender(sender)) = got.setup.source else {
            panic!("a sender");
        };
        assert_eq!(sender.tcp.as_deref(), Some("127.0.0.1:0"));
        assert!(sender.pty);
        let flags = Flags {
            program: Some("tests/x.nc".to_owned()),
            ..Flags::default()
        };
        let got = overlay(Some((path, &scenario)), &flags, Path::new(CWD)).unwrap();
        assert_eq!(
            got.setup.source,
            Some(EffectiveSource::Program("/work/repo/tests/x.nc".to_owned()))
        );
        assert!(!got.source_from_file);
    }

    #[test]
    fn c35_a_setup_flag_replaces_the_file_line_of_the_same_number() {
        let scenario = file("settings = [\"$110=5000\", \"$111=4000\"]\n");
        let flags = Flags {
            setup: vec!["$110=100".to_owned(), "G4 P0".to_owned()],
            ..Flags::default()
        };
        let got = overlay(
            Some((Path::new("/a/s.toml"), &scenario)),
            &flags,
            Path::new(CWD),
        )
        .unwrap();
        assert_eq!(got.setup.settings, ["$111=4000", "$110=100"]);
        assert_eq!(got.other_setup, ["G4 P0"]);
    }

    #[test]
    fn c35_open_to_network_needs_a_sender() {
        let flags = Flags {
            open_to_network: true,
            ..Flags::default()
        };
        assert!(overlay(None, &flags, Path::new(CWD)).is_err());
    }

    #[test]
    fn c36_the_printed_text_has_every_key_and_reads_back_to_the_same_text() {
        let flags = Flags {
            machine: Some("db:sienci-longmill-mk2-30x30".to_owned()),
            controller: Some(ControllerId::Fluidnc),
            setup: vec!["$110=5000".to_owned()],
            sender: Some(FlagPorts::default()),
            default_speed: 1.0,
            ..Flags::default()
        };
        let first = overlay(None, &flags, Path::new(CWD)).unwrap();
        let text = scenario_toml(&first.setup);
        assert_eq!(
            text,
            "format_version = 1\nconfig = \"/work/repo/config\"\nmachine = \"db:sienci-longmill-mk2-30x30\"\n\
             controller = \"fluidnc\"\nspeed = 1.0\nsettings = [\"$110=5000\"]\n\n[sender]\n\
             tcp = \"127.0.0.1:0\"\npty = false\nopen_to_network = false\n"
        );
        let again = parse_scenario("printed.toml", &text).unwrap();
        let second = overlay(
            Some((Path::new("/elsewhere/printed.toml"), &again)),
            &Flags::default(),
            Path::new("/other"),
        )
        .unwrap();
        assert_eq!(scenario_toml(&second.setup), text);
    }

    #[test]
    fn c36_a_pty_alone_prints_no_tcp_and_a_recording_prints_its_path() {
        let flags = Flags {
            sender: Some(FlagPorts {
                tcp: None,
                pty: true,
            }),
            ..Flags::default()
        };
        let got = overlay(None, &flags, Path::new(CWD)).unwrap();
        let text = scenario_toml(&got.setup);
        assert!(
            text.ends_with("[sender]\npty = true\nopen_to_network = false\n"),
            "{text}"
        );
        let flags = Flags {
            recording: Some("a b/\"x\".gz".to_owned()),
            ..Flags::default()
        };
        let text = scenario_toml(&overlay(None, &flags, Path::new(CWD)).unwrap().setup);
        assert!(
            text.contains("recording = \"/work/repo/a b/\\\"x\\\".gz\"\n"),
            "{text}"
        );
        assert!(parse_scenario("p.toml", &text).is_ok());
    }

    /// The printed text of each shape is the fixture `scenarios/golden-<name>.toml` byte for byte (rewrite them with
    /// `MACHSIM_WRITE_FIXTURES=1`), and each reads back to the same text.
    #[test]
    fn c36_the_printed_text_of_each_shape_is_its_golden_file() {
        let sender = |tcp: Option<&str>, pty: bool| Flags {
            machine: Some("probe-router".to_owned()),
            tools: Some("probe-tools".to_owned()),
            material: Some("pine-probe".to_owned()),
            job: Some("probe-demo".to_owned()),
            controller: Some(ControllerId::Grblhal),
            speed: Some(0.25),
            setup: vec!["$110=5000".to_owned(), "$111=4000".to_owned()],
            sender: Some(FlagPorts {
                tcp: tcp.map(str::to_owned),
                pty,
            }),
            default_speed: 1.0,
            ..Flags::default()
        };
        let cases = [
            ("sender", sender(Some("127.0.0.1:5000"), true)),
            ("pty", sender(None, true)),
            (
                "program",
                Flags {
                    controller: Some(ControllerId::Linuxcnc),
                    program: Some("parts/a b.nc".to_owned()),
                    default_speed: 1.0,
                    ..Flags::default()
                },
            ),
            (
                "recording",
                Flags {
                    recording: Some("../runs/\"x\".gz".to_owned()),
                    default_speed: 1.0,
                    ..Flags::default()
                },
            ),
            (
                "idle",
                Flags {
                    config: Some("conf".to_owned()),
                    default_speed: 0.0,
                    ..Flags::default()
                },
            ),
        ];
        for (name, flags) in cases {
            let text = scenario_toml(&overlay(None, &flags, Path::new(CWD)).unwrap().setup);
            let path = crate::support::fixture_dir()
                .join("scenarios")
                .join(format!("golden-{name}.toml"));
            if std::env::var_os("MACHSIM_WRITE_FIXTURES").is_some() {
                std::fs::write(&path, &text).unwrap();
            }
            assert_eq!(text, std::fs::read_to_string(&path).unwrap(), "{name}");
            let again = parse_scenario("g.toml", &text).unwrap();
            let second = overlay(
                Some((Path::new("/elsewhere/g.toml"), &again)),
                &Flags::default(),
                Path::new("/other"),
            )
            .unwrap();
            assert_eq!(scenario_toml(&second.setup), text, "{name}");
        }
    }
}
