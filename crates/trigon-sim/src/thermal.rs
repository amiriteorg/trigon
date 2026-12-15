//! Steady heat conduction: the temperature through a body with faces held at temperatures and
//! heat put in through others, on the same voxel model as the stress study.
//!
//! ## Method
//!
//! Fourier's law, `-div(k grad T) = 0` inside, `T` given on the held faces, and the heat put
//! in through faces spread over them by area (as a force is). Each voxel is an 8-node box with
//! trilinear temperature; its conduction matrix `k int grad N_a . grad N_b dV` is integrated
//! exactly by 2 x 2 x 2 Gauss points and is the same for every voxel. Faces not held and not
//! heated are insulated (no heat crosses them). The held temperatures move to the right-hand
//! side and the rest is solved by Jacobi-preconditioned conjugate gradient, matrix free.
//!
//! Units: mm, watts, °C; conductivity is given in W/(m K), as handbooks list it.

use std::collections::HashSet;
use std::sync::atomic::AtomicBool;

use rayon::prelude::*;
use serde::{Deserialize, Serialize};

use crate::element::corner_sign;
use crate::mapping::{cross, dot3, sub};
use crate::voxel::{NONE, Topology};
use crate::{Material, Mesh, Progress, Resolution, SimError, Stage, Study, build_model, check, face_triangles, fixed_nodes, mapping};

/// Faces held at a temperature.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct FaceTemperature {
    pub faces: Vec<u32>,
    pub celsius: f64,
}

/// Heat put in through faces (negative takes it out), spread over them by area.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct FaceHeat {
    pub faces: Vec<u32>,
    pub watts: f64,
}

/// Heat lost to the surrounding air from faces: `coefficient` W/(m² K) times how much hotter
/// than `air_celsius` the face is.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Convection {
    /// The film coefficient, W/(m² K): about 5 to 25 in still air, 25 to 250 with a fan.
    pub coefficient: f64,
    pub air_celsius: f64,
    /// The faces the air touches; none listed: every face not held at a temperature.
    pub faces: Vec<u32>,
    /// How well the faces radiate to surroundings at the air's temperature, 0 (none) to 1 (a
    /// black body; painted or anodised metal about 0.8 to 0.9, bare polished metal under 0.1).
    #[serde(default)]
    pub emissivity: f64,
}

/// A steady heat-conduction study.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ThermalStudy {
    /// Thermal conductivity, W/(m K).
    pub conductivity: f64,
    pub temperatures: Vec<FaceTemperature>,
    pub heat: Vec<FaceHeat>,
    /// Heat lost to the air, if any.
    #[serde(default)]
    pub convection: Option<Convection>,
    pub resolution: Resolution,
    pub tolerance: f64,
    pub max_iterations: usize,
    pub max_elements: usize,
}

impl ThermalStudy {
    /// A study with the stress study's default solver settings.
    pub fn new(conductivity: f64, temperatures: Vec<FaceTemperature>, heat: Vec<FaceHeat>) -> Self {
        let d = Study::new(Material { youngs_modulus: 1.0, poisson_ratio: 0.3, yield_strength: None }, vec![], vec![]);
        Self {
            conductivity,
            temperatures,
            heat,
            convection: None,
            resolution: d.resolution,
            tolerance: d.tolerance,
            max_iterations: d.max_iterations,
            max_elements: d.max_elements,
        }
    }
}

/// A heat study's answer.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ThermalResults {
    pub min_temperature: f64,
    pub max_temperature: f64,
    /// Where it is hottest, mm.
    pub max_at: [f64; 3],
    /// The heat put in, as mapped onto the model, W.
    pub heat_in: f64,
    pub voxel_size: [f64; 3],
    pub element_count: usize,
    pub node_count: usize,
    pub removed_elements: usize,
    pub iterations: usize,
    /// The temperature at each input mesh vertex, °C.
    pub vertex_temperature: Vec<f64>,
}

/// Solves a steady heat-conduction study on `mesh`. `cancel` and `progress` as in [`crate::solve`].
/// A heat study solved: its voxel model and each node's temperature (°C), with the solver's
/// iterations and the heat put in (W).
pub(crate) struct Temperatures {
    pub(crate) model: crate::Model,
    pub(crate) t: Vec<f64>,
    pub(crate) iterations: usize,
    pub(crate) heat_in: f64,
}

/// Solves a heat study to its node temperatures.
pub(crate) fn temperatures(
    mesh: &Mesh,
    study: &ThermalStudy,
    cancel: &AtomicBool,
    progress: &mut dyn FnMut(Progress),
) -> Result<Temperatures, SimError> {
    if !(study.conductivity.is_finite() && study.conductivity > 0.0) {
        return Err(SimError::InvalidMaterial("thermal conductivity must be positive".into()));
    }
    if let Some(c) = &study.convection
        && !(c.coefficient.is_finite()
            && c.coefficient >= 0.0
            && c.air_celsius.is_finite()
            && (0.0..=1.0).contains(&c.emissivity)
            && c.coefficient + c.emissivity > 0.0)
    {
        return Err(SimError::InvalidStudy("the air needs a film coefficient or an emissivity (0 to 1), and a finite temperature".into()));
    }
    if study.temperatures.is_empty() && study.convection.is_none() {
        return Err(SimError::NoSupports("hold a face at a temperature or let the air cool the body: with neither there is no steady state".into()));
    }
    if study.temperatures.iter().any(|t| !t.celsius.is_finite() || t.faces.is_empty())
        || study.heat.iter().any(|h| !h.watts.is_finite() || h.faces.is_empty())
    {
        return Err(SimError::InvalidStudy("each temperature and heat needs faces and a finite value".into()));
    }
    // The voxel model, held where a temperature is set (the stress study's supports).
    let mut shape = Study::new(Material { youngs_modulus: 1.0, poisson_ratio: 0.3, yield_strength: None }, vec![], vec![]);
    let held_faces: HashSet<u32> = study.temperatures.iter().flat_map(|t| t.faces.iter().copied()).collect();
    // The faces the air touches: those named, else every face not held.
    let cooled: Vec<u32> = match &study.convection {
        Some(c) if !c.faces.is_empty() => c.faces.clone(),
        Some(_) => mesh.tri_face.iter().copied().collect::<HashSet<_>>().into_iter().filter(|f| !held_faces.contains(f)).collect(),
        None => vec![],
    };
    // With nothing held, the cooled faces anchor the model (every piece the air reaches stays).
    shape.fixed_faces = if held_faces.is_empty() { cooled.clone() } else { held_faces.iter().copied().collect() };
    shape.fixed_faces.sort_unstable();
    for h in &study.heat {
        shape.loads.push(crate::Load::Force { faces: h.faces.clone(), force: [0.0; 3] });
    }
    shape.resolution = study.resolution;
    shape.tolerance = study.tolerance;
    shape.max_iterations = study.max_iterations;
    shape.max_elements = study.max_elements;
    let model = build_model(mesh, &shape, cancel, progress)?;
    let (grid, topo) = (&model.grid, &model.topo);
    let nn = topo.node_grid.len();

    // Held temperatures, each group on the nodes its faces reach (a later group wins a node).
    let mut held = vec![false; nn];
    let mut t = vec![0.0; nn];
    for group in &study.temperatures {
        for n in fixed_nodes(&face_triangles(mesh, &group.faces), grid, topo) {
            held[n as usize] = true;
            t[n as usize] = group.celsius;
        }
    }

    // Heat put in: each face's share by area, spread on the corners of the voxel holding it.
    let mut q = vec![0.0; nn];
    let mut heat_in = 0.0;
    let max_edge = 0.5 * grid.h[0].min(grid.h[1]).min(grid.h[2]);
    for h in &study.heat {
        let tris = face_triangles(mesh, &h.faces);
        let area = |t: &[[f64; 3]; 3]| {
            let n = cross(sub(t[1], t[0]), sub(t[2], t[0]));
            0.5 * dot3(n, n).sqrt()
        };
        let total: f64 = tris.iter().map(area).sum();
        if !(total.is_finite() && total > 0.0) {
            return Err(SimError::InvalidStudy("a heated face has no area".into()));
        }
        for tri in &tris {
            mapping::sample_triangle(tri, max_edge, |p, a| {
                let share = h.watts * a / total;
                for (n, w) in mapping::point_weights(p, grid, topo) {
                    q[n as usize] += w * share;
                }
                heat_in += share;
            });
        }
    }
    // The air: each small piece of a cooled face ties its corners to the air's temperature.
    let mut film: Vec<FilmPiece> = Vec::new();
    let mut areas: Vec<f64> = Vec::new();
    if study.convection.is_some() {
        for tri in &face_triangles(mesh, &cooled) {
            mapping::sample_triangle(tri, max_edge, |p, a| {
                film.push(FilmPiece { conductance: 0.0, weights: mapping::point_weights(p, grid, topo) });
                areas.push(a);
            });
        }
    }
    check(cancel)?;
    progress(Progress { stage: Stage::Solve, fraction: 0.0 });

    // W/(m K) is 1e-3 W/(mm K).
    let ke = conduction(grid.h, study.conductivity * 1e-3);
    // Radiation makes the loss go as T^4: each pass takes each piece's radiation as a film
    // coefficient e sigma (T^2 + Ta^2)(T + Ta) at its temperature from the pass before (exact
    // once they agree), and passes repeat until no temperature moves by a ten-thousandth of a
    // kelvin. Without it, one pass is the answer.
    let (h, air, emissivity) = study.convection.as_ref().map_or((0.0, 0.0, 0.0), |c| (c.coefficient * 1e-6, c.air_celsius, c.emissivity));
    let ta = air + 273.15;
    let held_t = t.clone();
    let mut iterations = 0;
    for pass in 0..60 {
        check(cancel)?;
        let mut qn = q.clone();
        for (piece, &a) in film.iter_mut().zip(&areas) {
            let at = if pass == 0 { air } else { piece.weights.iter().map(|&(n, w)| w * t[n as usize]).sum::<f64>() };
            let tk = at + 273.15;
            // W/(m² K) is 1e-6 W/(mm² K); sigma in W/(m² K^4).
            let radiating = emissivity * 5.670_374e-8 * 1e-6 * (tk * tk + ta * ta) * (tk + ta);
            piece.conductance = (h + radiating) * a;
            for &(n, w) in &piece.weights {
                qn[n as usize] += piece.conductance * air * w;
            }
        }
        // Right-hand side: the heat in, less what the held temperatures drive.
        let mut kt = vec![0.0; nn];
        apply(topo, &ke, &film, None, &held_t, &mut kt);
        let f: Vec<f64> = (0..nn).map(|n| if held[n] { 0.0 } else { qn[n] - kt[n] }).collect();
        let mut free = vec![0.0; nn];
        iterations += pcg(topo, &ke, &film, &held, &f, &mut free, study.tolerance, study.max_iterations, cancel)?;
        let mut moved: f64 = 0.0;
        for n in 0..nn {
            if !held[n] {
                moved = moved.max((free[n] - t[n]).abs());
                t[n] = free[n];
            }
        }
        if emissivity == 0.0 || (pass > 0 && moved < 1e-4) {
            return Ok(Temperatures { model, t, iterations, heat_in });
        }
    }
    Err(SimError::NotConverged { iterations, relative_residual: f64::NAN })
}

pub fn heat(mesh: &Mesh, study: &ThermalStudy, cancel: &AtomicBool, progress: &mut dyn FnMut(Progress)) -> Result<ThermalResults, SimError> {
    let Temperatures { model, t, iterations, heat_in } = temperatures(mesh, study, cancel, progress)?;
    let (grid, topo) = (&model.grid, &model.topo);
    let nn = topo.node_grid.len();
    progress(Progress { stage: Stage::Recover, fraction: 0.0 });

    let (mut lo, mut hi, mut hot) = (f64::INFINITY, f64::NEG_INFINITY, 0);
    for (n, &v) in t.iter().enumerate() {
        lo = lo.min(v);
        if v > hi {
            hi = v;
            hot = n;
        }
    }
    let vertex_temperature =
        mesh.positions.par_iter().map(|&p| mapping::point_weights(p, grid, topo).iter().map(|&(n, w)| w * t[n as usize]).sum()).collect();
    progress(Progress { stage: Stage::Recover, fraction: 1.0 });
    Ok(ThermalResults {
        min_temperature: lo,
        max_temperature: hi,
        max_at: grid.node_position(topo.node_grid[hot]),
        heat_in,
        voxel_size: grid.h,
        element_count: topo.cells.len(),
        node_count: nn,
        removed_elements: model.removed,
        iterations,
        vertex_temperature,
    })
}

/// A box voxel's 8 x 8 conduction matrix for edge lengths `h` (mm) and conductivity `k`
/// (W/(mm K)): `k int grad N_a . grad N_b dV`, exact with 2 x 2 x 2 Gauss points.
fn conduction(h: [f64; 3], k: f64) -> [[f64; 8]; 8] {
    let g = 1.0 / 3f64.sqrt();
    let jac = h[0] * h[1] * h[2] / 8.0;
    let grad = |a: usize, p: [f64; 3]| -> [f64; 3] {
        let s = corner_sign(a);
        let f = |i: usize| 1.0 + s[i] * p[i];
        [s[0] * f(1) * f(2) / 4.0 / h[0], f(0) * s[1] * f(2) / 4.0 / h[1], f(0) * f(1) * s[2] / 4.0 / h[2]]
    };
    let mut m = [[0.0; 8]; 8];
    for gp in 0..8 {
        let p = corner_sign(gp).map(|s| s * g);
        let grads: Vec<[f64; 3]> = (0..8).map(|a| grad(a, p)).collect();
        for (a, row) in m.iter_mut().enumerate() {
            for (b, v) in row.iter_mut().enumerate() {
                *v += k * dot3(grads[a], grads[b]) * jac;
            }
        }
    }
    m
}

/// A small piece of a face the air cools: its conductance to the air (W/K, film coefficient
/// times area) and the voxel corners it sits among, with their weights.
struct FilmPiece {
    conductance: f64,
    weights: Vec<(u32, f64)>,
}

/// `y = K x` over the voxel model and its film to the air, matrix free; rows of `held` nodes
/// are zero when given.
fn apply(topo: &Topology, ke: &[[f64; 8]; 8], film: &[FilmPiece], held: Option<&[bool]>, x: &[f64], y: &mut [f64]) {
    let per_element: Vec<[f64; 8]> = topo
        .elem_nodes
        .par_iter()
        .map(|nodes| {
            let xe = nodes.map(|n| x[n as usize]);
            let mut ye = [0.0; 8];
            for (a, row) in ke.iter().enumerate() {
                ye[a] = row.iter().zip(&xe).map(|(k, v)| k * v).sum();
            }
            ye
        })
        .collect();
    y.par_iter_mut().enumerate().for_each(|(n, yn)| {
        *yn = if held.is_some_and(|h| h[n]) {
            0.0
        } else {
            topo.node_elems[n].iter().enumerate().filter(|(_, e)| **e != NONE).map(|(a, &e)| per_element[e as usize][a]).sum()
        };
    });
    for piece in film {
        let at: f64 = piece.weights.iter().map(|&(n, w)| w * x[n as usize]).sum();
        for &(n, w) in &piece.weights {
            if !held.is_some_and(|h| h[n as usize]) {
                y[n as usize] += piece.conductance * w * at;
            }
        }
    }
}

/// Solves `K x = f` on the nodes not held (Jacobi-preconditioned conjugate gradient); the
/// iterations taken.
#[allow(clippy::too_many_arguments)]
fn pcg(
    topo: &Topology,
    ke: &[[f64; 8]; 8],
    film: &[FilmPiece],
    held: &[bool],
    f: &[f64],
    x: &mut [f64],
    tolerance: f64,
    max_iterations: usize,
    cancel: &AtomicBool,
) -> Result<usize, SimError> {
    let n = f.len();
    let dot = |a: &[f64], b: &[f64]| -> f64 { a.par_iter().zip(b.par_iter()).map(|(p, q)| p * q).sum() };
    let mut diag = vec![0.0; n];
    for (node, elems) in topo.node_elems.iter().enumerate() {
        for (a, &e) in elems.iter().enumerate() {
            if e != NONE {
                diag[node] += ke[a][a];
            }
        }
    }
    for piece in film {
        for &(node, w) in &piece.weights {
            diag[node as usize] += piece.conductance * w * w;
        }
    }
    let inv: Vec<f64> = (0..n).map(|i| if held[i] || diag[i] <= 0.0 { 0.0 } else { 1.0 / diag[i] }).collect();
    x.fill(0.0);
    let mut r = f.to_vec();
    let bnorm = dot(&r, &r).sqrt();
    if bnorm == 0.0 {
        return Ok(0);
    }
    let mut z: Vec<f64> = r.iter().zip(&inv).map(|(a, b)| a * b).collect();
    let mut p = z.clone();
    let mut kp = vec![0.0; n];
    let mut rz = dot(&r, &z);
    let mut rel = 1.0;
    for it in 1..=max_iterations {
        check(cancel)?;
        apply(topo, ke, film, Some(held), &p, &mut kp);
        let pkp = dot(&p, &kp);
        if !(pkp.is_finite() && pkp > 0.0) {
            return Err(SimError::NotConverged { iterations: it, relative_residual: rel });
        }
        let alpha = rz / pkp;
        x.par_iter_mut().zip(p.par_iter()).for_each(|(xi, pi)| *xi += alpha * pi);
        r.par_iter_mut().zip(kp.par_iter()).for_each(|(ri, ki)| *ri -= alpha * ki);
        rel = dot(&r, &r).sqrt() / bnorm;
        if rel <= tolerance {
            return Ok(it);
        }
        z.par_iter_mut().zip(r.par_iter().zip(inv.par_iter())).for_each(|(zi, (ri, di))| *zi = ri * di);
        let rz_new = dot(&r, &z);
        let beta = rz_new / rz;
        rz = rz_new;
        p.par_iter_mut().zip(z.par_iter()).for_each(|(pi, zi)| *pi = zi + beta * *pi);
    }
    Err(SimError::NotConverged { iterations: max_iterations, relative_residual: rel })
}

#[cfg(test)]
// Small dense matrix checks read most clearly with explicit indices, as in `element.rs`.
#[allow(clippy::needless_range_loop)]
mod tests {
    use super::*;

    /// A voxel's conduction matrix: symmetric, each row summing to zero (a uniform temperature
    /// carries no heat), and a unit gradient along x carrying k A per unit length.
    #[test]
    fn the_conduction_matrix_is_consistent() -> Result<(), String> {
        let (h, k) = ([2.0, 3.0, 4.0], 0.05);
        let m = conduction(h, k);
        for a in 0..8 {
            if m[a].iter().sum::<f64>().abs() > 1e-15 {
                return Err(format!("row {a} sums to {}", m[a].iter().sum::<f64>()));
            }
            for b in 0..8 {
                if (m[a][b] - m[b][a]).abs() > 1e-15 {
                    return Err("not symmetric".into());
                }
            }
        }
        // T = x across the box: the +x corners take out k * (h_y h_z) in all.
        let t: Vec<f64> = (0..8).map(|a| if a & 1 != 0 { h[0] } else { 0.0 }).collect();
        let out: f64 = (0..8).filter(|a| a & 1 != 0).map(|a| (0..8).map(|b| m[a][b] * t[b]).sum::<f64>()).sum();
        if (out - k * h[1] * h[2]).abs() > 1e-12 { Err(format!("{out} out, not {}", k * h[1] * h[2])) } else { Ok(()) }
    }
}
