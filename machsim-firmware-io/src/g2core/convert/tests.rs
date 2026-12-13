use super::*;

const SETUP: &str = "(comment)\n{xam:1}\n";

/// The two start-up replies and the two setup replies g2core writes before the program's.
fn replies(statuses: &[u8]) -> String {
    let mut text = String::new();
    for status in [15, 0] {
        writeln!(
            text,
            "{{\"t\":\"tx\",\"k\":1,\"s\":\"{{\\\"r\\\":{{\\\"fv\\\":0.99}},\\\"f\\\":[1,{status},1]}}\"}}"
        )
        .unwrap();
    }
    for status in [0, 0].iter().chain(statuses) {
        writeln!(
            text,
            "{{\"t\":\"tx\",\"k\":2,\"s\":\"{{\\\"r\\\":{{}},\\\"f\\\":[1,{status},9]}}\"}}"
        )
        .unwrap();
    }
    text
}

fn convert(program: &str, steps: &str, recording: &str) -> Converted {
    g2core_to_events(program, SETUP, steps, recording).unwrap()
}

fn lines_of(converted: &Converted) -> Vec<&str> {
    converted
        .events
        .lines()
        .filter(|line| !line.contains(" G "))
        .collect()
}

#[test]
fn steps_come_as_one_line_per_tick_on_the_16_mhz_clock() {
    let steps = "100 0 0\n100 1 1\n100 2 0\n101 0 0\n102 3 0\n103 4 1\n";
    let converted = convert("G1 X1\n", steps, "");
    assert_eq!(
        lines_of(&converted),
        ["0 I 1", "4000 S 7 2", "4040 S 1 0"],
        "motors 3 and up are not read"
    );
}

#[test]
fn the_program_block_comes_first() {
    let converted = convert("G1 X1\n\nM5\n", "", "");
    assert!(
        converted
            .events
            .starts_with("0 G 1 G1 X1\n0 G 2 \n0 G 3 M5\n0 I 1\n")
    );
}

#[test]
fn step_lines_in_any_order_give_the_same_file() {
    let ordered = "5 0 0\n5 1 1\n9 2 0\n12 0 1\n12 2 1\n";
    let shuffled = "12 2 1\n9 2 0\n5 1 1\n12 0 1\n5 0 0\n";
    assert_eq!(
        convert("", ordered, "").events,
        convert("", shuffled, "").events
    );
}

#[test]
fn bad_step_lines_name_their_number() {
    for (steps, line) in [
        ("x 0 0\n", 1),
        ("1 0 0\n2 0\n", 2),
        ("1 0 2\n", 1),
        ("1 0 0 7\n", 1),
    ] {
        let error = g2core_to_events("", SETUP, steps, "").unwrap_err();
        assert!(
            error
                .to_string()
                .contains(&format!("steps file line {line}")),
            "{steps:?}: {error}"
        );
    }
}

#[test]
fn the_spindle_ramp_is_kept_and_a_tick_of_pin_records_is_one_state() {
    // M3: the enable pin goes low and the direction high on one tick, the duty ramps, M5 puts both back.
    let recording = [
        r#"{"t":"out","k":100,"pin":4,"v":1}"#,
        r#"{"t":"out","k":100,"pin":6,"v":0}"#,
        r#"{"t":"out","k":200,"pin":4,"v":0}"#,
        r#"{"t":"out","k":200,"pin":5,"v":1}"#,
        r#"{"t":"out","k":600,"pin":6,"v":0.25}"#,
        r#"{"t":"out","k":1000,"pin":6,"v":0.5}"#,
        r#"{"t":"out","k":1400,"pin":6,"v":0.5}"#,
        r#"{"t":"out","k":2000,"pin":6,"v":0}"#,
        r#"{"t":"out","k":2000,"pin":4,"v":1}"#,
        r#"{"t":"out","k":3000,"pin":5,"v":0}"#,
        r#"{"t":"out","k":3200,"pin":4,"v":0}"#,
        r#"{"t":"out","k":3200,"pin":6,"v":0.125}"#,
    ]
    .join("\n");
    let converted = convert("M3 S12000\n", "", &recording);
    assert_eq!(
        lines_of(&converted),
        [
            "0 I 1",
            "8000 M 1 0 0",
            "24000 M 1 0 6000",
            "40000 M 1 0 12000",
            "80000 M 0 0 0",
            "128000 M 1 1 3000",
        ]
    );
}

#[test]
fn m4_is_counter_clockwise_and_the_state_is_written_only_when_it_changes() {
    let recording = [
        r#"{"t":"out","k":10,"pin":6,"v":0.5}"#,
        r#"{"t":"out","k":10,"pin":4,"v":0}"#,
        r#"{"t":"out","k":20,"pin":5,"v":0}"#,
        r#"{"t":"out","k":30,"pin":6,"v":0.5}"#,
    ]
    .join("\n");
    assert_eq!(
        lines_of(&convert("M4 S12000\n", "", &recording)),
        ["0 I 1", "400 M 1 1 12000"]
    );
}

#[test]
fn a_command_takes_the_tool_and_coolant_from_its_program_line() {
    let program = "T1 M6\nM8\nM9\nM7\nG0 X1\nM30\n";
    let recording = [
        r#"{"t":"cmd","k":50,"type":2,"line":1}"#,
        r#"{"t":"cmd","k":51,"type":2,"line":1}"#,
        r#"{"t":"cmd","k":60,"type":2,"line":2}"#,
        r#"{"t":"cmd","k":70,"type":2,"line":3}"#,
        r#"{"t":"cmd","k":80,"type":2,"line":4}"#,
        r#"{"t":"cmd","k":90,"type":2,"line":6}"#,
        r#"{"t":"cmd","k":95,"type":2,"line":0}"#,
        r#"{"t":"cmd","k":99,"type":2,"line":99}"#,
    ]
    .join("\n");
    assert_eq!(
        lines_of(&convert(program, "", &recording)),
        [
            "0 I 1",
            "2000 T 1",
            "2400 C 1 0",
            "2800 C 0 0",
            "3200 C 0 1",
            "3600 C 0 0"
        ]
    );
}

#[test]
fn a_command_waits_for_the_dwell_and_the_spindle_ramp_before_it() {
    // Line 1 starts the spindle: its duty ramp runs from tick 1 000 to 1 800. Line 2 (M8) is prepared at once but
    // runs after the ramp. Line 4 is prepared during the dwell of line 3 and runs after it.
    let program = "M3 S12000\nM8\nG4 P1\nM9\n";
    let recording = [
        r#"{"t":"cmd","k":100,"type":2,"line":1}"#,
        r#"{"t":"cmd","k":101,"type":2,"line":2}"#,
        r#"{"t":"out","k":1000,"pin":6,"v":0.1}"#,
        r#"{"t":"out","k":1400,"pin":6,"v":0.2}"#,
        r#"{"t":"out","k":1800,"pin":6,"v":0.3}"#,
        r#"{"t":"dwell","k":2000,"ms":2}"#,
        r#"{"t":"cmd","k":2400,"type":2,"line":4}"#,
    ]
    .join("\n");
    let converted = convert(program, "", &recording);
    let lines = lines_of(&converted);
    assert!(lines.contains(&"72000 C 1 0"), "{lines:?}");
    assert!(lines.contains(&"112000 C 0 0"), "{lines:?}");
}

#[test]
fn a_dwell_before_the_first_step_is_busy_time_and_a_later_one_is_plain_time() {
    let recording = [
        r#"{"t":"dwell","k":1000,"ms":2}"#,
        r#"{"t":"dwell","k":9000,"ms":2}"#,
    ]
    .join("\n");
    let converted = convert("G4 P0.002\nG1 X1\nG4 P0.002\n", "5000 0 0\n", &recording);
    assert_eq!(
        lines_of(&converted),
        ["0 I 1", "40000 I 0", "72000 I 1", "200000 S 1 0"]
    );
}

#[test]
fn a_dwell_starts_when_the_item_before_it_ends_not_when_it_is_prepared() {
    // Real recording of three dwells in a row: each record is written while the one before runs.
    let recording = [
        r#"{"t":"dwell","k":173202,"ms":100}"#,
        r#"{"t":"dwell","k":173203,"ms":700}"#,
        r#"{"t":"dwell","k":213200,"ms":1100}"#,
    ]
    .join("\n");
    let converted = convert(
        "G4 P0.1\nG4 P0.7\nG4 P1.1\nG1 X1\n",
        "2000000 0 0\n",
        &recording,
    );
    let tick = |ticks: u64| ticks * SCALE;
    assert_eq!(
        lines_of(&converted),
        [
            "0 I 1".to_owned(),
            format!("{} I 0", tick(173_202)),
            format!("{} I 1", tick(213_202)),
            format!("{} I 0", tick(213_202)),
            format!("{} I 1", tick(493_202)),
            format!("{} I 0", tick(493_202)),
            format!("{} I 1", tick(933_202)),
            format!("{} S 1 0", tick(2_000_000)),
        ]
    );
}

#[test]
fn a_dwell_after_a_spindle_ramp_starts_when_the_ramp_ends() {
    // M3 S1000 / G4 P2 / M9: the dwell is prepared at the start of the 0.2 s ramp but runs after it.
    let mut recording = vec![
        r#"{"t":"cmd","k":700000,"type":2,"line":1}"#.to_owned(),
        r#"{"t":"cmd","k":786800,"type":2,"line":2}"#.to_owned(),
        r#"{"t":"dwell","k":786802,"ms":2000}"#.to_owned(),
    ];
    for tick in (787_200..=866_800).step_by(400) {
        recording.push(format!(r#"{{"t":"out","k":{tick},"pin":6,"v":0.04}}"#));
    }
    recording.push(r#"{"t":"cmd","k":867200,"type":2,"line":4}"#.to_owned());
    let converted = convert("M8\nM3 S1000\nG4 P2\nM9\n", "", &recording.join("\n"));
    let lines = lines_of(&converted);
    assert!(lines.contains(&"66672000 C 0 0"), "{lines:?}");
}

#[test]
fn replies_after_the_setup_answer_the_lines_sent_and_blank_lines_are_not_sent() {
    let program = "G21\n\nG98 G81 X5\n(note)\nG1 Q\n";
    let converted = convert(program, "", &replies(&[0, 131, 0, 102]));
    assert_eq!(converted.sent, 4);
    assert_eq!(
        converted.rejections,
        [
            Rejection {
                line: 3,
                text: "G98 G81 X5".to_owned(),
                status: 131
            },
            Rejection {
                line: 5,
                text: "G1 Q".to_owned(),
                status: 102
            },
        ]
    );
    assert_eq!(
        converted.rejections[0].describe(),
        "g2core rejected line 3 `G98 G81 X5`: Gcode command unsupported (status 131)"
    );
}

#[test]
fn settings_and_demarcation_lines_are_not_sent_and_do_not_shift_the_replies() {
    // g2core answers `$$` with dozens of replies and `%` with none, so neither is sent: the replies of the lines
    // around them still belong to those lines.
    let program = "%\nG21\n$$\nG98 G81 X5\n/%\n%\n";
    let converted = convert(program, "", &replies(&[0, 131]));
    assert_eq!(converted.sent, 2);
    assert_eq!(converted.rejections.len(), 1);
    assert_eq!(converted.rejections[0].line, 4);
}

#[test]
fn an_unknown_status_is_named_by_its_number_and_fewer_replies_than_lines_are_fine() {
    let converted = convert("G1 X1\nG1 X2\nG1 X3\n", "", &replies(&[7, 0]));
    assert_eq!(converted.rejections.len(), 1);
    assert!(converted.rejections[0].describe().ends_with("status 7"));
}

#[test]
fn a_bad_recording_line_names_its_number() {
    let error = g2core_to_events("", SETUP, "", "{\"t\":\"out\",\"k\":5}\n").unwrap_err();
    assert!(error.to_string().contains("recording line 1"), "{error}");
}

#[test]
fn ticks_never_go_backwards_whatever_the_recording_holds() {
    let mut seed = 0x9E37_79B9_7F4A_7C15_u64;
    let mut next = move |bound: u64| {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        seed % bound
    };
    let program = "T1 M6\nM3 S1000\nM8\nG4 P1\nM9\nM5\nT2 M6\nM30\n";
    for _ in 0..200 {
        let mut recording = String::new();
        let mut steps = String::new();
        let mut tick = next(50);
        for _ in 0..=next(60) {
            tick += next(3_000);
            let line = match next(5) {
                0 => format!(
                    "{{\"t\":\"out\",\"k\":{tick},\"pin\":{},\"v\":{}}}",
                    4 + next(3),
                    next(2)
                ),
                1 => format!(
                    "{{\"t\":\"cmd\",\"k\":{tick},\"type\":2,\"line\":{}}}",
                    next(10)
                ),
                2 => format!("{{\"t\":\"dwell\",\"k\":{tick},\"ms\":{}}}", next(5)),
                _ => String::new(),
            };
            recording.push_str(&line);
            recording.push('\n');
            writeln!(steps, "{} {} {}", tick + next(40), next(5), next(2)).unwrap();
        }
        let converted = convert(program, &steps, &recording);
        let ticks: Vec<u64> = converted
            .events
            .lines()
            .map(|line| line.split(' ').next().unwrap().parse().unwrap())
            .collect();
        assert!(
            ticks.windows(2).all(|pair| pair[0] <= pair[1]),
            "{recording}\n{steps}\n{}",
            converted.events
        );
    }
}

#[test]
fn a_ramp_ends_before_the_next_spindle_line_and_the_tool_change_after_m5_does_not_wait_for_it() {
    // M5 (line 1) writes duty 0 at once; the ramp that follows belongs to M3 of line 3. Line 2 (T2 M6) must not wait.
    let program = "M5\nT2 M6\nM3 S8000\n";
    let recording = [
        r#"{"t":"cmd","k":100,"type":2,"line":1}"#,
        r#"{"t":"out","k":100,"pin":6,"v":0}"#,
        r#"{"t":"cmd","k":101,"type":2,"line":2}"#,
        r#"{"t":"cmd","k":102,"type":2,"line":3}"#,
        r#"{"t":"out","k":200,"pin":6,"v":0.1}"#,
        r#"{"t":"out","k":600,"pin":6,"v":0.2}"#,
    ]
    .join("\n");
    assert!(lines_of(&convert(program, "", &recording)).contains(&"4040 T 2"));
}
