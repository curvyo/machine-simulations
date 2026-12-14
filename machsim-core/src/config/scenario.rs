//! The scenario file: the job a test machine starts from and the firmware settings sent before any sender connects.

use std::ops::Range;

use serde::Deserialize;
use serde::de::IgnoredAny;
use toml::{Spanned, Value};

use super::{ConfigError, Source};
use crate::job::valid_name;

/// The highest setting number a scenario may write.
pub const SETTING_MAX: u32 = 65_535;

/// Where an element stands in the file: 1-based line and column.
pub type At = (usize, usize);

/// A scenario file as read.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Scenario {
    /// The job (`config/jobs/<name>.toml`) the machine starts from, with the position of its value.
    pub job: Option<(String, At)>,
    /// The settings lines `$<n>=<value>` in file order, each with the position of its string.
    pub settings: Vec<(String, At)>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Raw {
    #[serde(rename = "format_version")]
    _format_version: IgnoredAny,
    job: Option<Spanned<Value>>,
    settings: Option<Spanned<Value>>,
}

/// Reads a scenario; `file` is the name the errors carry. The job's file is not looked up here.
///
/// # Errors
/// The first [`ConfigError`] in file order: an unknown key, a wrong type, a setting that is not `$<n>=<value>`, a number
/// used twice.
pub fn parse_scenario(file: &str, text: &str) -> Result<Scenario, ConfigError> {
    let source = Source::new(file, text);
    let raw: Raw = source.parse()?;
    let job = raw.job.map(|value| job_of(&source, &value)).transpose()?;
    let settings = match raw.settings {
        None => Vec::new(),
        Some(value) => settings_of(&source, &value)?,
    };
    Ok(Scenario { job, settings })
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
                "`job` \"{name}\" is not a job name: {}",
                crate::job::NAME_RULE
            ),
        ));
    }
    Ok((name.to_owned(), at(source, &value.span())))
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
    let Some((number, value)) = text.strip_prefix('$').and_then(|r| r.split_once('=')) else {
        return Err(fail(format!("\"{text}\" is not of the form $<n>=<value>")));
    };
    let number: u32 = number
        .parse()
        .ok()
        .filter(|n| *n <= SETTING_MAX && !number.starts_with('+'))
        .ok_or_else(|| {
            fail(format!(
                "\"{text}\": the setting number must be 0 to {SETTING_MAX}"
            ))
        })?;
    if value.is_empty() || value.chars().any(char::is_control) {
        return Err(fail(format!(
            "\"{text}\": the value must be non-empty, printable, on one line"
        )));
    }
    Ok((text.to_owned(), number))
}

/// The span of the `index`th string of the array whose value starts at `array`: found in the text, because the TOML
/// reader gives one span for the whole array.
fn element_span(source: &Source<'_>, index: usize, array: &Spanned<Value>) -> Range<usize> {
    let span = array.span();
    let body = source.text.get(span.clone()).unwrap_or("");
    let mut count = 0;
    let mut chars = body.char_indices().peekable();
    // Strings of the array in order: a basic string (`"`) or a literal one (`'`), skipping what is between them.
    while let Some((offset, c)) = chars.next() {
        if c == '#' {
            for (_, next) in chars.by_ref() {
                if next == '\n' {
                    break;
                }
            }
        } else if c == '"' || c == '\'' {
            if count == index {
                return span.start + offset..span.start + offset + 1;
            }
            count += 1;
            while let Some((_, next)) = chars.next() {
                if next == '\\' && c == '"' {
                    chars.next();
                } else if next == c {
                    break;
                }
            }
        }
    }
    span
}
