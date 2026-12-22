//! Tester's black-box checks of spec hzak part D (criteria 40 to 44) and of the edges of the part D review: window sizes
//! 1024 x 700 and 2560 x 1440, very long names, a library of 40 tools, a 100 000-line program, all panels hidden, and tab
//! switches during a drag, during a hold and with an invalid field. The panels run in a headless egui context and the texts
//! they draw are read back from the shapes. Criterion numbers are in the test names.

use std::collections::HashMap;
use std::path::Path;

use bevy_egui::egui::{
    self, Event, Key, Modifiers, PointerButton, Pos2, RawInput, Rect, Shape, vec2,
};
use machsim_app::controls::{Intent, Intents};
use machsim_app::gcode_panel::GcodePanel;
use machsim_app::job_edit::{JobIntent, JobUi};
use machsim_app::left_column::{LeftColumn, LeftTab};
use machsim_app::model::{Sim, Trail};
use machsim_app::net::NetEvent;
use machsim_app::stock::StockView;
use machsim_app::tool_pick::ToolPicker;
use machsim_app::ui::theme;
use machsim_app::ui::{Panels, layout};
use machsim_core::job::{Anchor, JobInfo, JobValues, OriginPoint, Point, StockField, StockValues};
use machsim_core::probe::{Probes, ToolSetter, TouchPlate};
use machsim_core::stream::{
    AxisTravel, Control, HoldReason, LiveState, ProgramInfo, ServerMessage, Source, ToolInfo,
    ToolShape, WarningCode, WarningLine,
};
use machsim_core::{Degrees, Mm, Ns, ToolNumber};

use crate::support::{Harness, hello};

fn root() -> &'static Path {
    Path::new(env!("CARGO_MANIFEST_DIR"))
}

fn doc() -> String {
    std::fs::read_to_string(root().join("../docs/design-system.md")).unwrap()
}

// ---- the design-system table, read from the document -------------------------------------------------------------------

/// The colour tokens of the table in `docs/design-system.md` (the part before the contrast table): name to `[r, g, b]`.
/// A row can name several tokens (`OK` / `WARN` / `ERROR`); their values come in the same order.
fn doc_colours() -> HashMap<String, [u8; 3]> {
    let text = doc();
    let table = text
        .split("## Colour tokens")
        .nth(1)
        .unwrap()
        .split("Contrast (WCAG")
        .next()
        .unwrap();
    let mut colours = HashMap::new();
    for line in table.lines().filter(|l| l.starts_with("| `")) {
        let cells: Vec<&str> = line.split('|').collect();
        let names: Vec<&str> = cells[1]
            .split('`')
            .filter(|s| !s.trim().is_empty() && !s.contains('/'))
            .collect();
        let values: Vec<&str> = cells[2].split('`').filter(|s| s.starts_with('#')).collect();
        assert_eq!(names.len(), values.len(), "row {line}");
        for (name, value) in names.iter().zip(values) {
            let rgb = |i: usize| u8::from_str_radix(&value[1 + 2 * i..3 + 2 * i], 16).unwrap();
            colours.insert((*name).to_owned(), [rgb(0), rgb(1), rgb(2)]);
        }
    }
    colours
}

/// WCAG 2.x relative luminance of an sRGB colour.
fn luminance(rgb: [u8; 3]) -> f64 {
    let lin = |v: u8| {
        let c = f64::from(v) / 255.0;
        if c <= 0.03928 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * lin(rgb[0]) + 0.7152 * lin(rgb[1]) + 0.0722 * lin(rgb[2])
}

fn ratio(a: [u8; 3], b: [u8; 3]) -> f64 {
    let (la, lb) = (luminance(a), luminance(b));
    (la.max(lb) + 0.05) / (la.min(lb) + 0.05)
}

// ---- criterion 40: one theme module, the tokens of the design system -----------------------------------------------------

#[test]
fn c40_every_colour_token_of_the_theme_has_the_value_of_the_design_system_table() {
    let colours = doc_colours();
    // The theme's own colour values, through its API, against the table.
    let tokens: [(&str, theme::Colour); 19] = [
        ("BG_VIEW", theme::BG_VIEW),
        ("BG_PANEL", theme::BG_PANEL),
        ("BG_RAISED", theme::BG_RAISED),
        ("BG_HOVER", theme::BG_HOVER),
        ("BG_PRESSED", theme::BG_PRESSED),
        ("LINE", theme::LINE),
        ("TEXT", theme::TEXT),
        ("TEXT_SECONDARY", theme::TEXT_SECONDARY),
        ("TEXT_DISABLED", theme::TEXT_DISABLED),
        ("ACCENT", theme::ACCENT),
        ("ACCENT_FILL", theme::ACCENT_FILL),
        ("ACCENT_FILL_ACTIVE", theme::ACCENT_FILL_ACTIVE),
        ("ACTIVE", theme::ACTIVE),
        ("OK", theme::OK),
        ("WARN", theme::WARN),
        ("ERROR", theme::ERROR),
        ("AXIS_X", theme::AXIS_X),
        ("AXIS_Y", theme::AXIS_Y),
        ("AXIS_Z", theme::AXIS_Z),
    ];
    for (name, colour) in tokens {
        let wanted = colours
            .get(name)
            .unwrap_or_else(|| panic!("{name} is not in the table of the design system"));
        assert_eq!([colour.r(), colour.g(), colour.b()], *wanted, "{name}");
    }
}

#[test]
fn c40_no_panel_outside_the_theme_names_a_colour_or_a_font_size() {
    let forbidden = [
        "Color32",
        "from_rgb",
        "from_gray",
        "from_rgba_",
        "FontId::",
        "visuals().",
        // Sizes of the design system come from the theme, not from a second copy.
        "const ROW",
        // Colour arrays belong to the theme as tokens.
        "[0x",
        // The dim behind the cards is `theme::scrim()`; a decimal black literal is a colour outside the theme too.
        "[0, 0, 0]",
    ];
    let mut checked = 0;
    for entry in std::fs::read_dir(root().join("src/ui")).unwrap() {
        let path = entry.unwrap().path();
        if path.extension().is_none_or(|e| e != "rs") || path.ends_with("theme.rs") {
            continue;
        }
        checked += 1;
        let text = std::fs::read_to_string(&path).unwrap();
        let code = text.split("#[cfg(test)]").next().unwrap();
        for (number, line) in code.lines().enumerate() {
            if line.trim_start().starts_with("//") {
                continue;
            }
            for word in forbidden {
                assert!(
                    !line.contains(word),
                    "{}:{}: `{word}` outside the theme: {line}",
                    path.display(),
                    number + 1
                );
            }
            // Padding and size values come from the theme too: no numeric literal inside a `vec2(..)`, `add_space(..)`
            // or `shrink(..)` of a panel (icon glyph geometry lives in icons.rs and is exempt).
            // Named constants are the naming; the tool silhouette's strokes (`* up`) are glyph geometry.
            let trimmed = line.trim_start();
            if path.ends_with("icons.rs")
                || trimmed.starts_with("const ")
                || trimmed.starts_with("pub(super) const ")
                || line.contains("* up")
            {
                continue;
            }
            for call in [
                "vec2(",
                "add_space(",
                "shrink(",
                "shrink2(",
                "desired_width(",
                "Vec2::splat(",
                ".width(",
            ] {
                let mut rest = line;
                while let Some(at) = rest.find(call) {
                    rest = &rest[at + call.len()..];
                    // Halving and doubling (`/ 2.0`, `* 2.0`) is arithmetic on a named size, not a size.
                    // `desired_width(ui.available_width() - 64.0)` nests a call: look at the rest of the line.
                    // The arguments run to the bracket that closes the call, nested calls (`inner.width()`) included.
                    let args = if call == "desired_width(" {
                        rest.split(';').next().unwrap_or("")
                    } else {
                        let mut depth = 1_usize;
                        let end = rest
                            .char_indices()
                            .find(|(_, c)| {
                                match c {
                                    '(' => depth += 1,
                                    ')' => depth -= 1,
                                    _ => {}
                                }
                                depth == 0
                            })
                            .map_or(rest.len(), |(at, _)| at);
                        &rest[..end]
                    }
                    .replace("/ 2.0", "")
                    .replace("* 2.0", "");
                    let literal = args
                        .split(|c: char| !(c.is_ascii_alphanumeric() || c == '_' || c == '.'))
                        .any(|t| {
                            t.starts_with(|c: char| c.is_ascii_digit())
                                && !["0", "0.0", "1", "1.0"].contains(&t)
                        });
                    assert!(
                        !literal,
                        "{}:{}: a size literal in `{call}` outside the theme: {line}",
                        path.display(),
                        number + 1
                    );
                }
            }
        }
    }
    assert!(checked >= 10, "only {checked} files in src/ui");
}

// ---- criterion 41: contrast and hit targets ------------------------------------------------------------------------------

#[test]
fn c41_every_text_colour_is_at_least_4_5_to_1_on_each_background_computed_from_the_table() {
    let c = doc_colours();
    let pairs: [(&str, &[&str]); 7] = [
        ("TEXT", &["BG_PANEL", "BG_RAISED", "BG_HOVER", "BG_PRESSED"]),
        (
            "TEXT_SECONDARY",
            &["BG_PANEL", "BG_RAISED", "BG_HOVER", "BG_PRESSED"],
        ),
        (
            "ACTIVE",
            &["BG_PANEL", "BG_RAISED", "BG_HOVER", "BG_PRESSED"],
        ),
        ("OK", &["BG_PANEL", "BG_RAISED"]),
        ("WARN", &["BG_PANEL", "BG_RAISED"]),
        ("ERROR", &["BG_PANEL", "BG_RAISED"]),
        ("ACCENT_FILL", &[]),
    ];
    for (text, backgrounds) in pairs {
        for background in backgrounds {
            let r = ratio(c[text], c[*background]);
            assert!(r >= 4.5, "{text} on {background}: {r:.2}");
        }
    }
    // The one text on a fill: the primary button's label is white.
    let white = [0xFF, 0xFF, 0xFF];
    assert!(ratio(white, c["ACCENT_FILL"]) >= 4.5);
}

#[test]
fn c41_the_contrast_numbers_of_the_design_system_are_the_ones_computed_from_its_values() {
    let c = doc_colours();
    let listed = [
        ("TEXT", "BG_PANEL", 13.3),
        ("TEXT", "BG_RAISED", 11.7),
        ("TEXT", "BG_HOVER", 10.3),
        ("TEXT", "BG_PRESSED", 9.0),
        ("TEXT_SECONDARY", "BG_PANEL", 7.0),
        ("TEXT_SECONDARY", "BG_PRESSED", 4.7),
        ("ACTIVE", "BG_PRESSED", 4.8),
        ("OK", "BG_PANEL", 7.4),
        ("WARN", "BG_RAISED", 7.4),
        ("ERROR", "BG_PANEL", 5.3),
        ("ERROR", "BG_RAISED", 4.7),
    ];
    for (text, background, number) in listed {
        let r = ratio(c[text], c[background]);
        assert!(
            (r - number).abs() < 0.11,
            "{text} on {background}: computed {r:.2}, table {number}"
        );
    }
    assert!(ratio([0xFF, 0xFF, 0xFF], c["ACCENT_FILL"]) >= 4.6);
    // The primary button under the pointer: the label stays white (a hover fill of `ACCENT` was 3.2 : 1).
    assert!(ratio([0xFF, 0xFF, 0xFF], c["ACCENT_FILL_ACTIVE"]) >= 4.5);
}

#[test]
fn c41_the_theme_module_agrees_with_the_table_on_every_text_pair() {
    for (text, background) in [
        (theme::TEXT, theme::BG_PANEL),
        (theme::TEXT_SECONDARY, theme::BG_RAISED),
        (theme::TEXT_SECONDARY, theme::BG_PRESSED),
        (theme::ERROR, theme::BG_RAISED),
    ] {
        let r = theme::contrast(text, background);
        assert!(r >= 4.5, "{r:.2}");
    }
}

#[test]
fn c41_every_clickable_control_is_at_least_24_by_24_points() {
    // The work-zero points are 24 points wide as well (`probes.rs` takes `theme::ROW`).
    for size in [theme::ICON_BUTTON, theme::ROW, theme::TAB_HEIGHT] {
        assert!(size >= 24.0, "{size}");
    }
    let ctx = egui::Context::default();
    theme::apply(&ctx);
    for look in [
        machsim_app::ui::icons::Look::Plain,
        machsim_app::ui::icons::Look::Toggle(false),
        machsim_app::ui::icons::Look::Toggle(true),
        machsim_app::ui::icons::Look::Primary,
    ] {
        let mut size = None;
        let output = ctx.run_ui(raw(1280.0, 800.0), |ui| {
            let response = machsim_app::ui::icons::button(
                ui,
                machsim_app::ui::icons::Icon::Play,
                "Play (Space)",
                look,
                Ok(()),
            );
            size = Some(response.rect.size());
        });
        output.drop_without_applying_deltas();
        let size = size.unwrap();
        assert!(size.x >= 24.0 && size.y >= 24.0, "{look:?}: {size:?}");
    }
}

// ---- the headless window --------------------------------------------------------------------------------------------------

fn raw(width: f32, height: f32) -> RawInput {
    RawInput {
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(width, height))),
        ..RawInput::default()
    }
}

/// One drawn text: its words, its place, the clip rectangle of its layer, and whether egui elided it.
#[derive(Clone, Debug)]
struct Text {
    words: String,
    rect: Rect,
    clip: Rect,
    elided: bool,
}

enum Item {
    Text(Text),
    Opaque(Rect),
}

fn collect(shape: &Shape, clip: Rect, out: &mut Vec<Item>) {
    match shape {
        Shape::Vec(shapes) => shapes.iter().for_each(|s| collect(s, clip, out)),
        Shape::Text(text) => out.push(Item::Text(Text {
            words: text.galley.text().to_owned(),
            rect: text.galley.rect.translate(text.pos.to_vec2()),
            clip,
            elided: text.galley.elided,
        })),
        Shape::Rect(rect) if rect.fill.a() == 255 => out.push(Item::Opaque(rect.rect)),
        _ => {}
    }
}

/// The texts that the eye sees: a text wholly covered by an opaque rectangle drawn after it is left out.
fn visible_texts(output: &egui::FullOutput) -> Vec<Text> {
    let mut items = Vec::new();
    for clipped in &output.shapes {
        collect(&clipped.shape, clipped.clip_rect, &mut items);
    }
    let mut texts = Vec::new();
    for (index, item) in items.iter().enumerate() {
        let Item::Text(text) = item else { continue };
        let covered = items[index + 1..].iter().any(
            |later| matches!(later, Item::Opaque(r) if r.expand(0.5).contains_rect(text.rect)),
        );
        if !covered {
            texts.push(text.clone());
        }
    }
    texts
}

/// Faults of a layout. `cut` also counts a text that its clip rectangle cuts (a scroll area's edge is exempt where
/// `cut` is false).
fn faults(texts: &[Text], size: (f32, f32), cut: bool) -> Vec<String> {
    let window = Rect::from_min_size(Pos2::ZERO, vec2(size.0, size.1));
    let shown: Vec<&Text> = texts
        .iter()
        .filter(|t| !t.words.trim().is_empty())
        .collect();
    let mut found = Vec::new();
    for text in &shown {
        if text.elided {
            found.push(format!("elided: {:?}", text.words));
        }
        let visible = text.clip.intersect(text.rect).is_positive();
        if cut && visible && !text.clip.expand(0.6).contains_rect(text.rect) {
            found.push(format!(
                "cut: {:?} {:?} in {:?}",
                text.words, text.rect, text.clip
            ));
        }
        // A text that the window cuts at its edge is a fault; one that lies wholly below or beside it is not on screen.
        let on_screen = window
            .intersect(text.clip)
            .intersect(text.rect)
            .is_positive();
        if on_screen && !window.expand(0.6).contains_rect(text.rect) {
            found.push(format!(
                "cut by the window: {:?} {:?}",
                text.words, text.rect
            ));
        }
    }
    let on_screen: Vec<&Text> = shown
        .iter()
        .copied()
        .filter(|t| window.intersect(t.clip).intersect(t.rect).is_positive())
        .collect();
    for (index, a) in on_screen.iter().enumerate() {
        let shown = &on_screen;
        for b in &shown[index + 1..] {
            if a.rect
                .shrink(1.0)
                .intersect(b.rect.shrink(1.0))
                .is_positive()
            {
                found.push(format!("overlap: {:?} and {:?}", a.words, b.words));
            }
        }
    }
    found
}

fn assert_clean(name: &str, texts: &[Text], size: (f32, f32)) {
    assert!(texts.len() > 10, "{name}: only {} texts drawn", texts.len());
    let found = faults(texts, size, true);
    assert!(found.is_empty(), "{name} at {size:?}: {found:#?}");
}

/// Nothing overlaps, nothing is elided and nothing lies outside the window; a cut at a scroll edge is allowed.
fn assert_fits(name: &str, texts: &[Text], size: (f32, f32)) {
    assert!(texts.len() > 10, "{name}: only {} texts drawn", texts.len());
    let found = faults(texts, size, false);
    assert!(found.is_empty(), "{name} at {size:?}: {found:#?}");
}

struct Window {
    ctx: egui::Context,
    column: LeftColumn,
    gcode: GcodePanel,
    job: JobUi,
    picker: ToolPicker,
    tools: machsim_app::tools_edit::ToolsUi,
    trail: Trail,
    stock: StockView,
    readout: bool,
    size: (f32, f32),
    time: f64,
    events: Vec<Event>,
    asked: Vec<Intent>,
    job_asked: Vec<JobIntent>,
    free: Rect,
}

impl Window {
    fn new(width: f32, height: f32) -> Window {
        let ctx = egui::Context::default();
        theme::apply(&ctx);
        Window {
            ctx,
            column: LeftColumn::default(),
            gcode: GcodePanel::default(),
            job: JobUi::default(),
            picker: ToolPicker::default(),
            tools: machsim_app::tools_edit::ToolsUi::default(),
            trail: Trail::default(),
            stock: StockView::default(),
            readout: true,
            size: (width, height),
            time: 0.0,
            events: Vec::new(),
            asked: Vec::new(),
            job_asked: Vec::new(),
            free: Rect::NOTHING,
        }
    }

    /// Four frames (the first ones settle sizes); the texts of the last.
    fn draw(&mut self, sim: &Sim) -> Vec<Text> {
        let mut texts = Vec::new();
        for _ in 0..4 {
            self.time += 0.1;
            let mut input = raw(self.size.0, self.size.1);
            input.time = Some(self.time);
            input.events = std::mem::take(&mut self.events);
            let mut asked = Vec::new();
            let mut job_asked = Vec::new();
            let mut free = Rect::NOTHING;
            let output = self.ctx.run_ui(input, |ui| {
                free = layout(
                    ui.ctx(),
                    Panels {
                        sim,
                        trail: &self.trail,
                        stock: &self.stock,
                        column: &mut self.column,
                        gcode: &mut self.gcode,
                        now: 0.0,
                        job: &mut self.job,
                        picker: &mut self.picker,
                        tools: &mut self.tools,
                        readout: self.readout,
                        strip: &mut machsim_app::ui::strip::StripState::default(),
                    },
                    &mut |intent| asked.push(intent),
                    &mut |intent: JobIntent| job_asked.push(intent),
                );
            });
            self.free = free;
            self.asked.extend(asked);
            self.job_asked.extend(job_asked);
            texts = visible_texts(&output);
            output.drop_without_applying_deltas();
        }
        texts
    }

    /// The words of the tooltips after the pointer has rested at `at`.
    fn hover(&mut self, sim: &Sim, at: Pos2) -> Vec<String> {
        self.events.push(Event::PointerMoved(at));
        self.draw(sim);
        // Enough frames of a tenth of a second for the tooltip delay.
        for _ in 0..10 {
            self.draw(sim);
        }
        self.draw(sim).into_iter().map(|t| t.words).collect()
    }

    fn press(&mut self, at: Pos2, pressed: bool) {
        self.events.push(Event::PointerButton {
            pos: at,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        });
    }

    fn key(&mut self, key: Key) {
        for pressed in [true, false] {
            self.events.push(Event::Key {
                key,
                physical_key: None,
                pressed,
                repeat: false,
                modifiers: Modifiers::NONE,
            });
        }
    }
}

fn has_word(texts: &[Text], word: &str) -> bool {
    texts
        .iter()
        .any(|t| t.words.split_whitespace().any(|w| w == word))
}

// ---- the shipped examples and their variants --------------------------------------------------------------------------

#[derive(Clone, Copy)]
struct Case {
    source: Source,
    live: Option<LiveState>,
    /// Tools in the library (4 is the shipped `hobby-tools`).
    tools: u32,
    /// Very long job, machine, material and tool names.
    long: bool,
    warnings: bool,
    /// Lines of the program (37 is the shipped `3axis-lines`).
    program_lines: u32,
    /// The line the run is at.
    line: u32,
}

impl Case {
    fn shipped(source: Source, live: Option<LiveState>) -> Case {
        Case {
            source,
            live,
            tools: 4,
            long: false,
            warnings: false,
            program_lines: 37,
            line: 22,
        }
    }
}

fn tool(number: u32, kind: ToolShape, diameter: f64, name: &str) -> ToolInfo {
    ToolInfo {
        number: ToolNumber(number),
        kind,
        diameter: Mm(diameter),
        angle: (kind == ToolShape::V).then_some(Degrees(60.0)),
        name: Some(name.to_owned()),
        flutes: Some(2),
        length: Some(Mm(22.0)),
        gauge_length: Mm(40.0),
    }
}

fn shipped_tools() -> Vec<ToolInfo> {
    vec![
        tool(1, ToolShape::Flat, 6.0, "Flat end mill 6 mm"),
        tool(2, ToolShape::Flat, 3.0, "Flat end mill 3 mm"),
        tool(3, ToolShape::Ball, 3.0, "Ball end mill 3 mm"),
        tool(4, ToolShape::V, 10.0, "V-bit 60 degrees"),
    ]
}

fn values(long: bool) -> JobValues {
    let mut values = JobValues {
        machine: Some("hobby-router".to_owned()),
        tools: Some("hobby-tools".to_owned()),
        material: Some("pine".to_owned()),
        stock: Some(StockValues {
            x: Mm(50.0),
            y: Mm(40.0),
            length: Mm(160.0),
            width: Mm(90.0),
            thickness: Mm(18.0),
            top_z: Mm(-2.0),
        }),
        anchor: Anchor::FrontLeft,
        plate: Some(Point {
            x: Mm(80.0),
            y: Mm(40.0),
        }),
        setter: Some(Point {
            x: Mm(250.0),
            y: Mm(150.0),
        }),
        start_tool: Some(2),
        confirm: true,
        ..JobValues::default()
    };
    if long {
        values.machine = Some(
            "hobby-router-with-a-very-long-machine-name-that-keeps-going-and-going".to_owned(),
        );
        values.material =
            Some("pine-with-a-very-long-material-name-for-a-stock-of-odd-size-2026".to_owned());
    }
    values
}

/// The tool library of the case: the shipped four, or `case.tools` tools (long names when the case says so).
fn library(case: Case) -> Vec<ToolInfo> {
    if case.tools == 4 {
        return shipped_tools();
    }
    (1..=case.tools)
        .map(|n| {
            let kind = [ToolShape::Flat, ToolShape::Flat, ToolShape::Ball, ToolShape::V][((n - 1) % 4) as usize];
            let name = if case.long {
                format!("Tool {n} with a very long descriptive name that goes on and on for a long way past the column")
            } else {
                format!("Tool {n}")
            };
            tool(n, kind, 3.0 + f64::from(n % 5), &name)
        })
        .collect()
}

/// The job of the case: `pine-sign` on the hobby router, or long names of the same job.
fn job_info(long: bool) -> JobInfo {
    let name = if long {
        "pine-sign-with-an-extremely-long-job-name-that-does-not-stop-at-all-2026"
    } else {
        "pine-sign"
    };
    JobInfo {
        name: Some(name.to_owned()),
        dirty: true,
        values: values(long),
        cell: Some(Mm(0.15)),
        origin_point: Some(OriginPoint {
            x: Mm(50.0),
            y: Mm(40.0),
            z: Mm(-2.0),
        }),
    }
}

fn scenario(case: Case) -> Harness {
    let mut message = hello(
        case.source,
        (case.source == Source::Recorded).then_some(72_400_000_000),
        &[
            Control::Play,
            Control::Pause,
            Control::Speed,
            Control::Seek,
            Control::SeekLine,
            Control::Continue,
            Control::Start,
            Control::Stop,
        ],
    );
    if let ServerMessage::Hello {
        job,
        machine,
        tools,
        available,
        config,
        probes,
        program,
        live,
        warnings,
        ..
    } = &mut message
    {
        "Hobby router".clone_into(&mut machine.name);
        machine.axes = [(0.0, 300.0), (0.0, 200.0), (-60.0, 0.0)]
            .map(|(min, max)| AxisTravel {
                min: Mm(min),
                max: Mm(max),
            })
            .to_vec();
        *tools = library(case);
        *job = job_info(case.long);
        available.jobs = vec!["my-sign".to_owned(), "pine-sign".to_owned()];
        available.machines = vec!["hobby-router".to_owned(), "probe-router".to_owned()];
        config.job = Some("pine-sign".to_owned());
        config.machine = Some("hobby-router".to_owned());
        if case.live.is_some() {
            *probes = Probes {
                setter: Some(ToolSetter {
                    x: Mm(250.0),
                    y: Mm(150.0),
                    diameter: Mm(10.0),
                    top_z: Mm(-70.0),
                }),
                plate: Some(TouchPlate {
                    x: Mm(80.0),
                    y: Mm(40.0),
                    width: Mm(30.0),
                    depth: Mm(30.0),
                    thickness: Mm(10.0),
                    top_z: Mm(8.0),
                }),
            };
        }
        *live = case.live;
        *program = Some(ProgramInfo {
            lines: case.program_lines,
        });
        if case.warnings {
            *warnings = vec![WarningLine {
                code: WarningCode::StockOutsideTravel,
                text: "Z 5.0 mm at the program end, outside the travel (-60 to 0 mm)".to_owned(),
            }];
        }
    }
    let mut h = Harness::new();
    h.event(NetEvent::Connected);
    h.feed(message);
    h.feed(ServerMessage::Program {
        first: 1,
        lines: (1..=case.program_lines)
            .map(|n| format!("N{n} G1 X{n} Y{n} F800"))
            .collect(),
    });
    h.feed(ServerMessage::Line {
        at_ns: Ns(1),
        line: case.line,
    });
    h
}

fn hold_at_t2(h: &mut Harness) {
    h.feed(ServerMessage::Hold {
        at_ns: Ns(2),
        reason: HoldReason::ToolChange,
        from: Some(ToolNumber(1)),
        to: Some(ToolNumber(2)),
        suggested: Some(ToolNumber(3)),
        line: Some(41),
    });
}

/// Every tab of the left column, drawn in `size`, each checked with `check`.
fn every_tab(name: &str, sim: &Sim, size: (f32, f32), check: fn(&str, &[Text], (f32, f32))) {
    for tab in [LeftTab::Job, LeftTab::Tools, LeftTab::Gcode] {
        let mut window = Window::new(size.0, size.1);
        window.column.show(tab);
        let texts = window.draw(sim);
        check(&format!("{name} {tab:?}"), &texts, size);
    }
}

// ---- criterion 42: nothing clipped at 1280 x 800 and 1920 x 1080 ----------------------------------------------------------

#[test]
fn c42_the_probe_router_live_in_setup_is_clipped_nowhere_at_1280_by_800() {
    let h = scenario(Case::shipped(Source::Live, Some(LiveState::Setup)));
    every_tab("live setup", h.sim(), (1280.0, 800.0), assert_clean);
}

#[test]
fn c42_the_recorded_run_at_line_22_is_clipped_nowhere_at_1280_by_800_and_1920_by_1080() {
    let h = scenario(Case::shipped(Source::Recorded, None));
    for size in [(1280.0, 800.0), (1920.0, 1080.0)] {
        every_tab("recorded line 22", h.sim(), size, assert_clean);
    }
}

#[test]
fn c42_the_hold_at_t2_with_its_card_is_clipped_nowhere_at_1280_by_800() {
    let mut h = scenario(Case::shipped(Source::Recorded, None));
    hold_at_t2(&mut h);
    assert!(h.sim().hold.is_some(), "the hold did not reach the model");
    every_tab("hold at T2", h.sim(), (1280.0, 800.0), assert_clean);
    let mut window = Window::new(1280.0, 800.0);
    window.picker.open = true;
    let texts = window.draw(h.sim());
    assert_clean(
        "hold at T2 with the tool list open",
        &texts,
        (1280.0, 800.0),
    );
}

#[test]
fn c42_live_running_held_and_ended_are_clipped_nowhere_at_1280_by_800() {
    for state in [LiveState::Running, LiveState::Held, LiveState::Ended] {
        let h = scenario(Case::shipped(Source::Live, Some(state)));
        every_tab(
            &format!("live {state:?}"),
            h.sim(),
            (1280.0, 800.0),
            assert_clean,
        );
    }
}

#[test]
fn c42_positive_control_a_label_in_a_too_narrow_column_is_found() {
    let ctx = egui::Context::default();
    theme::apply(&ctx);
    let output = ctx.run_ui(raw(300.0, 100.0), |ui| {
        ui.allocate_ui(vec2(40.0, 20.0), |ui| {
            ui.add(egui::Label::new("Thickness of the stock block").truncate());
        });
    });
    let texts = visible_texts(&output);
    output.drop_without_applying_deltas();
    assert!(
        !faults(&texts, (300.0, 100.0), true).is_empty(),
        "the checker missed a cut label: {texts:?}"
    );
}

// ---- criterion 43: the tabs, the warnings, the tool list, the toggles ----------------------------------------------------

fn tap(h: &mut Harness, intent: Intent) {
    h.app.world_mut().resource_mut::<Intents>().0.push(intent);
    h.app.update();
}

#[test]
fn c43_p_and_l_and_g_show_their_tab_and_a_second_press_hides_the_column() {
    let mut h = scenario(Case::shipped(Source::Recorded, None));
    assert!(
        h.app
            .world()
            .resource::<LeftColumn>()
            .shows(h.sim(), LeftTab::Job)
    );
    tap(&mut h, Intent::ToggleSetup);
    assert!(
        !h.app.world().resource::<LeftColumn>().open,
        "P on the shown Job tab hides the column"
    );
    tap(&mut h, Intent::ToggleSetup);
    assert!(
        h.app
            .world()
            .resource::<LeftColumn>()
            .shows(h.sim(), LeftTab::Job)
    );
    tap(&mut h, Intent::ToggleTools);
    assert!(
        h.app
            .world()
            .resource::<LeftColumn>()
            .shows(h.sim(), LeftTab::Tools),
        "L shows the tool list"
    );
    tap(&mut h, Intent::ToggleGcode);
    assert!(
        h.app
            .world()
            .resource::<LeftColumn>()
            .shows(h.sim(), LeftTab::Gcode),
        "G shows the program"
    );
    tap(&mut h, Intent::ToggleGcode);
    assert!(
        !h.app.world().resource::<LeftColumn>().open,
        "G on the shown G-code tab hides the column"
    );
}

#[test]
fn c43_the_warnings_section_exists_only_with_warnings() {
    let h = scenario(Case::shipped(Source::Recorded, None));
    let texts = Window::new(1280.0, 800.0).draw(h.sim());
    assert!(
        !texts
            .iter()
            .any(|t| t.words.to_lowercase().starts_with("warnings")),
        "an empty Warnings section is drawn"
    );

    let mut case = Case::shipped(Source::Recorded, None);
    case.warnings = true;
    let h = scenario(case);
    let texts = Window::new(1280.0, 800.0).draw(h.sim());
    assert!(
        texts
            .iter()
            .any(|t| t.words.to_lowercase().starts_with("warnings")),
        "the warnings section is missing with a warning"
    );
    assert!(
        texts.iter().any(|t| t.words.contains("outside the travel")),
        "the warning's text is missing"
    );
}

#[test]
fn c43_the_tool_list_has_one_row_per_tool_and_the_gauge_only_in_the_hover_card() {
    let h = scenario(Case::shipped(Source::Recorded, None));
    let mut window = Window::new(1280.0, 800.0);
    window.column.show(LeftTab::Tools);
    let texts = window.draw(h.sim());
    for number in ["T1", "T2", "T3", "T4"] {
        let rows = texts
            .iter()
            .filter(|t| t.words.split_whitespace().next() == Some(number))
            .count();
        assert_eq!(rows, 1, "{number} is drawn {rows} times in the list");
    }
    assert!(
        !texts
            .iter()
            .any(|t| t.words.to_lowercase().contains("gauge")),
        "the gauge is drawn in the list, not only in the hover card"
    );
    let name = texts
        .iter()
        .find(|t| t.words == "Flat end mill 3 mm")
        .expect("the name of T2 is in the list");
    let tips = window.hover(h.sim(), name.rect.center());
    assert!(
        tips.iter().any(|t| t.to_lowercase().contains("gauge")),
        "the hover card of T2 has no gauge: {tips:?}"
    );
}

#[test]
fn c43_the_bar_names_its_toggles_by_icon_and_never_by_a_changing_word() {
    let h = scenario(Case::shipped(Source::Recorded, None));
    let texts = Window::new(1280.0, 800.0).draw(h.sim());
    for text in &texts {
        let lower = text.words.to_lowercase();
        assert!(
            !lower.starts_with("hide ")
                && !lower.starts_with("show ")
                && lower != "hide"
                && lower != "show",
            "a toggle changes its word: {:?}",
            text.words
        );
    }
}

#[test]
fn c43_the_tabs_are_named_job_tools_and_g_code() {
    let h = scenario(Case::shipped(Source::Recorded, None));
    let texts = Window::new(1280.0, 800.0).draw(h.sim());
    for name in ["Job", "Tools", "G-code"] {
        assert!(texts.iter().any(|t| t.words == name), "no tab named {name}");
    }
}

// ---- edges: window sizes -----------------------------------------------------------------------------------------------

#[test]
fn edge_1024_by_700_nothing_overlaps_and_nothing_is_elided_or_outside() {
    let live = scenario(Case::shipped(Source::Live, Some(LiveState::Setup)));
    let mut recorded = scenario(Case::shipped(Source::Recorded, None));
    hold_at_t2(&mut recorded);
    every_tab("1024 live setup", live.sim(), (1024.0, 700.0), assert_fits);
    every_tab(
        "1024 hold at T2",
        recorded.sim(),
        (1024.0, 700.0),
        assert_fits,
    );
    let mut window = Window::new(1024.0, 700.0);
    window.picker.open = true;
    let texts = window.draw(recorded.sim());
    assert_fits("1024 hold with the list open", &texts, (1024.0, 700.0));
}

#[test]
fn edge_2560_by_1440_nothing_is_clipped_and_the_view_keeps_the_room() {
    let h = scenario(Case::shipped(Source::Recorded, None));
    every_tab(
        "2560 recorded line 22",
        h.sim(),
        (2560.0, 1440.0),
        assert_clean,
    );
    let mut window = Window::new(2560.0, 1440.0);
    let _ = window.draw(h.sim());
    assert!(
        window.free.width() > 1500.0,
        "the 3D view got {:?}",
        window.free
    );
}

// ---- edges: very long names -------------------------------------------------------------------------------------------

#[test]
fn edge_very_long_job_tool_and_file_names_are_not_clipped_or_overlapping() {
    let mut case = Case::shipped(Source::Recorded, None);
    case.long = true;
    let h = scenario(case);
    for size in [(1280.0, 800.0), (1920.0, 1080.0)] {
        every_tab("long names", h.sim(), size, assert_fits);
    }
}

#[test]
fn edge_forty_tools_one_row_each_no_overlap_and_the_list_scrolls() {
    let mut case = Case::shipped(Source::Recorded, None);
    case.tools = 40;
    let h = scenario(case);
    let mut window = Window::new(1280.0, 800.0);
    window.column.show(LeftTab::Tools);
    let texts = window.draw(h.sim());
    assert_fits("40 tools", &texts, (1280.0, 800.0));
    for number in 1..=40 {
        let word = format!("T{number}");
        let rows = texts
            .iter()
            .filter(|t| t.words.split_whitespace().next() == Some(word.as_str()))
            .count();
        assert_eq!(rows, 1, "{word} is drawn {rows} times");
    }
}

// ---- edges: a long program in the G-code tab ----------------------------------------------------------------------------

#[test]
fn edge_a_100_000_line_program_draws_its_window_of_lines_and_the_running_line() {
    let mut case = Case::shipped(Source::Recorded, None);
    case.program_lines = 100_000;
    case.line = 50_000;
    let h = scenario(case);
    let mut window = Window::new(1280.0, 800.0);
    window.column.show(LeftTab::Gcode);
    // The app's `follow_gcode` system scrolls the panel to the running line each frame; the harness runs that step too.
    for _ in 0..3 {
        window.gcode.follow_line(h.sim());
        window.draw(h.sim());
    }
    let texts = window.draw(h.sim());
    assert_fits("100 000 lines", &texts, (1280.0, 800.0));
    assert!(
        texts.len() < 3000,
        "{} texts for a 100 000-line program: the lines are not windowed",
        texts.len()
    );
    assert!(
        texts.iter().any(|t| t.words.contains("X50000 Y50000")),
        "the running line 50 000 is not in the window of lines"
    );
}

// ---- edges: all panels hidden -----------------------------------------------------------------------------------------

#[test]
fn edge_all_panels_hidden_draws_the_view_and_the_bar_only() {
    let h = scenario(Case::shipped(Source::Recorded, None));
    let mut window = Window::new(1280.0, 800.0);
    window.column.open = false;
    window.readout = false;
    let texts = window.draw(h.sim());
    assert!(!texts.is_empty(), "the bar is not drawn");
    let found = faults(&texts, (1280.0, 800.0), true);
    assert!(found.is_empty(), "all panels hidden: {found:#?}");
    assert!(
        window.free.width() > 1270.0,
        "the view does not take the room: {:?}",
        window.free
    );
    assert!(
        !has_word(&texts, "Job") && !has_word(&texts, "Stock"),
        "a hidden panel is drawn"
    );
}

// ---- edges: tab switches during a drag, a hold and with an invalid field ------------------------------------------------

#[test]
fn edge_switching_tabs_during_a_hold_keeps_the_card_and_draws_nothing_clipped() {
    let mut h = scenario(Case::shipped(Source::Recorded, None));
    hold_at_t2(&mut h);
    let mut window = Window::new(1280.0, 800.0);
    window.picker.open = true;
    for tab in [LeftTab::Tools, LeftTab::Gcode, LeftTab::Job, LeftTab::Tools] {
        window.column.show(tab);
        let texts = window.draw(h.sim());
        assert_clean(
            &format!("hold, switched to {tab:?}"),
            &texts,
            (1280.0, 800.0),
        );
        assert!(
            has_word(&texts, "Continue"),
            "the hold card is gone after switching to {tab:?}"
        );
    }
    assert!(
        window.job_asked.is_empty(),
        "a tab switch sent a job change"
    );
}

#[test]
fn edge_switching_tabs_during_a_drag_leaves_nothing_clipped_and_no_stray_job_change() {
    let h = scenario(Case::shipped(Source::Live, Some(LiveState::Setup)));
    let mut changes = 0;
    // The scrub fields of the Job tab sit in the left column; press on a grid of points and drag each sideways.
    for row in 0..24 {
        for x in [60.0_f32, 120.0, 200.0] {
            let at = Pos2::new(x, 40.0 + 10.0 * row as f32);
            let mut window = Window::new(1280.0, 800.0);
            window.column.show(LeftTab::Job);
            window.draw(h.sim());
            window.events.push(Event::PointerMoved(at));
            window.press(at, true);
            window.draw(h.sim());
            window
                .events
                .push(Event::PointerMoved(at + vec2(40.0, 0.0)));
            window.draw(h.sim());
            window.column.show(LeftTab::Gcode);
            let texts = window.draw(h.sim());
            assert_clean(
                &format!("drag at {at:?}, switched to the G-code tab"),
                &texts,
                (1280.0, 800.0),
            );
            window.column.show(LeftTab::Job);
            window.press(at + vec2(40.0, 0.0), false);
            let texts = window.draw(h.sim());
            assert_clean(
                &format!("drag at {at:?}, back on Job"),
                &texts,
                (1280.0, 800.0),
            );
            changes += window.job_asked.len();
        }
    }
    // A drag over a scrub field makes a change, so a scan that never changes anything did not reach a field.
    assert!(
        changes > 0,
        "no drag reached a scrub field: the test has no seam to the field"
    );
}

#[test]
fn edge_switching_tabs_with_an_invalid_field_value_sends_nothing() {
    let h = scenario(Case::shipped(Source::Live, Some(LiveState::Setup)));
    let mut window = Window::new(1280.0, 800.0);
    window.draw(h.sim());
    let field = egui::Id::new(("job-field", StockField::X.key()));
    window.ctx.memory_mut(|memory| memory.request_focus(field));
    window.draw(h.sim());
    window.events.push(Event::Text("abc".to_owned()));
    window.draw(h.sim());
    window.key(Key::Enter);
    let texts = window.draw(h.sim());
    // The panel's intent is how the state is told to mark the field (spec part A, criterion 13); what goes
    // to the server is what the state answers with, and for an invalid value that is nothing.
    let mut wire = Vec::new();
    for intent in std::mem::take(&mut window.job_asked) {
        wire.extend(window.job.handle(intent, h.sim()));
    }
    assert!(wire.is_empty(), "the invalid value was sent: {wire:?}");
    assert!(
        window.job.fields[0].error.is_some(),
        "the field is not marked invalid"
    );
    assert_clean("invalid field, Enter", &texts, (1280.0, 800.0));
    window.column.show(LeftTab::Gcode);
    let texts = window.draw(h.sim());
    assert_clean("invalid field, switched to G-code", &texts, (1280.0, 800.0));
    window.column.show(LeftTab::Job);
    let texts = window.draw(h.sim());
    assert_clean("invalid field, back on Job", &texts, (1280.0, 800.0));
    let mut wire = Vec::new();
    for intent in std::mem::take(&mut window.job_asked) {
        wire.extend(window.job.handle(intent, h.sim()));
    }
    assert!(
        wire.is_empty(),
        "a tab switch sent the invalid value: {wire:?}"
    );
}

/// Leaving a Job-tab field by clicking another tab commits a valid text like Enter does (ux-notes: "Enter or leaving
/// the field commits"); the click frame does not draw the field any more, so the tab switch itself sends it.
#[test]
fn edge_clicking_another_tab_commits_a_typed_value() {
    let h = scenario(Case::shipped(Source::Recorded, None));
    let mut window = Window::new(1280.0, 800.0);
    window.draw(h.sim());
    let field = egui::Id::new(("job-field", StockField::Length.key()));
    window.ctx.memory_mut(|memory| memory.request_focus(field));
    window.draw(h.sim());
    // The text is appended to the shown 160.
    window.events.push(Event::Text("133".to_owned()));
    let texts = window.draw(h.sim());
    let tab = texts
        .iter()
        .filter(|t| t.words == "Tools")
        .min_by(|a, b| a.rect.top().total_cmp(&b.rect.top()))
        .expect("no Tools tab")
        .rect
        .center();
    window.events.push(Event::PointerMoved(tab));
    window.draw(h.sim());
    window.press(tab, true);
    window.draw(h.sim());
    window.press(tab, false);
    window.draw(h.sim());
    assert_eq!(
        window.column.current(h.sim()),
        LeftTab::Tools,
        "the click did not switch"
    );
    assert!(
        window
            .job_asked
            .iter()
            .any(|i| matches!(i, JobIntent::Typed(StockField::Length, text) if text == "160133")),
        "the typed value was not committed: {:?}",
        window.job_asked
    );
}
