//! Where the switch markers stand on screen: one tag per switch beside its anchor, clear of every other tag (issue 90).
//!
//! Each tag takes the direction nearest the one it wants (out of the travel box's face) and the shortest leader at
//! which it covers no other tag, leader or anchor and nothing the caller keeps clear (the tool above a top corner, the
//! travel label, the chip), inside the view. The tags are placed one after the other in the order given, so the layout
//! depends on the camera and the view only, never on which switch is pressed: a tag does not jump when its switch closes.

use bevy_egui::egui::{Pos2, Rect, Vec2};

use super::theme;

/// The leader lengths tried, shortest first, from the anchor to the tag's near edge (points).
const LEADERS: [f32; 5] = [12.0, 20.0, 30.0, 44.0, 64.0];
/// The step between the directions tried (degrees); a tag may turn all the way round.
const STEP_DEGREES: f32 = 15.0;
/// The steps to each side of the wanted direction.
const TURNS: i16 = 12;
/// What a point of extra leader weighs against a turn in radians: 10 points weigh as much as 20 degrees.
const COST_PER_POINT: f32 = 0.035;
/// The space kept between two tags, a tag and a leader, a tag and an anchor or anything kept clear (points).
pub const GAP: f32 = theme::SPACE_XS;
/// The space between the anchor and the start of its leader, so the corner (and a tool tip on it) stays visible.
pub const LEADER_START: f32 = theme::SPACE_XS;
/// How far beside a tag the pointer still hovers it (points).
pub const HOVER_SLOP: f32 = 2.0;

/// A tag to place: where its switch is on screen, the direction it would like to stand in, its size.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Wanted {
    /// The switch's place on the travel box, projected.
    pub anchor: Pos2,
    /// The unit direction the tag would like to stand in from the anchor.
    pub toward: Vec2,
    /// The tag's size.
    pub size: Vec2,
}

/// A strip of the screen no tag covers: the segment `from` to `to`, widened by `half` to each side.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Band {
    /// One end.
    pub from: Pos2,
    /// The other end.
    pub to: Pos2,
    /// Half the width.
    pub half: f32,
}

/// What the tags keep clear of besides one another.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Keep {
    /// Rectangles (the travel label, the chip).
    pub rects: Vec<Rect>,
    /// Bands (the tool above a top corner).
    pub bands: Vec<Band>,
}

/// A placed tag and its leader.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Placed {
    /// The tag.
    pub tag: Rect,
    /// The leader, from beside the anchor to the tag's edge.
    pub leader: [Pos2; 2],
}

/// Places the tags of `wanted` in order inside `bounds` (a tag whose anchor lies outside `bounds` may leave it).
#[must_use]
pub fn place(wanted: &[Wanted], keep: &Keep, bounds: Rect) -> Vec<Placed> {
    let anchors: Vec<Pos2> = wanted.iter().map(|w| w.anchor).collect();
    let mut placed: Vec<Placed> = Vec::with_capacity(wanted.len());
    for want in wanted {
        let start = want.toward.angle();
        let mut best: Option<(usize, f32, Placed)> = None;
        for turn in 0..=2 * TURNS {
            // 0, +1, -1, +2, -2, ...: the wanted direction first, then alternately to each side.
            let side = (turn + 1) / 2 * if turn % 2 == 1 { 1 } else { -1 };
            let turned = f32::from(side) * STEP_DEGREES.to_radians();
            let direction = Vec2::angled(start + turned);
            for length in LEADERS {
                let candidate = at(want, direction, length);
                let conflicts = conflicts(&candidate, want, &placed, &anchors, keep, bounds);
                let cost = turned.abs() + (length - LEADERS[0]) * COST_PER_POINT;
                if best
                    .as_ref()
                    .is_none_or(|(c, b, _)| (conflicts, cost) < (*c, *b))
                {
                    best = Some((conflicts, cost, candidate));
                }
            }
        }
        // The loops above try at least one candidate; the fallback is never taken.
        placed.push(best.map_or_else(|| at(want, want.toward, LEADERS[0]), |(.., p)| p));
    }
    placed
}

/// The tag of `want` in `direction` with a leader of at least `length`: the whole tag lies beyond `length` along the
/// direction, and the leader runs on to where the ray meets the tag's edge.
fn at(want: &Wanted, direction: Vec2, length: f32) -> Placed {
    let half = want.size / 2.0;
    let across = |extent: f32, part: f32| {
        if part.abs() < f32::EPSILON {
            f32::INFINITY
        } else {
            extent / part.abs()
        }
    };
    let inset = across(half.x, direction.x).min(across(half.y, direction.y));
    let reach = direction.x.abs() * half.x + direction.y.abs() * half.y;
    let centre = want.anchor + direction * (length + reach);
    Placed {
        tag: Rect::from_center_size(centre, want.size),
        leader: [
            want.anchor + direction * LEADER_START.min(length),
            centre - direction * inset,
        ],
    }
}

/// How many things `candidate` covers or crosses; 0 when it is clear.
fn conflicts(
    candidate: &Placed,
    want: &Wanted,
    placed: &[Placed],
    anchors: &[Pos2],
    keep: &Keep,
    bounds: Rect,
) -> usize {
    let tag = candidate.tag;
    let roomy = tag.expand(GAP);
    let mut count = 0;
    for other in placed {
        count += usize::from(overlaps(roomy, other.tag));
        count += usize::from(segment_hits(other.leader, roomy));
        count += usize::from(segment_hits(candidate.leader, other.tag.expand(GAP)));
    }
    count += anchors
        .iter()
        .filter(|anchor| **anchor != want.anchor && roomy.contains(**anchor))
        .count();
    count += keep.rects.iter().filter(|r| overlaps(roomy, **r)).count();
    count += keep
        .bands
        .iter()
        .filter(|band| segment_rect_distance([band.from, band.to], tag) < band.half)
        .count();
    count += usize::from(bounds.contains(want.anchor) && !bounds.contains_rect(tag));
    count
}

/// The order to paint in: released switches first, so a pressed one is never covered.
#[must_use]
pub fn paint_order(pressed: &[bool]) -> Vec<usize> {
    let mut order: Vec<usize> = (0..pressed.len()).collect();
    order.sort_by_key(|index| pressed[*index]);
    order
}

/// The tag under `pointer` (or within [`HOVER_SLOP`] of it): the nearest one, the tag whose centre is nearer on a tie.
#[must_use]
pub fn pick(placed: &[Placed], pointer: Pos2) -> Option<usize> {
    placed
        .iter()
        .enumerate()
        .map(|(index, p)| {
            (
                index,
                p.tag.distance_to_pos(pointer),
                p.tag.center().distance(pointer),
            )
        })
        .filter(|(_, edge, _)| *edge <= HOVER_SLOP)
        .min_by(|a, b| a.1.total_cmp(&b.1).then(a.2.total_cmp(&b.2)))
        .map(|(index, ..)| index)
}

/// Whether two rectangles share area; touching edges do not count.
fn overlaps(a: Rect, b: Rect) -> bool {
    a.min.x < b.max.x && b.min.x < a.max.x && a.min.y < b.max.y && b.min.y < a.max.y
}

/// Whether the segment passes through the rectangle's inside (Liang-Barsky clipping).
fn segment_hits([from, to]: [Pos2; 2], rect: Rect) -> bool {
    let d = to - from;
    let (mut low, mut high) = (0.0_f32, 1.0_f32);
    for (p, q) in [
        (-d.x, from.x - rect.min.x),
        (d.x, rect.max.x - from.x),
        (-d.y, from.y - rect.min.y),
        (d.y, rect.max.y - from.y),
    ] {
        if p.abs() < f32::EPSILON {
            if q <= 0.0 {
                return false;
            }
        } else {
            let t = q / p;
            if p < 0.0 {
                low = low.max(t);
            } else {
                high = high.min(t);
            }
        }
    }
    low < high
}

/// The distance between a segment and a rectangle; 0 when they touch.
fn segment_rect_distance(segment: [Pos2; 2], rect: Rect) -> f32 {
    if segment_hits(segment, rect) {
        return 0.0;
    }
    let corners = [
        rect.left_top(),
        rect.right_top(),
        rect.left_bottom(),
        rect.right_bottom(),
    ];
    let to_segment = corners
        .iter()
        .map(|corner| point_segment_distance(*corner, segment))
        .fold(f32::INFINITY, f32::min);
    let to_rect = segment
        .iter()
        .map(|end| rect.distance_to_pos(*end))
        .fold(f32::INFINITY, f32::min);
    to_segment.min(to_rect)
}

fn point_segment_distance(point: Pos2, [from, to]: [Pos2; 2]) -> f32 {
    let d = to - from;
    let length = d.length_sq();
    let t = if length < f32::EPSILON {
        0.0
    } else {
        ((point - from).dot(d) / length).clamp(0.0, 1.0)
    };
    point.distance(from + d * t)
}

/// The size of a tag for tests: a square, the gaps and two characters of 11 point type.
#[cfg(test)]
pub const TEST_TAG: Vec2 = Vec2::new(36.0, 16.0);

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use bevy_egui::egui::{pos2, vec2};

    fn view() -> Rect {
        Rect::from_min_size(pos2(0.0, 0.0), vec2(680.0, 700.0))
    }

    fn want(anchor: Pos2, degrees: f32) -> Wanted {
        Wanted {
            anchor,
            toward: Vec2::angled(degrees.to_radians()),
            size: TEST_TAG,
        }
    }

    /// No two tags share area; no leader crosses another tag.
    pub(crate) fn assert_apart(placed: &[Placed], what: &str) {
        for (i, a) in placed.iter().enumerate() {
            for (j, b) in placed.iter().enumerate() {
                if i == j {
                    continue;
                }
                assert!(
                    !overlaps(a.tag, b.tag),
                    "{what}: tags {i} and {j} overlap: {a:?} {b:?}"
                );
                assert!(
                    !segment_hits(a.leader, b.tag),
                    "{what}: the leader of {i} crosses tag {j}: {a:?} {b:?}"
                );
            }
        }
    }

    #[test]
    fn three_tags_at_one_corner_wanting_nearly_the_same_way_are_spread_apart() {
        // The catalog machine's corner: X and Y want directions 30 degrees apart, Z straight up.
        let corner = pos2(300.0, 300.0);
        let wanted = [
            want(corner, 150.0),
            want(corner, 180.0),
            want(corner, -90.0),
        ];
        let placed = place(&wanted, &Keep::default(), view());
        assert_apart(&placed, "corner");
        // The first tag gets what it wants: the shortest leader in its direction.
        let first = placed[0].leader;
        assert!((first[1] - corner).normalized().dot(wanted[0].toward) > 0.999);
        assert!((placed[0].tag.distance_to_pos(corner) - LEADERS[0]).abs() < 3.0);
        for p in &placed {
            assert!(p.tag.distance_to_pos(corner) >= LEADERS[0] - 1.0, "{p:?}");
        }
    }

    #[test]
    fn a_tag_keeps_clear_of_a_band_and_of_the_rectangles() {
        let corner = pos2(300.0, 300.0);
        // The tool straight up from the corner, 8 points to each side.
        let keep = Keep {
            rects: vec![Rect::from_min_size(pos2(200.0, 250.0), vec2(80.0, 30.0))],
            bands: vec![Band {
                from: corner,
                to: pos2(300.0, 150.0),
                half: 8.0,
            }],
        };
        let placed = place(&[want(corner, -90.0), want(corner, 200.0)], &keep, view());
        for p in &placed {
            assert!(segment_rect_distance([corner, pos2(300.0, 150.0)], p.tag) >= 8.0);
            assert!(!overlaps(p.tag, keep.rects[0]));
        }
        assert_apart(&placed, "band");
    }

    #[test]
    fn a_tag_at_the_edge_of_the_view_turns_inside_it() {
        let anchor = pos2(5.0, 300.0);
        let placed = place(&[want(anchor, 180.0)], &Keep::default(), view());
        assert!(view().contains_rect(placed[0].tag), "{placed:?}");
    }

    #[test]
    fn the_layout_does_not_depend_on_what_is_pressed() {
        // `place` takes no pressed state; the paint order puts the pressed ones last, keeping the rest in order.
        assert_eq!(paint_order(&[true, false, false]), vec![1, 2, 0]);
        assert_eq!(paint_order(&[false, true, false, true]), vec![0, 2, 1, 3]);
        assert_eq!(paint_order(&[]), Vec::<usize>::new());
    }

    #[test]
    fn the_pointer_picks_the_nearest_tag() {
        let tag = |x: f32| Placed {
            tag: Rect::from_min_size(pos2(x, 100.0), TEST_TAG),
            leader: [pos2(x, 90.0), pos2(x, 100.0)],
        };
        // Two tags 1 point apart; the pointer in the gap, nearer the second.
        let placed = [tag(0.0), tag(37.0)];
        assert_eq!(pick(&placed, pos2(36.8, 108.0)), Some(1));
        assert_eq!(pick(&placed, pos2(36.2, 108.0)), Some(0));
        assert_eq!(pick(&placed, pos2(10.0, 108.0)), Some(0));
        // Beside both but within the slop of the first; far from both.
        assert_eq!(pick(&placed, pos2(-1.5, 108.0)), Some(0));
        assert_eq!(pick(&placed, pos2(-5.0, 108.0)), None);
        // Overlapping tags (a crowded fallback): the one whose centre is nearer.
        let crowded = [tag(0.0), tag(10.0)];
        assert_eq!(pick(&crowded, pos2(30.0, 108.0)), Some(1));
        assert_eq!(pick(&crowded, pos2(12.0, 108.0)), Some(0));
    }

    #[test]
    fn segments_and_rectangles() {
        let r = Rect::from_min_max(pos2(0.0, 0.0), pos2(10.0, 10.0));
        assert!(segment_hits([pos2(-5.0, 5.0), pos2(15.0, 5.0)], r));
        assert!(!segment_hits([pos2(-5.0, 15.0), pos2(15.0, 15.0)], r));
        assert!(
            !segment_hits([pos2(-5.0, 0.0), pos2(15.0, 0.0)], r),
            "an edge"
        );
        assert!(
            (segment_rect_distance([pos2(20.0, 0.0), pos2(20.0, 10.0)], r) - 10.0).abs() < 1e-4
        );
        assert!(
            (point_segment_distance(pos2(0.0, 5.0), [pos2(3.0, 0.0), pos2(3.0, 0.0)]) - 5.830_95)
                .abs()
                < 1e-4
        );
    }
}
