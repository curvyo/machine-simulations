//! `machsim-app [--socket <path>] [--screenshot <png>]`: the 3D view of a running `machsim-server`.

use std::process::ExitCode;

use bevy::app::AppExit;
use machsim_app::{AppConfig, default_socket, run};

const USAGE: &str = "usage: machsim-app [--socket <path>] [--screenshot <png>]";

fn main() -> ExitCode {
    let mut config = AppConfig {
        socket: default_socket(),
        screenshot: None,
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
