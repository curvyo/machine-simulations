//! The laser's sheet in the scene: tiles textured from the dose map, holes where it is cut through, the cut edge outlined
//! (spec qrdr part C). A texel shows the most dosed of `factor` x `factor` cells, so that a sheet of 16 000 000 cells stays a few
//! megabytes of texture; only the tiles a change touches are written again.

use bevy::asset::RenderAssetUsages;
use bevy::image::{ImageFilterMode, ImageSampler, ImageSamplerDescriptor};
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
use machsim_core::dose::{CellLook, DoseMap, LaserSheet, look};
use machsim_core::stock::CellRect;

use crate::laser_view::LaserView;
use crate::scene::StockBlock;
use crate::ui::theme;

/// Texels along a side of a tile.
const TILE: u32 = 512;
/// A texel is at least this wide (mm): a mark or cut a tenth of a millimetre wide still reads at the distance the sheet is
/// seen from, as a pencil line does.
const TEXEL_MM: f64 = 0.3;
/// The most texels along a side of the whole sheet.
const MAX_TEXELS: u32 = 2400;
/// The sides of the sheet are this thick (mm).
const WALL: f32 = 0.05;

/// A part of the drawn sheet (a child of the stock block).
#[derive(Component)]
struct SheetPart;

/// The texture grid of the sheet in the scene.
#[derive(Resource, Default)]
struct SheetTiles {
    /// Cells per texel along a side.
    factor: u32,
    /// Texels along X and Y.
    texels: (u32, u32),
    /// Tiles along X.
    columns: u32,
    /// The textures, row-major.
    images: Vec<Handle<Image>>,
    /// The materials that show them, in the same order; touched when a texture changed so that their bind groups follow.
    materials: Vec<Handle<StandardMaterial>>,
}

/// Draws the sheet from the folded dose map.
pub struct SheetDrawPlugin;

impl Plugin for SheetDrawPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<SheetTiles>()
            .add_systems(Update, sync_sheet);
    }
}

/// Cells per texel for a sheet of `nx` x `ny` cells.
#[must_use]
pub fn texel_factor(nx: u32, ny: u32, cell: f64) -> u32 {
    // invariant: a cell is 0.05 to 100 mm, so the count is small and positive.
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let fine = (TEXEL_MM / cell - 1e-9).ceil().max(1.0) as u32;
    nx.max(ny).div_ceil(MAX_TEXELS).max(fine)
}

fn rgb(text: &str) -> [u8; 3] {
    let channel = |at: usize| {
        text.get(at..at + 2)
            .and_then(|hex| u8::from_str_radix(hex, 16).ok())
            .unwrap_or(128)
    };
    [channel(1), channel(3), channel(5)]
}

/// What a texel shows: its colour, and whether it is a hole. A texel shows its most dosed cell and is a hole if any of its
/// cells is cut through (the most dosed one is): a thin mark or cut stays on the sheet, whether the mark is darker than the
/// sheet (plywood) or lighter (acrylic, anodised aluminium).
fn texel(map: &DoseMap, sheet: &LaserSheet, factor: u32, (u, v): (u32, u32)) -> ([u8; 3], bool) {
    let (i0, j0) = (u * factor, v * factor);
    let (i1, j1) = ((i0 + factor).min(map.nx()), (j0 + factor).min(map.ny()));
    let most = (j0..j1)
        .flat_map(|j| (i0..i1).map(move |i| (i, j)))
        .map(|(i, j)| map.get(i, j))
        .max()
        .unwrap_or(0);
    match look(sheet, most) {
        CellLook::Surface(colour) => (colour, false),
        CellLook::Hole => ([0; 3], true),
    }
}

fn hole(map: &DoseMap, sheet: &LaserSheet, factor: u32, at: Option<(u32, u32)>) -> bool {
    at.is_some_and(|at| texel(map, sheet, factor, at).1)
}

/// The RGBA of the texel at `(u, v)`: the surface, the cut outline where a hole is next to it, or a hole (alpha 0).
fn pixel(map: &DoseMap, sheet: &LaserSheet, tiles: &SheetTiles, (u, v): (u32, u32)) -> [u8; 4] {
    let (colour, is_hole) = texel(map, sheet, tiles.factor, (u, v));
    if is_hole {
        return [0, 0, 0, 0];
    }
    // The edge between cut and uncut cells: an uncut texel next to a hole, dosed or not (a kerf of two or three cells often
    // lies in one texel row, and the texels beside it have no dose).
    let (tw, th) = tiles.texels;
    let neighbours = [
        u.checked_sub(1).map(|u| (u, v)),
        (u + 1 < tw).then_some((u + 1, v)),
        v.checked_sub(1).map(|v| (u, v)),
        (v + 1 < th).then_some((u, v + 1)),
    ];
    if neighbours
        .into_iter()
        .any(|at| hole(map, sheet, tiles.factor, at))
    {
        let cut = theme::CUT;
        return [cut.r(), cut.g(), cut.b(), 255];
    }
    [colour[0], colour[1], colour[2], 255]
}

/// Writes the texels `from..to` (texel coordinates, inside the tile) of tile `(tx, ty)` into its image.
fn paint(
    image: &mut Image,
    (map, sheet, tiles): (&DoseMap, &LaserSheet, &SheetTiles),
    (tx, ty): (u32, u32),
    (from, to): ((u32, u32), (u32, u32)),
) {
    let (u0, v0) = (tx * TILE, ty * TILE);
    let width = (tiles.texels.0 - u0).min(TILE);
    let height = (tiles.texels.1 - v0).min(TILE);
    let Some(data) = image.data.as_mut() else {
        return;
    };
    for v in from.1.max(v0)..to.1.min(v0 + height) {
        for u in from.0.max(u0)..to.0.min(u0 + width) {
            // Image row 0 is the highest Y of the tile (the rectangle's uv has v = 0 at the top).
            let row = height - 1 - (v - v0);
            let at = ((row * width + (u - u0)) * 4) as usize;
            data[at..at + 4].copy_from_slice(&pixel(map, sheet, tiles, (u, v)));
        }
    }
}

/// The image of tile `(tx, ty)`, painted from the map.
fn tile_image(
    (map, sheet, tiles): (&DoseMap, &LaserSheet, &SheetTiles),
    (tx, ty): (u32, u32),
) -> Image {
    let (u0, v0) = (tx * TILE, ty * TILE);
    let (w, h) = (
        (tiles.texels.0 - u0).min(TILE),
        (tiles.texels.1 - v0).min(TILE),
    );
    let base = rgb(sheet.colour());
    let mut data = Vec::with_capacity((w * h * 4) as usize);
    for _ in 0..w * h {
        data.extend_from_slice(&[base[0], base[1], base[2], 255]);
    }
    let mut image = Image::new(
        Extent3d {
            width: w,
            height: h,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        data,
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::default(),
    );
    // Sixteen taps along the long side of a pixel's footprint stand in for mip levels (a thin mark is not pooled away from
    // far off, and the texture needs no chain to keep in step).
    image.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor {
        mag_filter: ImageFilterMode::Linear,
        min_filter: ImageFilterMode::Linear,
        mipmap_filter: ImageFilterMode::Linear,
        anisotropy_clamp: 16,
        ..default()
    });
    paint(
        &mut image,
        (map, sheet, tiles),
        (tx, ty),
        ((u0, v0), (u0 + w, v0 + h)),
    );
    image
}

/// Where tile `(tx, ty)` lies: its centre and size in mm. The last tile of a row or column may be partial.
#[allow(clippy::cast_precision_loss, clippy::cast_possible_truncation)]
fn tile_place(
    (map, sheet, tiles): (&DoseMap, &LaserSheet, &SheetTiles),
    (tx, ty): (u32, u32),
) -> (Vec2, Vec2) {
    let (factor, cell) = (tiles.factor, map.cell().0 as f32);
    // The cells a tile covers along one axis: its texels times the factor, up to the end of the sheet.
    let cells = |index: u32, texels: u32, total: u32| {
        let first = index * TILE;
        ((texels - first).min(TILE) * factor).min(total - first * factor)
    };
    let (cx, cy) = (
        cells(tx, tiles.texels.0, map.nx()),
        cells(ty, tiles.texels.1, map.ny()),
    );
    let bounds = sheet.bounds();
    let centre = |origin: f64, index: u32, count: u32| {
        origin as f32 + ((index * TILE * factor) as f32 + count as f32 / 2.0) * cell
    };
    (
        Vec2::new(centre(bounds.x0.0, tx, cx), centre(bounds.y0.0, ty, cy)),
        Vec2::new(cx as f32 * cell, cy as f32 * cell),
    )
}

/// The four thin walls of the sheet, in its material colour.
#[allow(clippy::cast_possible_truncation)]
fn walls(
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
    sheet: &LaserSheet,
) -> Vec<Entity> {
    let bounds = sheet.bounds();
    let base = rgb(sheet.colour());
    let wall = materials.add(StandardMaterial {
        base_color: Color::srgb_u8(base[0], base[1], base[2]),
        perceptual_roughness: 0.85,
        ..default()
    });
    let (x0, y0, x1, y1) = (
        bounds.x0.0 as f32,
        bounds.y0.0 as f32,
        bounds.x1.0 as f32,
        bounds.y1.0 as f32,
    );
    let (top, bottom) = (bounds.top_z.0 as f32, bounds.bottom_z.0 as f32);
    let (mid_x, mid_y, mid_z) = (x0.midpoint(x1), y0.midpoint(y1), top.midpoint(bottom));
    [
        (
            Vec3::new(x1 - x0, WALL, top - bottom),
            Vec3::new(mid_x, y0, mid_z),
        ),
        (
            Vec3::new(x1 - x0, WALL, top - bottom),
            Vec3::new(mid_x, y1, mid_z),
        ),
        (
            Vec3::new(WALL, y1 - y0, top - bottom),
            Vec3::new(x0, mid_y, mid_z),
        ),
        (
            Vec3::new(WALL, y1 - y0, top - bottom),
            Vec3::new(x1, mid_y, mid_z),
        ),
    ]
    .into_iter()
    .map(|(size, at)| {
        commands
            .spawn((
                SheetPart,
                Mesh3d(meshes.add(Cuboid::new(size.x, size.y, size.z))),
                MeshMaterial3d(wall.clone()),
                Transform::from_translation(at),
            ))
            .id()
    })
    .collect()
}

/// The tiles of a sheet: images painted from the map, one quad each on the sheet's top, and the four walls. A hole shows the
/// bed: there is no bottom face, which would hide a slit as narrow as a kerf.
#[allow(clippy::too_many_arguments, clippy::cast_possible_truncation)]
fn build(
    commands: &mut Commands,
    images: &mut Assets<Image>,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
    block: Entity,
    (map, sheet): (&DoseMap, &LaserSheet),
    tiles: &mut SheetTiles,
) {
    tiles.factor = texel_factor(map.nx(), map.ny(), map.cell().0);
    tiles.texels = (
        map.nx().div_ceil(tiles.factor),
        map.ny().div_ceil(tiles.factor),
    );
    tiles.columns = tiles.texels.0.div_ceil(TILE);
    tiles.images.clear();
    tiles.materials.clear();
    let top = sheet.bounds().top_z.0 as f32;
    let mut children = Vec::new();
    for ty in 0..tiles.texels.1.div_ceil(TILE) {
        for tx in 0..tiles.columns {
            let handle = images.add(tile_image((map, sheet, tiles), (tx, ty)));
            let material = materials.add(StandardMaterial {
                base_color_texture: Some(handle.clone()),
                perceptual_roughness: 0.85,
                alpha_mode: AlphaMode::Mask(0.5),
                cull_mode: None,
                double_sided: true,
                ..default()
            });
            let (centre, size) = tile_place((map, sheet, tiles), (tx, ty));
            children.push(
                commands
                    .spawn((
                        SheetPart,
                        Mesh3d(meshes.add(Rectangle::new(size.x, size.y))),
                        MeshMaterial3d(material.clone()),
                        Transform::from_xyz(centre.x, centre.y, top),
                    ))
                    .id(),
            );
            tiles.images.push(handle);
            tiles.materials.push(material);
        }
    }
    children.extend(walls(commands, meshes, materials, sheet));
    commands.entity(block).add_children(&children);
}

/// Makes the textures anew for a new sheet, and writes the changed cells into the tiles they touch.
#[allow(clippy::too_many_arguments)]
fn sync_sheet(
    mut commands: Commands,
    mut images: ResMut<Assets<Image>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut view: ResMut<LaserView>,
    mut tiles: ResMut<SheetTiles>,
    block: Single<Entity, With<StockBlock>>,
    parts: Query<Entity, With<SheetPart>>,
) {
    let view = &mut *view;
    if view.rebuild {
        view.rebuild = false;
        view.dirty = CellRect::EMPTY;
        for entity in &parts {
            commands.entity(entity).despawn();
        }
        tiles.images.clear();
        tiles.materials.clear();
        if let (Some(map), Some(sheet)) = (&view.map, &view.sheet) {
            build(
                &mut commands,
                &mut images,
                &mut meshes,
                &mut materials,
                *block,
                (map, sheet),
                &mut tiles,
            );
        }
        return;
    }
    let dirty = std::mem::take(&mut view.dirty);
    let (Some(map), Some(sheet)) = (&view.map, &view.sheet) else {
        return;
    };
    if dirty.is_empty() || tiles.images.is_empty() {
        return;
    }
    // The texels the cells reach, one more on every side for the outline.
    let factor = tiles.factor;
    let from = (
        (dirty.i0 / factor).saturating_sub(1),
        (dirty.j0 / factor).saturating_sub(1),
    );
    let to = (
        ((dirty.i0 + dirty.w).div_ceil(factor) + 1).min(tiles.texels.0),
        ((dirty.j0 + dirty.h).div_ceil(factor) + 1).min(tiles.texels.1),
    );
    for ty in from.1 / TILE..=(to.1.saturating_sub(1)) / TILE {
        for tx in from.0 / TILE..=(to.0.saturating_sub(1)) / TILE {
            let at = (ty * tiles.columns + tx) as usize;
            let (Some(handle), Some(material)) = (
                tiles.images.get(at).cloned(),
                tiles.materials.get(at).cloned(),
            ) else {
                continue;
            };
            let Some(mut image) = images.get(&handle).cloned() else {
                continue;
            };
            paint(&mut image, (map, sheet, &tiles), (tx, ty), (from, to));
            // A texture changed in place is not always uploaded again; a new one, set on the material, always is.
            let fresh = images.add(image);
            if let Some(mut material) = materials.get_mut(&material) {
                material.base_color_texture = Some(fresh.clone());
            }
            images.remove(&handle);
            tiles.images[at] = fresh;
        }
    }
}

#[cfg(test)]
mod tests {
    use machsim_core::config::parse_material;
    use machsim_core::{Joules, Mm};

    use super::*;

    fn sheet(name: &str) -> LaserSheet {
        let file = format!(
            "{}/../config/materials/{name}.toml",
            env!("CARGO_MANIFEST_DIR")
        );
        let text = std::fs::read_to_string(&file).unwrap();
        let material = parse_material(&file, &text).unwrap();
        LaserSheet::new(
            material.bounds,
            material.cell,
            material.laser.unwrap(),
            &material.color,
        )
    }

    /// A line along X at `y` from X 10 to 50 with `dose` J/mm² (kerf wide), on a sheet of `name`.
    fn lined(name: &str, y: f64, dose: f64) -> (DoseMap, LaserSheet, SheetTiles) {
        let sheet = sheet(name);
        let mut map = DoseMap::new(&sheet);
        let kerf = sheet.laser().kerf;
        let joules = dose * 40.0 * kerf.0;
        map.deposit([Mm(10.0), Mm(y)], [Mm(50.0), Mm(y)], Joules(joules), kerf);
        let factor = texel_factor(map.nx(), map.ny(), map.cell().0);
        let tiles = SheetTiles {
            factor,
            texels: (map.nx().div_ceil(factor), map.ny().div_ceil(factor)),
            ..default()
        };
        (map, sheet, tiles)
    }

    fn colour(pixel: [u8; 4]) -> [u8; 3] {
        [pixel[0], pixel[1], pixel[2]]
    }

    /// Criterion 23, on every preset: a mark one or two cells wide shows, whether it is darker than the sheet or lighter.
    #[test]
    fn a_thin_mark_shows_on_a_sheet_it_darkens_and_on_one_it_lightens() {
        for (name, y) in [("plywood-3mm", 10.05), ("acrylic-3mm", 10.05)] {
            let (map, sheet, tiles) = lined(name, y, 0.6);
            let base = rgb(sheet.colour());
            // Cell row 100 is the line's centre row, in texel row 33 (factor 3); X 30 is cell 300, in texel 100.
            let shown = colour(pixel(&map, &sheet, &tiles, (100, 33)));
            assert_ne!(shown, base, "{name}: the mark is drawn");
            assert_eq!(
                colour(pixel(&map, &sheet, &tiles, (100, 20))),
                base,
                "{name}"
            );
        }
    }

    /// Criterion 23: the edge between cut and uncut cells is outlined on both sides of a cut that lies inside one texel row.
    #[test]
    fn a_cut_inside_one_texel_row_is_outlined_on_both_sides() {
        let (map, sheet, tiles) = lined("plywood-3mm", 10.05, 25.0);
        assert_eq!(tiles.factor, 3);
        assert_eq!(pixel(&map, &sheet, &tiles, (100, 33))[3], 0, "the hole");
        let cut = theme::CUT;
        for v in [32, 34] {
            assert_eq!(
                colour(pixel(&map, &sheet, &tiles, (100, v))),
                [cut.r(), cut.g(), cut.b()],
                "texel row {v}"
            );
        }
        let base = rgb(sheet.colour());
        assert_eq!(colour(pixel(&map, &sheet, &tiles, (100, 31))), base);
    }
}
