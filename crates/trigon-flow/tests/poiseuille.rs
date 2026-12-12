//! Acceptance 1: plane Poiseuille flow driven by a body force between two half-way bounce-back
//! walls matches the analytic parabola, and the lattice conserves mass.

mod common;

use common::Got;
use trigon_flow::lbm::{Lattice, Params, XBoundary};

/// Channel of `h` fluid cells between walls at y = 0 and y = h + 1 (cells), periodic in x and z.
fn channel(h: usize, tau: f64, u_max: f64, steps: u64) -> Result<(f64, f64), String> {
    let (nx, ny, nz) = (4, h + 2, 3);
    let nu = (tau - 0.5) / 3.0;
    // u(y) = g / (2 nu) (y - y0)(y1 - y) with the walls half-way: y0 = 0.5, y1 = h + 0.5.
    let hh = h as f64;
    let g = 8.0 * nu * u_max / (hh * hh);
    let mut solid = vec![false; nx * ny * nz];
    for z in 0..nz {
        for x in 0..nx {
            solid[x + nx * ny * z] = true;
            solid[x + nx * (ny - 1 + ny * z)] = true;
        }
    }
    let params = Params { tau, smagorinsky: 0.0, body_force: [g, 0.0, 0.0], x_boundary: XBoundary::Periodic };
    let mut lattice = Lattice::new(nx, ny, nz, params, &solid).map_err(|e| format!("{e:?}"))?;
    let mass0 = lattice.total_mass();
    for _ in 0..steps {
        let st = lattice.step();
        if !st.finite {
            return Err("diverged".into());
        }
    }
    let mass1 = lattice.total_mass();
    let mut err2 = 0.0;
    let mut ref2 = 0.0;
    for y in 1..=h {
        let (_, u) = lattice.macroscopic(lattice.index(1, y, 1));
        let yy = y as f64;
        let exact = g / (2.0 * nu) * (yy - 0.5) * (hh + 0.5 - yy);
        err2 += (u[0] - exact).powi(2);
        ref2 += exact * exact;
    }
    let l2 = (err2 / ref2).sqrt();
    let mass = ((mass1 - mass0) / mass0).abs();
    println!("poiseuille h={h} tau={tau} steps={steps}: L2 relative error {l2:.3e}, mass drift {mass:.3e}");
    Ok((l2, mass))
}

#[test]
fn plane_poiseuille_matches_the_parabola() -> Result<(), String> {
    for tau in [0.6, 0.8, 1.0] {
        let nu = (tau - 0.5) / 3.0;
        let h = 32usize;
        // Run ~ 4 diffusion times h^2 / nu.
        let steps = (4.0 * (h * h) as f64 / nu) as u64;
        let (l2, mass) = channel(h, tau, 0.02, steps)?;
        if l2 > 0.02 {
            return Err(format!("tau {tau}: L2 error {l2} over 2%"));
        }
        if mass > 1e-6 {
            return Err(format!("tau {tau}: mass drift {mass} over 1e-6"));
        }
    }
    Ok(())
}

#[test]
fn a_channel_needs_a_valid_lattice() -> Result<(), String> {
    let params = Params { tau: 0.5, smagorinsky: 0.0, body_force: [0.0; 3], x_boundary: XBoundary::Periodic };
    let bad = Lattice::new(4, 4, 4, params, &[false; 64]);
    if bad.is_ok() {
        return Err("tau = 1/2 was accepted".into());
    }
    let ok = Lattice::new(4, 4, 4, Params { tau: 0.6, ..params }, &[false; 64]).map_err(|e| format!("{e:?}"));
    ok.got().map(|_| ())
}

#[test]
fn interpolated_walls_move_the_parabola() -> Result<(), String> {
    // The same channel with the walls placed a quarter of a link from the first fluid cells
    // (Bouzidi), so the channel is h - 1/2 wide: the profile must follow the narrower parabola.
    let h = 32usize;
    let q = 0.25;
    let (nx, ny, nz) = (4, h + 2, 3);
    let tau = 0.8;
    let nu = (tau - 0.5) / 3.0;
    let (y0, y1) = (1.0 - q, h as f64 + q);
    let width = y1 - y0;
    let g = 8.0 * nu * 0.02 / (width * width);
    let mut solid = vec![false; nx * ny * nz];
    for z in 0..nz {
        for x in 0..nx {
            solid[x + nx * ny * z] = true;
            solid[x + nx * (ny - 1 + ny * z)] = true;
        }
    }
    let params = Params { tau, smagorinsky: 0.0, body_force: [g, 0.0, 0.0], x_boundary: XBoundary::Periodic };
    let mut lattice = Lattice::new(nx, ny, nz, params, &solid).map_err(|e| format!("{e:?}"))?;
    let links = lattice.wall_links();
    for &(cell, i) in &links {
        if !lattice.set_wall(cell, i, q) {
            return Err(format!("couldn't place the wall on link {i} of {cell}"));
        }
    }
    let mass0 = lattice.total_mass();
    let steps = (4.0 * (h * h) as f64 / nu) as u64;
    for _ in 0..steps {
        if !lattice.step().finite {
            return Err("diverged".into());
        }
    }
    let mut err2 = 0.0;
    let mut ref2 = 0.0;
    for y in 1..=h {
        let (_, u) = lattice.macroscopic(lattice.index(1, y, 1));
        let yy = y as f64;
        let exact = g / (2.0 * nu) * (yy - y0) * (y1 - yy);
        err2 += (u[0] - exact).powi(2);
        ref2 += exact * exact;
    }
    let l2 = (err2 / ref2).sqrt();
    let mass = (lattice.total_mass() / mass0 - 1.0).abs();
    // Interpolated bounce-back isn't mass-conserving exactly (Bouzidi et al. 2001); report it.
    println!("poiseuille with Bouzidi walls at q = {q}: {} links, L2 relative error {l2:.3e}, mass drift {mass:.3e}", links.len());
    if l2 > 0.02 {
        return Err(format!("L2 error {l2} over 2%"));
    }
    Ok(())
}
