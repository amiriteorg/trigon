//! The part: a closed triangle mesh, checked, turned into cells, and measured.

use std::collections::HashMap;

use serde::{Deserialize, Serialize};

use crate::FlowError;

/// A closed, watertight triangle mesh in millimetres. Vertices may be shared between triangles or
/// repeated per face: the mesh is welded by position before it is checked.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Mesh {
    /// Vertex positions, mm.
    pub positions: Vec<[f64; 3]>,
    /// Triangles as indices into `positions`, counter-clockwise seen from outside (either winding
    /// is accepted; the outside is found from the signed volume).
    pub triangles: Vec<[u32; 3]>,
}

/// A mesh that passed the checks, with what the solver needs from it.
pub(crate) struct Checked {
    /// The welded vertex each input vertex maps to.
    pub weld: Vec<usize>,
    /// Outward unit normal per welded vertex (area-weighted).
    pub normals: Vec<[f64; 3]>,
}

fn sub(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn cross(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}

fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

impl Mesh {
    /// The axis-aligned bounds, mm (None for no vertices).
    pub fn bounds(&self) -> Option<([f64; 3], [f64; 3])> {
        let first = *self.positions.first()?;
        let mut lo = first;
        let mut hi = first;
        for p in &self.positions {
            for d in 0..3 {
                lo[d] = lo[d].min(p[d]);
                hi[d] = hi[d].max(p[d]);
            }
        }
        Some((lo, hi))
    }

    /// Checks the mesh is usable: not empty, finite, indices in range, not flat, and closed (every
    /// edge, after welding, shared by exactly two triangles).
    pub(crate) fn check(&self) -> Result<Checked, FlowError> {
        if self.positions.is_empty() || self.triangles.is_empty() {
            return Err(FlowError::EmptyMesh);
        }
        if let Some(i) = self.positions.iter().position(|p| p.iter().any(|v| !v.is_finite())) {
            return Err(FlowError::NonFiniteVertex(i));
        }
        let count = self.positions.len();
        if let Some(t) = self.triangles.iter().position(|t| t.iter().any(|&i| i as usize >= count)) {
            return Err(FlowError::IndexOutOfRange(t));
        }
        let (lo, hi) = self.bounds().ok_or(FlowError::EmptyMesh)?;
        let diag = dot(sub(hi, lo), sub(hi, lo)).sqrt();
        if diag.is_nan() || diag <= 0.0 {
            return Err(FlowError::DegenerateMesh);
        }
        // Weld by position, quantized well below any feature a lattice can see.
        let quantum = diag * 1e-9;
        let mut ids: HashMap<[i64; 3], usize> = HashMap::new();
        let mut weld = Vec::with_capacity(count);
        let mut welded: Vec<[f64; 3]> = Vec::new();
        for p in &self.positions {
            let key = [(p[0] / quantum).round() as i64, (p[1] / quantum).round() as i64, (p[2] / quantum).round() as i64];
            let next = welded.len();
            let id = *ids.entry(key).or_insert(next);
            if id == next {
                welded.push(*p);
            }
            weld.push(id);
        }
        let mut edges: HashMap<(usize, usize), u32> = HashMap::new();
        let mut volume = 0.0;
        let mut normals = vec![[0.0f64; 3]; welded.len()];
        for t in &self.triangles {
            let v = [weld[t[0] as usize], weld[t[1] as usize], weld[t[2] as usize]];
            if v[0] == v[1] || v[1] == v[2] || v[0] == v[2] {
                // A sliver collapsed by welding: no area, no edges to close.
                continue;
            }
            for e in 0..3 {
                let (a, b) = (v[e], v[(e + 1) % 3]);
                *edges.entry((a.min(b), a.max(b))).or_insert(0) += 1;
            }
            let p = [welded[v[0]], welded[v[1]], welded[v[2]]];
            let n = cross(sub(p[1], p[0]), sub(p[2], p[0]));
            volume += dot(p[0], cross(p[1], p[2])) / 6.0;
            for &vi in &v {
                for d in 0..3 {
                    normals[vi][d] += n[d];
                }
            }
        }
        let open = edges.values().filter(|&&n| n != 2).count();
        if open > 0 {
            return Err(FlowError::NotWatertight(open));
        }
        if volume.is_nan() || volume.abs() <= diag.powi(3) * 1e-12 {
            return Err(FlowError::DegenerateMesh);
        }
        let outward = volume.signum();
        for n in &mut normals {
            let len = dot(*n, *n).sqrt();
            if len > 0.0 {
                for v in n.iter_mut() {
                    *v *= outward / len;
                }
            }
        }
        Ok(Checked { weld, normals })
    }
}

/// Marks the cells whose centres are inside the closed mesh. `points` are the vertices in lattice
/// coordinates (cell `i` centred at `i`). Rays along x through each (y, z) cell centre, crossing
/// parity. Returns the mask (`x + nx (y + ny z)`) or the number of rays that crossed an odd
/// number of times (an open or self-intersecting mesh).
pub(crate) fn voxelize(points: &[[f64; 3]], triangles: &[[u32; 3]], dims: [usize; 3]) -> Result<Vec<bool>, usize> {
    let [nx, ny, nz] = dims;
    // Offsets off the lattice so a ray never runs exactly through a vertex or along an edge.
    const EY: f64 = 1.234_567e-7;
    const EZ: f64 = 7.654_321e-8;
    let mut columns: Vec<Vec<f64>> = vec![Vec::new(); ny * nz];
    for t in triangles {
        let (Some(a), Some(b), Some(c)) = (points.get(t[0] as usize), points.get(t[1] as usize), points.get(t[2] as usize)) else {
            continue;
        };
        let det = (b[1] - a[1]) * (c[2] - a[2]) - (c[1] - a[1]) * (b[2] - a[2]);
        if det == 0.0 {
            continue;
        }
        let ylo = a[1].min(b[1]).min(c[1]);
        let yhi = a[1].max(b[1]).max(c[1]);
        let zlo = a[2].min(b[2]).min(c[2]);
        let zhi = a[2].max(b[2]).max(c[2]);
        let j0 = (ylo - EY).ceil().max(0.0) as usize;
        let j1 = ((yhi - EY).floor()).min(ny as f64 - 1.0);
        let k0 = (zlo - EZ).ceil().max(0.0) as usize;
        let k1 = ((zhi - EZ).floor()).min(nz as f64 - 1.0);
        if j1 < 0.0 || k1 < 0.0 {
            continue;
        }
        for k in k0..=k1 as usize {
            for j in j0..=j1 as usize {
                let y = j as f64 + EY;
                let z = k as f64 + EZ;
                // Barycentric coordinates in the (y, z) projection.
                let l1 = ((y - a[1]) * (c[2] - a[2]) - (c[1] - a[1]) * (z - a[2])) / det;
                let l2 = ((b[1] - a[1]) * (z - a[2]) - (y - a[1]) * (b[2] - a[2])) / det;
                let l0 = 1.0 - l1 - l2;
                if l0 < 0.0 || l1 < 0.0 || l2 < 0.0 {
                    continue;
                }
                let x = l0 * a[0] + l1 * b[0] + l2 * c[0];
                columns[j + ny * k].push(x);
            }
        }
    }
    let mut solid = vec![false; nx * ny * nz];
    let mut odd = 0;
    for (col, xs) in columns.iter_mut().enumerate() {
        if xs.len() % 2 == 1 {
            odd += 1;
            continue;
        }
        xs.sort_by(f64::total_cmp);
        for pair in xs.as_chunks::<2>().0 {
            let i0 = pair[0].ceil().max(0.0) as usize;
            let i1 = pair[1].floor().min(nx as f64 - 1.0);
            if i1 < 0.0 {
                continue;
            }
            for i in i0..=i1 as usize {
                solid[i + nx * col] = true;
            }
        }
    }
    if odd > 0 { Err(odd) } else { Ok(solid) }
}

/// The area of the shadow the points' triangles cast along x, onto the (y, z) plane, in the
/// points' units squared. Rasterized at `pixels` across the larger extent.
pub(crate) fn frontal_area(points: &[[f64; 3]], triangles: &[[u32; 3]], pixels: usize) -> f64 {
    let mut lo = [f64::INFINITY; 2];
    let mut hi = [f64::NEG_INFINITY; 2];
    for p in points {
        lo[0] = lo[0].min(p[1]);
        lo[1] = lo[1].min(p[2]);
        hi[0] = hi[0].max(p[1]);
        hi[1] = hi[1].max(p[2]);
    }
    let extent = (hi[0] - lo[0]).max(hi[1] - lo[1]);
    if extent.is_nan() || extent <= 0.0 || pixels == 0 {
        return 0.0;
    }
    let h = extent / pixels as f64;
    let w = ((hi[0] - lo[0]) / h).ceil() as usize + 1;
    let v = ((hi[1] - lo[1]) / h).ceil() as usize + 1;
    let mut covered = vec![false; w * v];
    for t in triangles {
        let (Some(a), Some(b), Some(c)) = (points.get(t[0] as usize), points.get(t[1] as usize), points.get(t[2] as usize)) else {
            continue;
        };
        let pa = [(a[1] - lo[0]) / h, (a[2] - lo[1]) / h];
        let pb = [(b[1] - lo[0]) / h, (b[2] - lo[1]) / h];
        let pc = [(c[1] - lo[0]) / h, (c[2] - lo[1]) / h];
        let det = (pb[0] - pa[0]) * (pc[1] - pa[1]) - (pc[0] - pa[0]) * (pb[1] - pa[1]);
        if det == 0.0 {
            continue;
        }
        let x0 = (pa[0].min(pb[0]).min(pc[0]) - 0.5).ceil().max(0.0) as usize;
        let x1 = ((pa[0].max(pb[0]).max(pc[0]) - 0.5).floor().max(0.0) as usize).min(w - 1);
        let y0 = (pa[1].min(pb[1]).min(pc[1]) - 0.5).ceil().max(0.0) as usize;
        let y1 = ((pa[1].max(pb[1]).max(pc[1]) - 0.5).floor().max(0.0) as usize).min(v - 1);
        for yy in y0..=y1 {
            for xx in x0..=x1 {
                let px = xx as f64 + 0.5;
                let py = yy as f64 + 0.5;
                let l1 = ((px - pa[0]) * (pc[1] - pa[1]) - (pc[0] - pa[0]) * (py - pa[1])) / det;
                let l2 = ((pb[0] - pa[0]) * (py - pa[1]) - (px - pa[0]) * (pb[1] - pa[1])) / det;
                if l1 >= 0.0 && l2 >= 0.0 && l1 + l2 <= 1.0 {
                    covered[xx + w * yy] = true;
                }
            }
        }
    }
    covered.iter().filter(|&&c| c).count() as f64 * h * h
}

/// Where the surface cuts each link: for link `(cell, i)` (from the fluid cell's centre towards
/// `cell - c_i`, a solid cell), the fraction of the link at the first crossing with a triangle, or
/// None when no triangle crosses it (the voxelization and the surface disagree by a hair). `points`
/// are in lattice coordinates.
pub(crate) fn wall_fractions(points: &[[f64; 3]], triangles: &[[u32; 3]], dims: [usize; 3], links: &[(usize, usize)]) -> Vec<Option<f64>> {
    use crate::lbm::C;
    const BIN: f64 = 4.0;
    let [nx, ny, nz] = dims;
    let bins = [0, 1, 2].map(|d| ((dims[d] as f64) / BIN).ceil().max(1.0) as usize);
    let bin_of = |v: f64, d: usize| ((v / BIN).floor().max(0.0) as usize).min(bins[d] - 1);
    let mut grid: Vec<Vec<u32>> = vec![Vec::new(); bins[0] * bins[1] * bins[2]];
    for (t, tri) in triangles.iter().enumerate() {
        let (Some(a), Some(b), Some(c)) = (points.get(tri[0] as usize), points.get(tri[1] as usize), points.get(tri[2] as usize)) else {
            continue;
        };
        // Any link the triangle crosses starts within one cell of it on every axis.
        let lo = [0, 1, 2].map(|d| bin_of(a[d].min(b[d]).min(c[d]) - 1.01, d));
        let hi = [0, 1, 2].map(|d| bin_of(a[d].max(b[d]).max(c[d]) + 1.01, d));
        for z in lo[2]..=hi[2] {
            for y in lo[1]..=hi[1] {
                for x in lo[0]..=hi[0] {
                    grid[x + bins[0] * (y + bins[1] * z)].push(t as u32);
                }
            }
        }
    }
    links
        .iter()
        .map(|&(cell, i)| {
            let p = [(cell % nx) as f64, ((cell / nx) % ny) as f64, (cell / (nx * ny)) as f64];
            if cell >= nx * ny * nz {
                return None;
            }
            let dir = [-f64::from(C[i][0]), -f64::from(C[i][1]), -f64::from(C[i][2])];
            let bin = bin_of(p[0], 0) + bins[0] * (bin_of(p[1], 1) + bins[1] * bin_of(p[2], 2));
            let mut best: Option<f64> = None;
            for &t in grid.get(bin)? {
                let tri = triangles[t as usize];
                let (a, b, c) = (points[tri[0] as usize], points[tri[1] as usize], points[tri[2] as usize]);
                if let Some(s) = segment_hits(p, dir, a, b, c)
                    && best.is_none_or(|q| s < q)
                {
                    best = Some(s);
                }
            }
            best
        })
        .collect()
}

/// Moller-Trumbore: the parameter in [0, 1] where `p + s dir` meets triangle abc.
fn segment_hits(p: [f64; 3], dir: [f64; 3], a: [f64; 3], b: [f64; 3], c: [f64; 3]) -> Option<f64> {
    let e1 = sub(b, a);
    let e2 = sub(c, a);
    let h = cross(dir, e2);
    let det = dot(e1, h);
    if det.abs() < 1e-14 {
        return None;
    }
    let inv = 1.0 / det;
    let s = sub(p, a);
    let u = inv * dot(s, h);
    if !(-1e-9..=1.0 + 1e-9).contains(&u) {
        return None;
    }
    let q = cross(s, e1);
    let v = inv * dot(dir, q);
    if v < -1e-9 || u + v > 1.0 + 1e-9 {
        return None;
    }
    let t = inv * dot(e2, q);
    (0.0..=1.0).contains(&t).then_some(t)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cube() -> Mesh {
        let positions = vec![
            [0.0, 0.0, 0.0],
            [1.0, 0.0, 0.0],
            [1.0, 1.0, 0.0],
            [0.0, 1.0, 0.0],
            [0.0, 0.0, 1.0],
            [1.0, 0.0, 1.0],
            [1.0, 1.0, 1.0],
            [0.0, 1.0, 1.0],
        ];
        let triangles =
            vec![[0, 2, 1], [0, 3, 2], [4, 5, 6], [4, 6, 7], [0, 1, 5], [0, 5, 4], [1, 2, 6], [1, 6, 5], [2, 3, 7], [2, 7, 6], [3, 0, 4], [3, 4, 7]];
        Mesh { positions, triangles }
    }

    #[test]
    fn a_cube_is_closed_and_fills_its_cells() -> Result<(), String> {
        let m = cube();
        m.check().map_err(|e| format!("{e}"))?;
        // Scale the cube to span cells 2..=7 of a 10^3 lattice (centres at integers).
        let pts: Vec<[f64; 3]> = m.positions.iter().map(|p| [1.5 + 6.0 * p[0], 1.5 + 6.0 * p[1], 1.5 + 6.0 * p[2]]).collect();
        let solid = voxelize(&pts, &m.triangles, [10, 10, 10]).map_err(|n| format!("{n} odd rays"))?;
        let count = solid.iter().filter(|&&s| s).count();
        if count != 216 {
            return Err(format!("{count} solid cells, expected 6^3"));
        }
        let area = frontal_area(&pts, &m.triangles, 256);
        if (area - 36.0).abs() > 0.5 {
            return Err(format!("frontal area {area}"));
        }
        Ok(())
    }

    #[test]
    fn an_open_box_is_refused() -> Result<(), String> {
        let mut m = cube();
        m.triangles.pop();
        match m.check() {
            Err(FlowError::NotWatertight(n)) if n > 0 => Ok(()),
            Err(e) => Err(format!("wrong error {e}")),
            Ok(_) => Err("an open box passed".into()),
        }
    }
}
