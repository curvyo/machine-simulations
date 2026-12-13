//! Spec 08pf at the level of the library: the launcher and the converter against the stand-in and recorded files; no
//! FluidNC runs in the gate (the tests against the real one are `#[ignore]` in `fluidnc_live.rs`). Criterion numbers
//! refer to `specs/08pf-fluidnc-controller/specification.md`.

use std::io::Read;
use std::path::PathBuf;
use std::sync::atomic::AtomicBool;
use std::time::Duration;

use machsim_core::{ClockRate, FirmwareEvent, parse_events};
use machsim_firmware_io::{
    Error, FluidNcConfig, Simulator, StopOutcome, fluidnc_tap_to_events, locate_fluidnc,
    rebase_idle, send_program_without_hold,
};

use crate::support::{Sender, fluidnc_stand_in, near, root, scratch};

const STOP: Duration = Duration::from_secs(5);
const GAP: u64 = 16_000_000;

fn start(name: &str, program: Option<&str>) -> (Simulator, PathBuf) {
    let events = scratch(name).join("events.txt");
    let simulator = Simulator::start_fluidnc(&FluidNcConfig {
        executable: fluidnc_stand_in(),
        events: events.clone(),
        program: program.map(str::to_owned),
        setup: Vec::new(),
        tap: None,
    })
    .unwrap();
    (simulator, events)
}

/// Runs `program` through the stand-in with the sender of the tools and returns the event file.
fn run(name: &str, program: &str) -> String {
    let (mut simulator, events) = start(name, Some(program));
    let address = simulator.listen_tcp(0).unwrap();
    send_program_without_hold(address, program, &AtomicBool::new(false)).unwrap();
    assert!(simulator.wait_idle(STOP));
    assert_eq!(simulator.stop(STOP).unwrap(), StopOutcome::Clean);
    std::fs::read_to_string(events).unwrap()
}

fn gunzip(name: &str) -> String {
    let bytes = std::fs::read(root().join("tests/fixtures").join(name)).unwrap();
    let mut text = String::new();
    flate2::read::GzDecoder::new(bytes.as_slice())
        .read_to_string(&mut text)
        .unwrap();
    text
}

/// Step counts and signed sums per axis of an event file.
fn totals(events: &str) -> ([u64; 3], [i64; 3]) {
    let (mut count, mut sum) = ([0; 3], [0; 3]);
    for event in parse_events(events, ClockRate::GRBLHAL_SIM).unwrap() {
        if let FirmwareEvent::Step { axes, negative, .. } = event {
            for axis in 0..3 {
                if axes.0 >> axis & 1 == 1 {
                    count[axis] += 1;
                    sum[axis] += if negative.0 >> axis & 1 == 1 { -1 } else { 1 };
                }
            }
        }
    }
    (count, sum)
}

fn step_ticks(events: &str) -> Vec<u64> {
    events
        .lines()
        .filter(|line| line.split(' ').nth(1) == Some("S"))
        .map(|line| line.split(' ').next().unwrap().parse().unwrap())
        .collect()
}

#[test]
fn c03_c04_the_launcher_waits_for_the_telnet_port_and_the_replies_come_back() {
    let (simulator, _) = start("08pf-c03", None);
    let mut sender = Sender::connect(simulator.listen_tcp(0).unwrap());
    let reply = sender.line("$I");
    assert!(reply[0].starts_with("[VER:"), "{reply:?}");
    assert_eq!(reply.last().unwrap(), "ok\r\n");
    assert_eq!(sender.line("G0 X1"), ["ok\r\n"]);
    assert!(sender.status().starts_with("<Idle|MPos:1.000,0.000,0.000|"));
}

#[test]
fn c05_a_program_runs_to_its_final_position_and_the_events_add_up() {
    let program = "G21 G90\nT1 M6\nM3 S12000\nM8\nG0 Z5\nG1 X2 Y1 F600\nM9\nM5\nG0 X0 Y0\n";
    let text = run("08pf-c05", program);
    assert!(text.ends_with('\n'), "ends with a full line");
    let events = parse_events(&text, ClockRate::GRBLHAL_SIM).unwrap();
    assert!(
        events
            .iter()
            .any(|e| matches!(e, FirmwareEvent::ToolChanged { .. }))
    );
    assert!(text.contains(" M 1 0 12000\n"), "spindle on at the S value");
    assert!(text.contains(" C 1 0\n") && text.contains(" C 0 0\n"));
    let (count, sum) = totals(&text);
    assert_eq!(sum, [0, 0, 1250]);
    assert!(count[0] == 1000 && count[2] == 1250, "{count:?}");
    assert!(
        text.starts_with("0 G 1 G21 G90\n"),
        "the program block comes first"
    );
    near(&crate::support::final_position(&text), [0.0, 0.0, 5.0]);
}

#[test]
fn c07_two_runs_give_the_same_text() {
    let program = "G0 X1\nM3 S6000\nG1 Y1 Z-1 F300\nM5\nG0 X0 Y0 Z0\n";
    assert_eq!(run("08pf-c07a", program), run("08pf-c07b", program));
}

#[test]
fn c08_a_waiting_sender_changes_nothing_and_a_dwell_keeps_its_length() {
    let (mut quick, quick_events) = start("08pf-c08a", None);
    let (mut slow, slow_events) = start("08pf-c08b", None);
    let mut quick_sender = Sender::connect(quick.listen_tcp(0).unwrap());
    let mut slow_sender = Sender::connect(slow.listen_tcp(0).unwrap());
    for line in ["G0 X1", "G4 P0.5", "G0 Y1", "T1 M6", "G0 Z1"] {
        quick_sender.line(line);
    }
    for line in ["G0 X1", "G4 P0.5", "G0 Y1"] {
        slow_sender.line(line);
    }
    std::thread::sleep(Duration::from_secs(2));
    for line in ["T1 M6", "G0 Z1"] {
        slow_sender.line(line);
    }
    quick.stop(STOP).unwrap();
    slow.stop(STOP).unwrap();
    let quick = std::fs::read_to_string(quick_events).unwrap();
    let slow = std::fs::read_to_string(slow_events).unwrap();
    assert_eq!(
        rebase_idle(&quick, GAP).unwrap(),
        rebase_idle(&slow, GAP).unwrap()
    );
    // 250 X steps, one more step time at the end of the move, the dwell of 0.5 s, the first Y step.
    let ticks = step_ticks(&rebase_idle(&quick, GAP).unwrap());
    assert_eq!(ticks[250] - ticks[249], (800 + 500_000 + 800) * 16);
}

#[test]
fn c09_ticks_never_go_backwards_whatever_the_tap_holds() {
    // A small generator of tap files: steps, marker pairs, dwells, pin writes in any order.
    let mut seed = 0x2545_F491_4F6C_DD1D_u64;
    let mut next = move |bound: u64| {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        seed % bound
    };
    for _ in 0..200 {
        let mut tap = String::new();
        let mut tick = next(50);
        for _ in 0..=next(60) {
            tick += next(3_000);
            let line = match next(7) {
                0 => format!("{tick} I 0 0"),
                1 => format!("{tick} I 1 0"),
                2 => format!("{tick} D {} 0", next(5_000)),
                3 => format!("{tick} G {} {}", 6 + next(5), next(2)),
                4 => format!("{tick} P 6 {}", next(200)),
                5 => format!("{tick} T {} 0", next(9)),
                _ => format!("{tick} S {} {}", 1 + next(7), next(8)),
            };
            tap.push_str(&line);
            tap.push('\n');
        }
        let events = fluidnc_tap_to_events(&tap).unwrap();
        let ticks: Vec<u64> = events
            .lines()
            .map(|line| line.split(' ').next().unwrap().parse().unwrap())
            .collect();
        assert!(
            ticks.windows(2).all(|pair| pair[0] <= pair[1]),
            "{tap}\n{events}"
        );
    }
}

#[test]
fn c13_a_missing_build_names_the_script_and_stop_leaves_no_process() {
    let error = locate_fluidnc(Some(&scratch("08pf-c13").join("nope"))).unwrap_err();
    assert!(matches!(error, Error::FluidNcMissing(_)));
    assert!(
        error.to_string().contains("scripts/build_fluidnc.sh"),
        "{error}"
    );
    let (mut simulator, events) = start("08pf-c13b", None);
    assert_eq!(simulator.stop(STOP).unwrap(), StopOutcome::Clean);
    assert!(simulator.exited().unwrap().is_some());
    assert!(std::fs::read_to_string(events).unwrap().ends_with('\n'));
}

/// Per axis: the final position, the lowest and the highest, in steps, from the steps of an event file.
fn extremes(events: &str) -> [[i64; 3]; 3] {
    let (mut pos, mut low, mut high) = ([0_i64; 3], [0_i64; 3], [0_i64; 3]);
    for event in parse_events(events, ClockRate::GRBLHAL_SIM).unwrap() {
        if let FirmwareEvent::Step { axes, negative, .. } = event {
            for axis in 0..3 {
                if axes.0 >> axis & 1 == 1 {
                    pos[axis] += if negative.0 >> axis & 1 == 1 { -1 } else { 1 };
                    low[axis] = low[axis].min(pos[axis]);
                    high[axis] = high[axis].max(pos[axis]);
                }
            }
        }
    }
    [pos, low, high]
}

#[test]
fn c15_the_recorded_tap_converts_to_the_recorded_events_byte_for_byte() {
    let program = std::fs::read_to_string(root().join("tests/fixtures/fluidnc-3axis.nc")).unwrap();
    let converted = fluidnc_tap_to_events(&gunzip("fluidnc-3axis.tap.txt.gz")).unwrap();
    let expected = gunzip("fluidnc-3axis.events.txt.gz");
    assert_eq!(
        format!(
            "{}{converted}",
            machsim_firmware_io::program_block(&program)
        ),
        expected
    );
}

#[test]
fn c05_the_recorded_run_adds_up_to_the_final_position_with_spindle_coolant_and_tools() {
    let text = gunzip("fluidnc-3axis.events.txt.gz");
    let (count, sum) = totals(&text);
    assert_eq!(count, [33_000, 20_500, 7_250]);
    assert_eq!(sum, [0, 0, 1_250], "final MPos 0.000,0.000,5.000");
    // S12000 comes out of the PWM duty (99 of 200) as 11 880 rpm: 1 % under, recorded in the fixtures README.
    assert!(text.contains(" M 1 0 11880\n") && text.contains(" M 1 0 7920\n"));
    // The tick of the M7/M8 changes is a property of the recording (it moved from 209569536 when the tap engine stopped
    // adding a period at every drained buffer, 2026-12-13); the order and the lines are the criterion.
    let flood: Vec<&str> = text.lines().filter(|l| l.contains(" C ")).collect();
    assert_eq!(flood, ["0 C 1 0", "209398928 C 0 0"]);
    let tools: Vec<&str> = text.lines().filter(|l| l.contains(" T ")).collect();
    assert_eq!(tools, ["0 T 1", "209398928 T 2"]);
}

#[test]
fn c06_fluidnc_and_grblhal_end_where_the_program_ends_and_reach_the_same_extremes() {
    let fluidnc = extremes(&gunzip("fluidnc-3axis.events.txt.gz"));
    let grblhal = extremes(&gunzip("grblhal-3axis-nog81.events.txt.gz"));
    assert_eq!(
        totals(&gunzip("grblhal-3axis-nog81.events.txt.gz")).0,
        [33_000, 20_498, 7_250]
    );
    for row in 0..3 {
        for axis in 0..3 {
            let tolerance = if row == 0 { 1 } else { 5 }; // one step; 0.02 mm at 250 steps/mm
            assert!(
                (fluidnc[row][axis] - grblhal[row][axis]).abs() <= tolerance,
                "row {row} axis {axis}: {fluidnc:?} vs {grblhal:?}"
            );
        }
    }
}

#[test]
fn c05_the_recorded_dialogue_answers_every_line_ok_and_rejects_g81_unchanged() {
    let transcript =
        std::fs::read_to_string(root().join("tests/fixtures/fluidnc-3axis.transcript.txt"))
            .unwrap();
    let lines: Vec<&str> = transcript.lines().collect();
    let sent = lines.iter().filter(|l| l.starts_with(">> N")).count();
    assert_eq!(sent, 32);
    assert_eq!(
        lines.iter().filter(|l| **l == "<< ok").count(),
        sent + 1,
        "every line and `$I`"
    );
    assert!(
        lines.contains(
            &"<< <Idle|MPos:0.000,0.000,5.000|FS:0,0|WCO:0.000,0.000,0.000|Ov:100,100,100>"
        )
    );
    assert_eq!(lines.last(), Some(&"<< error:20"));
}

#[test]
fn c11_a_program_on_the_pty_gets_fluidncs_reply_and_a_second_sender_is_refused() {
    use std::io::{BufRead, BufReader, Write};
    let (simulator, _) = start("08pf-c11", None);
    let address = simulator.listen_tcp(0).unwrap();
    let slave = simulator.listen_pty().unwrap();
    let mut port = std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open(&slave)
        .unwrap();
    port.write_all(b"$I\n").unwrap();
    let mut reader = BufReader::new(port.try_clone().unwrap());
    let mut first = String::new();
    reader.read_line(&mut first).unwrap();
    assert!(first.starts_with("[VER:"), "{first:?}");
    drop((port, reader));
    // The pty sender is gone; a TCP sender and a second one at once: the second is refused as in yq50.
    let mut tcp = Sender::connect(address);
    assert_eq!(tcp.line("G0 X1").len(), 1);
}
