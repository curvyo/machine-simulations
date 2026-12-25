//! The scenario file: the setup of a run (the files, the controller, the speed, the settings sent first and what plays)
//! as TOML text read to checked values (specs kthx and 2vw2).

use std::ops::Range;

use serde::Deserialize;
use serde::de::IgnoredAny;
use toml::{Spanned, Value};

use super::scenario_fault::{RangePlaces, RawFault, faults_of};
use super::{ConfigError, Source};
use crate::fault::Fault;
use crate::job::{NAME_RULE, valid_name};
use crate::stream::ControllerId;

/// The highest setting number a scenario may write.
pub const SETTING_MAX: u32 = 65_535;

/// Where an element stands in the file: 1-based line and column.
pub type At = (usize, usize);

/// What plays in a scenario: a program, a recording, or an outside sender (spec 2vw2, part C).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ScenarioSource {
    /// `program`: a bare name in `<config>/programs/` or a path relative to the scenario file.
    Program(String),
    /// `recording`: as `program`.
    Recording(String),
    /// The `[sender]` table.
    Sender(SenderKeys),
}

/// The keys of the `[sender]` table.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SenderKeys {
    /// `tcp`, as `--tcp` (`5000` or `127.0.0.1:5000`), with the position of its value.
    pub tcp: Option<(String, At)>,
    /// `pty`, as `--pty`.
    pub pty: bool,
    /// `open_to_network`, as `--open-to-network`.
    pub open_to_network: bool,
}

/// A scenario file as read.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Scenario {
    /// The config folder (`config`), relative to the scenario file, with the position of its value.
    pub config: Option<(String, At)>,
    /// `machine`: a file stem of `machines/` or `db:<id>`.
    pub machine: Option<(String, At)>,
    /// `tools`: a file stem of `tools/`.
    pub tools: Option<(String, At)>,
    /// `material`: a file stem of `materials/`.
    pub material: Option<(String, At)>,
    /// The job (`config/jobs/<name>.toml`) the machine starts from, with the position of its value.
    pub job: Option<(String, At)>,
    /// `controller`.
    pub controller: Option<(ControllerId, At)>,
    /// `speed`: 1 real time, 0 as fast as possible.
    pub speed: Option<(f64, At)>,
    /// The settings lines `$<n>=<value>` in file order, each with the position of its string.
    pub settings: Vec<(String, At)>,
    /// What plays, with the position of its key or table.
    pub source: Option<(ScenarioSource, At)>,
    /// The fault script, in file order (spec kthx part B).
    pub faults: Vec<Fault>,
    /// Where the ranges of each fault's `position` trigger stand, one entry per fault (spec kthx part D).
    pub fault_places: Vec<RangePlaces>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Raw {
    #[serde(rename = "format_version")]
    _format_version: IgnoredAny,
    config: Option<Spanned<Value>>,
    machine: Option<Spanned<Value>>,
    tools: Option<Spanned<Value>>,
    material: Option<Spanned<Value>>,
    job: Option<Spanned<Value>>,
    controller: Option<Spanned<Value>>,
    speed: Option<Spanned<Value>>,
    settings: Option<Spanned<Value>>,
    program: Option<Spanned<Value>>,
    recording: Option<Spanned<Value>>,
    sender: Option<Spanned<RawSender>>,
    fault: Option<Vec<Spanned<RawFault>>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawSender {
    tcp: Option<Spanned<Value>>,
    pty: Option<Spanned<Value>>,
    open_to_network: Option<Spanned<Value>>,
}

/// The one key `machsim-server` looks for before the full read: a `[[fault]]` table.
#[derive(Deserialize)]
struct Faults {
    fault: Option<Spanned<Value>>,
}

/// [`parse_scenario`] for a program that has no fault script (`machsim-server`): a `[[fault]]` table is an error that
/// says where faults go.
///
/// # Errors
/// As [`parse_scenario`], and the `fault` key with "faults are for machsim-ctl run".
pub fn parse_server_scenario(file: &str, text: &str) -> Result<Scenario, ConfigError> {
    let source = Source::new(file, text);
    if let Ok(Faults { fault: Some(fault) }) = source.parse::<Faults>() {
        return Err(source.error(&fault.span(), "faults are for machsim-ctl run"));
    }
    parse_scenario(file, text)
}

/// Reads a scenario; `file` is the name the errors carry. The files the names point to are not looked up here.
///
/// # Errors
/// The first [`ConfigError`] in the order of the keys: an unknown key, a wrong type, a setting that is not
/// `$<n>=<value>`, a number used twice, an unknown controller, a negative speed, two sources.
pub fn parse_scenario(file: &str, text: &str) -> Result<Scenario, ConfigError> {
    let source = Source::new(file, text);
    let raw: Raw = source.parse()?;
    let name = |value: &Option<Spanned<Value>>, key: &str, noun: &str| {
        value
            .as_ref()
            .map(|value| name_of(&source, key, value, noun))
            .transpose()
    };
    let job = raw.job.map(|value| job_of(&source, &value)).transpose()?;
    let machine = name(&raw.machine, "machine", "machine file stem or db:<id>")?;
    let tools = name(&raw.tools, "tools", "tool library name")?;
    let material = name(&raw.material, "material", "material name")?;
    let config = raw
        .config
        .map(|value| text_of(&source, "config", &value))
        .transpose()?;
    let controller = raw
        .controller
        .map(|value| controller_of(&source, &value))
        .transpose()?;
    let speed = raw
        .speed
        .map(|value| speed_of(&source, &value))
        .transpose()?;
    let settings = match raw.settings {
        None => Vec::new(),
        Some(value) => settings_of(&source, &value)?,
    };
    let source_key = source_of(
        &source,
        raw.program.as_ref(),
        raw.recording.as_ref(),
        raw.sender,
    )?;
    let (faults, fault_places) = faults_of(&source, raw.fault.as_deref().unwrap_or_default())?;
    Ok(Scenario {
        config,
        machine,
        tools,
        material,
        job,
        controller,
        speed,
        settings,
        source: source_key,
        faults,
        fault_places,
    })
}

fn at(source: &Source<'_>, span: &Range<usize>) -> At {
    let position = source.error(span, "");
    (position.line, position.column)
}

fn job_of(source: &Source<'_>, value: &Spanned<Value>) -> Result<(String, At), ConfigError> {
    let Some(name) = value.get_ref().as_str() else {
        return Err(source.error(&value.span(), "`job` must be a string, a job name"));
    };
    if !valid_name(name) {
        return Err(source.error(
            &value.span(),
            format!(
                "`job` \"{}\" is not a job name: {}",
                name.escape_debug(),
                crate::job::NAME_RULE
            ),
        ));
    }
    Ok((name.to_owned(), at(source, &value.span())))
}

/// A name key: a string that is a file stem (`machine` also `db:<id>`).
fn name_of(
    source: &Source<'_>,
    key: &str,
    value: &Spanned<Value>,
    noun: &str,
) -> Result<(String, At), ConfigError> {
    let Some(name) = value.get_ref().as_str() else {
        return Err(source.error(&value.span(), format!("`{key}` must be a string, a {noun}")));
    };
    let stem = if key == "machine" {
        name.strip_prefix("db:").unwrap_or(name)
    } else {
        name
    };
    if !valid_name(stem) {
        return Err(source.error(
            &value.span(),
            format!(
                "`{key}` \"{}\" is not a {noun}: {NAME_RULE}",
                name.escape_debug()
            ),
        ));
    }
    Ok((name.to_owned(), at(source, &value.span())))
}

/// A text key (`config`, `program`, `recording`, `tcp`): a non-empty one-line string.
fn text_of(
    source: &Source<'_>,
    key: &str,
    value: &Spanned<Value>,
) -> Result<(String, At), ConfigError> {
    let Some(text) = value.get_ref().as_str() else {
        return Err(source.error(&value.span(), format!("`{key}` must be a string")));
    };
    if text.is_empty() || text.chars().any(char::is_control) {
        return Err(source.error(
            &value.span(),
            format!("`{key}` must be non-empty, printable, on one line"),
        ));
    }
    Ok((text.to_owned(), at(source, &value.span())))
}

fn controller_of(
    source: &Source<'_>,
    value: &Spanned<Value>,
) -> Result<(ControllerId, At), ConfigError> {
    let all = ControllerId::ALL.map(ControllerId::name).join(", ");
    let Some(text) = value.get_ref().as_str() else {
        return Err(source.error(
            &value.span(),
            format!("`controller` must be a string, one of {all}"),
        ));
    };
    match ControllerId::ALL.iter().find(|id| id.name() == text) {
        Some(id) => Ok((*id, at(source, &value.span()))),
        None => Err(source.error(
            &value.span(),
            format!(
                "`controller` \"{}\" is not one of {all}",
                text.escape_debug()
            ),
        )),
    }
}

fn speed_of(source: &Source<'_>, value: &Spanned<Value>) -> Result<(f64, At), ConfigError> {
    let number = match value.get_ref() {
        Value::Float(number) => *number,
        // The precision of a whole number this small is exact.
        #[allow(clippy::cast_precision_loss)]
        Value::Integer(number) => *number as f64,
        _ => {
            return Err(source.error(
                &value.span(),
                "`speed` must be a number: 1 real time, 0 as fast as possible",
            ));
        }
    };
    if !number.is_finite() || number < 0.0 {
        return Err(source.error(
            &value.span(),
            format!(
                "`speed` is {number}; it must be 0 or more (1 real time, 0 as fast as possible)"
            ),
        ));
    }
    Ok((number, at(source, &value.span())))
}

/// The one source of the file: `program`, `recording` or the `[sender]` table; two of them are an error at the later one.
fn source_of(
    source: &Source<'_>,
    program: Option<&Spanned<Value>>,
    recording: Option<&Spanned<Value>>,
    sender: Option<Spanned<RawSender>>,
) -> Result<Option<(ScenarioSource, At)>, ConfigError> {
    let mut found: Vec<(usize, &str, ScenarioSource, At)> = Vec::new();
    if let Some(value) = program {
        let (text, place) = text_of(source, "program", value)?;
        found.push((
            value.span().start,
            "`program`",
            ScenarioSource::Program(text),
            place,
        ));
    }
    if let Some(value) = recording {
        let (text, place) = text_of(source, "recording", value)?;
        found.push((
            value.span().start,
            "`recording`",
            ScenarioSource::Recording(text),
            place,
        ));
    }
    if let Some(table) = sender {
        let place = at(source, &table.span());
        let keys = sender_keys(source, table.get_ref())?;
        found.push((
            table.span().start,
            "`[sender]`",
            ScenarioSource::Sender(keys),
            place,
        ));
    }
    found.sort_by_key(|(start, ..)| *start);
    if let [(_, first, ..), (start, second, ..), ..] = found.as_slice() {
        return Err(source.error(
            &(*start..*start),
            format!("{second} and {first} exclude each other: a setup has one source"),
        ));
    }
    Ok(found.pop().map(|(_, _, play, place)| (play, place)))
}

fn sender_keys(source: &Source<'_>, raw: &RawSender) -> Result<SenderKeys, ConfigError> {
    let flag = |key: &str, value: &Option<Spanned<Value>>| match value {
        None => Ok(false),
        Some(value) => value
            .get_ref()
            .as_bool()
            .ok_or_else(|| source.error(&value.span(), format!("`{key}` must be true or false"))),
    };
    Ok(SenderKeys {
        tcp: raw
            .tcp
            .as_ref()
            .map(|value| text_of(source, "tcp", value))
            .transpose()?,
        pty: flag("pty", &raw.pty)?,
        open_to_network: flag("open_to_network", &raw.open_to_network)?,
    })
}

fn settings_of(
    source: &Source<'_>,
    value: &Spanned<Value>,
) -> Result<Vec<(String, At)>, ConfigError> {
    let Some(array) = value.get_ref().as_array() else {
        return Err(source.error(
            &value.span(),
            "`settings` must be an array of strings like \"$110=5000\"",
        ));
    };
    let mut seen: Vec<u32> = Vec::new();
    let mut out = Vec::with_capacity(array.len());
    for (index, element) in array.iter().enumerate() {
        let (line, number) = setting_of(source, index, element, value)?;
        if seen.contains(&number) {
            return Err(source.error(
                &element_span(source, index, value),
                format!("`settings[{index}]` sets `${number}` twice; every number once"),
            ));
        }
        seen.push(number);
        out.push((line, at(source, &element_span(source, index, value))));
    }
    Ok(out)
}

/// The text of one `$<n>=<value>` setting and its number.
fn setting_of(
    source: &Source<'_>,
    index: usize,
    element: &Value,
    array: &Spanned<Value>,
) -> Result<(String, u32), ConfigError> {
    let fail = |message: String| {
        source.error(
            &element_span(source, index, array),
            format!("`settings[{index}]` {message}"),
        )
    };
    let Some(text) = element.as_str() else {
        return Err(fail("must be a string like \"$110=5000\"".to_owned()));
    };
    // A line break in the text must not break the one-line message.
    let shown = text.escape_debug();
    let Some((number, value)) = text.strip_prefix('$').and_then(|r| r.split_once('=')) else {
        return Err(fail(format!("\"{shown}\" is not of the form $<n>=<value>")));
    };
    let number: u32 = number
        .parse()
        .ok()
        .filter(|n| *n <= SETTING_MAX && !number.starts_with('+'))
        .ok_or_else(|| {
            fail(format!(
                "\"{shown}\": the setting number must be 0 to {SETTING_MAX}"
            ))
        })?;
    if value.is_empty() || value.chars().any(char::is_control) {
        return Err(fail(format!(
            "\"{shown}\": the value must be non-empty, printable, on one line"
        )));
    }
    Ok((text.to_owned(), number))
}

/// The first character of the `index`th element of the array whose value starts at `array`: found in the text, because
/// the TOML reader gives one span for the whole array. Elements of any type are counted, a comma inside a string, a
/// nested array or a comment separates nothing.
fn element_span(source: &Source<'_>, index: usize, array: &Spanned<Value>) -> Range<usize> {
    let span = array.span();
    let body = source.text.get(span.clone()).unwrap_or("").as_bytes();
    // The array's own `[`.
    let (mut at, mut depth, mut element, mut fresh) = (1, 0_usize, 0, true);
    while let Some(&byte) = body.get(at) {
        match byte {
            b'#' => {
                while body.get(at).is_some_and(|next| *next != b'\n') {
                    at += 1;
                }
            }
            b' ' | b'\t' | b'\r' | b'\n' => at += 1,
            b',' if depth == 0 => {
                element += 1;
                fresh = true;
                at += 1;
            }
            b']' if depth == 0 => break,
            _ => {
                if fresh && element == index {
                    return span.start + at..span.start + at + 1;
                }
                fresh = false;
                match byte {
                    b'"' | b'\'' => at = after_string(body, at),
                    b'[' | b'{' => {
                        depth += 1;
                        at += 1;
                    }
                    b']' | b'}' => {
                        depth = depth.saturating_sub(1);
                        at += 1;
                    }
                    _ => at += 1,
                }
            }
        }
    }
    span
}

/// The offset behind the string (basic or literal, one line or `"""`/`'''`) that starts at `at`.
fn after_string(body: &[u8], at: usize) -> usize {
    let quote = body[at];
    let long = body.get(at + 1) == Some(&quote) && body.get(at + 2) == Some(&quote);
    let mut next = at + if long { 3 } else { 1 };
    while let Some(&byte) = body.get(next) {
        if byte == b'\\' && quote == b'"' {
            next += 2;
        } else if byte == quote && (!long || body[next..].starts_with(&[quote; 3])) {
            return next + if long { 3 } else { 1 };
        } else {
            next += 1;
        }
    }
    body.len()
}
