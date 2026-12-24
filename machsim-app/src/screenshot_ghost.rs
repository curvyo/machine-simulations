//! The ghost a drag would show, put into the edit state the way the pointer would.

use crate::model::Sim;
use crate::pad_edit::PadEdit;
use crate::pad_pick::{PadKind, drag_pad, pad_of, pads_of};
use crate::stock_edit::StockEdit;
use crate::stock_pick::{DragKind, Limits, drag};

/// The ghost a drag of the pad to `(x, y)` would show, as the pointer would make it.
pub(crate) fn ghost_pad(sim: &Sim, pads: &mut PadEdit, kind: PadKind, (x, y): (f64, f64)) {
    let Some(info) = &sim.info else { return };
    let (Some(travel_x), Some(travel_y)) = (info.travel.first(), info.travel.get(1)) else {
        return;
    };
    let Some(pad) = pad_of(&pads_of(&info.probes), kind) else {
        return;
    };
    let limits = Limits {
        x: *travel_x,
        y: *travel_y,
        threshold: 4.7,
        snap: true,
    };
    let delta = (x - pad.centre.0, y - pad.centre.1);
    let (ghost, guides) = drag_pad(&pad, delta, sim.job.values.stock.as_ref(), &limits);
    pads.selected = Some(kind);
    pads.ghost = Some(ghost);
    pads.guides = guides;
}

/// The ghost a drag of the selected block to `(x, y)` would show, as the pointer would make it.
pub(crate) fn ghost(sim: &Sim, edit: &mut StockEdit, (x, y): (f64, f64)) {
    let (Some(stock), Some(info)) = (sim.job.values.stock, &sim.info) else {
        return;
    };
    let (Some(travel_x), Some(travel_y)) = (info.travel.first(), info.travel.get(1)) else {
        return;
    };
    let limits = Limits {
        x: *travel_x,
        y: *travel_y,
        threshold: 4.7,
        snap: true,
    };
    let delta = (x - stock.x.0, y - stock.y.0);
    let dragged = drag(&stock, DragKind::Move, delta, &limits);
    edit.selected = true;
    edit.ghost = Some(dragged.stock);
    edit.guides = dragged.guides;
    edit.label = Some(DragKind::Move);
}
