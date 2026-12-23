//! The Files section's machine choice (spec s9ke part C): a button with the machine's name and its tag, `file` or `catalog`,
//! that shows the start screen with the machine list focused.

use bevy_egui::egui;

use super::chip::STOP_FIRST;
use super::theme;
use crate::controls::Intent;
use crate::model::Sim;
use crate::start_plugin::run_blocks_open;

/// The tag after the name: a machine of the database is `catalog`, a machine file is `file`.
#[must_use]
pub fn tag(machine: Option<&str>) -> &'static str {
    if machine.is_some_and(|name| name.starts_with("db:")) {
        "catalog"
    } else {
        "file"
    }
}

/// Why the button cannot be pressed now, if it cannot: a live run that runs or holds, or no server.
fn disabled(sim: &Sim) -> Option<&'static str> {
    if sim.info.is_none() || sim.connection != crate::model::Connection::Connected {
        return Some(crate::model::JOB_DISCONNECTED);
    }
    run_blocks_open(sim).then_some(STOP_FIRST)
}

/// Draws the button; a click asks for [`Intent::ChangeMachine`].
pub(super) fn show(ui: &mut egui::Ui, sim: &Sim, ask: &mut impl FnMut(Intent)) {
    let reason = disabled(sim);
    let sense = if reason.is_none() {
        egui::Sense::click()
    } else {
        egui::Sense::hover()
    };
    let (rect, response) =
        ui.allocate_exact_size(egui::vec2(ui.available_width(), theme::ROW), sense);
    let (name, machine) = sim.info.as_ref().map_or_else(
        || ("generic-3axis".to_owned(), None),
        |info| (info.machine.clone(), info.config.machine.clone()),
    );
    let colour = if reason.is_some() {
        theme::TEXT_DISABLED
    } else {
        theme::TEXT
    };
    let fill = if response.hovered() && reason.is_none() {
        theme::BG_HOVER
    } else {
        theme::BG_RAISED
    };
    let painter = ui.painter();
    painter.rect_filled(rect, egui::CornerRadius::same(theme::RADIUS), fill);
    painter.rect_stroke(
        rect,
        egui::CornerRadius::same(theme::RADIUS),
        egui::Stroke::new(1.0, theme::LINE),
        egui::StrokeKind::Inside,
    );
    let chevron_at = rect.right_center() - egui::vec2(theme::CHEVRON_INSET, 0.0);
    super::picker::chevron(painter, chevron_at, false, colour);
    let tag = painter.layout_no_wrap(
        tag(machine.as_deref()).to_owned(),
        theme::font_small(),
        theme::TEXT_SECONDARY,
    );
    let tag_at = chevron_at - egui::vec2(theme::SPACE_M + tag.size().x, tag.size().y / 2.0);
    painter.galley(tag_at, tag, theme::TEXT_SECONDARY);
    // The name is cut before it reaches the tag.
    let room = egui::Rect::from_min_max(
        rect.min + egui::vec2(theme::SPACE_S, 0.0),
        egui::pos2(tag_at.x - theme::SPACE_XS, rect.max.y),
    );
    let text = egui::RichText::new(name).color(colour);
    let focused = response.has_focus();
    // A selectable label would lie over the button and take its click, its hover and its tooltip.
    ui.scope(|ui| {
        ui.style_mut().interaction.selectable_labels = false;
        super::start::text_cell(ui, room, text, false);
    });
    let painter = ui.painter();
    if focused {
        theme::focus_ring(painter, rect);
    }
    if let Some(reason) = reason {
        response.on_hover_text(reason);
    } else if response.clicked() {
        ask(Intent::ChangeMachine);
    }
}
