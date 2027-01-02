//! Starts one tapped simulator process in a fresh directory and sends it the setup lines.

use std::io::{BufRead, BufReader, Write};
use std::net::TcpStream;
use std::path::Path;
use std::process::{ChildStdin, Command, Stdio};
use std::time::Duration;

use crate::Error;
use crate::process::{Config, Process, fresh_dir, reserve_port};
use crate::sender::program_block;

const SETUP_TIMEOUT: Duration = Duration::from_secs(30);

/// Whether the file no longer starts with `block`.
fn block_overwritten(events: &Path, block: &str) -> bool {
    use std::io::Read;
    let mut start = vec![0; block.len()];
    let read = std::fs::File::open(events).and_then(|mut file| file.read_exact(&mut start));
    read.is_err() || start != block.as_bytes()
}

/// Whether the inputs file of `config` has fault points: its simulator takes commands on stdin (spec kthx part D).
fn has_command_pipe(config: &Config) -> bool {
    config
        .probe_rules
        .as_deref()
        .is_some_and(machsim_core::points::has_command_pipe)
}

/// Starts the simulator process of `config` in a fresh directory, with its event file started, connects to it and sends
/// the setup lines. The command pipe is returned when the inputs file has fault points.
pub(crate) fn launch(config: &Config) -> Result<(Process, TcpStream, Option<ChildStdin>), Error> {
    if !config.executable.is_file() {
        return Err(Error::FirmwareMissing(config.executable.clone()));
    }
    let block = config
        .program
        .as_deref()
        .map_or_else(String::new, program_block);
    std::fs::write(&config.events, &block).map_err(Error::io("start the event file"))?;
    let workdir = fresh_dir()?;
    let reserved = reserve_port(0)?;
    let port = reserved.port();
    let mut command = Command::new(&config.executable);
    command.args([
        "-n",
        "-t",
        &config.speed.to_string(),
        "-p",
        &port.to_string(),
        "-E",
    ]);
    command.arg(&config.events);
    if let Some(rules) = &config.probe_rules {
        let file = workdir.join("probe.rules");
        if let Err(source) = std::fs::write(&file, rules) {
            drop(std::fs::remove_dir_all(&workdir));
            return Err(Error::Io {
                what: "write the probe rules",
                source,
            });
        }
        command.arg("-P").arg(file);
    }
    if let Some(source) = &config.macros {
        match crate::macros::copy_into(source, &workdir) {
            Ok(mounted) => command.arg("-d").arg(mounted),
            Err(error) => {
                drop(std::fs::remove_dir_all(&workdir));
                return Err(error);
            }
        };
    }
    let piped = has_command_pipe(config);
    let child = command
        .current_dir(&workdir)
        .stdin(if piped { Stdio::piped() } else { Stdio::null() })
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn();
    let mut child = match child {
        Ok(child) => child,
        Err(source) => {
            drop(std::fs::remove_dir_all(&workdir));
            return Err(Error::Io {
                what: "start firmware",
                source,
            });
        }
    };
    let commands = child.stdin.take();
    let mut process = Process {
        child,
        workdir,
        own_group: false,
    };
    let mut upstream = process.connect(port)?;
    // The firmware listens now, and the connection is its: nobody can have taken the port meanwhile.
    drop(reserved);
    // The firmware opens the event file before it listens: by now it has either appended or truncated.
    if block_overwritten(&config.events, &block) {
        return Err(Error::StaleFirmware(config.executable.clone()));
    }
    send_setup(&mut upstream, &config.setup)?;
    Ok((process, upstream, commands))
}

/// Synchronises with the firmware, then sends each setup line and reads until it answers `ok`.
///
/// A freshly started simulator may print a stray `error:7` (no settings stored yet) before it has seen any input; an
/// empty line, which the firmware answers with `ok`, separates that from the replies that matter.
pub(crate) fn send_setup(stream: &mut TcpStream, lines: &[String]) -> Result<(), Error> {
    stream
        .set_read_timeout(Some(SETUP_TIMEOUT))
        .map_err(Error::io("set read timeout"))?;
    let mut reader = BufReader::new(stream.try_clone().map_err(Error::io("clone connection"))?);
    stream
        .write_all(b"\n")
        .map_err(Error::io("send first line"))?;
    loop {
        let mut reply = String::new();
        if reader
            .read_line(&mut reply)
            .map_err(Error::io("read first reply"))?
            == 0
        {
            return Err(Error::NotReady);
        }
        if reply.trim() == "ok" {
            break;
        }
    }
    for line in lines {
        stream
            .write_all(format!("{line}\n").as_bytes())
            .map_err(Error::io("send setup line"))?;
        loop {
            let mut reply = String::new();
            if reader
                .read_line(&mut reply)
                .map_err(Error::io("read setup reply"))?
                == 0
            {
                return Err(Error::NotReady);
            }
            let reply = reply.trim();
            if reply == "ok" {
                break;
            }
            if reply.starts_with("error") {
                return Err(Error::SetupRejected {
                    line: line.clone(),
                    reply: reply.to_owned(),
                });
            }
        }
    }
    stream
        .set_read_timeout(None)
        .map_err(Error::io("set read timeout"))
}
