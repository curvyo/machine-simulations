//! The Connect strip of the sender source (spec 2vw2, part A): where a sender connects, the Copy buttons, who is connected,
//! and the warning of a port open to the network. It names things only.

use bevy::prelude::Resource;
use bevy_egui::egui;

use super::icons::{self, Icon, Look};
use super::theme;
use crate::model::{SenderShown, Sim};
use machsim_core::stream::{LiveState, SenderVia};

/// Height of the strip's line.
pub const HEIGHT: f32 = 32.0;
/// How long a Copy button's tooltip says `Copied`, in seconds.
pub const COPIED_SECONDS: f64 = 2.0;
/// The caption of the strip.
pub const CAPTION: &str = "CONNECT YOUR SENDER TO";

/// What the strip remembers between frames: the text that was copied last and when.
#[derive(Resource, Debug, Default, Clone, PartialEq)]
pub struct StripState {
    /// The text a Copy button put on the clipboard last, and the wall time of the click.
    pub copied: Option<(String, f64)>,
}

impl StripState {
    /// Whether `text` was copied less than [`COPIED_SECONDS`] before `now`.
    #[must_use]
    pub fn just_copied(&self, text: &str, now: f64) -> bool {
        self.copied
            .as_ref()
            .is_some_and(|(copied, at)| copied == text && now - at < COPIED_SECONDS)
    }
}

/// The indicator at the right of the strip: its text and its look.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Dot {
    /// An outline in the secondary colour: waiting.
    Waiting,
    /// A filled accent dot: a sender is connected.
    Connected,
    /// An outline in the disabled colour: the controller is off.
    Off,
}

/// The indicator for the sender's state: `Waiting for a sender`, `Connected · TCP <peer>` or `Connected · serial device`,
/// `Controller off`.
#[must_use]
pub fn indicator(sim: &Sim, sender: &SenderShown) -> (Dot, String) {
    if sim.live == Some(LiveState::Ended) {
        return (Dot::Off, "Controller off".to_owned());
    }
    match &sender.connected {
        Some(peer) if peer.via == SenderVia::Tcp => (
            Dot::Connected,
            format!("Connected \u{b7} TCP {}", peer.peer),
        ),
        Some(_) => (Dot::Connected, "Connected \u{b7} serial device".to_owned()),
        None => (Dot::Waiting, "Waiting for a sender".to_owned()),
    }
}

/// The warning text of a port that is open to the network; the server prints the same words.
#[must_use]
pub fn warning(sender: &SenderShown) -> Option<String> {
    let address = sender.tcp.as_deref()?;
    sender.network.then(|| machsim_firmware_io_text(address))
}

/// The words of `machsim_firmware_io::network_warning`, which the app does not depend on (it reads the stream only).
fn machsim_firmware_io_text(address: &str) -> String {
    format!(
        "The sender port {address} is open to the network: anyone who can reach this computer can move the simulated machine. GRBL's protocol has no password."
    )
}

/// The height the strip takes: one line, two with the network warning.
#[must_use]
pub fn height(sender: &SenderShown) -> f32 {
    if sender.network {
        HEIGHT + theme::ROW
    } else {
        HEIGHT
    }
}

/// Draws the strip across `free` (the part of the window the panels leave for the 3D view) below `top` (the bottom edge of
/// the chip); returns the rectangle it took, `None` for a run without a sender.
pub(super) fn show(
    ctx: &egui::Context,
    sim: &Sim,
    (free, top): (egui::Rect, f32),
    (state, now): (&mut StripState, f64),
) -> Option<egui::Rect> {
    let sender = sim.sender.as_ref()?;
    let rect = egui::Rect::from_min_size(
        egui::pos2(free.min.x, top),
        egui::vec2(free.width(), height(sender)),
    );
    let area = egui::Area::new("connect-strip".into())
        .fixed_pos(rect.min)
        .order(egui::Order::Foreground)
        .show(ctx, |ui| {
            ui.set_width(rect.width());
            egui::Frame::NONE
                .fill(theme::BG_RAISED)
                .inner_margin(egui::Margin::symmetric(theme::MARGIN_M, 0))
                .show(ui, |ui| {
                    ui.set_width(rect.width() - 2.0 * f32::from(theme::MARGIN_M));
                    line(ui, sim, sender, state, now);
                    if let Some(text) = warning(sender) {
                        warn_line(ui, &text);
                    }
                });
        });
    Some(area.response.rect)
}

/// The first line: the caption, the addresses with their Copy buttons, the indicator.
fn line(ui: &mut egui::Ui, sim: &Sim, sender: &SenderShown, state: &mut StripState, now: f64) {
    ui.allocate_ui_with_layout(
        egui::vec2(ui.available_width(), HEIGHT),
        egui::Layout::left_to_right(egui::Align::Center),
        |ui| {
            ui.spacing_mut().item_spacing.x = theme::SPACE_S;
            ui.label(theme::small(CAPTION).color(theme::TEXT_SECONDARY));
            let mut first = true;
            for address in [sender.tcp.as_deref(), sender.pty.as_deref()]
                .into_iter()
                .flatten()
            {
                if !first {
                    ui.label(theme::secondary("or"));
                }
                first = false;
                ui.add(egui::Label::new(theme::mono(address)).selectable(true));
                copy_button(ui, address, state, now);
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let (dot, text) = indicator(sim, sender);
                ui.label(match dot {
                    Dot::Waiting => theme::secondary(text),
                    Dot::Connected => egui::RichText::new(text),
                    Dot::Off => theme::coloured(text, theme::TEXT_DISABLED),
                });
                dot_shape(ui, dot);
            });
        },
    );
}

/// A Copy button: puts exactly `text` on the clipboard; its tooltip says `Copied` for two seconds afterwards.
fn copy_button(ui: &mut egui::Ui, text: &str, state: &mut StripState, now: f64) {
    let tip = if state.just_copied(text, now) {
        "Copied"
    } else {
        "Copy"
    };
    if icons::button(ui, Icon::Copy, tip, Look::Plain, Ok(())).clicked() {
        ui.ctx().copy_text(text.to_owned());
        state.copied = Some((text.to_owned(), now));
    }
}

/// The 8 px dot of the indicator.
fn dot_shape(ui: &mut egui::Ui, dot: Dot) {
    let (rect, _) = ui.allocate_exact_size(egui::Vec2::splat(theme::DOT), egui::Sense::hover());
    let painter = ui.painter();
    let _ = match dot {
        Dot::Connected => painter.circle_filled(rect.center(), theme::DOT / 2.0, theme::ACCENT),
        Dot::Waiting => painter.circle_stroke(
            rect.center(),
            theme::DOT / 2.0 - 0.5,
            egui::Stroke::new(1.0, theme::TEXT_SECONDARY),
        ),
        Dot::Off => painter.circle_stroke(
            rect.center(),
            theme::DOT / 2.0 - 0.5,
            egui::Stroke::new(1.0, theme::TEXT_DISABLED),
        ),
    };
}

/// The second line: the network warning in the warning colour; never dismissible.
fn warn_line(ui: &mut egui::Ui, text: &str) {
    ui.allocate_ui_with_layout(
        egui::vec2(ui.available_width(), theme::ROW),
        egui::Layout::left_to_right(egui::Align::TOP),
        |ui| {
            ui.spacing_mut().item_spacing.x = theme::SPACE_S;
            let (rect, _) =
                ui.allocate_exact_size(egui::Vec2::splat(theme::ICON), egui::Sense::hover());
            icons::paint(ui.painter(), rect, Icon::Warning, theme::WARN);
            ui.add(
                egui::Label::new(theme::coloured(text, theme::WARN))
                    .wrap_mode(egui::TextWrapMode::Wrap),
            );
        },
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Sim;
    use machsim_core::stream::SenderPeer;
    use std::path::PathBuf;

    fn shown(connected: Option<SenderPeer>) -> SenderShown {
        SenderShown {
            tcp: Some("127.0.0.1:41234".to_owned()),
            pty: None,
            network: false,
            connected,
        }
    }

    fn sim(live: LiveState) -> Sim {
        let mut sim = Sim::new(PathBuf::from("/x"));
        sim.live = Some(live);
        sim
    }

    #[test]
    fn the_indicator_says_waiting_connected_or_off() {
        let waiting = shown(None);
        assert_eq!(
            indicator(&sim(LiveState::Setup), &waiting),
            (Dot::Waiting, "Waiting for a sender".to_owned())
        );
        let tcp = shown(Some(SenderPeer {
            via: SenderVia::Tcp,
            peer: "127.0.0.1:50000".to_owned(),
        }));
        assert_eq!(
            indicator(&sim(LiveState::Running), &tcp),
            (
                Dot::Connected,
                "Connected \u{b7} TCP 127.0.0.1:50000".to_owned()
            )
        );
        let pty = shown(Some(SenderPeer {
            via: SenderVia::Pty,
            peer: "/dev/pts/3".to_owned(),
        }));
        assert_eq!(
            indicator(&sim(LiveState::Held), &pty).1,
            "Connected \u{b7} serial device"
        );
        assert_eq!(
            indicator(&sim(LiveState::Ended), &tcp),
            (Dot::Off, "Controller off".to_owned())
        );
    }

    #[test]
    fn the_warning_is_there_only_for_a_port_open_to_the_network() {
        let mut open = shown(None);
        assert_eq!(warning(&open), None);
        open.network = true;
        open.tcp = Some("0.0.0.0:5000".to_owned());
        assert_eq!(
            warning(&open).as_deref(),
            Some(
                "The sender port 0.0.0.0:5000 is open to the network: anyone who can reach this computer can move the simulated machine. GRBL's protocol has no password."
            )
        );
        assert!((height(&open) - height(&shown(None))).abs() > 1.0);
    }

    #[test]
    fn the_copied_tooltip_lasts_two_seconds() {
        let state = StripState {
            copied: Some(("127.0.0.1:1".to_owned(), 10.0)),
        };
        assert!(state.just_copied("127.0.0.1:1", 11.9));
        assert!(!state.just_copied("127.0.0.1:1", 12.1));
        assert!(!state.just_copied("other", 10.5));
    }
}
