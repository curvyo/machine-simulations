//! The stock and the laser's sheet a run starts with, from the flags, the job and the material.

use machsim_core::config::Material;
use machsim_core::dose::LaserSheet;
use machsim_core::job::{StockValues, effective_cell, stock_outside_travel};
use machsim_core::stock::{DEFAULT_CELL, Stock, StockBox, StockError};
use machsim_core::stream::{ConfigNames, WarningCode, WarningLine};
use machsim_core::{Axis, Machine, Mm};

use crate::setup::Request;

/// One `stock_outside_travel` warning when the stock's footprint leaves the travel.
pub(crate) fn travel_warning(machine: &Machine, stock: Option<&Stock>) -> Option<WarningLine> {
    let bounds = stock?.bounds();
    let travel = |index: u8| {
        machine
            .axis(Axis(index))
            .map(|axis| (axis.travel_min, axis.travel_max))
    };
    let axes = stock_outside_travel(&bounds, travel(0)?, travel(1)?);
    (!axes.is_empty()).then(|| WarningLine {
        code: WarningCode::StockOutsideTravel,
        text: format!(
            "the stock lies outside the travel along {}",
            axes.join(" and ")
        ),
    })
}

/// One `stock_in_table` warning when a mill's stock has its bottom below the table top.
pub(crate) fn table_warning(machine: &Machine, stock: Option<&Stock>) -> Option<WarningLine> {
    let top = machine.table().top_z?.0;
    let bottom = stock?.bounds().bottom_z.0;
    let depth = top - bottom;
    (depth > machsim_core::table_run::TOLERANCE).then(|| WarningLine {
        code: WarningCode::StockInTable,
        text: format!(
            "The stock's bottom Z {} is {} mm below the table top {}",
            number(bottom),
            number(depth),
            number(top)
        ),
    })
}

/// A number with at most three decimals and no trailing zeros.
fn number(value: f64) -> String {
    let text = format!("{value:.3}");
    text.trim_end_matches('0').trim_end_matches('.').to_owned()
}

/// The stock and its job values: `--no-stock`, else the flags' box and cell over the job's over the material's over
/// the default (Frage zfyz). A job's block gets a coarser cell when its grid would be too large.
pub(crate) fn stock(
    request: &Request,
    material: Option<&Material>,
    job: Option<StockValues>,
    (blank, table_top, laser): (StockBox, Option<Mm>, bool),
) -> Result<(Option<Stock>, Option<StockValues>), String> {
    if request.no_stock {
        return Ok((None, None));
    }
    // A laser's heightmap only carries the sheet's box; its dose map has its own cell (`sheet_of`).
    let blank_cell = if laser {
        LASER_GEOMETRY_CELL
    } else {
        material.map_or(DEFAULT_CELL, |m| m.cell)
    };
    // A laser preset states the fine dose cell (0.1 mm), which a mill ignores and cannot afford on a 300 x 200 mm sheet:
    // with no `--cell` its heightmap gets a coarser one, as a job's block does.
    let fine_material = material.is_some_and(|m| m.laser.is_some());
    let coarsen = |bounds: &StockBox| {
        if fine_material && request.cell.is_none() {
            effective_cell(bounds, blank_cell)
        } else {
            blank_cell
        }
    };
    // The box of `--stock` states no Z: it lies on a mill's table.
    let flag = request
        .stock
        .map(|bounds| table_top.map_or(bounds, |top| bounds.resting_on(top)));
    let (bounds, values, cell) = match (flag, job) {
        (Some(bounds), _) => (bounds, StockValues::from_box(&bounds), coarsen(&bounds)),
        (None, Some(values)) => {
            let bounds = values.to_box();
            (bounds, values, effective_cell(&bounds, blank_cell))
        }
        (None, None) => (blank, StockValues::from_box(&blank), coarsen(&blank)),
    };
    let cell = if laser {
        cell
    } else {
        request.cell.unwrap_or(cell)
    };
    // A cell the user chose with `--cell` keeps the m585 limits; the cell of a job's block may be coarser.
    let built = if request.cell.is_some() && !laser {
        Stock::new(bounds, cell)
    } else {
        Stock::new_coarse(bounds, cell)
    };
    built
        .map(|stock| (Some(stock), Some(values)))
        .map_err(|error| {
            let flag = match error {
                StockError::Cell(_) => "--cell",
                StockError::TooManyCells { .. } => "--stock and --cell",
                _ if request.stock.is_some() => "--stock",
                _ => "job stock",
            };
            format!("{flag}: {error}")
        })
}

/// The cell of the heightmap that only carries a laser's sheet box (mm); nothing is drawn from it.
const LASER_GEOMETRY_CELL: Mm = Mm(2.0);

/// A laser's sheet: the stock's box with the material's `[laser]`. A laser run with a material that has no `[laser]` is an
/// error naming the material (spec qrdr criterion 18); `--cell` asks for the dose cell.
pub(crate) fn sheet_of(
    request: &Request,
    names: &ConfigNames,
    material: Option<&Material>,
    stock: Option<&Stock>,
    machine: &Machine,
) -> Result<Option<LaserSheet>, String> {
    if machine.laser().is_none() {
        return Ok(None);
    }
    let Some(material) = material else {
        return Ok(None);
    };
    let Some(laser) = &material.laser else {
        let name = names.material.as_deref().unwrap_or(&material.name);
        return Err(format!(
            "material `{name}` has no `[laser]` table; a laser run needs one (kerf, mark, dark, mark_color)"
        ));
    };
    Ok(stock.map(|stock| {
        LaserSheet::new(
            stock.bounds(),
            request.cell.unwrap_or(material.cell),
            laser.clone(),
            &material.color,
        )
    }))
}
