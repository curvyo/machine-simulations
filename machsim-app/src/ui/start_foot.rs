//! The footer of the start screen: the refusal or the "Discard changes?" question, the summary of what Open will do and the
//! Open button.

use bevy_egui::egui;

use super::start::id;
use super::theme;
use crate::controls::Intent;
use crate::model::Sim;
use crate::start_screen::StartScreen;

pub(super) fn show(
    ui: &mut egui::Ui,
    sim: &Sim,
    screen: &mut StartScreen,
    ask: &mut impl FnMut(Intent),
) {
    if screen.discard.is_some() {
        // The same inline question as the Job and Tools tabs ask (hzak criterion 20, a9j7 criterion 20), on the row of the
        // Open button: the footer has room for one row of buttons.
        let (mut answer, mut open) = (None, false);
        egui::Sides::new().show(
            ui,
            |ui| {
                ui.label("Discard changes?");
                if ui.button("Discard").clicked() {
                    answer = Some(Intent::ConfirmDiscard);
                }
                if ui.button("Cancel").clicked() {
                    answer = Some(Intent::CancelDiscard);
                }
            },
            |ui| open = open_row(ui, sim, screen),
        );
        // Open does not answer the question: the plugin leaves a second press of it alone.
        if open {
            ask(Intent::OpenSetup);
        }
        if let Some(intent) = answer {
            ask(intent);
        }
        return;
    }
    if let Some(refused) = &screen.refused {
        ui.add(egui::Label::new(theme::coloured(refused.text.clone(), theme::ERROR)).truncate());
    } else {
        ui.add_space(theme::ROW / 2.0);
    }
    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
        if open_row(ui, sim, screen) {
            ask(Intent::OpenSetup);
        }
    });
}

/// The Open button and the line left of it, in a right-to-left row; true when the button was clicked.
fn open_row(ui: &mut egui::Ui, sim: &Sim, screen: &StartScreen) -> bool {
    let clicked = open_button(ui, sim, screen);
    ui.add_space(theme::SPACE_S);
    ui.add(egui::Label::new(theme::secondary(screen.summary(sim))).truncate());
    clicked
}

/// The Open button; true when it was clicked.
fn open_button(ui: &mut egui::Ui, sim: &Sim, screen: &StartScreen) -> bool {
    let can = screen.can_open(sim);
    let label = if screen.opening { "Opening" } else { "Open" };
    let (rect, button) = ui.allocate_exact_size(
        egui::vec2(theme::OPEN_WIDTH, theme::ROW),
        egui::Sense::hover(),
    );
    // The allocation has no id of ours and is no stop: the stop of the Tab order is an interaction on its rectangle.
    let button = if can {
        ui.interact(rect, id("start-open"), egui::Sense::click())
    } else {
        button
    };
    let fill = match (can, button.is_pointer_button_down_on(), button.hovered()) {
        (false, _, _) => theme::BG_RAISED,
        (true, true, _) | (true, _, true) => theme::ACCENT_FILL_ACTIVE,
        _ => theme::ACCENT_FILL,
    };
    let text = if can {
        theme::TEXT_ON_ACCENT
    } else {
        theme::TEXT_DISABLED
    };
    ui.painter()
        .rect_filled(rect, egui::CornerRadius::same(theme::RADIUS), fill);
    ui.painter().text(
        rect.left_center() + egui::vec2(theme::SPACE_M, 0.0),
        egui::Align2::LEFT_CENTER,
        label,
        theme::font_body(),
        text,
    );
    ui.painter().text(
        rect.right_center() - egui::vec2(theme::SPACE_M, 0.0),
        egui::Align2::RIGHT_CENTER,
        "Enter",
        theme::font_small(),
        text,
    );
    if button.has_focus() {
        theme::focus_ring(ui.painter(), rect);
    }
    if !can
        && !screen.opening
        && let Some(why) = screen.open_blocker(sim)
    {
        // A disabled control says why.
        button.on_hover_text(why);
        return false;
    }
    button.clicked() && can
}
