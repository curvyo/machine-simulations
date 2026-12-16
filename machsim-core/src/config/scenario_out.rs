//! The effective setup of a run: the flags laid over a scenario file, and the text of a scenario for it (spec 2vw2, part C).
//!
//! Pure: nothing here reads a file or the clock; the callers pass the current directory and the file's place. Paths in
//! the result are lexical (`.` and `..` folded), never looked up.

use std::fmt::Write as _;
use std::path::{Component, Path, PathBuf};

use super::CONFIG_FORMAT_VERSION;
use super::scenario::{At, Scenario, ScenarioSource};
use crate::stream::{ControllerId, PaceKind};

/// The built-in config folder, relative to the current directory.
pub const DEFAULT_CONFIG: &str = "config";
/// The built-in address of a sender port that names none: loopback, a free port.
pub const DEFAULT_TCP: &str = "127.0.0.1:0";

/// What plays in the effective setup.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EffectiveSource {
    /// A bare name in `<config>/programs/` or an absolute path.
    Program(String),
    /// A bare name in `<config>/programs/` or an absolute path.
    Recording(String),
    /// An outside sender.
    Sender(EffectiveSender),
}

/// The sender ports of an effective setup.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EffectiveSender {
    /// The TCP address as typed; none with a pty alone.
    pub tcp: Option<String>,
    /// A pty as well.
    pub pty: bool,
    /// A non-loopback address is allowed.
    pub open_to_network: bool,
}

/// Every key of a scenario with its effective value.
#[derive(Clone, Debug, PartialEq)]
pub struct Effective {
    /// The config folder, absolute.
    pub config: String,
    /// A machine file stem or `db:<id>`.
    pub machine: Option<String>,
    /// A tool library name.
    pub tools: Option<String>,
    /// A material name.
    pub material: Option<String>,
    /// A job name.
    pub job: Option<String>,
    /// The firmware.
    pub controller: ControllerId,
    /// 1 real time, 0 as fast as possible.
    pub speed: f64,
    /// The `$<n>=<value>` lines sent first, each number once.
    pub settings: Vec<String>,
    /// What plays; none for a server that waits for `Open`.
    pub source: Option<EffectiveSource>,
}

/// The flags of a command line, as given (paths relative to the current directory).
#[derive(Clone, Debug, Default)]
pub struct Flags {
    /// `--config`.
    pub config: Option<String>,
    /// `--machine`.
    pub machine: Option<String>,
    /// `--tools`.
    pub tools: Option<String>,
    /// `--material`.
    pub material: Option<String>,
    /// `--job`.
    pub job: Option<String>,
    /// `--controller`.
    pub controller: Option<ControllerId>,
    /// `--speed`.
    pub speed: Option<f64>,
    /// `--setup`, in order.
    pub setup: Vec<String>,
    /// `--gcode`.
    pub program: Option<String>,
    /// `--events` of the server.
    pub recording: Option<String>,
    /// `--sender`, `--tcp` or `--pty` was given: the sender source, with these ports.
    pub sender: Option<FlagPorts>,
    /// `--open-to-network`.
    pub open_to_network: bool,
    /// The speed when neither the flag nor the file gives one.
    pub default_speed: f64,
}

/// The sender flags.
#[derive(Clone, Debug, Default)]
pub struct FlagPorts {
    /// `--tcp`.
    pub tcp: Option<String>,
    /// `--pty`.
    pub pty: bool,
}

/// The result of laying the flags over a file.
#[derive(Clone, Debug, PartialEq)]
pub struct Overlaid {
    /// The effective setup.
    pub setup: Effective,
    /// The speed came from a flag or the file, not from the default.
    pub explicit_speed: bool,
    /// The source came from the file (its paths were made absolute, bare names kept).
    pub source_from_file: bool,
    /// Where the TCP address stands in the file, when it comes from there.
    pub tcp_at: Option<At>,
    /// `--setup` lines that are not `$<n>=<value>`: sent, but a scenario cannot hold them.
    pub other_setup: Vec<String>,
}

/// `text` as an absolute path: relative to `base`, with `.` and `..` folded.
#[must_use]
pub fn absolute(base: &Path, text: &str) -> String {
    let joined = if Path::new(text).is_absolute() {
        PathBuf::from(text)
    } else {
        base.join(text)
    };
    let mut out = PathBuf::new();
    for part in joined.components() {
        match part {
            Component::ParentDir => {
                out.pop();
            }
            Component::CurDir => {}
            other => out.push(other.as_os_str()),
        }
    }
    out.display().to_string()
}

/// Whether `text` is a name in `<config>/programs/` (no path separator) rather than a path.
#[must_use]
pub fn is_bare_name(text: &str) -> bool {
    !text.contains(['/', '\\'])
}

/// Whether `line` is a `$<n>=<value>` setting, which a scenario can hold (any other `--setup` line is only sent).
#[must_use]
pub fn is_setting(line: &str) -> bool {
    setting_number(line).is_some()
}

/// The speed a controller really runs at when `speed` is asked for: real time only (LinuxCNC) is 1, a simulated clock
/// (FluidNC, g2core) is 0, any other controller keeps `speed`.
#[must_use]
pub fn speed_in_force(controller: ControllerId, speed: f64) -> f64 {
    match controller.pace() {
        PaceKind::RealTimeOnly => 1.0,
        PaceKind::FastOnly => 0.0,
        PaceKind::Free => speed,
    }
}

/// The number of a `$<n>=<value>` line.
fn setting_number(line: &str) -> Option<u32> {
    line.strip_prefix('$')?.split_once('=')?.0.parse().ok()
}

/// Lays `flags` over `file` (flags win; a source flag replaces the file's source; the `[sender]` keys the flags do not
/// give stay) and makes every path absolute: those of the file relative to `file_path`'s folder, those of the flags
/// relative to `cwd`.
///
/// # Errors
/// `--open-to-network` without a sender source.
pub fn overlay(
    file: Option<(&Path, &Scenario)>,
    flags: &Flags,
    cwd: &Path,
) -> Result<Overlaid, String> {
    let empty = Scenario::default();
    let (scenario, folder) = match file {
        Some((path, scenario)) => (scenario, path.parent().unwrap_or(cwd).to_path_buf()),
        None => (&empty, cwd.to_path_buf()),
    };
    let folder = if folder.is_absolute() {
        folder
    } else {
        cwd.join(folder)
    };
    let pick = |flag: &Option<String>, key: &Option<(String, At)>| {
        flag.clone()
            .or_else(|| key.as_ref().map(|(name, _)| name.clone()))
    };
    let config = match (&flags.config, &scenario.config) {
        (Some(text), _) => absolute(cwd, text),
        (None, Some((text, _))) => absolute(&folder, text),
        (None, None) => absolute(cwd, DEFAULT_CONFIG),
    };
    let (source, from_file, tcp_at) = effective_source(scenario, &folder, flags, cwd);
    let source = check_network(source, flags.open_to_network)?;
    let (settings, other_setup) = merged_settings(scenario, &flags.setup);
    let speed = flags.speed.or(scenario.speed.map(|(speed, _)| speed));
    let setup = Effective {
        config,
        machine: pick(&flags.machine, &scenario.machine),
        tools: pick(&flags.tools, &scenario.tools),
        material: pick(&flags.material, &scenario.material),
        job: pick(&flags.job, &scenario.job),
        controller: flags
            .controller
            .or(scenario.controller.map(|(controller, _)| controller))
            .unwrap_or(ControllerId::Grblhal),
        speed: speed.unwrap_or(flags.default_speed),
        settings,
        source,
    };
    Ok(Overlaid {
        setup,
        explicit_speed: speed.is_some(),
        source_from_file: from_file,
        tcp_at,
        other_setup,
    })
}

/// The source: the flags' own if they name one, else the file's. The sender keys of the file stay where the flags name a
/// sender too and do not give them.
fn effective_source(
    scenario: &Scenario,
    folder: &Path,
    flags: &Flags,
    cwd: &Path,
) -> (Option<EffectiveSource>, bool, Option<At>) {
    if let Some(text) = &flags.program {
        return (
            Some(EffectiveSource::Program(absolute(cwd, text))),
            false,
            None,
        );
    }
    if let Some(text) = &flags.recording {
        return (
            Some(EffectiveSource::Recording(absolute(cwd, text))),
            false,
            None,
        );
    }
    let file_sender = match &scenario.source {
        Some((ScenarioSource::Sender(keys), _)) => Some(keys),
        _ => None,
    };
    if let Some(ports) = &flags.sender {
        let tcp = ports.tcp.clone().or_else(|| {
            file_sender
                .and_then(|keys| keys.tcp.as_ref())
                .map(|(text, _)| text.clone())
        });
        let tcp_at = match (&ports.tcp, file_sender.and_then(|keys| keys.tcp.as_ref())) {
            (None, Some((_, at))) => Some(*at),
            _ => None,
        };
        let pty = ports.pty || file_sender.is_some_and(|keys| keys.pty);
        let open = flags.open_to_network || file_sender.is_some_and(|keys| keys.open_to_network);
        return (Some(sender(tcp, pty, open)), file_sender.is_some(), tcp_at);
    }
    let open = flags.open_to_network;
    match &scenario.source {
        Some((ScenarioSource::Program(text), _)) => (
            Some(EffectiveSource::Program(file_path(folder, text))),
            true,
            None,
        ),
        Some((ScenarioSource::Recording(text), _)) => (
            Some(EffectiveSource::Recording(file_path(folder, text))),
            true,
            None,
        ),
        Some((ScenarioSource::Sender(keys), _)) => {
            let tcp = keys.tcp.as_ref().map(|(text, _)| text.clone());
            let at = keys.tcp.as_ref().map(|(_, at)| *at);
            (
                Some(sender(tcp, keys.pty, keys.open_to_network || open)),
                true,
                at,
            )
        }
        None => (None, false, None),
    }
}

fn file_path(folder: &Path, text: &str) -> String {
    if is_bare_name(text) {
        text.to_owned()
    } else {
        absolute(folder, text)
    }
}

/// A sender source; with no address and no pty the address is loopback with a free port.
fn sender(tcp: Option<String>, pty: bool, open_to_network: bool) -> EffectiveSource {
    let tcp = tcp.or_else(|| (!pty).then(|| DEFAULT_TCP.to_owned()));
    EffectiveSource::Sender(EffectiveSender {
        tcp,
        pty,
        open_to_network,
    })
}

fn check_network(
    source: Option<EffectiveSource>,
    open_to_network: bool,
) -> Result<Option<EffectiveSource>, String> {
    if open_to_network && !matches!(source, Some(EffectiveSource::Sender(_))) {
        return Err(
            "--open-to-network needs a sender source (--sender, --tcp or --pty)".to_owned(),
        );
    }
    Ok(source)
}

/// The file's settings, then the flags' `$` lines (a number given again replaces the earlier line), and the other lines.
fn merged_settings(scenario: &Scenario, setup: &[String]) -> (Vec<String>, Vec<String>) {
    let mut settings: Vec<String> = scenario
        .settings
        .iter()
        .map(|(line, _)| line.clone())
        .collect();
    let mut other = Vec::new();
    for line in setup {
        let Some(number) = setting_number(line) else {
            other.push(line.clone());
            continue;
        };
        settings.retain(|old| setting_number(old) != Some(number));
        settings.push(line.clone());
    }
    (settings, other)
}

/// A TOML basic string.
fn quote(text: &str) -> String {
    let mut out = String::from("\"");
    for c in text.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            c if c.is_control() => {
                let _ = write!(out, "\\u{:04x}", u32::from(c));
            }
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// The text of a scenario file for `setup`: every key, in a fixed order, so that reading it and writing it again gives
/// the same text.
#[must_use]
pub fn scenario_toml(setup: &Effective) -> String {
    // Writing to a `String` cannot fail.
    let mut out = format!("format_version = {CONFIG_FORMAT_VERSION}\n");
    let _ = writeln!(out, "config = {}", quote(&setup.config));
    for (key, value) in [
        ("machine", &setup.machine),
        ("tools", &setup.tools),
        ("material", &setup.material),
        ("job", &setup.job),
    ] {
        if let Some(value) = value {
            let _ = writeln!(out, "{key} = {}", quote(value));
        }
    }
    let _ = writeln!(out, "controller = {}", quote(setup.controller.name()));
    let _ = writeln!(out, "speed = {:?}", setup.speed);
    if !setup.settings.is_empty() {
        let lines: Vec<String> = setup.settings.iter().map(|line| quote(line)).collect();
        let _ = writeln!(out, "settings = [{}]", lines.join(", "));
    }
    match &setup.source {
        None => {}
        Some(EffectiveSource::Program(text)) => {
            let _ = writeln!(out, "program = {}", quote(text));
        }
        Some(EffectiveSource::Recording(text)) => {
            let _ = writeln!(out, "recording = {}", quote(text));
        }
        Some(EffectiveSource::Sender(sender)) => {
            out.push_str("\n[sender]\n");
            if let Some(tcp) = &sender.tcp {
                let _ = writeln!(out, "tcp = {}", quote(tcp));
            }
            let _ = writeln!(out, "pty = {}", sender.pty);
            let _ = writeln!(out, "open_to_network = {}", sender.open_to_network);
        }
    }
    out
}
