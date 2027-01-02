//! grblHAL answers every G-code line with the last error until a `$` line, an empty line or a cancel byte (issue 78; core
//! `protocol.c`, `#if COMPATIBILITY_LEVEL == 0`, see `docs/guides/testing-a-sender.md`). Pinned here on the built simulator,
//! with and without the event tap and through the broker, so a change of the build option shows. Ignored in the gate.

use machsim_firmware_io::{Config, Simulator, locate};

use crate::support::{Sender, scratch, unpatched_simulator};

fn answers(executable: std::path::PathBuf, name: &str, lines: &[&str]) -> Vec<String> {
    let events = scratch(name).join("events.txt");
    let mut simulator = Simulator::start(&Config {
        executable,
        events,
        speed: 0.0,
        setup: vec!["$341=0".to_owned()],
        probe_rules: None,
        macros: None,
        program: None,
    })
    .unwrap();
    let mut sender = Sender::connect(simulator.listen_tcp(0).unwrap());
    let answers = lines
        .iter()
        .map(|line| sender.line(line).pop().unwrap().trim_end().to_owned())
        .collect();
    drop(sender);
    simulator.stop(std::time::Duration::from_secs(5)).unwrap();
    answers
}

const LINES: [&str; 8] = ["G999", "G0 Z5", "G0 Z6", "$G", "G0 Z7", "G999", "", "G0 Z8"];
/// The error stays for every G-code line until a `$` line (or an empty line) answers `ok`.
const WANT: [&str; 8] = [
    "error:20", "error:20", "error:20", "ok", "ok", "error:20", "ok", "ok",
];

#[test]
#[ignore = "needs firmware/grblhal-sim/build/grblHAL_sim from scripts/build_grblhal.sh"]
fn a_g_code_error_is_repeated_until_a_dollar_line_or_an_empty_line_with_the_tap_through_the_broker()
{
    assert_eq!(answers(locate(None).unwrap(), "e78-tap", &LINES), WANT);
}

/// The firmware alone on stdin, no broker and no tap flag: its answers, `ok` and `error:n` only (it writes `#` for a line end;
/// a start without a settings file answers `error:7` once before the first line, left out here).
fn answers_on_stdin(executable: &std::path::Path, lines: &[&str]) -> Vec<String> {
    use std::io::Write;
    let dir = scratch("e78-stdin");
    let mut child = std::process::Command::new(executable)
        .args(["-t", "0"])
        .current_dir(&dir)
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null())
        .spawn()
        .unwrap();
    let mut stdin = child.stdin.take().unwrap();
    for line in lines {
        writeln!(stdin, "{line}").unwrap();
    }
    drop(stdin);
    let output = child.wait_with_output().unwrap();
    let all = String::from_utf8_lossy(&output.stdout)
        .split(['#', '\r'])
        .map(str::trim)
        .filter(|text| text.starts_with("ok") || text.starts_with("error:"))
        .map(str::to_owned)
        .collect::<Vec<_>>();
    all[all.len() - lines.len()..].to_vec()
}

#[test]
#[ignore = "needs firmware/grblhal-sim/build/grblHAL_sim from scripts/build_grblhal.sh"]
fn the_patched_firmware_alone_repeats_the_error_too() {
    assert_eq!(answers_on_stdin(&locate(None).unwrap(), &LINES), WANT);
}

#[test]
#[ignore = "needs firmware/grblhal-sim-unpatched/build/grblHAL_sim (a copy reset to the pinned commit), see laser_qrdr c06"]
fn the_unpatched_firmware_repeats_the_error_too() {
    let Some(unpatched) = unpatched_simulator() else {
        panic!(
            "no unpatched simulator: set MACHSIM_UNPATCHED_SIM or build firmware/grblhal-sim-unpatched"
        );
    };
    assert_eq!(answers_on_stdin(&unpatched, &LINES), WANT);
}
