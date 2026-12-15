//! Linear buckling: by how much the study's loads could be multiplied before the body buckles,
//! and how it buckles.
//!
//! ## Method
//!
//! The static study is solved first; each element's stress (at its centre) then gives its
//! **geometric stiffness** `K_G = int (grad N)^T sigma (grad N) dV` for each displacement
//! direction, the stiffness the stress adds or takes away as the body bends. The body buckles
//! at the load factors `lambda` with `K phi = lambda (-K_G) phi`. As the stress is constant in
//! each box element, `K_G` is six precomputed 8 x 8 integrals weighted by the element's six
//! stresses, applied matrix free like `K`.
//!
//! The smallest factors are found by subspace iteration, as the natural modes are
//! ([`crate::modal`]): each pass solves `K X' = -K_G X` for every trial vector, projects (`K_r
//! = X'^T (-K_G) X`, `G_r = X'^T (-K_G) X'`) and solves `G_r v = mu K_r v`; the largest `mu` are
//! `1 / lambda` of the smallest factors. A load that only stretches the body has no positive
//! `mu`: it does not buckle.
//!
//! Linear buckling assumes a perfect body: real parts, with their flaws, buckle below it.

use std::sync::atomic::AtomicBool;

use rayon::prelude::*;
use serde::{Deserialize, Serialize};

use crate::element::corner_sign;
use crate::modal::generalised_eigen;
use crate::voxel::{NONE, Topology};
use crate::{Progress, SimError, Stage, Study, check, mapping, solver, static_solution};

/// One way the body buckles.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct BucklingMode {
    /// The study's loads times this buckle it.
    pub factor: f64,
    /// Its shape at each input mesh vertex, the largest movement 1 (sign arbitrary).
    pub vertex_shape: Vec<[f64; 3]>,
}

/// A buckling study's answer: the lowest load factors first.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct BucklingResults {
    pub modes: Vec<BucklingMode>,
    pub voxel_size: [f64; 3],
    pub element_count: usize,
    pub node_count: usize,
    pub iterations: usize,
}

const MAX_PASSES: usize = 60;
const SOLVE_TOLERANCE: f64 = 1e-6;

/// The lowest `count` buckling load factors of `study` (its loads as the reference) on `mesh`;
/// fewer when the higher shapes lie too close together to settle.
pub fn buckling(
    mesh: &crate::Mesh,
    study: &Study,
    count: usize,
    cancel: &AtomicBool,
    progress: &mut dyn FnMut(Progress),
) -> Result<BucklingResults, SimError> {
    if !(1..=crate::MAX_MODES).contains(&count) {
        return Err(SimError::InvalidStudy(format!("ask for 1 to {} buckling modes", crate::MAX_MODES)));
    }
    let sol = static_solution(mesh, study, cancel, progress)?;
    let (grid, topo, fixed, el) = (&sol.model.grid, &sol.model.topo, &sol.model.fixed, &sol.el);
    let nn = topo.node_grid.len();
    let ndof = 3 * nn;

    // Each element's stress at its centre: xx, yy, zz, xy, yz, zx.
    let stress: Vec<[f64; 6]> = topo
        .elem_nodes
        .par_iter()
        .map(|nodes| {
            let mut s = [0.0; 6];
            for (r, row) in el.center_stress.iter().enumerate() {
                for (a, &n) in nodes.iter().enumerate() {
                    for d in 0..3 {
                        s[r] += row[3 * a + d] * sol.u[3 * n as usize + d];
                    }
                }
            }
            s
        })
        .collect();
    let h = integrals(grid.h);
    let g = Geometric { topo, fixed, stress: &stress, h: &h };

    let free = fixed.iter().filter(|&&f| !f).count() * 3;
    let q = (2 * count).min(count + 8).min(free);
    if q < count {
        return Err(SimError::InvalidStudy("the model has fewer free movements than modes asked for".into()));
    }
    let mut seed = 0x9e37_79b9_7f4a_7c15_u64;
    let mut random = move || {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        (seed >> 11) as f64 / (1u64 << 53) as f64 - 0.5
    };
    let mut x: Vec<Vec<f64>> = (0..q).map(|_| (0..ndof).map(|i| if fixed[i / 3] { 0.0 } else { random() }).collect()).collect();
    let mut mu = vec![0.0; q];
    let mut passes = 0;
    let mut change = vec![f64::INFINITY; q];
    for pass in 1..=MAX_PASSES {
        check(cancel)?;
        passes = pass;
        progress(Progress { stage: Stage::Solve, fraction: (pass - 1) as f64 / MAX_PASSES as f64 });
        let y: Vec<Vec<f64>> = x.par_iter().map(|xj| g.apply(xj)).collect();
        let tolerance = SOLVE_TOLERANCE.max(study.tolerance);
        let bar: Vec<Vec<f64>> = y
            .par_iter()
            .map(|yj| {
                let mut u = vec![0.0; ndof];
                solver::pcg(topo, el, fixed, yj, &mut u, tolerance, study.max_iterations, cancel, &mut |_| {}).map(|_| u)
            })
            .collect::<Result<_, _>>()?;
        let gbar: Vec<Vec<f64>> = bar.par_iter().map(|b| g.apply(b)).collect();
        let mut kr = vec![vec![0.0; q]; q];
        let mut gr = vec![vec![0.0; q]; q];
        for i in 0..q {
            for j in i..q {
                let k = 0.5 * (dot(&bar[i], &y[j]) + dot(&bar[j], &y[i]));
                let gg = 0.5 * (dot(&bar[i], &gbar[j]) + dot(&bar[j], &gbar[i]));
                kr[i][j] = k;
                kr[j][i] = k;
                gr[i][j] = gg;
                gr[j][i] = gg;
            }
        }
        let (values, vectors) =
            generalised_eigen(&gr, &kr).ok_or_else(|| SimError::Degenerate("the trial vectors lost independence: try another resolution".into()))?;
        // Largest mu first: the smallest load factors.
        let order: Vec<usize> = (0..q).rev().collect();
        x = order
            .iter()
            .map(|&j| {
                let mut v = vec![0.0; ndof];
                for (i, b) in bar.iter().enumerate() {
                    let c = vectors[i][j];
                    v.iter_mut().zip(b).for_each(|(vk, bk)| *vk += c * bk);
                }
                v
            })
            .collect();
        let values: Vec<f64> = order.iter().map(|&j| values[j]).collect();
        let scale = values[0].abs().max(f64::MIN_POSITIVE);
        change = (0..q).map(|i| if pass > 1 { (values[i] - mu[i]).abs() / scale } else { f64::INFINITY }).collect();
        mu = values;
        if change.iter().take(count).all(|c| *c <= 1e-8) {
            break;
        }
    }
    // Shapes in a tight cluster can take many passes to part: out of passes, the leading ones
    // that have settled (to a millionth) are the answer, and only an unsettled lowest is a
    // failure.
    let found = change.iter().take(count).take_while(|c| **c <= 1e-6).count();
    if found == 0 {
        return Err(SimError::NotConverged { iterations: passes, relative_residual: change[0] });
    }
    // The largest mu must be clearly above zero (a NaN counts as not).
    let scale = mu.iter().map(|m| m.abs()).fold(0.0, f64::max).max(f64::MIN_POSITIVE);
    if mu[0].partial_cmp(&(1e-12 * scale)) != Some(std::cmp::Ordering::Greater) {
        return Err(SimError::InvalidStudy("the loads do not compress the body anywhere it could buckle".into()));
    }
    progress(Progress { stage: Stage::Recover, fraction: 0.0 });
    let modes = (0..found)
        .filter(|&i| mu[i] > 0.0)
        .map(|i| {
            let shape: Vec<[f64; 3]> = mesh
                .positions
                .iter()
                .map(|&p| {
                    let mut d = [0.0; 3];
                    for (n, w) in mapping::point_weights(p, grid, topo) {
                        for (k, dk) in d.iter_mut().enumerate() {
                            *dk += w * x[i][3 * n as usize + k];
                        }
                    }
                    d
                })
                .collect();
            let largest = shape.iter().map(|d| (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt()).fold(0.0, f64::max);
            let scale = if largest > 0.0 { 1.0 / largest } else { 0.0 };
            BucklingMode { factor: 1.0 / mu[i], vertex_shape: shape.into_iter().map(|d| d.map(|v| v * scale)).collect() }
        })
        .collect();
    progress(Progress { stage: Stage::Recover, fraction: 1.0 });
    Ok(BucklingResults { modes, voxel_size: grid.h, element_count: topo.cells.len(), node_count: nn, iterations: passes })
}

fn dot(a: &[f64], b: &[f64]) -> f64 {
    a.iter().zip(b).map(|(x, y)| x * y).sum()
}

/// `int dN_a/dx_i dN_b/dx_j dV` over a box voxel of edges `h`, for i, j in x, y, z (2 x 2 x 2
/// Gauss points, exact for trilinear shape functions).
fn integrals(h: [f64; 3]) -> [[[[f64; 8]; 8]; 3]; 3] {
    let g = 1.0 / 3f64.sqrt();
    let jac = h[0] * h[1] * h[2] / 8.0;
    let grad = |a: usize, p: [f64; 3]| -> [f64; 3] {
        let s = corner_sign(a);
        let f = |i: usize| 1.0 + s[i] * p[i];
        [s[0] * f(1) * f(2) / 4.0 / h[0], f(0) * s[1] * f(2) / 4.0 / h[1], f(0) * f(1) * s[2] / 4.0 / h[2]]
    };
    let mut out = [[[[0.0; 8]; 8]; 3]; 3];
    for gp in 0..8 {
        let p = corner_sign(gp).map(|s| s * g);
        let grads: Vec<[f64; 3]> = (0..8).map(|a| grad(a, p)).collect();
        for (i, row) in out.iter_mut().enumerate() {
            for (j, m) in row.iter_mut().enumerate() {
                for (a, ma) in m.iter_mut().enumerate() {
                    for (b, v) in ma.iter_mut().enumerate() {
                        *v += grads[a][i] * grads[b][j] * jac;
                    }
                }
            }
        }
    }
    out
}

/// `-K_G` of the stressed model, applied matrix free; held nodes are neither moved nor moving.
struct Geometric<'a> {
    topo: &'a Topology,
    fixed: &'a [bool],
    stress: &'a [[f64; 6]],
    h: &'a [[[[f64; 8]; 8]; 3]; 3],
}

impl Geometric<'_> {
    fn apply(&self, x: &[f64]) -> Vec<f64> {
        let per_element: Vec<[f64; 24]> = self
            .topo
            .elem_nodes
            .par_iter()
            .zip(self.stress.par_iter())
            .map(|(nodes, s)| {
                // The stress tensor's rows: xx xy zx / xy yy yz / zx yz zz.
                let t = [[s[0], s[3], s[5]], [s[3], s[1], s[4]], [s[5], s[4], s[2]]];
                let mut a = [[0.0; 8]; 8];
                for (i, ti) in t.iter().enumerate() {
                    for (j, &sij) in ti.iter().enumerate() {
                        if sij != 0.0 {
                            for (ar, hr) in a.iter_mut().zip(&self.h[i][j]) {
                                for (v, hv) in ar.iter_mut().zip(hr) {
                                    *v += sij * hv;
                                }
                            }
                        }
                    }
                }
                let mut ye = [0.0; 24];
                for (p, &np) in nodes.iter().enumerate() {
                    if self.fixed[np as usize] {
                        continue;
                    }
                    for (q, &nq) in nodes.iter().enumerate() {
                        if self.fixed[nq as usize] {
                            continue;
                        }
                        for d in 0..3 {
                            ye[3 * p + d] -= a[p][q] * x[3 * nq as usize + d];
                        }
                    }
                }
                ye
            })
            .collect();
        let mut y = vec![0.0; x.len()];
        y.par_chunks_mut(3).enumerate().for_each(|(n, yn)| {
            for (a, &e) in self.topo.node_elems[n].iter().enumerate() {
                if e != NONE {
                    let ye = &per_element[e as usize];
                    yn[0] += ye[3 * a];
                    yn[1] += ye[3 * a + 1];
                    yn[2] += ye[3 * a + 2];
                }
            }
        });
        y
    }
}
