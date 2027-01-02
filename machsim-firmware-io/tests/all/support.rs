//! A scratch directory, a sender that speaks like a G-code sender, and the stand-in's path.

use std::io::{BufRead, BufReader, Write};
use std::net::{SocketAddr, TcpStream};
use std::path::{Path, PathBuf};
use std::time::Duration;

use machsim_core::{ClockRate, FirmwareEvent, Machine, Mm, Run, parse_events};
use machsim_firmware_io::{Config, Simulator};

pub fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("..")
}

pub fn stand_in() -> PathBuf {
    root().join("tests/stand-in/grblhal_stand_in.py")
}

pub fn g2core_stand_in() -> PathBuf {
    root().join("tests/stand-in/g2core_stand_in.py")
}

/// The text of a gzip file in `tests/fixtures/`.
/// The simulator built from the pinned commit without the event tap, when the machine has one: `MACHSIM_UNPATCHED_SIM`, else
/// `firmware/grblhal-sim-unpatched/build/grblHAL_sim` (gitignored: a copy of the checkout reset to the pinned commit and built
/// as `scripts/build_grblhal.sh` builds).
pub fn unpatched_simulator() -> Option<PathBuf> {
    let default = root().join("firmware/grblhal-sim-unpatched/build/grblHAL_sim");
    std::env::var_os("MACHSIM_UNPATCHED_SIM")
        .map(PathBuf::from)
        .or_else(|| default.exists().then_some(default))
}

pub fn gunzip(name: &str) -> String {
    use std::io::Read;
    let bytes = std::fs::read(root().join("tests/fixtures").join(name)).unwrap();
    let mut text = String::new();
    flate2::read::GzDecoder::new(bytes.as_slice())
        .read_to_string(&mut text)
        .unwrap();
    text
}

pub fn fluidnc_stand_in() -> PathBuf {
    root().join("tests/stand-in/fluidnc_stand_in.py")
}

/// An empty directory below the target directory, named for the test.
pub fn scratch(name: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("fio-{name}"));
    drop(std::fs::remove_dir_all(&dir));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

pub fn config(executable: PathBuf, events: &Path) -> Config {
    Config {
        executable,
        events: events.to_path_buf(),
        speed: 0.0,
        setup: vec!["$341=0".to_owned()],
        probe_rules: None,
        macros: None,
        program: None,
    }
}

pub fn start_stand_in(name: &str) -> (Simulator, PathBuf) {
    let events = scratch(name).join("events.txt");
    let simulator = Simulator::start(&config(stand_in(), &events)).unwrap();
    (simulator, events)
}

/// A G-code sender: one line at a time, waiting for `ok`.
pub struct Sender {
    writer: TcpStream,
    reader: BufReader<TcpStream>,
}

impl Sender {
    pub fn connect(address: SocketAddr) -> Sender {
        let writer = TcpStream::connect(address).unwrap();
        writer
            .set_read_timeout(Some(Duration::from_secs(10)))
            .unwrap();
        let reader = BufReader::new(writer.try_clone().unwrap());
        Sender { writer, reader }
    }

    pub fn raw(&mut self, bytes: &[u8]) {
        self.writer.write_all(bytes).unwrap();
    }

    pub fn read_line(&mut self) -> String {
        let mut line = String::new();
        self.reader.read_line(&mut line).unwrap();
        line
    }

    /// Sends a line and returns everything the firmware said up to and including `ok`.
    pub fn line(&mut self, text: &str) -> Vec<String> {
        self.raw(format!("{text}\n").as_bytes());
        let mut reply = Vec::new();
        loop {
            let line = self.read_line();
            assert!(
                !line.is_empty(),
                "connection closed after `{text}`: {reply:?}"
            );
            let done = line.starts_with("ok") || line.starts_with("error");
            reply.push(line);
            if done {
                return reply;
            }
        }
    }

    pub fn status(&mut self) -> String {
        self.raw(b"?");
        loop {
            let line = self.read_line();
            if line.starts_with('<') {
                return line;
            }
        }
    }

    /// Sends a program with the `ok` handshake and `~` whenever the state is `Tool`.
    pub fn program(&mut self, text: &str) {
        for line in text.lines() {
            let reply = self.line(line);
            assert!(
                reply.last().unwrap().starts_with("ok"),
                "`{line}` -> {reply:?}"
            );
            if line.contains("M6") {
                while !self.status().starts_with("<Tool") {}
                self.raw(b"~");
            }
        }
    }
}

/// The event file's final position (mm) and its parsed events.
pub fn final_position(events_text: &str) -> Vec<Mm> {
    let events = parse_events(events_text, ClockRate::GRBLHAL_SIM).unwrap();
    Run::new(Machine::generic_3axis(), events)
        .unwrap()
        .final_state()
        .unwrap()
        .position()
}

pub fn steps(events_text: &str) -> usize {
    parse_events(events_text, ClockRate::GRBLHAL_SIM)
        .unwrap()
        .iter()
        .filter(|e| matches!(e, FirmwareEvent::Step { .. }))
        .count()
}

pub fn near(actual: &[Mm], expected: [f64; 3]) {
    for (a, e) in actual.iter().zip(expected) {
        assert!((a.0 - e).abs() <= 0.004, "{actual:?} vs {expected:?}");
    }
}
