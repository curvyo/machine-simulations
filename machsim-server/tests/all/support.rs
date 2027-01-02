//! A server process, a socket client, and the fixtures.

use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use machsim_core::stream::{
    ClientMessage, ServerMessage, SpeedFactor, decode_server, encode_client,
};
use machsim_core::{ClockRate, Machine, Run, parse_events};

pub fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("..")
}

pub fn fixture(name: &str) -> PathBuf {
    root().join("tests/fixtures").join(name)
}

pub fn stand_in() -> PathBuf {
    root().join("tests/stand-in/grblhal_stand_in.py")
}

/// An empty directory below the target directory, named for the test. The socket `s.sock` inside it must fit the 107
/// bytes of a Unix socket path on the CI runner (checkout `/home/runner/work/machine-simulations/machine-simulations`),
/// whose paths are longer than a developer's, so the name is at most 27 bytes.
pub fn scratch(name: &str) -> PathBuf {
    assert!(
        name.len() <= 27,
        "scratch name {name:?} is too long: the socket path would exceed 107 bytes on the CI runner"
    );
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("srv-{name}"));
    drop(std::fs::remove_dir_all(&dir));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// The core's own answer for a fixture, to compare the stream with.
pub fn run(name: &str) -> Run {
    let path = fixture(name);
    let text = if path.extension().is_some_and(|e| e == "gz") {
        let mut text = String::new();
        std::io::Read::read_to_string(
            &mut flate2::read::GzDecoder::new(std::fs::File::open(path).unwrap()),
            &mut text,
        )
        .unwrap();
        text
    } else {
        std::fs::read_to_string(path).unwrap()
    };
    Run::new(
        Machine::generic_3axis(),
        parse_events(&text, ClockRate::GRBLHAL_SIM).unwrap(),
    )
    .unwrap()
}

/// A running `machsim-server`; killed when dropped.
pub struct Server {
    pub child: Child,
    pub socket: PathBuf,
}

impl Server {
    pub fn start(dir: &Path, args: &[&str]) -> Server {
        let socket = dir.join("s.sock");
        let child = Command::new(env!("CARGO_BIN_EXE_machsim-server"))
            .args(args)
            .arg("--socket")
            .arg(&socket)
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        Server { child, socket }
    }

    /// A server of the sender source (spec 2vw2) on the stand-in with strict feed handling, its standard output piped for
    /// [`Server::stdout_line`].
    pub fn sender(dir: &Path, args: &[&str]) -> Server {
        Server::sender_on(dir, args, &stand_in())
    }

    /// [`Server::sender`] on the firmware `firmware` (a built simulator for the nightly tests).
    pub fn sender_on(dir: &Path, args: &[&str], firmware: &Path) -> Server {
        let socket = dir.join("s.sock");
        let child = Command::new(env!("CARGO_BIN_EXE_machsim-server"))
            .arg("--live")
            .args(args)
            .arg("--firmware")
            .arg(firmware)
            .arg("--socket")
            .arg(&socket)
            .env("STAND_IN_STRICT_FEED", "1")
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        Server { child, socket }
    }

    /// The next line the server wrote to its standard output (needs [`Server::sender`]).
    pub fn stdout_line(&mut self) -> String {
        let stdout = self.child.stdout.as_mut().unwrap();
        let mut line = Vec::new();
        let mut byte = [0_u8; 1];
        while std::io::Read::read(stdout, &mut byte).unwrap() == 1 && byte[0] != b'\n' {
            line.push(byte[0]);
        }
        String::from_utf8(line).unwrap()
    }

    pub fn recorded(dir: &Path, fixture_name: &str) -> Server {
        let path = fixture(fixture_name);
        Server::start(dir, &["--events", path.to_str().unwrap()])
    }

    pub fn live(dir: &Path, gcode: &str, firmware: &Path) -> Server {
        let gcode = fixture(gcode);
        Server::start(
            dir,
            &[
                "--live",
                "--gcode",
                gcode.to_str().unwrap(),
                "--firmware",
                firmware.to_str().unwrap(),
            ],
        )
    }

    /// Connects, retrying until the server listens.
    pub fn connect(&mut self) -> Client {
        let end = Instant::now() + Duration::from_secs(30);
        loop {
            if let Ok(stream) = UnixStream::connect(&self.socket) {
                return Client::new(stream);
            }
            if self.child.try_wait().unwrap().is_some() {
                let mut stderr = String::new();
                std::io::Read::read_to_string(self.child.stderr.as_mut().unwrap(), &mut stderr)
                    .unwrap();
                panic!("the server exited early: {stderr}");
            }
            assert!(Instant::now() < end, "the server never listened");
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    /// Connects after a client has left, and returns the new connection with its first message. The server ends the old
    /// session when it notices the leaving and answers `Error busy` until then (its one-client rule), so that answer is
    /// waited out here (#74 and the CI run of pull request 100: a reconnect right after `drop` saw `busy`).
    pub fn connect_after_leaving(&mut self) -> (Client, ServerMessage) {
        let end = Instant::now() + Duration::from_secs(30);
        loop {
            let mut client = self.connect();
            let first = client.read();
            let busy = matches!(
                &first,
                ServerMessage::Error { code, .. } if *code == machsim_core::stream::ErrorCode::Busy
            );
            if !busy {
                return (client, first);
            }
            assert!(Instant::now() < end, "the server stayed busy");
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    /// Starts the run of a live server with a client that then leaves: the run goes on without it.
    pub fn start_run(&mut self) {
        let mut client = self.connect();
        assert!(matches!(client.read(), ServerMessage::Hello { .. }));
        client.send(&ClientMessage::Start);
        loop {
            if let ServerMessage::LiveState { state, .. } = client.read() {
                assert_eq!(state, machsim_core::stream::LiveState::Running);
                return;
            }
        }
    }

    pub fn wait(&mut self, seconds: u64) -> (std::process::ExitStatus, String) {
        let end = Instant::now() + Duration::from_secs(seconds);
        let status = loop {
            if let Some(status) = self.child.try_wait().unwrap() {
                break status;
            }
            assert!(Instant::now() < end, "the server did not exit");
            std::thread::sleep(Duration::from_millis(20));
        };
        let mut stderr = String::new();
        std::io::Read::read_to_string(self.child.stderr.as_mut().unwrap(), &mut stderr).unwrap();
        (status, stderr)
    }

    pub fn signal(&self, name: &str) {
        let status = Command::new("kill")
            .arg(format!("-{name}"))
            .arg(self.child.id().to_string())
            .status()
            .unwrap();
        assert!(status.success());
    }

    /// User plus system CPU seconds of the server process so far (Linux, 100 ticks per second).
    pub fn cpu_seconds(&self) -> f64 {
        let stat = std::fs::read_to_string(format!("/proc/{}/stat", self.child.id())).unwrap();
        let fields: Vec<&str> = stat
            .rsplit(')')
            .next()
            .unwrap()
            .split_whitespace()
            .collect();
        // After the command name: state is field 3, utime 14, stime 15 (1-based), so indexes 11 and 12 here.
        let ticks: u64 = fields[11].parse::<u64>().unwrap() + fields[12].parse::<u64>().unwrap();
        ticks as f64 / 100.0
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        stop_child(&mut self.child);
    }
}

/// SIGTERM, so that the server stops its firmware child, then SIGKILL after 10 s for it and everything it
/// started; always reaped.
pub fn stop_child(child: &mut Child) {
    crate::reap::stop_tree(child, Duration::from_secs(10));
}

/// A client of the stream.
pub struct Client {
    writer: UnixStream,
    reader: BufReader<UnixStream>,
    /// The `Catalog` follows every `Hello` (spec 95sn); the older tests do not look at it, so reading skips it.
    catalog: bool,
}

impl Client {
    fn new(stream: UnixStream) -> Client {
        stream
            .set_read_timeout(Some(Duration::from_secs(30)))
            .unwrap();
        Client {
            reader: BufReader::new(stream.try_clone().unwrap()),
            writer: stream,
            catalog: false,
        }
    }

    /// From now on `Catalog` messages are returned like any other.
    pub fn keep_catalog(&mut self) {
        self.catalog = true;
    }

    pub fn send(&mut self, message: &ClientMessage) {
        self.send_raw(&encode_client(message));
    }

    pub fn send_raw(&mut self, line: &str) {
        self.writer
            .write_all(format!("{line}\n").as_bytes())
            .unwrap();
    }

    /// The next message; `None` when the server closed the connection.
    pub fn try_read(&mut self) -> Option<ServerMessage> {
        loop {
            let mut line = String::new();
            if self.reader.read_line(&mut line).unwrap() == 0 {
                return None;
            }
            let message = decode_server(1, &line).unwrap().unwrap();
            if self.catalog || !matches!(message, ServerMessage::Catalog { .. }) {
                return Some(message);
            }
        }
    }

    pub fn read(&mut self) -> ServerMessage {
        self.try_read().expect("the server closed the connection")
    }

    /// The next message within `wait`, or `None`.
    pub fn read_within(&mut self, wait: Duration) -> Option<ServerMessage> {
        self.reader.get_ref().set_read_timeout(Some(wait)).unwrap();
        let mut line = String::new();
        let result = self.reader.read_line(&mut line);
        self.reader
            .get_ref()
            .set_read_timeout(Some(Duration::from_secs(30)))
            .unwrap();
        match result {
            Ok(0) | Err(_) => None,
            Ok(_) => match decode_server(1, &line).unwrap().unwrap() {
                ServerMessage::Catalog { .. } if !self.catalog => self.read_within(wait),
                message => Some(message),
            },
        }
    }

    /// Reads up to and including the next `Ended`.
    pub fn until_ended(&mut self) -> Vec<ServerMessage> {
        let mut out = Vec::new();
        loop {
            let message = self.read();
            let done = matches!(message, ServerMessage::Ended { .. });
            out.push(message);
            if done {
                return out;
            }
        }
    }

    pub fn max_and_play(&mut self) {
        self.send(&ClientMessage::Speed {
            factor: SpeedFactor::Max,
        });
        self.send(&ClientMessage::Play);
    }
}

pub fn positions(messages: &[ServerMessage]) -> Vec<(u64, [f64; 3])> {
    messages
        .iter()
        .filter_map(|message| match message {
            ServerMessage::Position { at_ns, x, y, z } => Some((at_ns.0, [x.0, y.0, z.0])),
            _ => None,
        })
        .collect()
}

/// Lays the `atc-router` of spec ed3f (a magazine with an 8 s change time and no macro, `tests/fixtures/config-ed3f`) over the
/// `config` folder `config`: spec zr2q part B changed the shipped one.
pub fn overlay_ed3f_atc(config: &Path) {
    std::fs::copy(
        root().join("tests/fixtures/config-ed3f/machines/atc-router.toml"),
        config.join("machines/atc-router.toml"),
    )
    .unwrap();
}

/// A copy of `config/` below the scratch folder `name` with the ed3f `atc-router` laid over it; returns the copy.
pub fn config_with_ed3f_atc(name: &str) -> PathBuf {
    fn copy_dir(from: &Path, to: &Path) {
        std::fs::create_dir_all(to).unwrap();
        for entry in std::fs::read_dir(from).unwrap() {
            let path = entry.unwrap().path();
            let target = to.join(path.file_name().unwrap());
            if path.is_dir() {
                copy_dir(&path, &target);
            } else {
                std::fs::copy(&path, &target).unwrap();
            }
        }
    }
    let config = scratch(name).join("config");
    copy_dir(&root().join("config"), &config);
    overlay_ed3f_atc(&config);
    config
}
