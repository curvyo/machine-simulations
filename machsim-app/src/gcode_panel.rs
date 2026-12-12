//! The logic of the G-code panel (spec 8s5x): rows, highlight, scrolling to the running line, the click and its
//! status line, as plain values and functions of the folded state; `ui::gcode` only draws them.

use bevy::prelude::{Res, ResMut, Resource, Time};
use machsim_core::stream::Source;

use crate::controls::Intent;
use crate::model::{Connection, Sim};

/// Height of a row in points.
pub const ROW_HEIGHT: f32 = 18.0;
/// Default width of the left column that holds the panel, in points.
pub const DEFAULT_WIDTH: f32 = 320.0;
/// The narrowest and the widest the column can be dragged to.
pub const WIDTH_RANGE: (f32, f32) = (200.0, 600.0);
/// How long the status line shows a message, in seconds.
pub const STATUS_SECONDS: f64 = 3.0;
/// The running line stays inside this many rows around the middle of a panel of at least [`FAR_PANEL`] rows.
pub const MIDDLE_BAND: usize = 3;
/// From this many visible rows on the running line is kept near the middle; a smaller panel only keeps it visible.
pub const FAR_PANEL: usize = 9;

/// The tooltip of the rows of a live run.
pub const LIVE_ONLY: &str = crate::setup_panel::LIVE_ONLY;
/// The tooltip of the rows of a recorded run that has no line markers.
pub const NO_MARKERS: &str = "this run has no line markers";

/// What the panel remembers between frames.
#[derive(Resource, Debug)]
pub struct GcodePanel {
    /// The panel is open (it only shows while the run has a program).
    pub shown: bool,
    /// The panel scrolls with the running line.
    pub follow: bool,
    /// How many rows the panel shows; the drawing sets it each frame.
    pub visible_rows: usize,
    /// The first row the panel shows or is asked to show (0-based).
    pub first_row: usize,
    /// The drawing must move the scroll area to `first_row` in this frame.
    pub scroll_to: bool,
    /// The width of the left column while the panel is open.
    pub width: f32,
    /// The line the user clicked last, for the text of a refusal.
    pub clicked: Option<u32>,
    status: Option<(String, f64)>,
    seen_no_motion: u32,
}

impl Default for GcodePanel {
    fn default() -> Self {
        GcodePanel {
            shown: true,
            follow: true,
            visible_rows: 0,
            first_row: 0,
            scroll_to: false,
            width: DEFAULT_WIDTH,
            clicked: None,
            status: None,
            seen_no_motion: 0,
        }
    }
}

impl GcodePanel {
    /// Whether the run has a program to show.
    #[must_use]
    pub fn available(sim: &Sim) -> bool {
        sim.info.as_ref().is_some_and(|info| info.program.is_some())
    }

    /// Whether the panel is drawn: open, and the run has a program.
    #[must_use]
    pub fn visible(&self, sim: &Sim) -> bool {
        self.shown && GcodePanel::available(sim)
    }

    /// Scrolls to the running line while following: call once per frame after the messages are folded.
    pub fn follow_line(&mut self, sim: &Sim) {
        if !self.follow {
            return;
        }
        let Some(row) = highlighted(sim) else {
            return;
        };
        let first = scroll_target(row, self.first_row, self.visible_rows, sim.program.len());
        if first != self.first_row {
            self.first_row = first;
            self.scroll_to = true;
        }
    }

    /// Takes over the text of a new `Error no_motion` for 3 seconds from `now`.
    pub fn observe(&mut self, sim: &Sim, now: f64) {
        if sim.no_motion != self.seen_no_motion {
            self.seen_no_motion = sim.no_motion;
            let line = self.clicked.unwrap_or(0);
            self.status = Some((
                format!("No moving line at or after {line}"),
                now + STATUS_SECONDS,
            ));
        }
    }

    /// The status line text at `now`, if one is on.
    #[must_use]
    pub fn status(&self, now: f64) -> Option<&str> {
        self.status
            .as_ref()
            .filter(|(_, until)| now < *until)
            .map(|(text, _)| text.as_str())
    }

    /// What a click on row `line` (1-based) asks for: one seek, and nothing for the second click of a double click.
    pub fn click(&mut self, line: u32, double: bool) -> Option<Intent> {
        if double {
            return None;
        }
        self.clicked = Some(line);
        Some(Intent::SeekLine(line))
    }

    /// The scroll area shows `first` as its first row after a frame that did not move it itself: a row other than the
    /// one the panel expected means the user dragged the scroll bar or touched the area, which is a hand scroll.
    pub fn area_showed(&mut self, first: usize) {
        if first != self.first_row {
            self.first_row = first;
            self.user_scrolled();
        }
    }

    /// The user scrolled by hand: the panel stops following until the toggle goes on or `Play` is pressed.
    pub fn user_scrolled(&mut self) {
        self.follow = false;
    }
}

/// Once per frame: the status line and the scroll to the running line.
pub fn follow_gcode(sim: Res<Sim>, time: Res<Time>, mut panel: ResMut<GcodePanel>) {
    panel.observe(&sim, time.elapsed_secs_f64());
    panel.follow_line(&sim);
}

/// The 0-based row of the running line; `None` for line 0 and for a number beyond the program.
#[must_use]
pub fn highlighted(sim: &Sim) -> Option<usize> {
    let line = usize::try_from(sim.line).ok()?.checked_sub(1)?;
    (line < sim.program.len()).then_some(line)
}

/// The first row to show so that `row` is in view: unchanged while it is, else moved so that the row sits in the
/// middle (a panel of fewer than [`FAR_PANEL`] rows only moves until the row is fully visible).
#[must_use]
pub fn scroll_target(row: usize, first: usize, visible: usize, total: usize) -> usize {
    if visible == 0 {
        return first;
    }
    let last_first = total.saturating_sub(visible);
    let first = first.min(last_first);
    let inside = row >= first && row < first + visible;
    if visible < FAR_PANEL {
        return match (row < first, inside) {
            (_, true) => first,
            (true, false) => row,
            (false, false) => (row + 1 - visible).min(last_first),
        };
    }
    let middle = first + visible / 2;
    if inside && row.abs_diff(middle) <= MIDDLE_BAND {
        return first;
    }
    row.saturating_sub(visible / 2).min(last_first)
}

/// The text of a row: tabs as four spaces.
#[must_use]
pub fn row_text(text: &str) -> String {
    text.replace('\t', "    ")
}

/// The width in characters of the numbers column of a program of `total` lines.
#[must_use]
pub fn number_width(total: usize) -> usize {
    total.max(1).to_string().len()
}

/// The row's number right-aligned in `width`.
#[must_use]
pub fn row_number(line: usize, width: usize) -> String {
    format!("{line:>width$}")
}

/// The readout line: `Line: 22`, or `Line: -` for none; `None` before any line was told and without a program.
#[must_use]
pub fn readout_line(sim: &Sim) -> Option<String> {
    (GcodePanel::available(sim) || sim.line_seen).then(|| {
        if sim.line == 0 {
            "Line: -".to_owned()
        } else {
            format!("Line: {}", sim.line)
        }
    })
}

/// The heading of the panel, marked while the server is away (the panel keeps its last content).
#[must_use]
pub fn heading(sim: &Sim) -> String {
    if sim.connection == Connection::Disconnected {
        "G-code (Disconnected)".to_owned()
    } else {
        "G-code".to_owned()
    }
}

/// What the rows say when hovered and a click does nothing: a live run, or a recorded one without line markers.
#[must_use]
pub fn row_tooltip(sim: &Sim) -> Option<&'static str> {
    let info = sim.info.as_ref()?;
    if info.source == Source::Live {
        Some(LIVE_ONLY)
    } else if !sim.supports(machsim_core::stream::Control::SeekLine) {
        Some(NO_MARKERS)
    } else {
        None
    }
}

/// Whether a click on a row seeks.
#[must_use]
pub fn clickable(sim: &Sim) -> bool {
    sim.supports(machsim_core::stream::Control::SeekLine)
}
