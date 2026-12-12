//! Matrix-free stiffness product and the Jacobi-preconditioned conjugate gradient solver.

use std::sync::atomic::{AtomicBool, Ordering};

use rayon::prelude::*;

use crate::element::HexElement;
use crate::voxel::{NONE, Topology};
use crate::{Progress, SimError, Stage};

/// `y = K x` without assembling K, in two parallel passes: every element computes its nodal
/// forces `K_e x_e` into `scratch`, then every node sums the forces of its (at most 8) elements.
/// No two threads write the same memory. Rows of fixed nodes are zeroed when `fixed` is given,
/// which keeps the solve on the free degrees of freedom (fixed displacements are zero).
pub(crate) fn apply_stiffness(topo: &Topology, el: &HexElement, fixed: Option<&[bool]>, x: &[f64], y: &mut [f64], scratch: &mut Vec<[f64; 24]>) {
    scratch.resize(topo.elem_nodes.len(), [0.0; 24]);
    scratch.par_iter_mut().zip(topo.elem_nodes.par_iter()).for_each(|(ye, nodes)| {
        let mut xe = [0.0f64; 24];
        for (b, &m) in nodes.iter().enumerate() {
            let m = 3 * m as usize;
            xe[3 * b..3 * b + 3].copy_from_slice(&x[m..m + 3]);
        }
        // K_e is symmetric, so row j is column j: accumulate columns for vectorisation.
        let mut acc = [0.0f64; 24];
        for (row, &s) in el.k.iter().zip(&xe) {
            for (a, k) in acc.iter_mut().zip(row) {
                *a += k * s;
            }
        }
        *ye = acc;
    });
    let scratch = &*scratch;
    y.par_chunks_mut(3).enumerate().for_each(|(n, yn)| {
        let mut acc = [0.0f64; 3];
        if !fixed.is_some_and(|f| f[n]) {
            for (a, &e) in topo.node_elems[n].iter().enumerate() {
                if e != NONE {
                    let ye = &scratch[e as usize];
                    acc[0] += ye[3 * a];
                    acc[1] += ye[3 * a + 1];
                    acc[2] += ye[3 * a + 2];
                }
            }
        }
        yn.copy_from_slice(&acc);
    });
}

/// The diagonal of K.
pub(crate) fn diagonal(topo: &Topology, el: &HexElement) -> Vec<f64> {
    let mut diag = vec![0.0; 3 * topo.node_grid.len()];
    for (n, elems) in topo.node_elems.iter().enumerate() {
        for (a, &e) in elems.iter().enumerate() {
            if e != NONE {
                for d in 0..3 {
                    diag[3 * n + d] += el.k[3 * a + d][3 * a + d];
                }
            }
        }
    }
    diag
}

fn dot(a: &[f64], b: &[f64]) -> f64 {
    a.par_iter().zip(b.par_iter()).map(|(x, y)| x * y).sum()
}

/// Solution statistics.
pub(crate) struct SolveStats {
    pub iterations: usize,
    pub relative_residual: f64,
}

/// Solves `K u = f` on the free degrees of freedom by Jacobi-preconditioned conjugate gradient.
#[allow(clippy::too_many_arguments)]
pub(crate) fn pcg(
    topo: &Topology,
    el: &HexElement,
    fixed: &[bool],
    f: &[f64],
    u: &mut [f64],
    tolerance: f64,
    max_iterations: usize,
    cancel: &AtomicBool,
    progress: &mut dyn FnMut(Progress),
) -> Result<SolveStats, SimError> {
    let ndof = f.len();
    let diag = diagonal(topo, el);
    let inv: Vec<f64> = (0..ndof).map(|i| if fixed[i / 3] || diag[i] <= 0.0 { 0.0 } else { 1.0 / diag[i] }).collect();
    let mut r: Vec<f64> = (0..ndof).map(|i| if fixed[i / 3] { 0.0 } else { f[i] }).collect();
    u.fill(0.0);
    let bnorm = dot(&r, &r).sqrt();
    if bnorm == 0.0 {
        return Ok(SolveStats { iterations: 0, relative_residual: 0.0 });
    }
    let mut z: Vec<f64> = r.iter().zip(&inv).map(|(a, b)| a * b).collect();
    let mut p = z.clone();
    let mut q = vec![0.0; ndof];
    let mut scratch = Vec::new();
    let mut rz = dot(&r, &z);
    let log_target = tolerance.ln();
    let mut rel = 1.0;
    progress(Progress { stage: Stage::Solve, fraction: 0.0 });
    for it in 1..=max_iterations {
        if cancel.load(Ordering::Relaxed) {
            return Err(SimError::Cancelled);
        }
        apply_stiffness(topo, el, Some(fixed), &p, &mut q, &mut scratch);
        let pq = dot(&p, &q);
        if !(pq.is_finite() && pq > 0.0) {
            return Err(SimError::NotConverged { iterations: it, relative_residual: rel });
        }
        let alpha = rz / pq;
        u.par_iter_mut().zip(r.par_iter_mut()).zip(p.par_iter().zip(q.par_iter())).for_each(|((ui, ri), (pi, qi))| {
            *ui += alpha * pi;
            *ri -= alpha * qi;
        });
        rel = dot(&r, &r).sqrt() / bnorm;
        if !rel.is_finite() {
            return Err(SimError::NotConverged { iterations: it, relative_residual: rel });
        }
        if rel <= tolerance {
            progress(Progress { stage: Stage::Solve, fraction: 1.0 });
            return Ok(SolveStats { iterations: it, relative_residual: rel });
        }
        if it % 25 == 0 {
            progress(Progress { stage: Stage::Solve, fraction: (rel.ln() / log_target).clamp(0.0, 1.0) });
        }
        z.par_iter_mut().zip(r.par_iter().zip(inv.par_iter())).for_each(|(zi, (ri, di))| *zi = ri * di);
        let rz_new = dot(&r, &z);
        let beta = rz_new / rz;
        rz = rz_new;
        p.par_iter_mut().zip(z.par_iter()).for_each(|(pi, zi)| *pi = zi + beta * *pi);
    }
    Err(SimError::NotConverged { iterations: max_iterations, relative_residual: rel })
}
