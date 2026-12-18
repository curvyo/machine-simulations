//! The material file: name, colour and the blank of stock in machine coordinates.

use serde::Deserialize;
use serde::de::IgnoredAny;
use toml::Spanned;

use super::{ConfigError, Source};
use crate::laser::{DEPTH_PER_DOSE_MAX, KERF_RANGE};
use crate::stock::{Stock, StockBox, StockError};
use crate::{JPerMm2, MaterialLaser, Mm, MmPerJPerMm2};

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
    /// The blank: its top at `[stock] top_z`, its bottom the thickness below. Without `top_z` this is a stock lying at Z 0;
    /// a mill's run uses [`Material::blank_on`].
    pub bounds: StockBox,
    /// The file states `[stock] top_z`.
    pub top_given: bool,
    /// The cell size of the heightmap, or of the dose map when the material has `[laser]`.
    pub cell: Mm,
    /// How the sheet answers a laser beam (spec qrdr part C); `None` for a material a laser cannot work.
    pub laser: Option<MaterialLaser>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawMaterial {
    #[serde(rename = "format_version")]
    _format_version: IgnoredAny,
    name: String,
    color: Spanned<String>,
    stock: RawStock,
    laser: Option<RawLaser>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawLaser {
    kerf: Spanned<f64>,
    mark: Spanned<f64>,
    dark: Spanned<f64>,
    mark_color: Spanned<String>,
    ablate: Option<Spanned<f64>>,
    depth_per_dose: Option<Spanned<f64>>,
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
    let laser = raw
        .laser
        .as_ref()
        .map(|table| laser_of(&source, table))
        .transpose()?;
    // A laser's sheet is a dose map, not a heightmap: its grid is coarsened to its own limit when it is used.
    match Stock::new(bounds, Mm(if laser.is_some() { CELL.1 } else { cell })) {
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
        top_given: stock.top_z.is_some(),
        cell: Mm(cell),
        laser,
    })
}

impl Material {
    /// The blank on a machine whose table top is at `table_top` (a mill; `None` for a laser, whose sheet stays where the
    /// file says): a blank without `top_z` lies on the table, one with it stays (spec mr92 part B).
    #[must_use]
    pub fn blank_on(&self, table_top: Option<Mm>) -> StockBox {
        match table_top {
            Some(top) if !self.top_given => self.bounds.resting_on(top),
            _ => self.bounds,
        }
    }
}

/// A number at or above `min` (the dose keys).
fn at_least(
    source: &Source<'_>,
    value: &Spanned<f64>,
    key: &str,
    min: f64,
) -> Result<f64, ConfigError> {
    let v = *value.get_ref();
    if v.is_finite() && v >= min && v <= DOSE_MAX {
        Ok(v)
    } else {
        Err(source.error(
            &value.span(),
            format!("`{key}` is {v} J/mm²; allowed: {min} to {DOSE_MAX} J/mm²"),
        ))
    }
}

/// The largest dose a key may state (J/mm²).
const DOSE_MAX: f64 = 100_000.0;

fn laser_of(source: &Source<'_>, raw: &RawLaser) -> Result<MaterialLaser, ConfigError> {
    let kerf = source.within(&raw.kerf, "kerf", KERF_RANGE, " mm")?;
    let mark = at_least(source, &raw.mark, "mark", 0.0)?;
    let dark = at_least(source, &raw.dark, "dark", 0.0)?;
    if dark <= mark {
        return Err(source.error(
            &raw.dark.span(),
            format!("`dark` {dark} J/mm² must be above `mark` {mark} J/mm²"),
        ));
    }
    if !is_colour(raw.mark_color.get_ref()) {
        return Err(source.error(
            &raw.mark_color.span(),
            format!(
                "`mark_color` \"{}\" is not #rrggbb",
                raw.mark_color.get_ref()
            ),
        ));
    }
    let (ablate, depth_per_dose) = match (&raw.ablate, &raw.depth_per_dose) {
        (None, None) => (None, None),
        (Some(ablate), Some(per)) => {
            let value = at_least(source, ablate, "ablate", mark)?;
            let per =
                source.positive(per, "depth_per_dose", DEPTH_PER_DOSE_MAX, " mm per J/mm²")?;
            (Some(JPerMm2(value)), Some(MmPerJPerMm2(per)))
        }
        (Some(ablate), None) => {
            return Err(source.error(
                &ablate.span(),
                "`ablate` needs `depth_per_dose`: the depth removed per J/mm² above it",
            ));
        }
        (None, Some(per)) => {
            return Err(source.error(
                &per.span(),
                "`depth_per_dose` needs `ablate`: the dose from which material is removed",
            ));
        }
    };
    Ok(MaterialLaser {
        kerf: Mm(kerf),
        mark: JPerMm2(mark),
        dark: JPerMm2(dark),
        mark_color: raw.mark_color.get_ref().clone(),
        ablate,
        depth_per_dose,
    })
}
