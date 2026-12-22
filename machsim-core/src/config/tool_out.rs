//! Writes a tool library: the canonical text of the values, and the edit of the text of a file that exists, which keeps its
//! comments, blank lines and key order (spec a9j7, Frage w9dg B). Pure: the caller reads and writes the file.

use toml_edit::{DocumentMut, Item, Table, Value};

use crate::stream::{LibraryValues, ToolInfo, ToolShape};

/// Two values of a key that differ by no more than this are the same value (mm, degrees): the file's text is then left alone.
const VALUE_TOLERANCE: f64 = 1e-9;

/// A number in its shortest form: a whole value without a decimal point, as the shipped files write them.
fn number(value: f64) -> String {
    // A diameter is far below the range in which f64 holds every whole number.
    #[allow(clippy::cast_possible_truncation)]
    if value.fract() == 0.0 && value.abs() < 1e12 {
        return (value as i64).to_string();
    }
    format!("{value}")
}

/// A TOML basic string.
fn quoted(text: &str) -> String {
    let mut out = String::from("\"");
    for c in text.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            c if c.is_control() => {
                let escape = format!("\\u{:04X}", u32::from(c));
                out.push_str(&escape);
            }
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

fn kind_name(kind: ToolShape) -> &'static str {
    match kind {
        ToolShape::Flat => "flat",
        ToolShape::Ball => "ball",
        ToolShape::V => "v",
    }
}

/// The keys of one tool in the order of `docs/config-formats.md` with their TOML text; an unset optional key and a `gauge_length`
/// of 0 are left out, `angle` only for a V.
fn keys(tool: &ToolInfo) -> Vec<(&'static str, String)> {
    let mut out = vec![
        ("number", tool.number.0.to_string()),
        ("name", quoted(tool.name.as_deref().unwrap_or(""))),
        ("kind", quoted(kind_name(tool.kind))),
        ("diameter", number(tool.diameter.0)),
    ];
    if let (ToolShape::V, Some(angle)) = (tool.kind, tool.angle) {
        out.push(("angle", number(angle.0)));
    }
    if let Some(flutes) = tool.flutes {
        out.push(("flutes", flutes.to_string()));
    }
    if let Some(length) = tool.length {
        out.push(("length", number(length.0)));
    }
    if tool.gauge_length.0 > 0.0 {
        out.push(("gauge_length", number(tool.gauge_length.0)));
    }
    out
}

fn sorted(library: &LibraryValues) -> Vec<&ToolInfo> {
    let mut tools: Vec<&ToolInfo> = library.tools.iter().collect();
    tools.sort_by_key(|tool| tool.number);
    tools
}

/// The canonical file of `library`: `format_version = 1`, the name, the tools in number order, the keys in the order of the
/// format description.
#[must_use]
pub fn tools_toml(library: &LibraryValues) -> String {
    let mut out = format!("format_version = 1\nname = {}\n", quoted(&library.name));
    for tool in sorted(library) {
        out.push_str("\n[[tool]]\n");
        for (key, value) in keys(tool) {
            out.extend([key, " = ", &value, "\n"]);
        }
    }
    out
}

/// The text of the file `old` with the values of `library` in it: only the keys whose values differ change, a tool the library
/// lacks goes with the comments directly above its table, a new tool is appended after the last one in the style of the file.
///
/// # Errors
/// `old` is not TOML with `[[tool]]` tables; the caller writes [`tools_toml`] instead.
pub fn tools_toml_into(old: &str, library: &LibraryValues) -> Result<String, String> {
    let mut document: DocumentMut = old.parse().map_err(|error| format!("{error}"))?;
    set_text(document.as_table_mut(), "name", &library.name);
    let tables = document
        .get_mut("tool")
        .and_then(Item::as_array_of_tables_mut)
        .ok_or_else(|| "no [[tool]] tables".to_owned())?;
    // The blank line a table has above it, if the file keeps one there.
    let spaced = tables
        .iter()
        .last()
        .and_then(|table| table.decor().prefix())
        .and_then(|prefix| prefix.as_str())
        .is_some_and(|prefix| prefix.starts_with('\n') || prefix.starts_with("\r\n"));
    let mut at = 0;
    while at < tables.len() {
        let number = tables.get(at).and_then(|table| integer(table, "number"));
        match number.and_then(|number| {
            library
                .tools
                .iter()
                .find(|t| i64::from(t.number.0) == number)
        }) {
            Some(tool) => {
                if let Some(table) = tables.get_mut(at) {
                    edit_table(table, tool);
                }
                at += 1;
            }
            None => {
                tables.remove(at);
            }
        }
    }
    let present: Vec<i64> = tables
        .iter()
        .filter_map(|table| integer(table, "number"))
        .collect();
    for tool in sorted(library) {
        if !present.contains(&i64::from(tool.number.0)) {
            tables.push(new_table(tool, spaced));
        }
    }
    Ok(document.to_string())
}

fn integer(table: &Table, key: &str) -> Option<i64> {
    table.get(key).and_then(Item::as_integer)
}

/// The value of `key` as a number, whether the file wrote it as an integer or with a decimal point.
fn float(table: &Table, key: &str) -> Option<f64> {
    let item = table.get(key)?;
    #[allow(clippy::cast_precision_loss)]
    item.as_float()
        .or_else(|| item.as_integer().map(|i| i as f64))
}

/// Sets `key` to `text`, keeping the comment after the old value; an equal value is not touched.
fn set_text(table: &mut Table, key: &str, text: &str) {
    if table.get(key).and_then(Item::as_str) == Some(text) {
        return;
    }
    replace(table, key, Value::from(text));
}

fn set_number(table: &mut Table, key: &str, wanted: Option<f64>) {
    match (float(table, key), wanted) {
        (Some(old), Some(new)) if (old - new).abs() <= VALUE_TOLERANCE => {}
        (_, Some(new)) => replace(table, key, number_value(new)),
        (Some(_), None) => {
            table.remove(key);
        }
        (None, None) => {}
    }
}

fn number_value(value: f64) -> Value {
    // As `number`: a whole value is an integer in the file.
    #[allow(clippy::cast_possible_truncation)]
    if value.fract() == 0.0 && value.abs() < 1e12 {
        Value::from(value as i64)
    } else {
        Value::from(value)
    }
}

fn replace(table: &mut Table, key: &str, mut value: Value) {
    if let Some(old) = table.get(key).and_then(Item::as_value) {
        *value.decor_mut() = old.decor().clone();
    }
    table.insert(key, Item::Value(value));
}

fn edit_table(table: &mut Table, tool: &ToolInfo) {
    set_text(table, "name", tool.name.as_deref().unwrap_or(""));
    set_text(table, "kind", kind_name(tool.kind));
    set_number(table, "diameter", Some(tool.diameter.0));
    set_number(
        table,
        "angle",
        tool.angle
            .filter(|_| tool.kind == ToolShape::V)
            .map(|a| a.0),
    );
    set_whole(table, "flutes", tool.flutes);
    set_number(table, "length", tool.length.map(|l| l.0));
    // An unset gauge length and a gauge length of 0 are the same tool: a key that says 0 stays, a missing key stays missing.
    let gauge = tool.gauge_length.0;
    if gauge > 0.0 || float(table, "gauge_length").is_some_and(|old| old.abs() > VALUE_TOLERANCE) {
        set_number(table, "gauge_length", (gauge > 0.0).then_some(gauge));
    }
}

fn set_whole(table: &mut Table, key: &str, wanted: Option<u32>) {
    match (integer(table, key), wanted) {
        (Some(old), Some(new)) if old == i64::from(new) => {}
        (_, Some(new)) => replace(table, key, Value::from(i64::from(new))),
        (Some(_), None) => {
            table.remove(key);
        }
        (None, None) => {}
    }
}

fn new_table(tool: &ToolInfo, spaced: bool) -> Table {
    let mut table = Table::new();
    for (key, text) in keys(tool) {
        // The text is TOML already; parsing it back gives the value with the default decoration.
        if let Ok(value) = text.parse::<Value>() {
            table.insert(key, Item::Value(value));
        }
    }
    if spaced {
        table.decor_mut().set_prefix("\n");
    }
    table
}
