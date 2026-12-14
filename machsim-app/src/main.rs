//! `machsim-app [--socket <path>] [--screenshot <png> [--screenshot-at <seconds>] [--screenshot-key <key>]... [--screenshot-job <step>]... [--screenshot-line <n>]] [--window <w>x<h>]`:
//! the 3D view of a running `machsim-server`.

use std::process::ExitCode;

use bevy::app::AppExit;
use machsim_app::{AppConfig, default_socket, run};

const USAGE: &str = "usage: machsim-app [--socket <path>] [--screenshot <png> [--screenshot-at <seconds>] [--screenshot-key <key>]... [--screenshot-job <step>]... [--screenshot-line <n>]] [--window <w>x<h>]";

fn main() -> ExitCode {
    if std::env::args().skip(1).any(|a| a == "--help" || a == "-h") {
        println!("{USAGE}");
        return ExitCode::SUCCESS;
    }
    let mut config = AppConfig {
        socket: default_socket(),
        screenshot: None,
        screenshot_at: None,
        screenshot_keys: Vec::new(),
        screenshot_steps: Vec::new(),
        screenshot_line: None,
        window: None,
    };
    let mut args = std::env::args().skip(1);
    while let Some(flag) = args.next() {
        let Some(value) = args.next() else {
            eprintln!("machsim-app: {flag} needs a value; {USAGE}");
            return ExitCode::from(2);
        };
        match flag.as_str() {
            "--socket" => config.socket = value.into(),
            "--screenshot" => config.screenshot = Some(value.into()),
            "--screenshot-at" => match value.parse::<f64>() {
                // Seconds of a run are far inside u64 nanoseconds; `as` saturates.
                #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
                Ok(seconds) if seconds.is_finite() && seconds >= 0.0 => {
                    config.screenshot_at = Some(machsim_core::Ns((seconds * 1e9).round() as u64));
                }
                _ => {
                    eprintln!(
                        "machsim-app: --screenshot-at `{value}` is not a time in seconds; {USAGE}"
                    );
                    return ExitCode::from(2);
                }
            },
            "--window" => {
                let size = value
                    .split_once('x')
                    .and_then(|(w, h)| Some((w.parse::<u32>().ok()?, h.parse::<u32>().ok()?)));
                let Some(size) = size.filter(|(w, h)| *w >= 640 && *h >= 400) else {
                    eprintln!("machsim-app: --window `{value}` is not <width>x<height>; {USAGE}");
                    return ExitCode::from(2);
                };
                config.window = Some(size);
            }
            "--screenshot-line" => {
                let Ok(line) = value.parse::<u32>() else {
                    eprintln!(
                        "machsim-app: --screenshot-line `{value}` is not a line number; {USAGE}"
                    );
                    return ExitCode::from(2);
                };
                config.screenshot_line = Some(line);
            }
            "--screenshot-job" => {
                let Some(step) = machsim_app::screenshot::job_step_named(&value) else {
                    eprintln!("machsim-app: --screenshot-job `{value}` is not a job step; {USAGE}");
                    return ExitCode::from(2);
                };
                config.screenshot_steps.push(step);
            }
            "--screenshot-key" => {
                let Some(intent) = machsim_app::screenshot::key_named(&value) else {
                    eprintln!("machsim-app: --screenshot-key `{value}` is not a view key; {USAGE}");
                    return ExitCode::from(2);
                };
                config.screenshot_keys.push(intent);
            }
            other => {
                eprintln!("machsim-app: unknown argument `{other}`; {USAGE}");
                return ExitCode::from(2);
            }
        }
    }
    match run(config) {
        AppExit::Success => ExitCode::SUCCESS,
        AppExit::Error(code) => ExitCode::from(code.get()),
    }
}
