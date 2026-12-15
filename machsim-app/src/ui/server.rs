//! The cards of the server the app may start (No server, Starting, Server stopped) and the Server log drawer.

use bevy_egui::egui;

use super::theme;
use crate::controls::Intent;
use crate::model::Sim;
use crate::server_host::Host;
use crate::server_state::{self, Card};

/// The line the drawer shows for a server the app did not start.
pub const OUTSIDE: &str = "Server started outside the app";

/// What the cards and the drawer say, as plain values for the layout test.
#[derive(Debug, PartialEq, Eq)]
pub struct CardText {
    /// The section header.
    pub title: &'static str,
    /// The line under it.
    pub detail: String,
    /// The log's last line, in the error colour.
    pub last_line: Option<String>,
    /// The buttons, primary last.
    pub buttons: Vec<&'static str>,
}

/// The words of a card.
#[must_use]
pub fn text(card: &Card, socket: &std::path::Path) -> CardText {
    match card {
        Card::NoServer { can_start } => CardText {
            title: "No server",
            detail: format!("No server at {}", socket.display()),
            last_line: None,
            buttons: if *can_start {
                vec!["Start server"]
            } else {
                Vec::new()
            },
        },
        Card::Starting => CardText {
            title: "Starting server",
            detail: "Waiting for the server to listen".to_owned(),
            last_line: None,
            buttons: Vec::new(),
        },
        Card::Stopped { how, last_line } => CardText {
            title: "Server stopped",
            detail: how.clone(),
            last_line: last_line.clone(),
            buttons: vec!["Show log", "Restart server"],
        },
    }
}

/// Draws the dimmed view, the card and the drawer; returns what is left of `free` for the 3D view.
pub fn show(
    ctx: &egui::Context,
    sim: &Sim,
    host: Option<&Host>,
    drawer: bool,
    free: egui::Rect,
    ask: &mut impl FnMut(Intent),
) -> egui::Rect {
    // Only a server the app started has a log to show; a host that has not started one (or was not asked to) has none.
    let host = host.filter(|_| sim.server.started());
    let free = if drawer {
        log_drawer(ctx, host, free)
    } else {
        free
    };
    if let Some(card) = server_state::card(sim) {
        dim(ctx, free);
        card_at(ctx, &card, &sim.socket, free, ask);
    }
    free
}

/// The view at 40 % brightness behind a card or the start screen.
fn dim(ctx: &egui::Context, free: egui::Rect) {
    let layer = egui::LayerId::new(egui::Order::Middle, "server-dim".into());
    ctx.layer_painter(layer)
        .rect_filled(free, 0.0, theme::scrim());
}

fn card_at(
    ctx: &egui::Context,
    card: &Card,
    socket: &std::path::Path,
    free: egui::Rect,
    ask: &mut impl FnMut(Intent),
) {
    let words = text(card, socket);
    egui::Area::new("server-card".into())
        .order(egui::Order::Foreground)
        .fixed_pos(
            free.center() - egui::vec2(theme::SERVER_CARD_WIDTH / 2.0, theme::SERVER_CARD_LIFT),
        )
        .show(ctx, |ui| {
            theme::card_frame()
                .inner_margin(egui::Margin::same(theme::MARGIN_M))
                .show(ui, |ui| {
                    ui.set_width(theme::SERVER_CARD_WIDTH);
                    ui.label(theme::section(words.title));
                    ui.add_space(theme::SPACE_XS);
                    ui.add(egui::Label::new(words.detail.clone()).wrap());
                    if let Some(line) = &words.last_line {
                        ui.add(
                            egui::Label::new(
                                theme::coloured(line.clone(), theme::ERROR).monospace(),
                            )
                            .wrap(),
                        );
                    }
                    ui.add_space(theme::SPACE_M);
                    buttons(ui, &words.buttons, ask);
                });
        });
}

/// The buttons of a card, right-aligned: the primary one last with its key, Show log before it.
fn buttons(ui: &mut egui::Ui, names: &[&'static str], ask: &mut impl FnMut(Intent)) {
    if names.is_empty() {
        return;
    }
    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
        let primary = names[names.len() - 1];
        let go = ui.add(
            egui::Button::new(theme::on_accent(primary))
                .fill(theme::ACCENT_FILL)
                .min_size(egui::vec2(theme::CONTINUE_WIDTH, theme::ROW)),
        );
        ui.label(theme::small("Enter"));
        if go.clicked() {
            ask(Intent::ServerPrimary);
        }
        if names.len() > 1 {
            ui.add_space(theme::SPACE_M);
            let log = ui.add(
                egui::Button::new("Show log")
                    .min_size(egui::vec2(theme::CONTINUE_WIDTH, theme::ROW)),
            );
            ui.label(theme::small("Shift+L"));
            if log.clicked() {
                ask(Intent::ToggleLog);
            }
        }
    });
}

/// The drawer at the bottom of `free`; returns the rest above it.
fn log_drawer(ctx: &egui::Context, host: Option<&Host>, free: egui::Rect) -> egui::Rect {
    let mut ui = egui::Ui::new(
        ctx.clone(),
        "server-drawer-host".into(),
        egui::UiBuilder::new()
            .layer_id(egui::LayerId::new(
                egui::Order::Middle,
                "server-drawer".into(),
            ))
            .max_rect(free),
    );
    let line = theme::LOG_TEXT + theme::LOG_LINE_GAP;
    let panel = egui::Panel::bottom("server-log")
        .resizable(true)
        .default_size(line * theme::DRAWER_LINES + theme::DRAWER_CHROME)
        .size_range(
            line * theme::DRAWER_MIN_LINES + theme::DRAWER_CHROME
                ..=line * theme::DRAWER_MAX_LINES + theme::DRAWER_CHROME,
        )
        .frame(
            egui::Frame::NONE
                .fill(theme::BG_PANEL)
                .inner_margin(egui::Margin::same(theme::MARGIN_S)),
        )
        .show(&mut ui, |ui| drawer_content(ui, host));
    let top = panel.response.rect.min.y;
    ctx.layer_painter(egui::LayerId::new(
        egui::Order::Middle,
        "server-drawer".into(),
    ))
    .hline(free.x_range(), top, egui::Stroke::new(1.0, theme::LINE));
    let mut rest = free;
    rest.max.y = top;
    rest
}

fn drawer_content(ui: &mut egui::Ui, host: Option<&Host>) {
    let Some(host) = host else {
        ui.label(theme::secondary(OUTSIDE));
        return;
    };
    let path = host.log_path.as_ref().map_or_else(
        || "No log file: the server did not start".to_owned(),
        |path| path.display().to_string(),
    );
    let has_log = host.log_path.is_some();
    egui::Sides::new().show(
        ui,
        |ui| {
            ui.label(theme::section("Server log"));
        },
        |ui| {
            if has_log && ui.button("Copy path").clicked() {
                ui.ctx().copy_text(path.clone());
            }
        },
    );
    ui.add(
        egui::Label::new(theme::log_line(path))
            .selectable(true)
            .wrap(),
    );
    egui::ScrollArea::vertical()
        .id_salt("server-log-lines")
        .auto_shrink([false, false])
        .stick_to_bottom(true)
        .show(ui, |ui| {
            for line in host.tail.lines() {
                ui.add(
                    egui::Label::new(theme::log_line(line)).wrap_mode(egui::TextWrapMode::Extend),
                );
            }
        });
}
