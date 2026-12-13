//! The bottom bar: transport, speed, trail, stock, frame, view and readout buttons.

use bevy_egui::egui;
use machsim_core::stream::{Control, SpeedFactor};

use crate::camera::View;
use crate::controls::{Intent, SPEED_STEPS, needs};
use crate::gcode_panel::GcodePanel;
use crate::model::{Sim, Trail};
use crate::readout;
use crate::setup_panel::LIVE_ONLY;
use crate::stock::StockView;

fn speed_label(step: Option<f64>) -> String {
    readout::speed(step.map_or(SpeedFactor::Max, SpeedFactor::Factor))
}

/// Draws the bar; every click becomes an intent through `ask`.
pub(super) fn show(
    ui: &mut egui::Ui,
    sim: &Sim,
    trail: &Trail,
    stock: &StockView,
    ask: &mut impl FnMut(Intent),
) {
    ui.horizontal(|ui| {
        transport(ui, sim, ask);
        speed(ui, sim, ask);
        view_buttons(ui, sim, trail, stock, ask);
    });
}

/// A button for `intent`, disabled with a hint when the source does not support it.
fn button(ui: &mut egui::Ui, sim: &Sim, text: &str, intent: Intent, key: &str) -> egui::Response {
    let enabled = needs(intent).is_none_or(|control| sim.supports(control));
    let response = ui
        .add_enabled(enabled, egui::Button::new(text))
        .on_hover_text(key);
    if enabled {
        response
    } else {
        response.on_disabled_hover_text(LIVE_ONLY)
    }
}

/// Play or pause, restart, the timeline slider and the time.
fn transport(ui: &mut egui::Ui, sim: &Sim, ask: &mut impl FnMut(Intent)) {
    if sim.supports(Control::Start) {
        start_stop(ui, sim, ask);
    }
    // A live run has no clock to replay: its Start button is the first one.
    let play = if sim.ended && !sim.supports(Control::Start) {
        "replay"
    } else if sim.playing {
        "pause"
    } else {
        "play"
    };
    if button(ui, sim, play, Intent::PlayPause, "Space").clicked() {
        ask(Intent::PlayPause);
    }
    if button(ui, sim, "restart", Intent::Restart, "Home").clicked() {
        ask(Intent::Restart);
    }

    let seek = sim.supports(Control::Seek);
    let mut fraction = readout::timeline_fraction(sim);
    let slider = ui.add_enabled(
        seek,
        egui::Slider::new(&mut fraction, 0.0..=1.0).show_value(false),
    );
    if !seek {
        slider.on_disabled_hover_text(LIVE_ONLY);
    } else if slider.drag_stopped() || (slider.changed() && !slider.dragged()) {
        ask(Intent::SeekFraction(fraction));
    }
    ui.monospace(readout::time_line(sim));
}

/// Start (Space) while a live run waits in Setup or has ended, Stop while it runs (no key).
fn start_stop(ui: &mut egui::Ui, sim: &Sim, ask: &mut impl FnMut(Intent)) {
    if sim.stoppable() {
        if ui.button("Stop").clicked() {
            ask(Intent::Stop);
        }
    } else if readout::start_stop(sim).is_some() {
        let start = ui
            .add_enabled(
                sim.startable(),
                egui::Button::new(egui::RichText::new("Start").color(egui::Color32::WHITE))
                    .fill(super::ACCENT_FILL),
            )
            .on_hover_text("Space");
        if start.clicked() {
            ask(Intent::Start);
        }
    }
}

/// The speed down, the speed drop-down and the speed up.
fn speed(ui: &mut egui::Ui, sim: &Sim, ask: &mut impl FnMut(Intent)) {
    ui.separator();
    if button(ui, sim, "-", Intent::SpeedDown, "[").clicked() {
        ask(Intent::SpeedDown);
    }
    let speed_on = sim.supports(Control::Speed);
    ui.add_enabled_ui(speed_on, |ui| {
        egui::ComboBox::from_id_salt("speed")
            .selected_text(readout::speed(sim.speed))
            .show_ui(ui, |ui| {
                for (index, step) in SPEED_STEPS.iter().enumerate() {
                    if ui.selectable_label(false, speed_label(*step)).clicked() {
                        ask(Intent::SpeedStep(index));
                    }
                }
            });
    });
    if button(ui, sim, "+", Intent::SpeedUp, "]").clicked() {
        ask(Intent::SpeedUp);
    }
}

/// The trail, stock, frame, isometric and readout buttons.
fn view_buttons(
    ui: &mut egui::Ui,
    sim: &Sim,
    trail: &Trail,
    stock: &StockView,
    ask: &mut impl FnMut(Intent),
) {
    ui.separator();
    let trail_text = if trail.visible {
        "hide trail"
    } else {
        "show trail"
    };
    if button(ui, sim, trail_text, Intent::ToggleTrail, "T").clicked() {
        ask(Intent::ToggleTrail);
    }
    let mut shown = stock.visible;
    let has_stock = stock.grid.is_some();
    let toggle = ui
        .add_enabled(has_stock, egui::Checkbox::new(&mut shown, "stock"))
        .on_hover_text("S");
    if !has_stock {
        toggle.on_disabled_hover_text("the server runs without stock");
    } else if toggle.changed() {
        ask(Intent::ToggleStock);
    }
    if button(ui, sim, "frame", Intent::Frame, "F").clicked() {
        ask(Intent::Frame);
    }
    if button(ui, sim, "iso", Intent::View(View::Isometric), "0").clicked() {
        ask(Intent::View(View::Isometric));
    }
    if button(ui, sim, "readout", Intent::TogglePanel, "Tab").clicked() {
        ask(Intent::TogglePanel);
    }
    gcode_button(ui, sim, ask);
}

/// The button that shows or hides the G-code panel; disabled for a run without a program.
fn gcode_button(ui: &mut egui::Ui, sim: &Sim, ask: &mut impl FnMut(Intent)) {
    let has_program = GcodePanel::available(sim);
    let response = ui
        .add_enabled(has_program, egui::Button::new("G-code"))
        .on_hover_text("G");
    if !has_program {
        response.on_disabled_hover_text("this run has no program");
    } else if response.clicked() {
        ask(Intent::ToggleGcode);
    }
}
