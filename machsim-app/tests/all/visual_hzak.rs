//! Spec hzak part D (criteria 40 to 44): the theme, the tabs, the icon toggles, and nothing clipped. The panels run in a
//! headless egui context at the window sizes of the spec; the texts they draw are read back from the shapes.

use std::path::Path;

use bevy_egui::egui::{self, Pos2, RawInput, Rect, Shape, vec2};
use machsim_app::controls::{Intent, Intents, key_intent};
use machsim_app::gcode_panel::GcodePanel;
use machsim_app::job_edit::{JobIntent, JobUi};
use machsim_app::left_column::{LeftColumn, LeftTab};
use machsim_app::model::{Sim, Trail};
use machsim_app::net::NetEvent;
use machsim_app::readout;
use machsim_app::stock::StockView;
use machsim_app::tool_pick::ToolPicker;
use machsim_app::ui::theme::{self, Colour};
use machsim_app::ui::{Panels, layout};
use machsim_core::job::{Anchor, JobInfo, JobValues, OriginPoint, Point, StockValues};
use machsim_core::probe::{Probes, ToolSetter, TouchPlate};
use machsim_core::stream::{
    AxisTravel, Control, HoldReason, LiveState, ProgramInfo, ServerMessage, Source, ToolInfo,
    ToolShape,
};
use machsim_core::{Mm, Ns, ToolNumber};

use crate::support::{Harness, hello};

fn root() -> &'static Path {
    Path::new(env!("CARGO_MANIFEST_DIR"))
}

// ---- criterion 40: one theme module, the tokens of the design system ---------------------------------------------------

/// The colour tokens of the table in `docs/design-system.md`, by name.
const TOKENS: [(&str, Colour); 15] = [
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
    ("ACTIVE", theme::ACTIVE),
    ("OK", theme::OK),
    ("WARN", theme::WARN),
    ("ERROR", theme::ERROR),
];

#[test]
fn c40_the_tokens_of_the_theme_are_the_table_of_the_design_system() {
    let doc = std::fs::read_to_string(root().join("../docs/design-system.md")).unwrap();
    // The colour table, not the contrast table below it.
    let doc = doc.split("Contrast (WCAG").next().unwrap().to_owned();
    for (name, colour) in TOKENS {
        let row = doc
            .lines()
            .find(|line| line.starts_with(&format!("| `{name}`")))
            .or_else(|| {
                // `OK` / `WARN` / `ERROR` share one row.
                doc.lines()
                    .find(|line| line.starts_with("| `OK`") && line.contains(&format!("`{name}`")))
            })
            .unwrap_or_else(|| panic!("no row for {name}"));
        let hex =
            |colour: Colour| format!("#{:02X}{:02X}{:02X}", colour.r(), colour.g(), colour.b());
        let wanted = if row.starts_with("| `OK`") {
            let at = ["OK", "WARN", "ERROR"]
                .iter()
                .position(|n| *n == name)
                .unwrap();
            // The third cell holds the three values in the order of the names.
            row.split('`')
                .filter(|part| part.starts_with('#'))
                .nth(at)
                .unwrap()
                .to_owned()
        } else {
            row.split('`')
                .find(|part| part.starts_with('#'))
                .unwrap()
                .to_owned()
        };
        assert_eq!(hex(colour), wanted, "{name}");
    }
}

#[test]
fn c40_no_colour_or_text_size_is_named_in_the_panels_outside_the_theme_module() {
    let forbidden = [
        "Color32",
        "from_rgb",
        "from_gray",
        "from_rgba",
        "FontId::",
        ".size(",
        ".small()",
        "LIGHT_",
        "colored_label",
        "visuals().",
        "item_spacing",
    ];
    let mut checked = 0;
    for entry in std::fs::read_dir(root().join("src/ui")).unwrap() {
        let path = entry.unwrap().path();
        if path.extension().is_none_or(|e| e != "rs") || path.ends_with("theme.rs") {
            continue;
        }
        checked += 1;
        let text = std::fs::read_to_string(&path).unwrap();
        // The unit tests at the end of a file are not the panels.
        let code = text.split("#[cfg(test)]").next().unwrap();
        for (number, line) in code.lines().enumerate() {
            if line.trim_start().starts_with("//") {
                continue;
            }
            for word in forbidden {
                // The panels set a row's gap to 0 to pack rows or to a token; a bare number is not allowed.
                if word == "item_spacing" && (line.contains("= 0.0;") || line.contains("= theme::"))
                {
                    continue;
                }
                assert!(
                    !has_word(line, word),
                    "{}:{}: `{word}` outside the theme: {line}",
                    path.display(),
                    number + 1
                );
            }
        }
    }
    assert!(checked >= 10, "{checked} files");
}

/// Whether `line` has `word`; `.size(` only as a call with an argument (`RichText::size`), not `galley.size()`.
fn has_word(line: &str, word: &str) -> bool {
    if word == ".size(" {
        return line
            .match_indices(word)
            .any(|(at, _)| !line[at + word.len()..].starts_with(')'));
    }
    line.contains(word)
}

// ---- criterion 41: contrast and hit targets ----------------------------------------------------------------------------

#[test]
fn c41_every_text_colour_has_at_least_4_5_to_1_on_each_background_it_is_drawn_on() {
    for (name, text, backgrounds) in theme::TEXT_PAIRS {
        for background in backgrounds {
            let ratio = theme::contrast(text, *background);
            assert!(ratio >= 4.5, "{name} on {background:?}: {ratio:.2}");
        }
    }
    // The disabled colour is exempt, but it must stay the dimmest of the text colours.
    assert!(
        theme::contrast(theme::TEXT_DISABLED, theme::BG_PANEL)
            < theme::contrast(theme::TEXT_SECONDARY, theme::BG_PANEL)
    );
}

#[test]
fn c41_the_contrast_function_matches_the_values_of_the_design_system() {
    let ratio = |text, background| (theme::contrast(text, background) * 10.0).round() / 10.0;
    assert!((ratio(theme::TEXT, theme::BG_PANEL) - 13.3).abs() < 0.11);
    assert!((ratio(theme::TEXT_SECONDARY, theme::BG_PANEL) - 7.0).abs() < 0.11);
    assert!((ratio(theme::TEXT_ON_ACCENT, theme::ACCENT_FILL) - 4.7).abs() < 0.11);
}

#[test]
fn c41_every_clickable_control_is_at_least_24_by_24_points() {
    for size in [theme::ICON_BUTTON, theme::ROW, theme::TAB_HEIGHT] {
        assert!(size >= 24.0, "{size}");
    }
    // The icon button as it is drawn.
    let ctx = egui::Context::default();
    theme::apply(&ctx);
    let mut sizes = Vec::new();
    for look in [
        machsim_app::ui::icons::Look::Plain,
        machsim_app::ui::icons::Look::Toggle(true),
        machsim_app::ui::icons::Look::Primary,
    ] {
        let output = ctx.run_ui(raw(1280.0, 800.0), |ui| {
            let response = machsim_app::ui::icons::button(
                ui,
                machsim_app::ui::icons::Icon::Play,
                "Play (Space)",
                look,
                Ok(()),
            );
            sizes.push(response.rect.size());
        });
        output.drop_without_applying_deltas();
    }
    for size in sizes {
        assert!(size.x >= 24.0 && size.y >= 24.0, "{size:?}");
    }
}

// ---- the scenarios of criterion 42 -----------------------------------------------------------------------------------

fn tool(number: u32, kind: ToolShape, diameter: f64, name: &str) -> ToolInfo {
    ToolInfo {
        number: ToolNumber(number),
        kind,
        diameter: Mm(diameter),
        angle: (kind == ToolShape::V).then_some(machsim_core::Degrees(60.0)),
        name: Some(name.to_owned()),
        flutes: Some(2),
        length: Some(Mm(22.0)),
        gauge_length: Mm(40.0),
    }
}

fn values() -> JobValues {
    JobValues {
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
    }
}

/// The shipped examples as the app sees them: `3axis-lines` recorded with the hobby router, or `probe-router` live.
fn scenario(source: Source, live: Option<LiveState>) -> Harness {
    let mut message = hello(
        source,
        (source == Source::Recorded).then_some(72_400_000_000),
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
        live: live_state,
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
        *tools = vec![
            tool(1, ToolShape::Flat, 6.0, "Flat end mill 6 mm"),
            tool(2, ToolShape::Flat, 3.0, "Flat end mill 3 mm"),
            tool(3, ToolShape::Ball, 3.0, "Ball end mill 3 mm"),
            tool(4, ToolShape::V, 10.0, "V-bit 60 degrees"),
        ];
        *job = JobInfo {
            name: Some("pine-sign".to_owned()),
            dirty: true,
            values: values(),
            cell: Some(Mm(0.15)),
            origin_point: Some(OriginPoint {
                x: Mm(50.0),
                y: Mm(40.0),
                z: Mm(-2.0),
            }),
        };
        available.jobs = vec!["my-sign".to_owned(), "pine-sign".to_owned()];
        available.machines = vec!["hobby-router".to_owned(), "probe-router".to_owned()];
        config.job = Some("pine-sign".to_owned());
        config.machine = Some("hobby-router".to_owned());
        if live.is_some() {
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
        *live_state = live;
        *program = Some(ProgramInfo { lines: 37 });
    }
    let mut h = Harness::new();
    h.event(NetEvent::Connected);
    h.feed(message);
    h.feed(ServerMessage::Program {
        first: 1,
        lines: (1..=37)
            .map(|n| format!("N{n} G1 X{n} Y{n} F800"))
            .collect(),
    });
    h.feed(ServerMessage::Line {
        at_ns: Ns(1),
        line: 22,
    });
    h
}

fn hold(h: &mut Harness) {
    h.feed(ServerMessage::Hold {
        at_ns: Ns(2),
        reason: HoldReason::ToolChange,
        from: Some(ToolNumber(1)),
        to: Some(ToolNumber(2)),
        suggested: Some(ToolNumber(3)),
        line: Some(41),
    });
}

fn raw(width: f32, height: f32) -> RawInput {
    RawInput {
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(width, height))),
        ..RawInput::default()
    }
}

/// A window of `width` x `height` with the app's state; draws frames and keeps what was drawn.
pub(crate) struct Window {
    pub(crate) ctx: egui::Context,
    pub(crate) column: LeftColumn,
    pub(crate) gcode: GcodePanel,
    job: JobUi,
    pub(crate) picker: ToolPicker,
    pub(crate) tools: machsim_app::tools_edit::ToolsUi,
    trail: Trail,
    stock: StockView,
    size: (f32, f32),
    pub(crate) time: f64,
    pub(crate) events: Vec<egui::Event>,
    pub(crate) asked: Vec<Intent>,
    pub(crate) free: Rect,
    pub(crate) strip: machsim_app::ui::strip::StripState,
    /// The filled rectangles of the last frame, in paint order.
    pub(crate) fills: Vec<(Rect, egui::Color32)>,
}

/// One drawn text: what it says, where, and the clip rectangle of the layer it was drawn in.
#[derive(Clone, Debug)]
pub(crate) struct Text {
    pub(crate) words: String,
    pub(crate) rect: Rect,
    clip: Rect,
    elided: bool,
}

impl Window {
    pub(crate) fn new(width: f32, height: f32) -> Window {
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
            size: (width, height),
            time: 0.0,
            events: Vec::new(),
            asked: Vec::new(),
            free: Rect::NOTHING,
            strip: machsim_app::ui::strip::StripState::default(),
            fills: Vec::new(),
        }
    }

    /// The tooltips shown after the pointer rested at `at` for a second.
    pub(crate) fn hover(&mut self, sim: &Sim, at: Pos2) -> Vec<String> {
        self.events.push(egui::Event::PointerMoved(at));
        // Twelve frames of a tenth of a second: longer than the delay before a tooltip shows.
        self.draw(sim);
        self.draw(sim).into_iter().map(|t| t.words).collect()
    }

    /// Draws three frames (the first ones settle sizes) and returns the texts of the last.
    pub(crate) fn draw(&mut self, sim: &Sim) -> Vec<Text> {
        let mut texts = Vec::new();
        for _ in 0..6 {
            self.time += 0.1;
            let mut input = raw(self.size.0, self.size.1);
            input.time = Some(self.time);
            input.events = std::mem::take(&mut self.events);
            let mut asked = Vec::new();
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
                        readout: true,
                        strip: &mut self.strip,
                    },
                    &mut |intent| asked.push(intent),
                    &mut |_: JobIntent| {},
                );
            });
            self.free = free;
            self.asked.extend(asked);
            texts = visible_texts(&output);
            self.fills.clear();
            for clipped in &output.shapes {
                collect_fills(&clipped.shape, &mut self.fills);
            }
            output.drop_without_applying_deltas();
        }
        texts
    }
}

fn collect_fills(shape: &Shape, out: &mut Vec<(Rect, egui::Color32)>) {
    match shape {
        Shape::Vec(shapes) => shapes.iter().for_each(|shape| collect_fills(shape, out)),
        Shape::Rect(rect) if rect.fill != egui::Color32::TRANSPARENT => {
            out.push((rect.rect, rect.fill));
        }
        _ => {}
    }
}

/// A text, or an opaque rectangle that hides what was drawn before it (a popup's frame).
enum Item {
    Text(Text),
    Opaque(Rect),
}

fn collect_items(shape: &Shape, clip: Rect, out: &mut Vec<Item>) {
    match shape {
        Shape::Vec(shapes) => {
            for shape in shapes {
                collect_items(shape, clip, out);
            }
        }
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

/// The texts of a frame as the eye sees them: a text that an opaque rectangle drawn later covers wholly is left out.
fn visible_texts(output: &egui::FullOutput) -> Vec<Text> {
    let mut items = Vec::new();
    for clipped in &output.shapes {
        collect_items(&clipped.shape, clipped.clip_rect, &mut items);
    }
    let mut texts = Vec::new();
    for (index, item) in items.iter().enumerate() {
        let Item::Text(text) = item else { continue };
        let covered = items[index + 1..].iter().any(|later| {
            matches!(later, Item::Opaque(rect) if rect.expand(0.5).contains_rect(text.rect))
        });
        if !covered {
            texts.push(text.clone());
        }
    }
    texts
}

/// What is wrong with the layout of `texts` in a window of `size`: elided, cut by their clip rectangle, outside the window,
/// or overlapping another text. Empty when nothing is clipped.
fn faults(texts: &[Text], size: (f32, f32)) -> Vec<String> {
    let window = Rect::from_min_size(Pos2::ZERO, vec2(size.0, size.1));
    let mut faults = Vec::new();
    for text in texts.iter().filter(|t| !t.words.trim().is_empty()) {
        if text.elided {
            faults.push(format!("elided: {:?}", text.words));
        }
        // A text wholly outside its clip rectangle is scrolled out of sight (a long program), not cut.
        let visible = text.clip.intersect(text.rect).is_positive();
        if visible && !text.clip.expand(0.6).contains_rect(text.rect) {
            faults.push(format!(
                "cut by its clip {:?}: {:?} {:?}",
                text.clip, text.rect, text.words
            ));
        }
        if !window.expand(0.6).contains_rect(text.rect) {
            faults.push(format!("outside the window: {:?}", text.words));
        }
    }
    let visible: Vec<&Text> = texts
        .iter()
        .filter(|t| !t.words.trim().is_empty())
        .collect();
    for (index, a) in visible.iter().enumerate() {
        for b in &visible[index + 1..] {
            let overlap = a.rect.shrink(1.0).intersect(b.rect.shrink(1.0));
            if overlap.is_positive() {
                faults.push(format!(
                    "overlap: {:?} {:?} and {:?} {:?}",
                    a.words, a.rect, b.words, b.rect
                ));
            }
        }
    }
    faults
}

pub(crate) fn assert_clean(name: &str, texts: &[Text], size: (f32, f32)) {
    assert!(texts.len() > 10, "{name}: only {} texts", texts.len());
    let found = faults(texts, size);
    assert!(found.is_empty(), "{name}: {found:#?}");
}

// ---- criterion 42: nothing clipped ------------------------------------------------------------------------------------

fn every_tab(name: &str, sim: &Sim, size: (f32, f32)) {
    for tab in [LeftTab::Job, LeftTab::Tools, LeftTab::Gcode] {
        let mut window = Window::new(size.0, size.1);
        window.column.show(tab);
        let texts = window.draw(sim);
        assert_clean(&format!("{name} {tab:?} {size:?}"), &texts, size);
    }
}

#[test]
fn c42_the_live_probe_router_in_setup_is_clipped_nowhere_at_1280_by_800_and_1920_by_1080() {
    let h = scenario(Source::Live, Some(LiveState::Setup));
    for size in [(1280.0, 800.0), (1920.0, 1080.0)] {
        every_tab("live setup", h.sim(), size);
    }
}

#[test]
fn c42_the_recorded_run_at_line_22_is_clipped_nowhere_at_1280_by_800_and_1920_by_1080() {
    let h = scenario(Source::Recorded, None);
    for size in [(1280.0, 800.0), (1920.0, 1080.0)] {
        every_tab("recorded", h.sim(), size);
    }
}

#[test]
fn c42_the_hold_at_t2_with_its_card_is_clipped_nowhere_at_1280_by_800() {
    let mut h = scenario(Source::Recorded, None);
    hold(&mut h);
    assert!(h.sim().hold.is_some());
    every_tab("hold", h.sim(), (1280.0, 800.0));
    // The card is in the texts of the window.
    let mut window = Window::new(1280.0, 800.0);
    let texts = window.draw(h.sim());
    assert!(texts.iter().any(|t| t.words == "Tool change"));
    assert!(texts.iter().any(|t| t.words == "Continue"));
    assert!(window.free.width() > 600.0, "{:?}", window.free);
}

#[test]
fn c42_the_hold_card_with_the_open_tool_list_shows_every_row_inside_the_window() {
    let mut h = scenario(Source::Recorded, None);
    hold(&mut h);
    let mut window = Window::new(1280.0, 800.0);
    window.picker.open = true;
    let texts = window.draw(h.sim());
    assert_clean("hold with the list", &texts, (1280.0, 800.0));
    // The list names all four tools of the library, each in a row of its own.
    for number in ["T1", "T2", "T3", "T4"] {
        let rows = texts
            .iter()
            .filter(|t| t.words.starts_with(number) && t.rect.min.x > 340.0 && t.rect.max.x < 960.0)
            .count();
        assert!(rows >= 1, "{number} is not in the card's list: {texts:#?}");
    }
}

#[test]
fn c42_a_live_run_that_runs_and_the_end_of_a_recorded_run_are_clipped_nowhere() {
    for state in [LiveState::Running, LiveState::Held, LiveState::Ended] {
        let h = scenario(Source::Live, Some(state));
        every_tab(&format!("live {state:?}"), h.sim(), (1280.0, 800.0));
    }
}

#[test]
fn c42_the_checker_finds_a_text_that_is_cut_off() {
    // A positive control: a label in a column that is too narrow is found, so that a clean result means something.
    let ctx = egui::Context::default();
    theme::apply(&ctx);
    let output = ctx.run_ui(raw(300.0, 100.0), |ui| {
        ui.allocate_ui(vec2(40.0, 20.0), |ui| {
            ui.add(egui::Label::new("Thickness of the stock block").truncate());
        });
    });
    let texts = visible_texts(&output);
    output.drop_without_applying_deltas();
    assert!(!faults(&texts, (300.0, 100.0)).is_empty(), "{texts:?}");
}

// ---- criterion 43: tabs, sections, the tool list, the toggles ---------------------------------------------------------

#[test]
fn c43_p_l_and_g_show_their_tab_and_hide_the_column_when_it_is_shown() {
    let mut h = scenario(Source::Recorded, None);
    let tap = |h: &mut Harness, intent: Intent| {
        h.app.world_mut().resource_mut::<Intents>().0.push(intent);
        h.app.update();
    };
    let column = |h: &Harness| *h.app.world().resource::<LeftColumn>();
    assert!(column(&h).shows(h.sim(), LeftTab::Job));
    tap(&mut h, Intent::ToggleSetup);
    assert!(!column(&h).open, "P on the shown Job tab hides the column");
    tap(&mut h, Intent::ToggleSetup);
    assert!(column(&h).shows(h.sim(), LeftTab::Job));
    tap(&mut h, Intent::ToggleGcode);
    assert!(
        column(&h).shows(h.sim(), LeftTab::Gcode),
        "G shows the program"
    );
    tap(&mut h, Intent::ToggleSetup);
    assert!(
        column(&h).shows(h.sim(), LeftTab::Job),
        "P switches to the Job tab"
    );
    tap(&mut h, Intent::ToggleTools);
    assert!(column(&h).shows(h.sim(), LeftTab::Tools));
    tap(&mut h, Intent::ToggleTools);
    assert!(!column(&h).open);
    assert_eq!(
        key_intent(bevy::input::keyboard::KeyCode::KeyL, false),
        Some(Intent::ToggleTools)
    );
}

#[test]
fn c43_the_tool_list_has_one_row_per_tool_and_the_gauge_only_in_its_hover_card() {
    let h = scenario(Source::Recorded, None);
    let mut window = Window::new(1280.0, 800.0);
    window.column.show(LeftTab::Tools);
    let texts = window.draw(h.sim());
    for number in ["T1", "T2", "T3", "T4"] {
        assert_eq!(
            texts.iter().filter(|t| t.words == number).count(),
            1,
            "{number}"
        );
    }
    assert!(
        !texts.iter().any(|t| t.words.contains("40.000 mm")),
        "the gauge length is not in the row"
    );
    // Each row is one line: the rows of T1 to T4 are as far apart as one row is high.
    let at = |name: &str| {
        texts
            .iter()
            .find(|t| t.words == name)
            .unwrap()
            .rect
            .center()
            .y
    };
    assert!((at("T2") - at("T1") - theme::ROW).abs() < 1.0);
}

#[test]
fn c43_warnings_exist_only_with_warnings() {
    let h = scenario(Source::Recorded, None);
    let mut window = Window::new(1280.0, 800.0);
    let texts = window.draw(h.sim());
    assert!(
        !texts
            .iter()
            .any(|t| t.words.to_lowercase().contains("warning"))
    );
    let mut h = scenario(Source::Recorded, None);
    h.feed(ServerMessage::Warning {
        at_ns: Ns(1),
        code: machsim_core::stream::WarningCode::UnknownTool,
        text: "tool 7 has no length".to_owned(),
    });
    let mut window = Window::new(1280.0, 800.0);
    let texts = window.draw(h.sim());
    assert!(
        texts.iter().any(|t| t.words == "WARNINGS (1)"),
        "{texts:#?}"
    );
}

#[test]
fn c43_the_bars_toggles_keep_their_words_whatever_their_state() {
    let h = scenario(Source::Recorded, None);
    let words = |visible: bool| {
        let mut window = Window::new(1280.0, 800.0);
        window.trail.visible = visible;
        let mut texts: Vec<String> = window
            .draw(h.sim())
            .into_iter()
            .filter(|t| t.rect.min.y > 760.0)
            .map(|t| t.words)
            .collect();
        texts.sort();
        texts
    };
    assert_eq!(words(true), words(false));
    assert!(
        !words(true).iter().any(|t| t.contains("trail")),
        "{:?}",
        words(true)
    );
}

#[test]
fn c43_a_run_without_a_program_has_no_gcode_tab() {
    let mut h = Harness::new();
    h.event(NetEvent::Connected);
    h.feed(hello(
        Source::Recorded,
        Some(1_000_000_000),
        &[Control::Play],
    ));
    assert_eq!(LeftColumn::tabs(h.sim()), [LeftTab::Job, LeftTab::Tools]);
}

// ---- the inconsistencies the customer saw ------------------------------------------------------------------------------

#[test]
fn during_a_hold_the_tools_tab_names_the_mounted_tool_and_what_continue_mounts() {
    let mut h = scenario(Source::Recorded, None);
    h.feed(ServerMessage::Tool {
        at_ns: Ns(1),
        tool: ToolNumber(1),
        programmed: None,
    });
    hold(&mut h);
    let mut window = Window::new(1280.0, 800.0);
    window.column.show(LeftTab::Tools);
    let texts = window.draw(h.sim());
    let dump: Vec<_> = texts
        .iter()
        .map(|t| {
            (
                t.words.clone(),
                t.rect.min.x as i32,
                t.rect.center().y as i32,
            )
        })
        .collect();
    let find = |label: &str| {
        texts
            .iter()
            .find(|t| t.words == label)
            .unwrap_or_else(|| panic!("{label} not in {dump:?}"))
            .rect
    };
    let value_right_of = |label: &str| {
        let row = find(label);
        texts
            .iter()
            .filter(|t| {
                (t.rect.center().y - row.center().y).abs() < 4.0 && t.rect.min.x > row.max.x
            })
            .map(|t| t.words.clone())
            .collect::<Vec<_>>()
            .join(" ")
    };
    // The readout says T1; the tab says the same for the spindle and names the choice on its own row.
    assert_eq!(h.sim().tool, Some(1));
    assert!(
        value_right_of("In spindle").contains("T1"),
        "{}",
        value_right_of("In spindle")
    );
    assert!(
        value_right_of("Mount next").contains("T3"),
        "{}",
        value_right_of("Mount next")
    );
    assert!(
        texts.iter().any(|t| t.words == "T3 (program T2)"),
        "the readout names the choice"
    );
    assert_eq!(readout::tool(h.sim()), "T1");
}

#[test]
fn the_travel_note_names_the_axis_and_how_far_it_is_out_and_goes_when_it_is_back() {
    let mut h = scenario(Source::Recorded, None);
    h.feed(crate::support::position(1, 10.0, 20.0, 5.0));
    let notes = readout::travel_notes(h.sim());
    assert_eq!(
        notes,
        ["Z 5.000 mm is 5.000 mm above its travel (-60 to 0 mm)"]
    );
    h.feed(crate::support::position(2, 10.0, 20.0, -1.0));
    assert!(readout::travel_notes(h.sim()).is_empty());
    h.feed(crate::support::position(3, -2.5, 20.0, -1.0));
    assert_eq!(
        readout::travel_notes(h.sim()),
        ["X -2.500 mm is 2.500 mm below its travel (0 to 300 mm)"]
    );
}

#[test]
fn the_chip_names_the_source_and_the_job_not_the_machines_display_name() {
    let h = scenario(Source::Recorded, None);
    assert_eq!(
        readout::status(h.sim()),
        "Recorded \u{b7} pine-sign \u{2022}"
    );
    let h = scenario(Source::Live, Some(LiveState::Setup));
    assert_eq!(
        readout::status(h.sim()),
        "Live \u{b7} Setup \u{b7} pine-sign \u{2022}"
    );
}

// ---- the default camera and the cutter ----------------------------------------------------------------------------------

#[test]
fn the_default_camera_keeps_the_whole_cutter_in_view_when_it_stands_away_from_the_stock() {
    use bevy::math::Vec3;
    use machsim_app::camera::OrbitCamera;
    use machsim_app::cutter::Holder;
    use machsim_app::scene::Machine;
    use machsim_app::tool_shape::SHANK;

    use crate::support::{default_stock_info, stock_hello};
    // Before the first position the cutter stands at the machine's zero; the stock lies away from it.
    let mut stock = default_stock_info();
    (stock.x0, stock.x1) = (Mm(150.0), Mm(250.0));
    (stock.y0, stock.y1) = (Mm(100.0), Mm(160.0));
    let mut h = Harness::new();
    h.event(NetEvent::Connected);
    h.feed(stock_hello(Some(stock), Vec::new()));
    for _ in 0..4 {
        h.app.update();
    }
    let camera = *h.app.world().resource::<OrbitCamera>();
    let spindle = h
        .app
        .world()
        .resource::<Machine>()
        .0
        .as_ref()
        .unwrap()
        .spindle;
    let top = SHANK + Holder::of(spindle).height();
    let clip = camera.view_projection(16.0 / 10.0);
    for (name, point) in [
        ("tip", Vec3::ZERO),
        ("holder top", Vec3::new(0.0, 0.0, top)),
        (
            "holder side",
            Vec3::new(Holder::of(spindle).nose_radius, 0.0, top),
        ),
        (
            "holder far side",
            Vec3::new(-Holder::of(spindle).nose_radius, 0.0, 0.0),
        ),
    ] {
        let at = clip.project_point3(point);
        assert!(
            at.x.abs() <= 1.0 && at.y.abs() <= 1.0 && at.z.abs() <= 1.0,
            "{name} {point:?} is outside the picture: {at:?}"
        );
    }
}

#[test]
fn c43_slower_and_faster_have_keys_a_german_keyboard_reaches_and_the_brackets_still_work() {
    use bevy::input::keyboard::KeyCode;
    for (key, intent) in [
        (KeyCode::Comma, Intent::SpeedDown),
        (KeyCode::Period, Intent::SpeedUp),
        (KeyCode::BracketLeft, Intent::SpeedDown),
        (KeyCode::BracketRight, Intent::SpeedUp),
    ] {
        assert_eq!(key_intent(key, false), Some(intent), "{key:?}");
    }
}

#[test]
fn c43_every_button_of_the_bar_has_a_tooltip_with_its_name_and_key() {
    let h = scenario(Source::Recorded, None);
    let mut seen: Vec<String> = Vec::new();
    let mut window = Window::new(1280.0, 800.0);
    // The pointer rests on the bar's centre line, step by step; whatever tooltip appears is kept.
    let mut x = 8.0;
    while x < 1272.0 {
        for text in window.hover(h.sim(), Pos2::new(x, 781.0)) {
            if !seen.contains(&text) {
                seen.push(text);
            }
        }
        x += 12.0;
    }
    for wanted in [
        "Play (Space)",
        "Restart (Home)",
        "Slower (,)",
        "Faster (.)",
        "Trail (T)",
        "Frame the machine (F)",
        "Isometric view (0)",
        "Readout (Tab)",
        // Stock is disabled here (the scenario has no stock): the tooltip says why.
        "the server runs without stock",
    ] {
        assert!(
            seen.iter().any(|t| t == wanted),
            "{wanted:?} not in {seen:?}"
        );
    }
}
