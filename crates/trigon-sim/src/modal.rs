//! Natural frequencies and mode shapes: `K x = omega^2 M x` on the same voxel model as the
//! static study, held by its fixed faces.
//!
//! ## Method
//!
//! **Subspace iteration** (Bathe & Wilson 1972; Bathe, *Finite Element Procedures*, 2nd ed.,
//! 11.6): q = min(2p, p + 8) trial vectors for p modes. Each pass solves `K X' = M X` (one
//! Jacobi-preconditioned conjugate gradient solve per vector, the static study's own, matrix
//! free), projects onto the vectors (`K_r = X'^T M X`, since `K X' = M X`, and
//! `M_r = X'^T M X'`), solves that small generalised eigenproblem (Cholesky of `M_r`, then
//! cyclic Jacobi rotations) and takes its eigenvectors as the next trial vectors. The lowest p
//! eigenvalues converge first; the pass stops when each changes by less than 1e-8 of itself.
//!
//! The mass is **lumped**: each element's mass, density x volume, an eighth to each corner. It
//! slightly lowers frequencies against a consistent mass, which the stiffness of a voxel model
//! (stair-stepped surfaces aside) roughly offsets; `tests/acceptance.rs` measures a cantilever's
//! first mode against beam theory.

use std::sync::atomic::AtomicBool;

use rayon::prelude::*;
use serde::{Deserialize, Serialize};

use crate::element::HexElement;
use crate::{Progress, SimError, Stage, Study, build_model, check, mapping, solver};

/// One natural mode.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Mode {
    /// Natural frequency, Hz.
    pub frequency_hz: f64,
    /// The mode's shape at each input mesh vertex, scaled so the largest movement is 1 (its sign
    /// is arbitrary).
    pub vertex_shape: Vec<[f64; 3]>,
}

/// The natural modes of a body, lowest first.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ModalResults {
    pub modes: Vec<Mode>,
    /// Voxel edge lengths, mm.
    pub voxel_size: [f64; 3],
    pub element_count: usize,
    pub node_count: usize,
    /// Unsupported stray voxels dropped from the model.
    pub removed_elements: usize,
    /// Subspace passes taken.
    pub iterations: usize,
}

/// The most modes a study can ask for.
pub const MAX_MODES: usize = 20;
const MAX_PASSES: usize = 60;
/// Each pass's solves stop here: the projection is accurate to the square of the trial
/// vectors' error, so the frequencies need far less than a static study's tolerance.
const SOLVE_TOLERANCE: f64 = 1e-6;

/// The lowest `count` natural modes of `mesh` held by `study`'s fixed faces, its material at
/// `density` kg/m³ (the study's loads play no part). `cancel` and `progress` as in [`crate::solve`].
pub fn natural_frequencies(
    mesh: &crate::Mesh,
    study: &Study,
    density: f64,
    count: usize,
    cancel: &AtomicBool,
    progress: &mut dyn FnMut(Progress),
) -> Result<ModalResults, SimError> {
    if !(density.is_finite() && density > 0.0) {
        return Err(SimError::InvalidMaterial("density must be positive".into()));
    }
    if !(1..=MAX_MODES).contains(&count) {
        return Err(SimError::InvalidStudy(format!("ask for 1 to {MAX_MODES} modes")));
    }
    let model = build_model(mesh, study, cancel, progress)?;
    let (grid, topo, fixed) = (&model.grid, &model.topo, &model.fixed);
    let nn = topo.node_grid.len();
    let ndof = 3 * nn;
    let free = fixed.iter().filter(|&&f| !f).count() * 3;
    let q = (2 * count).min(count + 8).min(free);
    if q < count {
        return Err(SimError::InvalidStudy("the model has fewer free movements than modes asked for".into()));
    }
    let el = HexElement::new(grid.h, study.material.youngs_modulus, study.material.poisson_ratio)
        .ok_or_else(|| SimError::Degenerate("singular element stiffness".into()))?;

    // Lumped mass per degree of freedom, tonnes (kg/m³ is 1e-12 t/mm³), none where held.
    let element_mass = density * 1e-12 * grid.h[0] * grid.h[1] * grid.h[2];
    let mut mass = vec![0.0; ndof];
    for nodes in &topo.elem_nodes {
        for &n in nodes {
            for d in 0..3 {
                mass[3 * n as usize + d] += element_mass / 8.0;
            }
        }
    }
    for (n, &held) in fixed.iter().enumerate() {
        if held {
            mass[3 * n..3 * n + 3].fill(0.0);
        }
    }

    // Trial vectors: the mass itself, then pseudo-random mixes (a fixed seed, so a study
    // gives the same answer every time).
    let mut seed = 0x2545_f491_4f6c_dd1d_u64;
    let mut random = move || {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        (seed >> 11) as f64 / (1u64 << 53) as f64 - 0.5
    };
    let mut x: Vec<Vec<f64>> = (0..q).map(|j| mass.iter().map(|&m| if j == 0 { m } else { m * random() }).collect()).collect();

    let mut lambda = vec![0.0; q];
    let mut passes = 0;
    for pass in 1..=MAX_PASSES {
        check(cancel)?;
        passes = pass;
        progress(Progress { stage: Stage::Solve, fraction: (pass - 1) as f64 / MAX_PASSES as f64 });
        // Y = M X; solve K X' = Y.
        // Y = M X, and K X' = Y solved for every vector at once (they are independent).
        let y: Vec<Vec<f64>> = x.iter().map(|xj| xj.iter().zip(&mass).map(|(a, m)| a * m).collect()).collect();
        let tolerance = SOLVE_TOLERANCE.max(study.tolerance);
        let bar: Vec<Vec<f64>> = y
            .par_iter()
            .map(|yj| {
                let mut u = vec![0.0; ndof];
                solver::pcg(topo, &el, fixed, yj, &mut u, tolerance, study.max_iterations, cancel, &mut |_| {}).map(|_| u)
            })
            .collect::<Result<_, _>>()?;
        let mut kr = vec![vec![0.0; q]; q];
        let mut mr = vec![vec![0.0; q]; q];
        for i in 0..q {
            for j in i..q {
                let k = 0.5 * (dot(&bar[i], &y[j]) + dot(&bar[j], &y[i]));
                let m: f64 = bar[i].iter().zip(&bar[j]).zip(&mass).map(|((a, b), w)| a * b * w).sum();
                kr[i][j] = k;
                kr[j][i] = k;
                mr[i][j] = m;
                mr[j][i] = m;
            }
        }
        let (values, vectors) =
            generalised_eigen(&kr, &mr).ok_or_else(|| SimError::Degenerate("the trial vectors lost independence: try another resolution".into()))?;
        x = (0..q)
            .map(|j| {
                let mut v = vec![0.0; ndof];
                for (i, b) in bar.iter().enumerate() {
                    let c = vectors[i][j];
                    for (vk, bk) in v.iter_mut().zip(b) {
                        *vk += c * bk;
                    }
                }
                v
            })
            .collect();
        let settled = pass > 1 && (0..count).all(|i| (values[i] - lambda[i]).abs() <= 1e-8 * values[i].abs());
        lambda = values;
        if settled {
            break;
        }
    }
    if passes == MAX_PASSES {
        return Err(SimError::NotConverged { iterations: passes, relative_residual: f64::NAN });
    }
    check(cancel)?;
    progress(Progress { stage: Stage::Recover, fraction: 0.0 });

    let modes = (0..count)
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
            Mode {
                frequency_hz: lambda[i].max(0.0).sqrt() / (2.0 * std::f64::consts::PI),
                vertex_shape: shape.into_iter().map(|d| d.map(|v| v * scale)).collect(),
            }
        })
        .collect();
    progress(Progress { stage: Stage::Recover, fraction: 1.0 });
    Ok(ModalResults {
        modes,
        voxel_size: grid.h,
        element_count: topo.cells.len(),
        node_count: nn,
        removed_elements: model.removed,
        iterations: passes,
    })
}

fn dot(a: &[f64], b: &[f64]) -> f64 {
    a.iter().zip(b).map(|(x, y)| x * y).sum()
}

/// `K v = lambda M v` for small symmetric `K` and positive definite `M`: eigenvalues ascending,
/// eigenvectors as columns (`vectors[i][j]` is entry i of vector j), M-orthonormal. None when
/// `M` is not positive definite.
pub(crate) fn generalised_eigen(k: &[Vec<f64>], m: &[Vec<f64>]) -> Option<(Vec<f64>, Vec<Vec<f64>>)> {
    let q = k.len();
    // M = L L^T.
    let mut l = vec![vec![0.0; q]; q];
    for i in 0..q {
        for j in 0..=i {
            let s = m[i][j] - (0..j).map(|t| l[i][t] * l[j][t]).sum::<f64>();
            if i == j {
                if !(s > 0.0 && s.is_finite()) {
                    return None;
                }
                l[i][i] = s.sqrt();
            } else {
                l[i][j] = s / l[j][j];
            }
        }
    }
    // A = L^-1 K L^-T: forward substitution on the columns of K, then on the rows.
    let solve_lower = |b: &[f64]| -> Vec<f64> {
        let mut x = vec![0.0; q];
        for i in 0..q {
            x[i] = (b[i] - (0..i).map(|t| l[i][t] * x[t]).sum::<f64>()) / l[i][i];
        }
        x
    };
    let columns: Vec<Vec<f64>> = (0..q).map(|j| solve_lower(&(0..q).map(|i| k[i][j]).collect::<Vec<_>>())).collect();
    // columns[j] is column j of L^-1 K; its transpose's rows are the same vectors.
    let rows: Vec<Vec<f64>> = (0..q).map(|i| solve_lower(&(0..q).map(|j| columns[j][i]).collect::<Vec<_>>())).collect();
    let mut a: Vec<Vec<f64>> = (0..q).map(|i| (0..q).map(|j| 0.5 * (rows[i][j] + rows[j][i])).collect()).collect();
    let (values, z) = jacobi(&mut a);
    // v = L^-T z: back substitution.
    let mut order: Vec<usize> = (0..q).collect();
    order.sort_by(|&p, &r| values[p].total_cmp(&values[r]));
    let mut vectors = vec![vec![0.0; q]; q];
    for (col, &e) in order.iter().enumerate() {
        let mut v = vec![0.0; q];
        for i in (0..q).rev() {
            v[i] = (z[i][e] - ((i + 1)..q).map(|t| l[t][i] * v[t]).sum::<f64>()) / l[i][i];
        }
        for i in 0..q {
            vectors[i][col] = v[i];
        }
    }
    Some((order.iter().map(|&e| values[e]).collect(), vectors))
}

/// Eigenvalues and eigenvectors (columns) of a symmetric matrix by cyclic Jacobi rotations.
fn jacobi(a: &mut [Vec<f64>]) -> (Vec<f64>, Vec<Vec<f64>>) {
    let q = a.len();
    let mut v: Vec<Vec<f64>> = (0..q).map(|i| (0..q).map(|j| if i == j { 1.0 } else { 0.0 }).collect()).collect();
    for _ in 0..100 {
        let off: f64 = (0..q).flat_map(|i| (0..q).filter(move |&j| j != i).map(move |j| (i, j))).map(|(i, j)| a[i][j] * a[i][j]).sum();
        let scale: f64 = (0..q).map(|i| a[i][i] * a[i][i]).sum();
        if off <= 1e-30 * scale.max(1e-300) {
            break;
        }
        for p in 0..q {
            for r in (p + 1)..q {
                if a[p][r] == 0.0 {
                    continue;
                }
                let theta = (a[r][r] - a[p][p]) / (2.0 * a[p][r]);
                let t = theta.signum() / (theta.abs() + (theta * theta + 1.0).sqrt());
                let t = if theta == 0.0 { 1.0 } else { t };
                let c = 1.0 / (t * t + 1.0).sqrt();
                let s = t * c;
                for row in a.iter_mut() {
                    let (x, y) = (row[p], row[r]);
                    row[p] = c * x - s * y;
                    row[r] = s * x + c * y;
                }
                // Rows p and r (p < r), borrowed apart.
                let (upper, lower) = a.split_at_mut(r);
                for (ap, ar) in upper[p].iter_mut().zip(lower[0].iter_mut()) {
                    let (x, y) = (*ap, *ar);
                    *ap = c * x - s * y;
                    *ar = s * x + c * y;
                }
                for row in v.iter_mut() {
                    let (x, y) = (row[p], row[r]);
                    row[p] = c * x - s * y;
                    row[r] = s * x + c * y;
                }
            }
        }
    }
    ((0..q).map(|i| a[i][i]).collect(), v)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A small generalised problem with a known answer: K = diag(2, 12), M = diag(1, 3) has
    /// eigenvalues 2 and 4, and each vector has unit M-norm.
    #[test]
    fn the_small_eigenproblem_is_solved() -> Result<(), String> {
        let k = vec![vec![12.0, 0.0], vec![0.0, 2.0]];
        let m = vec![vec![3.0, 0.0], vec![0.0, 1.0]];
        let (values, vectors) = generalised_eigen(&k, &m).ok_or("no answer")?;
        if (values[0] - 2.0).abs() > 1e-12 || (values[1] - 4.0).abs() > 1e-12 {
            return Err(format!("{values:?}"));
        }
        let norm = |j: usize| (0..2).map(|i| m[i][i] * vectors[i][j] * vectors[i][j]).sum::<f64>();
        if (norm(0) - 1.0).abs() > 1e-12 || (norm(1) - 1.0).abs() > 1e-12 { Err(format!("not M-normal: {vectors:?}")) } else { Ok(()) }
    }

    /// A full symmetric pair: the answer satisfies K v = lambda M v.
    #[test]
    fn a_coupled_pair_satisfies_its_equation() -> Result<(), String> {
        let k = vec![vec![4.0, 1.0, 0.5], vec![1.0, 3.0, 0.2], vec![0.5, 0.2, 5.0]];
        let m = vec![vec![2.0, 0.3, 0.0], vec![0.3, 1.0, 0.1], vec![0.0, 0.1, 1.5]];
        let (values, vectors) = generalised_eigen(&k, &m).ok_or("no answer")?;
        for (j, lam) in values.iter().enumerate() {
            for i in 0..3 {
                let kv: f64 = (0..3).map(|t| k[i][t] * vectors[t][j]).sum();
                let mv: f64 = (0..3).map(|t| m[i][t] * vectors[t][j]).sum();
                if (kv - lam * mv).abs() > 1e-10 {
                    return Err(format!("mode {j}: K v - lambda M v = {}", kv - lam * mv));
                }
            }
        }
        if values.windows(2).all(|w| w[0] <= w[1]) { Ok(()) } else { Err(format!("not ascending: {values:?}")) }
    }
}
