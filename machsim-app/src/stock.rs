//! The stock as the stream tells it: the grid of heights folded from `Hello`, `Reset` and `StockDelta`.
//!
//! The app holds no removal logic (spec m585): it only stores the heights the server sends and remembers which
//! cells changed since the mesh last followed them.

use bevy::log::warn;
use bevy::prelude::Resource;
use machsim_core::Mm3;
use machsim_core::stock::{CellRect, Stock};
use machsim_core::stream::ServerMessage;

/// The received stock and what the mesh still has to follow.
#[derive(Resource, Debug)]
pub struct StockView {
    /// The grid, when the server has a stock; kept while the server is away.
    pub grid: Option<Stock>,
    /// Cells changed since the mesh was last updated.
    pub dirty: CellRect,
    /// A new grid arrived: the mesh is built anew.
    pub rebuild: bool,
    /// Shown or hidden; the heights stay either way.
    pub visible: bool,
}

impl Default for StockView {
    fn default() -> Self {
        StockView {
            grid: None,
            dirty: CellRect::EMPTY,
            rebuild: false,
            visible: true,
        }
    }
}

impl StockView {
    /// Folds one stream message; messages without stock content are ignored.
    pub fn apply(&mut self, message: &ServerMessage) {
        match message {
            ServerMessage::Hello { stock, .. } => {
                self.grid = stock.and_then(|info| {
                    let grid = info.flat_stock();
                    if grid.is_none() {
                        warn!(
                            "ignored a stock that does not make its {} x {} grid",
                            info.nx, info.ny
                        );
                    }
                    grid
                });
                self.rebuild = true;
                self.dirty = CellRect::EMPTY;
            }
            ServerMessage::Reset { .. } => {
                if let Some(grid) = &mut self.grid {
                    let top = vec![grid.top(); grid.heights().len()];
                    let full = grid.full();
                    grid.set_cells(full, &top);
                    self.dirty = full;
                }
            }
            ServerMessage::StockDelta {
                i0,
                j0,
                w,
                h,
                heights_um,
                ..
            } => {
                let rect = CellRect {
                    i0: *i0,
                    j0: *j0,
                    w: *w,
                    h: *h,
                };
                let applied = self
                    .grid
                    .as_mut()
                    .is_some_and(|grid| grid.set_cells(rect, heights_um));
                if applied {
                    self.dirty = self.dirty.union(rect);
                } else {
                    warn!("ignored a StockDelta {w} x {h} at ({i0}, {j0}) outside the stock grid");
                }
            }
            _ => {}
        }
    }

    /// The removed volume as the client estimates it from the received heights.
    #[must_use]
    pub fn removed_volume(&self) -> Option<Mm3> {
        self.grid.as_ref().map(Stock::removed_volume)
    }
}
