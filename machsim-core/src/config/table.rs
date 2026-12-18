//! The machine file's optional `[table]`: where the table top is, how big it is and where the travel lies on it.

use serde::Deserialize;
use toml::Spanned;

use super::{ConfigError, Source};
use crate::Mm;
use crate::table::TableSpec;

/// Limits of the `[table]` keys (mm; Proposal, spec mr92).
const COORDINATE: (f64, f64) = (-100_000.0, 100_000.0);
const SIZE_MAX: f64 = 100_000.0;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct RawTable {
    top_z: Option<Spanned<f64>>,
    size: Option<Spanned<Vec<Spanned<f64>>>>,
    offset: Option<Spanned<Vec<Spanned<f64>>>>,
}

/// Two numbers of a key; any other count is an error naming the key.
fn pair<'a>(
    source: &Source<'_>,
    key: &str,
    list: &'a Spanned<Vec<Spanned<f64>>>,
) -> Result<[&'a Spanned<f64>; 2], ConfigError> {
    match list.get_ref().as_slice() {
        [x, y] => Ok([x, y]),
        other => Err(source.error(
            &list.span(),
            format!("`{key}` needs two numbers [X, Y], not {}", other.len()),
        )),
    }
}

/// The values of a `[table]`; `z` is the Z axis' travel (none on a laser, which has no table top).
pub(super) fn table_of(
    source: &Source<'_>,
    raw: &RawTable,
    z: Option<(f64, f64)>,
) -> Result<TableSpec, ConfigError> {
    let top_z = match (&raw.top_z, z) {
        (None, _) => None,
        (Some(top), None) => {
            return Err(source.error(
                &top.span(),
                "`top_z` is only for kind = \"mill\": a laser's bed stays under the sheet",
            ));
        }
        (Some(top), Some((_, max))) => {
            let value = source.within(top, "top_z", COORDINATE, " mm")?;
            if value > max {
                return Err(source.error(
                    &top.span(),
                    format!("`top_z` {value} mm must not be above the Z `travel_max` {max} mm"),
                ));
            }
            Some(Mm(value))
        }
    };
    let size = match &raw.size {
        None => None,
        Some(list) => {
            let [x, y] = pair(source, "size", list)?;
            Some([
                Mm(source.positive(x, "size", SIZE_MAX, " mm")?),
                Mm(source.positive(y, "size", SIZE_MAX, " mm")?),
            ])
        }
    };
    let offset = match (&raw.offset, size) {
        (None, _) => None,
        (Some(list), None) => {
            return Err(source.error(
                &list.span(),
                "`offset` needs `size`: it says where the travel lies on a table of that size",
            ));
        }
        (Some(list), Some(_)) => {
            let [x, y] = pair(source, "offset", list)?;
            Some([
                Mm(source.within(x, "offset", COORDINATE, " mm")?),
                Mm(source.within(y, "offset", COORDINATE, " mm")?),
            ])
        }
    };
    Ok(TableSpec {
        top_z,
        size,
        offset,
    })
}
