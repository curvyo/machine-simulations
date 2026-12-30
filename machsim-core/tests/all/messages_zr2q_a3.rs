//! Spec zr2q part A-iii on the core: the tap's `W` line (the firmware's `[MSG:...]` text), the dump's `messages`, and what an
//! untrusted text may not do to the file (criterion 16, `adrs.md` D5 and D6). Expected values are written by hand.

use machsim_core::dump::{Input, LineCounts, Reads, Reason, Transport, build};
use machsim_core::{
    ClockRate, FirmwareEvent, MESSAGE_MAX_BYTES, Ns, ParseErrorKind, decode_event_bytes,
    parse_event_file, parse_event_file_cut_short, parse_events,
};
use serde_json::Value;

use crate::support::fixture;

fn parse(text: &str) -> Vec<FirmwareEvent> {
    parse_events(text, ClockRate::GRBLHAL_SIM).unwrap()
}

fn texts(events: &[FirmwareEvent]) -> Vec<&str> {
    events
        .iter()
        .filter_map(|event| match event {
            FirmwareEvent::Message { text, .. } => Some(text.as_str()),
            _ => None,
        })
        .collect()
}

fn error_of(text: &str) -> (usize, ParseErrorKind) {
    let error = parse_events(text, ClockRate::GRBLHAL_SIM).unwrap_err();
    (error.line, error.kind)
}

#[test]
fn a_w_line_is_the_text_after_one_space() {
    let events = parse("100 W Reference tool length offset established\n");
    assert_eq!(texts(&events), ["Reference tool length offset established"]);
    assert_eq!(events[0].at(), Ticks16(100));
}

/// 100 ticks of the 16 MHz clock in ns, as the parser converts them.
#[allow(non_snake_case)]
fn Ticks16(ticks: u64) -> Ns {
    machsim_core::Ticks(ticks).to_ns(ClockRate::GRBLHAL_SIM)
}

#[test]
fn an_empty_message_is_an_empty_text_with_or_without_the_space() {
    let events = parse("5 W \n6 W\n");
    assert_eq!(texts(&events), ["", ""]);
}

#[test]
fn spaces_inside_and_around_the_text_are_kept() {
    let events = parse("7 W   two  spaces and a tail  \n");
    assert_eq!(texts(&events), ["  two  spaces and a tail  "]);
}

#[test]
fn a_text_that_looks_like_another_line_stays_text() {
    let events = parse("1 W 2 S 1 0\n2 W G 1 G0 X1\n3 W W\n");
    assert_eq!(texts(&events), ["2 S 1 0", "G 1 G0 X1", "W"]);
    assert_eq!(events.len(), 3);
}

#[test]
fn messages_keep_their_order_among_other_events() {
    let events = parse("0 I 1\n10 W first\n10 T 2\n10 W second\n20 W third\n");
    assert_eq!(texts(&events), ["first", "second", "third"]);
    assert!(matches!(events[2], FirmwareEvent::ToolChanged { .. }));
}

#[test]
fn a_message_tick_may_not_go_back() {
    let (line, kind) = error_of("10 T 1\n9 W late\n");
    assert_eq!(line, 2);
    assert!(
        matches!(kind, ParseErrorKind::TickWentBack { .. }),
        "{kind:?}"
    );
}

#[test]
fn a_message_needs_a_numeric_tick() {
    let (line, kind) = error_of("x W text\n");
    assert_eq!(line, 1);
    assert!(
        matches!(kind, ParseErrorKind::BadNumber { field: "tick", .. }),
        "{kind:?}"
    );
}

#[test]
fn a_text_of_the_longest_size_is_read_and_a_longer_one_is_refused() {
    let longest = "a".repeat(MESSAGE_MAX_BYTES);
    assert_eq!(MESSAGE_MAX_BYTES, 200);
    let events = parse(&format!("1 W {longest}\n"));
    assert_eq!(texts(&events), [longest.as_str()]);
    let (line, kind) = error_of(&format!("1 W {longest}a\n"));
    assert_eq!(line, 1);
    assert_eq!(
        kind,
        ParseErrorKind::MessageTooLong {
            bytes: MESSAGE_MAX_BYTES + 1
        }
    );
}

#[test]
fn the_size_limit_counts_bytes_not_characters() {
    // 67 characters of 3 bytes are 201 bytes.
    let (_, kind) = error_of(&format!("1 W {}\n", "\u{20ac}".repeat(67)));
    assert_eq!(kind, ParseErrorKind::MessageTooLong { bytes: 201 });
    let events = parse(&format!("1 W {}\n", "\u{20ac}".repeat(66)));
    assert_eq!(texts(&events).len(), 1);
}

#[test]
fn a_control_character_in_a_text_is_refused() {
    for bad in [
        "\u{0}", "\u{7}", "\t", "\r", "\u{1b}", "\u{7f}", "\u{85}", "\u{9f}", "\u{2028}",
        "\u{2029}",
    ] {
        let (line, kind) = error_of(&format!("1 W a{bad}b\n"));
        assert_eq!(line, 1, "{bad:?}");
        assert!(
            matches!(kind, ParseErrorKind::MessageControl { .. }),
            "{bad:?}: {kind:?}"
        );
    }
}

#[test]
fn text_with_a_replacement_character_is_text() {
    let events = parse("1 W bad \u{fffd} byte\n");
    assert_eq!(texts(&events), ["bad \u{fffd} byte"]);
}

#[test]
fn a_text_cannot_end_the_line_early_a_forged_event_line_stays_one_text() {
    // The tap writes no end of line inside a text; a file that has one is two lines, the second of which is checked on its own.
    let (line, kind) = error_of("1 W text\n2 S 9 9 9\n");
    assert_eq!(line, 2);
    assert!(
        matches!(kind, ParseErrorKind::UnexpectedField(_)),
        "{kind:?}"
    );
}

#[test]
fn bytes_that_are_not_utf8_become_replacement_characters_and_break_nothing() {
    let bytes = b"1 W ok \xff\xfe\xc3 end\n2 W \xe2\x82\n3 T 1\n";
    let text = decode_event_bytes(bytes);
    let events = parse(&text);
    assert_eq!(
        texts(&events),
        ["ok \u{fffd}\u{fffd}\u{fffd} end", "\u{fffd}"]
    );
    assert_eq!(events.len(), 3);
}

#[test]
fn valid_bytes_are_returned_as_they_are() {
    let text = decode_event_bytes("1 W gr\u{fc}n\n".as_bytes());
    assert!(matches!(text, std::borrow::Cow::Borrowed(_)));
    assert_eq!(text, "1 W gr\u{fc}n\n");
}

#[test]
fn a_file_without_w_lines_parses_as_before() {
    // A run without a touch-off mode (`$341=0`) has no `W` line; the probe recordings of A-ii are `$341=3` and have the empty one.
    let text = fixture("tool-length.events.txt.gz");
    let events = parse_event_file(&text, ClockRate::GRBLHAL_SIM)
        .unwrap()
        .events;
    assert!(texts(&events).is_empty());
    assert!(!events.is_empty());
}

#[test]
fn a_cut_short_file_may_end_with_a_message() {
    let file = parse_event_file_cut_short("1 W a\n2 W b", ClockRate::GRBLHAL_SIM).unwrap();
    assert_eq!(texts(&file.events), ["a", "b"]);
    assert_eq!(file.cut, None);
}

fn dump_of(events: &[FirmwareEvent]) -> Value {
    let machine = machsim_core::Machine::generic_3axis();
    let input = Input {
        reason: Reason::End,
        scenario: None,
        job: None,
        machine: &machine,
        events,
        reads: &Reads::default(),
        lines: LineCounts::default(),
        transport: Transport::default(),
        sheet: None,
        tools: &machsim_core::cut::ToolTable::new(),
    };
    serde_json::from_str(&build(&input).to_line()).unwrap()
}

#[test]
fn the_dump_lists_the_texts_in_the_firmwares_order_without_a_time() {
    let events = parse(
        "0 I 1\n10 W \n20 W Reference tool length offset established\n30 T 2\n40 W \n50 W first\n",
    );
    let dump = dump_of(&events);
    assert_eq!(dump["format_version"], 1);
    assert_eq!(
        dump["messages"],
        serde_json::json!(["", "Reference tool length offset established", "", "first"])
    );
}

#[test]
fn the_dump_leaves_messages_out_when_there_is_none() {
    let dump = dump_of(&parse("0 I 1\n10 T 2\n"));
    assert!(dump.get("messages").is_none(), "{dump}");
    assert_eq!(dump["format_version"], 1);
}

// ------------------------------------------------------------------- the recorded runs of the real firmware (default suite)

/// A recorded run: its events and its dump (`tests/fixtures/README.md`, "Messages and the manual touch-off modes").
fn recorded(name: &str) -> (Vec<FirmwareEvent>, Value) {
    let events = parse_events(
        &fixture(&format!("{name}.events.txt.gz")),
        ClockRate::GRBLHAL_SIM,
    )
    .unwrap();
    let dump = serde_json::from_str(&fixture(&format!("{name}.dump.json"))).unwrap();
    (events, dump)
}

fn dump_messages(dump: &Value) -> Vec<&str> {
    dump["messages"]
        .as_array()
        .unwrap()
        .iter()
        .map(|text| text.as_str().unwrap())
        .collect()
}

/// The lines the firmware wrote that are `[MSG:...]`, texts only, from a recorded transcript (`< ` lines of the sender's view).
fn transcript_messages(name: &str) -> Vec<String> {
    fixture(name)
        .lines()
        .filter_map(|line| line.strip_prefix("< [MSG:")?.strip_suffix(']'))
        .map(str::to_owned)
        .collect()
}

/// The order of the events this part is about: `R tool`, `W <text>`, `U`, `T`, `P`, `R idle`, as the recording has them.
fn story(events: &[FirmwareEvent]) -> Vec<String> {
    use machsim_core::homing::FirmwareState;
    events
        .iter()
        .filter_map(|event| match event {
            FirmwareEvent::Message { text, .. } => Some(format!("W {text}")),
            FirmwareEvent::Mounted { tool, .. } => Some(format!("U {}", tool.0)),
            FirmwareEvent::ToolChanged { tool, .. } => Some(format!("T {}", tool.0)),
            FirmwareEvent::Probe { triggered, .. } => Some(format!("P {}", u8::from(*triggered))),
            FirmwareEvent::State { state, .. } if *state == FirmwareState::Tool => {
                Some("R tool".to_owned())
            }
            _ => None,
        })
        .collect()
}

#[test]
fn criterion_16_the_first_mode_3_change_lists_the_reference_message_in_the_dump() {
    let (events, dump) = recorded("tool-change-mode3");
    // The whole list: the empty `[MSG:]` the firmware prints at the end of `$H`, then the reference.
    assert_eq!(
        dump_messages(&dump),
        ["", "Reference tool length offset established"]
    );
    assert_eq!(dump["format_version"], 1);
    assert_eq!(texts(&events), dump_messages(&dump));
    // The reference comes during the second probe, before `T 2`.
    let story = story(&events);
    assert_eq!(
        story,
        [
            "W ",
            "R tool",
            "U 2",
            "P 1",
            "P 0",
            "P 1",
            "W Reference tool length offset established",
            "P 0",
            "T 2"
        ]
    );
}

#[test]
fn criterion_16_a_recorded_run_without_a_touch_off_mode_has_no_w_line_and_no_messages() {
    // Recordings of runs in mode 0 (`$341=0`): the machine says no message, and the dump has no `messages` key. (The A-ii
    // recordings are of `$341=3` and carry the firmware's empty `W` line since issue 136.)
    for name in ["tool-length", "tool-length-fixed", "3axis-fast-a"] {
        let events = parse_events(
            &fixture(&format!("{name}.events.txt.gz")),
            ClockRate::GRBLHAL_SIM,
        )
        .unwrap();
        assert!(texts(&events).is_empty(), "{name}");
        assert!(dump_of(&events).get("messages").is_none(), "{name}");
    }
}

#[test]
fn criterion_17_mode_2_a_tilde_before_the_probe_warns_and_the_prompt_follows_the_probe() {
    let (events, dump) = recorded("tool-change-mode2");
    assert_eq!(
        dump_messages(&dump),
        [
            "",
            "Warning: Perform a probe with $TPW first!",
            "Press cycle start to continue.",
            ""
        ]
    );
    assert_eq!(
        story(&events),
        [
            "W ",
            "R tool",
            "W Warning: Perform a probe with $TPW first!",
            "U 2",
            "P 1",
            "P 0",
            "P 1",
            "P 0",
            "W Press cycle start to continue.",
            "T 2",
            "W "
        ]
    );
    // The state stays `Tool` from the change to the final `~`, and `T 2` comes after the prompt.
    let states: Vec<&str> = dump["states"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| s["state"].as_str().unwrap())
        .collect();
    assert_eq!(states, ["home", "idle", "tool", "idle"]);
    assert_eq!(dump["tool"], 2);
    // The wire the sender saw says the same, line for line (the transcript is what the test sender read).
    assert_eq!(
        transcript_messages("tool-change-mode2.transcript.txt"),
        dump_messages(&dump)
    );
}

#[test]
fn criterion_17_mode_2_stands_at_the_g59_3_position_from_the_m6_on() {
    let transcript = fixture("tool-change-mode2.transcript.txt");
    let lines: Vec<&str> = transcript.lines().collect();
    let at = |text: &str| lines.iter().position(|line| *line == text).unwrap();
    // The first status after `T2 M6` already stands at the setter (X 250, Y 150) at the G59.3 Z.
    assert!(at("> T2 M6") < at("< ? <Tool|MPos:250.000,150.000,-40.000>"));
    assert!(lines.contains(&"< [G59.3:250.000,150.000,-40.000]"));
    // The sender sent 0xA3, then `~` (early: the warning), `$TPW`, and the final `~`.
    let sent: Vec<&str> = lines
        .iter()
        .filter_map(|line| line.strip_prefix("> "))
        .collect();
    assert_eq!(
        sent,
        [
            "$H",
            "G90 G0 X100 Y60 Z-20",
            "T2 M6",
            "0xA3",
            "~",
            "$TPW",
            "~",
            "$#"
        ]
    );
    // The change ends back at the old position.
    assert!(lines.contains(&"< ? <Idle|MPos:100.000,60.000,-20.000>"));
}

#[test]
fn criterion_17_mode_1_stands_at_the_old_xy_and_the_firmware_asks_for_the_plate_to_go() {
    let (events, dump) = recorded("tool-change-mode1");
    assert_eq!(
        dump_messages(&dump),
        [
            "",
            "Warning: Perform a probe with $TPW first!",
            "Probe failed, try again.",
            "Remove any touch plate and press cycle start to continue.",
            ""
        ]
    );
    assert_eq!(
        story(&events),
        [
            "W ",
            "R tool",
            "W Warning: Perform a probe with $TPW first!",
            "U 2",
            "W Probe failed, try again.",
            "P 1",
            "P 0",
            "P 1",
            "P 0",
            "W Remove any touch plate and press cycle start to continue.",
            "T 2",
            "W "
        ]
    );
    assert_eq!(
        transcript_messages("tool-change-mode1.transcript.txt"),
        dump_messages(&dump)
    );
    let transcript = fixture("tool-change-mode1.transcript.txt");
    // Mode 1 stands where the program left X, Y, with Z at its home.
    assert!(transcript.contains("> T2 M6\n< ok\n< ? <Tool|MPos:100.000,60.000,0.000>\n"));
}

#[test]
fn criterion_17_a_probe_that_touches_nothing_is_no_alarm_and_the_state_stays_tool() {
    // Spec fact 5, characterisation of the firmware: `[PRB:..:0]`, the message, `error:47`, `Tool` (a status line after it).
    let transcript = fixture("tool-change-mode1.transcript.txt");
    assert!(transcript.contains(
        "> $TPW\n< [PRB:100.000,60.000,-30.000:0]\n< [MSG:Probe failed, try again.]\n< error:47\n< ? <Tool|MPos:100.000,60.000,-30.000>\n"
    ));
    let (events, dump) = recorded("tool-change-mode1");
    assert_eq!(dump["alarms"], serde_json::json!([]));
    // No contact in it: the probe lines of the recording are the two touch-offs' four, none before the failed one's message.
    let story = story(&events);
    let failed = story
        .iter()
        .position(|e| e == "W Probe failed, try again.")
        .unwrap();
    assert!(
        story[..failed].iter().all(|e| !e.starts_with('P')),
        "{story:?}"
    );
    // The jog that follows takes Z from before the probe (the firmware does not sync its planner after a probe that found
    // nothing): it ends at Z 0, not at -30.
    assert!(
        transcript.contains(
            "> $J=G90 G53 X250 Y150 F5000\n< ok\n< ? <Tool|MPos:250.000,150.000,0.000>\n"
        )
    );
}
