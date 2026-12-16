//! Which tab the left column shows and whether it is open (spec hzak part D, criterion 43).

use bevy::prelude::Resource;

use crate::gcode_panel::GcodePanel;
use crate::model::Sim;
use crate::ui::theme;

/// A tab of the left column.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum LeftTab {
    /// The job: files, stock, work zero, probes, warnings (`P`).
    #[default]
    Job,
    /// The tool in the spindle and the tool library (`L`).
    Tools,
    /// The program (`G`); only for a run that has one.
    Gcode,
}

impl LeftTab {
    /// The name on the tab.
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            LeftTab::Job => "Job",
            LeftTab::Tools => "Tools",
            LeftTab::Gcode => "G-code",
        }
    }

    /// The key that shows it.
    #[must_use]
    pub fn key(self) -> &'static str {
        match self {
            LeftTab::Job => "P",
            LeftTab::Tools => "L",
            LeftTab::Gcode => "G",
        }
    }
}

/// The left column: open or hidden, the tab it shows, its width.
#[derive(Resource, Clone, Copy, Debug, PartialEq)]
pub struct LeftColumn {
    /// The column is shown.
    pub open: bool,
    /// The tab it shows.
    pub tab: LeftTab,
    /// Its width in points; the drawing keeps it up to date when the user drags the edge.
    pub width: f32,
}

impl Default for LeftColumn {
    fn default() -> Self {
        LeftColumn {
            open: true,
            tab: LeftTab::Job,
            width: theme::LEFT_WIDTH,
        }
    }
}

impl LeftColumn {
    /// The tabs of this run, in order: the program's only when it has one.
    #[must_use]
    pub fn tabs(sim: &Sim) -> Vec<LeftTab> {
        let mut tabs = vec![LeftTab::Job];
        // A laser has no tools (spec qrdr criterion 11).
        if !crate::laser_head::is_laser(sim) {
            tabs.push(LeftTab::Tools);
        }
        if GcodePanel::available(sim) {
            tabs.push(LeftTab::Gcode);
        }
        tabs
    }

    /// The tab that is drawn: the chosen one, or the Job tab when the chosen one is the program of a run without one.
    #[must_use]
    pub fn current(&self, sim: &Sim) -> LeftTab {
        let missing = (self.tab == LeftTab::Gcode && !GcodePanel::available(sim))
            || (self.tab == LeftTab::Tools && crate::laser_head::is_laser(sim));
        if missing { LeftTab::Job } else { self.tab }
    }

    /// Whether the column is open and shows `tab`.
    #[must_use]
    pub fn shows(&self, sim: &Sim, tab: LeftTab) -> bool {
        self.open && self.current(sim) == tab
    }

    /// The key of a tab: shows the tab, or hides the column when that tab is already shown. Nothing for the program of a
    /// run without one.
    pub fn press(&mut self, sim: &Sim, tab: LeftTab) {
        if (tab == LeftTab::Gcode && !GcodePanel::available(sim))
            || (tab == LeftTab::Tools && crate::laser_head::is_laser(sim))
        {
            return;
        }
        if self.shows(sim, tab) {
            self.open = false;
        } else {
            self.show(tab);
        }
    }

    /// Opens the column on `tab` (a click on the tab, or `C` for the tool in the spindle).
    pub fn show(&mut self, tab: LeftTab) {
        self.open = true;
        self.tab = tab;
    }
}
