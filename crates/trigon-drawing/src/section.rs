//! Section views: the part cut by a plane square to a principal view's line of sight, the
//! material between the viewer and the plane taken away. The cut face is not triangulated:
//! its outline (where the plane meets the surface) both hides what lies behind it (a point
//! inside the outline, by the even-odd rule, is behind the face) and bounds its hatching.

use crate::DrawingError;
use crate::geom::{V2, V3, cross3, dot3, len2, len3, sub2, sub3};
use crate::hlr::{Segment2, ViewProjection, project_cut};
use crate::mesh::{EdgeOptions, Mesh, Model};
use crate::view::ViewKind;
use serde::{Deserialize, Serialize};

/// Where a view is cut.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Section {
    /// The principal view drawn cut; the plane is square to its line of sight.
    pub view: ViewKind,
    /// The plane's distance (mm) from the part's middle along the line of sight, positive
    /// toward the viewer.
    #[serde(default)]
    pub offset: f64,
    /// A half section: only the half on the view's right of the part's middle is cut.
    #[serde(default)]
    pub half: bool,
}

impl Section {
    /// The plane's depth along the view's toward-the-viewer axis, for these bodies.
    pub(crate) fn depth(&self, bodies: &[Mesh], toward: V3) -> f64 {
        let (lo, hi) = bodies.iter().flat_map(|m| &m.positions).fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), &p| {
            let d = dot3(p, toward);
            (lo.min(d), hi.max(d))
        });
        // Nudged off the middle by a hair, so the plane does not run exactly through the
        // vertices a symmetric part has there.
        (lo + hi) / 2.0 + self.offset + (hi - lo) * 1.234_567e-7
    }

    /// A half section's middle along the view's right axis `r`: where the cut half begins,
    /// nudged as the plane is.
    pub(crate) fn middle(&self, bodies: &[Mesh], r: V3) -> f64 {
        let (lo, hi) = bodies.iter().flat_map(|m| &m.positions).fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), &p| {
            let d = dot3(p, r);
            (lo.min(d), hi.max(d))
        });
        (lo + hi) / 2.0 + (hi - lo) * 1.234_567e-7
    }
}

/// The section's view: the bodies cut, their edges with those behind the cut face removed,
/// and the cut face's outline in `cut`.
pub fn section_view(bodies: &[Mesh], section: &Section, opts: &EdgeOptions) -> Result<ViewProjection, DrawingError> {
    if !section.view.is_principal() {
        return Err(DrawingError::InvalidOption("a section is cut square to a principal view, not the isometric".into()));
    }
    // Checked whole first, so a hostile mesh is refused as it would be uncut.
    let whole = Model::build(bodies, opts)?;
    let (_, _, toward) = section.view.basis();
    let depth = section.depth(bodies, toward);
    let (r, u, _) = section.view.basis();
    let half = section.half.then(|| (r, section.middle(bodies, r)));
    let (kept, cut3) = cut(bodies, toward, depth, half, whole.diag);
    if kept.is_empty() || cut3.is_empty() {
        return Err(DrawingError::InvalidOption(format!("the section plane, {} mm from the middle, misses the part", section.offset)));
    }
    let flat = |p: V3| [dot3(p, r), dot3(p, u)];
    let mut outline: Vec<Segment2> = cut3.iter().map(|&(a, b)| Segment2 { a: flat(a), b: flat(b) }).collect();
    if let Some((_, mid)) = half {
        close_at_middle(&mut outline, mid, whole.diag * 1e-9);
    }
    let model = Model::build(&kept, opts)?;
    Ok(project_cut(&model, section.view, &outline))
}

/// Each body cut by the plane `dot(p, toward) = depth`, keeping the far side, and the
/// segments where the plane meets the surface. With `half` (the view's right axis and the
/// part's middle along it), only the material right of the middle is cut, and the outline
/// stops there. Slivers the cut leaves (too small, or with an edge that would weld shut) are
/// dropped.
fn cut(bodies: &[Mesh], toward: V3, depth: f64, half: Option<(V3, f64)>, diag: f64) -> (Vec<Mesh>, Vec<(V3, V3)>) {
    let min_area = (diag * 1e-7) * (diag * 1e-7);
    // Ten times the model's weld tolerance: a shorter edge would weld shut.
    let min_edge = diag * 1e-8;
    let side = |p: V3| dot3(p, toward) - depth;
    let right = |p: V3| half.map_or(1.0, |(r, mid)| dot3(p, r) - mid);
    let mut kept = Vec::new();
    let mut outline = Vec::new();
    for m in bodies {
        let mut out = Mesh { normals: m.normals.as_ref().map(|_| Vec::new()), ..Mesh::default() };
        for (ti, t) in m.triangles.iter().enumerate() {
            let corner = |i: u32| {
                let p = m.positions.get(i as usize).copied().unwrap_or([0.0; 3]);
                (p, m.normals.as_ref().and_then(|n| n.get(i as usize).copied()).unwrap_or([0.0; 3]))
            };
            let tri: Vec<(V3, V3)> = t.iter().map(|&i| corner(i)).collect();
            // Kept: the far side of the plane, and with a half section all left of the middle.
            let pieces = match half {
                None => vec![clip(&tri, side)],
                Some(_) => vec![clip(&tri, right), clip(&clip(&tri, |p| -right(p)), side)],
            };
            // Where the plane crosses the triangle, on the cut half only.
            let crossings: Vec<V3> = (0..3)
                .filter_map(|k| {
                    let (p, q) = (tri[k].0, tri[(k + 1) % 3].0);
                    let (s, sq) = (side(p), side(q));
                    ((s <= 0.0) != (sq <= 0.0)).then(|| lerp3(p, q, s / (s - sq)))
                })
                .collect();
            if let [a, b] = crossings[..]
                && let Some(seg) = clip_segment(a, b, right)
            {
                outline.push(seg);
            }
            for poly in pieces {
                for i in 1..poly.len().saturating_sub(1) {
                    let tri = [poly[0], poly[i], poly[i + 1]];
                    let area = len3(cross3(sub3(tri[1].0, tri[0].0), sub3(tri[2].0, tri[0].0)));
                    let short = (0..3).any(|k| len3(sub3(tri[(k + 1) % 3].0, tri[k].0)) < min_edge);
                    if area <= min_area || short {
                        continue;
                    }
                    let base = out.positions.len() as u32;
                    out.positions.extend(tri.map(|v| v.0));
                    if let Some(n) = &mut out.normals {
                        n.extend(tri.map(|v| v.1));
                    }
                    out.triangles.push([base, base + 1, base + 2]);
                    out.tri_face.push(m.tri_face.get(ti).copied().unwrap_or(0));
                }
            }
        }
        if !out.triangles.is_empty() {
            kept.push(out);
        }
    }
    (kept, outline)
}

/// The part of a convex polygon (corners with their normals) where `f ≤ 0`
/// (Sutherland–Hodgman).
fn clip(poly: &[(V3, V3)], f: impl Fn(V3) -> f64) -> Vec<(V3, V3)> {
    let mut out = Vec::with_capacity(poly.len() + 1);
    for k in 0..poly.len() {
        let ((p, n), (q, nq)) = (poly[k], poly[(k + 1) % poly.len()]);
        let (s, sq) = (f(p), f(q));
        if s <= 0.0 {
            out.push((p, n));
        }
        if (s <= 0.0) != (sq <= 0.0) {
            let t = s / (s - sq);
            out.push((lerp3(p, q, t), lerp3(n, nq, t)));
        }
    }
    out
}

/// The part of a→b where `f ≥ 0`, or none.
fn clip_segment(a: V3, b: V3, f: impl Fn(V3) -> f64) -> Option<(V3, V3)> {
    let (fa, fb) = (f(a), f(b));
    match (fa >= 0.0, fb >= 0.0) {
        (true, true) => Some((a, b)),
        (false, false) => None,
        (true, false) => Some((a, lerp3(a, b, fa / (fa - fb)))),
        (false, true) => Some((lerp3(a, b, fa / (fa - fb)), b)),
    }
}

/// Closes a half section's outline along the middle (`x = mid` in the view): the ends that
/// stop there, from the bottom up, joined in pairs.
fn close_at_middle(outline: &mut Vec<Segment2>, mid: f64, tol: f64) {
    let mut ends: Vec<V2> = outline.iter().flat_map(|s| [s.a, s.b]).filter(|p| (p[0] - mid).abs() <= tol).collect();
    ends.sort_by(|a, b| a[1].total_cmp(&b[1]));
    ends.dedup_by(|a, b| (a[1] - b[1]).abs() <= tol);
    for &[a, b] in ends.as_chunks::<2>().0 {
        outline.push(Segment2 { a, b });
    }
}

fn lerp3(a: V3, b: V3, f: f64) -> V3 {
    [a[0] + (b[0] - a[0]) * f, a[1] + (b[1] - a[1]) * f, a[2] + (b[2] - a[2]) * f]
}

/// True when `p` is inside the outline (even-odd: a ray to +x crosses it an odd number of
/// times).
pub(crate) fn inside(outline: &[Segment2], p: V2) -> bool {
    outline.iter().filter(|s| (s.a[1] > p[1]) != (s.b[1] > p[1]) && p[0] < s.a[0] + (p[1] - s.a[1]) / (s.b[1] - s.a[1]) * (s.b[0] - s.a[0])).count()
        % 2
        == 1
}

/// The distance from `p` to the nearest outline segment.
fn distance(outline: &[Segment2], p: V2) -> f64 {
    outline
        .iter()
        .map(|s| {
            let d = sub2(s.b, s.a);
            let l2 = d[0] * d[0] + d[1] * d[1];
            let t = if l2 > 0.0 { (((p[0] - s.a[0]) * d[0] + (p[1] - s.a[1]) * d[1]) / l2).clamp(0.0, 1.0) } else { 0.0 };
            len2(sub2(p, [s.a[0] + d[0] * t, s.a[1] + d[1] * t]))
        })
        .fold(f64::INFINITY, f64::min)
}

/// The parameters (0…1) along a→b where it crosses the outline.
fn crossings(outline: &[Segment2], a: V2, b: V2) -> Vec<f64> {
    let d = sub2(b, a);
    let mut ts: Vec<f64> = outline
        .iter()
        .filter_map(|s| {
            let e = sub2(s.b, s.a);
            let den = d[0] * e[1] - d[1] * e[0];
            if den.abs() < 1e-300 {
                return None;
            }
            let w = sub2(s.a, a);
            let t = (w[0] * e[1] - w[1] * e[0]) / den;
            let v = (w[0] * d[1] - w[1] * d[0]) / den;
            (t > 0.0 && t < 1.0 && (-1e-12..=1.0 + 1e-12).contains(&v)).then_some(t)
        })
        .collect();
    ts.sort_by(f64::total_cmp);
    ts
}

/// The parts of the lines not behind the cut face: a piece is dropped when its middle is
/// inside the outline and not on it (the outline's own lines stay).
pub(crate) fn not_behind(lines: Vec<Segment2>, outline: &[Segment2], tol: f64) -> Vec<Segment2> {
    let mut out = Vec::new();
    for s in lines {
        let at = |t: f64| [s.a[0] + (s.b[0] - s.a[0]) * t, s.a[1] + (s.b[1] - s.a[1]) * t];
        let mut bounds = vec![0.0];
        bounds.extend(crossings(outline, s.a, s.b));
        bounds.push(1.0);
        let mut run: Option<(f64, f64)> = None;
        for w in bounds.windows(2) {
            let (t0, t1) = (w[0], w[1]);
            let mid = at((t0 + t1) / 2.0);
            let behind = inside(outline, mid) && distance(outline, mid) > tol;
            match (&mut run, behind) {
                (Some((_, end)), false) => *end = t1,
                (None, false) => run = Some((t0, t1)),
                (Some(r), true) => {
                    out.push(Segment2 { a: at(r.0), b: at(r.1) });
                    run = None;
                }
                (None, true) => {}
            }
        }
        if let Some((t0, t1)) = run {
            out.push(Segment2 { a: at(t0), b: at(t1) });
        }
    }
    out
}

/// Hatching for the cut face: lines at 45° `spacing` apart, clipped to the outline.
pub(crate) fn hatch(outline: &[Segment2], spacing: f64) -> Vec<Segment2> {
    if outline.is_empty() || spacing.is_nan() || spacing <= 0.0 {
        return Vec::new();
    }
    // Along the direction (1, 1); lines are x − y = c.
    let c_of = |p: V2| p[0] - p[1];
    let (lo, hi) = outline.iter().flat_map(|s| [s.a, s.b]).fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), p| (lo.min(c_of(p)), hi.max(c_of(p))));
    let (ymin, ymax) = outline.iter().flat_map(|s| [s.a[1], s.b[1]]).fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), y| (lo.min(y), hi.max(y)));
    let mut out = Vec::new();
    let first = (lo / spacing).ceil() as i64;
    let last = (hi / spacing).floor() as i64;
    for i in first..=last {
        let c = i as f64 * spacing;
        // From below the face to above it, along x − y = c.
        let (a, b) = ([c + ymin - 1.0, ymin - 1.0], [c + ymax + 1.0, ymax + 1.0]);
        let mut ts = crossings(outline, a, b);
        ts.dedup_by(|x, y| (*x - *y).abs() < 1e-12);
        for &[t0, t1] in ts.as_chunks::<2>().0 {
            let at = |t: f64| [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t];
            let (p, q) = (at(t0), at(t1));
            if inside(outline, [(p[0] + q[0]) / 2.0, (p[1] + q[1]) / 2.0]) {
                out.push(Segment2 { a: p, b: q });
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn square(lo: f64, hi: f64) -> Vec<Segment2> {
        let c = [[lo, lo], [hi, lo], [hi, hi], [lo, hi]];
        (0..4).map(|i| Segment2 { a: c[i], b: c[(i + 1) % 4] }).collect()
    }

    #[test]
    fn a_ring_is_inside_between_its_loops() -> Result<(), String> {
        let mut ring = square(0.0, 10.0);
        ring.extend(square(4.0, 6.0));
        let cases = [([1.0, 1.0], true), ([5.0, 5.0], false), ([11.0, 5.0], false), ([2.0, 8.0], true)];
        for (p, want) in cases {
            if inside(&ring, p) != want {
                return Err(format!("inside({p:?}) should be {want}"));
            }
        }
        Ok(())
    }

    #[test]
    fn lines_behind_the_face_go_and_its_outline_stays() -> Result<(), String> {
        let face = square(0.0, 10.0);
        // Crosses the face: only the parts outside it remain.
        let kept = not_behind(vec![Segment2 { a: [-5.0, 5.0], b: [15.0, 5.0] }], &face, 1e-6);
        if kept.len() != 2 || kept.iter().any(|s| s.a[0].max(s.b[0]) > 0.0 + 1e-9 && s.a[0].min(s.b[0]) < 10.0 - 1e-9) {
            return Err(format!("crossing line: {kept:?}"));
        }
        // On the outline: kept whole.
        let edge = not_behind(vec![Segment2 { a: [0.0, 0.0], b: [10.0, 0.0] }], &face, 1e-6);
        if edge.len() != 1 { Err(format!("outline line: {edge:?}")) } else { Ok(()) }
    }

    /// A corner a hair right of a half section's middle: the clip point beside it would weld
    /// onto it, leaving a long sliver the model refuses. No such sliver is kept.
    #[test]
    fn a_half_cut_leaves_no_sliver_to_weld() -> Result<(), String> {
        let m = Mesh {
            positions: vec![[-10.0, 0.0, 0.0], [10.0, 0.0, 0.0], [1e-10, 0.0, 10.0]],
            normals: None,
            triangles: vec![[0, 1, 2]],
            tri_face: vec![0],
        };
        // The plane misses (all on its far side): only the split at x = 0 clips.
        let (kept, _) = cut(&[m], [0.0, 1.0, 0.0], 5.0, Some(([1.0, 0.0, 0.0], 0.0)), 25.0);
        match Model::build(&kept, &EdgeOptions::default()) {
            Err(DrawingError::DegenerateTriangle { body, triangle }) => Err(format!("body {body} triangle {triangle} welds to nothing")),
            _ => Ok(()),
        }
    }

    #[test]
    fn hatching_stays_in_the_face() -> Result<(), String> {
        let mut ring = square(0.0, 10.0);
        ring.extend(square(4.0, 6.0));
        let lines = hatch(&ring, 1.0);
        if lines.len() < 10 {
            return Err(format!("{} hatch lines", lines.len()));
        }
        for s in &lines {
            let mid = [(s.a[0] + s.b[0]) / 2.0, (s.a[1] + s.b[1]) / 2.0];
            if !inside(&ring, mid) {
                return Err(format!("hatch line {s:?} outside the face"));
            }
        }
        Ok(())
    }
}
