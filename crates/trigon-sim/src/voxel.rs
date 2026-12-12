//! Voxelisation of a closed triangle mesh and the voxel model's topology.

use std::sync::atomic::{AtomicBool, Ordering};

use crate::SimError;

/// Marks an absent element or node.
pub(crate) const NONE: u32 = u32::MAX;

/// A regular grid of box cells covering the body's bounding box.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Grid {
    pub origin: [f64; 3],
    pub h: [f64; 3],
    /// Cells per axis.
    pub n: [usize; 3],
}

impl Grid {
    pub fn cell_count(&self) -> usize {
        self.n[0] * self.n[1] * self.n[2]
    }

    pub fn cell_index(&self, c: [usize; 3]) -> usize {
        c[0] + self.n[0] * (c[1] + self.n[1] * c[2])
    }

    pub fn node_index(&self, g: [usize; 3]) -> usize {
        g[0] + (self.n[0] + 1) * (g[1] + (self.n[1] + 1) * g[2])
    }

    pub fn node_count(&self) -> usize {
        (self.n[0] + 1) * (self.n[1] + 1) * (self.n[2] + 1)
    }

    pub fn node_position(&self, g: [u32; 3]) -> [f64; 3] {
        [self.origin[0] + g[0] as f64 * self.h[0], self.origin[1] + g[1] as f64 * self.h[1], self.origin[2] + g[2] as f64 * self.h[2]]
    }

    /// The cell holding `p` (clamped into the grid) and `p`'s local coordinates in it, 0..1.
    pub fn locate(&self, p: [f64; 3]) -> ([usize; 3], [f64; 3]) {
        let mut c = [0usize; 3];
        let mut t = [0.0; 3];
        for d in 0..3 {
            let x = (p[d] - self.origin[d]) / self.h[d];
            let i = x.floor().clamp(0.0, (self.n[d] - 1) as f64);
            c[d] = i as usize;
            t[d] = (x - i).clamp(0.0, 1.0);
        }
        (c, t)
    }
}

/// Marks the cells whose centres lie inside the closed mesh.
///
/// For each axis, rays run through every column of cell centres (shifted by a tiny irrational
/// jitter so they do not graze triangle edges or vertices) and the crossings are counted by
/// parity. A cell is inside when at least two of the three axes agree, which removes the odd
/// column corrupted by a ray that still hits an edge.
pub(crate) fn voxelize(positions: &[[f64; 3]], triangles: &[[u32; 3]], grid: &Grid, cancel: &AtomicBool) -> Result<Vec<bool>, SimError> {
    let mut votes = vec![0u8; grid.cell_count()];
    let jitter = [1.234_567_89e-5, 7.654_321_3e-6, 3.141_592_7e-6];
    for axis in 0..3 {
        let (u, v) = ((axis + 1) % 3, (axis + 2) % 3);
        let (nu, nv) = (grid.n[u], grid.n[v]);
        let ju = grid.h[u] * jitter[u] * std::f64::consts::SQRT_2;
        let jv = grid.h[v] * jitter[v] * std::f64::consts::E;
        let mut columns: Vec<Vec<f64>> = vec![Vec::new(); nu * nv];
        for (t, tri) in triangles.iter().enumerate() {
            if t % 4096 == 0 && cancel.load(Ordering::Relaxed) {
                return Err(SimError::Cancelled);
            }
            let p = tri.map(|i| positions[i as usize]);
            let range = |d: usize, j: f64| {
                let lo = p.iter().map(|q| q[d]).fold(f64::INFINITY, f64::min);
                let hi = p.iter().map(|q| q[d]).fold(f64::NEG_INFINITY, f64::max);
                let a = ((lo - grid.origin[d] - j) / grid.h[d] - 0.5).ceil().max(0.0);
                let b = ((hi - grid.origin[d] - j) / grid.h[d] - 0.5).floor().min((grid.n[d] - 1) as f64);
                (a, b)
            };
            let (ua, ub) = range(u, ju);
            let (va, vb) = range(v, jv);
            if ub < ua || vb < va {
                continue;
            }
            let area2 = (p[1][u] - p[0][u]) * (p[2][v] - p[0][v]) - (p[1][v] - p[0][v]) * (p[2][u] - p[0][u]);
            if area2.abs() < 1e-300 {
                continue; // Edge-on to this axis: rays never cross it.
            }
            for i in ua as usize..=ub as usize {
                let cu = grid.origin[u] + (i as f64 + 0.5) * grid.h[u] + ju;
                for j in va as usize..=vb as usize {
                    let cv = grid.origin[v] + (j as f64 + 0.5) * grid.h[v] + jv;
                    let edge = |a: [f64; 3], b: [f64; 3]| (b[u] - a[u]) * (cv - a[v]) - (b[v] - a[v]) * (cu - a[u]);
                    let l0 = edge(p[1], p[2]) / area2;
                    let l1 = edge(p[2], p[0]) / area2;
                    let l2 = edge(p[0], p[1]) / area2;
                    if l0 >= 0.0 && l1 >= 0.0 && l2 >= 0.0 {
                        let w = l0 * p[0][axis] + l1 * p[1][axis] + l2 * p[2][axis];
                        columns[i + nu * j].push(w);
                    }
                }
            }
        }
        for i in 0..nu {
            for j in 0..nv {
                let col = &mut columns[i + nu * j];
                if col.is_empty() {
                    continue;
                }
                col.sort_by(f64::total_cmp);
                let mut below = 0usize;
                for k in 0..grid.n[axis] {
                    let w = grid.origin[axis] + (k as f64 + 0.5) * grid.h[axis];
                    while below < col.len() && col[below] < w {
                        below += 1;
                    }
                    if below % 2 == 1 {
                        let mut c = [0usize; 3];
                        c[axis] = k;
                        c[u] = i;
                        c[v] = j;
                        votes[grid.cell_index(c)] += 1;
                    }
                }
            }
        }
    }
    Ok(votes.into_iter().map(|v| v >= 2).collect())
}

/// Elements (active cells) and nodes of the voxel model.
pub(crate) struct Topology {
    /// Cell coordinates of each element.
    pub cells: Vec<[u32; 3]>,
    /// The 8 nodes of each element, in local corner order.
    pub elem_nodes: Vec<[u32; 8]>,
    /// Grid coordinates of each node.
    pub node_grid: Vec<[u32; 3]>,
    /// For each node, the element where it is local corner `a`, or [`NONE`].
    pub node_elems: Vec<[u32; 8]>,
    /// Dense grid-node index to node number, or [`NONE`].
    pub node_lookup: Vec<u32>,
    /// Dense cell index to element number, or [`NONE`].
    pub cell_lookup: Vec<u32>,
}

impl Topology {
    pub fn build(grid: &Grid, active: &[bool]) -> Self {
        let mut cells = Vec::new();
        let mut cell_lookup = vec![NONE; grid.cell_count()];
        for k in 0..grid.n[2] {
            for j in 0..grid.n[1] {
                for i in 0..grid.n[0] {
                    let idx = grid.cell_index([i, j, k]);
                    if active[idx] {
                        cell_lookup[idx] = cells.len() as u32;
                        cells.push([i as u32, j as u32, k as u32]);
                    }
                }
            }
        }
        let mut node_lookup = vec![NONE; grid.node_count()];
        let mut node_grid = Vec::new();
        let mut node_elems: Vec<[u32; 8]> = Vec::new();
        let mut elem_nodes = Vec::with_capacity(cells.len());
        for (e, c) in cells.iter().enumerate() {
            let mut nodes = [0u32; 8];
            for (a, slot) in nodes.iter_mut().enumerate() {
                let g = [c[0] as usize + (a & 1), c[1] as usize + ((a >> 1) & 1), c[2] as usize + ((a >> 2) & 1)];
                let gi = grid.node_index(g);
                if node_lookup[gi] == NONE {
                    node_lookup[gi] = node_grid.len() as u32;
                    node_grid.push([g[0] as u32, g[1] as u32, g[2] as u32]);
                    node_elems.push([NONE; 8]);
                }
                let n = node_lookup[gi];
                node_elems[n as usize][a] = e as u32;
                *slot = n;
            }
            elem_nodes.push(nodes);
        }
        Self { cells, elem_nodes, node_grid, node_elems, node_lookup, cell_lookup }
    }

    pub fn is_boundary(&self, n: usize) -> bool {
        self.node_elems[n].contains(&NONE)
    }

    /// Face-connected components of the elements: a component id per element.
    pub fn components(&self, grid: &Grid) -> (Vec<u32>, usize) {
        let mut comp = vec![NONE; self.cells.len()];
        let mut count = 0usize;
        let mut stack = Vec::new();
        for start in 0..self.cells.len() {
            if comp[start] != NONE {
                continue;
            }
            comp[start] = count as u32;
            stack.push(start);
            while let Some(e) = stack.pop() {
                let c = self.cells[e];
                for d in 0..3 {
                    for step in [-1i64, 1] {
                        let x = c[d] as i64 + step;
                        if x < 0 || x >= grid.n[d] as i64 {
                            continue;
                        }
                        let mut nc = [c[0] as usize, c[1] as usize, c[2] as usize];
                        nc[d] = x as usize;
                        let other = self.cell_lookup[grid.cell_index(nc)];
                        if other != NONE && comp[other as usize] == NONE {
                            comp[other as usize] = count as u32;
                            stack.push(other as usize);
                        }
                    }
                }
            }
            count += 1;
        }
        (comp, count)
    }
}
