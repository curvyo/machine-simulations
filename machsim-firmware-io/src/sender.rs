//! Sends a G-code program to the firmware line by line, numbering every line with its physical line number (spec 8s5x).

use std::io::{self, BufRead, BufReader, Write};
use std::net::{SocketAddr, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::{Duration, Instant};

use crate::Error;
use crate::hold::{HoldGate, HoldInfo, HoldKind};

/// The longest program line, in bytes: the firmware's line buffer is 256 bytes, and `N` plus eight digits plus a space
/// take the rest.
pub const MAX_LINE_BYTES: usize = 240;
/// The most lines of a program.
pub const MAX_LINES: usize = 100_000;

/// The firmware's own tool-change acknowledgement (`CMD_TOOL_ACK`, `grbl.h:157`): with it before the `~` the core's tool change
/// of `$341` 1 to 3 runs its handler (spec zr2q); without it `~` only ends the change.
pub const TOOL_ACK: u8 = 0xA3;

/// What the sender sends to end the tool change the firmware waits in (`Tool`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ToolEnd {
    /// The `~` alone: the manual change of `$341=0` (and the mode that ignores M6).
    #[default]
    Tilde,
    /// [`TOOL_ACK`], then `~`: the automatic touch-off of `$341=3`.
    AckThenTilde,
}

const TOOL_WAIT: Duration = Duration::from_secs(60);
/// A firmware that has been idle this long after an `M6` line holds no tool change for it: grblHAL does not hold for
/// `T1 M6` while T1 is the tool it already has (seen 2026-12-14 with `M61 Q1` before the program, spec hzak).
const NO_HOLD: Duration = Duration::from_secs(1);
const REPLY_WAIT: Duration = Duration::from_secs(300);
/// How often a wait for the firmware looks at the cancel flag.
const CANCEL_POLL: Duration = Duration::from_millis(100);

/// What goes to the firmware for each physical line of `program`: `Some("N<line> <text>")`, or `None` for a blank line
/// (not sent, but counted). A `N` word at the start of a line is replaced; a line that starts with `$` is a setting
/// and a line that is only `%` is the program demarcation: both go as they are, because the firmware only knows
/// them as a whole line. A leading `/` (block delete) stays in front of the `N` word, or of a whole-line command.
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
            let text = text.trim();
            // Block delete: the firmware only sees the slash as the first character, so the N word goes behind it.
            let (slash, text) = text
                .strip_prefix('/')
                .map_or(("", text), |rest| ("/", rest.trim_start()));
            let code = without_line_number(text);
            Ok(if code.is_empty() {
                None
            } else if code.starts_with('$') || code == "%" {
                // Whole-line commands: no N word, and the slash stays where the author put it.
                Some(format!("{slash}{code}"))
            } else {
                Some(format!("{slash}N{line} {code}"))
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
/// Stops with [`Error::Cancelled`] soon after `cancel` is set, also while it waits for the firmware.
///
/// # Errors
/// The limits of [`number_lines`] (nothing is sent then), a connection that fails or closes, a line the firmware
/// rejects, a tool change the firmware does not wait for, or `cancel`.
pub fn send_program(address: SocketAddr, program: &str, cancel: &AtomicBool) -> Result<(), Error> {
    send_program_with(address, program, cancel, ToolEnd::Tilde)
}

/// [`send_program`] that ends a tool change the way `end` says (spec zr2q: 0xA3 before `~` for `$341=3`).
///
/// # Errors
/// As [`send_program`].
pub fn send_program_with(
    address: SocketAddr,
    program: &str,
    cancel: &AtomicBool,
    end: ToolEnd,
) -> Result<(), Error> {
    send(address, program, cancel, Some(None), end)
}

/// [`send_program`] that waits at a program pause (`M0`) and, if the gate says so, at a tool change, until the gate is
/// released (spec hzak, part C); the `~` goes after the release.
///
/// # Errors
/// As [`send_program`].
pub fn send_program_held(
    address: SocketAddr,
    program: &str,
    cancel: &AtomicBool,
    gate: &HoldGate,
) -> Result<(), Error> {
    send_program_held_with(address, program, cancel, gate, ToolEnd::Tilde)
}

/// [`send_program_held`] that ends a tool change the way `end` says.
///
/// # Errors
/// As [`send_program`].
pub fn send_program_held_with(
    address: SocketAddr,
    program: &str,
    cancel: &AtomicBool,
    gate: &HoldGate,
    end: ToolEnd,
) -> Result<(), Error> {
    send(address, program, cancel, Some(Some(gate)), end)
}

/// [`send_program`] for a firmware that does not hold for a tool change (FluidNC without a changer): `M6` gets no `~`.
///
/// # Errors
/// As [`send_program`], except for the tool change.
pub fn send_program_without_hold(
    address: SocketAddr,
    program: &str,
    cancel: &AtomicBool,
) -> Result<(), Error> {
    send(address, program, cancel, None, ToolEnd::Tilde)
}

/// `None`: no `~` for a tool change; `Some(None)`: the sender sends it itself; `Some(Some(gate))`: after the gate lets go.
type ToolHold<'a> = Option<Option<&'a HoldGate>>;

fn send(
    address: SocketAddr,
    program: &str,
    cancel: &AtomicBool,
    hold_for_tool: ToolHold<'_>,
    end: ToolEnd,
) -> Result<(), Error> {
    let numbered = number_lines(program)?;
    let stream = TcpStream::connect(address).map_err(Error::io("connect to the firmware"))?;
    stream
        .set_read_timeout(Some(CANCEL_POLL))
        .map_err(Error::io("set read timeout"))?;
    let mut writer = stream.try_clone().map_err(Error::io("clone connection"))?;
    let mut reader = BufReader::new(stream);
    let mut selected = None;
    for (index, line) in numbered.iter().enumerate() {
        let Some(line) = line else { continue };
        let number = u32::try_from(index + 1).unwrap_or(u32::MAX);
        selected = tool_word(line).or(selected);
        writer
            .write_all(format!("{line}\n").as_bytes())
            .map_err(Error::io("send a program line"))?;
        let gate = hold_for_tool.flatten();
        let reply = match gate {
            Some(gate) if has_m_word(line, 0) => {
                read_pause_reply(&mut reader, &mut writer, cancel, (gate, number))?
            }
            _ => read_reply(&mut reader, cancel)?,
        };
        if reply.starts_with(ALARM) {
            // The firmware raised an alarm instead of answering (a homing cycle that failed resets it): it takes no
            // further line, so the sending ends here; the alarm is in the event file.
            return Ok(());
        }
        if !reply.starts_with("ok") {
            return Err(Error::LineRejected {
                line: line.clone(),
                reply,
            });
        }
        if hold_for_tool.is_some() && changes_tool(line) {
            let hold = gate.filter(|gate| gate.holds_tool_changes()).map(|gate| {
                (
                    gate,
                    HoldInfo {
                        kind: HoldKind::ToolChange,
                        line: number,
                        tool: selected,
                    },
                )
            });
            wait_for_tool_change(&mut reader, &mut writer, cancel, hold, end)?;
        }
    }
    Ok(())
}

/// The reply to a line with `M0`: grblHAL answers it only after `~`, so the status is asked for meanwhile; at
/// `Hold` the gate decides when the `~` goes (observed 2026-12-14, spec hzak part C).
fn read_pause_reply(
    reader: &mut impl BufRead,
    writer: &mut impl Write,
    cancel: &AtomicBool,
    (gate, line): (&HoldGate, u32),
) -> Result<String, Error> {
    let mut released = false;
    let mut buffer = String::new();
    loop {
        if !released {
            writer
                .write_all(b"?")
                .map_err(Error::io("ask for the status"))?;
        }
        while let Some(reply) = poll_line(reader, cancel, &mut buffer)? {
            if reply.starts_with("ok") || reply.starts_with("error") {
                return Ok(reply);
            }
            if !released && reply.starts_with("<Hold") {
                gate.wait(
                    HoldInfo {
                        kind: HoldKind::ProgramPause,
                        line,
                        tool: None,
                    },
                    cancel,
                )?;
                writer
                    .write_all(b"~")
                    .map_err(Error::io("send the cycle start"))?;
                released = true;
            }
        }
    }
}

fn wait_for_tool_change(
    reader: &mut impl BufRead,
    writer: &mut impl Write,
    cancel: &AtomicBool,
    hold: Option<(&HoldGate, HoldInfo)>,
    tool_end: ToolEnd,
) -> Result<(), Error> {
    let end = Instant::now() + TOOL_WAIT;
    let mut idle_since: Option<Instant> = None;
    loop {
        writer
            .write_all(b"?")
            .map_err(Error::io("ask for the status"))?;
        let status = read_status(reader, cancel)?;
        if status.starts_with("<Tool") {
            break;
        }
        if status.starts_with("<Idle") {
            if idle_since.get_or_insert_with(Instant::now).elapsed() >= NO_HOLD {
                return Ok(());
            }
        } else {
            idle_since = None;
        }
        if Instant::now() >= end {
            return Err(Error::ToolChangeNotWaiting);
        }
        thread::sleep(Duration::from_millis(20));
    }
    if let Some((gate, info)) = hold {
        gate.wait(info, cancel)?;
    }
    if tool_end == ToolEnd::AckThenTilde {
        writer
            .write_all(&[TOOL_ACK])
            .map_err(Error::io("send the tool change acknowledgement"))?;
    }
    writer
        .write_all(b"~")
        .map_err(Error::io("send the cycle start"))
}

/// How grblHAL reports an alarm on the line protocol (`ALARM:9`).
const ALARM: &str = "ALARM:";

/// Lines until `ok`, `error` or an alarm; returns that line.
fn read_reply(reader: &mut impl BufRead, cancel: &AtomicBool) -> Result<String, Error> {
    loop {
        let line = read_line(reader, cancel)?;
        if line.starts_with("ok") || line.starts_with("error") || line.starts_with(ALARM) {
            return Ok(line);
        }
    }
}

fn read_status(reader: &mut impl BufRead, cancel: &AtomicBool) -> Result<String, Error> {
    loop {
        let line = read_line(reader, cancel)?;
        if line.starts_with('<') {
            return Ok(line);
        }
    }
}

/// One attempt to read a line: `Some` when it is complete (`line` is emptied), `None` after a read timeout, which
/// keeps what has come so far in `line`.
fn poll_line(
    reader: &mut impl BufRead,
    cancel: &AtomicBool,
    line: &mut String,
) -> Result<Option<String>, Error> {
    match reader.read_line(line) {
        Ok(0) => Err(Error::ConnectionClosed),
        Ok(_) => Ok(Some(std::mem::take(line).trim_end().to_owned())),
        Err(error)
            if matches!(
                error.kind(),
                io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut
            ) =>
        {
            if cancel.load(Ordering::Relaxed) {
                return Err(Error::Cancelled);
            }
            Ok(None)
        }
        Err(error) => Err(Error::io("read from the firmware")(error)),
    }
}

/// One line from the firmware: gives up after [`REPLY_WAIT`], and when `cancel` is set.
fn read_line(reader: &mut impl BufRead, cancel: &AtomicBool) -> Result<String, Error> {
    let end = Instant::now() + REPLY_WAIT;
    let mut line = String::new();
    loop {
        if let Some(done) = poll_line(reader, cancel, &mut line)? {
            return Ok(done);
        }
        if Instant::now() >= end {
            return Err(Error::io("read from the firmware")(io::Error::new(
                io::ErrorKind::TimedOut,
                "no answer",
            )));
        }
    }
}

/// The code of a line without comments, upper case and without blanks.
fn code_of(line: &str) -> Vec<char> {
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
    code.chars().filter(|c| !c.is_whitespace()).collect()
}

/// The numbers written right behind `letter` in the line's code.
fn words(line: &str, letter: char) -> Vec<u32> {
    let code = code_of(line);
    code.iter()
        .enumerate()
        .filter(|(_, c)| **c == letter)
        .filter_map(|(at, _)| {
            let digits: String = code[at + 1..]
                .iter()
                .take_while(|c| c.is_ascii_digit())
                .collect();
            digits.parse::<u32>().ok()
        })
        .collect()
}

/// A line with an `M<number>` word (`M6` is also written `M06`) outside comments.
fn has_m_word(line: &str, number: u32) -> bool {
    words(line, 'M').contains(&number)
}

/// A line with an `M6` word.
fn changes_tool(line: &str) -> bool {
    has_m_word(line, 6)
}

/// The tool a `T` word selects.
fn tool_word(line: &str) -> Option<u32> {
    words(line, 'T').last().copied()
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
    fn a_demarcation_line_and_settings_go_unnumbered_and_block_delete_keeps_its_slash() {
        let lines = number_lines("%\nG21\n/G1 X10\n/ N20 G1 X1\n/\n%").unwrap();
        assert_eq!(
            lines,
            vec![
                Some("%".to_owned()),
                Some("N2 G21".to_owned()),
                Some("/N3 G1 X10".to_owned()),
                Some("/N4 G1 X1".to_owned()),
                None,
                Some("%".to_owned()),
            ]
        );
    }

    #[test]
    fn a_block_deleted_whole_line_command_keeps_its_slash_and_gets_no_n_word() {
        let lines = number_lines("/%\n/$H\n/ $X").unwrap();
        assert_eq!(
            lines,
            vec![
                Some("/%".to_owned()),
                Some("/$H".to_owned()),
                Some("/$X".to_owned()),
            ]
        );
    }

    #[test]
    fn m6_is_found_in_every_spelling_but_not_in_m60_or_comments() {
        for yes in ["T2 M6", "T2 M06", "N1 T2 M006 (x)", "G0M6G1", "m6"] {
            assert!(changes_tool(yes), "{yes}");
        }
        for no in ["M60", "M61", "(M6)", "G1 X6 ; M6", "M16", "M"] {
            assert!(!changes_tool(no), "{no}");
        }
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

    #[test]
    fn an_m6_the_firmware_does_not_hold_for_is_let_through_without_a_tilde() {
        // grblHAL does not hold for `T1 M6` while T1 is the tool it has: the status stays Idle.
        let mut reader = io::Cursor::new("<Idle|MPos:0.000,0.000,0.000>\r\n".repeat(200));
        let mut written = Vec::new();
        let cancel = AtomicBool::new(false);
        wait_for_tool_change(&mut reader, &mut written, &cancel, None, ToolEnd::Tilde).unwrap();
        assert!(!written.contains(&b'~'));
        assert!(written.starts_with(b"?"));
    }

    #[test]
    fn a_firmware_that_holds_gets_its_tilde() {
        let mut reader = io::Cursor::new("<Run|MPos:0,0,0>\r\n<Tool|MPos:0,0,0>\r\n");
        let mut written = Vec::new();
        wait_for_tool_change(
            &mut reader,
            &mut written,
            &AtomicBool::new(false),
            None,
            ToolEnd::Tilde,
        )
        .unwrap();
        assert!(written.ends_with(b"~"));
    }

    /// Spec zr2q criterion 7: `$341=3` gets 0xA3 and then `~`, once the status says `Tool`.
    #[test]
    fn a_touch_off_gets_0xa3_before_the_tilde() {
        let mut reader = io::Cursor::new("<Run|MPos:0,0,0>\r\n<Tool|MPos:0,0,0>\r\n");
        let mut written = Vec::new();
        wait_for_tool_change(
            &mut reader,
            &mut written,
            &AtomicBool::new(false),
            None,
            ToolEnd::AckThenTilde,
        )
        .unwrap();
        assert_eq!(written, [b'?', b'?', 0xA3, b'~']);
    }
}
