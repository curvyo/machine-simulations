//! Spec 2vw2 part A criteria 8, 12 and 17 against the built simulators (`scripts/build_grblhal.sh`,
//! `scripts/build_fluidnc.sh`). Ignored in the gate; run once with `--run-ignored only`.

use std::path::PathBuf;
use std::time::Duration;

use machsim_core::stream::{ServerMessage, StockInfo};
use machsim_firmware_io::{locate, locate_fluidnc};

use crate::sender_2vw2::{Sender, config_copy, hello, is_hold, until};
use crate::support::{Client, Server, fixture};

const REASON: &str =
    "needs a firmware built by scripts/build_grblhal.sh or scripts/build_fluidnc.sh";

/// The stock grid a client has built from `Reset` and `StockDelta` messages, in micrometres.
struct Grid {
    heights: Vec<i64>,
    columns: usize,
}

impl Grid {
    fn new(info: &StockInfo) -> Grid {
        let (columns, rows) = (info.nx as usize, info.ny as usize);
        Grid {
            heights: vec![0; columns * rows],
            columns,
        }
    }

    fn apply(&mut self, message: &ServerMessage) {
        if let ServerMessage::StockDelta {
            i0,
            j0,
            w,
            h,
            heights_um,
            ..
        } = message
        {
            for row in 0..*h as usize {
                for column in 0..*w as usize {
                    let at = (*j0 as usize + row) * self.columns + *i0 as usize + column;
                    self.heights[at] = i64::from(heights_um[row * *w as usize + column].0);
                }
            }
        }
    }
}

/// Reads until `quiet` has passed without a message and returns the last `Position` and the stock.
fn drain(client: &mut Client, grid: &mut Grid, quiet: Duration) -> Option<[f64; 3]> {
    let mut last = None;
    while let Some(message) = client.read_within(quiet) {
        grid.apply(&message);
        if let ServerMessage::Position { x, y, z, .. } = message {
            last = Some([x.0, y.0, z.0]);
        }
    }
    last
}

fn stock_info(hello: &ServerMessage) -> StockInfo {
    let ServerMessage::Hello { stock, .. } = hello else {
        unreachable!()
    };
    (*stock).expect("a stock")
}

/// Sends a program line by line with the `ok` handshake and `~` whenever the state is `Tool`.
fn send_program(sender: &mut Sender, text: &str) {
    for line in text.lines() {
        let reply = sender.line(line);
        assert!(reply.starts_with("ok"), "`{line}` -> {reply}");
        if line.contains("M6") {
            loop {
                sender.write("?");
                let status = sender.read_until(">\r\n");
                if status.contains("<Tool") {
                    break;
                }
                std::thread::sleep(Duration::from_millis(20));
            }
            sender.write("~");
        }
    }
    loop {
        sender.write("?");
        if sender.read_until(">\r\n").contains("<Idle") {
            return;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
}

#[test]
#[ignore = "needs firmware/grblhal-sim/build/grblHAL_sim from scripts/build_grblhal.sh"]
fn c8_a_sender_program_cuts_the_same_stock_as_the_server_sending_it() {
    let firmware = locate(None).expect(REASON);
    let program = std::fs::read_to_string(fixture("grblhal-3axis.nc")).unwrap();
    let (dir, config) = config_copy("s75-c8");
    let config = config.to_str().unwrap();
    // The sender run.
    let mut server = Server::sender_on(
        &dir,
        &[
            "--config",
            config,
            "--machine",
            "hobby-router",
            "--speed",
            "0",
        ],
        &firmware,
    );
    let address = server
        .stdout_line()
        .strip_prefix("tcp ")
        .unwrap()
        .to_owned();
    let (mut client, hello_message) = hello(&mut server);
    let mut grid = Grid::new(&stock_info(&hello_message));
    let mut sender = Sender::connect(&address);
    send_program(&mut sender, &program);
    let position = drain(&mut client, &mut grid, Duration::from_secs(2));
    let sender_heights = grid.heights.clone();
    let [x, y, z] = position.expect("positions");
    assert!(
        (x.abs() < 0.01) && (y.abs() < 0.01) && ((z - 5.0).abs() < 0.01),
        "{x} {y} {z}"
    );
    drop((client, sender, server));
    // The server's own run of the same program and job.
    let (dir, config) = config_copy("s75-c8b");
    let config = config.to_str().unwrap();
    let gcode = fixture("grblhal-3axis.nc");
    let mut server = Server::start(
        &dir,
        &[
            "--live",
            "--gcode",
            gcode.to_str().unwrap(),
            "--config",
            config,
            "--machine",
            "hobby-router",
            "--speed",
            "0",
            "--firmware",
            firmware.to_str().unwrap(),
        ],
    );
    let mut client = server.connect();
    let hello_message = client.read();
    let mut grid = Grid::new(&stock_info(&hello_message));
    client.send(&machsim_core::stream::ClientMessage::Start);
    loop {
        let message = client.read();
        grid.apply(&message);
        if is_hold(&message) {
            client.send(&machsim_core::stream::ClientMessage::Continue { tool: None });
        }
        if matches!(message, ServerMessage::Ended { .. }) {
            break;
        }
    }
    assert_eq!(grid.heights.len(), sender_heights.len());
    let worst = grid
        .heights
        .iter()
        .zip(&sender_heights)
        .map(|(a, b)| (a - b).abs())
        .max();
    assert!(
        worst.is_some_and(|um| um <= 1),
        "largest difference {worst:?} um"
    );
}

/// Sends a program line by line with the `ok` handshake and returns the `[PRB:...]` lines the sender receives.
fn prb_lines(sender: &mut Sender, program: &str) -> Vec<String> {
    let mut lines = Vec::new();
    for line in program.lines() {
        sender.write(&format!("{line}\n"));
        loop {
            let reply = sender.read_until("\r\n");
            let reply = reply.trim().to_owned();
            let done = reply.starts_with("ok") || reply.starts_with("error");
            if reply.starts_with("[PRB:") {
                lines.push(reply.clone());
            }
            if done {
                assert!(!reply.starts_with("error"), "`{line}` -> {reply}");
                break;
            }
        }
    }
    lines
}

fn probes_until_quiet(client: &mut Client) -> Vec<ServerMessage> {
    let mut probes = Vec::new();
    while let Some(message) = client.read_within(Duration::from_secs(2)) {
        if matches!(message, ServerMessage::Probe { .. }) {
            probes.push(message);
        }
    }
    probes
}

/// The `[PRB:...]` lines a sender gets from `machsim-ctl run` with the scenario `job` (the same program, the same setup).
fn ctl_prb_lines(
    dir: &std::path::Path,
    config: &str,
    program: &str,
    firmware: &std::path::Path,
) -> Vec<String> {
    let ctl =
        std::path::Path::new(env!("CARGO_BIN_EXE_machsim-server")).with_file_name("machsim-ctl");
    assert!(
        ctl.exists(),
        "build machsim-ctl first (cargo build -p machsim-ctl): {}",
        ctl.display()
    );
    let scenario = dir.join("ctl.toml");
    std::fs::write(
        &scenario,
        format!(
            "format_version = 1\nconfig = \"{config}\"\nmachine = \"probe-router\"\njob = \"probe-demo\"\nspeed = 0.0\n"
        ),
    )
    .unwrap();
    let mut child = std::process::Command::new(ctl)
        .args(["run", "--scenario"])
        .arg(&scenario)
        .arg("--events")
        .arg(dir.join("ctl-events.txt"))
        .arg("--firmware")
        .arg(firmware)
        .args(["--tcp", "0", "--exit-when-idle"])
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null())
        .spawn()
        .unwrap();
    let mut first = String::new();
    std::io::BufRead::read_line(
        &mut std::io::BufReader::new(child.stdout.take().unwrap()),
        &mut first,
    )
    .unwrap();
    let address = first.trim().strip_prefix("tcp ").expect(&first).to_owned();
    let mut sender = Sender::connect(&address);
    let lines = prb_lines(&mut sender, program);
    drop(sender);
    let status = child.wait().unwrap();
    assert!(status.success(), "machsim-ctl run: {status}");
    lines
}

#[test]
#[ignore = "needs firmware/grblhal-sim/build/grblHAL_sim from scripts/build_grblhal.sh"]
fn c12_a_plate_probe_from_a_sender_gives_the_probe_lines_and_messages_of_the_ctl_and_the_servers_own_run()
 {
    let firmware = locate(None).expect(REASON);
    let program = std::fs::read_to_string(fixture("plate-at-job.nc")).unwrap();
    let (dir, config) = config_copy("s75-c12");
    let config = config.to_str().unwrap();
    let args = [
        "--config",
        config,
        "--machine",
        "probe-router",
        "--job",
        "probe-demo",
        "--speed",
        "0",
    ];
    // The sender run: its `[PRB:...]` lines and the client's `Probe` messages.
    let mut server = Server::sender_on(&dir, &args, &firmware);
    let address = server
        .stdout_line()
        .strip_prefix("tcp ")
        .unwrap()
        .to_owned();
    let (mut client, _) = hello(&mut server);
    let mut sender = Sender::connect(&address);
    let lines = prb_lines(&mut sender, &program);
    let probes_sender = probes_until_quiet(&mut client);
    drop((client, sender, server));
    assert_eq!(
        lines.len(),
        1,
        "the plate probe gives one [PRB:...] line: {lines:?}"
    );
    assert!(lines[0].ends_with(":1]"), "{lines:?}");
    assert_eq!(probes_sender.len(), 1, "{probes_sender:?}");
    // `machsim-ctl run` with the same job and program: the same lines.
    assert_eq!(
        ctl_prb_lines(&dir, config, &program, &firmware),
        lines,
        "the ctl's lines"
    );
    // `machsim-server --live --gcode` with the same job: the same `Probe` messages.
    let gcode = fixture("plate-at-job.nc");
    let mut own = Server::start(
        &dir,
        &[
            "--live",
            "--gcode",
            gcode.to_str().unwrap(),
            "--config",
            config,
            "--machine",
            "probe-router",
            "--job",
            "probe-demo",
            "--speed",
            "0",
            "--firmware",
            firmware.to_str().unwrap(),
        ],
    );
    let mut client = own.connect();
    client.read();
    client.send(&machsim_core::stream::ClientMessage::Start);
    let probes_own = probes_until_quiet(&mut client);
    // `at_ns` is the firmware's clock at the contact: it counts the program sender's own pauses in the server's run (265 s
    // against 43 s here), so the messages are compared by what they say: how many, and whether the probe triggered.
    let triggered = |probes: &[ServerMessage]| -> Vec<bool> {
        probes
            .iter()
            .map(|message| {
                matches!(
                    message,
                    ServerMessage::Probe {
                        triggered: true,
                        ..
                    }
                )
            })
            .collect()
    };
    assert_eq!(
        triggered(&probes_sender),
        triggered(&probes_own),
        "the Probe messages of the server's own run"
    );
}

/// A sender run on probe-router (job `holds`): `T2 M6`, the hold, `Mount { tool }`, the sender's `~`, then the same cut. The
/// deepest point of the stock below its top (micrometres) at the end.
fn depth_after_mounting(name: &str, tool: u32, firmware: &std::path::Path) -> i64 {
    let (dir, config) = config_copy(name);
    let config = config.to_str().unwrap();
    let mut server = Server::sender_on(
        &dir,
        &[
            "--config",
            config,
            "--machine",
            "probe-router",
            "--job",
            "holds",
            "--speed",
            "0",
        ],
        firmware,
    );
    let address = server
        .stdout_line()
        .strip_prefix("tcp ")
        .unwrap()
        .to_owned();
    let (mut client, hello_message) = hello(&mut server);
    let mut grid = Grid::new(&stock_info(&hello_message));
    let mut sender = Sender::connect(&address);
    assert_eq!(sender.line("G21 G90 G49"), "ok");
    assert_eq!(sender.line("T2 M6"), "ok");
    for message in until(&mut client, is_hold) {
        grid.apply(&message);
    }
    client.send(&machsim_core::stream::ClientMessage::Mount { tool });
    // The firmware is in `Tool` from the `M6` on, long before the server has read the `Mount` (its own connection), so the
    // status says nothing about it. The answer, `Job` with the new mount, comes after the rule file is written (spec 2vw2
    // criterion 10); a sender's `~` before it ends the hold with the job's own mount (T2), which is by design. `T2` is the
    // job's mount, so mounting it changes nothing and has no answer to wait for.
    if tool != 2 {
        for message in until(&mut client, |m| matches!(m, ServerMessage::Job { .. })) {
            grid.apply(&message);
        }
    }
    // The firmware is in `Tool`; the sender's cycle start ends the hold, and the cut that follows is the mounted tool's.
    loop {
        sender.write("?");
        if sender.read_until(">\r\n").contains("<Tool") {
            break;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    sender.write("~");
    for line in [
        "M3 S10000",
        "G53 G0 X50 Y30",
        "G53 G1 Z-30 F2000",
        "G53 G1 X70",
    ] {
        assert_eq!(sender.line(line), "ok", "{line}");
    }
    loop {
        sender.write("?");
        if sender.read_until(">\r\n").contains("<Idle") {
            break;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    drain(&mut client, &mut grid, Duration::from_secs(2));
    -grid.heights.iter().min().unwrap() - 60_000
}

#[test]
#[ignore = "needs firmware/grblhal-sim/build/grblHAL_sim from scripts/build_grblhal.sh"]
fn c10_the_cut_after_a_mount_is_that_of_the_mounted_tool() {
    let firmware = locate(None).expect(REASON);
    // The stock top is at machine Z -60; the same move to Z -30 puts the tip of tool 2 (gauge length 32.5) at -62.5 and that
    // of tool 1 (gauge length 40) at -70: 2.5 mm and 10 mm deep.
    let programmed = depth_after_mounting("s75-c10-t2", 2, &firmware);
    let mounted = depth_after_mounting("s75-c10-t1", 1, &firmware);
    assert!(
        (programmed - 2_500).abs() <= 100,
        "tool 2 cut {programmed} um deep"
    );
    assert!(
        (mounted - 10_000).abs() <= 100,
        "tool 1 cut {mounted} um deep"
    );
    assert!(
        mounted - programmed >= 7_400,
        "tool 1 cuts deeper than tool 2: {mounted} against {programmed} um"
    );
}

#[test]
#[ignore = "needs firmware/fluidnc/.pio/build/linux_x86_64/program from scripts/build_fluidnc.sh"]
fn c17_fluidnc_takes_a_sender_without_holds_and_refuses_a_machine_with_a_plate() {
    let firmware: PathBuf = locate_fluidnc(None).expect(REASON);
    let (dir, config) = config_copy("s75-c17");
    let config = config.to_str().unwrap();
    let mut server = Server::sender_on(
        &dir,
        &[
            "--config",
            config,
            "--machine",
            "hobby-router",
            "--controller",
            "fluidnc",
        ],
        &firmware,
    );
    let address = server
        .stdout_line()
        .strip_prefix("tcp ")
        .unwrap()
        .to_owned();
    let (mut client, _) = hello(&mut server);
    let mut sender = Sender::connect(&address);
    sender.write("$I\n");
    assert!(!sender.read_until("ok\r\n").is_empty());
    assert_eq!(sender.line("G0 X10"), "ok");
    sender.line("M6");
    let out = until(
        &mut client,
        |m| matches!(m, ServerMessage::Position { x, .. } if (x.0 - 10.0).abs() < 0.01),
    );
    assert!(!out.iter().any(is_hold), "M6 makes no hold on FluidNC");
    drop((client, sender, server));
    let (dir, config) = config_copy("s75-c17b");
    let config = config.to_str().unwrap();
    let mut refused = Server::sender_on(
        &dir,
        &[
            "--config",
            config,
            "--machine",
            "probe-router",
            "--controller",
            "fluidnc",
        ],
        &firmware,
    );
    let (status, stderr) = refused.wait(20);
    assert_ne!(status.code(), Some(0));
    assert!(
        stderr.contains("a machine with a tool setter, a touch plate or limit switches needs --controller grblhal"),
        "{stderr}"
    );
}
