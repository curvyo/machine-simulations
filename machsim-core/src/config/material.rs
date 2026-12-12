//! The material file: name, colour and the blank of stock in machine coordinates.

use serde::Deserialize;
use serde::de::IgnoredAny;
use toml::Spanned;

use super::{ConfigError, Source};
use crate::Mm;
use crate::stock::{Stock, StockBox, StockError};

/// Limits of the material file (Proposal, spec ed3f; the cell limits are those of `Stock`).
const COORDINATE: (f64, f64) = (-100_000.0, 100_000.0);
const THICKNESS_MAX: f64 = 1_000.0;
const CELL: (f64, f64) = (0.05, 5.0);

/// A material's values.
#[derive(Clone, Debug, PartialEq)]
pub struct Material {
    /// The material's name.
    pub name: String,
    /// `#rrggbb`.
    pub color: String,
    /// The blank: its top at `[stock] top_z` (default Z 0), its bottom the thickness below.
    pub bounds: StockBox,
    /// The cell size of the heightmap.
    pub cell: Mm,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawMaterial {
    #[serde(rename = "format_version")]
    _format_version: IgnoredAny,
    name: String,
    color: Spanned<String>,
    stock: RawStock,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawStock {
    x0: Spanned<f64>,
    y0: Spanned<f64>,
    x1: Spanned<f64>,
    y1: Spanned<f64>,
    thickness: Spanned<f64>,
    cell: Spanned<f64>,
    top_z: Option<Spanned<f64>>,
}

fn is_colour(text: &str) -> bool {
    text.len() == 7 && text.starts_with('#') && text[1..].chars().all(|c| c.is_ascii_hexdigit())
}

/// Reads a material; `file` is the name the errors carry.
///
/// # Errors
/// The first [`ConfigError`] in file order.
pub fn parse_material(file: &str, text: &str) -> Result<Material, ConfigError> {
    let source = Source::new(file, text);
    let raw: RawMaterial = source.parse()?;
    if !is_colour(raw.color.get_ref()) {
        return Err(source.error(
            &raw.color.span(),
            format!("`color` \"{}\" is not #rrggbb", raw.color.get_ref()),
        ));
    }
    let stock = &raw.stock;
    let x0 = source.within(&stock.x0, "x0", COORDINATE, " mm")?;
    let y0 = source.within(&stock.y0, "y0", COORDINATE, " mm")?;
    let x1 = source.within(&stock.x1, "x1", COORDINATE, " mm")?;
    if x1 <= x0 {
        return Err(source.error(
            &stock.x1.span(),
            format!("`x1` {x1} mm must be greater than `x0` {x0} mm"),
        ));
    }
    let y1 = source.within(&stock.y1, "y1", COORDINATE, " mm")?;
    if y1 <= y0 {
        return Err(source.error(
            &stock.y1.span(),
            format!("`y1` {y1} mm must be greater than `y0` {y0} mm"),
        ));
    }
    let thickness = source.positive(&stock.thickness, "thickness", THICKNESS_MAX, " mm")?;
    let cell = source.within(&stock.cell, "cell", CELL, " mm")?;
    let top_z = match &stock.top_z {
        Some(top) => source.within(top, "top_z", COORDINATE, " mm")?,
        None => 0.0,
    };
    let bounds = StockBox {
        x0: Mm(x0),
        y0: Mm(y0),
        x1: Mm(x1),
        y1: Mm(y1),
        top_z: Mm(top_z),
        bottom_z: Mm(top_z - thickness),
    };
    match Stock::new(bounds, Mm(cell)) {
        Ok(_) => {}
        Err(StockError::TooManyCells { nx, ny }) => {
            return Err(source.error(
                &stock.cell.span(),
                format!("`cell` {cell} mm gives {nx} x {ny} cells; allowed: at most 4 000 000"),
            ));
        }
        Err(error) => return Err(source.error(&stock.thickness.span(), error.to_string())),
    }
    Ok(Material {
        name: raw.name,
        color: raw.color.into_inner(),
        bounds,
        cell: Mm(cell),
    })
}
