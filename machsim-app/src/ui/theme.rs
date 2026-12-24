//! The theme: every colour, spacing and text size of the panels, and the egui style built from them (`docs/design-system.md`).

use bevy_egui::egui;

/// The colour type of the tokens; the panels name it through this alias, so that only this module names egui's own.
pub type Colour = egui::Color32;

/// The 3D clear colour.
pub const BG_VIEW: Colour = Colour::from_rgb(0x17, 0x1A, 0x1F);
/// Panels and the bar.
pub const BG_PANEL: Colour = Colour::from_rgb(0x1D, 0x20, 0x26);
/// Fields, buttons, cards, the chip.
pub const BG_RAISED: Colour = Colour::from_rgb(0x26, 0x2A, 0x31);
/// A hovered control.
pub const BG_HOVER: Colour = Colour::from_rgb(0x2E, 0x33, 0x3B);
/// A pressed control, a toggle that is on.
pub const BG_PRESSED: Colour = Colour::from_rgb(0x36, 0x3C, 0x46);
/// Hairlines and field borders.
pub const LINE: Colour = Colour::from_rgb(0x32, 0x38, 0x43);
/// Values and names.
pub const TEXT: Colour = Colour::from_rgb(0xE6, 0xE8, 0xEB);
/// Labels, units, section headers.
pub const TEXT_SECONDARY: Colour = Colour::from_rgb(0xA3, 0xAA, 0xB5);
/// Disabled controls (exempt from the contrast rule).
pub const TEXT_DISABLED: Colour = Colour::from_rgb(0x62, 0x6A, 0x76);
/// Selection outline, focus ring, handles, snap guides; lines and fills, never text.
pub const ACCENT: Colour = Colour::from_rgb(0x4C, 0x8D, 0xFF);
/// The fill of the primary button and of the running G-code row.
pub const ACCENT_FILL: Colour = Colour::from_rgb(0x2F, 0x6F, 0xE0);
/// Text on [`ACCENT_FILL`].
pub const TEXT_ON_ACCENT: Colour = Colour::from_rgb(0xFF, 0xFF, 0xFF);
/// The current tool, a running change, a mounted tool that differs from the program.
pub const ACTIVE: Colour = Colour::from_rgb(0xFF, 0x8C, 0x1A);
/// Status lines, a probe that triggered.
pub const OK: Colour = Colour::from_rgb(0x4C, 0xC3, 0x8A);
/// Warnings.
pub const WARN: Colour = Colour::from_rgb(0xE5, 0xB3, 0x41);
/// Field errors.
pub const ERROR: Colour = Colour::from_rgb(0xF2, 0x66, 0x6A);
/// The fill of a primary button under the pointer or pressed (white on it is above 4.5 : 1).
pub const ACCENT_FILL_ACTIVE: Colour = Colour::from_rgb(0x2A, 0x5F, 0xC4);
/// The laser beam and its glow on the sheet in the 3D view (spec qrdr); a drawing colour, never text.
pub const BEAM: Colour = Colour::from_rgb(0xFF, 0x3B, 0x30);
/// The air-assist ring around the laser nozzle in the 3D view; a drawing colour, never text.
pub const AIR: Colour = Colour::from_rgb(0x46, 0xC8, 0xE6);
/// The outline of a cut edge on the sheet in the 3D view (spec qrdr part C); a drawing colour, never text.
pub const CUT: Colour = Colour::from_rgb(0xFF, 0xD1, 0x66);
/// Beam-off travel and the travel box in the 3D view (spec qrdr part D); a drawing colour, never text.
pub const TRAVEL: Colour = Colour::from_rgb(0x9B, 0xE5, 0x64);
/// The box of the marked cells in the 3D view (spec qrdr part D); a drawing colour, never text.
pub const MARKED: Colour = Colour::from_rgb(0xB8, 0x8C, 0xFF);
/// A line number in the G-code panel.
pub const NUMBER: Colour = TEXT_SECONDARY;

/// Inside a control.
pub const SPACE_XS: f32 = 4.0;
/// Between the items of a row.
pub const SPACE_S: f32 = 8.0;
/// Panel padding.
pub const SPACE_M: f32 = 12.0;
/// Between sections.
pub const SPACE_L: f32 = 16.0;
/// Between the groups of the bar.
pub const SPACE_XL: f32 = 24.0;
/// The same three paddings as whole points, for egui's margins.
pub const MARGIN_XS: i8 = 4;
/// See [`MARGIN_XS`].
pub const MARGIN_S: i8 = 8;
/// See [`MARGIN_XS`].
pub const MARGIN_M: i8 = 12;
/// The radius of fields, buttons, the chip and the cards.
pub const RADIUS: u8 = 4;
/// The opacity of the travel box in the 3D view (design-system.md, 3D view).
pub const BOX_ALPHA: f32 = 0.35;
/// The opacity of a ghost (the block being dragged, a pad being moved), 0 to 255: 40 percent.
pub const GHOST_ALPHA: u8 = 102;
/// The opacity of the work-zero tripod and the pad markers, 0 to 255: 60 percent.
pub const MARKER_ALPHA: u8 = 153;
/// The bar's padding above and below its buttons.
pub const BAR_MARGIN_Y: i8 = 6;
/// The room a chip leaves around its text, and its offset from the point it labels.
pub const CHIP_PADDING: egui::Vec2 = egui::vec2(10.0, 6.0);
/// The height of a form row and the smallest clickable size.
pub const ROW: f32 = 24.0;
/// A button of the bar with an icon.
pub const ICON_BUTTON: f32 = 28.0;
/// The icon inside it.
pub const ICON: f32 = 16.0;
/// The bottom bar.
pub const BAR_HEIGHT: f32 = 40.0;
/// The strip of tabs.
pub const TAB_HEIGHT: f32 = 32.0;
/// Body text.
pub const BODY: f32 = 13.0;
/// Units, captions, section headers.
pub const SMALL: f32 = 11.0;
/// The width of the left column, and the range it can be dragged to.
pub const LEFT_WIDTH: f32 = 300.0;
/// The narrowest and the widest the left column becomes.
pub const LEFT_RANGE: (f32, f32) = (260.0, 480.0);
/// The width of the readout.
pub const READOUT_WIDTH: f32 = 220.0;
/// Width of a number field.
pub const FIELD_WIDTH: f32 = 68.0;
/// Width of the label left of a field, and of the one right of the first field of a row.
pub const LABEL_WIDTH: f32 = 60.0;
/// The label of the second field of a row.
pub const LABEL_WIDTH_RIGHT: f32 = 40.0;
/// The label of an axis (`X`, `Y`) in front of a field.
pub const AXIS_LABEL: f32 = 16.0;
/// Room at the right of a field for its unit.
pub const UNIT_ROOM: i8 = 26;
/// Height of a text field: a row less its frame.
pub const FIELD_HEIGHT: f32 = ROW - 4.0;
/// Vertical margin inside a text field.
pub const MARGIN_XXS: i8 = 2;
/// How far the unit of a field sits in from the field's right edge.
pub const UNIT_INSET: f32 = 5.0;
/// Horizontal padding of a tab around its text, both sides together.
pub const TAB_PADDING_X: f32 = 2.0 * SPACE_M;
/// Vertical inset of a tab's hover fill.
pub const TAB_HOVER_INSET: f32 = 2.0;
/// Height of the hairline between two groups of the top bar.
pub const GROUP_HAIRLINE: f32 = ICON_BUTTON - 8.0;
/// Minimum width of the Continue button.
pub const CONTINUE_WIDTH: f32 = 96.0;
/// The side of the dot of the Connect strip's indicator.
pub const DOT: f32 = 8.0;
/// Width of the bar that marks the current row of a list.
pub const MARKER_BAR: f32 = 2.0;
/// Where the value chip of a stock handle sits from its anchor (right, up).
pub const CHIP_OFFSET: egui::Vec2 = egui::vec2(8.0, -26.0);
/// How far a picker row's silhouette sits in from the row's left edge.
pub const ROW_ICON_INSET: f32 = 6.0;
/// Where a picker row's text starts from the row's left edge (after the silhouette).
pub const ROW_TEXT_INDENT: f32 = 26.0;
/// How far the picker's chevron sits in from the button's right edge.
pub const CHEVRON_INSET: f32 = 12.0;
/// Width the "Save as" name field leaves free to the right for the buttons beside it.
pub const SAVE_NAME_RESERVE: f32 = 64.0;
/// How much larger than the probe dot's diameter its focus ring is.
pub const DOT_FOCUS_ROOM: f32 = 4.0;
/// The width of a button of the kind control of the Tools tab's form (spec a9j7).
pub const KIND_BUTTON: f32 = 54.0;
/// The label column of the Tools tab's form.
pub const FORM_LABEL: f32 = 90.0;
/// The X axis of the work-zero marker (red).
pub const AXIS_X: Colour = Colour::from_rgb(0xE5, 0x48, 0x4D);
/// The Y axis of the work-zero marker (green).
pub const AXIS_Y: Colour = Colour::from_rgb(0x4C, 0xC3, 0x8A);
/// The Z axis of the work-zero marker (blue).
pub const AXIS_Z: Colour = Colour::from_rgb(0x4C, 0x8D, 0xFF);

/// The contrast ratio of two colours (WCAG 2.x), 1 to 21.
#[must_use]
pub fn contrast(a: Colour, b: Colour) -> f32 {
    let (a, b) = (luminance(a), luminance(b));
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

/// The relative luminance of a colour.
#[must_use]
pub fn luminance(colour: Colour) -> f32 {
    let channel = |value: u8| {
        let value = f32::from(value) / 255.0;
        if value <= 0.03928 {
            value / 12.92
        } else {
            ((value + 0.055) / 1.055).powf(2.4)
        }
    };
    let [red, green, blue, _] = colour.to_array();
    0.2126 * channel(red) + 0.7152 * channel(green) + 0.0722 * channel(blue)
}

/// Every text colour the panels draw with the backgrounds it is drawn on: its name, the text, the backgrounds. A test checks
/// that each pair has at least 4.5 : 1.
pub const TEXT_PAIRS: [(&str, Colour, &[Colour]); 9] = [
    (
        "text",
        TEXT,
        &[BG_VIEW, BG_PANEL, BG_RAISED, BG_HOVER, BG_PRESSED],
    ),
    (
        "secondary",
        TEXT_SECONDARY,
        &[BG_VIEW, BG_PANEL, BG_RAISED, BG_HOVER, BG_PRESSED],
    ),
    (
        "active",
        ACTIVE,
        &[BG_VIEW, BG_PANEL, BG_RAISED, BG_HOVER, BG_PRESSED],
    ),
    ("ok", OK, &[BG_PANEL, BG_RAISED]),
    ("warn", WARN, &[BG_PANEL, BG_RAISED, BG_HOVER]),
    ("error", ERROR, &[BG_PANEL, BG_RAISED]),
    (
        "on accent",
        TEXT_ON_ACCENT,
        &[ACCENT_FILL, ACCENT_FILL_ACTIVE],
    ),
    ("accent line", ACCENT, &[BG_PANEL]),
    // The name on the lit tag of a pressed switch (issue 90).
    ("on lit tag", BG_VIEW, &[OK, ERROR]),
];

/// No colour at all.
pub const NONE: Colour = Colour::TRANSPARENT;

/// The font of body text.
#[must_use]
pub fn font_body() -> egui::FontId {
    egui::FontId::proportional(BODY)
}

/// The font of units and captions.
#[must_use]
pub fn font_small() -> egui::FontId {
    egui::FontId::proportional(SMALL)
}

/// The accent at the opacity of a ghost or a marker (`alpha` 0 to 255).
#[must_use]
pub fn accent_alpha(alpha: u8) -> Colour {
    Colour::from_rgba_unmultiplied(ACCENT.r(), ACCENT.g(), ACCENT.b(), alpha)
}

/// The opacity of the dim behind a card or the start screen, 0 to 255: the view stays at 40 percent brightness.
pub const SCRIM_ALPHA: u8 = 153;

/// The dim behind a card or the start screen.
#[must_use]
pub fn scrim() -> Colour {
    Colour::from_rgba_unmultiplied(0, 0, 0, SCRIM_ALPHA)
}

/// A colour given as red, green, blue at the opacity of a marker.
#[must_use]
pub fn rgb_alpha([red, green, blue]: [u8; 3], alpha: u8) -> Colour {
    Colour::from_rgba_unmultiplied(red, green, blue, alpha)
}

/// The font of the chip that rides along a dragged edge.
#[must_use]
pub fn font_chip() -> egui::FontId {
    egui::FontId::proportional(SMALL + 1.0)
}

/// A section header: small, upper case, letter-spaced, secondary.
#[must_use]
pub fn section(text: &str) -> egui::RichText {
    egui::RichText::new(text.to_uppercase())
        .size(SMALL)
        .extra_letter_spacing(0.5)
        .color(TEXT_SECONDARY)
}

/// A caption or a unit.
#[must_use]
pub fn small(text: impl Into<String>) -> egui::RichText {
    egui::RichText::new(text.into())
        .size(SMALL)
        .color(TEXT_SECONDARY)
}

/// A label: secondary text.
#[must_use]
pub fn secondary(text: impl Into<String>) -> egui::RichText {
    egui::RichText::new(text.into()).color(TEXT_SECONDARY)
}

/// Text in a colour of the theme.
#[must_use]
pub fn coloured(text: impl Into<String>, colour: Colour) -> egui::RichText {
    egui::RichText::new(text.into()).color(colour)
}

/// The text of the primary button.
#[must_use]
pub fn on_accent(text: impl Into<String>) -> egui::RichText {
    egui::RichText::new(text.into()).color(TEXT_ON_ACCENT)
}

/// A line of a number or a name in the monospace font.
#[must_use]
pub fn mono(text: impl Into<String>) -> egui::RichText {
    egui::RichText::new(text.into()).monospace()
}

/// The frame of a panel: its fill and its padding.
pub fn panel_frame() -> egui::Frame {
    egui::Frame::NONE
        .fill(BG_PANEL)
        .inner_margin(egui::Margin::same(MARGIN_M))
}

/// The frame of the chip and the cards: raised, rounded, one hairline.
pub fn card_frame() -> egui::Frame {
    egui::Frame::NONE
        .fill(BG_RAISED)
        .stroke(egui::Stroke::new(1.0, LINE))
        .corner_radius(egui::CornerRadius::same(RADIUS))
        .inner_margin(egui::Margin::same(MARGIN_S))
}

/// Lines the Server log drawer shows without scrolling.
pub const DRAWER_LINES: f32 = 12.0;

/// The fewest and the most lines the drawer can be dragged to.
pub const DRAWER_MIN_LINES: f32 = 6.0;
/// See [`DRAWER_MIN_LINES`].
pub const DRAWER_MAX_LINES: f32 = 30.0;

/// The gap between two log lines, in points.
pub const LOG_LINE_GAP: f32 = 3.0;

/// What the drawer needs besides its lines: header, path and margins, in points.
pub const DRAWER_CHROME: f32 = 50.0;

/// Width of the cards over the view (No server, Starting, Server stopped), in points.
pub const SERVER_CARD_WIDTH: f32 = 400.0;

/// How far above the centre of the view a card sits, in points.
pub const SERVER_CARD_LIFT: f32 = 70.0;

/// The start screen's sheet (spec s9ke part B): its size at 1280 x 800, and the columns.
pub const SHEET: egui::Vec2 = egui::vec2(1200.0, 680.0);
/// The Recent column.
pub const RECENT_WIDTH: f32 = 240.0;
/// The Setup column.
pub const SETUP_WIDTH: f32 = 400.0;
/// The gaps inside the sheet of the start screen.
pub const ITEM_SPACING: egui::Vec2 = egui::vec2(SPACE_S, SPACE_XS);
/// The padding above and below the lines of a Recent row.
pub const RECENT_PAD: f32 = 3.0;
/// The Open button's width.
pub const OPEN_WIDTH: f32 = CONTINUE_WIDTH + 40.0;
/// The magnifier in the search field: the lens centre from the field's left edge, its radius, the handle's two ends.
pub const MAGNIFIER_CENTRE: egui::Vec2 = egui::vec2(13.0, -1.0);
/// See [`MAGNIFIER_CENTRE`].
pub const MAGNIFIER_RADIUS: f32 = 4.5;
/// See [`MAGNIFIER_CENTRE`].
pub const MAGNIFIER_HANDLE: [egui::Vec2; 2] = [egui::vec2(3.5, 3.5), egui::vec2(7.0, 7.0)];
/// The width of an area filter's field.
pub const LIMIT_FIELD_WIDTH: f32 = FIELD_WIDTH - 12.0;
/// The gap right of a cell of the machine list.
pub const CELL_GAP: f32 = 4.0;
/// A radio button: its centre from the row's left edge, and the box of a check box with its tick's inset.
pub const RADIO_INSET: f32 = SPACE_S + 6.0;
/// See [`RADIO_INSET`].
pub const CHECK_BOX: f32 = 12.0;
/// See [`RADIO_INSET`].
pub const CHECK_INSET: f32 = 3.0;
/// The name line of a Recent row.
pub const RECENT_NAME: f32 = 16.0;
/// The column header row of the machine list.
pub const LIST_HEADER: f32 = 18.0;
/// The narrowest name column of the machine list.
pub const NAME_MIN: f32 = 80.0;
/// The width of the Vendor and the Controller filter drop-downs.
pub const VENDOR_FILTER: f32 = 130.0;
/// See [`VENDOR_FILTER`].
pub const CONTROLLER_FILTER: f32 = 120.0;
/// A radio button: the radius of its circle and of its dot, and the room the label starts after its centre.
pub const RADIO_RADIUS: f32 = 5.5;
/// See [`RADIO_RADIUS`].
pub const RADIO_DOT: f32 = 3.0;
/// See [`RADIO_RADIUS`].
pub const RADIO_LABEL: f32 = 12.0;
/// The width of the state text at the right of a radio row.
pub const RADIO_STATE: f32 = 84.0;
/// The name of the chosen machine in the details.
pub const TITLE: f32 = 15.0;
/// A row of the Recent column: the name and two wrapped lines.
pub const RECENT_ROW: f32 = 54.0;
/// The room the sheet leaves above itself for the chip.
pub const SHEET_TOP: f32 = 56.0;
/// The footer of the sheet: error line, summary, Open.
pub const FOOTER: f32 = 56.0;

/// Text size of the Server log drawer in points.
pub const LOG_TEXT: f32 = 12.0;

/// The name of the machine in the details of the start screen.
#[must_use]
pub fn title(text: impl Into<String>) -> egui::RichText {
    egui::RichText::new(text.into()).size(TITLE)
}

/// A line of the Server log: monospace at [`LOG_TEXT`].
#[must_use]
pub fn log_line(text: impl Into<String>) -> egui::RichText {
    egui::RichText::new(text.into()).size(LOG_TEXT).monospace()
}

/// The 2 px ring of a control that has the keyboard focus.
pub fn focus_ring(painter: &egui::Painter, rect: egui::Rect) {
    painter.rect_stroke(
        rect.expand(1.0),
        egui::CornerRadius::same(RADIUS),
        egui::Stroke::new(2.0, ACCENT),
        egui::StrokeKind::Outside,
    );
}

/// Draws a hairline across the top of `ui`'s next row.
pub fn separator(ui: &mut egui::Ui) {
    ui.add_space(SPACE_S);
    let (rect, _) =
        ui.allocate_exact_size(egui::vec2(ui.available_width(), 1.0), egui::Sense::hover());
    ui.painter().rect_filled(rect, 0.0, LINE);
    ui.add_space(SPACE_S);
}

fn widget(fill: Colour, stroke: Colour, text: Colour) -> egui::style::WidgetVisuals {
    egui::style::WidgetVisuals {
        bg_fill: fill,
        weak_bg_fill: fill,
        bg_stroke: egui::Stroke::new(1.0, stroke),
        corner_radius: egui::CornerRadius::same(RADIUS),
        fg_stroke: egui::Stroke::new(1.0, text),
        expansion: 0.0,
    }
}

/// The egui visuals of the theme.
#[must_use]
pub fn visuals() -> egui::Visuals {
    let mut visuals = egui::Visuals::dark();
    visuals.override_text_color = None;
    visuals.weak_text_color = Some(TEXT_SECONDARY);
    visuals.panel_fill = BG_PANEL;
    visuals.window_fill = BG_RAISED;
    visuals.window_stroke = egui::Stroke::new(1.0, LINE);
    visuals.window_shadow = egui::Shadow::NONE;
    visuals.popup_shadow = egui::Shadow::NONE;
    visuals.window_corner_radius = egui::CornerRadius::same(RADIUS);
    visuals.menu_corner_radius = egui::CornerRadius::same(RADIUS);
    visuals.extreme_bg_color = BG_VIEW;
    visuals.faint_bg_color = BG_RAISED;
    visuals.text_edit_bg_color = Some(BG_VIEW);
    visuals.error_fg_color = ERROR;
    visuals.warn_fg_color = WARN;
    visuals.hyperlink_color = ACCENT;
    visuals.selection.bg_fill = ACCENT_FILL;
    visuals.selection.stroke = egui::Stroke::new(1.0, TEXT_ON_ACCENT);
    visuals.widgets.noninteractive = widget(BG_PANEL, LINE, TEXT);
    visuals.widgets.inactive = widget(BG_RAISED, LINE, TEXT);
    visuals.widgets.hovered = widget(BG_HOVER, LINE, TEXT);
    visuals.widgets.active = widget(BG_PRESSED, LINE, TEXT);
    visuals.widgets.open = widget(BG_PRESSED, LINE, TEXT);
    visuals
}

/// Gives egui's style (both themes, so that the system's choice does not matter) the colours, spacing and text sizes of
/// the theme. Call it once.
pub fn apply(ctx: &egui::Context) {
    ctx.set_theme(egui::ThemePreference::Dark);
    ctx.all_styles_mut(|style| {
        style.visuals = visuals();
        style.spacing.item_spacing = egui::vec2(SPACE_S, SPACE_XS);
        style.spacing.button_padding = egui::vec2(SPACE_S, SPACE_XS);
        style.spacing.interact_size = egui::vec2(ROW, ROW);
        style.spacing.combo_width = 0.0;
        style.spacing.indent = SPACE_M;
        for (text_style, size) in [
            (egui::TextStyle::Body, BODY),
            (egui::TextStyle::Button, BODY),
            (egui::TextStyle::Monospace, BODY),
            (egui::TextStyle::Heading, BODY + 2.0),
            (egui::TextStyle::Small, SMALL),
        ] {
            if let Some(font) = style.text_styles.get_mut(&text_style) {
                font.size = size;
            }
        }
    });
}

/// Width of the vendor column of a machine row on the start screen.
pub const COL_VENDOR: f32 = 92.0;
/// Width of the kind column of a machine row.
pub const COL_KIND: f32 = 48.0;
/// Width of the controller column of a machine row.
pub const COL_CONTROLLER: f32 = 96.0;
/// Width of the working-area column of a machine row.
pub const COL_AREA: f32 = 128.0;
/// Height of a row of the setup details.
pub const DETAIL_ROW: f32 = 20.0;
/// Width of the tag at the right of a detail row.
pub const DETAIL_TAG: f32 = 68.0;
/// Width of a detail's label.
pub const DETAIL_LABEL: f32 = 72.0;
/// How far an italic value stands inside its cell, so that its last glyph is not clipped.
pub const ITALIC_INSET: f32 = 3.0;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_contrast_of_black_on_white_is_21() {
        assert!((contrast(Colour::BLACK, Colour::WHITE) - 21.0).abs() < 0.01);
        assert!((contrast(TEXT, TEXT) - 1.0).abs() < 0.01);
    }
}
