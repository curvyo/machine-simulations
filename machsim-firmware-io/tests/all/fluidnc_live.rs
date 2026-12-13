//! Spec 08pf criteria 3, 4, 5, 7 and 8 against the real FluidNC built by `scripts/build_fluidnc.sh`. Ignored in the gate;
//! run them alone, one after the other (`--run-ignored only`, they share the process list they check at the end).

use std::sync::atomic::AtomicBool;
use std::time::Duration;

use machsim_core::{ClockRate, FirmwareEvent, parse_events};
use machsim_firmware_io::{
    FluidNcConfig, Simulator, StopOutcome, locate_fluidnc, rebase_idle, send_program_without_hold,
};

use crate::support::{Sender, root, scratch};

const REASON: &str =
    "needs firmware/fluidnc/.pio/build/linux_x86_64/program from scripts/build_fluidnc.sh";
const STOP: Duration = Duration::from_secs(5);

fn start(name: &str, program: Option<String>) -> (Simulator, std::path::PathBuf) {
    let events = scratch(name).join("events.txt");
    let simulator = Simulator::start_fluidnc(&FluidNcConfig {
        executable: locate_fluidnc(None).unwrap(),
        events: events.clone(),
        program,
        setup: Vec::new(),
        tap: None,
    })
    .unwrap();
    (simulator, events)
}

fn program() -> String {
    std::fs::read_to_string(root().join("tests/fixtures/fluidnc-3axis.nc")).unwrap()
}

/// The local addresses of the listening sockets of every FluidNC program on the machine, from `ss`.
fn listeners() -> Vec<String> {
    let output = std::process::Command::new("ss")
        .args(["-ltnp"])
        .output()
        .unwrap();
    String::from_utf8_lossy(&output.stdout)
        .lines()
        .filter(|line| line.contains("\"program\""))
        .filter_map(|line| line.split_whitespace().nth(3).map(str::to_owned))
        .collect()
}

fn run(name: &str, pause: Duration, text: &str) -> String {
    let (mut simulator, events) = start(name, Some(text.to_owned()));
    let address = simulator.listen_tcp(0).unwrap();
    let lines: Vec<&str> = text.lines().collect();
    let cancel = AtomicBool::new(false);
    let first = lines[..4].join("\n");
    send_program_without_hold(address, &first, &cancel).unwrap();
    std::thread::sleep(pause);
    send_program_without_hold(address, &lines[4..].join("\n"), &cancel).unwrap();
    assert!(simulator.wait_idle(STOP));
    assert_eq!(simulator.stop(STOP).unwrap(), StopOutcome::Clean);
    std::fs::read_to_string(events).unwrap()
}

#[test]
#[ignore = "needs FluidNC from scripts/build_fluidnc.sh (criterion 3, 4)"]
fn c03_c04_telnet_answers_every_command_on_loopback_only() {
    let _ = REASON;
    let (simulator, _) = start("08pf-live-c03", None);
    let listening = listeners();
    assert!(!listening.is_empty(), "no telnet listener");
    assert!(
        listening
            .iter()
            .all(|address| address.starts_with("127.0.0.1:")),
        "{listening:?}"
    );
    let mut sender = Sender::connect(simulator.listen_tcp(0).unwrap());
    let info = sender.line("$I");
    assert!(
        info[0].starts_with("[VER:") && info.last().unwrap() == "ok\r\n",
        "{info:?}"
    );
    let idle = sender.status();
    assert!(idle.starts_with("<Idle|MPos:0.000,0.000,0.000|"), "{idle}");
    assert_eq!(sender.line("G0 X1"), ["ok\r\n"]);
    while !sender.status().starts_with("<Idle|MPos:1.000,0.000,0.000|") {
        std::thread::sleep(Duration::from_millis(20));
    }
    assert_eq!(sender.line("G81 X1 Z-1 R1").last().unwrap(), "error:20\r\n");
}

#[test]
#[ignore = "needs FluidNC from scripts/build_fluidnc.sh (criterion 5)"]
fn c05_the_program_runs_ok_line_by_line_and_the_events_add_up() {
    let text = program();
    let (mut simulator, events) = start("08pf-live-c05", Some(text.clone()));
    let address = simulator.listen_tcp(0).unwrap();
    send_program_without_hold(address, &text, &AtomicBool::new(false)).unwrap();
    assert!(simulator.wait_idle(STOP));
    let mut sender = Sender::connect(address);
    let status = sender.status();
    assert!(
        status.starts_with("<Idle|MPos:0.000,0.000,5.000|"),
        "{status}"
    );
    drop(sender);
    simulator.stop(STOP).unwrap();
    let events = std::fs::read_to_string(events).unwrap();
    let mut sum = [0_i64; 3];
    for event in parse_events(&events, ClockRate::GRBLHAL_SIM).unwrap() {
        if let FirmwareEvent::Step { axes, negative, .. } = event {
            for (axis, total) in sum.iter_mut().enumerate() {
                if axes.0 >> axis & 1 == 1 {
                    *total += if negative.0 >> axis & 1 == 1 { -1 } else { 1 };
                }
            }
        }
    }
    assert_eq!(sum, [0, 0, 1250]);
    // S12000 is duty 99 of 200: 11 880 rpm, within the PWM rounding (1 %).
    assert!(
        events.contains(" M 1 0 11880\n"),
        "spindle on with the program's S"
    );
    assert!(
        events.contains(" C 1 0\n") && events.contains(" C 0 0\n"),
        "flood on and off"
    );
    assert!(events.contains(" T 1\n"), "tool event for T1 M6");
}

#[test]
#[ignore = "needs FluidNC from scripts/build_fluidnc.sh (criterion 7, 8)"]
fn c07_c08_two_runs_and_a_waiting_sender_give_the_same_text_and_a_dwell_keeps_its_length() {
    let text = format!("{}\nG4 P2\nG1 X1 F600\n", program().trim_end());
    let quick = run("08pf-live-c07a", Duration::ZERO, &text);
    let again = run("08pf-live-c07b", Duration::ZERO, &text);
    assert_eq!(quick, again, "two runs, byte for byte");
    let waited = run("08pf-live-c08", Duration::from_secs(5), &text);
    let gap = 16_000_000;
    assert_eq!(
        rebase_idle(&quick, gap).unwrap(),
        rebase_idle(&waited, gap).unwrap(),
        "a sender that waits 5 s changes nothing"
    );
    let ticks: Vec<u64> = quick
        .lines()
        .filter(|l| l.split(' ').nth(1) == Some("S"))
        .map(|l| l.split(' ').next().unwrap().parse().unwrap())
        .collect();
    let widest = ticks.windows(2).map(|w| w[1] - w[0]).max().unwrap();
    assert!(
        (32_000_000..32_100_000).contains(&widest),
        "{widest}: the dwell of 2 s plus one step"
    );
}
