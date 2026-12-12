//! Issue 33: the finer default stock in the view. Smooth normals on round cut walls, the top mesh in chunks that are
//! uploaded alone, and the CPU time of building the default grid, all without a window or GPU.

use std::collections::BTreeSet;
use std::time::Duration;

use machsim_app::stock_mesh::{CHUNK, TOP_COLOUR, TopMesh};
use machsim_core::Mm;
use machsim_core::stock::{CellRect, DEFAULT_CELL, Stock, StockBox, Tool};

fn stock(x1: f64, y1: f64, cell: Mm) -> Stock {
    Stock::new(
        StockBox {
            x0: Mm(0.0),
            y0: Mm(0.0),
            x1: Mm(x1),
            y1: Mm(y1),
            top_z: Mm(0.0),
            bottom_z: Mm(-20.0),
        },
        cell,
    )
    .unwrap()
}

/// CPU time of the calling thread (Linux `schedstat`, ns).
fn thread_cpu() -> Duration {
    let text = std::fs::read_to_string("/proc/thread-self/schedstat").unwrap();
    Duration::from_nanos(text.split_whitespace().next().unwrap().parse().unwrap())
}

/// The angles (degrees, ascending) between each wall vertex's horizontal normal and the direction to the hole's
/// centre.
fn wall_angles(grid: &Stock, mesh: &TopMesh, centre: (f64, f64)) -> Vec<f64> {
    let mut angles = Vec::new();
    for j in 0..grid.ny() {
        for i in 0..grid.nx() {
            let [nx, ny, _] = mesh.normals[(j * grid.nx() + i) as usize];
            let (nx, ny) = (f64::from(nx), f64::from(ny));
            if nx.hypot(ny) < 0.2 {
                continue;
            }
            let (x, y) = grid.cell_centre(i, j);
            let (dx, dy) = (centre.0 - x.0, centre.1 - y.0);
            let cos = (nx * dx + ny * dy) / (nx.hypot(ny) * dx.hypot(dy));
            angles.push(cos.clamp(-1.0, 1.0).acos().to_degrees());
        }
    }
    angles.sort_by(f64::total_cmp);
    angles
}

#[test]
fn issue33_normals_of_a_round_wall_point_to_its_centre_without_steps() {
    // A drilled hole (flat 6 mm, 2 mm deep) on the default cell: a round wall that the grid turns into stairs.
    let mut grid = stock(20.0, 20.0, DEFAULT_CELL);
    let tool = Tool::flat(Mm(6.0)).unwrap();
    grid.remove(
        &tool,
        [Mm(10.0), Mm(10.0), Mm(1.0)],
        [Mm(10.0), Mm(10.0), Mm(-2.0)],
    );
    let mesh = TopMesh::build(&grid, TOP_COLOUR);
    let angles = wall_angles(&grid, &mesh, (10.0, 10.0));
    #[allow(clippy::cast_precision_loss)]
    let mean = angles.iter().sum::<f64>() / angles.len() as f64;
    let p90 = angles[angles.len() * 9 / 10];
    println!(
        "round wall: {} vertices, normals {mean:.1} degrees off the radial direction on average, 90 % within {p90:.1}",
        angles.len()
    );
    // Central differences of the two axis neighbours alone (m585) leave stair treads lit along an axis: 15.4 degrees
    // on average, 90 % within 29.9 (measured 2026-12-12); the smoothed normal gives 10.6 and 21.3.
    assert!(mean <= 12.0, "{mean:.1} degrees on average");
    assert!(p90 <= 24.0, "90 % within {p90:.1} degrees");
}

#[test]
fn issue33_the_chunks_hold_every_triangle_once_with_the_vertices_of_the_whole_mesh() {
    let grid = stock(100.0, 60.0, DEFAULT_CELL);
    assert_eq!((grid.nx(), grid.ny()), (667, 400));
    let mesh = TopMesh::build(&grid, TOP_COLOUR);
    let (cx, cy) = mesh.chunks();
    assert_eq!((cx, cy), (666_u32.div_ceil(CHUNK), 399_u32.div_ceil(CHUNK)));
    let mut triangles = 0;
    let mut squares = BTreeSet::new();
    for cj in 0..cy {
        for ci in 0..cx {
            let chunk = mesh.chunk(ci, cj);
            assert_eq!(chunk.positions.len(), chunk.normals.len());
            assert_eq!(chunk.positions.len(), chunk.colours.len());
            triangles += chunk.indices.len() / 3;
            // Every chunk vertex is the whole mesh's vertex of the same cell.
            for (k, position) in chunk.positions.iter().enumerate() {
                let (i, j) = chunk.cell_of(k);
                let index = (j * grid.nx() + i) as usize;
                assert_eq!(*position, mesh.positions[index]);
                assert_eq!(chunk.normals[k], mesh.normals[index]);
                assert_eq!(chunk.colours[k], mesh.colours[index]);
            }
            for square in chunk.indices.chunks(6) {
                let (i, j) = chunk.cell_of(square[0] as usize);
                assert!(squares.insert((i, j)), "square ({i}, {j}) twice");
            }
        }
    }
    assert_eq!(triangles, 666 * 399 * 2);
}

#[test]
fn issue33_a_change_touches_only_the_chunks_that_hold_its_vertices() {
    let grid = stock(100.0, 60.0, DEFAULT_CELL);
    let mesh = TopMesh::build(&grid, TOP_COLOUR);
    let rect = |i0, j0, w, h| CellRect { i0, j0, w, h };
    assert_eq!(mesh.chunks_touching(rect(1, 1, 3, 3)), vec![(0, 0)]);
    // A vertex on a chunk seam belongs to both chunks.
    assert_eq!(
        mesh.chunks_touching(rect(CHUNK, 1, 1, 1)),
        vec![(0, 0), (1, 0)]
    );
    assert_eq!(
        mesh.chunks_touching(rect(CHUNK + 1, CHUNK + 1, 1, 1)),
        vec![(1, 1)]
    );
    let (cx, cy) = mesh.chunks();
    assert_eq!(
        mesh.chunks_touching(grid.full()).len(),
        (cx * cy) as usize,
        "the whole grid"
    );
    assert!(mesh.chunks_touching(CellRect::EMPTY).is_empty());
    // The last vertex column and row belong to the last chunks only.
    assert_eq!(
        mesh.chunks_touching(rect(grid.nx() - 1, grid.ny() - 1, 1, 1)),
        vec![(cx - 1, cy - 1)]
    );
}

#[test]
fn issue33_the_default_grid_builds_and_a_tool_wide_change_uploads_within_their_cpu_ceilings() {
    let mut grid = stock(100.0, 60.0, DEFAULT_CELL);
    let start = thread_cpu();
    let mut mesh = TopMesh::build(&grid, TOP_COLOUR);
    let chunks: Vec<_> = {
        let (cx, cy) = mesh.chunks();
        (0..cy)
            .flat_map(|cj| (0..cx).map(move |ci| (ci, cj)))
            .collect()
    };
    let all: usize = chunks
        .iter()
        .map(|&(ci, cj)| mesh.chunk(ci, cj).indices.len())
        .sum();
    let build = thread_cpu().checked_sub(start).unwrap();
    assert!(all > 0);
    // One frame of cutting with the 6 mm tool: about 45 x 45 cells change (a 6.6 mm square at 0.15 mm).
    let tool = Tool::flat(Mm(6.0)).unwrap();
    let changed = grid.remove(
        &tool,
        [Mm(50.0), Mm(30.0), Mm(-1.0)],
        [Mm(50.6), Mm(30.0), Mm(-1.0)],
    );
    let start = thread_cpu();
    let written = mesh.update(&grid, changed);
    let touched = mesh.chunks_touching(written);
    let uploaded: usize = touched
        .iter()
        .map(|&(ci, cj)| mesh.chunk(ci, cj).positions.len())
        .sum();
    let update = thread_cpu().checked_sub(start).unwrap();
    println!(
        "rebuild {} x {} with {} chunks: {build:?}; change {} x {} cells, {} chunks, {uploaded} vertices: {update:?} \
         thread CPU time",
        grid.nx(),
        grid.ny(),
        chunks.len(),
        changed.w,
        changed.h,
        touched.len()
    );
    assert!(touched.len() <= 4, "{} chunks", touched.len());
    assert!(build <= Duration::from_millis(500), "{build:?}");
    assert!(update <= Duration::from_millis(10), "{update:?}");
}
