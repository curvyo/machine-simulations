//! The bottom bar: transport, speed and the view toggles, as icon buttons with tooltips (spec hzak part D, criterion 43).

use bevy_egui::egui;
use machsim_core::stream::{Control, SpeedFactor};

use super::icons::{self, Icon, Look};
use super::theme;
use super::widgets::option;
use crate::camera::View;
use crate::controls::{Intent, SPEED_STEPS, needs};
use crate::model::{Sim, Trail};
use crate::readout;
use crate::setup_panel::LIVE_ONLY;
use crate::stock::StockView;

/// Width of the time text, `00:54.9 / 01:12.4` in monospace.
const TIME_WIDTH: f32 = 140.0;
/// Width of the speed drop-down.
const SPEED_WIDTH: f32 = 64.0;
/// What the groups right of the timeline take: the speed group and the view group with their gaps.
const RIGHT_GROUPS: f32 = 3.0 * theme::ICON_BUTTON
    + SPEED_WIDTH
    + 5.0 * theme::ICON_BUTTON
    + 8.0 * theme::SPACE_S
    + 2.0 * (theme::SPACE_XL + 1.0)
    + 2.0 * theme::SPACE_M;

fn speed_label(step: Option<f64>) -> String {
    readout::speed(step.map_or(SpeedFactor::Max, SpeedFactor::Factor))
}

/// Draws the bar; every click becomes an intent through `ask`.
pub(super) fn show(
    ui: &mut egui::Ui,
    sim: &Sim,
    trail: &Trail,
    stock: &StockView,
    readout_shown: bool,
    ask: &mut impl FnMut(Intent),
) {
    ui.horizontal_centered(|ui| {
        ui.spacing_mut().item_spacing.x = theme::SPACE_S;
        transport(ui, sim, ask);
        group_gap(ui);
        speed(ui, sim, ask);
        group_gap(ui);
        view_buttons(ui, sim, trail, stock, readout_shown, ask);
    });
}

/// A hairline between two groups with the gap of the design system on both sides.
fn group_gap(ui: &mut egui::Ui) {
    ui.add_space(theme::SPACE_XL - theme::SPACE_S);
    let (rect, _) =
        ui.allocate_exact_size(egui::vec2(1.0, theme::GROUP_HAIRLINE), egui::Sense::hover());
    ui.painter().rect_filled(rect, 0.0, theme::LINE);
    ui.add_space(theme::SPACE_XL - theme::SPACE_S);
}

/// An icon button for `intent`, disabled with a reason when the source does not support it; returns whether it was clicked.
fn button(
    ui: &mut egui::Ui,
    sim: &Sim,
    icon: Icon,
    intent: Intent,
    tooltip: &str,
    look: Look,
) -> bool {
    let enabled = needs(intent).is_none_or(|control| sim.supports(control));
    let reason = if enabled { Ok(()) } else { Err(LIVE_ONLY) };
    icons::button(ui, icon, tooltip, look, reason).clicked()
}

/// Play or pause, restart, the timeline slider and the time.
fn transport(ui: &mut egui::Ui, sim: &Sim, ask: &mut impl FnMut(Intent)) {
    if sim.supports(Control::Start) {
        start_stop(ui, sim, ask);
    }
    // A live run has no clock to replay: its Start button is the first one.
    let (icon, name) = if sim.ended && !sim.supports(Control::Start) {
        (Icon::Replay, "Replay (Space)")
    } else if sim.playing {
        (Icon::Pause, "Pause (Space)")
    } else {
        (Icon::Play, "Play (Space)")
    };
    if button(ui, sim, icon, Intent::PlayPause, name, Look::Plain) {
        ask(Intent::PlayPause);
    }
    if button(
        ui,
        sim,
        Icon::Restart,
        Intent::Restart,
        "Restart (Home)",
        Look::Plain,
    ) {
        ask(Intent::Restart);
    }

    let seek = sim.supports(Control::Seek);
    let mut fraction = readout::timeline_fraction(sim);
    let width = (ui.available_width() - RIGHT_GROUPS - TIME_WIDTH - theme::SPACE_S).max(60.0);
    ui.spacing_mut().slider_width = width;
    // The rail stays visible while the slider is disabled (a live run), so that the bar keeps its shape.
    let slider = ui
        .scope(|ui| {
            ui.visuals_mut().widgets.inactive.bg_fill = theme::BG_PRESSED;
            ui.add_enabled(
                seek,
                egui::Slider::new(&mut fraction, 0.0..=1.0).show_value(false),
            )
        })
        .inner;
    if !seek {
        slider.on_disabled_hover_text(LIVE_ONLY);
    } else if slider.drag_stopped() || (slider.changed() && !slider.dragged()) {
        ask(Intent::SeekFraction(fraction));
    }
    ui.allocate_ui_with_layout(
        egui::vec2(TIME_WIDTH, theme::ROW),
        egui::Layout::right_to_left(egui::Align::Center),
        |ui| {
            ui.add(egui::Label::new(theme::mono(readout::time_line(sim))).truncate());
        },
    );
}

/// Start (Space) while a live run waits in Setup or has ended, Stop while it runs (no key).
fn start_stop(ui: &mut egui::Ui, sim: &Sim, ask: &mut impl FnMut(Intent)) {
    if sim.stoppable() {
        let tip = if sim.sender.is_some() {
            "Turns the controller off; the sender is disconnected"
        } else {
            "Stop the run"
        };
        if icons::labelled(ui, Icon::Stop, Some("Stop"), tip, Look::Plain, Ok(())).clicked() {
            ask(Intent::Stop);
        }
    } else if readout::start_stop(sim).is_some() {
        let enabled = if sim.startable() {
            Ok(())
        } else {
            Err("the run cannot start now")
        };
        let tip = if sim.sender.is_some() {
            "Turns the controller on"
        } else {
            "Start the run (Space)"
        };
        if icons::labelled(ui, Icon::Play, Some("Start"), tip, Look::Primary, enabled).clicked() {
            ask(Intent::Start);
        }
    }
}

/// The speed down, the speed drop-down and the speed up.
fn speed(ui: &mut egui::Ui, sim: &Sim, ask: &mut impl FnMut(Intent)) {
    if button(
        ui,
        sim,
        Icon::Slower,
        Intent::SpeedDown,
        "Slower (,)",
        Look::Plain,
    ) {
        ask(Intent::SpeedDown);
    }
    let speed_on = sim.supports(Control::Speed);
    ui.add_enabled_ui(speed_on, |ui| {
        egui::ComboBox::from_id_salt("speed")
            .width(SPEED_WIDTH - theme::ICON)
            .selected_text(readout::speed(sim.speed))
            .show_ui(ui, |ui| {
                for (index, step) in SPEED_STEPS.iter().enumerate() {
                    if option(ui, false, &speed_label(*step)).clicked() {
                        ask(Intent::SpeedStep(index));
                    }
                }
            });
    });
    if button(
        ui,
        sim,
        Icon::Faster,
        Intent::SpeedUp,
        "Faster (.)",
        Look::Plain,
    ) {
        ask(Intent::SpeedUp);
    }
}

/// The trail, stock, frame, isometric and readout buttons: toggles show their state by their background.
fn view_buttons(
    ui: &mut egui::Ui,
    sim: &Sim,
    trail: &Trail,
    stock: &StockView,
    readout_shown: bool,
    ask: &mut impl FnMut(Intent),
) {
    if button(
        ui,
        sim,
        Icon::Trail,
        Intent::ToggleTrail,
        "Trail (T)",
        Look::Toggle(trail.visible),
    ) {
        ask(Intent::ToggleTrail);
    }
    let has_stock = stock.grid.is_some();
    let toggle = icons::button(
        ui,
        Icon::Stock,
        "Stock (S)",
        Look::Toggle(stock.visible),
        if has_stock {
            Ok(())
        } else {
            Err("the server runs without stock")
        },
    );
    if toggle.clicked() {
        ask(Intent::ToggleStock);
    }
    if button(
        ui,
        sim,
        Icon::Frame,
        Intent::Frame,
        "Frame the machine (F)",
        Look::Plain,
    ) {
        ask(Intent::Frame);
    }
    if button(
        ui,
        sim,
        Icon::Iso,
        Intent::View(View::Isometric),
        "Isometric view (0)",
        Look::Plain,
    ) {
        ask(Intent::View(View::Isometric));
    }
    if button(
        ui,
        sim,
        Icon::Readout,
        Intent::TogglePanel,
        "Readout (Tab)",
        Look::Toggle(readout_shown),
    ) {
        ask(Intent::TogglePanel);
    }
}
