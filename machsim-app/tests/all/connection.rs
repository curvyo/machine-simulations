//! Criterion 25: waiting, connecting, disconnecting, the unsupported format, over a real socket.

use std::io::Write;
use std::os::unix::net::UnixListener;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use machsim_app::model::{Connection, Sim, Trail};
use machsim_app::net::{self, Link, NetConfig, NetEvent};
use machsim_core::stream::{
    ClientMessage, Control, MachineInfo, ServerMessage, Source, encode_client, encode_server,
};
use machsim_core::{Mm, Ns};

use crate::support::position;

fn scratch(name: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("app-{name}"));
    drop(std::fs::remove_dir_all(&dir));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn link(socket: &Path) -> Link {
    net::spawn(NetConfig {
        socket: socket.to_path_buf(),
        retry: Duration::from_millis(50),
    })
}

fn next(link: &Link, within: Duration) -> Option<NetEvent> {
    link.events.recv_timeout(within).ok()
}

/// The next event that is not a `Waiting` retry.
fn next_real(link: &Link) -> NetEvent {
    let end = Instant::now() + Duration::from_secs(10);
    while Instant::now() < end {
        match next(link, Duration::from_millis(200)) {
            Some(NetEvent::Waiting) | None => {}
            Some(event) => return event,
        }
    }
    panic!("no event");
}

fn send(stream: &mut std::os::unix::net::UnixStream, message: &ServerMessage) {
    stream
        .write_all(format!("{}\n", encode_server(message)).as_bytes())
        .unwrap();
}

fn hello(version: u32) -> ServerMessage {
    ServerMessage::Hello {
        machine_facts: None,
        sender: None,
        run: None,
        controllers: Vec::new(),
        programs: machsim_core::stream::Programs::default(),
        job: machsim_core::job::JobInfo::default(),
        live: None,
        format_version: version,
        source: Source::Recorded,
        machine: MachineInfo {
            kind: machsim_core::MachineKind::Mill,
            laser: None,
            phantom_z: false,
            table: machsim_core::Machine::generic_3axis().table(),
            switches: Vec::new(),
            name: "m".to_owned(),
            axes: Vec::new(),
        },
        duration_ns: Some(Ns(1)),
        controls: vec![Control::Play],
        stock: None,
        tools: Vec::new(),
        config: machsim_core::stream::ConfigNames::default(),
        available: machsim_core::stream::Available::default(),
        changer: machsim_core::stream::ChangerInfo::from(&machsim_core::changer::Changer::default()),
        material: None,
        warnings: Vec::new(),
        probes: machsim_core::probe::Probes::default(),
        program: None,
        sheet: None,
        library: None,
        machine_tools: None,
    }
}

#[test]
fn c25_without_a_server_the_link_waits_and_retries_about_once_per_interval() {
    let socket = scratch("wait").join("s.sock");
    let link = link(&socket);
    let start = Instant::now();
    let mut waits = 0;
    while start.elapsed() < Duration::from_millis(600) {
        if let Some(NetEvent::Waiting) = next(&link, Duration::from_millis(100)) {
            waits += 1;
        }
    }
    assert!(
        (8..=13).contains(&waits),
        "{waits} retries in 600 ms at 50 ms"
    );
}

#[test]
fn c25_it_connects_when_the_server_appears_and_reports_its_end() {
    let dir = scratch("connect");
    let socket = dir.join("s.sock");
    let link = link(&socket);
    assert_eq!(next(&link, Duration::from_secs(5)), Some(NetEvent::Waiting));
    let listener = UnixListener::bind(&socket).unwrap();
    assert_eq!(next_real(&link), NetEvent::Connected);
    let (mut server, _) = listener.accept().unwrap();
    send(&mut server, &hello(18));
    send(&mut server, &position(1, 1.0, 2.0, 3.0));
    assert!(matches!(
        next_real(&link),
        NetEvent::Message(ServerMessage::Hello { .. })
    ));
    assert_eq!(
        next_real(&link),
        NetEvent::Message(position(1, 1.0, 2.0, 3.0))
    );
    // A control goes the other way.
    link.controls.send(ClientMessage::Play).unwrap();
    let mut line = String::new();
    std::io::BufRead::read_line(&mut std::io::BufReader::new(&server), &mut line).unwrap();
    assert_eq!(line.trim(), encode_client(&ClientMessage::Play));
    drop(server);
    assert_eq!(next_real(&link), NetEvent::Closed);
    // The server comes back: a new connection.
    drop(listener);
    std::fs::remove_file(&socket).unwrap();
    let listener = UnixListener::bind(&socket).unwrap();
    assert_eq!(next_real(&link), NetEvent::Connected);
    drop(listener);
}

#[test]
fn c25_another_format_version_stops_the_link_and_nothing_is_interpreted() {
    let dir = scratch("version");
    let socket = dir.join("s.sock");
    let listener = UnixListener::bind(&socket).unwrap();
    let link = link(&socket);
    assert_eq!(next_real(&link), NetEvent::Connected);
    let (mut server, _) = listener.accept().unwrap();
    // Both lines go out in one write; the link may close before the second is read.
    let both = format!(
        "{}\n{}\n",
        encode_server(&hello(17)),
        encode_server(&position(1, 1.0, 1.0, 1.0))
    );
    server.write_all(both.as_bytes()).unwrap();
    assert_eq!(
        next_real(&link),
        NetEvent::Unsupported {
            found: 17,
            supported: 18
        }
    );
    assert!(next(&link, Duration::from_millis(400)).is_none_or(|e| e == NetEvent::Waiting));
}

#[test]
fn c25_the_folded_state_keeps_the_scene_when_disconnected_and_clears_the_trail_on_reconnect() {
    let mut sim = Sim::new(PathBuf::from("/x"));
    let mut trail = Trail::default();
    sim.apply(NetEvent::Connected, &mut trail);
    sim.apply(NetEvent::Message(hello(3)), &mut trail);
    sim.apply(NetEvent::Message(position(1, 1.0, 0.0, 0.0)), &mut trail);
    sim.apply(NetEvent::Message(position(2, 2.0, 0.0, 0.0)), &mut trail);
    sim.apply(NetEvent::Closed, &mut trail);
    assert_eq!(sim.connection, Connection::Disconnected);
    assert_eq!(trail.len(), 2, "the last scene is kept");
    assert_eq!(sim.position.x, 2.0);
    sim.apply(NetEvent::Waiting, &mut trail);
    assert_eq!(trail.len(), 2);
    sim.apply(NetEvent::Connected, &mut trail);
    assert!(trail.is_empty(), "reconnecting clears the trail");
    // An error message is shown, and its closing of the stream is a disconnect.
    sim.apply(
        NetEvent::Message(ServerMessage::Error {
            code: machsim_core::stream::ErrorCode::Busy,
            text: "another client is connected".to_owned(),
        }),
        &mut trail,
    );
    assert_eq!(sim.error.as_deref(), Some("another client is connected"));
    sim.apply(NetEvent::Closed, &mut trail);
    assert_eq!(sim.connection, Connection::Disconnected);
    // After an unsupported format nothing is interpreted.
    sim.apply(
        NetEvent::Unsupported {
            found: 2,
            supported: 1,
        },
        &mut trail,
    );
    sim.apply(NetEvent::Message(position(3, 9.0, 9.0, 9.0)), &mut trail);
    sim.apply(NetEvent::Connected, &mut trail);
    assert_eq!(sim.position.x, 2.0);
    assert_eq!(
        sim.connection,
        Connection::Unsupported {
            found: 2,
            supported: 1
        }
    );
    let _ = Mm(0.0);
}
