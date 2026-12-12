//! The vertex data of the stock block: the top surface (one vertex per cell centre) and the sides, from the grid.
//!
//! Plain arrays in scene millimetres, so that building and updating run and are measured without a GPU; `visuals`
//! copies them into Bevy meshes.

use machsim_core::stock::{CellRect, Stock};

/// The uncut top of the built-in stock (no material file): light wood (UX notes).
pub const TOP_COLOUR: [f32; 3] = [0.86, 0.69, 0.47];
/// The shade at the stock's full depth, as a fraction of the top colour.
pub const DEEPEST_SHADE: f32 = 0.6;
/// The sides are this much darker than the top.
const SIDE_SHADE: f32 = 0.7;
/// Squares of the top mesh per chunk side: a change re-uploads only the chunks holding its vertices (Proposal,
/// issue 33).
pub const CHUNK: u32 = 64;

/// The top surface: vertex (i, j) at index `j * nx + i`, at the cell centre and the cell height.
#[derive(Clone, Debug, PartialEq)]
pub struct TopMesh {
    nx: u32,
    ny: u32,
    /// The colour of the uncut top.
    colour: [f32; 3],
    /// Positions in mm.
    pub positions: Vec<[f32; 3]>,
    /// Unit normals from the neighbouring heights.
    pub normals: Vec<[f32; 3]>,
    /// Colours (linear RGBA), darker with depth.
    pub colours: Vec<[f32; 4]>,
    /// Two triangles per square of four neighbouring cell centres.
    pub indices: Vec<u32>,
}

// Millimetres and cell counts are far inside f32's exact range here (heights in um, grids up to 4e6 cells).
#[allow(clippy::cast_possible_truncation, clippy::cast_precision_loss)]
fn mm(value: f64) -> f32 {
    value as f32
}

fn height(stock: &Stock, i: u32, j: u32) -> f64 {
    // invariant: callers pass indexes inside the grid.
    stock.height(i, j).map_or(0.0, |h| h.to_mm().0)
}

/// The colour of a surface at height `h`: the top colour `colour`, darker by depth down to [`DEEPEST_SHADE`] at the
/// bottom.
#[must_use]
pub fn shade(stock: &Stock, h: f64, colour: [f32; 3]) -> [f32; 4] {
    let (top, bottom) = (stock.top().to_mm().0, stock.bottom().to_mm().0);
    let depth = ((top - h) / (top - bottom)).clamp(0.0, 1.0);
    let factor = 1.0 - (1.0 - DEEPEST_SHADE) * mm(depth);
    [
        colour[0] * factor,
        colour[1] * factor,
        colour[2] * factor,
        1.0,
    ]
}

/// The vertex normal from the 3 x 3 neighbourhood (Sobel weights 1, 2, 1 across the slope, issue 33): the slopes of
/// the neighbouring rows and columns are averaged in, so the stairs a round wall makes in the grid are lit as one
/// smooth wall instead of treads along the axes. Reads only the direct neighbours, so a change moves the normals of
/// its cells and their neighbours only.
fn normal(stock: &Stock, i: u32, j: u32) -> [f32; 3] {
    let c = stock.cell().0;
    let (il, ir) = (i.saturating_sub(1), (i + 1).min(stock.nx() - 1));
    let (jd, ju) = (j.saturating_sub(1), (j + 1).min(stock.ny() - 1));
    let slope = |a: f64, b: f64, span: u32| {
        if span == 0 {
            0.0
        } else {
            (b - a) / (f64::from(span) * c)
        }
    };
    let weighted =
        |f: &dyn Fn(u32) -> f64, lo: u32, mid: u32, hi: u32| (f(lo) + 2.0 * f(mid) + f(hi)) / 4.0;
    let dx = weighted(
        &|row| slope(height(stock, il, row), height(stock, ir, row), ir - il),
        jd,
        j,
        ju,
    );
    let dy = weighted(
        &|column| {
            slope(
                height(stock, column, jd),
                height(stock, column, ju),
                ju - jd,
            )
        },
        il,
        i,
        ir,
    );
    let length = (dx * dx + dy * dy + 1.0).sqrt();
    [mm(-dx / length), mm(-dy / length), mm(1.0 / length)]
}

impl TopMesh {
    /// The whole top surface, its uncut top in `colour`.
    #[must_use]
    pub fn build(stock: &Stock, colour: [f32; 3]) -> TopMesh {
        let (nx, ny) = (stock.nx(), stock.ny());
        let count = nx as usize * ny as usize;
        let mut mesh = TopMesh {
            nx,
            ny,
            colour,
            positions: vec![[0.0; 3]; count],
            normals: vec![[0.0, 0.0, 1.0]; count],
            colours: vec![[0.0; 4]; count],
            indices: Vec::with_capacity(
                nx.saturating_sub(1) as usize * ny.saturating_sub(1) as usize * 6,
            ),
        };
        for j in 0..ny.saturating_sub(1) {
            for i in 0..nx.saturating_sub(1) {
                let a = j * nx + i;
                let (b, c, d) = (a + 1, a + nx + 1, a + nx);
                mesh.indices.extend_from_slice(&[a, b, c, a, c, d]);
            }
        }
        mesh.update(stock, stock.full());
        mesh
    }

    /// Follows the heights of `rect`: positions and colours of its vertices, normals of those and their neighbours.
    /// Returns the rectangle of vertices that were written.
    pub fn update(&mut self, stock: &Stock, rect: CellRect) -> CellRect {
        if rect.is_empty() || !rect.fits(self.nx, self.ny) {
            return CellRect::EMPTY;
        }
        for j in rect.j0..rect.j0 + rect.h {
            for i in rect.i0..rect.i0 + rect.w {
                let (x, y) = stock.cell_centre(i, j);
                let h = height(stock, i, j);
                let index = (j * self.nx + i) as usize;
                self.positions[index] = [mm(x.0), mm(y.0), mm(h)];
                self.colours[index] = shade(stock, h, self.colour);
            }
        }
        let (i0, j0) = (rect.i0.saturating_sub(1), rect.j0.saturating_sub(1));
        let (i1, j1) = (
            (rect.i0 + rect.w).min(self.nx - 1),
            (rect.j0 + rect.h).min(self.ny - 1),
        );
        for j in j0..=j1 {
            for i in i0..=i1 {
                self.normals[(j * self.nx + i) as usize] = normal(stock, i, j);
            }
        }
        CellRect {
            i0,
            j0,
            w: i1 - i0 + 1,
            h: j1 - j0 + 1,
        }
    }
}

/// One chunk of the top mesh: the vertices of columns `i0 ..= i0 + w - 1` and rows `j0 ..= j0 + h - 1` (the seam
/// vertices are shared with the next chunk) and the triangles of the squares between them.
#[derive(Clone, Debug, PartialEq)]
pub struct ChunkMesh {
    i0: u32,
    j0: u32,
    w: u32,
    /// Positions in mm.
    pub positions: Vec<[f32; 3]>,
    /// Unit normals.
    pub normals: Vec<[f32; 3]>,
    /// Colours (linear RGBA).
    pub colours: Vec<[f32; 4]>,
    /// Two triangles per square, indexing this chunk's vertices.
    pub indices: Vec<u32>,
}

impl ChunkMesh {
    /// The cell (i, j) of the chunk's vertex `k`.
    #[must_use]
    pub fn cell_of(&self, k: usize) -> (u32, u32) {
        // invariant: a chunk has at most (CHUNK + 1)^2 vertices.
        let k = u32::try_from(k).unwrap_or(u32::MAX);
        (self.i0 + k % self.w, self.j0 + k / self.w)
    }
}

/// The chunk indexes along one axis whose vertex span `c * CHUNK ..= (c + 1) * CHUNK` holds a vertex of `lo ..= hi`.
fn chunk_span(lo: u32, hi: u32, count: u32) -> std::ops::RangeInclusive<u32> {
    let last = count.saturating_sub(1);
    (lo.saturating_sub(1) / CHUNK).min(last)..=(hi / CHUNK).min(last)
}

impl TopMesh {
    /// Chunks along X and Y (at least one each).
    #[must_use]
    pub fn chunks(&self) -> (u32, u32) {
        let count = |n: u32| n.saturating_sub(1).div_ceil(CHUNK).max(1);
        (count(self.nx), count(self.ny))
    }

    /// The vertex data of chunk (`ci`, `cj`), copied out of the whole mesh.
    #[must_use]
    pub fn chunk(&self, ci: u32, cj: u32) -> ChunkMesh {
        let (i0, j0) = (ci * CHUNK, cj * CHUNK);
        let i1 = ((ci + 1) * CHUNK).min(self.nx.saturating_sub(1));
        let j1 = ((cj + 1) * CHUNK).min(self.ny.saturating_sub(1));
        let (w, h) = ((i1 + 1).saturating_sub(i0), (j1 + 1).saturating_sub(j0));
        let count = w as usize * h as usize;
        let mut chunk = ChunkMesh {
            i0,
            j0,
            w,
            positions: Vec::with_capacity(count),
            normals: Vec::with_capacity(count),
            colours: Vec::with_capacity(count),
            indices: Vec::with_capacity(
                w.saturating_sub(1) as usize * h.saturating_sub(1) as usize * 6,
            ),
        };
        for j in j0..=j1.max(j0) {
            let start = (j * self.nx + i0) as usize;
            let row = start..start + w as usize;
            chunk
                .positions
                .extend_from_slice(&self.positions[row.clone()]);
            chunk.normals.extend_from_slice(&self.normals[row.clone()]);
            chunk.colours.extend_from_slice(&self.colours[row]);
        }
        for row in 0..h.saturating_sub(1) {
            for column in 0..w.saturating_sub(1) {
                let corner = row * w + column;
                let (right, up) = (corner + 1, corner + w);
                chunk
                    .indices
                    .extend_from_slice(&[corner, right, up + 1, corner, up + 1, up]);
            }
        }
        chunk
    }

    /// The chunks holding a vertex of `rect`, row by row.
    #[must_use]
    pub fn chunks_touching(&self, rect: CellRect) -> Vec<(u32, u32)> {
        if rect.is_empty() || !rect.fits(self.nx, self.ny) {
            return Vec::new();
        }
        let (cx, cy) = self.chunks();
        let columns = chunk_span(rect.i0, rect.i0 + rect.w - 1, cx);
        chunk_span(rect.j0, rect.j0 + rect.h - 1, cy)
            .flat_map(|cj| columns.clone().map(move |ci| (ci, cj)))
            .collect()
    }
}

/// The sides: a rim from the outer cell centres to the box edge at their heights, walls down to the bottom and the
/// bottom face.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SideMesh {
    /// Positions in mm.
    pub positions: Vec<[f32; 3]>,
    /// Unit normals.
    pub normals: Vec<[f32; 3]>,
    /// Colours (linear RGBA).
    pub colours: Vec<[f32; 4]>,
    /// Triangles.
    pub indices: Vec<u32>,
}

/// Whether a change of `rect` touches the outer ring of cells (the sides follow it).
#[must_use]
pub fn touches_border(stock: &Stock, rect: CellRect) -> bool {
    !rect.is_empty()
        && (rect.i0 == 0
            || rect.j0 == 0
            || rect.i0 + rect.w >= stock.nx()
            || rect.j0 + rect.h >= stock.ny())
}

/// One point along a side: inner (cell centre) and edge positions in the plane, and its height.
struct SidePoint {
    inner: [f64; 2],
    edge: [f64; 2],
    h: f64,
}

/// Samples along one side: the two corners, then the middle of every cell column (`count` of them).
fn along(count: u32, lo: f64, hi: f64, c: f64) -> Vec<(f64, u32)> {
    let mut points = vec![(lo, 0)];
    points.extend((0..count).map(|k| (lo + (f64::from(k) + 0.5) * c, k)));
    points.push((hi, count - 1));
    points
}

/// The four side faces of `stock`: border points with the inner point, the edge and the height, and the outward normal.
fn side_faces(stock: &Stock) -> [(Vec<SidePoint>, [f32; 3]); 4] {
    let b = stock.bounds();
    let c = stock.cell().0;
    let (nx, ny) = (stock.nx(), stock.ny());
    let west = along(ny, b.y0.0, b.y1.0, c);
    let south = along(nx, b.x0.0, b.x1.0, c);
    let sides: [(Vec<SidePoint>, [f32; 3]); 4] = [
        (
            west.iter()
                .map(|&(y, j)| SidePoint {
                    inner: [b.x0.0 + c / 2.0, y],
                    edge: [b.x0.0, y],
                    h: height(stock, 0, j),
                })
                .collect(),
            [-1.0, 0.0, 0.0],
        ),
        (
            west.iter()
                .map(|&(y, j)| SidePoint {
                    inner: [b.x0.0 + (f64::from(nx) - 0.5) * c, y],
                    edge: [b.x1.0, y],
                    h: height(stock, nx - 1, j),
                })
                .collect(),
            [1.0, 0.0, 0.0],
        ),
        (
            south
                .iter()
                .map(|&(x, i)| SidePoint {
                    inner: [x, b.y0.0 + c / 2.0],
                    edge: [x, b.y0.0],
                    h: height(stock, i, 0),
                })
                .collect(),
            [0.0, -1.0, 0.0],
        ),
        (
            south
                .iter()
                .map(|&(x, i)| SidePoint {
                    inner: [x, b.y0.0 + (f64::from(ny) - 0.5) * c],
                    edge: [x, b.y1.0],
                    h: height(stock, i, ny - 1),
                })
                .collect(),
            [0.0, 1.0, 0.0],
        ),
    ];
    sides
}

impl SideMesh {
    /// The four sides and the bottom face, the uncut top in `colour`.
    #[must_use]
    pub fn build(stock: &Stock, colour: [f32; 3]) -> SideMesh {
        let mut mesh = SideMesh::default();
        let b = stock.bounds();
        for (points, outward) in side_faces(stock) {
            mesh.side(stock, &points, outward, b.bottom_z.0, colour);
        }
        mesh.bottom(stock, colour);
        mesh
    }

    fn vertex(&mut self, p: [f64; 3], normal: [f32; 3], colour: [f32; 4]) -> u32 {
        // invariant: a side mesh has a few vertices per border cell, far below u32::MAX.
        let index = u32::try_from(self.positions.len()).unwrap_or(u32::MAX);
        self.positions.push([mm(p[0]), mm(p[1]), mm(p[2])]);
        self.normals.push(normal);
        self.colours.push(colour);
        index
    }

    fn quad(&mut self, corners: [u32; 4]) {
        let [a, b, c, d] = corners;
        self.indices.extend_from_slice(&[a, b, c, a, c, d]);
    }

    fn side(
        &mut self,
        stock: &Stock,
        points: &[SidePoint],
        outward: [f32; 3],
        bottom: f64,
        top_colour: [f32; 3],
    ) {
        let up = [0.0, 0.0, 1.0];
        let wall = {
            let [r, g, b] = top_colour;
            [r * SIDE_SHADE, g * SIDE_SHADE, b * SIDE_SHADE, 1.0]
        };
        let mut previous: Option<[u32; 3]> = None;
        for point in points {
            let colour = shade(stock, point.h, top_colour);
            let inner = self.vertex([point.inner[0], point.inner[1], point.h], up, colour);
            let rim = self.vertex([point.edge[0], point.edge[1], point.h], up, colour);
            let top = self.vertex([point.edge[0], point.edge[1], point.h], outward, wall);
            let foot = self.vertex([point.edge[0], point.edge[1], bottom], outward, wall);
            if let Some([p_inner, p_rim, p_top, p_foot]) =
                previous.map(|p| [p[0], p[1], p[2], p[2] + 1])
            {
                self.quad([p_inner, inner, rim, p_rim]);
                self.quad([p_top, top, foot, p_foot]);
            }
            previous = Some([inner, rim, top]);
        }
    }

    fn bottom(&mut self, stock: &Stock, top_colour: [f32; 3]) {
        let b = stock.bounds();
        let z = b.bottom_z.0;
        let down = [0.0, 0.0, -1.0];
        let colour = shade(stock, z, top_colour);
        let corners = [
            self.vertex([b.x0.0, b.y0.0, z], down, colour),
            self.vertex([b.x0.0, b.y1.0, z], down, colour),
            self.vertex([b.x1.0, b.y1.0, z], down, colour),
            self.vertex([b.x1.0, b.y0.0, z], down, colour),
        ];
        self.quad(corners);
    }
}
