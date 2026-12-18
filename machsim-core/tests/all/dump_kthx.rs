//! Spec kthx part A: the replies of grblHAL as the dump reads them (replies copied from the built simulator, 2026-12-14),
//! and the dump built from events and replies, criteria 8, 9 and 12 at the level of the core.

use machsim_core::dump::{
    self, Input, LineCounts, Offset, Reads, Reason, Transport, parse_offsets, parse_settings,
    parse_status, parser_tool,
};
use machsim_core::{ClockRate, FeedRate, Machine, Mm, Ns, SpindleSpeed, parse_events};

fn lines(text: &str) -> Vec<String> {
    text.lines().map(str::to_owned).collect()
}

/// Lengths as the dump reads them.
fn mm(values: &[f64]) -> Vec<Mm> {
    values.iter().copied().map(Mm).collect()
}

#[test]
fn an_idle_status_report_is_read_into_its_parts() {
    let status = parse_status(
        "<Idle|MPos:0.000,0.000,5.000|Bf:100,1023|FS:0,0|Ov:100,100,100|A:|Sc:|TLR:0>",
    )
    .unwrap();
    assert_eq!(status.state, "Idle");
    assert_eq!(status.mpos, Some(mm(&[0.0, 0.0, 5.0])));
    assert_eq!((status.wpos, status.wco), (None, None));
    assert_eq!(
        (status.pins.as_str(), status.feed, status.speed),
        ("", Some(FeedRate(0.0)), Some(SpindleSpeed(0.0)))
    );
}

#[test]
fn an_alarm_status_report_has_wco_and_a_door_state_keeps_its_substate() {
    let alarm = parse_status(
        "<Alarm|MPos:20.000,0.000,0.000|Bf:100,1023|FS:0,0|WCO:10.000,20.000,-2.000|A:|H:0|T:2>",
    )
    .unwrap();
    assert_eq!(alarm.state, "Alarm");
    assert_eq!(alarm.wco, Some(mm(&[10.0, 20.0, -2.0])));
    let door = parse_status("<Door:1|WPos:1.000,2.000,3.000|F:500|Pn:PD>").unwrap();
    assert_eq!(door.state, "Door:1");
    assert_eq!(
        (door.wpos, door.feed, door.speed),
        (Some(mm(&[1.0, 2.0, 3.0])), Some(FeedRate(500.0)), None)
    );
    assert_eq!(door.pins, "PD");
    assert_eq!(parse_status("ok"), None);
}

#[test]
fn settings_keep_the_value_as_the_firmware_printed_it() {
    let values = parse_settings(&lines("$0=5.0\n$110=5000.000\n$100=250.00000\n$341=0"));
    assert_eq!(values.get(&110).map(String::as_str), Some("5000.000"));
    assert_eq!(values.get(&100).map(String::as_str), Some("250.00000"));
    assert_eq!(
        values.keys().copied().collect::<Vec<_>>(),
        [0, 100, 110, 341]
    );
}

#[test]
fn offsets_are_read_by_name_and_the_probe_result_has_its_flag() {
    let offsets = parse_offsets(&lines(
        "[G54:10.000,20.000,-2.000]\n[G59.3:0.000,0.000,0.000]\n[TLO:0.000,0.000,0.000]\n[PRB:20.000,0.000,0.000:1]",
    ));
    let names: Vec<&str> = offsets.0.iter().map(|(name, _)| name.as_str()).collect();
    assert_eq!(names, ["G54", "G59.3", "TLO", "PRB"]);
    assert_eq!(offsets.0[0].1, Offset::Coordinates(mm(&[10.0, 20.0, -2.0])));
    let Offset::Probe(probe) = &offsets.0[3].1 else {
        panic!("PRB is a probe result");
    };
    assert_eq!(
        (probe.position.clone(), probe.ok),
        (mm(&[20.0, 0.0, 0.0]), true)
    );
}

#[test]
fn the_tool_is_the_t_word_of_the_parser_line() {
    let line = "[GC:G38.2 G54 G17 G21 G90 G94 G40 G49 G98 G50 M5 M9 T2 F100 S0.]";
    assert_eq!(parser_tool(line), Some(2));
    assert_eq!(parser_tool("[GC:G0 G54 M5 M9 F0 S0.]"), None);
}

fn dump_of(events: &str, reads: &Reads) -> dump::Dump {
    let machine = Machine::generic_3axis();
    let events = parse_events(events, ClockRate::GRBLHAL_SIM).unwrap();
    dump::build(&Input {
        reason: Reason::End,
        scenario: Some("s.toml"),
        job: Some("probe-demo"),
        machine: &machine,
        events: &events,
        reads,
        lines: LineCounts {
            started: 3,
            forwarded: 3,
            answered: 3,
        },
        tools: &machsim_core::cut::ToolTable::new(),
        transport: Transport {
            tcp: Some("127.0.0.1:1".to_owned()),
            pty: None,
        },
        sheet: None,
    })
}

#[test]
fn the_dump_has_its_keys_in_the_order_of_the_spec() {
    let dump = dump_of("16 S 1 0\n32 T 2\n48 A 5", &Reads::default());
    let text = dump.to_line();
    let keys = [
        "format",
        "format_version",
        "reason",
        "controller",
        "scenario",
        "job",
        "time_ns",
        "steps",
        "position",
        "tool",
        "spindle",
        "coolant",
        "warnings",
        "firmware",
        "alarms",
        "faults",
        "lines",
        "transport",
    ];
    let mut at = 0;
    for key in keys {
        let found = text[at..]
            .find(&format!("\"{key}\":"))
            .unwrap_or_else(|| panic!("{key} after {at} in {text}"));
        at += found;
    }
    assert!(
        text.starts_with(
            r#"{"format":"machsim-dump","format_version":1,"reason":"end","controller":"grblhal""#
        ),
        "{text}"
    );
    assert!(
        text.contains(r#""alarms":[{"code":5,"time_ns":3000}]"#),
        "{text}"
    );
    assert!(text.contains(r#""tool":2"#), "{text}");
    assert!(text.contains(r#""steps":{"x":1,"y":0,"z":0}"#), "{text}");
    assert!(
        text.contains(r#""position":{"x":0.004,"y":0.0,"z":0.0}"#),
        "{text}"
    );
    assert!(
        text.contains(r#""job":"probe-demo","time_ns":1000,"#),
        "{text}"
    );
}

#[test]
fn the_run_time_is_that_of_the_last_step_and_without_steps_that_of_the_last_event() {
    let steps = dump_of("16 S 1 0\n32 M 1 0 100\n48 C 1 0", &Reads::default()).to_line();
    assert!(steps.contains(r#""time_ns":1000,"#), "{steps}");
    let none = dump_of("32 M 1 0 100\n48 C 1 0", &Reads::default()).to_line();
    assert!(none.contains(r#""time_ns":3000,"#), "{none}");
    assert!(
        dump_of("", &Reads::default())
            .to_line()
            .contains(r#""time_ns":0,"#)
    );
}

#[test]
fn the_file_form_keeps_short_arrays_on_one_line_and_is_the_same_dump() {
    let reads = Reads {
        status: Some("<Idle|MPos:0.000,0.000,5.000|FS:0,0>".to_owned()),
        offsets: Some(lines("[G54:0.000,0.000,0.000]")),
        ..Reads::default()
    };
    let dump = dump_of("16 S 1 0", &reads);
    let pretty = dump.to_pretty();
    assert!(pretty.contains(r#""mpos": [0.0, 0.0, 5.0],"#), "{pretty}");
    assert!(pretty.contains(r#""G54": [0.0, 0.0, 0.0],"#), "{pretty}");
    assert!(pretty.ends_with("}\n"));
    let (compact, spaced): (String, String) = (
        dump.to_line(),
        pretty.chars().filter(|c| !c.is_whitespace()).collect(),
    );
    assert_eq!(
        compact
            .chars()
            .filter(|c| !c.is_whitespace())
            .collect::<String>(),
        spaced
    );
}

#[test]
fn a_dump_without_reads_says_the_settings_are_stale_and_never_read() {
    let text = dump_of("", &Reads::default()).to_line();
    assert!(
        text.contains(r#""settings":{"read_at_ns":null,"stale":true,"values":{}}"#),
        "{text}"
    );
    assert!(
        text.contains(r#""status":null"#)
            && text.contains(r#""offsets":null"#)
            && text.contains(r#""parser":null"#),
        "{text}"
    );
}

#[test]
fn an_excursion_out_of_the_travel_is_one_warning() {
    // X travel is 0 to 300: two steps backwards leave it at the first, a third stays outside, one forward is still outside.
    let text = dump_of("16 S 1 1\n32 S 1 1\n48 S 1 1\n64 S 1 0", &Reads::default()).to_line();
    assert_eq!(text.matches("out_of_travel").count(), 1, "{text}");
    assert!(
        text.contains(r#"{"kind":"out_of_travel","axis":"x","time_ns":1000}"#),
        "{text}"
    );
}

#[test]
fn the_reads_become_the_firmware_section() {
    let reads = Reads {
        status: Some("<Idle|MPos:0.000,0.000,5.000|FS:0,0>".to_owned()),
        settings: Some(lines("$110=5000.000")),
        offsets: Some(lines("[G54:0.000,0.000,0.000]\n[PRB:0.000,0.000,0.000:0]")),
        parser: Some("[GC:G0 G54 M5 M9 T2 F0 S0.]".to_owned()),
        read_at_ns: Some(Ns(77)),
        stale: false,
    };
    let text = dump_of("", &reads).to_line();
    assert!(
        text.contains(r#""settings":{"read_at_ns":77,"stale":false,"values":{"110":"5000.000"}}"#),
        "{text}"
    );
    assert!(
        text.contains(
            r#""offsets":{"G54":[0.0,0.0,0.0],"PRB":{"position":[0.0,0.0,0.0],"ok":false},"raw":["#
        ),
        "{text}"
    );
    assert!(
        text.contains(r#""parser":{"raw":"[GC:G0 G54 M5 M9 T2 F0 S0.]","tool":2}"#),
        "{text}"
    );
    assert!(text.contains(r#""state":"Idle","mpos":[0.0,0.0,5.0],"wpos":null,"wco":null,"pins":"","feed":0.0,"speed":0.0"#), "{text}");
}
