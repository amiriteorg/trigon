//! The 8-node hexahedron with Wilson-Taylor incompatible modes, for a rectangular (box) element.
//!
//! Every voxel has the same size, so one element stiffness serves the whole model. The element
//! carries the 24 nodal displacements plus 9 internal "incompatible" displacement modes
//! (`1 - xi^2`, `1 - eta^2`, `1 - zeta^2` for each of u, v, w; Wilson, Taylor, Doherty and
//! Ghaboussi 1973). The internal modes are condensed out statically, so the assembled system only
//! has nodal unknowns. For a parallelepiped the modes integrate to zero strain on average, so the
//! element passes the patch test without Taylor's correction (Taylor, Beresford and Wilson 1976).
//!
//! Local node `a` (0..8) sits at natural coordinates `(+-1, +-1, +-1)` with bit 0 = x, bit 1 = y,
//! bit 2 = z set meaning +1. Degree of freedom `3 a + d` is node `a`'s displacement along axis `d`.
//! Strain and stress vectors use the order `xx, yy, zz, xy, yz, zx` (engineering shear strain).

// Small dense matrix algebra reads most clearly with explicit row and column indices.
#![allow(clippy::needless_range_loop)]

/// Stiffness and stress-recovery matrices for one box element.
pub(crate) struct HexElement {
    /// Condensed 24 x 24 stiffness (N/mm).
    pub k: [[f64; 24]; 24],
    /// Stress at the element centre from the nodal displacements (MPa per mm).
    pub center_stress: [[f64; 24]; 6],
    /// Stress at each corner, including the recovered incompatible modes.
    pub corner_stress: [[[f64; 24]; 6]; 8],
}

/// The natural coordinates of local node `a`.
pub(crate) fn corner_sign(a: usize) -> [f64; 3] {
    let s = |bit: usize| if a & bit != 0 { 1.0 } else { -1.0 };
    [s(1), s(2), s(4)]
}

/// Isotropic elasticity matrix for Young's modulus `e` and Poisson ratio `nu`.
pub(crate) fn elasticity(e: f64, nu: f64) -> [[f64; 6]; 6] {
    let lambda = e * nu / ((1.0 + nu) * (1.0 - 2.0 * nu));
    let mu = e / (2.0 * (1.0 + nu));
    let mut d = [[0.0; 6]; 6];
    for i in 0..3 {
        for j in 0..3 {
            d[i][j] = lambda;
        }
        d[i][i] = lambda + 2.0 * mu;
        d[i + 3][i + 3] = mu;
    }
    d
}

/// Physical gradient of the trilinear shape function of node `a` at natural point `p`.
fn grad_n(a: usize, p: [f64; 3], h: [f64; 3]) -> [f64; 3] {
    let s = corner_sign(a);
    let f = |i: usize| 1.0 + s[i] * p[i];
    [s[0] * f(1) * f(2) / 8.0 * 2.0 / h[0], f(0) * s[1] * f(2) / 8.0 * 2.0 / h[1], f(0) * f(1) * s[2] / 8.0 * 2.0 / h[2]]
}

/// Physical gradient of incompatible mode `m` (`1 - p[m]^2`) at natural point `p`.
fn grad_mode(m: usize, p: [f64; 3], h: [f64; 3]) -> [f64; 3] {
    let mut g = [0.0; 3];
    g[m] = -2.0 * p[m] * 2.0 / h[m];
    g
}

/// Writes the strain-displacement columns for a scalar field with gradient `g` driving the three
/// displacement components starting at column `col`.
fn put_b<const N: usize>(b: &mut [[f64; N]; 6], col: usize, g: [f64; 3]) {
    b[0][col] = g[0];
    b[1][col + 1] = g[1];
    b[2][col + 2] = g[2];
    b[3][col] = g[1];
    b[3][col + 1] = g[0];
    b[4][col + 1] = g[2];
    b[4][col + 2] = g[1];
    b[5][col] = g[2];
    b[5][col + 2] = g[0];
}

fn b_nodal(p: [f64; 3], h: [f64; 3]) -> [[f64; 24]; 6] {
    let mut b = [[0.0; 24]; 6];
    for a in 0..8 {
        put_b(&mut b, 3 * a, grad_n(a, p, h));
    }
    b
}

fn b_modes(p: [f64; 3], h: [f64; 3]) -> [[f64; 9]; 6] {
    let mut b = [[0.0; 9]; 6];
    for m in 0..3 {
        put_b(&mut b, 3 * m, grad_mode(m, p, h));
    }
    b
}

/// `D * B` for a 6 x N strain-displacement matrix.
fn d_times<const N: usize>(d: &[[f64; 6]; 6], b: &[[f64; N]; 6]) -> [[f64; N]; 6] {
    let mut out = [[0.0; N]; 6];
    for r in 0..6 {
        for c in 0..N {
            out[r][c] = (0..6).map(|k| d[r][k] * b[k][c]).sum();
        }
    }
    out
}

/// Solves `a x = rhs` (a: n x n, rhs: n x m) by Gaussian elimination with partial pivoting.
fn solve_dense(mut a: Vec<Vec<f64>>, mut rhs: Vec<Vec<f64>>) -> Option<Vec<Vec<f64>>> {
    let n = a.len();
    for col in 0..n {
        let pivot = (col..n).max_by(|&i, &j| a[i][col].abs().total_cmp(&a[j][col].abs()))?;
        if a[pivot][col].abs() < 1e-300 || !a[pivot][col].is_finite() {
            return None;
        }
        a.swap(col, pivot);
        rhs.swap(col, pivot);
        for row in col + 1..n {
            let f = a[row][col] / a[col][col];
            for k in col..n {
                a[row][k] -= f * a[col][k];
            }
            for k in 0..rhs[row].len() {
                rhs[row][k] -= f * rhs[col][k];
            }
        }
    }
    for col in (0..n).rev() {
        for k in 0..rhs[col].len() {
            let mut v = rhs[col][k];
            for j in col + 1..n {
                v -= a[col][j] * rhs[j][k];
            }
            rhs[col][k] = v / a[col][col];
        }
    }
    Some(rhs)
}

impl HexElement {
    /// Builds the element for a box of edge lengths `h` (mm) and the given material.
    pub(crate) fn new(h: [f64; 3], e: f64, nu: f64) -> Option<Self> {
        let d = elasticity(e, nu);
        let mut kuu = [[0.0; 24]; 24];
        let mut kua = [[0.0; 9]; 24];
        let mut kaa = [[0.0; 9]; 9];
        let g = 1.0 / 3f64.sqrt();
        let w = h[0] * h[1] * h[2] / 8.0; // det J times the unit Gauss weights.
        for gp in 0..8 {
            let s = corner_sign(gp);
            let p = [s[0] * g, s[1] * g, s[2] * g];
            let bu = b_nodal(p, h);
            let ba = b_modes(p, h);
            let dbu = d_times(&d, &bu);
            let dba = d_times(&d, &ba);
            for i in 0..24 {
                for j in 0..24 {
                    kuu[i][j] += w * (0..6).map(|r| bu[r][i] * dbu[r][j]).sum::<f64>();
                }
                for m in 0..9 {
                    kua[i][m] += w * (0..6).map(|r| bu[r][i] * dba[r][m]).sum::<f64>();
                }
            }
            for m in 0..9 {
                for n in 0..9 {
                    kaa[m][n] += w * (0..6).map(|r| ba[r][m] * dba[r][n]).sum::<f64>();
                }
            }
        }
        // G = Kaa^-1 Kau: the internal modes are alpha = -G u.
        let a: Vec<Vec<f64>> = kaa.iter().map(|r| r.to_vec()).collect();
        let rhs: Vec<Vec<f64>> = (0..9).map(|m| (0..24).map(|i| kua[i][m]).collect()).collect();
        let gm = solve_dense(a, rhs)?;
        let mut k = [[0.0; 24]; 24];
        for i in 0..24 {
            for j in 0..24 {
                k[i][j] = kuu[i][j] - (0..9).map(|m| kua[i][m] * gm[m][j]).sum::<f64>();
            }
        }
        // Symmetrise away round-off.
        for i in 0..24 {
            for j in i + 1..24 {
                let v = 0.5 * (k[i][j] + k[j][i]);
                k[i][j] = v;
                k[j][i] = v;
            }
        }
        let center_stress = d_times(&d, &b_nodal([0.0; 3], h));
        let mut corner_stress = [[[0.0; 24]; 6]; 8];
        for (a, cs) in corner_stress.iter_mut().enumerate() {
            let p = corner_sign(a);
            let bu = b_nodal(p, h);
            let ba = b_modes(p, h);
            let mut b = [[0.0; 24]; 6];
            for r in 0..6 {
                for j in 0..24 {
                    b[r][j] = bu[r][j] - (0..9).map(|m| ba[r][m] * gm[m][j]).sum::<f64>();
                }
            }
            *cs = d_times(&d, &b);
        }
        Some(Self { k, center_stress, corner_stress })
    }
}

/// Von Mises equivalent stress of a stress vector `xx, yy, zz, xy, yz, zx`.
pub(crate) fn von_mises(s: &[f64; 6]) -> f64 {
    let a = s[0] - s[1];
    let b = s[1] - s[2];
    let c = s[2] - s[0];
    (0.5 * (a * a + b * b + c * c) + 3.0 * (s[3] * s[3] + s[4] * s[4] + s[5] * s[5])).max(0.0).sqrt()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn element() -> Result<HexElement, String> {
        HexElement::new([1.0, 1.5, 0.8], 210_000.0, 0.3).ok_or_else(|| "singular".to_string())
    }

    fn apply(k: &[[f64; 24]; 24], u: &[f64; 24]) -> [f64; 24] {
        let mut f = [0.0; 24];
        for i in 0..24 {
            f[i] = (0..24).map(|j| k[i][j] * u[j]).sum();
        }
        f
    }

    #[test]
    fn rigid_motions_are_stress_free() -> Result<(), String> {
        let el = element()?;
        let h = [1.0, 1.5, 0.8];
        let x = |a: usize| {
            let s = corner_sign(a);
            [s[0] * h[0] / 2.0, s[1] * h[1] / 2.0, s[2] * h[2] / 2.0]
        };
        // Three translations and three small rotations.
        let mut modes: Vec<[f64; 24]> = Vec::new();
        for d in 0..3 {
            let mut u = [0.0; 24];
            for a in 0..8 {
                u[3 * a + d] = 1.0;
            }
            modes.push(u);
        }
        for axis in 0..3 {
            let mut u = [0.0; 24];
            for a in 0..8 {
                let p = x(a);
                let (i, j) = ((axis + 1) % 3, (axis + 2) % 3);
                u[3 * a + i] = -p[j];
                u[3 * a + j] = p[i];
            }
            modes.push(u);
        }
        for u in &modes {
            let f = apply(&el.k, u);
            let norm = f.iter().map(|v| v.abs()).fold(0.0, f64::max);
            if norm > 1e-6 {
                return Err(format!("rigid motion produced force {norm}"));
            }
        }
        Ok(())
    }

    #[test]
    fn constant_strain_patch_gives_exact_stress() -> Result<(), String> {
        let el = element()?;
        let h = [1.0, 1.5, 0.8];
        // u = 1e-3 x + 2e-4 y, v = -3e-4 y, w = 5e-4 x.
        let mut u = [0.0; 24];
        for a in 0..8 {
            let s = corner_sign(a);
            let p = [s[0] * h[0] / 2.0, s[1] * h[1] / 2.0, s[2] * h[2] / 2.0];
            u[3 * a] = 1e-3 * p[0] + 2e-4 * p[1];
            u[3 * a + 1] = -3e-4 * p[1];
            u[3 * a + 2] = 5e-4 * p[0];
        }
        let strain = [1e-3, -3e-4, 0.0, 2e-4, 0.0, 5e-4];
        let d = elasticity(210_000.0, 0.3);
        let exact: Vec<f64> = (0..6).map(|r| (0..6).map(|c| d[r][c] * strain[c]).sum()).collect();
        let mut tables = vec![el.center_stress];
        tables.extend(el.corner_stress.iter().copied());
        for t in &tables {
            for r in 0..6 {
                let s: f64 = (0..24).map(|j| t[r][j] * u[j]).sum();
                if (s - exact[r]).abs() > 1e-9 * 210_000.0 {
                    return Err(format!("stress {r}: {s} vs {}", exact[r]));
                }
            }
        }
        Ok(())
    }
}
