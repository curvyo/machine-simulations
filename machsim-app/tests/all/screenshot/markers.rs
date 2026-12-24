//! Issue 90: the switch tags of a picture, read from the `markers.txt` the app writes beside it, checked against its pixels:
//! every tag drawn where the file says, none covering another or the tool tip.

use std::path::Path;

/// One tag of the file: name (`X−`), `home` or `shut-off`, pressed, its rectangle (min x, min y, max x, max y).
#[derive(Debug)]
pub(super) struct Tag {
    pub name: String,
    pub kind: String,
    pub pressed: bool,
    pub rect: [f32; 4],
}

/// The tags and the tool tip of `picture`.
pub(super) fn read(picture: &Path) -> (Vec<Tag>, Option<(f32, f32)>) {
    let path = picture.with_extension("markers.txt");
    let text = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    let (mut tags, mut tip) = (Vec::new(), None);
    for line in text.lines() {
        let words: Vec<&str> = line.split_whitespace().collect();
        let number = |i: usize| words[i].parse::<f32>().unwrap();
        match words[0] {
            "tip" => tip = Some((number(1), number(2))),
            "tag" => tags.push(Tag {
                name: words[1].to_owned(),
                kind: words[2].to_owned(),
                pressed: words[3] == "pressed",
                rect: [number(4), number(5), number(6), number(7)],
            }),
            other => panic!("{}: unknown line {other}", path.display()),
        }
    }
    (tags, tip)
}

/// The colour of a pixel of a 1280 x 800 picture.
fn pixel(pixels: &[u8], channels: usize, (x, y): (f32, f32)) -> [u8; 3] {
    let width = pixels.len() / channels / 800;
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let at = ((y as usize) * width + x as usize) * channels;
    [pixels[at], pixels[at + 1], pixels[at + 2]]
}

fn near(a: [u8; 3], b: [u8; 3]) -> bool {
    a.iter().zip(b).all(|(x, y)| x.abs_diff(y) <= 8)
}

/// The theme's raised plate, OK and error colours (`docs/design-system.md`).
const BG_RAISED: [u8; 3] = [0x26, 0x2A, 0x31];
const OK: [u8; 3] = [0x4C, 0xC3, 0x8A];
const ERROR: [u8; 3] = [0xF2, 0x66, 0x6A];

/// Checks the tags of `picture`: exactly `names` (in any order), the `pressed` ones lit, each drawn where the file says
/// (its plate's colour inside its right edge), no two overlapping, none on the tool tip. Returns the tags.
pub(super) fn assert_tags(picture: &Path, names: &[&str], pressed: &[&str]) -> Vec<Tag> {
    let (tags, tip) = read(picture);
    let decoder = png::Decoder::new(std::io::BufReader::new(
        std::fs::File::open(picture).unwrap(),
    ));
    let mut reader = decoder.read_info().unwrap();
    let mut pixels = vec![0; reader.output_buffer_size().unwrap()];
    let info = reader.next_frame(&mut pixels).unwrap();
    pixels.truncate(info.buffer_size());
    let channels = info.color_type.samples();
    let mut found: Vec<&str> = tags.iter().map(|t| t.name.as_str()).collect();
    found.sort_unstable();
    let mut wanted = names.to_vec();
    wanted.sort_unstable();
    assert_eq!(found, wanted, "{}", picture.display());
    for tag in &tags {
        assert_eq!(tag.pressed, pressed.contains(&tag.name.as_str()), "{tag:?}");
        let [x0, y0, x1, y1] = tag.rect;
        let plate = match (tag.pressed, tag.kind.as_str()) {
            (false, _) => BG_RAISED,
            (true, "shut-off") => ERROR,
            (true, _) => OK,
        };
        // Inside the right padding, half way down: only the plate is drawn there.
        let seen = pixel(&pixels, channels, (x1 - 2.0, f32::midpoint(y0, y1)));
        assert!(
            near(seen, plate),
            "{tag:?}: {seen:?} where the plate {plate:?} is"
        );
        if let Some((x, y)) = tip {
            let inside = x > x0 - 2.0 && x < x1 + 2.0 && y > y0 - 2.0 && y < y1 + 2.0;
            assert!(!inside, "{tag:?} covers the tool tip at {x}, {y}");
        }
    }
    for (i, a) in tags.iter().enumerate() {
        for b in &tags[i + 1..] {
            let apart = a.rect[2] <= b.rect[0]
                || b.rect[2] <= a.rect[0]
                || a.rect[3] <= b.rect[1]
                || b.rect[3] <= a.rect[1];
            assert!(apart, "{a:?} and {b:?} overlap");
        }
    }
    tags
}
