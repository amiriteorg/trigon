//! Moving data between the CAD mesh and the voxel model: supports, loads and result sampling.

use std::collections::HashSet;

use crate::voxel::{Grid, NONE, Topology};

pub(crate) fn sub(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

pub(crate) fn dot3(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

pub(crate) fn cross(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}

fn add_scaled(a: [f64; 3], b: [f64; 3], s: f64) -> [f64; 3] {
    [a[0] + b[0] * s, a[1] + b[1] * s, a[2] + b[2] * s]
}

/// Closest point on triangle `abc` to `p` (Ericson, Real-Time Collision Detection, 5.1.5).
fn closest_on_triangle(p: [f64; 3], a: [f64; 3], b: [f64; 3], c: [f64; 3]) -> [f64; 3] {
    let ab = sub(b, a);
    let ac = sub(c, a);
    let ap = sub(p, a);
    let d1 = dot3(ab, ap);
    let d2 = dot3(ac, ap);
    if d1 <= 0.0 && d2 <= 0.0 {
        return a;
    }
    let bp = sub(p, b);
    let d3 = dot3(ab, bp);
    let d4 = dot3(ac, bp);
    if d3 >= 0.0 && d4 <= d3 {
        return b;
    }
    let vc = d1 * d4 - d3 * d2;
    if vc <= 0.0 && d1 >= 0.0 && d3 <= 0.0 {
        return add_scaled(a, ab, d1 / (d1 - d3));
    }
    let cp = sub(p, c);
    let d5 = dot3(ab, cp);
    let d6 = dot3(ac, cp);
    if d6 >= 0.0 && d5 <= d6 {
        return c;
    }
    let vb = d5 * d2 - d1 * d6;
    if vb <= 0.0 && d2 >= 0.0 && d6 <= 0.0 {
        return add_scaled(a, ac, d2 / (d2 - d6));
    }
    let va = d3 * d6 - d5 * d4;
    if va <= 0.0 && (d4 - d3) >= 0.0 && (d5 - d6) >= 0.0 {
        return add_scaled(b, sub(c, b), (d4 - d3) / ((d4 - d3) + (d5 - d6)));
    }
    let denom = 1.0 / (va + vb + vc);
    let v = vb * denom;
    let w = vc * denom;
    add_scaled(add_scaled(a, ab, v), ac, w)
}

fn distance_to_triangle(p: [f64; 3], t: &[[f64; 3]; 3]) -> f64 {
    let q = closest_on_triangle(p, t[0], t[1], t[2]);
    dot3(sub(p, q), sub(p, q)).sqrt()
}

/// Boundary nodes within `tol` of any of the given triangles.
pub(crate) fn nodes_near(tris: &[[[f64; 3]; 3]], grid: &Grid, topo: &Topology, tol: f64) -> HashSet<u32> {
    let mut out = HashSet::new();
    for t in tris {
        let mut lo = [0usize; 3];
        let mut hi = [0usize; 3];
        for d in 0..3 {
            let mn = t.iter().map(|p| p[d]).fold(f64::INFINITY, f64::min) - tol;
            let mx = t.iter().map(|p| p[d]).fold(f64::NEG_INFINITY, f64::max) + tol;
            lo[d] = ((mn - grid.origin[d]) / grid.h[d]).ceil().clamp(0.0, grid.n[d] as f64) as usize;
            hi[d] = ((mx - grid.origin[d]) / grid.h[d]).floor().clamp(0.0, grid.n[d] as f64) as usize;
        }
        for k in lo[2]..=hi[2] {
            for j in lo[1]..=hi[1] {
                for i in lo[0]..=hi[0] {
                    let n = topo.node_lookup[grid.node_index([i, j, k])];
                    if n == NONE || !topo.is_boundary(n as usize) {
                        continue;
                    }
                    let p = grid.node_position([i as u32, j as u32, k as u32]);
                    if distance_to_triangle(p, t) <= tol {
                        out.insert(n);
                    }
                }
            }
        }
    }
    out
}

/// Node weights for a point: trilinear over the active corners of its cell, or the nearest
/// node within a few cells when the cell has none. The weights sum to one (or the list is empty).
pub(crate) fn point_weights(p: [f64; 3], grid: &Grid, topo: &Topology) -> Vec<(u32, f64)> {
    let (c, t) = grid.locate(p);
    let mut out = Vec::with_capacity(8);
    let mut sum = 0.0;
    for a in 0..8 {
        let bit = [a & 1, (a >> 1) & 1, (a >> 2) & 1];
        let g = [c[0] + bit[0], c[1] + bit[1], c[2] + bit[2]];
        let n = topo.node_lookup[grid.node_index(g)];
        if n == NONE {
            continue;
        }
        let mut w = 1.0;
        for d in 0..3 {
            w *= if bit[d] == 1 { t[d] } else { 1.0 - t[d] };
        }
        if w > 0.0 {
            out.push((n, w));
            sum += w;
        }
    }
    if sum > 1e-9 {
        for (_, w) in &mut out {
            *w /= sum;
        }
        return out;
    }
    // No active corner carries weight: take the nearest node in growing shells of cells.
    out.clear();
    for radius in 1..=4i64 {
        let mut best: Option<(u32, f64)> = None;
        for dk in -radius..=radius + 1 {
            for dj in -radius..=radius + 1 {
                for di in -radius..=radius + 1 {
                    let g = [c[0] as i64 + di, c[1] as i64 + dj, c[2] as i64 + dk];
                    if (0..3).any(|d| g[d] < 0 || g[d] > grid.n[d] as i64) {
                        continue;
                    }
                    let gu = [g[0] as usize, g[1] as usize, g[2] as usize];
                    let n = topo.node_lookup[grid.node_index(gu)];
                    if n == NONE {
                        continue;
                    }
                    let q = grid.node_position([gu[0] as u32, gu[1] as u32, gu[2] as u32]);
                    let d2 = dot3(sub(p, q), sub(p, q));
                    if best.is_none_or(|(_, b)| d2 < b) {
                        best = Some((n, d2));
                    }
                }
            }
        }
        if let Some((n, _)) = best {
            out.push((n, 1.0));
            return out;
        }
    }
    out
}

/// Splits a triangle into `m * m` similar sub-triangles no longer than `max_edge` and calls `f`
/// with each one's centroid and area.
pub(crate) fn sample_triangle(t: &[[f64; 3]; 3], max_edge: f64, mut f: impl FnMut([f64; 3], f64)) {
    let edge = |a: [f64; 3], b: [f64; 3]| dot3(sub(a, b), sub(a, b)).sqrt();
    let longest = edge(t[0], t[1]).max(edge(t[1], t[2])).max(edge(t[2], t[0]));
    let m = (longest / max_edge).ceil().clamp(1.0, 512.0) as usize;
    let area = 0.5 * {
        let n = cross(sub(t[1], t[0]), sub(t[2], t[0]));
        dot3(n, n).sqrt()
    };
    let sub_area = area / (m * m) as f64;
    let e1 = sub(t[1], t[0]);
    let e2 = sub(t[2], t[0]);
    let point = |a: f64, b: f64| add_scaled(add_scaled(t[0], e1, a / m as f64), e2, b / m as f64);
    for i in 0..m {
        for j in 0..m - i {
            // Upward sub-triangle (i, j), (i+1, j), (i, j+1).
            let (fi, fj) = (i as f64, j as f64);
            f(point(fi + 1.0 / 3.0, fj + 1.0 / 3.0), sub_area);
            if i + j + 1 < m {
                // Downward sub-triangle (i+1, j), (i, j+1), (i+1, j+1).
                f(point(fi + 2.0 / 3.0, fj + 2.0 / 3.0), sub_area);
            }
        }
    }
}
