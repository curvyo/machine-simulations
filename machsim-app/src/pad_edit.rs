//! Selecting and dragging the touch plate and the tool setter: the state of the pointer and the system that feeds it
//! (spec hzak criterion 28). The geometry is `pad_pick`; what a committed edit means is `job_edit`.

use bevy::input::ButtonInput;
use bevy::math::{Vec2, Vec3};
use bevy::prelude::*;
use machsim_core::job::StockValues;

use crate::camera::OrbitCamera;
use crate::job_edit::{JobIntent, JobUi};
use crate::model::Sim;
use crate::pad_pick::{PadKind, PadShape, drag_pad, hit_pad, pad_of, pads_of, with_pad};
use crate::scene::{UiHover, ViewRect};
use crate::stock_edit::{JobIntents, Pointer, PointerInput, StockEdit, view_of};
use crate::stock_pick::{CLICK_PX, Guide, Limits, SNAP_PX, View};

/// A drag of the selected pad.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PadDrag {
    /// The pad as it was when the drag began.
    pub start: PadShape,
    /// Where the pointer met the pad's plane (machine mm).
    pub grab: Vec2,
    /// Where the cursor was on the screen at the press.
    pub press: Vec2,
    /// The cursor has gone farther than a click allows: from then on the pad follows it.
    pub moved: bool,
}

/// What one frame of the pointer meant for the pads.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct PadOutcome {
    /// The press, the drag or the click belongs to a pad: the stock block does not see it.
    pub claimed: bool,
    /// A drag was released: this pad's new centre.
    pub moved: Option<(PadKind, (f64, f64))>,
}

/// Selection and drag state of the two pads.
#[derive(Resource, Debug, Default, Clone, PartialEq)]
pub struct PadEdit {
    /// The selected pad.
    pub selected: Option<PadKind>,
    /// The drag in progress.
    pub drag: Option<PadDrag>,
    /// The pad as the drag would leave it, drawn translucent until the server answers.
    pub ghost: Option<PadShape>,
    /// The lines the drag snapped to.
    pub guides: Vec<Guide>,
    /// The pointer of this frame belongs to a pad: the stock block's system leaves it alone.
    pub claims: bool,
    /// A press that is a click if the pointer does not move far before the button goes up, and the pad it was on.
    press: Option<(Vec2, Option<PadKind>)>,
}

impl PadEdit {
    /// Ends everything in progress and clears the selection.
    pub fn clear(&mut self) {
        *self = PadEdit::default();
    }

    fn end_drag(&mut self) {
        self.drag = None;
        self.ghost = None;
        self.guides.clear();
    }

    /// Esc: cancels a drag, else clears the selection.
    pub fn escape(&mut self) {
        if self.drag.is_some() {
            self.end_drag();
        } else {
            self.clear();
        }
    }

    /// One frame of the pointer over `pads`.
    pub fn pointer(
        &mut self,
        view: &View,
        pads: &[PadShape],
        stock: Option<&StockValues>,
        travel: ((f64, f64), (f64, f64)),
        input: &PointerInput,
    ) -> PadOutcome {
        let mut outcome = PadOutcome::default();
        if input.pressed && !input.over_ui {
            outcome.claimed |= self.press_at(view, pads, input);
        }
        if let Some(active) = self.drag {
            outcome.claimed = true;
            if input.released {
                let end = self
                    .ghost
                    .filter(|ghost| ghost.centre != active.start.centre)
                    .map(|ghost| (ghost.kind, ghost.centre));
                self.end_drag();
                outcome.moved = end;
            } else if input.held {
                self.follow(view, active, stock, travel, input);
            }
        } else if input.released
            && let Some((cursor, on)) = self.press.take()
        {
            let moved = input
                .cursor
                .is_none_or(|now| now.distance(cursor) > CLICK_PX);
            outcome.claimed |= on.is_some();
            if !moved {
                self.selected = on;
            }
        }
        outcome
    }

    /// Whether the press landed on a pad.
    #[allow(clippy::cast_possible_truncation)]
    fn press_at(&mut self, view: &View, pads: &[PadShape], input: &PointerInput) -> bool {
        let Some(cursor) = input.cursor else {
            return false;
        };
        let hit = hit_pad(view, pads, cursor);
        let pad = hit.and_then(|kind| pad_of(pads, kind));
        if let (Some(pad), true) = (pad, hit.is_some() && hit == self.selected)
            && let Some(grab) = view.on_plane(cursor, pad.top_z as f32)
        {
            self.drag = Some(PadDrag {
                start: pad,
                grab,
                press: cursor,
                moved: false,
            });
            self.press = None;
            return true;
        }
        self.press = Some((cursor, hit));
        hit.is_some()
    }

    #[allow(clippy::cast_possible_truncation)]
    fn follow(
        &mut self,
        view: &View,
        mut active: PadDrag,
        stock: Option<&StockValues>,
        travel: ((f64, f64), (f64, f64)),
        input: &PointerInput,
    ) {
        let Some(cursor) = input.cursor else { return };
        // A press that has not left the click radius is a click: it moves nothing, not even onto a snap line.
        if !active.moved && cursor.distance(active.press) <= CLICK_PX {
            return;
        }
        active.moved = true;
        self.drag = Some(active);
        let top = active.start.top_z as f32;
        let Some(at) = view.on_plane(cursor, top) else {
            return;
        };
        let middle = Vec3::new(
            active.start.centre.0 as f32,
            active.start.centre.1 as f32,
            top,
        );
        let limits = Limits {
            x: travel.0,
            y: travel.1,
            threshold: f64::from(SNAP_PX * view.mm_per_px(middle)),
            snap: !input.alt,
        };
        let delta = (
            f64::from(at.x - active.grab.x),
            f64::from(at.y - active.grab.y),
        );
        let (mut ghost, guides) = drag_pad(&active.start, delta, stock, &limits);
        ghost.centre = (
            (ghost.centre.0 * 1000.0).round() / 1000.0,
            (ghost.centre.1 * 1000.0).round() / 1000.0,
        );
        self.ghost = Some(ghost);
        self.guides = guides;
    }
}

/// The travel in X and Y from `Hello`.
fn travel_of(sim: &Sim) -> Option<((f64, f64), (f64, f64))> {
    let info = sim.info.as_ref()?;
    Some((*info.travel.first()?, *info.travel.get(1)?))
}

/// Mouse: select and drag the plate and the setter; sends the result as a job edit. Runs before the stock block's
/// pointer system and tells it what a pad took.
pub fn pad_pointer(
    buttons: Res<ButtonInput<MouseButton>>,
    keys: Res<ButtonInput<KeyCode>>,
    pointer: Res<Pointer>,
    rect: Res<ViewRect>,
    camera: Res<OrbitCamera>,
    hover: Res<UiHover>,
    sim: Res<Sim>,
    ui: Res<JobUi>,
    mut edit: ResMut<PadEdit>,
    mut stock_edit: ResMut<StockEdit>,
    mut intents: ResMut<JobIntents>,
) {
    let (Some(travel), Some(info), true) = (
        travel_of(&sim),
        sim.info.as_ref(),
        sim.job_editable().is_ok(),
    ) else {
        edit.clear();
        return;
    };
    let pads = pads_of(&info.probes);
    let Some(view) = view_of(&rect, &pointer, &camera) else {
        return;
    };
    let input = PointerInput {
        cursor: pointer.position,
        pressed: buttons.just_pressed(MouseButton::Left),
        held: buttons.pressed(MouseButton::Left),
        released: buttons.just_released(MouseButton::Left),
        alt: keys.pressed(KeyCode::AltLeft) || keys.pressed(KeyCode::AltRight),
        over_ui: hover.pointer,
    };
    let values = ui.current(&sim);
    let outcome = edit.pointer(&view, &pads, values.stock.as_ref(), travel, &input);
    if outcome.claimed {
        // The pad has the pointer: the block is no longer the selection.
        stock_edit.clear();
    }
    edit.claims = outcome.claimed;
    if let Some((kind, centre)) = outcome.moved {
        intents
            .0
            .push(JobIntent::Commit(with_pad(&values, kind, centre)));
    }
}
