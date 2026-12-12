//! Sends a G-code program to the firmware line by line, numbering every line with its physical line number (spec 8s5x).

use std::io::{BufRead, BufReader, Write};
use std::net::{SocketAddr, TcpStream};
use std::thread;
use std::time::{Duration, Instant};

use crate::Error;

/// The longest program line, in bytes: the firmware's line buffer is 256 bytes, and `N` plus eight digits plus a space
/// take the rest.
pub const MAX_LINE_BYTES: usize = 240;
/// The most lines of a program.
pub const MAX_LINES: usize = 100_000;

const TOOL_WAIT: Duration = Duration::from_secs(60);
const REPLY_WAIT: Duration = Duration::from_secs(300);

/// What goes to the firmware for each physical line of `program`: `Some("N<line> <text>")`, or `None` for a blank line
/// (not sent, but counted). A `N` word at the start of a line is replaced; a line that starts with `$` is a setting
/// and goes as it is.
///
/// # Errors
/// [`Error::ProgramTooLong`] over 100 000 lines, [`Error::LineTooLong`] for the first line over 240 bytes, and
/// [`Error::LineBreak`] for a line with a lone carriage return (the firmware would take it for two lines).
pub fn number_lines(program: &str) -> Result<Vec<Option<String>>, Error> {
    let count = program.lines().count();
    if count > MAX_LINES {
        return Err(Error::ProgramTooLong { lines: count });
    }
    program
        .lines()
        .enumerate()
        .map(|(index, text)| {
            let line = index + 1;
            if text.len() > MAX_LINE_BYTES {
                return Err(Error::LineTooLong {
                    line,
                    bytes: text.len(),
                });
            }
            if text.contains('\r') {
                return Err(Error::LineBreak { line });
            }
            let code = without_line_number(text.trim());
            Ok(if code.is_empty() {
                None
            } else if code.starts_with('$') {
                Some(code.to_owned())
            } else {
                Some(format!("N{line} {code}"))
            })
        })
        .collect()
}

/// `text` without a leading `N<digits>` word and the blanks after it.
fn without_line_number(text: &str) -> &str {
    let Some(rest) = text.strip_prefix(['N', 'n']) else {
        return text;
    };
    let rest = rest.trim_start();
    let digits = rest.chars().take_while(char::is_ascii_digit).count();
    if digits == 0 {
        return text;
    }
    rest[digits..].trim_start()
}

/// Sends the program: waits for `ok` after each line, and presses `~` once the firmware waits for a tool change.
///
/// # Errors
/// The limits of [`number_lines`] (nothing is sent then), a connection that fails or closes, a line the firmware
/// rejects, or a tool change the firmware does not wait for.
pub fn send_program(address: SocketAddr, program: &str) -> Result<(), Error> {
    let numbered = number_lines(program)?;
    let stream = TcpStream::connect(address).map_err(Error::io("connect to the firmware"))?;
    stream
        .set_read_timeout(Some(REPLY_WAIT))
        .map_err(Error::io("set read timeout"))?;
    let mut writer = stream.try_clone().map_err(Error::io("clone connection"))?;
    let mut reader = BufReader::new(stream);
    for line in numbered.iter().flatten() {
        writer
            .write_all(format!("{line}\n").as_bytes())
            .map_err(Error::io("send a program line"))?;
        let reply = read_reply(&mut reader)?;
        if !reply.starts_with("ok") {
            return Err(Error::LineRejected {
                line: line.clone(),
                reply,
            });
        }
        if changes_tool(line) {
            wait_for_tool_change(&mut reader, &mut writer)?;
        }
    }
    Ok(())
}

fn wait_for_tool_change(reader: &mut impl BufRead, writer: &mut impl Write) -> Result<(), Error> {
    let end = Instant::now() + TOOL_WAIT;
    loop {
        writer
            .write_all(b"?")
            .map_err(Error::io("ask for the status"))?;
        if read_status(reader)?.starts_with("<Tool") {
            break;
        }
        if Instant::now() >= end {
            return Err(Error::ToolChangeNotWaiting);
        }
        thread::sleep(Duration::from_millis(20));
    }
    writer
        .write_all(b"~")
        .map_err(Error::io("send the tool change acknowledgement"))
}

/// Lines until `ok` or `error`; returns that line.
fn read_reply(reader: &mut impl BufRead) -> Result<String, Error> {
    loop {
        let line = read_line(reader)?;
        if line.starts_with("ok") || line.starts_with("error") {
            return Ok(line);
        }
    }
}

fn read_status(reader: &mut impl BufRead) -> Result<String, Error> {
    loop {
        let line = read_line(reader)?;
        if line.starts_with('<') {
            return Ok(line);
        }
    }
}

fn read_line(reader: &mut impl BufRead) -> Result<String, Error> {
    let mut line = String::new();
    let read = reader
        .read_line(&mut line)
        .map_err(Error::io("read from the firmware"))?;
    if read == 0 {
        return Err(Error::ConnectionClosed);
    }
    Ok(line.trim_end().to_owned())
}

/// A line with an `M6` word outside comments.
fn changes_tool(line: &str) -> bool {
    let mut code = String::new();
    let mut depth = 0_u32;
    for c in line.chars() {
        match c {
            '(' => depth += 1,
            ')' => depth = depth.saturating_sub(1),
            ';' if depth == 0 => break,
            _ if depth == 0 => code.push(c.to_ascii_uppercase()),
            _ => {}
        }
    }
    let code: Vec<char> = code.chars().filter(|c| !c.is_whitespace()).collect();
    code.windows(3)
        .any(|w| w[0] == 'M' && w[1] == '6' && !w[2].is_ascii_digit())
        || code.ends_with(&['M', '6'])
}

/// The `G` lines of the event file's program block: `0 G <n> <text>` for every physical line, blank ones included.
#[must_use]
pub fn program_block(program: &str) -> String {
    let mut block = String::new();
    for (index, text) in program.lines().enumerate() {
        block.push_str("0 G ");
        block.push_str(&(index + 1).to_string());
        block.push(' ');
        block.push_str(text);
        block.push('\n');
    }
    block
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_by_physical_line_and_drops_a_leading_n_word() {
        let lines = number_lines("G1 X10\n\nN500 G1 X0\n  n7G0 Z1\n$H\n(c)").unwrap();
        assert_eq!(
            lines,
            vec![
                Some("N1 G1 X10".to_owned()),
                None,
                Some("N3 G1 X0".to_owned()),
                Some("N4 G0 Z1".to_owned()),
                Some("$H".to_owned()),
                Some("N6 (c)".to_owned()),
            ]
        );
    }

    #[test]
    fn a_word_that_only_starts_with_n_is_kept() {
        assert_eq!(
            number_lines("NOP\nN G1").unwrap(),
            vec![Some("N1 NOP".to_owned()), Some("N2 N G1".to_owned())]
        );
    }

    #[test]
    fn limits_name_the_line_or_the_count() {
        let long = format!("G1 X1\n{}\n", "x".repeat(241));
        assert!(matches!(
            number_lines(&long),
            Err(Error::LineTooLong {
                line: 2,
                bytes: 241
            })
        ));
        assert_eq!(number_lines(&"x".repeat(240)).unwrap().len(), 1);
        let many = "G0\n".repeat(100_001);
        assert!(matches!(
            number_lines(&many),
            Err(Error::ProgramTooLong { lines: 100_001 })
        ));
        assert_eq!(
            number_lines(&"G0\n".repeat(100_000)).unwrap().len(),
            100_000
        );
    }

    #[test]
    fn the_program_block_counts_blank_lines() {
        assert_eq!(
            program_block("G90\n\nG1 X1  \n"),
            "0 G 1 G90\n0 G 2 \n0 G 3 G1 X1  \n"
        );
    }
}
