//! The texts of the Job panel (job choice, stock fields, read-only lines) as plain functions of the folded state
//! (spec hzak, part A).

use machsim_core::job::StockField;

use crate::job_edit::{FIELDS, format_mm};
use crate::model::{Connection, Sim};

/// The tooltip of the stock fields while a run is on its way (the live case is [`crate::model::LIVE_JOB_FIXED`]).
pub const NO_STOCK: &str = "no stock";

/// The heading of the Job section, marked while the server is away.
#[must_use]
pub fn heading(sim: &Sim) -> String {
    if sim.connection == Connection::Disconnected {
        "Job (Disconnected)".to_owned()
    } else {
        "Job".to_owned()
    }
}

/// The job's name with a dot while it has unsaved changes; `untitled` for a job without a file.
#[must_use]
pub fn title(sim: &Sim) -> String {
    let name = sim.job.name.as_deref().unwrap_or("untitled");
    if sim.job.dirty {
        format!("{name} \u{2022}")
    } else {
        name.to_owned()
    }
}

/// The entries of the job choice: the names in `jobs/` and whether each is the one in use.
#[must_use]
pub fn entries(sim: &Sim) -> Vec<(String, bool)> {
    sim.jobs
        .iter()
        .map(|name| (name.clone(), sim.job.name.as_deref() == Some(name.as_str())))
        .collect()
}

/// The title of the stock section: the sheet on a laser, else the stock.
#[must_use]
pub fn stock_title(sim: &Sim) -> &'static str {
    if crate::laser_head::is_laser(sim) {
        "Sheet"
    } else {
        "Stock"
    }
}

/// The rows of the Laser section: label, value and whether the machine file or the catalog entry leaves the value to the
/// simulator (`assumed`). Empty on a mill.
#[must_use]
pub fn laser_rows(sim: &Sim) -> Vec<(&'static str, String, bool)> {
    let Some(info) = &sim.info else {
        return Vec::new();
    };
    let Some(laser) = &info.laser else {
        return Vec::new();
    };
    let assumed = |key: &str| {
        info.laser_assumed.iter().any(|name| name == key)
            || (key == "s_max" && laser.s_max_assumed)
            || (key == "air_assist" && laser.air_assist_assumed)
    };
    let curve = laser.curve.as_ref().map_or_else(
        || "linear".to_owned(),
        |points| format!("{} points", points.len()),
    );
    vec![
        (
            "Power",
            format!("{} W", format_mm(laser.power_w.0)),
            assumed("optical_power_w"),
        ),
        ("S max", format_mm(laser.s_max.0), assumed("s_max")),
        ("Curve", curve, false),
        (
            "Air assist",
            if laser.air_assist { "yes" } else { "no" }.to_owned(),
            assumed("air_assist"),
        ),
    ]
}

/// The rows of the power table in the Laser section: S, watts and counted time in seconds (to 0.01), one per S that burned
/// (spec qrdr criterion 27, the dump's `by_s`).
#[must_use]
pub fn meter_rows(sim: &Sim) -> Vec<[String; 3]> {
    sim.meter
        .by_s
        .iter()
        .map(|row| {
            // Counted times are far below 2^53 ns.
            #[allow(clippy::cast_precision_loss)]
            let seconds = row.time_ns.0 as f64 / 1e9;
            [
                row.s.to_string(),
                format_mm((row.watts.0 * 1000.0).round() / 1000.0),
                format!("{seconds:.2}"),
            ]
        })
        .collect()
}

/// The line under the power table: counted beam time and energy; `None` before the beam burned.
#[must_use]
pub fn meter_total(sim: &Sim) -> Option<String> {
    if sim.meter.beam_ns.0 == 0 {
        return None;
    }
    #[allow(clippy::cast_precision_loss)]
    let seconds = sim.meter.beam_ns.0 as f64 / 1e9;
    Some(format!(
        "Beam {seconds:.2} s \u{b7} {:.1} J",
        sim.meter.energy_j.0
    ))
}

/// The label of a stock field.
#[must_use]
pub fn label(field: StockField) -> &'static str {
    match field {
        StockField::X => "X",
        StockField::Y => "Y",
        StockField::Length => "Length",
        StockField::Width => "Width",
        StockField::Thickness => "Thickness",
    }
}

/// The five fields with their values in the shortest form up to three decimals; `None` without a stock.
#[must_use]
pub fn stock_fields(sim: &Sim) -> Option<[(StockField, &'static str, String); 5]> {
    let stock = sim.job.values.stock.as_ref()?;
    Some(FIELDS.map(|field| (field, label(field), format_mm(field.get(stock).0))))
}

/// `Top Z -2`.
#[must_use]
pub fn top_line(sim: &Sim) -> Option<String> {
    let stock = sim.job.values.stock.as_ref()?;
    Some(format!("Top Z {}", format_mm(stock.top_z.0)))
}

/// `Cell 0.15 mm`.
#[must_use]
pub fn cell_line(sim: &Sim) -> Option<String> {
    sim.job
        .cell
        .map(|cell| format!("Cell {} mm", format_mm(cell.0)))
}

/// The label of the dimension chip drawn beside a block that is being dragged: `X 73  Y 40` for a move, `L 200` for an
/// edge, `L 200  W 90` for a corner.
#[must_use]
pub fn dimension_label(
    kind: crate::stock_pick::DragKind,
    stock: &machsim_core::job::StockValues,
) -> String {
    use crate::stock_pick::{DragKind, Handle};
    let length = format!("L {}", format_mm(stock.length.0));
    let width = format!("W {}", format_mm(stock.width.0));
    match kind {
        DragKind::Move => format!("X {}  Y {}", format_mm(stock.x.0), format_mm(stock.y.0)),
        DragKind::Resize(Handle::East | Handle::West) => length,
        DragKind::Resize(Handle::North | Handle::South) => width,
        DragKind::Resize(_) => format!("{length}  {width}"),
    }
}
