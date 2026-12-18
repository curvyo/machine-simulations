//! The selectors of an entry with variants in the machine details: one drop-down per axis (spec mr92 part A criterion 13).

use bevy_egui::egui;

use super::start::text_cell;
use super::theme;
use crate::model::Sim;
use crate::start_machines::Row;
use crate::start_screen::StartScreen;

/// One selector per axis of an entry with variants, above the value rows: the axis name, then the variants' names.
pub(super) fn show(ui: &mut egui::Ui, sim: &Sim, screen: &mut StartScreen, row: &Row) {
    let machine = screen.machine.clone().unwrap_or_default();
    let chosen = row.combination(&machine).or(row.default_combination());
    let mut picked: Option<(usize, String)> = None;
    for (at, axis) in row.axes.iter().enumerate() {
        let current = chosen
            .and_then(|combo| combo.choices.get(at))
            .map_or_else(String::new, Clone::clone);
        let shown = axis
            .variants
            .iter()
            .find(|variant| variant.id == current)
            .map_or_else(String::new, |variant| variant.name.clone());
        ui.horizontal(|ui| {
            ui.set_height(theme::ROW);
            let (rect, _) = ui.allocate_exact_size(
                egui::vec2(theme::DETAIL_LABEL, theme::ROW),
                egui::Sense::hover(),
            );
            text_cell(ui, rect, theme::secondary(axis.label()), false);
            egui::ComboBox::from_id_salt(("start-variant", at))
                .selected_text(shown)
                .width(ui.available_width() - theme::SPACE_XS)
                .show_ui(ui, |ui| {
                    for variant in &axis.variants {
                        if ui
                            .selectable_label(variant.id == current, &variant.name)
                            .clicked()
                        {
                            picked = Some((at, variant.id.clone()));
                        }
                    }
                });
        });
    }
    if let Some((axis, variant)) = picked {
        screen.choose_variant(axis, &variant, sim);
    }
}
