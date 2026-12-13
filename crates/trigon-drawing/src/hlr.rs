//! Projection and hidden-line removal for one view.

use crate::DrawingError;
use crate::geom::{PointIndex, Rect, V2, cross2, dot2, dot3, len2, sub2, subtract_intervals, union_intervals};
use crate::mesh::{EdgeClass, EdgeOptions, Mesh, Model};
use crate::view::ViewKind;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

/// A straight line on a view (model units, view coordinates: x right, y up).
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Segment2 {
    /// Start.
    pub a: [f64; 2],
    /// End.
    pub b: [f64; 2],
}

impl Segment2 {
    /// Length.
    pub fn length(&self) -> f64 {
        len2(sub2(self.b, self.a))
    }
}

/// A full circle on a view (model units).
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Circle2 {
    /// Centre.
    pub center: [f64; 2],
    /// Radius.
    pub radius: f64,
}

/// One view of the part, with hidden lines removed, in model units.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ViewProjection {
    /// Which view.
    pub view: ViewKind,
    /// Visible lines (merged: collinear touching pieces are one segment).
    pub visible: Vec<Segment2>,
    /// Hidden lines, minus anything a visible line covers.
    pub hidden: Vec<Segment2>,
    /// Visible circles recognised from closed polygon loops.
    pub visible_circles: Vec<Circle2>,
    /// Hidden circles.
    pub hidden_circles: Vec<Circle2>,
    /// Bounds of the projected part.
    pub bounds: Rect,
    /// A section view's cut face, as its outline; empty for an uncut view.
    #[serde(default)]
    pub cut: Vec<Segment2>,
}

/// Projects the bodies for one view and removes hidden lines.
pub fn project_view(bodies: &[Mesh], view: ViewKind, opts: &EdgeOptions) -> Result<ViewProjection, DrawingError> {
    let model = Model::build(bodies, opts)?;
    Ok(project(&model, view))
}

/// A triangle prepared as an occluder: screen corners counter-clockwise, its depth plane.
struct Occluder {
    p: [V2; 3],
    /// depth(P) = d0 + g · (P − p0)
    d0: f64,
    g: V2,
    v: [u32; 3],
    lo: V2,
    hi: V2,
}

/// A uniform grid over the screen holding the occluders that touch each cell.
struct Grid {
    origin: V2,
    cell: V2,
    n: usize,
    cells: Vec<Vec<u32>>,
}

impl Grid {
    fn cell_range(&self, lo: V2, hi: V2) -> (usize, usize, usize, usize) {
        let ix = |x: f64, k: usize| (((x - self.origin[k]) / self.cell[k]).floor().max(0.0) as usize).min(self.n - 1);
        (ix(lo[0], 0), ix(hi[0], 0), ix(lo[1], 1), ix(hi[1], 1))
    }
}

pub(crate) fn project(model: &Model, view: ViewKind) -> ViewProjection {
    project_cut(model, view, &[])
}

/// As [`project`], for a model cut by a plane square to the view whose cut face has the
/// outline `cut`: what lies behind the face is not drawn, and a section shows no hidden lines.
pub(crate) fn project_cut(model: &Model, view: ViewKind, cut: &[Segment2]) -> ViewProjection {
    let (r, u, w) = view.basis();
    let screen: Vec<V2> = model.verts.iter().map(|&p| [dot3(p, r), dot3(p, u)]).collect();
    let depth: Vec<f64> = model.verts.iter().map(|&p| dot3(p, w)).collect();
    let mut bounds = Rect::empty();
    for &p in &screen {
        bounds.include(p);
    }
    let diag = model.diag;
    let eps_in = diag * 1e-9; // a point this close outside a triangle still counts as inside
    let eps_depth = diag * 1e-7; // an occluder must be this much nearer
    let min_len = diag * 1e-5; // shorter pieces are dropped
    let at = |i: u32| screen.get(i as usize).copied().unwrap_or([0.0; 2]);
    let z = |i: u32| depth.get(i as usize).copied().unwrap_or(0.0);

    // Occluders: every triangle that is not edge-on. One within 1e-4 (0.006°) of edge-on —
    // a wall seen along itself — covers next to nothing, and its depth plane, fitted to a
    // projected sliver, is noise that would hide the edges beside it (an unwelded hole rim).
    let mut occ: Vec<Occluder> = Vec::with_capacity(model.tris.len());
    for t in &model.tris {
        if dot3(t.normal, w).abs() < 1e-4 {
            continue;
        }
        let mut v = t.v;
        let mut p = v.map(at);
        let mut a2 = cross2(sub2(p[1], p[0]), sub2(p[2], p[0]));
        if a2.abs() <= diag * diag * 1e-12 {
            continue;
        }
        if a2 < 0.0 {
            v.swap(1, 2);
            p.swap(1, 2);
            a2 = -a2;
        }
        let (e1, e2) = (sub2(p[1], p[0]), sub2(p[2], p[0]));
        let (dd1, dd2) = (z(v[1]) - z(v[0]), z(v[2]) - z(v[0]));
        let g = [(dd1 * e2[1] - dd2 * e1[1]) / a2, (e1[0] * dd2 - e2[0] * dd1) / a2];
        let lo = [p[0][0].min(p[1][0]).min(p[2][0]), p[0][1].min(p[1][1]).min(p[2][1])];
        let hi = [p[0][0].max(p[1][0]).max(p[2][0]), p[0][1].max(p[1][1]).max(p[2][1])];
        occ.push(Occluder { p, d0: z(v[0]), g, v, lo, hi });
    }
    let n = ((occ.len() as f64).sqrt().ceil() as usize).clamp(1, 512);
    let span = [bounds.width().max(diag * 1e-6), bounds.height().max(diag * 1e-6)];
    let mut grid = Grid { origin: bounds.min, cell: [span[0] / n as f64, span[1] / n as f64], n, cells: vec![Vec::new(); n * n] };
    for (i, o) in occ.iter().enumerate() {
        let (x0, x1, y0, y1) = grid.cell_range(o.lo, o.hi);
        for y in y0..=y1 {
            for x in x0..=x1 {
                if let Some(c) = grid.cells.get_mut(y * n + x) {
                    c.push(i as u32);
                }
            }
        }
    }

    // Which way each triangle faces: +1 toward the viewer, −1 away, 0 edge-on.
    let facing: Vec<i8> = model
        .tris
        .iter()
        .map(|t| {
            let d = dot3(t.normal, w);
            if d > 1e-9 {
                1
            } else if d < -1e-9 {
                -1
            } else {
                0
            }
        })
        .collect();
    let face_of = |t: u32| facing.get(t as usize).copied().unwrap_or(0);

    let mut pieces: Vec<(Segment2, bool)> = Vec::new();
    let mut stamp: Vec<u32> = vec![u32::MAX; occ.len()];
    for (ei, e) in model.edges.iter().enumerate() {
        if let EdgeClass::Smooth { t0, t1 } = e.class
            && face_of(t0) == face_of(t1)
        {
            continue;
        }
        let (a, b) = (at(e.a), at(e.b));
        if len2(sub2(b, a)) < min_len {
            continue;
        }
        let (za, zb) = (z(e.a), z(e.b));
        let lo = [a[0].min(b[0]), a[1].min(b[1])];
        let hi = [a[0].max(b[0]), a[1].max(b[1])];
        let (x0, x1, y0, y1) = grid.cell_range(lo, hi);
        let mut hidden: Vec<(f64, f64)> = Vec::new();
        for y in y0..=y1 {
            for x in x0..=x1 {
                let Some(cell) = grid.cells.get(y * n + x) else { continue };
                for &oi in cell {
                    let Some(slot) = stamp.get_mut(oi as usize) else { continue };
                    if *slot == ei as u32 {
                        continue;
                    }
                    *slot = ei as u32;
                    let Some(o) = occ.get(oi as usize) else { continue };
                    // The edge's own triangles cannot hide it.
                    if o.v.contains(&e.a) && o.v.contains(&e.b) {
                        continue;
                    }
                    if o.hi[0] < lo[0] - eps_in || o.lo[0] > hi[0] + eps_in || o.hi[1] < lo[1] - eps_in || o.lo[1] > hi[1] + eps_in {
                        continue;
                    }
                    if let Some(iv) = occluded(o, a, b, za, zb, eps_in, eps_depth) {
                        hidden.push(iv);
                    }
                }
            }
        }
        // Visible or hidden slivers shorter than `min_len` are tolerance noise at the ends of
        // occluders: close them up.
        let tau = min_len / len2(sub2(b, a));
        let hidden: Vec<(f64, f64)> = union_intervals(hidden, tau)
            .into_iter()
            .map(|(s, t)| (if s < tau { 0.0 } else { s }, if t > 1.0 - tau { 1.0 } else { t }))
            .filter(|(s, t)| t - s >= tau)
            .collect();
        let visible = subtract_intervals(&[(0.0, 1.0)], &hidden);
        let point = |t: f64| [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t];
        for (s, t) in hidden {
            pieces.push((Segment2 { a: point(s), b: point(t) }, false));
        }
        for (s, t) in visible {
            pieces.push((Segment2 { a: point(s), b: point(t) }, true));
        }
    }

    let (mut visible, mut hidden) = merge_collinear(pieces, diag);
    if !cut.is_empty() {
        visible = crate::section::not_behind(visible, cut, diag * 1e-6);
        hidden.clear();
    }
    let (visible, visible_circles) = find_circles(visible, diag);
    let (hidden, hidden_circles) = find_circles(hidden, diag);
    ViewProjection { view, visible, hidden, visible_circles, hidden_circles, bounds, cut: cut.to_vec() }
}

/// The parameter interval of segment a→b (depths za→zb) hidden by `o`, if any.
fn occluded(o: &Occluder, a: V2, b: V2, za: f64, zb: f64, eps_in: f64, eps_depth: f64) -> Option<(f64, f64)> {
    let mut lo = 0.0f64;
    let mut hi = 1.0f64;
    // Keep t where f(t) = fa + t (fb − fa) ≥ 0.
    let mut clip = |fa: f64, fb: f64| -> bool {
        if fa >= 0.0 && fb >= 0.0 {
            return true;
        }
        if fa < 0.0 && fb < 0.0 {
            return false;
        }
        let t = fa / (fa - fb);
        if fa < 0.0 {
            lo = lo.max(t)
        } else {
            hi = hi.min(t)
        }
        lo < hi
    };
    for k in 0..3 {
        let (p, q) = (o.p[k], o.p[(k + 1) % 3]);
        let edge = sub2(q, p);
        let l = len2(edge);
        let side = |x: V2| cross2(edge, sub2(x, p)) / l + eps_in;
        if !clip(side(a), side(b)) {
            return None;
        }
    }
    let nearer = |x: V2, zx: f64| o.d0 + dot2(o.g, sub2(x, o.p[0])) - zx - eps_depth;
    if !clip(nearer(a, za), nearer(b, zb)) {
        return None;
    }
    (hi - lo > 1e-12).then_some((lo, hi))
}

/// Groups pieces by supporting line, merges each group, lets visible lines cover hidden ones.
fn merge_collinear(pieces: Vec<(Segment2, bool)>, diag: f64) -> (Vec<Segment2>, Vec<Segment2>) {
    let min_len = diag * 1e-5;
    let tol_angle = 1e-7;
    let tol_offset = diag * 1e-7;
    let pi = std::f64::consts::PI;
    // Direction angle in [−tol, π − tol).
    let mut items: Vec<(f64, Segment2, bool)> = pieces
        .into_iter()
        .filter(|(s, _)| s.length() >= min_len)
        .map(|(s, vis)| {
            let d = sub2(s.b, s.a);
            let mut ang = d[1].atan2(d[0]);
            if ang < 0.0 {
                ang += pi;
            }
            if ang >= pi - tol_angle {
                ang -= pi;
            }
            (ang, s, vis)
        })
        .collect();
    items.sort_by(|x, y| x.0.total_cmp(&y.0));

    let mut visible_out = Vec::new();
    let mut hidden_out = Vec::new();
    let mut start = 0;
    while start < items.len() {
        let mut end = start + 1;
        while end < items.len() && items[end].0 - items[end - 1].0 <= tol_angle {
            end += 1;
        }
        let group = &items[start..end];
        let mean = group.iter().map(|g| g.0).sum::<f64>() / group.len() as f64;
        let d = [mean.cos(), mean.sin()];
        let nrm = [-d[1], d[0]];
        let mut by_offset: Vec<(f64, f64, f64, bool)> = group
            .iter()
            .map(|(_, s, vis)| {
                let mid = [(s.a[0] + s.b[0]) * 0.5, (s.a[1] + s.b[1]) * 0.5];
                let (ta, tb) = (dot2(s.a, d), dot2(s.b, d));
                (dot2(mid, nrm), ta.min(tb), ta.max(tb), *vis)
            })
            .collect();
        by_offset.sort_by(|x, y| x.0.total_cmp(&y.0));
        let mut s0 = 0;
        while s0 < by_offset.len() {
            let mut s1 = s0 + 1;
            while s1 < by_offset.len() && by_offset[s1].0 - by_offset[s1 - 1].0 <= tol_offset {
                s1 += 1;
            }
            let line = &by_offset[s0..s1];
            let off = line.iter().map(|l| l.0).sum::<f64>() / line.len() as f64;
            let vis = union_intervals(line.iter().filter(|l| l.3).map(|l| (l.1, l.2)).collect(), min_len);
            let hid = union_intervals(line.iter().filter(|l| !l.3).map(|l| (l.1, l.2)).collect(), min_len);
            let hid = subtract_intervals(&hid, &vis);
            let to_seg = |(t0, t1): (f64, f64)| Segment2 {
                a: [d[0] * t0 + nrm[0] * off, d[1] * t0 + nrm[1] * off],
                b: [d[0] * t1 + nrm[0] * off, d[1] * t1 + nrm[1] * off],
            };
            visible_out.extend(vis.into_iter().filter(|(a, b)| b - a >= min_len).map(to_seg));
            hidden_out.extend(hid.into_iter().filter(|(a, b)| b - a >= min_len).map(to_seg));
            s0 = s1;
        }
        start = end;
    }
    (visible_out, hidden_out)
}

/// Replaces closed loops of segments whose corners lie on one circle by that circle.
fn find_circles(segs: Vec<Segment2>, diag: f64) -> (Vec<Segment2>, Vec<Circle2>) {
    let mut index = PointIndex::<2>::new(diag * 1e-5);
    let ends: Vec<(u32, u32)> = segs.iter().map(|s| (index.insert(s.a), index.insert(s.b))).collect();
    let points = index.points;
    let mut adj: HashMap<u32, Vec<usize>> = HashMap::new();
    for (si, &(a, b)) in ends.iter().enumerate() {
        adj.entry(a).or_default().push(si);
        adj.entry(b).or_default().push(si);
    }
    let mut seen = vec![false; segs.len()];
    let mut used = vec![false; segs.len()];
    let mut circles = Vec::new();
    for first in 0..segs.len() {
        if seen.get(first).copied().unwrap_or(true) {
            continue;
        }
        // Walk the loop through degree-2 points.
        let Some(&(start, mut cur)) = ends.get(first) else { continue };
        let mut loop_pts = vec![start];
        let mut loop_segs = vec![first];
        if let Some(s) = seen.get_mut(first) {
            *s = true;
        }
        let mut prev_seg = first;
        let mut closed = false;
        let mut simple = adj.get(&start).is_some_and(|v| v.len() == 2);
        while loop_segs.len() <= segs.len() {
            if cur == start {
                closed = true;
                break;
            }
            let Some(next) = adj.get(&cur) else { break };
            if next.len() != 2 {
                simple = false;
                break;
            }
            loop_pts.push(cur);
            let Some(&ns) = next.iter().find(|&&s| s != prev_seg) else { break };
            if let Some(s) = seen.get_mut(ns) {
                *s = true;
            }
            loop_segs.push(ns);
            let Some(&(x, y)) = ends.get(ns) else { break };
            cur = if x == cur { y } else { x };
            prev_seg = ns;
        }
        if !(closed && simple && loop_pts.len() >= 12) {
            continue;
        }
        let pts: Vec<V2> = loop_pts.iter().filter_map(|&i| points.get(i as usize).copied()).collect();
        if let Some(c) = fit_circle(&pts, diag, 1e-3) {
            circles.push(c);
            for s in loop_segs {
                if let Some(u) = used.get_mut(s) {
                    *u = true;
                }
            }
        }
    }
    // What is left that still lies wholly on one circle is one too, however its rim was split:
    // two polylines of one rim meeting at slightly different points leave Ts and slivers that
    // no single loop walks round. Pieces with anything off the circle stay lines.
    let mut piece: Vec<usize> = (0..segs.len()).collect();
    fn root(piece: &mut [usize], mut i: usize) -> usize {
        while let Some(&p) = piece.get(i) {
            if p == i {
                break;
            }
            let grand = piece.get(p).copied().unwrap_or(p);
            if let Some(slot) = piece.get_mut(i) {
                *slot = grand;
            }
            i = p;
        }
        i
    }
    let mut by_point: HashMap<u32, usize> = HashMap::new();
    for (si, &(a, b)) in ends.iter().enumerate() {
        if used.get(si).copied().unwrap_or(true) {
            continue;
        }
        for p in [a, b] {
            match by_point.get(&p) {
                Some(&other) => {
                    let (x, y) = (root(&mut piece, si), root(&mut piece, other));
                    if let Some(slot) = piece.get_mut(x) {
                        *slot = y;
                    }
                }
                None => {
                    by_point.insert(p, si);
                }
            }
        }
    }
    let mut pieces: HashMap<usize, Vec<usize>> = HashMap::new();
    for si in 0..segs.len() {
        if !used.get(si).copied().unwrap_or(true) {
            pieces.entry(root(&mut piece, si)).or_default().push(si);
        }
    }
    for members in pieces.values() {
        let mut ids: Vec<u32> = members.iter().filter_map(|&si| ends.get(si)).flat_map(|&(a, b)| [a, b]).collect();
        ids.sort_unstable();
        ids.dedup();
        if ids.len() < 12 {
            continue;
        }
        let mut pts: Vec<V2> = ids.iter().filter_map(|&i| points.get(i as usize).copied()).collect();
        let n = pts.len() as f64;
        let mid = pts.iter().fold([0.0, 0.0], |acc, p| [acc[0] + p[0] / n, acc[1] + p[1] / n]);
        pts.sort_by(|p, q| (p[1] - mid[1]).atan2(p[0] - mid[0]).total_cmp(&(q[1] - mid[1]).atan2(q[0] - mid[0])));
        // Points from two tessellations of one rim: within a hundredth of the radius.
        if let Some(c) = fit_circle(&pts, diag, 1e-2) {
            circles.push(c);
            for &si in members {
                if let Some(u) = used.get_mut(si) {
                    *u = true;
                }
            }
        }
    }
    let rest = segs.into_iter().zip(used).filter(|(_, u)| !u).map(|(s, _)| s).collect();
    (rest, circles)
}

/// A least-squares circle through the loop's points, if they really lie on one and go once
/// round it in small steps.
fn fit_circle(pts: &[V2], diag: f64, rel_tol: f64) -> Option<Circle2> {
    let n = pts.len() as f64;
    let c = pts.iter().fold([0.0, 0.0], |acc, p| [acc[0] + p[0] / n, acc[1] + p[1] / n]);
    // Kåsa fit on centred points: x² + y² + D x + E y + F = 0.
    let (mut sxx, mut sxy, mut syy, mut sx, mut sy, mut sxz, mut syz, mut sz) = (0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0);
    for p in pts {
        let (x, y) = (p[0] - c[0], p[1] - c[1]);
        let zz = x * x + y * y;
        sxx += x * x;
        sxy += x * y;
        syy += y * y;
        sx += x;
        sy += y;
        sxz += x * zz;
        syz += y * zz;
        sz += zz;
    }
    // [sxx sxy sx; sxy syy sy; sx sy n] [D E F]ᵀ = −[sxz syz sz]ᵀ
    let m = [[sxx, sxy, sx], [sxy, syy, sy], [sx, sy, n]];
    let rhs = [-sxz, -syz, -sz];
    let det3 = |m: [[f64; 3]; 3]| {
        m[0][0] * (m[1][1] * m[2][2] - m[1][2] * m[2][1]) - m[0][1] * (m[1][0] * m[2][2] - m[1][2] * m[2][0])
            + m[0][2] * (m[1][0] * m[2][1] - m[1][1] * m[2][0])
    };
    let det = det3(m);
    if det.abs() < 1e-30 {
        return None;
    }
    let solve = |col: usize| {
        let mut mm = m;
        for (row, r) in mm.iter_mut().enumerate() {
            r[col] = rhs[row];
        }
        det3(mm) / det
    };
    let (dd, ee, ff) = (solve(0), solve(1), solve(2));
    let center_local = [-dd / 2.0, -ee / 2.0];
    let r2 = center_local[0] * center_local[0] + center_local[1] * center_local[1] - ff;
    if r2.is_nan() || r2 <= 0.0 {
        return None;
    }
    let radius = r2.sqrt();
    let center = [center_local[0] + c[0], center_local[1] + c[1]];
    let tol = radius * rel_tol + diag * 1e-7;
    if pts.iter().any(|p| (len2(sub2(*p, center)) - radius).abs() > tol) {
        return None;
    }
    let max_step = 31f64.to_radians();
    let mut turn = 0.0;
    for (i, p) in pts.iter().enumerate() {
        let q = pts.get((i + 1) % pts.len())?;
        let (va, vb) = (sub2(*p, center), sub2(*q, center));
        let step = cross2(va, vb).atan2(dot2(va, vb));
        if step.abs() > max_step {
            return None;
        }
        turn += step;
    }
    ((turn.abs() - 2.0 * std::f64::consts::PI).abs() < 1e-3).then_some(Circle2 { center, radius })
}
