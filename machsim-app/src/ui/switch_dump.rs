//! The switch tags of a frame as text, for the screenshot job to write beside its picture (issue 90).

use bevy_egui::egui;
use machsim_core::switch::Kind;

/// What the screenshot job writes beside its picture: the tags as drawn, and where the tool tip is.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Shown {
    /// Each tag: its name (`X−`), its kind, pressed, its rectangle.
    pub tags: Vec<(String, Kind, bool, egui::Rect)>,
    /// The tool tip on screen.
    pub tip: Option<egui::Pos2>,
}

impl Shown {
    /// One line per tag, `tag <name> <home|shut-off> <pressed|released> <min x> <min y> <max x> <max y>`, and
    /// `tip <x> <y>`.
    #[must_use]
    pub fn text(&self) -> String {
        let tip = self
            .tip
            .map(|tip| format!("tip {:.1} {:.1}\n", tip.x, tip.y));
        let tags = self.tags.iter().map(|(name, kind, pressed, rect)| {
            let kind = if *kind == Kind::Stop {
                "shut-off"
            } else {
                "home"
            };
            let state = if *pressed { "pressed" } else { "released" };
            format!(
                "tag {name} {kind} {state} {:.1} {:.1} {:.1} {:.1}\n",
                rect.min.x, rect.min.y, rect.max.x, rect.max.y
            )
        });
        tip.into_iter().chain(tags).collect()
    }
}

/// Where the switch markers leave the tags of the latest frame in the context's memory.
#[must_use]
pub fn shown_id() -> egui::Id {
    egui::Id::new("switch-markers-shown")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_dump_names_each_tag_and_the_tip() {
        let shown = Shown {
            tags: vec![(
                "X\u{2212}".to_owned(),
                Kind::Limit,
                true,
                egui::Rect::from_min_max(egui::pos2(1.0, 2.0), egui::pos2(3.0, 4.0)),
            )],
            tip: Some(egui::pos2(5.0, 6.0)),
        };
        assert_eq!(
            shown.text(),
            "tip 5.0 6.0\ntag X\u{2212} home pressed 1.0 2.0 3.0 4.0\n"
        );
    }
}
