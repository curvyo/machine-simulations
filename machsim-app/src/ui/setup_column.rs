//! The setup column of the start screen: the details of the chosen machine with where each value comes from, the controller,
//! what plays, and the sender port (spec s9ke part B criteria 30 to 32, spec 2vw2 part B criteria 28 and 29).

use bevy_egui::egui;

use super::start::{child, focus_stop, id, marker, text_cell};
use super::theme;
use crate::model::Sim;
use crate::start_machines::{Detail, Details, Tag, details_of};
use crate::start_open::{ControllerRow, PlayRow, network_warning};
use crate::start_screen::{Choice, Play, StartScreen};
use machsim_core::open::OpenField;
use machsim_core::stream::Pace;

/// Draws the column inside a scroll area, so that a long list never pushes Open away.
pub(super) fn show(ui: &mut egui::Ui, sim: &Sim, screen: &mut StartScreen) {
    egui::ScrollArea::vertical()
        .id_salt("start-setup-scroll")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = theme::SPACE_XS;
            machine_details(ui, sim, screen);
            tools_section(ui, sim, screen);
            theme::separator(ui);
            controller_section(ui, sim, screen);
            theme::separator(ui);
            play_section(ui, sim, screen);
            if screen.sender_chosen() {
                sender_section(ui, screen);
            }
        });
}

fn machine_details(ui: &mut egui::Ui, sim: &Sim, screen: &mut StartScreen) {
    let Some(row) = screen.selected_row(sim) else {
        ui.label(theme::section("Machine details"));
        return;
    };
    let Details {
        caption,
        name,
        stand_in,
        rows,
    } = details_of(&row, screen.machine.as_deref(), sim);
    ui.add(egui::Label::new(theme::section(&caption)).truncate());
    ui.add(egui::Label::new(theme::title(name)).truncate());
    if let Some(line) = stand_in {
        ui.add(egui::Label::new(theme::small(line)).wrap());
    }
    super::variant_selectors::show(ui, sim, screen, &row);
    let visible = if screen.sender_chosen() { 4.0 } else { 6.0 };
    egui::ScrollArea::vertical()
        .id_salt("start-detail-scroll")
        .max_height(theme::DETAIL_ROW * visible)
        .auto_shrink([false, true])
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            for detail in &rows {
                detail_row(ui, detail);
            }
        });
}

/// The Tools drop-down: the library the Open will use (the machine's own, else the one in use), and the libraries to pick for
/// this Open only. A laser and a placeholder have none (spec a9j7 criterion 32).
fn tools_section(ui: &mut egui::Ui, sim: &Sim, screen: &mut StartScreen) {
    let Some(row) = screen.selected_row(sim) else {
        return;
    };
    let choices = crate::start_tools::choices(sim);
    if !crate::start_tools::can_remember(&row) || choices.is_empty() {
        return;
    }
    let machine = screen.machine.clone();
    let shown =
        crate::start_tools::shown(&row, machine.as_deref(), sim, screen.tools_pick.as_deref());
    let own = crate::start_tools::remembered(&row, machine.as_deref(), sim);
    ui.add_space(theme::SPACE_S);
    ui.horizontal(|ui| {
        text_cell_label(ui, "Tools");
        egui::ComboBox::from_id_salt("start-tools")
            .width(ui.available_width().max(theme::SPACE_XL * 2.0))
            .truncate()
            .selected_text(shown.clone())
            .show_ui(ui, |ui| {
                for name in &choices {
                    let current = *name == shown;
                    if super::widgets::option(ui, current, name).clicked() {
                        // The machine's own library is the default of the Open: picking it asks for nothing more.
                        screen.tools_pick =
                            (own.as_deref() != Some(name.as_str())).then(|| name.clone());
                    }
                }
            });
    });
}

fn text_cell_label(ui: &mut egui::Ui, text: &str) {
    super::widgets::label_cell(
        ui,
        theme::DETAIL_LABEL,
        theme::secondary(text),
        egui::Sense::hover(),
    );
}

fn detail_row(ui: &mut egui::Ui, detail: &Detail) {
    let (rect, _) = ui.allocate_exact_size(
        egui::vec2(ui.available_width(), theme::DETAIL_ROW),
        egui::Sense::hover(),
    );
    let label = egui::Rect::from_min_size(rect.min, egui::vec2(theme::DETAIL_LABEL, rect.height()));
    let tag = egui::Rect::from_min_max(
        egui::pos2(rect.max.x - theme::DETAIL_TAG, rect.min.y),
        rect.max,
    );
    let value = egui::Rect::from_min_max(
        egui::pos2(label.max.x + theme::SPACE_XS, rect.min.y),
        egui::pos2(tag.min.x - theme::SPACE_XS, rect.max.y),
    );
    text_cell(ui, label, theme::secondary(detail.label.clone()), false);
    let value_text = match detail.tag {
        Tag::Assumed => theme::mono(detail.value.clone())
            .italics()
            .color(theme::TEXT_SECONDARY),
        Tag::None => theme::mono(detail.value.clone()).color(theme::TEXT_DISABLED),
        _ => theme::mono(detail.value.clone()),
    };
    // An assumed value is italic and its last glyph leans over the cell's edge: it stands 3 px inside.
    let mut cell = child(ui, value, egui::Layout::right_to_left(egui::Align::Center));
    if matches!(detail.tag, Tag::Assumed) {
        cell.add_space(theme::ITALIC_INSET);
    }
    cell.add(egui::Label::new(value_text).truncate());
    let (text, colour) = match &detail.tag {
        Tag::Source(id) => (id.clone(), theme::TEXT_SECONDARY),
        Tag::Assumed => ("assumed".to_owned(), theme::WARN),
        Tag::File => ("file".to_owned(), theme::TEXT_SECONDARY),
        Tag::Saved => ("saved".to_owned(), theme::TEXT_SECONDARY),
        Tag::None => return,
    };
    text_cell(ui, tag, theme::small(text).color(colour), true);
    if let Some(hover) = &detail.hover {
        let response = ui.interact(
            tag,
            ui.id().with(("tag", &detail.label)),
            egui::Sense::hover(),
        );
        response.on_hover_text(hover);
    }
}

/// A section's header with the red border when the server named it.
fn marked(refused: Option<OpenField>, field: OpenField) -> bool {
    refused == Some(field)
}

fn controller_section(ui: &mut egui::Ui, sim: &Sim, screen: &mut StartScreen) {
    ui.label(theme::section("Controller"));
    let rows = screen.controller_rows(sim);
    let list_id = id("start-controllers");
    let start = ui.cursor().min;
    let refused = screen.refused.as_ref().and_then(|r| r.field);
    ui.spacing_mut().item_spacing.y = 0.0;
    for row in &rows {
        if radio_row(
            ui,
            row.label.as_str(),
            row.state.as_deref(),
            row.selected,
            row.enabled,
            row.tooltip.as_deref(),
        ) {
            screen.choose(row.choice, sim);
            ui.memory_mut(|memory| memory.request_focus(list_id));
        }
    }
    let rect =
        egui::Rect::from_min_max(start, egui::pos2(ui.max_rect().right(), ui.cursor().min.y));
    let (focused, delta) = focus_stop(ui, list_id, rect);
    if focused && delta != 0 {
        move_choice(screen, sim, &rows, delta);
    }
    if marked(refused, OpenField::Controller) {
        error_border(ui, rect);
    }
    ui.add_space(theme::SPACE_XS);
    pace_row(ui, sim, screen, &rows);
}

/// Up and Down: the next enabled controller (or Recording).
fn move_choice(screen: &mut StartScreen, sim: &Sim, rows: &[ControllerRow], delta: i32) {
    let at = rows.iter().position(|row| row.selected);
    let mut i = at;
    loop {
        let next = match (i, delta > 0) {
            (None, true) => Some(0),
            (None, false) => rows.len().checked_sub(1),
            (Some(i), true) => (i + 1 < rows.len()).then_some(i + 1),
            (Some(i), false) => i.checked_sub(1),
        };
        let Some(next) = next else { return };
        if rows[next].enabled {
            screen.choose(rows[next].choice, sim);
            return;
        }
        i = Some(next);
    }
}

fn pace_row(ui: &mut egui::Ui, sim: &Sim, screen: &mut StartScreen, rows: &[ControllerRow]) {
    let Some(Choice::Controller(_)) = screen.choice else {
        return;
    };
    ui.horizontal(|ui| {
        ui.label(theme::secondary("Pace"));
        if screen.pace_is_free(sim) {
            for (pace, text) in [(Pace::RealTime, "Real time"), (Pace::Fast, "Fast")] {
                let on = screen.pace == pace;
                let rich = if on {
                    theme::coloured(text, theme::TEXT_ON_ACCENT)
                } else {
                    egui::RichText::new(text)
                };
                if ui.add(egui::Button::selectable(on, rich)).clicked() {
                    screen.set_pace(pace);
                }
            }
        } else if let Some(fixed) = rows
            .iter()
            .find(|row| row.selected)
            .and_then(|row| row.fixed_pace)
        {
            ui.label(fixed);
        }
    });
}

/// The circle of a radio button, with its dot when it is the chosen one.
fn radio_glyph(ui: &egui::Ui, centre: egui::Pos2, selected: bool, enabled: bool) {
    let (ring, dot) = if enabled {
        (theme::TEXT_SECONDARY, theme::ACCENT)
    } else {
        (theme::TEXT_DISABLED, theme::TEXT_DISABLED)
    };
    ui.painter()
        .circle_stroke(centre, theme::RADIO_RADIUS, egui::Stroke::new(1.3, ring));
    if selected {
        ui.painter().circle_filled(centre, theme::RADIO_DOT, dot);
    }
}

/// A radio row: the circle, the label, the state at the right in the small secondary text.
fn radio_row(
    ui: &mut egui::Ui,
    label: &str,
    state: Option<&str>,
    selected: bool,
    enabled: bool,
    tooltip: Option<&str>,
) -> bool {
    // Not focusable: the list is one stop of the Tab order.
    let sense = if enabled {
        egui::Sense::CLICK
    } else {
        egui::Sense::hover()
    };
    let (rect, response) =
        ui.allocate_exact_size(egui::vec2(ui.available_width(), theme::ROW), sense);
    if response.hovered() && enabled {
        ui.painter().rect_filled(rect, 0.0, theme::BG_HOVER);
    }
    let colour = if enabled {
        theme::TEXT
    } else {
        theme::TEXT_DISABLED
    };
    let centre = rect.left_center() + egui::vec2(theme::RADIO_INSET, 0.0);
    radio_glyph(ui, centre, selected, enabled);
    let state_width = state.map_or(0.0, |_| theme::RADIO_STATE);
    let text = egui::Rect::from_min_max(
        egui::pos2(centre.x + theme::RADIO_LABEL, rect.min.y),
        egui::pos2(rect.max.x - state_width - theme::SPACE_XS, rect.max.y),
    );
    text_cell(ui, text, egui::RichText::new(label).color(colour), false);
    if let Some(state) = state {
        let cell =
            egui::Rect::from_min_max(egui::pos2(rect.max.x - state_width, rect.min.y), rect.max);
        text_cell(
            ui,
            cell,
            theme::small(state).color(if enabled {
                theme::TEXT_SECONDARY
            } else {
                theme::TEXT_DISABLED
            }),
            true,
        );
    }
    let clicked = response.clicked();
    if let Some(tip) = tooltip {
        response.on_hover_text(tip);
    }
    clicked
}

fn play_section(ui: &mut egui::Ui, sim: &Sim, screen: &mut StartScreen) {
    let rows = screen.play_rows(sim);
    let title = if matches!(screen.choice, Some(Choice::Controller(_))) {
        "Play"
    } else {
        "Program"
    };
    ui.label(theme::section(title));
    let list_id = id("start-play");
    let refused = screen.refused.as_ref().and_then(|r| r.field);
    let start = ui.cursor().min;
    ui.spacing_mut().item_spacing.y = 0.0;
    egui::ScrollArea::vertical()
        .id_salt("start-play-scroll")
        .max_height(theme::ROW * 5.0)
        .auto_shrink([false, true])
        .show(ui, |ui| {
            for row in &rows {
                if play_row(ui, row) {
                    match &row.play {
                        Play::Sender => screen.choose_sender(),
                        Play::File(name) => screen.choose_file(name),
                        Play::Nothing => {}
                    }
                    ui.memory_mut(|memory| memory.request_focus(list_id));
                }
            }
        });
    let rect =
        egui::Rect::from_min_max(start, egui::pos2(ui.max_rect().right(), ui.cursor().min.y));
    let (focused, delta) = focus_stop(ui, list_id, rect);
    if focused && delta != 0 {
        move_play(screen, &rows, delta);
    }
    if marked(refused, OpenField::Program) || marked(refused, OpenField::Recording) {
        error_border(ui, rect);
    }
    ui.add_space(theme::SPACE_XS);
    path_field(ui, screen);
}

fn move_play(screen: &mut StartScreen, rows: &[PlayRow], delta: i32) {
    let mut i = rows.iter().position(|row| row.selected);
    loop {
        let next = match (i, delta > 0) {
            (None, true) => Some(0),
            (None, false) => rows.len().checked_sub(1),
            (Some(i), true) => (i + 1 < rows.len()).then_some(i + 1),
            (Some(i), false) => i.checked_sub(1),
        };
        let Some(next) = next else { return };
        if rows[next].enabled {
            match &rows[next].play {
                Play::Sender => screen.choose_sender(),
                Play::File(name) => screen.choose_file(name),
                Play::Nothing => {}
            }
            return;
        }
        i = Some(next);
    }
}

fn play_row(ui: &mut egui::Ui, row: &PlayRow) -> bool {
    let sense = if row.enabled {
        egui::Sense::CLICK
    } else {
        egui::Sense::hover()
    };
    let (rect, response) =
        ui.allocate_exact_size(egui::vec2(ui.available_width(), theme::ROW), sense);
    if row.selected || (response.hovered() && row.enabled) {
        ui.painter().rect_filled(rect, 0.0, theme::BG_HOVER);
    }
    if row.selected {
        marker(ui, rect);
    }
    let colour = if row.enabled {
        theme::TEXT
    } else {
        theme::TEXT_DISABLED
    };
    let text = rect.shrink2(egui::vec2(theme::SPACE_S, 0.0));
    text_cell(
        ui,
        text,
        egui::RichText::new(row.label.clone()).color(colour),
        false,
    );
    let clicked = response.clicked();
    if let Some(tip) = &row.tooltip {
        response.on_hover_text(tip);
    }
    clicked
}

fn path_field(ui: &mut egui::Ui, screen: &mut StartScreen) {
    let refused = screen.refused.as_ref().and_then(|r| r.field);
    let invalid = marked(refused, OpenField::Program) || marked(refused, OpenField::Recording);
    ui.horizontal(|ui| {
        ui.label(theme::secondary("Path"));
        let mut text = screen.path.clone();
        let stroke = egui::Stroke::new(1.5, if invalid { theme::ERROR } else { theme::NONE });
        egui::Frame::NONE
            .stroke(stroke)
            .corner_radius(egui::CornerRadius::same(theme::RADIUS))
            .show(ui, |ui| {
                ui.add(
                    egui::TextEdit::singleline(&mut text)
                        .id(id("start-path"))
                        .desired_width(ui.available_width()),
                );
            });
        if text != screen.path {
            screen.set_path(text);
        }
    });
}

fn sender_section(ui: &mut egui::Ui, screen: &mut StartScreen) {
    theme::separator(ui);
    ui.label(theme::section("Sender port"));
    let problem = screen.tcp_problem();
    let refused = screen.refused.as_ref().and_then(|r| r.field);
    let invalid = problem.is_some() || marked(refused, OpenField::Sender);
    ui.horizontal(|ui| {
        ui.label(theme::secondary("TCP"));
        let mut text = screen.tcp.clone();
        let stroke = egui::Stroke::new(1.5, if invalid { theme::ERROR } else { theme::NONE });
        egui::Frame::NONE
            .stroke(stroke)
            .corner_radius(egui::CornerRadius::same(theme::RADIUS))
            .show(ui, |ui| {
                ui.add(
                    egui::TextEdit::singleline(&mut text)
                        .id(id("start-tcp"))
                        .hint_text(
                            screen
                                .tcp_kept
                                .clone()
                                .unwrap_or_else(|| "127.0.0.1, free port".to_owned()),
                        )
                        .desired_width(ui.available_width()),
                );
            });
        if text != screen.tcp {
            screen.tcp = text;
            screen.refused = None;
        }
    });
    if let Some(problem) = problem {
        ui.add(egui::Label::new(theme::coloured(problem, theme::ERROR)).wrap());
    }
    if check(ui, "start-pty", "Serial device (pty)", &mut screen.pty) {
        screen.refused = None;
    }
    if check(
        ui,
        "start-network",
        "Reachable from the network",
        &mut screen.network,
    ) {
        screen.refused = None;
    }
    if screen.network {
        let address = if screen.tcp.trim().is_empty() {
            "127.0.0.1"
        } else {
            screen.tcp.trim()
        };
        ui.add(egui::Label::new(theme::coloured(network_warning(address), theme::WARN)).wrap());
    }
}

/// A box with its label, a stop of the Tab order named `name`; true when it changed.
fn check(ui: &mut egui::Ui, name: &str, label: &str, value: &mut bool) -> bool {
    let (rect, _) = ui.allocate_exact_size(
        egui::vec2(ui.available_width(), theme::ROW),
        egui::Sense::empty(),
    );
    let response = ui.interact(rect, id(name), egui::Sense::click());
    let boxed = egui::Rect::from_center_size(
        rect.left_center() + egui::vec2(theme::SPACE_S, 0.0),
        egui::Vec2::splat(theme::CHECK_BOX),
    );
    ui.painter().rect_stroke(
        boxed,
        egui::CornerRadius::same(2),
        egui::Stroke::new(1.3, theme::TEXT_SECONDARY),
        egui::StrokeKind::Inside,
    );
    if *value {
        ui.painter().rect_filled(
            boxed.shrink(theme::CHECK_INSET),
            egui::CornerRadius::same(1),
            theme::ACCENT,
        );
    }
    let text = egui::Rect::from_min_max(
        egui::pos2(boxed.max.x + theme::SPACE_S, rect.min.y),
        rect.max,
    );
    text_cell(ui, text, egui::RichText::new(label), false);
    if response.has_focus() {
        theme::focus_ring(ui.painter(), rect);
    }
    if response.clicked() {
        *value = !*value;
        return true;
    }
    false
}

fn error_border(ui: &egui::Ui, rect: egui::Rect) {
    ui.painter().rect_stroke(
        rect.expand(1.0),
        egui::CornerRadius::same(theme::RADIUS),
        egui::Stroke::new(1.5, theme::ERROR),
        egui::StrokeKind::Outside,
    );
}
