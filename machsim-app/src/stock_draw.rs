//! The stock's meshes in the scene: the geometry the scene keeps, copied into Bevy meshes when it changes.

use bevy::asset::RenderAssetUsages;
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::prelude::*;

use crate::scene::{StockBlock, StockGeometry};
use crate::stock_mesh::ChunkMesh;

/// One chunk (column, row) of the stock's top surface (a child of the stock block).
#[derive(Component)]
pub(crate) struct StockChunk(u32, u32);
/// The sides and bottom of the stock (a child of the stock block).
#[derive(Component)]
pub(crate) struct StockSides;
fn triangles(
    positions: &[[f32; 3]],
    normals: &[[f32; 3]],
    colours: &[[f32; 4]],
    indices: &[u32],
) -> Mesh {
    Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::default(),
    )
    .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, positions.to_vec())
    .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, normals.to_vec())
    .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, colours.to_vec())
    .with_inserted_indices(Indices::U32(indices.to_vec()))
}

/// Puts `mesh` into the child marked `M` of `parent`, spawning it the first time.
fn put_mesh<M: Component>(
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    material: &Handle<StandardMaterial>,
    parent: Entity,
    existing: Option<&Mesh3d>,
    (marker, mesh): (M, Mesh),
) {
    if let Some(handle) = existing
        && let Some(mut slot) = meshes.get_mut(&handle.0)
    {
        *slot = mesh;
        return;
    }
    let child = commands
        .spawn((
            marker,
            Mesh3d(meshes.add(mesh)),
            MeshMaterial3d(material.clone()),
            Transform::default(),
        ))
        .id();
    commands.entity(parent).add_child(child);
}

/// The material of the stock, made once and kept in `cache`.
fn stock_material(
    cache: &mut Option<Handle<StandardMaterial>>,
    materials: &mut Assets<StandardMaterial>,
) -> Handle<StandardMaterial> {
    cache
        .get_or_insert_with(|| {
            materials.add(StandardMaterial {
                base_color: Color::WHITE,
                perceptual_roughness: 0.85,
                cull_mode: None,
                double_sided: true,
                ..default()
            })
        })
        .clone()
}

/// What `sync_stock` uploaded last: the geometry's revision and generation.
#[derive(Default)]
pub(crate) struct Uploaded {
    revision: u64,
    generation: Option<u64>,
}

/// Copies the stock's mesh data into the Bevy meshes whenever it changed (at most once per frame): a new grid makes
/// every top chunk anew, a change re-uploads only the chunks holding its vertices (issue 33).
#[allow(clippy::too_many_arguments)]
pub(crate) fn sync_stock(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    geometry: Res<StockGeometry>,
    block: Single<Entity, With<StockBlock>>,
    chunks: Query<(Entity, &StockChunk, &Mesh3d)>,
    sides: Query<(Entity, &Mesh3d), (With<StockSides>, Without<StockChunk>)>,
    mut uploaded: Local<Uploaded>,
    mut material: Local<Option<Handle<StandardMaterial>>>,
) {
    if uploaded.revision == geometry.revision {
        return;
    }
    let one_change = geometry.revision == uploaded.revision + 1
        && uploaded.generation == Some(geometry.generation);
    uploaded.revision = geometry.revision;
    let material = stock_material(&mut material, &mut materials);
    let (Some(top_data), Some(side_data)) = (&geometry.top, &geometry.sides) else {
        for entity in chunks.iter().map(|c| c.0).chain(sides.iter().map(|s| s.0)) {
            commands.entity(entity).despawn();
        }
        uploaded.generation = None;
        return;
    };
    if one_change {
        let wanted = top_data.chunks_touching(geometry.last_written);
        for (_, chunk, mesh) in &chunks {
            if wanted.contains(&(chunk.0, chunk.1))
                && let Some(mut slot) = meshes.get_mut(&mesh.0)
            {
                *slot = chunk_mesh(top_data.chunk(chunk.0, chunk.1));
            }
        }
    } else {
        for (entity, ..) in &chunks {
            commands.entity(entity).despawn();
        }
        let (cx, cy) = top_data.chunks();
        for cj in 0..cy {
            for ci in 0..cx {
                let child = commands
                    .spawn((
                        StockChunk(ci, cj),
                        Mesh3d(meshes.add(chunk_mesh(top_data.chunk(ci, cj)))),
                        MeshMaterial3d(material.clone()),
                        Transform::default(),
                    ))
                    .id();
                commands.entity(*block).add_child(child);
            }
        }
        uploaded.generation = Some(geometry.generation);
    }
    let side_mesh = triangles(
        &side_data.positions,
        &side_data.normals,
        &side_data.colours,
        &side_data.indices,
    );
    let existing_sides = sides.iter().next().map(|(_, mesh)| mesh);
    put_mesh(
        &mut commands,
        &mut meshes,
        &material,
        *block,
        existing_sides,
        (StockSides, side_mesh),
    );
}

fn chunk_mesh(chunk: ChunkMesh) -> Mesh {
    Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::default(),
    )
    .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, chunk.positions)
    .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, chunk.normals)
    .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, chunk.colours)
    .with_inserted_indices(Indices::U32(chunk.indices))
}
