//! A `linuxcncrsh` session: commands out, replies in.

use std::io::{BufRead, BufReader, Write};
use std::net::{Ipv4Addr, TcpStream};
use std::time::{Duration, Instant};

use crate::Error;

pub(super) struct Rsh {
    stream: TcpStream,
    reader: BufReader<TcpStream>,
    partial: String,
}

impl Rsh {
    pub(super) fn connect(port: u16) -> Result<Rsh, Error> {
        let stream = TcpStream::connect((Ipv4Addr::LOCALHOST, port))
            .map_err(Error::io("connect to linuxcncrsh"))?;
        stream
            .set_read_timeout(Some(Duration::from_millis(200)))
            .map_err(Error::io("set the read timeout"))?;
        let reader = BufReader::new(
            stream
                .try_clone()
                .map_err(Error::io("clone the connection"))?,
        );
        Ok(Rsh {
            stream,
            reader,
            partial: String::new(),
        })
    }

    /// The next complete line, or `None` after the read timeout (a partial line stays for the next call).
    fn line(&mut self) -> Option<String> {
        match self.reader.read_line(&mut self.partial) {
            Ok(n) if n > 0 && self.partial.ends_with('\n') => {
                Some(std::mem::take(&mut self.partial))
            }
            _ => None,
        }
    }

    /// Sends a command and returns what the server says within a short moment; a `NAK` is an error.
    pub(super) fn command(&mut self, line: &str) -> Result<String, Error> {
        self.stream
            .write_all(format!("{line}\r\n").as_bytes())
            .map_err(Error::io("send to linuxcncrsh"))?;
        let mut reply = String::new();
        let end = Instant::now() + Duration::from_millis(250);
        while Instant::now() < end {
            if let Some(text) = self.line() {
                reply.push_str(&text);
            }
        }
        if reply.contains("NAK") {
            return Err(Error::LinuxCnc(format!(
                "`{line}` was refused: {}",
                reply.trim()
            )));
        }
        Ok(reply)
    }

    /// Sends a `get` command and returns the line that starts with the upper-case name.
    pub(super) fn query(&mut self, line: &str) -> Result<String, Error> {
        let name = line.rsplit(' ').next().unwrap_or(line).to_uppercase();
        self.stream
            .write_all(format!("{line}\r\n").as_bytes())
            .map_err(Error::io("send to linuxcncrsh"))?;
        let end = Instant::now() + Duration::from_secs(5);
        while Instant::now() < end {
            if let Some(text) = self.line()
                && text.trim_start().starts_with(&name)
            {
                return Ok(text.trim().to_owned());
            }
        }
        Err(Error::LinuxCnc(format!("no answer to `{line}`")))
    }
}
