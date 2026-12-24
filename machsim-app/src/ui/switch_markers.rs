//! The switches of the machine as tags beside the travel box (spec anjs parts A1 and A2, ux-notes "3D view: switch markers").
//!
//! Each switch is anchored on the box edge its axis runs along, at its own coordinate: X switches on the front top edge,
//! Y switches on the left top edge, Z switches on the front left vertical edge. Its tag (an 8 point square, filled for a
//! home switch and outlined for a shut-off switch, and the axis end, `X−`) stands at the end of a short leader, placed by
//! [`super::switch_layout`] so that the tags of one corner never cover one another or the tool. Released: a raised plate
//! with the secondary colour; pressed: the plate lit in the OK colour (home) or the error colour (shut-off), on top.

// Millimetres of a box fit an f32 far below the resolution a screen shows.
#![allow(clippy::cast_possible_truncation)]

use bevy::math::{Vec2, Vec3};
use bevy_egui::egui;
use machsim_core::switch::{End, Kind, Switch, end_name};

use super::switch_dump::{Shown, shown_id};
use super::switch_layout::{self, Band, Keep, Placed, Wanted};
use super::theme;
use crate::camera::OrbitCamera;
use crate::homing_view::tooltip;
use crate::model::Sim;
use crate::stock_pick::View;
use crate::tool_shape::SHANK;

/// The side of the square, in points.
pub const SIDE: f32 = 8.0;
/// The height of a tag, in points.
const TAG_HEIGHT: f32 = 16.0;
/// The space left and right of the square and of the text inside a tag, in points.
const TAG_PAD: f32 = theme::SPACE_XS;
/// The width of a tag besides its text: the square and the three spaces around it and the text, in points.
const TAG_ROOM: f32 = 3.0 * TAG_PAD + SIDE;
/// The stroke of a leader and of a shut-off switch's outline, in points.
const STROKE: f32 = 1.5;
/// How far a tool reaches out from its axis (mm): the widest shank the view draws, and a little room.
const TOOL_RADIUS: f32 = 4.0;
/// The length (mm) along which a direction is projected to find where it points on screen.
const PROBE: f32 = 10.0;

/// Where the marker of `switch` stands in machine coordinates (mm); `None` for an axis beyond Z or a missing travel.
#[must_use]
pub fn anchor(switch: &Switch, travel: &[(f64, f64)]) -> Option<Vec3> {
    let range = |index: usize| travel.get(index).copied();
    let (x, y, z) = (range(0)?, range(1)?, range(2)?);
    let at = switch.at.0 as f32;
    Some(match switch.axis.0 {
        0 => Vec3::new(at, y.0 as f32, z.1 as f32),
        1 => Vec3::new(x.0 as f32, at, z.1 as f32),
        2 => Vec3::new(x.0 as f32, y.0 as f32, at),
        _ => return None,
    })
}

/// The direction a tag would like to stand in: X switches out of the front face, Y switches out of the left face, Z
/// switches beyond their end (up for the top switch, down for the bottom one).
fn outward(switch: &Switch) -> Vec3 {
    match (switch.axis.0, switch.end) {
        (0, _) => Vec3::NEG_Y,
        (1, _) => Vec3::NEG_X,
        (_, End::Max) => Vec3::Z,
        (_, End::Min) => Vec3::NEG_Z,
    }
}

/// The tags to place for one picture and what they keep clear of.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Scene {
    /// The index in the switch list of each tag (switches beyond Z or behind the camera have none).
    pub switch: Vec<usize>,
    /// The tags, in the order of the switch list.
    pub wanted: Vec<Wanted>,
    /// The tool wherever it may stand on an anchor: from the anchor up, as wide as a shank.
    pub tool: Vec<Band>,
}

/// The tags of `switches` on the box `travel`, seen through `view`; `size` is the size of each switch's tag.
#[must_use]
pub fn scene(
    switches: &[Switch],
    travel: &[(f64, f64)],
    view: &View,
    size: impl Fn(usize) -> egui::Vec2,
) -> Scene {
    let pos = |v: Vec2| egui::pos2(v.x, v.y);
    let centre = match (travel.first(), travel.get(1), travel.get(2)) {
        (Some(x), Some(y), Some(z)) => view.project(Vec3::new(
            (x.0 + x.1) as f32 / 2.0,
            (y.0 + y.1) as f32 / 2.0,
            (z.0 + z.1) as f32 / 2.0,
        )),
        _ => None,
    };
    let right = view.camera.transform().rotation * Vec3::X;
    let mut out = Scene::default();
    for (index, switch) in switches.iter().enumerate() {
        let Some(point) = anchor(switch, travel) else {
            continue;
        };
        let Some(at) = view.project(point) else {
            continue;
        };
        let along = |direction: Vec3| {
            view.project(point + direction)
                .map(|to| to - at)
                .filter(|d| d.length() >= 1.0)
        };
        // An edge seen end on (Z from straight above) points nowhere on screen: away from the box's middle, else up.
        let toward = along(outward(switch) * PROBE)
            .or_else(|| centre.map(|c| at - c).filter(|d| d.length() >= 1.0))
            .map_or(egui::vec2(0.0, -1.0), |d| egui::vec2(d.x, d.y).normalized());
        out.switch.push(index);
        out.wanted.push(Wanted {
            anchor: pos(at),
            toward,
            size: size(index),
        });
        if let Some(top) = view.project(point + Vec3::Z * SHANK) {
            let width = along(right * TOOL_RADIUS).map_or(0.0, Vec2::length);
            out.tool.push(Band {
                from: pos(at),
                to: pos(top),
                half: width + switch_layout::GAP,
            });
        }
    }
    out
}

/// Paints the tags into `free`, the part of the window the panels leave for the 3D view; `label` is the travel label's
/// plate, which no tag covers.
pub(super) fn paint(
    ctx: &egui::Context,
    sim: &Sim,
    camera: &OrbitCamera,
    free: egui::Rect,
    label: Option<egui::Rect>,
) {
    let Some(info) = &sim.info else { return };
    if info.switches.is_empty() || free.width() < 1.0 || free.height() < 1.0 {
        return;
    }
    let view = View {
        camera: *camera,
        origin: Vec2::new(free.min.x, free.min.y),
        size: Vec2::new(free.width(), free.height()),
    };
    let painter = ctx
        .layer_painter(egui::LayerId::new(
            egui::Order::Middle,
            egui::Id::new("switch-markers"),
        ))
        .with_clip_rect(free);
    let names: Vec<_> = info
        .switches
        .iter()
        .map(|s| {
            painter.layout_no_wrap(
                end_name(s.axis, s.end),
                theme::font_small(),
                theme::TEXT_SECONDARY,
            )
        })
        .collect();
    let size = |index: usize| egui::vec2(TAG_ROOM + names[index].size().x, TAG_HEIGHT);
    let scene = scene(&info.switches, &info.travel, &view, size);
    let chip = ctx.memory(|memory| memory.area_rect(egui::Id::new("chip")));
    let keep = Keep {
        rects: label.into_iter().chain(chip).collect(),
        bands: scene.tool.clone(),
    };
    let placed = switch_layout::place(&scene.wanted, &keep, free);
    let switch = |at: usize| &info.switches[scene.switch[at]];
    let pressed: Vec<bool> = (0..placed.len())
        .map(|at| {
            sim.homing
                .pressed
                .contains(&(switch(at).axis, switch(at).end))
        })
        .collect();
    for at in switch_layout::paint_order(&pressed) {
        let name = &names[scene.switch[at]];
        tag(&painter, &placed[at], switch(at), pressed[at], name);
    }
    let tags = placed.iter().zip(&scene.switch).zip(&pressed);
    let shown = Shown {
        tags: tags
            .map(|((p, i), pressed)| (&info.switches[*i], *pressed, p.tag))
            .map(|(s, pressed, rect)| (end_name(s.axis, s.end), s.kind, pressed, rect))
            .collect(),
        tip: view.project(sim.tip()).map(|v| egui::pos2(v.x, v.y)),
    };
    ctx.data_mut(|data| data.insert_temp(shown_id(), shown));
    let hovered = ctx
        .pointer_hover_pos()
        .and_then(|mouse| switch_layout::pick(&placed, mouse));
    if let Some(at) = hovered {
        let text = tooltip(switch(at), info.switches_assumed);
        hover_plate(&painter, placed[at].tag, text, free);
    }
}

/// Paints one tag and its leader.
fn tag(
    painter: &egui::Painter,
    placed: &Placed,
    switch: &Switch,
    pressed: bool,
    name: &std::sync::Arc<egui::Galley>,
) {
    let stop = switch.kind == Kind::Stop;
    let released = theme::TEXT_SECONDARY.gamma_multiply_u8(theme::MARKER_ALPHA);
    let lit = if stop { theme::ERROR } else { theme::OK };
    // (leader, plate, square, text)
    let (line, plate, square, text) = if pressed {
        (lit, lit, theme::BG_VIEW, theme::BG_VIEW)
    } else {
        (released, theme::BG_RAISED, released, theme::TEXT_SECONDARY)
    };
    painter.line_segment(placed.leader, egui::Stroke::new(STROKE, line));
    let rect = placed.tag;
    painter.rect_filled(rect, egui::CornerRadius::same(theme::RADIUS), plate);
    let glyph = egui::Rect::from_center_size(
        egui::pos2(rect.min.x + TAG_PAD + SIDE / 2.0, rect.center().y),
        egui::Vec2::splat(SIDE),
    );
    if stop && !pressed {
        // Outlined: the 1.5 point stroke stays inside the 8 point square.
        painter.rect_stroke(
            glyph.shrink(STROKE / 2.0),
            0.0,
            egui::Stroke::new(STROKE, square),
            egui::StrokeKind::Middle,
        );
    } else {
        painter.rect_filled(glyph, 0.0, square);
    }
    let text_at = egui::pos2(glyph.max.x + TAG_PAD, rect.center().y - name.size().y / 2.0);
    painter.galley_with_override_text_color(text_at, std::sync::Arc::clone(name), text);
}

/// The tooltip of a hovered tag: below it, above it when there is no room below, inside the view on both sides.
fn hover_plate(painter: &egui::Painter, rect: egui::Rect, text: String, free: egui::Rect) {
    let galley = painter.layout_no_wrap(text, theme::font_chip(), theme::TEXT);
    let size = galley.size() + theme::CHIP_PADDING;
    let mut plate =
        egui::Rect::from_min_size(egui::pos2(rect.min.x, rect.max.y + theme::SPACE_S), size);
    if plate.max.y > free.max.y {
        plate = plate.translate(egui::vec2(0.0, rect.min.y - theme::SPACE_S - plate.max.y));
    }
    if plate.max.x > free.max.x {
        plate = plate.translate(egui::vec2(free.max.x - plate.max.x, 0.0));
    }
    if plate.min.x < free.min.x {
        plate = plate.translate(egui::vec2(free.min.x - plate.min.x, 0.0));
    }
    painter.rect_filled(
        plate,
        egui::CornerRadius::same(theme::RADIUS),
        theme::BG_RAISED,
    );
    painter.galley(plate.min + theme::CHIP_PADDING / 2.0, galley, theme::TEXT);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::switch_layout::tests::assert_apart;
    use crate::ui::switch_layout::{GAP, TEST_TAG, pick};
    use machsim_core::catalog::Catalog;
    use machsim_core::config::parse_machine;
    use machsim_core::stream::MachineInfo;

    /// The 3D view at 1280 x 800 with both panels: what the screenshots show.
    fn free() -> egui::Rect {
        egui::Rect::from_min_max(egui::pos2(380.0, 0.0), egui::pos2(1060.0, 760.0))
    }

    fn machine_file(name: &str, text: &str) -> MachineInfo {
        MachineInfo::from(&parse_machine(name, text).unwrap().machine)
    }

    /// The machine file of the customer's Volksfräse, the catalog's, and the router with switches.
    fn machines() -> Vec<(&'static str, MachineInfo)> {
        let catalog = Catalog::load().unwrap();
        let mapped = catalog.resolve("unclephil-volksfraese-vf1").unwrap();
        vec![
            (
                "volksfraese-vf1",
                machine_file(
                    "volksfraese-vf1.toml",
                    include_str!("../../../config/machines/volksfraese-vf1.toml"),
                ),
            ),
            (
                "db:unclephil-volksfraese-vf1",
                MachineInfo::from(&mapped.config.machine),
            ),
            (
                "limits-router",
                machine_file(
                    "limits-router.toml",
                    include_str!("../../../config/machines/limits-router.toml"),
                ),
            ),
        ]
    }

    fn travel(info: &MachineInfo) -> Vec<(f64, f64)> {
        info.axes.iter().map(|a| (a.min.0, a.max.0)).collect()
    }

    /// The default camera (yaw 45, pitch 30) and eight orbits around it, each framing `min` to `max` as the app does.
    fn cameras(min: Vec3, max: Vec3) -> Vec<(String, View)> {
        let yaws = [0.0, 45.0, 90.0, 135.0, 180.0, 225.0, 270.0, 315.0];
        let pitches = [30.0, 60.0, 10.0, 85.0, 30.0, 60.0, 10.0, 85.0];
        let angles = std::iter::once((45.0, 30.0)).chain(yaws.into_iter().zip(pitches));
        let rect = free();
        angles
            .map(|(yaw, pitch)| {
                let mut camera = OrbitCamera {
                    yaw,
                    pitch,
                    ..OrbitCamera::default()
                };
                camera.frame(min, max, rect.width() / rect.height());
                let view = View {
                    camera,
                    origin: Vec2::new(rect.min.x, rect.min.y),
                    size: Vec2::new(rect.width(), rect.height()),
                };
                (format!("yaw {yaw} pitch {pitch}"), view)
            })
            .collect()
    }

    /// The front left top corner of the travel box, where the home switches of the three machines stand.
    fn corner(travel: &[(f64, f64)]) -> Vec3 {
        Vec3::new(travel[0].0 as f32, travel[1].0 as f32, travel[2].1 as f32)
    }

    #[test]
    fn no_two_tags_overlap_at_the_default_camera_or_any_of_eight_orbits() {
        for (name, info) in machines() {
            let travel = travel(&info);
            let (low, high) = (
                Vec3::new(travel[0].0 as f32, travel[1].0 as f32, travel[2].0 as f32),
                Vec3::new(travel[0].1 as f32, travel[1].1 as f32, travel[2].1 as f32),
            );
            let home = corner(&travel);
            // The whole travel box (`F`), and the work at the start: the tool at the home corner, as the catalog machine
            // is framed when it waits for its sender.
            let framings = [
                ("travel", low, high),
                (
                    "work",
                    home - Vec3::new(20.0, 20.0, 20.0),
                    home + Vec3::new(150.0, 100.0, SHANK + 60.0),
                ),
            ];
            for (framing, min, max) in framings {
                for (camera, view) in cameras(min, max) {
                    let what = format!("{name}, {framing}, {camera}");
                    let scene = scene(&info.switches, &travel, &view, |_| TEST_TAG);
                    // A close camera may stand in front of a far switch; the whole box shows every one.
                    if framing == "travel" {
                        assert_eq!(scene.wanted.len(), info.switches.len(), "{what}");
                    }
                    let keep = Keep {
                        rects: Vec::new(),
                        bands: scene.tool.clone(),
                    };
                    let placed = switch_layout::place(&scene.wanted, &keep, free());
                    assert_apart(&placed, &what);
                    // The tool tip standing on the corner stays visible: no tag within the gap of it.
                    let tip = view.project(home).unwrap();
                    for p in &placed {
                        assert!(
                            p.tag.distance_to_pos(egui::pos2(tip.x, tip.y)) >= GAP,
                            "{what}: a tag covers the tool tip: {p:?}"
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn the_vf1_file_has_six_tags_and_the_catalog_machine_three() {
        let counts: Vec<usize> = machines()
            .iter()
            .map(|(_, info)| info.switches.len())
            .collect();
        assert_eq!(counts[..2], [6, 3]);
    }

    #[test]
    fn at_the_catalog_corner_the_pointer_on_a_tag_picks_that_tag() {
        let (_, info) = machines().remove(1);
        let travel = travel(&info);
        let home = corner(&travel);
        let (_, view) = cameras(
            home - Vec3::splat(20.0),
            home + Vec3::new(150.0, 100.0, 100.0),
        )
        .remove(0);
        let scene = scene(&info.switches, &travel, &view, |_| TEST_TAG);
        let keep = Keep {
            rects: Vec::new(),
            bands: scene.tool.clone(),
        };
        let placed = switch_layout::place(&scene.wanted, &keep, free());
        for (index, p) in placed.iter().enumerate() {
            assert_eq!(pick(&placed, p.tag.center()), Some(index));
            // On the edge nearest the anchor, too.
            let edge = p.leader[1] + (p.tag.center() - p.leader[1]) * 0.05;
            assert_eq!(pick(&placed, edge), Some(index));
        }
    }

    #[test]
    fn a_z_edge_seen_from_straight_above_still_gives_its_tags_a_direction() {
        let (_, info) = machines().remove(0);
        let travel = travel(&info);
        let mut camera = OrbitCamera {
            yaw: 0.0,
            pitch: 89.9,
            ..OrbitCamera::default()
        };
        camera.target = corner(&travel);
        let rect = free();
        let view = View {
            camera,
            origin: Vec2::new(rect.min.x, rect.min.y),
            size: Vec2::new(rect.width(), rect.height()),
        };
        let scene = scene(&info.switches, &travel, &view, |_| TEST_TAG);
        for want in &scene.wanted {
            assert!((want.toward.length() - 1.0).abs() < 1e-3, "{want:?}");
        }
    }
}
