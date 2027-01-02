//! Spec 2vw2 part A in the library: the ports outlive a firmware process, a sender that comes while the controller is off
//! is told so, and the watch tells the sender's lines, the answers and the holds (criteria 2, 6, 7, 9, 11, 14).

use std::io::{Read, Write};
use std::net::TcpStream;
use std::time::{Duration, Instant};

use machsim_firmware_io::{Config, Event, Ports, PortsConfig, Simulator, Via};

use crate::support::{scratch, stand_in};

fn start(name: &str) -> Simulator {
    let events = scratch(name).join("e.txt");
    Simulator::start(&Config {
        executable: stand_in(),
        events,
        speed: 0.0,
        setup: vec!["$341=0".to_owned()],
        probe_rules: None,
        macros: None,
        program: None,
    })
    .unwrap()
}

fn loopback_ports() -> Ports {
    Ports::bind(&PortsConfig {
        tcp: Some("127.0.0.1:0".parse().unwrap()),
        pty: false,
    })
    .unwrap()
}

/// Polls the watch until `done` accepts the events so far or 10 s are over.
fn until(watch: &mut machsim_firmware_io::Watch, done: impl Fn(&[Event]) -> bool) -> Vec<Event> {
    let end = Instant::now() + Duration::from_secs(10);
    let mut all = Vec::new();
    while Instant::now() < end {
        all.extend(watch.poll());
        if done(&all) {
            return all;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    panic!("not seen in 10 s: {all:?}");
}

fn read_until(stream: &mut TcpStream, text: &str) -> String {
    stream
        .set_read_timeout(Some(Duration::from_secs(10)))
        .unwrap();
    let mut seen = String::new();
    let mut byte = [0_u8; 1];
    while !seen.ends_with(text) {
        assert_eq!(stream.read(&mut byte).unwrap(), 1, "closed after {seen:?}");
        seen.push(char::from(byte[0]));
    }
    seen
}

#[test]
fn c6_c7_the_watch_numbers_lines_and_realtime_bytes_and_names_the_failed_answer() {
    // SAFETY-free: the variable is read by the stand-in, which is a child of this process.
    let simulator = start("w-lines");
    let ports = loopback_ports();
    ports.attach(&simulator);
    let mut watch = simulator.watch();
    let mut sender = TcpStream::connect(ports.tcp().unwrap()).unwrap();
    let events = until(&mut watch, |events| {
        events.iter().any(|e| matches!(e, Event::Connected(_)))
    });
    let Some(Event::Connected(who)) = events.first() else {
        panic!("{events:?}")
    };
    assert_eq!(who.via, Via::Tcp);
    assert_eq!(who.peer, sender.local_addr().unwrap().to_string());
    for text in ["G21\n", "?", "$$\n", "G0 X10\n", "~", "G91\n"] {
        sender.write_all(text.as_bytes()).unwrap();
        if text == "$$\n" {
            read_until(&mut sender, "ok\r\n");
        }
    }
    let seen = until(&mut watch, |events| {
        events
            .iter()
            .filter(|e| matches!(e, Event::Line { .. }))
            .count()
            == 5
    });
    let lines: Vec<(u32, String)> = seen
        .iter()
        .filter_map(|e| match e {
            Event::Line { n, text } => Some((*n, text.clone())),
            _ => None,
        })
        .collect();
    assert_eq!(
        lines,
        [
            (1, "G21".to_owned()),
            (2, "$$".to_owned()),
            (3, "G0 X10".to_owned()),
            (4, "~".to_owned()),
            (5, "G91".to_owned()),
        ]
    );
    drop(sender);
    let seen = until(&mut watch, |events| events.contains(&Event::Left));
    assert!(seen.contains(&Event::Left));
    assert!(watch.connected().is_none());
}

#[test]
fn c14_a_sender_that_comes_while_nothing_is_attached_hears_the_controller_is_off_and_the_port_stays()
 {
    let mut simulator = start("w-off");
    let ports = loopback_ports();
    let address = ports.tcp().unwrap();
    ports.attach(&simulator);
    let mut sender = TcpStream::connect(address).unwrap();
    sender.write_all(b"$I\n").unwrap();
    read_until(&mut sender, "ok\r\n");
    ports.detach();
    // The connected sender is closed by the power off.
    let mut rest = Vec::new();
    sender
        .set_read_timeout(Some(Duration::from_secs(5)))
        .unwrap();
    assert!(
        sender.read_to_end(&mut rest).is_ok(),
        "the connection is closed"
    );
    simulator.stop(Duration::from_secs(5)).unwrap();
    drop(simulator);
    let mut late = TcpStream::connect(address).unwrap();
    late.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
    let mut text = String::new();
    late.read_to_string(&mut text).unwrap();
    assert_eq!(text, machsim_firmware_io::OFF);
    // The same address serves the next firmware.
    let again = start("w-off2");
    ports.attach(&again);
    let mut sender = TcpStream::connect(address).unwrap();
    sender.write_all(b"$I\n").unwrap();
    assert!(read_until(&mut sender, "ok\r\n").starts_with("[VER:"));
}

#[test]
fn c9_c11_the_watch_finds_a_tool_change_a_program_pause_and_a_feed_hold_without_the_sender_asking()
{
    let simulator = start("w-holds");
    let ports = loopback_ports();
    ports.attach(&simulator);
    let mut watch = simulator.watch();
    let mut sender = TcpStream::connect(ports.tcp().unwrap()).unwrap();
    sender.write_all(b"T2 M6\n").unwrap();
    let seen = until(&mut watch, |events| {
        events.iter().any(|e| matches!(e, Event::HoldStarted(_)))
    });
    let Some(Event::HoldStarted(info)) = seen.iter().find(|e| matches!(e, Event::HoldStarted(_)))
    else {
        panic!()
    };
    assert_eq!(
        (info.kind, info.line, info.tool),
        (machsim_firmware_io::HoldKind::ToolChange, 1, Some(2))
    );
    sender.write_all(b"~").unwrap();
    until(&mut watch, |events| events.contains(&Event::HoldEnded));
    sender.write_all(b"M0\n").unwrap();
    let seen = until(&mut watch, |events| {
        events.iter().any(|e| matches!(e, Event::HoldStarted(_)))
    });
    let Some(Event::HoldStarted(info)) = seen.iter().find(|e| matches!(e, Event::HoldStarted(_)))
    else {
        panic!()
    };
    assert_eq!(
        (info.kind, info.line),
        (machsim_firmware_io::HoldKind::ProgramPause, 3)
    );
    sender.write_all(b"~").unwrap();
    until(&mut watch, |events| events.contains(&Event::HoldEnded));
    sender.write_all(b"!").unwrap();
    let seen = until(&mut watch, |events| {
        events.iter().any(|e| matches!(e, Event::HoldStarted(_)))
    });
    let Some(Event::HoldStarted(info)) = seen.iter().find(|e| matches!(e, Event::HoldStarted(_)))
    else {
        panic!()
    };
    assert_eq!(info.kind, machsim_firmware_io::HoldKind::FeedHold);
}

#[test]
fn c6_c14_a_pty_sender_is_connected_from_its_first_byte_until_it_closes_and_hears_the_off_line() {
    use std::fs::OpenOptions;
    use std::io::BufRead;
    let simulator = start("w-pty");
    let ports = Ports::bind(&PortsConfig {
        tcp: None,
        pty: true,
    })
    .unwrap();
    ports.attach(&simulator);
    let mut watch = simulator.watch();
    let device = ports.pty().unwrap();
    let mut port = OpenOptions::new()
        .read(true)
        .write(true)
        .open(&device)
        .unwrap();
    assert!(
        watch.connected().is_none(),
        "not connected before the first byte"
    );
    port.write_all(b"$I\n").unwrap();
    let seen = until(&mut watch, |events| {
        events.iter().any(|e| matches!(e, Event::Connected(_)))
    });
    let Some(Event::Connected(who)) = seen.first() else {
        panic!("{seen:?}")
    };
    assert_eq!(
        (who.via, who.peer.as_str()),
        (Via::Pty, device.to_str().unwrap())
    );
    let mut reader = std::io::BufReader::new(port.try_clone().unwrap());
    let mut line = String::new();
    reader.read_line(&mut line).unwrap();
    assert!(line.starts_with("[VER:"), "{line:?}");
    drop((reader, port));
    until(&mut watch, |events| events.contains(&Event::Left));
    // Power off: the device answers the controller-is-off line to the next opener.
    ports.detach();
    let mut port = OpenOptions::new()
        .read(true)
        .write(true)
        .open(&device)
        .unwrap();
    port.write_all(b"$I\n").unwrap();
    let mut reader = std::io::BufReader::new(port);
    let mut line = String::new();
    reader.read_line(&mut line).unwrap();
    assert_eq!(line, machsim_firmware_io::OFF);
}
