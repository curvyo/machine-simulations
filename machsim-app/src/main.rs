//! `machsim-app [--socket <path> | --serve [--server-bin <path>] [-- <machsim-server flags>...]] [--screenshot <png> ...] [--window <w>x<h>]`:
//! the 3D view of a running `machsim-server`, which `--serve` starts as its child.

use std::process::ExitCode;

use bevy::app::AppExit;
use machsim_app::cli::{self, Command};
use machsim_app::run;

fn main() -> ExitCode {
    match cli::parse(std::env::args().skip(1)) {
        Ok(Command::Help) => {
            println!("{}", cli::USAGE);
            ExitCode::SUCCESS
        }
        Ok(Command::Run(config)) => match run(*config) {
            AppExit::Success => ExitCode::SUCCESS,
            AppExit::Error(code) => ExitCode::from(code.get()),
        },
        Err(message) => {
            eprintln!("machsim-app: {message}");
            ExitCode::from(2)
        }
    }
}
