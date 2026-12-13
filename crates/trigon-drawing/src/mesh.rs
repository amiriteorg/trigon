//! The neutral input mesh, its checks, welding, and the classification of its edges.

use crate::DrawingError;
use crate::geom::{PointIndex, V3, cross3, dot3, len3, scale3, sub3};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

/// One body of the part, as triangles.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Mesh {
    /// Vertex positions in millimetres.
    pub positions: Vec<[f64; 3]>,
    /// Optional per-vertex normals; when given they fix the orientation of triangles whose
    /// winding disagrees with them.
    #[serde(default)]
    pub normals: Option<Vec<[f64; 3]>>,
    /// Triangles as indices into `positions`, counter-clockwise seen from outside.
    pub triangles: Vec<[u32; 3]>,
    /// The CAD face each triangle belongs to (one entry per triangle).
    pub tri_face: Vec<u32>,
}

/// Corners closer than this (mm) are one vertex. SolidCraft's tessellation can leave a face's
/// boundary and its neighbour's ~10⁻⁷ mm apart, joined by slivers; unwelded, a drawing shows
/// such an edge twice and loses the circle of a hole's rim.
pub const WELD_MM: f64 = 1e-5;

impl Mesh {
    /// A mesh with corners within [`WELD_MM`] made one vertex and the zero-area slivers a
    /// tessellation can leave dropped (they carry no area and no edge).
    pub fn welded(positions: &[[f64; 3]], triangles: &[[u32; 3]], tri_face: &[u32]) -> Mesh {
        Self::welded_with_map(positions, triangles, tri_face).0
    }

    /// As [`Mesh::welded`], with the welded vertex each input vertex became (to carry results
    /// computed on the welded mesh back to the input's vertices).
    pub fn welded_with_map(positions: &[[f64; 3]], triangles: &[[u32; 3]], tri_face: &[u32]) -> (Mesh, Vec<u32>) {
        let mut out = Mesh { positions: Vec::new(), normals: None, triangles: Vec::new(), tri_face: Vec::new() };
        let mut cells: std::collections::HashMap<[i64; 3], Vec<u32>> = Default::default();
        let key = |p: [f64; 3]| p.map(|x| (x / WELD_MM).floor() as i64);
        let ids: Vec<u32> = positions
            .iter()
            .map(|&p| {
                let k = key(p);
                for dx in -1..=1 {
                    for dy in -1..=1 {
                        for dz in -1..=1 {
                            let near = cells.get(&[k[0] + dx, k[1] + dy, k[2] + dz]).into_iter().flatten();
                            for &id in near {
                                let Some(q) = out.positions.get(id as usize) else { continue };
                                if (0..3).map(|i| (q[i] - p[i]).powi(2)).sum::<f64>() <= WELD_MM * WELD_MM {
                                    return id;
                                }
                            }
                        }
                    }
                }
                let id = u32::try_from(out.positions.len()).unwrap_or(u32::MAX);
                out.positions.push(p);
                cells.entry(k).or_default().push(id);
                id
            })
            .collect();
        for (i, t) in triangles.iter().enumerate() {
            let [Some(&a), Some(&b), Some(&c)] = t.map(|v| ids.get(v as usize)) else { continue };
            let [Some(pa), Some(pb), Some(pc)] = [a, b, c].map(|v| out.positions.get(v as usize).copied()) else { continue };
            let (e1, e2) = ([pb[0] - pa[0], pb[1] - pa[1], pb[2] - pa[2]], [pc[0] - pa[0], pc[1] - pa[1], pc[2] - pa[2]]);
            let n = [e1[1] * e2[2] - e1[2] * e2[1], e1[2] * e2[0] - e1[0] * e2[2], e1[0] * e2[1] - e1[1] * e2[0]];
            if a == b || b == c || a == c || (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt() <= 1e-12 {
                continue;
            }
            out.triangles.push([a, b, c]);
            out.tri_face.push(tri_face.get(i).copied().unwrap_or(0));
        }
        (out, ids)
    }
}

/// Which mesh edges count as drawn edges.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct EdgeOptions {
    /// An edge inside one CAD face is drawn when its two triangles meet at more than this
    /// angle (degrees, between their normals). Default 40°.
    pub crease_angle_deg: f64,
    /// An edge between two different CAD faces is not drawn (except as a silhouette) when the
    /// faces meet at less than this angle: a seam between tangent pieces of one surface.
    /// Default 0.5°.
    pub tangent_angle_deg: f64,
}

impl Default for EdgeOptions {
    fn default() -> Self {
        EdgeOptions { crease_angle_deg: 40.0, tangent_angle_deg: 0.5 }
    }
}

impl EdgeOptions {
    pub(crate) fn check(&self) -> Result<(), DrawingError> {
        let ok = |a: f64| a.is_finite() && (0.0..=180.0).contains(&a);
        if !ok(self.crease_angle_deg) || !ok(self.tangent_angle_deg) {
            return Err(DrawingError::InvalidOption("edge angles must be finite, between 0 and 180 degrees".into()));
        }
        Ok(())
    }
}

/// A welded triangle.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Tri {
    pub v: [u32; 3],
    /// Unit normal (from the winding).
    pub normal: V3,
}

/// Whether an edge is always drawn or only as a silhouette.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum EdgeClass {
    Feature,
    /// Drawn only where `t0` and `t1` face the viewer differently.
    Smooth {
        t0: u32,
        t1: u32,
    },
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct Edge {
    pub a: u32,
    pub b: u32,
    pub class: EdgeClass,
}

/// All bodies, welded, with their edges classified.
pub(crate) struct Model {
    pub verts: Vec<V3>,
    pub tris: Vec<Tri>,
    pub edges: Vec<Edge>,
    /// Length of the diagonal of the bounding box (> 0, finite).
    pub diag: f64,
}

/// Coordinates beyond this (mm) are refused: squares of them must stay finite.
const MAX_COORD: f64 = 1e12;

impl Model {
    pub(crate) fn build(bodies: &[Mesh], opts: &EdgeOptions) -> Result<Model, DrawingError> {
        opts.check()?;
        if bodies.is_empty() {
            return Err(DrawingError::Empty { body: 0 });
        }
        // Pass 1: shape checks and the overall size.
        let mut lo = [f64::INFINITY; 3];
        let mut hi = [f64::NEG_INFINITY; 3];
        for (bi, m) in bodies.iter().enumerate() {
            if m.positions.is_empty() || m.triangles.is_empty() {
                return Err(DrawingError::Empty { body: bi });
            }
            if m.positions.len() > u32::MAX as usize {
                return Err(DrawingError::TooLarge { body: bi });
            }
            if m.tri_face.len() != m.triangles.len() {
                return Err(DrawingError::CountMismatch { body: bi, what: "tri_face" });
            }
            for p in &m.positions {
                if p.iter().any(|c| !c.is_finite() || c.abs() > MAX_COORD) {
                    return Err(DrawingError::NonFinite { body: bi, what: "a position" });
                }
                for k in 0..3 {
                    lo[k] = lo[k].min(p[k]);
                    hi[k] = hi[k].max(p[k]);
                }
            }
            if let Some(n) = &m.normals {
                if n.len() != m.positions.len() {
                    return Err(DrawingError::CountMismatch { body: bi, what: "normals" });
                }
                if n.iter().flatten().any(|c| !c.is_finite()) {
                    return Err(DrawingError::NonFinite { body: bi, what: "a normal" });
                }
            }
            for (ti, t) in m.triangles.iter().enumerate() {
                if t.iter().any(|&i| i as usize >= m.positions.len()) {
                    return Err(DrawingError::IndexOutOfRange { body: bi, triangle: ti });
                }
            }
        }
        let diag = len3(sub3(hi, lo));
        if !(diag.is_finite() && diag > 0.0) {
            return Err(DrawingError::NoSize);
        }
        let weld_tol = diag * 1e-9;
        let min_area2 = (diag * 1e-9) * (diag * 1e-9);

        // Pass 2: weld each body, orient and keep its triangles.
        let mut verts: Vec<V3> = Vec::new();
        let mut tris: Vec<Tri> = Vec::new();
        let mut tri_key: Vec<(usize, u32)> = Vec::new(); // (body, CAD face)
        for (bi, m) in bodies.iter().enumerate() {
            let base = verts.len() as u32;
            let mut index = PointIndex::<3>::new(weld_tol);
            let ids: Vec<u32> = m.positions.iter().map(|&p| index.insert(p) + base).collect();
            verts.extend(index.points);
            for (ti, t) in m.triangles.iter().enumerate() {
                let v = [t[0], t[1], t[2]].map(|i| ids.get(i as usize).copied().unwrap_or(0));
                if v[0] == v[1] || v[1] == v[2] || v[0] == v[2] {
                    return Err(DrawingError::DegenerateTriangle { body: bi, triangle: ti });
                }
                let p = v.map(|i| verts.get(i as usize).copied().unwrap_or([0.0; 3]));
                let c = cross3(sub3(p[1], p[0]), sub3(p[2], p[0]));
                let area2 = len3(c);
                if area2.is_nan() || area2 <= min_area2 {
                    return Err(DrawingError::DegenerateTriangle { body: bi, triangle: ti });
                }
                let mut normal = scale3(c, 1.0 / area2);
                let mut v = v;
                if let Some(ns) = &m.normals {
                    let given = t.iter().fold([0.0; 3], |acc, &i| {
                        let n = ns.get(i as usize).copied().unwrap_or([0.0; 3]);
                        [acc[0] + n[0], acc[1] + n[1], acc[2] + n[2]]
                    });
                    if dot3(given, normal) < 0.0 {
                        v.swap(1, 2);
                        normal = scale3(normal, -1.0);
                    }
                }
                tris.push(Tri { v, normal });
                tri_key.push((bi, m.tri_face.get(ti).copied().unwrap_or(0)));
            }
        }

        // Edges and their neighbouring triangles.
        let mut adjacency: HashMap<(u32, u32), Vec<u32>> = HashMap::new();
        for (ti, t) in tris.iter().enumerate() {
            for k in 0..3 {
                let (a, b) = (t.v[k], t.v[(k + 1) % 3]);
                adjacency.entry((a.min(b), a.max(b))).or_default().push(ti as u32);
            }
        }
        let crease_cos = opts.crease_angle_deg.to_radians().cos();
        let tangent_cos = opts.tangent_angle_deg.to_radians().cos();
        let mut edges: Vec<Edge> = adjacency
            .into_iter()
            .map(|((a, b), adj)| {
                let class = match adj.as_slice() {
                    [t0, t1] => {
                        let n0 = tris.get(*t0 as usize).map(|t| t.normal).unwrap_or([0.0; 3]);
                        let n1 = tris.get(*t1 as usize).map(|t| t.normal).unwrap_or([0.0; 3]);
                        let cos = dot3(n0, n1);
                        let same_face = tri_key.get(*t0 as usize) == tri_key.get(*t1 as usize);
                        let threshold = if same_face { crease_cos } else { tangent_cos };
                        if cos < threshold { EdgeClass::Feature } else { EdgeClass::Smooth { t0: *t0, t1: *t1 } }
                    }
                    _ => EdgeClass::Feature,
                };
                Edge { a, b, class }
            })
            .collect();
        // Deterministic order (HashMap iteration is not).
        edges.sort_by_key(|e| (e.a, e.b));
        Ok(Model { verts, tris, edges, diag })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tetra() -> Mesh {
        Mesh {
            positions: vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]],
            normals: None,
            triangles: vec![[0, 2, 1], [0, 1, 3], [0, 3, 2], [1, 2, 3]],
            tri_face: vec![0, 1, 2, 3],
        }
    }

    #[test]
    fn tetrahedron_has_six_feature_edges() -> Result<(), String> {
        let m = Model::build(&[tetra()], &EdgeOptions::default()).map_err(|e| e.to_string())?;
        let features = m.edges.iter().filter(|e| e.class == EdgeClass::Feature).count();
        if m.edges.len() != 6 || features != 6 {
            return Err(format!("{} edges, {features} features", m.edges.len()));
        }
        Ok(())
    }

    #[test]
    fn hostile_meshes_are_errors() -> Result<(), String> {
        let o = EdgeOptions::default();
        let mut nan = tetra();
        nan.positions[1][0] = f64::NAN;
        let mut out_of_range = tetra();
        out_of_range.triangles[0][2] = 99;
        let mut repeated = tetra();
        repeated.triangles[0] = [0, 0, 1];
        let mut flat = tetra();
        flat.positions.push([2.0, 0.0, 0.0]);
        flat.triangles.push([0, 1, 4]);
        flat.tri_face.push(5);
        let mut short_faces = tetra();
        short_faces.tri_face.pop();
        let mut huge = tetra();
        huge.positions[2][1] = 1e200;
        let mut bad_normals = tetra();
        bad_normals.normals = Some(vec![[0.0, 0.0, 1.0]]);
        let mut point = tetra();
        point.positions = vec![[1.0, 1.0, 1.0]; 4];
        let cases: Vec<(&str, Vec<Mesh>)> = vec![
            ("no bodies", vec![]),
            ("empty body", vec![Mesh::default()]),
            ("NaN", vec![nan]),
            ("index", vec![out_of_range]),
            ("repeated vertex", vec![repeated]),
            ("zero area", vec![flat]),
            ("tri_face count", vec![short_faces]),
            ("huge", vec![huge]),
            ("normals count", vec![bad_normals]),
            ("all one point", vec![point]),
        ];
        for (name, bodies) in cases {
            if Model::build(&bodies, &o).is_ok() {
                return Err(format!("{name}: accepted"));
            }
        }
        if Model::build(&[tetra()], &EdgeOptions { crease_angle_deg: f64::NAN, tangent_angle_deg: 0.5 }).is_ok() {
            return Err("NaN crease angle accepted".into());
        }
        Ok(())
    }
}
