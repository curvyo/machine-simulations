//! The command line of `machsim-app`.

use std::path::PathBuf;

use crate::{AppConfig, ServerMode, default_socket, screenshot};

/// The usage line.
pub const USAGE: &str = "usage: machsim-app [--socket <path> | --serve [--server-bin <path>] [-- <machsim-server flags>...]] [--screenshot <png> [--screenshot-at <seconds>] [--screenshot-key <key>]... [--screenshot-job <step>]... [--screenshot-line <n>]] [--screenshot-card <png>] [--screenshot-start <png> [--start-step <step>]...] [--window <w>x<h>]";

/// What the command line asks for.
#[derive(Debug)]
pub enum Command {
    /// Print the usage.
    Help,
    /// Open the window.
    Run(Box<AppConfig>),
}

/// Parses the arguments after the program name.
///
/// # Errors
/// One line that names the problem, ending in the usage.
pub fn parse(args: impl Iterator<Item = String>) -> Result<Command, String> {
    let mut config = AppConfig {
        socket: default_socket(),
        server: ServerMode::Attach,
        screenshot: None,
        screenshot_at: None,
        screenshot_keys: Vec::new(),
        screenshot_steps: Vec::new(),
        screenshot_line: None,
        screenshot_card: false,
        screenshot_start: None,
        window: None,
    };
    let (mut socket_given, mut serve, mut server_bin) = (false, false, None);
    let mut passed: Option<Vec<String>> = None;
    let mut args = args.peekable();
    while let Some(flag) = args.next() {
        match flag.as_str() {
            "--help" | "-h" => return Ok(Command::Help),
            "--serve" => serve = true,
            "--" => {
                passed = Some(args.by_ref().collect());
                break;
            }
            _ => {
                let value = args
                    .next()
                    .ok_or_else(|| format!("{flag} needs a value; {USAGE}"))?;
                option(
                    &mut config,
                    &flag,
                    value,
                    &mut socket_given,
                    &mut server_bin,
                )?;
            }
        }
    }
    config.server = server_mode(serve, socket_given, server_bin, passed)?;
    Ok(Command::Run(Box::new(config)))
}

/// The server mode the flags ask for, or the conflict between them.
fn server_mode(
    serve: bool,
    socket_given: bool,
    server_bin: Option<PathBuf>,
    passed: Option<Vec<String>>,
) -> Result<ServerMode, String> {
    if serve && socket_given {
        return Err(format!(
            "--socket and --serve exclude each other: the app owns the socket of the server it starts; {USAGE}"
        ));
    }
    if passed.is_some() && !serve {
        return Err(format!("flags after -- need --serve; {USAGE}"));
    }
    if passed
        .iter()
        .flatten()
        .any(|flag| flag == "--socket" || flag.starts_with("--socket="))
    {
        return Err(format!(
            "--socket after -- is refused: the app owns the socket of the server it starts; {USAGE}"
        ));
    }
    Ok(match (serve, socket_given) {
        (true, _) => ServerMode::Serve {
            flags: passed.unwrap_or_default(),
            server_bin,
        },
        (false, false) => ServerMode::Offer { server_bin },
        (false, true) => ServerMode::Attach,
    })
}

/// One flag with a value.
fn option(
    config: &mut AppConfig,
    flag: &str,
    value: String,
    socket_given: &mut bool,
    server_bin: &mut Option<PathBuf>,
) -> Result<(), String> {
    match flag {
        "--socket" => {
            config.socket = value.into();
            *socket_given = true;
        }
        "--server-bin" => *server_bin = Some(value.into()),
        _ => return screenshot_option(config, flag, value),
    }
    Ok(())
}

/// One flag with a value of the screenshot tooling and the window size.
fn screenshot_option(config: &mut AppConfig, flag: &str, value: String) -> Result<(), String> {
    match flag {
        "--screenshot" => config.screenshot = Some(value.into()),
        "--screenshot-card" => {
            config.screenshot = Some(value.into());
            config.screenshot_card = true;
        }
        "--screenshot-start" => {
            config.screenshot = Some(value.into());
            config.screenshot_start.get_or_insert_with(Vec::new);
        }
        "--start-step" => {
            let Some(step) = crate::screenshot_start::step_named(&value) else {
                return Err(format!("--start-step `{value}` is not a step; {USAGE}"));
            };
            config
                .screenshot_start
                .get_or_insert_with(Vec::new)
                .push(step);
        }
        "--screenshot-at" => match value.parse::<f64>() {
            // Seconds of a run are far inside u64 nanoseconds; `as` saturates.
            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
            Ok(seconds) if seconds.is_finite() && seconds >= 0.0 => {
                config.screenshot_at = Some(machsim_core::Ns((seconds * 1e9).round() as u64));
            }
            _ => {
                return Err(format!(
                    "--screenshot-at `{value}` is not a time in seconds; {USAGE}"
                ));
            }
        },
        "--window" => {
            let size = value
                .split_once('x')
                .and_then(|(w, h)| Some((w.parse::<u32>().ok()?, h.parse::<u32>().ok()?)));
            let Some(size) = size.filter(|(w, h)| *w >= 640 && *h >= 400) else {
                return Err(format!(
                    "--window `{value}` is not <width>x<height>; {USAGE}"
                ));
            };
            config.window = Some(size);
        }
        "--screenshot-line" => {
            let Ok(line) = value.parse::<u32>() else {
                return Err(format!(
                    "--screenshot-line `{value}` is not a line number; {USAGE}"
                ));
            };
            config.screenshot_line = Some(line);
        }
        "--screenshot-job" => {
            let Some(step) = screenshot::job_step_named(&value) else {
                return Err(format!(
                    "--screenshot-job `{value}` is not a job step; {USAGE}"
                ));
            };
            config.screenshot_steps.push(step);
        }
        "--screenshot-key" => {
            let Some(intent) = screenshot::key_named(&value) else {
                return Err(format!(
                    "--screenshot-key `{value}` is not a view key; {USAGE}"
                ));
            };
            config.screenshot_keys.push(intent);
        }
        other => return Err(format!("unknown argument `{other}`; {USAGE}")),
    }
    Ok(())
}
