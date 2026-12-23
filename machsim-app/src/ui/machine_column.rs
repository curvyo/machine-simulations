//! The machine column of the start screen: the search, the filters, the count and the list (spec s9ke part B criteria 26 to 29).

use bevy_egui::egui;

use super::start::{focus_stop, id, marker, text_cell};
use super::theme;
use crate::model::Sim;
use crate::start_machines::{
    KindFilter, Row, controller_names, controller_text, header, kind_counts, rows, vendors, visible,
};
use crate::start_screen::StartScreen;

/// Draws the column: search and count, filters, the table.
pub(super) fn show(ui: &mut egui::Ui, sim: &Sim, screen: &mut StartScreen) {
    let all = rows(sim);
    ui.horizontal(|ui| {
        ui.label(theme::section("Machine"));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let shown = visible(&all, &screen.search, &screen.filters).len();
            ui.label(theme::small(header(shown, all.len())));
        });
    });
    search(ui, screen);
    filters(ui, &all, screen);
    ui.add_space(theme::SPACE_XS);
    table(ui, sim, &all, screen);
}

fn search(ui: &mut egui::Ui, screen: &mut StartScreen) {
    let mut text = screen.search.clone();
    let field = ui.add(
        egui::TextEdit::singleline(&mut text)
            .id(id("start-search"))
            .hint_text("Search")
            .desired_width(ui.available_width())
            .margin(egui::Margin {
                left: 26,
                right: theme::MARGIN_XS,
                top: theme::MARGIN_XXS,
                bottom: theme::MARGIN_XXS,
            }),
    );
    // The screen opened over a run: the search has the keyboard (asked until it has it, the field is new to egui at first).
    if screen.ask_search {
        ui.memory_mut(|memory| memory.request_focus(id("start-search")));
        screen.ask_search = !field.has_focus();
    }
    // The magnifier at the left of the field.
    let centre = field.rect.left_center() + theme::MAGNIFIER_CENTRE;
    let stroke = egui::Stroke::new(1.3, theme::TEXT_SECONDARY);
    ui.painter()
        .circle_stroke(centre, theme::MAGNIFIER_RADIUS, stroke);
    ui.painter().line_segment(
        [
            centre + theme::MAGNIFIER_HANDLE[0],
            centre + theme::MAGNIFIER_HANDLE[1],
        ],
        stroke,
    );
    if field.has_focus() {
        theme::focus_ring(ui.painter(), field.rect);
    }
    field.on_hover_text("/");
    if text != screen.search {
        screen.set_search(text);
    }
}

fn filters(ui: &mut egui::Ui, all: &[Row], screen: &mut StartScreen) {
    let (every, cnc, laser) = kind_counts(all, &screen.search, &screen.filters);
    ui.horizontal(|ui| {
        for (kind, text) in [
            (KindFilter::All, format!("All {every}")),
            (KindFilter::Cnc, format!("CNC {cnc}")),
            (KindFilter::Laser, format!("Laser {laser}")),
        ] {
            let on = screen.filters.kind == kind;
            let rich = if on {
                theme::coloured(text, theme::TEXT_ON_ACCENT)
            } else {
                egui::RichText::new(text)
            };
            if ui.add(egui::Button::selectable(on, rich)).clicked() {
                screen.filters.kind = kind;
            }
        }
        ui.add_space(theme::SPACE_S);
        ui.label(theme::secondary("Vendor"));
        vendor_menu(ui, all, screen);
    });
    ui.horizontal(|ui| {
        ui.label(theme::secondary("Controller"));
        controller_menu(ui, all, screen);
        ui.add_space(theme::SPACE_S);
        ui.label(theme::secondary("Area \u{2265} X"));
        limit_field(ui, &mut screen.filters.min_x);
        ui.label(theme::secondary("Y"));
        limit_field(ui, &mut screen.filters.min_y);
    });
}

fn limit_field(ui: &mut egui::Ui, text: &mut String) {
    ui.add(
        egui::TextEdit::singleline(text)
            .desired_width(theme::LIMIT_FIELD_WIDTH)
            .horizontal_align(egui::Align::Max),
    );
}

fn vendor_menu(ui: &mut egui::Ui, all: &[Row], screen: &mut StartScreen) {
    let ticked = screen.filters.vendors.len();
    let text = match ticked {
        0 => "Any".to_owned(),
        1 => screen
            .filters
            .vendors
            .iter()
            .next()
            .cloned()
            .unwrap_or_default(),
        n => format!("{n} vendors"),
    };
    egui::ComboBox::from_id_salt("start-vendor")
        .selected_text(text)
        .width(theme::VENDOR_FILTER)
        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
        .show_ui(ui, |ui| {
            for (vendor, count) in vendors(all, &screen.search, &screen.filters) {
                let mut on = screen.filters.vendors.contains(&vendor);
                if ui.checkbox(&mut on, format!("{vendor}  {count}")).changed() {
                    if on {
                        screen.filters.vendors.insert(vendor);
                    } else {
                        screen.filters.vendors.remove(&vendor);
                    }
                }
            }
        });
}

fn controller_menu(ui: &mut egui::Ui, all: &[Row], screen: &mut StartScreen) {
    let text = controller_text(screen.filters.controller.as_deref());
    let text = if screen.filters.controller.is_none() {
        "Any".to_owned()
    } else {
        text
    };
    egui::ComboBox::from_id_salt("start-controller-filter")
        .selected_text(text)
        .width(theme::CONTROLLER_FILTER)
        .show_ui(ui, |ui| {
            let mut choices = vec![None];
            choices.extend(controller_names(all).into_iter().map(Some));
            for value in choices {
                let name = value
                    .as_deref()
                    .map_or_else(|| "Any".to_owned(), |name| controller_text(Some(name)));
                if ui
                    .selectable_label(screen.filters.controller == value, name)
                    .clicked()
                {
                    screen.filters.controller = value;
                }
            }
        });
}

fn table(ui: &mut egui::Ui, sim: &Sim, all: &[Row], screen: &mut StartScreen) {
    let shown: Vec<Row> = visible(all, &screen.search, &screen.filters)
        .into_iter()
        .cloned()
        .collect();
    columns_header(ui);
    let current = sim
        .info
        .as_ref()
        .and_then(|info| info.config.machine.clone());
    let machine_refused = screen
        .refused
        .as_ref()
        .is_some_and(|refused| refused.field == Some(machsim_core::open::OpenField::Machine));
    let list_id = id("start-machines");
    // The Files section's machine button: the list has the keyboard.
    if screen.ask_machines {
        ui.memory_mut(|memory| memory.request_focus(list_id));
        screen.ask_machines = !ui.memory(|memory| memory.has_focus(list_id));
    }
    let stop_rect = ui.available_rect_before_wrap();
    let mut moved = 0;
    if shown.is_empty() {
        empty(ui, screen);
    } else {
        egui::ScrollArea::vertical()
            .id_salt("start-machine-scroll")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                let selected_index = shown
                    .iter()
                    .position(|row| screen.machine.as_deref().is_some_and(|m| row.holds(m)));
                // A choice that was not made with the mouse (a recent setup, the keys) is brought into view once.
                let seen_id = list_id.with("seen");
                let seen: Option<String> = ui.data(|data| data.get_temp(seen_id)).flatten();
                let scroll_to =
                    seen != screen.machine || std::mem::take(&mut screen.scroll_machine);
                ui.data_mut(|data| data.insert_temp(seen_id, screen.machine.clone()));
                for row in &shown {
                    let selected = screen.machine.as_deref().is_some_and(|m| row.holds(m));
                    let bold = current.as_deref().is_some_and(|m| row.holds(m));
                    let bad = selected && machine_refused;
                    let hint = screen.hint.as_deref() == Some(row.id.as_str());
                    let response = machine_row(ui, row, (selected, bold, bad), hint);
                    if selected && scroll_to {
                        response.scroll_to_me(None);
                    }
                    if response.clicked() {
                        screen.select_machine(&row.id, sim);
                        ui.memory_mut(|memory| memory.request_focus(list_id));
                    }
                }
                let (focused, delta) = focus_stop(ui, list_id, stop_rect);
                if focused {
                    type_to_search(ui, screen);
                    moved = delta;
                }
                if moved != 0 {
                    step(screen, sim, &shown, selected_index, moved);
                }
            });
    }
}

/// Up and Down: the next enabled row.
fn step(screen: &mut StartScreen, sim: &Sim, shown: &[Row], from: Option<usize>, delta: i32) {
    let mut at = from;
    loop {
        let next = match (at, delta > 0) {
            (None, true) => Some(0),
            (None, false) => shown.len().checked_sub(1),
            (Some(i), true) => (i + 1 < shown.len()).then_some(i + 1),
            (Some(i), false) => i.checked_sub(1),
        };
        let Some(next) = next else { return };
        if shown[next].runnable {
            screen.select_machine(&shown[next].id.clone(), sim);
            return;
        }
        at = Some(next);
    }
}

/// A letter or digit typed in the list goes to the search.
fn type_to_search(ui: &mut egui::Ui, screen: &mut StartScreen) {
    let typed: String = ui.input(|input| {
        input
            .events
            .iter()
            .filter_map(|event| match event {
                egui::Event::Text(text) if text != "/" => Some(text.as_str()),
                _ => None,
            })
            .collect()
    });
    if !typed.is_empty() {
        let mut text = screen.search.clone();
        text.push_str(&typed);
        screen.set_search(text);
        ui.memory_mut(|memory| memory.request_focus(id("start-search")));
    }
}

fn empty(ui: &mut egui::Ui, screen: &mut StartScreen) {
    ui.add_space(theme::SPACE_XL);
    ui.vertical_centered(|ui| {
        ui.label(theme::secondary("No machine matches"));
        ui.add_space(theme::SPACE_S);
        if ui.button("Clear filters").clicked() {
            screen.clear_filters();
        }
    });
}

fn columns_header(ui: &mut egui::Ui) {
    let (rect, _) = ui.allocate_exact_size(
        egui::vec2(ui.available_width(), theme::LIST_HEADER),
        egui::Sense::hover(),
    );
    let widths = widths(rect.width());
    let mut x = rect.left() + theme::SPACE_S;
    for (name, width, right) in [
        ("Name", widths.0, false),
        ("Vendor", theme::COL_VENDOR, false),
        ("Kind", theme::COL_KIND, false),
        ("Ctrl", theme::COL_CONTROLLER, false),
        ("Area", theme::COL_AREA, true),
    ] {
        let cell =
            egui::Rect::from_min_size(egui::pos2(x, rect.top()), egui::vec2(width, rect.height()));
        text_cell(ui, cell, theme::section(name), right);
        x += width;
    }
    ui.painter().hline(
        rect.x_range(),
        rect.bottom(),
        egui::Stroke::new(1.0, theme::LINE),
    );
}

/// The name column takes what the others leave.
fn widths(total: f32) -> (f32, f32, f32, f32, f32) {
    let rest = total
        - theme::COL_VENDOR
        - theme::COL_KIND
        - theme::COL_CONTROLLER
        - theme::COL_AREA
        - 2.0 * theme::SPACE_S;
    (
        rest.max(theme::NAME_MIN),
        theme::COL_VENDOR,
        theme::COL_KIND,
        theme::COL_CONTROLLER,
        theme::COL_AREA,
    )
}

fn machine_row(
    ui: &mut egui::Ui,
    row: &Row,
    (selected, bold, bad): (bool, bool, bool),
    hint: bool,
) -> egui::Response {
    // Not focusable: the list is one stop of the Tab order.
    let sense = if row.runnable {
        egui::Sense::CLICK
    } else {
        egui::Sense::hover()
    };
    let (rect, response) =
        ui.allocate_exact_size(egui::vec2(ui.available_width(), theme::ROW), sense);
    if selected || (response.hovered() && row.runnable) {
        ui.painter().rect_filled(rect, 0.0, theme::BG_HOVER);
    }
    if selected {
        marker(ui, rect);
    }
    if bad {
        ui.painter().rect_stroke(
            rect,
            egui::CornerRadius::same(theme::RADIUS),
            egui::Stroke::new(1.5, theme::ERROR),
            egui::StrokeKind::Inside,
        );
    }
    let colour = if row.runnable {
        theme::TEXT
    } else {
        theme::TEXT_DISABLED
    };
    row_cells(ui, row, rect, (colour, bold));
    match (&row.why_not, row.runnable) {
        (Some(why), false) if hint => {
            response.show_tooltip_text(why);
            response
        }
        (Some(why), false) => response.on_hover_text(why),
        _ => response,
    }
}

/// The texts of a machine row in their columns.
fn row_cells(
    ui: &mut egui::Ui,
    row: &Row,
    rect: egui::Rect,
    (colour, bold): (theme::Colour, bool),
) {
    let widths = widths(rect.width());
    let mut x = rect.left() + theme::SPACE_S;
    let texts = [
        (widths.0, name_text(ui, row, colour, bold), false),
        (
            theme::COL_VENDOR,
            egui::RichText::new(row.vendor.clone()).color(colour).into(),
            false,
        ),
        (
            theme::COL_KIND,
            egui::RichText::new(row.kind_text()).color(colour).into(),
            false,
        ),
        (
            theme::COL_CONTROLLER,
            egui::RichText::new(row.controller_text())
                .color(colour)
                .into(),
            false,
        ),
        (
            theme::COL_AREA,
            theme::mono(row.area_text()).color(colour).into(),
            true,
        ),
    ];
    for (width, text, right) in texts {
        let cell = egui::Rect::from_min_size(
            egui::pos2(x, rect.top()),
            egui::vec2(width - theme::CELL_GAP, rect.height()),
        );
        text_cell(ui, cell, text, right);
        x += width;
    }
}

/// The name, and for an entry with variants a small caption after it (`6 \u{d7} 2`: the variants of every axis).
fn name_text(ui: &egui::Ui, row: &Row, colour: theme::Colour, bold: bool) -> egui::WidgetText {
    // The vendor has its own column: its name is not said twice, so that the names of one vendor differ at their start.
    let name = row
        .name
        .strip_prefix(row.vendor.as_str())
        .and_then(|rest| rest.strip_prefix(' '))
        .filter(|rest| !rest.is_empty())
        .unwrap_or(&row.name);
    let text = egui::RichText::new(name).color(colour);
    let text = if bold { text.strong() } else { text };
    if row.axes.is_empty() {
        return text.into();
    }
    let counts: Vec<String> = row
        .axes
        .iter()
        .map(|a| a.variants.len().to_string())
        .collect();
    let caption =
        theme::small(format!("  {}", counts.join(" \u{d7} "))).color(theme::TEXT_SECONDARY);
    let mut job = egui::text::LayoutJob::default();
    for part in [text, caption] {
        part.append_to(
            &mut job,
            ui.style(),
            egui::FontSelection::Default,
            egui::Align::Center,
        );
    }
    job.into()
}
