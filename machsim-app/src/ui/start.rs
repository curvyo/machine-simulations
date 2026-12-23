//! The start screen (spec s9ke part B): a sheet over the dimmed view with the recent setups, the machine list and the setup
//! of the run, and the Open button. It draws the state of [`StartScreen`]; every click changes that state or becomes an intent.

use bevy_egui::egui;

use super::machine_column;
use super::setup_column;
use super::theme;
use crate::controls::Intent;
use crate::model::Sim;
use crate::start_open::{recent_lines, recent_missing};
use crate::start_screen::StartScreen;

/// The widgets that treat Enter as "Open" when they have the focus.
const OPENERS: [&str; 6] = [
    "start-recent",
    "start-search",
    "start-machines",
    "start-controllers",
    "start-play",
    "start-path",
];

/// The id of the widget of that name in the Tab order.
#[must_use]
pub fn id(name: &str) -> egui::Id {
    egui::Id::new(name)
}

/// Where the frame before keeps whether a text field other than the search has the keyboard.
fn editing_key() -> egui::Id {
    id("start-editing")
}

/// Draws the screen when it is shown; returns the sheet's rectangle.
pub fn show(
    ctx: &egui::Context,
    sim: &Sim,
    screen: &mut StartScreen,
    ask: &mut impl FnMut(Intent),
) -> Option<egui::Rect> {
    if !screen.shown {
        return None;
    }
    let viewport = ctx.viewport_rect();
    ctx.layer_painter(egui::LayerId::new(egui::Order::Middle, "start-dim".into()))
        .rect_filled(viewport, 0.0, theme::scrim());
    let size = egui::vec2(
        theme::SHEET.x.min(viewport.width() - 2.0 * theme::SPACE_M),
        theme::SHEET
            .y
            .min(viewport.height() - theme::SHEET_TOP - theme::SPACE_M),
    );
    let top = ((viewport.height() - size.y) / 2.0).max(theme::SHEET_TOP);
    let rect = egui::Rect::from_min_size(
        egui::pos2(viewport.center().x - size.x / 2.0, viewport.min.y + top),
        size,
    );
    // Read before the sheet is drawn: a drop-down that Esc closes must not close the screen too. egui drops the focus of a
    // text field at the start of the frame the Esc arrives in, so whether a field (other than the search) had it comes
    // from the frame before.
    let escape_is_theirs = egui::Popup::is_any_open(ctx)
        || ctx.data(|data| data.get_temp(editing_key()).unwrap_or(false));
    egui::Area::new("start-sheet".into())
        .order(egui::Order::Foreground)
        .fixed_pos(rect.min)
        .show(ctx, |ui| {
            egui::Frame::NONE
                .fill(theme::BG_PANEL)
                .stroke(egui::Stroke::new(1.0, theme::LINE))
                .corner_radius(egui::CornerRadius::same(theme::RADIUS))
                .show(ui, |ui| {
                    ui.set_min_size(size);
                    ui.set_max_size(size);
                    ui.spacing_mut().item_spacing = theme::ITEM_SPACING;
                    // A label on a row would take the click and the hover of the row.
                    ui.style_mut().interaction.selectable_labels = false;
                    sheet(ui, sim, screen, ask);
                });
        });
    keys(ctx, sim, screen, ask, escape_is_theirs);
    let editing = ctx.egui_wants_keyboard_input()
        && ctx.memory(egui::Memory::focused) != Some(id("start-search"));
    ctx.data_mut(|data| data.insert_temp(editing_key(), editing));
    Some(rect)
}

fn sheet(ui: &mut egui::Ui, sim: &Sim, screen: &mut StartScreen, ask: &mut impl FnMut(Intent)) {
    let full = ui.max_rect();
    let header = egui::Rect::from_min_size(
        full.min,
        egui::vec2(full.width(), theme::ROW + theme::SPACE_M),
    );
    let footer =
        egui::Rect::from_min_max(egui::pos2(full.min.x, full.max.y - theme::FOOTER), full.max);
    let body = egui::Rect::from_min_max(header.left_bottom(), footer.right_top());
    cell(ui, header, |ui| head(ui, sim, screen));
    hairline(ui, header.left_bottom(), full.width());
    hairline(ui, footer.left_top(), full.width());
    let recent_width = theme::RECENT_WIDTH.min(body.width() * 0.22);
    let setup_width = theme::SETUP_WIDTH.min(body.width() * 0.36);
    let recent = egui::Rect::from_min_size(body.min, egui::vec2(recent_width, body.height()));
    let setup =
        egui::Rect::from_min_max(egui::pos2(body.max.x - setup_width, body.min.y), body.max);
    let machines = egui::Rect::from_min_max(
        egui::pos2(recent.max.x, body.min.y),
        egui::pos2(setup.min.x, body.max.y),
    );
    for x in [recent.max.x, setup.min.x] {
        ui.painter()
            .vline(x, body.y_range(), egui::Stroke::new(1.0, theme::LINE));
    }
    cell(ui, recent.shrink(theme::SPACE_M), |ui| {
        recent_column(ui, sim, screen, ask);
    });
    cell(ui, machines.shrink(theme::SPACE_M), |ui| {
        machine_column::show(ui, sim, screen);
    });
    cell(ui, setup.shrink(theme::SPACE_M), |ui| {
        setup_column::show(ui, sim, screen);
    });
    cell(
        ui,
        footer.shrink2(egui::vec2(theme::SPACE_M, theme::SPACE_XS)),
        |ui| {
            foot(ui, sim, screen, ask);
        },
    );
}

/// Runs `content` in `rect`, clipped to it.
fn cell(ui: &mut egui::Ui, rect: egui::Rect, content: impl FnOnce(&mut egui::Ui)) {
    ui.scope_builder(egui::UiBuilder::new().max_rect(rect), |ui| {
        ui.set_clip_rect(rect.intersect(ui.clip_rect()));
        content(ui);
    });
}

fn hairline(ui: &egui::Ui, from: egui::Pos2, width: f32) {
    ui.painter().hline(
        from.x..=from.x + width,
        from.y,
        egui::Stroke::new(1.0, theme::LINE),
    );
}

fn head(ui: &mut egui::Ui, sim: &Sim, screen: &mut StartScreen) {
    let has_run = sim
        .info
        .as_ref()
        .is_some_and(|info| info.source != machsim_core::stream::Source::None);
    ui.add_space(theme::SPACE_S);
    egui::Sides::new().show(
        ui,
        |ui| {
            ui.add_space(theme::SPACE_M);
            ui.label(theme::section("Open a setup"));
        },
        |ui| {
            ui.add_space(theme::SPACE_M);
            if has_run && close_button(ui).clicked() {
                screen.close();
            }
        },
    );
}

/// The x at the right of the header; its tooltip names the key.
fn close_button(ui: &mut egui::Ui) -> egui::Response {
    let (rect, response) =
        ui.allocate_exact_size(egui::Vec2::splat(theme::ICON_BUTTON), egui::Sense::click());
    if response.hovered() {
        ui.painter().rect_filled(
            rect,
            egui::CornerRadius::same(theme::RADIUS),
            theme::BG_HOVER,
        );
    }
    let half = theme::ICON / 4.0;
    let stroke = egui::Stroke::new(1.5, theme::TEXT);
    let centre = rect.center();
    for sign in [-1.0, 1.0] {
        ui.painter().line_segment(
            [
                centre + egui::vec2(-half, -half * sign),
                centre + egui::vec2(half, half * sign),
            ],
            stroke,
        );
    }
    if response.has_focus() {
        theme::focus_ring(ui.painter(), rect);
    }
    response.on_hover_text("Esc")
}

fn recent_column(
    ui: &mut egui::Ui,
    sim: &Sim,
    screen: &mut StartScreen,
    ask: &mut impl FnMut(Intent),
) {
    ui.label(theme::section("Recent"));
    ui.add_space(theme::SPACE_XS);
    let list_id = id("start-recent");
    // A screen that was just prepared has the first recent setup selected and the focus: Enter reopens it.
    if screen.recent_ask {
        ui.memory_mut(|memory| memory.request_focus(list_id));
    }
    let mut extent = None::<(egui::Pos2, egui::Pos2)>;
    egui::ScrollArea::vertical()
        .id_salt("start-recent-scroll")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            for (index, setup) in screen.recent.clone().iter().enumerate() {
                let rect = recent_row(ui, sim, screen, ask, (index, setup));
                extent = Some((extent.map_or(rect.min, |(top, _)| top), rect.max));
            }
        });
    // The list is one stop of the Tab order; Up and Down move its selection.
    let Some((top, bottom)) = extent else {
        (screen.recent_focus, screen.recent_ask) = (false, false);
        return;
    };
    let (focused, delta) = focus_stop(ui, list_id, egui::Rect::from_min_max(top, bottom));
    screen.recent_focus = focused;
    // egui gives the focus to a widget it has not seen yet in the next frame: ask until it is there.
    screen.recent_ask &= !focused;
    if delta != 0 && !screen.recent.is_empty() {
        let last = screen.recent.len() - 1;
        let next = match (screen.recent_row, delta) {
            (None, _) => 0,
            (Some(row), d) if d > 0 => (row + 1).min(last),
            (Some(row), _) => row.saturating_sub(1),
        };
        screen.select_recent(next);
        if let Some(setup) = screen.recent.get(next).cloned()
            && recent_missing(&setup, sim).is_none()
        {
            screen.take_recent(&setup);
        }
    }
}

/// One recent setup: its name and the line under it; a click selects it, a double click opens it. Returns its rectangle.
fn recent_row(
    ui: &mut egui::Ui,
    sim: &Sim,
    screen: &mut StartScreen,
    ask: &mut impl FnMut(Intent),
    (index, setup): (usize, &machsim_core::recent::RecentSetup),
) -> egui::Rect {
    let missing = recent_missing(setup, sim);
    let (name, line) = recent_lines(setup, sim);
    // Not focusable: the list is one stop of the Tab order.
    let sense = if missing.is_none() {
        egui::Sense::CLICK
    } else {
        egui::Sense::hover()
    };
    let (rect, response) =
        ui.allocate_exact_size(egui::vec2(ui.available_width(), theme::RECENT_ROW), sense);
    let selected = screen.recent_row == Some(index);
    if selected || response.hovered() && missing.is_none() {
        ui.painter().rect_filled(rect, 0.0, theme::BG_HOVER);
    }
    if selected {
        marker(ui, rect);
    }
    let (first, second) = if missing.is_some() {
        (theme::TEXT_DISABLED, theme::TEXT_DISABLED)
    } else {
        (theme::TEXT, theme::TEXT_SECONDARY)
    };
    let inner = rect.shrink2(egui::vec2(theme::SPACE_S, theme::RECENT_PAD));
    let upper = egui::Rect::from_min_size(inner.min, egui::vec2(inner.width(), theme::RECENT_NAME));
    let lower = egui::Rect::from_min_max(egui::pos2(inner.min.x, upper.max.y), inner.max);
    text_cell(ui, upper, egui::RichText::new(name).color(first), false);
    // The second line wraps (controller, file, date), as the sketch of the ux notes breaks it.
    child(ui, lower, egui::Layout::top_down(egui::Align::Min))
        .add(egui::Label::new(theme::small(line).color(second)).wrap());
    if let Some(why) = missing {
        response.on_hover_text(why);
    } else if response.double_clicked() {
        // The second click of a double click is a click too: this case comes first.
        ask(Intent::OpenRecent(index));
    } else if response.clicked() {
        screen.select_recent(index);
        if let Some(setup) = screen.recent.get(index).cloned() {
            screen.take_recent(&setup);
        }
        ui.memory_mut(|memory| memory.request_focus(id("start-recent")));
    }
    rect
}

/// The accent bar at the left of a selected row.
pub(super) fn marker(ui: &egui::Ui, rect: egui::Rect) {
    ui.painter().rect_filled(
        egui::Rect::from_min_size(rect.min, egui::vec2(theme::MARKER_BAR, rect.height())),
        0.0,
        theme::ACCENT,
    );
}

/// A list as one stop of the Tab order: whether it has the focus (with its ring) and how Up and Down moved (-1, 0, 1).
pub(super) fn focus_stop(ui: &mut egui::Ui, id: egui::Id, rect: egui::Rect) -> (bool, i32) {
    let response = ui.interact(rect, id, egui::Sense::focusable_noninteractive());
    if !response.has_focus() {
        return (false, 0);
    }
    ui.memory_mut(|memory| {
        memory.set_focus_lock_filter(
            id,
            egui::EventFilter {
                vertical_arrows: true,
                ..egui::EventFilter::default()
            },
        );
    });
    theme::focus_ring(ui.painter(), rect);
    let delta = ui.input_mut(|input| {
        i32::from(input.consume_key(egui::Modifiers::NONE, egui::Key::ArrowDown))
            - i32::from(input.consume_key(egui::Modifiers::NONE, egui::Key::ArrowUp))
    });
    (true, delta)
}

/// A child `Ui` in `rect`, clipped to it; it does not move the cursor of `ui` (a row that was allocated keeps its height).
pub(super) fn child(ui: &mut egui::Ui, rect: egui::Rect, layout: egui::Layout) -> egui::Ui {
    let salt = (
        rect.min.x.to_bits(),
        rect.min.y.to_bits(),
        rect.max.x.to_bits(),
        rect.max.y.to_bits(),
    );
    let mut child = ui.new_child(
        egui::UiBuilder::new()
            .id_salt(salt)
            .max_rect(rect)
            .layout(layout),
    );
    child.set_clip_rect(rect.intersect(ui.clip_rect()));
    child
}

/// A label in `rect` that is cut with an ellipsis when it does not fit.
pub(super) fn text_cell(
    ui: &mut egui::Ui,
    rect: egui::Rect,
    text: impl Into<egui::WidgetText>,
    right: bool,
) {
    let layout = if right {
        egui::Layout::right_to_left(egui::Align::Center)
    } else {
        egui::Layout::left_to_right(egui::Align::Center)
    };
    child(ui, rect, layout).add(egui::Label::new(text).truncate());
}

fn foot(ui: &mut egui::Ui, sim: &Sim, screen: &mut StartScreen, ask: &mut impl FnMut(Intent)) {
    if screen.discard.is_some() {
        // The same inline question as the Job and Tools tabs ask (hzak criterion 20, a9j7 criterion 20).
        ui.horizontal(|ui| {
            ui.label("Discard changes?");
            if ui.button("Discard").clicked() {
                ask(Intent::ConfirmDiscard);
            }
            if ui.button("Cancel").clicked() {
                ask(Intent::CancelDiscard);
            }
        });
    } else if let Some(refused) = &screen.refused {
        ui.add(egui::Label::new(theme::coloured(refused.text.clone(), theme::ERROR)).truncate());
    } else {
        ui.add_space(theme::ROW / 2.0);
    }
    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
        if open_button(ui, sim, screen) {
            ask(Intent::OpenSetup);
        }
        ui.add_space(theme::SPACE_S);
        ui.add(egui::Label::new(theme::secondary(screen.summary(sim))).truncate());
    });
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

/// Esc, `/` and Enter, which no widget owns.
fn keys(
    ctx: &egui::Context,
    sim: &Sim,
    screen: &mut StartScreen,
    ask: &mut impl FnMut(Intent),
    escape_is_theirs: bool,
) {
    let (escape, enter, slash) = ctx.input(|input| {
        (
            input.key_pressed(egui::Key::Escape),
            input.key_pressed(egui::Key::Enter),
            input
                .events
                .iter()
                .any(|event| matches!(event, egui::Event::Text(text) if text == "/")),
        )
    });
    let focused = ctx.memory(egui::Memory::focused);
    let typing_elsewhere = focused.is_some_and(|id| {
        ![
            "start-recent",
            "start-machines",
            "start-controllers",
            "start-play",
        ]
        .iter()
        .any(|name| self::id(name) == id)
    }) && ctx.egui_wants_keyboard_input();
    if slash && !typing_elsewhere {
        ctx.memory_mut(|memory| memory.request_focus(self::id("start-search")));
    }
    if escape && !escape_is_theirs {
        if screen.discard.is_some() {
            // Esc answers the question first.
            ask(Intent::CancelDiscard);
        } else if screen.search.is_empty() {
            let has_run = sim
                .info
                .as_ref()
                .is_some_and(|info| info.source != machsim_core::stream::Source::None);
            if has_run {
                screen.close();
            }
        } else {
            screen.set_search(String::new());
        }
    }
    let opener = focused.is_none_or(|focus| OPENERS.iter().any(|name| self::id(name) == focus));
    if enter && opener && !screen.opening {
        ask(if screen.recent_focus {
            screen
                .recent_row
                .map_or(Intent::OpenSetup, Intent::OpenRecent)
        } else {
            Intent::OpenSetup
        });
    }
}
