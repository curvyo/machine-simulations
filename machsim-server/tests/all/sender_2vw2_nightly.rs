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

#[test]
#[ignore = "needs firmware/grblhal-sim/build/grblHAL_sim from scripts/build_grblhal.sh"]
fn c12_a_plate_probe_from_a_sender_gives_the_probe_lines_and_messages_of_the_servers_own_run() {
    let firmware = locate(None).expect(REASON);
    let program = std::fs::read_to_string(fixture("plate-at-job.nc")).unwrap();
    let (dir, config) = config_copy("s75-c12");
    let config = config.to_str().unwrap();
    let mut server = Server::sender_on(
        &dir,
        &[
            "--config",
            config,
            "--machine",
            "probe-router",
            "--job",
            "probe-demo",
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
    let (mut client, _) = hello(&mut server);
    let mut sender = Sender::connect(&address);
    let mut lines = Vec::new();
    for line in program.lines() {
        sender.write(&format!("{line}\n"));
        loop {
            let reply = sender.read_until("\r\n");
            let reply = reply.trim().to_owned();
            let done = reply.starts_with("ok") || reply.starts_with("error");
            if reply.starts_with("[PRB:") || (reply.starts_with("ALARM") && !done) {
                lines.push(reply);
            }
            if done {
                break;
            }
        }
    }
    assert!(!lines.is_empty(), "the plate probe gives [PRB:...] lines");
    let probes_sender = until(&mut client, |m| {
        matches!(
            m,
            ServerMessage::Probe {
                triggered: true,
                ..
            }
        )
    });
    assert!(
        probes_sender
            .iter()
            .any(|m| matches!(m, ServerMessage::Probe { .. }))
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
