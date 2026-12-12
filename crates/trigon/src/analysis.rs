//! A design's parts for Trigon's own engineering tools: static stress ([`trigon_sim`]) and
//! drawings ([`trigon_drawing`]). Parts come from the design as SolidCraft meshes them, in world
//! placement, with each triangle's CAD face — the face numbers supports and loads name.

use std::sync::atomic::AtomicBool;

use serde::Serialize;
use solidcraft_engine::Session;
use solidcraft_engine::geom::Mesh;

/// A part's mesh as the solvers take it: world positions (mm), triangles with their faces.
/// Corners within [`WELD_MM`] are one vertex, and zero-area slivers a tessellation can leave
/// are dropped (they carry no area or edge).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Part {
    pub name: String,
    pub positions: Vec<[f64; 3]>,
    pub triangles: Vec<[u32; 3]>,
    pub tri_face: Vec<u32>,
}

/// Corners closer than this (mm) are one vertex. SolidCraft's tessellation can leave a face's
/// boundary and its neighbour's ~10⁻⁷ mm apart, joined by slivers; unwelded, a drawing shows
/// such an edge twice and loses the circle of a hole's rim.
pub const WELD_MM: f64 = 1e-5;

fn part(name: &str, mesh: &Mesh) -> Part {
    let mut out = Part { name: name.to_owned(), ..Default::default() };
    let mut cells: std::collections::HashMap<[i64; 3], Vec<u32>> = Default::default();
    let key = |p: [f64; 3]| p.map(|x| (x / WELD_MM).floor() as i64);
    let ids: Vec<u32> = mesh
        .positions
        .iter()
        .map(|p| {
            let p = [p.x, p.y, p.z];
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
    for (i, t) in mesh.triangles.iter().enumerate() {
        let [Some(&a), Some(&b), Some(&c)] = t.map(|v| ids.get(v as usize)) else { continue };
        let [Some(pa), Some(pb), Some(pc)] = [a, b, c].map(|v| out.positions.get(v as usize).copied()) else { continue };
        let (e1, e2) = ([pb[0] - pa[0], pb[1] - pa[1], pb[2] - pa[2]], [pc[0] - pa[0], pc[1] - pa[1], pc[2] - pa[2]]);
        let n = [e1[1] * e2[2] - e1[2] * e2[1], e1[2] * e2[0] - e1[0] * e2[2], e1[0] * e2[1] - e1[1] * e2[0]];
        if a == b || b == c || a == c || (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt() <= 1e-12 {
            continue;
        }
        out.triangles.push([a, b, c]);
        out.tri_face.push(mesh.tri_face.get(i).copied().unwrap_or(0));
    }
    out
}

/// The design's visible parts, as placed.
pub fn parts(session: &Session) -> Result<Vec<Part>, String> {
    let scene = solidcraft_engine::product_scene::extract(session).map_err(|e| e.to_string())?;
    let parts: Vec<Part> = scene.meshes.iter().map(|m| part(&m.name, &m.mesh)).filter(|p| !p.triangles.is_empty()).collect();
    if parts.is_empty() {
        return Err("the design has no visible bodies".into());
    }
    Ok(parts)
}

/// One part by name.
pub fn part_named(session: &Session, name: &str) -> Result<Part, String> {
    let all = parts(session)?;
    let names: Vec<String> = all.iter().map(|p| p.name.clone()).collect();
    all.into_iter().find(|p| p.name == name).ok_or_else(|| format!("no part `{name}` (parts: {})", names.join(", ")))
}

/// A face of a part: its number, area (mm²), area-weighted centre and mean outward normal —
/// enough to tell which number is which face.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct FaceInfo {
    pub face: u32,
    pub area: f64,
    pub centre: [f64; 3],
    pub normal: [f64; 3],
}

/// The part's faces, by number.
pub fn faces(part: &Part) -> Vec<FaceInfo> {
    let mut by: std::collections::BTreeMap<u32, ([f64; 3], [f64; 3], f64)> = Default::default();
    for (t, face) in part.triangles.iter().zip(&part.tri_face) {
        let [a, b, c] = t.map(|i| part.positions.get(i as usize).copied().unwrap_or_default());
        let e1 = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
        let e2 = [c[0] - a[0], c[1] - a[1], c[2] - a[2]];
        let n = [e1[1] * e2[2] - e1[2] * e2[1], e1[2] * e2[0] - e1[0] * e2[2], e1[0] * e2[1] - e1[1] * e2[0]];
        let area = 0.5 * (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt();
        let e = by.entry(*face).or_default();
        for k in 0..3 {
            e.0[k] += area * (a[k] + b[k] + c[k]) / 3.0;
            e.1[k] += n[k] * 0.5;
        }
        e.2 += area;
    }
    by.into_iter()
        .map(|(face, (c, n, area))| {
            let len = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt().max(1e-300);
            let round = |v: f64| (v * 1e6).round() / 1e6;
            FaceInfo { face, area: round(area), centre: c.map(|v| round(v / area.max(1e-300))), normal: n.map(|v| round(v / len)) }
        })
        .collect()
}

/// A material for stress analysis, by name.
pub fn sim_material(name: &str) -> Result<trigon_sim::Material, String> {
    let (e, nu, yield_strength) = match name {
        "steel" => (210_000.0, 0.30, 250.0),
        "stainless" => (193_000.0, 0.29, 215.0),
        "aluminium" | "aluminum" => (69_000.0, 0.33, 276.0),
        "titanium" => (114_000.0, 0.34, 880.0),
        "abs" => (2_300.0, 0.35, 40.0),
        "pla" => (3_500.0, 0.36, 60.0),
        "nylon" => (2_700.0, 0.39, 70.0),
        _ => return Err(format!("no material `{name}` (steel, stainless, aluminium, titanium, abs, pla, nylon)")),
    };
    Ok(trigon_sim::Material { youngs_modulus: e, poisson_ratio: nu, yield_strength: Some(yield_strength) })
}

/// Static stress of `part` under `study`.
pub fn stress(part: &Part, study: &trigon_sim::Study, cancel: &AtomicBool) -> Result<trigon_sim::Results, String> {
    let mesh = trigon_sim::Mesh { positions: part.positions.clone(), triangles: part.triangles.clone(), tri_face: part.tri_face.clone() };
    trigon_sim::solve(&mesh, study, cancel, &mut |_| {}).map_err(|e| e.to_string())
}

/// The parts as one mesh (each part closed, so their union is), for the wind tunnel.
pub fn merged(parts: &[Part]) -> Part {
    let mut out = Part { name: parts.iter().map(|p| p.name.as_str()).collect::<Vec<_>>().join(" + "), ..Default::default() };
    for p in parts {
        let base = u32::try_from(out.positions.len()).unwrap_or(u32::MAX);
        out.positions.extend_from_slice(&p.positions);
        out.triangles.extend(p.triangles.iter().map(|t| t.map(|i| i.saturating_add(base))));
        out.tri_face.extend_from_slice(&p.tri_face);
    }
    out
}

/// A fluid by name.
pub fn fluid(name: &str) -> Result<trigon_flow::Fluid, String> {
    match name {
        "air" => Ok(trigon_flow::Fluid::AIR_20C),
        "water" => Ok(trigon_flow::Fluid::WATER_20C),
        _ => Err(format!("no fluid `{name}` (air, water)")),
    }
}

/// The flow around `part` (the design's parts [`merged`]).
pub fn flow(
    part: &Part,
    case: &trigon_flow::Case,
    cancel: &AtomicBool,
    progress: &mut dyn FnMut(&trigon_flow::Progress),
) -> Result<trigon_flow::FlowResult, String> {
    let mesh = trigon_flow::Mesh { positions: part.positions.clone(), triangles: part.triangles.clone() };
    trigon_flow::run(&mesh, case, cancel, progress).map_err(|e| e.to_string())
}

/// Drawing options for a design: titled with its name, and tangent edges (a fillet meeting a
/// flat, which its tessellation turns by a few degrees) left out, as drawings usually show them.
pub fn drawing_options(name: &str) -> trigon_drawing::DrawingOptions {
    let mut o = trigon_drawing::DrawingOptions { title: name.to_owned(), part_name: name.to_owned(), ..Default::default() };
    o.edges.tangent_angle_deg = TANGENT_EDGE_DEG;
    o
}

/// Faces meeting at less than this (degrees) are tangent: their boundary isn't drawn.
pub const TANGENT_EDGE_DEG: f64 = 12.0;

/// A drawing of the design's parts.
pub fn drawing(parts: &[Part], options: &trigon_drawing::DrawingOptions) -> Result<trigon_drawing::Drawing, String> {
    let meshes: Vec<trigon_drawing::Mesh> = parts
        .iter()
        .map(|p| trigon_drawing::Mesh { positions: p.positions.clone(), normals: None, triangles: p.triangles.clone(), tri_face: p.tri_face.clone() })
        .collect();
    trigon_drawing::make_drawing(&meshes, options).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    trait Got<T> {
        fn got(self) -> Result<T, String>;
    }
    impl<T, E: std::fmt::Display> Got<T> for Result<T, E> {
        fn got(self) -> Result<T, String> {
            self.map_err(|e| e.to_string())
        }
    }

    fn beam() -> Result<Session, String> {
        let mut s = Session::default();
        s.execute("solid.box", &json!({"length": 100, "width": 10, "height": 10, "body_name": "Beam"})).got()?;
        Ok(s)
    }

    /// A SolidCraft box has six faces, each found by its normal, with the right areas.
    #[test]
    fn a_boxs_faces_are_told_apart() -> Result<(), String> {
        let part = part_named(&beam()?, "Beam")?;
        let faces = faces(&part);
        assert_eq!(faces.len(), 6);
        let end = faces.iter().find(|f| f.normal[0] < -0.99).ok_or("the -X end")?;
        assert!((end.area - 100.0).abs() < 1e-6 && end.centre[0].abs() < 1e-6, "{end:?}");
        let top = faces.iter().find(|f| f.normal[2] > 0.99).ok_or("the top")?;
        assert!((top.area - 1000.0).abs() < 1e-6, "{top:?}");
        assert!(part_named(&beam()?, "Nope").is_err());
        Ok(())
    }

    /// A SolidCraft beam fixed at one end and pulled at the other carries F/A: the design's own
    /// mesh, faces and units go through to the solver intact.
    #[test]
    fn a_designs_beam_carries_its_load() -> Result<(), String> {
        let part = part_named(&beam()?, "Beam")?;
        let faces = faces(&part);
        let fixed = faces.iter().find(|f| f.normal[0] < -0.99).ok_or("the -X end")?.face;
        let pulled = faces.iter().find(|f| f.normal[0] > 0.99).ok_or("the +X end")?.face;
        let study = trigon_sim::Study::new(
            sim_material("steel")?,
            vec![fixed],
            vec![trigon_sim::Load::Force { faces: vec![pulled], force: [1000.0, 0.0, 0.0] }],
        );
        let r = stress(&part, &study, &AtomicBool::new(false))?;
        let reaction = r.reaction_force[0];
        assert!((reaction + 1000.0).abs() < 1e-3, "the support holds the load: {reaction}");
        // F/A = 10 MPa away from the ends; the peak sits at the clamped end, a little above.
        assert!((9.0..14.0).contains(&r.max_von_mises), "{}", r.max_von_mises);
        assert!(r.safety_factor.is_some_and(|s| s > 15.0));
        assert!(sim_material("unobtainium").is_err());
        Ok(())
    }

    /// Air past a design's plate at a modest speed pushes it downstream, and the parts merge
    /// into one mesh with their indices shifted.
    #[test]
    fn a_designs_part_feels_the_wind() -> Result<(), String> {
        let mut s = Session::default();
        s.execute("solid.box", &json!({"length": 10, "width": 40, "height": 40, "body_name": "Plate"})).got()?;
        s.execute("solid.box", &json!({"corner": [0, 0, 60], "length": 10, "width": 10, "height": 10, "body_name": "Cube"})).got()?;
        let parts = parts(&s)?;
        let all = merged(&parts);
        assert_eq!(all.positions.len(), parts.iter().map(|p| p.positions.len()).sum::<usize>());
        assert!(all.triangles.iter().flatten().all(|i| (*i as usize) < all.positions.len()));
        let plate = part_named(&s, "Plate")?;
        let mut case = trigon_flow::Case::new(fluid("air")?, [0.5, 0.0, 0.0]);
        case.resolution = trigon_flow::Resolution::CellsAcross(16);
        case.duration = trigon_flow::Duration::FlowTimes(4.0);
        let r = flow(&plate, &case, &AtomicBool::new(false), &mut |_| {})?;
        assert!(r.drag_n > 0.0 && r.force_n[0] > 0.0, "pushed downstream: {:?}", r.force_n);
        assert!(r.drag_coefficient > 0.5 && r.drag_coefficient < 5.0, "a bluff plate: Cd {}", r.drag_coefficient);
        assert!(fluid("honey").is_err());
        Ok(())
    }

    /// A design's box draws as a sheet with its true sizes.
    #[test]
    fn a_design_draws() -> Result<(), String> {
        let parts = parts(&beam()?)?;
        let d = drawing(&parts, &trigon_drawing::DrawingOptions::default())?;
        let svg = d.to_svg();
        for size in [">100<", ">10<"] {
            assert!(svg.contains(size), "dimension {size}");
        }
        assert!(d.to_pdf().starts_with(b"%PDF"));
        Ok(())
    }

    /// A speaker with a grille of 12 holes on a ring, every 30°: the drawing labels all twelve.
    /// (Edge-on hole walls with unwelded corners hid two holes' rims, and it said "10×".)
    #[test]
    fn a_ring_of_twelve_holes_is_labelled_twelve() -> Result<(), String> {
        let mut s = Session::default();
        for (cmd, params) in [
            ("sketch.create", json!({"plane": "XY"})),
            ("sketch.rectangle.center", json!({"center": [0, 0], "corner": [50, 35]})),
            ("sketch.finish", json!({})),
            ("solid.extrude", json!({"distance": 12})),
            ("solid.fillet", json!({"edges": [[50, 35, 6], [-50, 35, 6], [50, -35, 6], [-50, -35, 6]], "radius": 12})),
            ("solid.fillet", json!({"edges": [[0, 35, 12]], "radius": 3})),
            ("solid.cylinder", json!({"radius": 24, "height": 46, "base": [0, 0, 12], "operation": "join"})),
            ("solid.fillet", json!({"edges": [[24, 0, 58]], "radius": 6})),
            ("solid.shell", json!({"faces": [[0, 0, 0]], "thickness": 2})),
            ("solid.hole", json!({"position": [11, 0, 58], "diameter": 3.5, "depth": 6})),
            ("solid.pattern.circular", json!({"features": ["Hole1"], "axis": "Z", "count": 12})),
            ("solid.hole", json!({"position": [0, 0, 58], "diameter": 5, "depth": 6})),
        ] {
            s.execute(cmd, &params).got()?;
        }
        let d = drawing(&parts(&s)?, &drawing_options("Grille"))?;
        let labels: Vec<&str> = d.texts().into_iter().filter(|t| t.contains('⌀')).collect();
        assert!(labels.contains(&"12× ⌀3.5"), "{labels:?}");
        Ok(())
    }
}
