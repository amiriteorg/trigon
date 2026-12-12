//! The lattice itself: D3Q19 populations, regularized BGK collision with a Smagorinsky subgrid
//! model, Guo body forcing, bounce-back on solid cells (half-way, or Bouzidi-interpolated where the
//! wall's place on a link is given) with momentum exchange, and the inlet/outlet of the tunnel.
//!
//! Everything here is in lattice units (cell size 1, time step 1, reference density 1). The
//! populations are stored shifted by their rest weight (`g = f - w`), which keeps `f32` precise:
//! the stored numbers are small deviations, not values near the weights.
//!
//! Streaming is "pull" and fused with collision: a cell gathers the post-collision populations of
//! its upstream neighbours from one buffer, collides, and writes the other buffer. A neighbour that
//! is solid reflects the cell's own opposite population (bounce-back). The lattice is
//! periodic in y and z, and in x unless the tunnel's inlet and outlet are used.

use rayon::prelude::*;

/// Number of discrete velocities.
pub const Q: usize = 19;

/// The D3Q19 velocities: rest, the six faces, the twelve edges.
pub const C: [[i32; 3]; Q] = [
    [0, 0, 0],
    [1, 0, 0],
    [-1, 0, 0],
    [0, 1, 0],
    [0, -1, 0],
    [0, 0, 1],
    [0, 0, -1],
    [1, 1, 0],
    [-1, -1, 0],
    [1, -1, 0],
    [-1, 1, 0],
    [1, 0, 1],
    [-1, 0, -1],
    [1, 0, -1],
    [-1, 0, 1],
    [0, 1, 1],
    [0, -1, -1],
    [0, 1, -1],
    [0, -1, 1],
];

/// The index of the opposite velocity.
pub const OPP: [usize; Q] = [0, 2, 1, 4, 3, 6, 5, 8, 7, 10, 9, 12, 11, 14, 13, 16, 15, 18, 17];

const W0: f32 = 1.0 / 3.0;
const W1: f32 = 1.0 / 18.0;
const W2: f32 = 1.0 / 36.0;
/// The D3Q19 weights.
pub const W: [f32; Q] = [W0, W1, W1, W1, W1, W1, W1, W2, W2, W2, W2, W2, W2, W2, W2, W2, W2, W2, W2];

const CF: [[f32; 3]; Q] = {
    let mut out = [[0.0f32; 3]; Q];
    let mut i = 0;
    while i < Q {
        out[i] = [C[i][0] as f32, C[i][1] as f32, C[i][2] as f32];
        i += 1;
    }
    out
};

const NO_WALL: u32 = u32::MAX;

/// A cell of fluid.
pub const FLUID: u8 = 0;
/// A cell inside the body.
pub const SOLID: u8 = 1;
/// The inlet layer (x = 0) when the tunnel has one.
pub const INLET: u8 = 2;
/// The outlet layer (x = nx - 1) when the tunnel has one.
pub const OUTLET: u8 = 3;

/// What happens at the two x ends of the lattice.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum XBoundary {
    /// Wraps around, like y and z.
    Periodic,
    /// A velocity inlet at x = 0 (flow along +x at this lattice speed) and a constant-pressure
    /// outlet at x = nx - 1, both by Guo's non-equilibrium extrapolation.
    InletOutlet {
        /// The inflow speed, lattice units.
        velocity: f32,
    },
}

/// How the lattice relaxes and what drives it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Params {
    /// The relaxation time of the molecular viscosity: `tau = 3 nu + 1/2`.
    pub tau: f64,
    /// The Smagorinsky constant (0 turns the subgrid model off).
    pub smagorinsky: f64,
    /// A uniform body force per unit volume, lattice units (Guo forcing).
    pub body_force: [f64; 3],
    /// The x ends.
    pub x_boundary: XBoundary,
}

/// What a step measured.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct StepStats {
    /// The force of the fluid on all solid cells, by momentum exchange, lattice units.
    pub force: [f64; 3],
    /// The fastest fluid cell, lattice units.
    pub max_speed: f64,
    /// False when a cell's density or velocity was not a finite number (or density not positive).
    pub finite: bool,
}

impl StepStats {
    fn merge(self, other: StepStats) -> StepStats {
        StepStats {
            force: [self.force[0] + other.force[0], self.force[1] + other.force[1], self.force[2] + other.force[2]],
            max_speed: self.max_speed.max(other.max_speed),
            finite: self.finite && other.finite,
        }
    }
}

/// A box of D3Q19 cells.
pub struct Lattice {
    nx: usize,
    ny: usize,
    nz: usize,
    params: Params,
    flags: Vec<u8>,
    /// Per cell, bit `i` set when the cell upstream along `c_i` is solid (a bounce-back link).
    links: Vec<u32>,
    /// Per cell, its slot in `walls`, or `NO_WALL` (half-way bounce-back on all its links).
    wall_slot: Vec<u32>,
    /// Per slot, where the wall cuts each link: the fraction `q` of the link from the cell centre.
    walls: Vec<[f32; Q]>,
    a: Vec<[f32; Q]>,
    b: Vec<[f32; Q]>,
    steps: u64,
}

/// The constants of the collision, prepared once.
#[derive(Clone, Copy)]
struct Kernel {
    tau: f32,
    /// `18 sqrt(2) Cs^2`, the Smagorinsky term under the root.
    smag: f32,
    force: [f32; 3],
    forced: bool,
}

/// Errors building a lattice.
#[derive(Debug, Clone, PartialEq)]
pub enum LatticeError {
    /// A dimension is too small (at least 3 cells, and 4 along x with an inlet and outlet).
    TooSmall,
    /// The relaxation time is not above 1/2, or a parameter is not finite.
    BadParams,
    /// The solid mask doesn't have one entry per cell.
    MaskSize,
}

impl Lattice {
    /// A lattice at rest in the inflow (or at rest), with the given cells solid (`x + nx (y + ny z)`).
    pub fn new(nx: usize, ny: usize, nz: usize, params: Params, solid: &[bool]) -> Result<Lattice, LatticeError> {
        let min_x = if matches!(params.x_boundary, XBoundary::InletOutlet { .. }) { 4 } else { 3 };
        if nx < min_x || ny < 3 || nz < 3 {
            return Err(LatticeError::TooSmall);
        }
        let finite =
            params.tau.is_finite() && params.smagorinsky.is_finite() && params.smagorinsky >= 0.0 && params.body_force.iter().all(|f| f.is_finite());
        let inflow_ok = match params.x_boundary {
            XBoundary::Periodic => true,
            XBoundary::InletOutlet { velocity } => velocity.is_finite(),
        };
        if !finite || !inflow_ok || params.tau <= 0.5 {
            return Err(LatticeError::BadParams);
        }
        let cells = nx.checked_mul(ny).and_then(|n| n.checked_mul(nz)).ok_or(LatticeError::TooSmall)?;
        if solid.len() != cells {
            return Err(LatticeError::MaskSize);
        }
        let inlet_u = match params.x_boundary {
            XBoundary::Periodic => 0.0,
            XBoundary::InletOutlet { velocity } => velocity,
        };
        let mut flags: Vec<u8> = solid.iter().map(|&s| if s { SOLID } else { FLUID }).collect();
        if let XBoundary::InletOutlet { .. } = params.x_boundary {
            for row in 0..ny * nz {
                let base = row * nx;
                if flags[base] == FLUID {
                    flags[base] = INLET;
                }
                if flags[base + nx - 1] == FLUID {
                    flags[base + nx - 1] = OUTLET;
                }
            }
        }
        let moving = equilibrium(0.0, [inlet_u, 0.0, 0.0]);
        let rest = [0.0f32; Q];
        let a: Vec<[f32; Q]> = flags.iter().map(|&f| if f == SOLID { rest } else { moving }).collect();
        let b = a.clone();
        let mut links = vec![0u32; cells];
        for z in 0..nz {
            for y in 0..ny {
                for x in 0..nx {
                    let n = x + nx * (y + ny * z);
                    if flags[n] == SOLID {
                        continue;
                    }
                    for (i, c) in C.iter().enumerate() {
                        let xs = wrap(x as isize - c[0] as isize, nx);
                        let ys = wrap(y as isize - c[1] as isize, ny);
                        let zs = wrap(z as isize - c[2] as isize, nz);
                        if flags[xs + nx * (ys + ny * zs)] == SOLID {
                            links[n] |= 1 << i;
                        }
                    }
                }
            }
        }
        Ok(Lattice { nx, ny, nz, params, flags, links, wall_slot: vec![NO_WALL; cells], walls: Vec::new(), a, b, steps: 0 })
    }

    /// The lattice's size in cells.
    pub fn dims(&self) -> [usize; 3] {
        [self.nx, self.ny, self.nz]
    }

    /// The steps taken.
    pub fn steps(&self) -> u64 {
        self.steps
    }

    /// The parameters it runs with.
    pub fn params(&self) -> Params {
        self.params
    }

    /// The cell's index.
    pub fn index(&self, x: usize, y: usize, z: usize) -> usize {
        x + self.nx * (y + self.ny * z)
    }

    /// Places the wall on link `i` of fluid cell `n` (the link to the solid cell at `n - c_i`) at
    /// fraction `q` of the link from the cell centre, for interpolated bounce-back (Bouzidi,
    /// Firdaouss & Lallemand 2001). Links left alone have the wall half-way (`q = 1/2`). Returns
    /// false (and changes nothing) when that link isn't a fluid-to-solid link or `q` isn't in (0, 1].
    pub fn set_wall(&mut self, n: usize, i: usize, q: f64) -> bool {
        let Some(&links) = self.links.get(n) else {
            return false;
        };
        if i >= Q || links & (1 << i) == 0 || self.flags[n] != FLUID || !(q > 0.0 && q <= 1.0) {
            return false;
        }
        let slot = if self.wall_slot[n] == NO_WALL {
            self.walls.push([0.5; Q]);
            let slot = (self.walls.len() - 1) as u32;
            self.wall_slot[n] = slot;
            slot
        } else {
            self.wall_slot[n]
        };
        self.walls[slot as usize][i] = q as f32;
        true
    }

    /// The links from fluid cells into solid ones: `(cell, i)` with the solid cell at `cell - c_i`.
    pub fn wall_links(&self) -> Vec<(usize, usize)> {
        let mut out = Vec::new();
        for (n, &l) in self.links.iter().enumerate() {
            if l != 0 && self.flags[n] == FLUID {
                for i in 0..Q {
                    if l & (1 << i) != 0 {
                        out.push((n, i));
                    }
                }
            }
        }
        out
    }

    /// The cell's coordinates.
    pub fn coords(&self, n: usize) -> [usize; 3] {
        [n % self.nx, (n / self.nx) % self.ny, n / (self.nx * self.ny)]
    }

    /// The cell's flag (`FLUID`, `SOLID`, `INLET`, `OUTLET`); out of range reads as solid.
    pub fn flag(&self, n: usize) -> u8 {
        self.flags.get(n).copied().unwrap_or(SOLID)
    }

    /// Density and velocity of a cell (the velocity includes half the body force, as Guo's scheme
    /// defines it). Solid cells read as density 1 at rest.
    pub fn macroscopic(&self, n: usize) -> (f64, [f64; 3]) {
        let (Some(g), Some(&flag)) = (self.a.get(n), self.flags.get(n)) else {
            return (1.0, [0.0; 3]);
        };
        if flag == SOLID {
            return (1.0, [0.0; 3]);
        }
        let (rho_m1, j) = moments(g);
        let rho = 1.0 + rho_m1;
        let f = self.params.body_force;
        (rho, [(j[0] + 0.5 * f[0]) / rho, (j[1] + 0.5 * f[1]) / rho, (j[2] + 0.5 * f[2]) / rho])
    }

    /// The mass in all non-solid cells (sum of densities), summed in f64.
    pub fn total_mass(&self) -> f64 {
        self.a
            .par_iter()
            .zip(self.flags.par_iter())
            .filter(|(_, f)| **f != SOLID)
            .map(|(g, _)| 1.0 + g.iter().map(|&v| f64::from(v)).sum::<f64>())
            .sum()
    }

    /// Advances one time step: stream, bounce back, collide, then the inlet and outlet.
    pub fn step(&mut self) -> StepStats {
        let (nx, ny, nz) = (self.nx, self.ny, self.nz);
        let p = self.params;
        let kernel = Kernel {
            tau: p.tau as f32,
            smag: (18.0 * std::f64::consts::SQRT_2 * p.smagorinsky * p.smagorinsky) as f32,
            force: [p.body_force[0] as f32, p.body_force[1] as f32, p.body_force[2] as f32],
            forced: p.body_force.iter().any(|&f| f != 0.0),
        };
        let a = &self.a;
        let flags = &self.flags;
        let inflow = match p.x_boundary {
            XBoundary::Periodic => None,
            XBoundary::InletOutlet { velocity } => Some(velocity),
        };
        let links = &self.links;
        let wall_slot = &self.wall_slot;
        let walls = &self.walls;
        let stats = self
            .b
            .par_chunks_mut(nx)
            .enumerate()
            // Rows of at least ~8k cells per task: tiny lattices don't drown in scheduling.
            .with_min_len((8192 / nx).max(1))
            .map(|(row, out)| {
                let y = row % ny;
                let z = row / ny;
                let mut src_row = [0usize; Q];
                for (i, c) in C.iter().enumerate() {
                    let ys = wrap(y as isize - c[1] as isize, ny);
                    let zs = wrap(z as isize - c[2] as isize, nz);
                    src_row[i] = (ys + ny * zs) * nx;
                }
                let base = row * nx;
                let mut force = [0.0f32; 3];
                let mut max_u2 = 0.0f32;
                let mut finite = true;
                for (x, cell) in out.iter_mut().enumerate() {
                    let n = base + x;
                    if flags[n] != FLUID {
                        continue;
                    }
                    // The source column for c_x = -1, 0, +1 (x wraps; with an inlet and outlet
                    // fluid cells are never at the ends).
                    let xm = if x == 0 { nx - 1 } else { x - 1 };
                    let xp = if x + 1 == nx { 0 } else { x + 1 };
                    let xsrc = [xp, x, xm];
                    let own = &a[n];
                    let solid_links = links[n];
                    let mut g = [0.0f32; Q];
                    for i in 0..Q {
                        if solid_links & (1 << i) != 0 {
                            // Bounce-back: what left towards the wall (along c_o) comes back along
                            // c_i. Half-way unless the wall's place on the link is known, then
                            // Bouzidi's linear interpolation.
                            let o = OPP[i];
                            let back = own[o];
                            let slot = wall_slot[n];
                            let gi = if slot == NO_WALL {
                                back
                            } else {
                                let q = walls[slot as usize][i];
                                if q < 0.5 {
                                    if solid_links & (1 << o) == 0 {
                                        // The cell beyond, away from the wall, is where c_o pulls from.
                                        let far = a[src_row[o] + xsrc[(C[o][0] + 1) as usize]][o];
                                        2.0 * q * back + (1.0 - 2.0 * q) * far
                                    } else {
                                        back
                                    }
                                } else {
                                    (back + (2.0 * q - 1.0) * own[i]) / (2.0 * q)
                                }
                            };
                            g[i] = gi;
                            // Momentum exchange (Ladd; Mei et al. 2002 for curved walls): the wall took
                            // c_o (f_o out + f_i back).
                            let f = back + gi + 2.0 * W[o];
                            force[0] += f * CF[o][0];
                            force[1] += f * CF[o][1];
                            force[2] += f * CF[o][2];
                        } else {
                            g[i] = a[src_row[i] + xsrc[(C[i][0] + 1) as usize]][i];
                        }
                    }
                    let (u2, ok) = if kernel.forced { collide::<true>(&mut g, &kernel) } else { collide::<false>(&mut g, &kernel) };
                    finite &= ok;
                    if u2 > max_u2 {
                        max_u2 = u2;
                    }
                    *cell = g;
                }
                if let Some(u_in) = inflow {
                    // Guo, Zheng & Shi (2002): equilibrium at the boundary's own macroscopic values
                    // plus the neighbour's non-equilibrium part (post-collision).
                    if flags[base] == INLET {
                        out[0] = if flags[base + 1] == FLUID {
                            let (rho_m1, _, neq) = split(&out[1]);
                            let mut f = equilibrium(rho_m1, [u_in, 0.0, 0.0]);
                            add(&mut f, &neq);
                            f
                        } else {
                            equilibrium(0.0, [u_in, 0.0, 0.0])
                        };
                    }
                    if flags[base + nx - 1] == OUTLET {
                        out[nx - 1] = if flags[base + nx - 2] == FLUID {
                            let (_, u, neq) = split(&out[nx - 2]);
                            // Outflow only: a reversed cell at the outlet would pull fluid in.
                            let u = [u[0].max(0.0), u[1], u[2]];
                            let mut f = equilibrium(0.0, u);
                            add(&mut f, &neq);
                            f
                        } else {
                            equilibrium(0.0, [u_in, 0.0, 0.0])
                        };
                    }
                }
                StepStats {
                    force: [f64::from(force[0]), f64::from(force[1]), f64::from(force[2])],
                    max_speed: f64::from(max_u2).sqrt(),
                    finite: finite && max_u2.is_finite(),
                }
            })
            .reduce(|| StepStats { force: [0.0; 3], max_speed: 0.0, finite: true }, StepStats::merge);
        std::mem::swap(&mut self.a, &mut self.b);
        self.steps += 1;
        stats
    }
}

#[inline(always)]
fn wrap(v: isize, n: usize) -> usize {
    if v < 0 {
        (v + n as isize) as usize
    } else if v as usize >= n {
        v as usize - n
    } else {
        v as usize
    }
}

fn moments(g: &[f32; Q]) -> (f64, [f64; 3]) {
    let mut rho_m1 = 0.0f64;
    let mut j = [0.0f64; 3];
    for (gi, c) in g.iter().zip(CF.iter()) {
        let v = f64::from(*gi);
        rho_m1 += v;
        j[0] += v * f64::from(c[0]);
        j[1] += v * f64::from(c[1]);
        j[2] += v * f64::from(c[2]);
    }
    (rho_m1, j)
}

/// Shifted equilibrium `f_eq - w` at density `1 + rho_m1` and velocity `u` (second order).
#[inline(always)]
fn equilibrium(rho_m1: f32, u: [f32; 3]) -> [f32; Q] {
    let rho = 1.0 + rho_m1;
    let u2 = u[0] * u[0] + u[1] * u[1] + u[2] * u[2];
    let mut out = [0.0f32; Q];
    for i in 0..Q {
        let cu = CF[i][0] * u[0] + CF[i][1] * u[1] + CF[i][2] * u[2];
        out[i] = W[i] * (rho_m1 + rho * (3.0 * cu + 4.5 * cu * cu - 1.5 * u2));
    }
    out
}

/// Density (less one), velocity and the non-equilibrium part of a (force-free) population set.
fn split(g: &[f32; Q]) -> (f32, [f32; 3], [f32; Q]) {
    let (rho_m1, j) = moments(g);
    let rho = 1.0 + rho_m1;
    let u = [(j[0] / rho) as f32, (j[1] / rho) as f32, (j[2] / rho) as f32];
    let eq = equilibrium(rho_m1 as f32, u);
    let mut neq = [0.0f32; Q];
    for i in 0..Q {
        neq[i] = g[i] - eq[i];
    }
    (rho_m1 as f32, u, neq)
}

fn add(f: &mut [f32; Q], d: &[f32; Q]) {
    for (a, b) in f.iter_mut().zip(d.iter()) {
        *a += *b;
    }
}

/// Regularized BGK (Latt & Chopard 2006) with Smagorinsky eddy viscosity and (when `FORCED`) Guo
/// forcing, in place. Returns the cell's squared speed and whether its state is a number.
///
/// Written out per direction pair (`i` and its opposite share the even part of the update and
/// differ in the sign of the odd part), so no time goes into multiplying by the zeros of `c`.
#[inline(always)]
fn collide<const FORCED: bool>(g: &mut [f32; Q], k: &Kernel) -> (f32, bool) {
    let [g0, g1, g2, g3, g4, g5, g6, g7, g8, g9, g10, g11, g12, g13, g14, g15, g16, g17, g18] = *g;
    let rho_m1 = g0 + g1 + g2 + g3 + g4 + g5 + g6 + g7 + g8 + g9 + g10 + g11 + g12 + g13 + g14 + g15 + g16 + g17 + g18;
    let jx = (g1 - g2) + (g7 - g8) + (g9 - g10) + (g11 - g12) + (g13 - g14);
    let jy = (g3 - g4) + (g7 - g8) - (g9 - g10) + (g15 - g16) + (g17 - g18);
    let jz = (g5 - g6) + (g11 - g12) - (g13 - g14) + (g15 - g16) - (g17 - g18);
    // Second moment of the shifted populations.
    let mxx = g1 + g2 + g7 + g8 + g9 + g10 + g11 + g12 + g13 + g14;
    let myy = g3 + g4 + g7 + g8 + g9 + g10 + g15 + g16 + g17 + g18;
    let mzz = g5 + g6 + g11 + g12 + g13 + g14 + g15 + g16 + g17 + g18;
    let mxy = (g7 + g8) - (g9 + g10);
    let mxz = (g11 + g12) - (g13 + g14);
    let myz = (g15 + g16) - (g17 + g18);
    let rho = 1.0 + rho_m1;
    let inv = 1.0 / rho;
    let [fx, fy, fz] = k.force;
    let (ux, uy, uz) = if FORCED { ((jx + 0.5 * fx) * inv, (jy + 0.5 * fy) * inv, (jz + 0.5 * fz) * inv) } else { (jx * inv, jy * inv, jz * inv) };
    let u2 = ux * ux + uy * uy + uz * uz;
    // Non-equilibrium stress: sum c c (f - f_eq).
    let iso = rho_m1 * (1.0 / 3.0);
    let pxx = mxx - iso - rho * ux * ux;
    let pyy = myy - iso - rho * uy * uy;
    let pzz = mzz - iso - rho * uz * uz;
    let pxy = mxy - rho * ux * uy;
    let pxz = mxz - rho * ux * uz;
    let pyz = myz - rho * uy * uz;
    let tau = if k.smag > 0.0 {
        // The strain rate seen by the subgrid model; with Guo forcing the stress needs half the
        // force's contribution back (Krueger 6.3).
        let (sxx, syy, szz, sxy, sxz, syz) = if FORCED {
            (
                pxx + ux * fx,
                pyy + uy * fy,
                pzz + uz * fz,
                pxy + 0.5 * (ux * fy + uy * fx),
                pxz + 0.5 * (ux * fz + uz * fx),
                pyz + 0.5 * (uy * fz + uz * fy),
            )
        } else {
            (pxx, pyy, pzz, pxy, pxz, pyz)
        };
        let q = (sxx * sxx + syy * syy + szz * szz + 2.0 * (sxy * sxy + sxz * sxz + syz * syz)).sqrt();
        0.5 * (k.tau + (k.tau * k.tau + k.smag * q * inv).sqrt())
    } else {
        k.tau
    };
    let omega = 1.0 / tau;
    let keep = 1.0 - omega;
    let src = 1.0 - 0.5 * omega;
    let trace = (pxx + pyy + pzz) * (1.0 / 3.0);
    let u15 = 1.5 * u2;
    let uf = ux * fx + uy * fy + uz * fz;
    // Odd force part: Guo's 3 c.F, less the relaxed first moment -F/2 of f - f_eq that
    // regularization would otherwise drop (so momentum gains exactly F per step, as in BGK).
    let odd_force = src - 0.5 * keep;
    macro_rules! pair {
        ($i:expr, $o:expr, $w:expr, $cu:expr, $ccp:expr, $cf:expr) => {{
            let cu = $cu;
            let mut even = $w * (rho_m1 + rho * (4.5 * cu * cu - u15) + keep * 4.5 * ($ccp - trace));
            let mut odd = $w * rho * 3.0 * cu;
            if FORCED {
                let cf = $cf;
                even += src * $w * (9.0 * cu * cf - 3.0 * uf);
                odd += $w * 3.0 * cf * odd_force;
            }
            g[$i] = even + odd;
            g[$o] = even - odd;
        }};
    }
    pair!(1, 2, W1, ux, pxx, fx);
    pair!(3, 4, W1, uy, pyy, fy);
    pair!(5, 6, W1, uz, pzz, fz);
    pair!(7, 8, W2, ux + uy, pxx + pyy + 2.0 * pxy, fx + fy);
    pair!(9, 10, W2, ux - uy, pxx + pyy - 2.0 * pxy, fx - fy);
    pair!(11, 12, W2, ux + uz, pxx + pzz + 2.0 * pxz, fx + fz);
    pair!(13, 14, W2, ux - uz, pxx + pzz - 2.0 * pxz, fx - fz);
    pair!(15, 16, W2, uy + uz, pyy + pzz + 2.0 * pyz, fy + fz);
    pair!(17, 18, W2, uy - uz, pyy + pzz - 2.0 * pyz, fy - fz);
    // The rest population closes the mass balance in the arithmetic actually used, so f32 rounding
    // doesn't drift the total mass over long runs (it equals the regularized rest value up to
    // rounding: every other term of the update sums to zero over the directions).
    let moving: f32 = g[1..].iter().sum();
    g[0] = rho_m1 - moving;
    let ok = rho > 0.0 && u2.is_finite();
    (u2, ok)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn weights_and_velocities_are_d3q19() -> Result<(), String> {
        let sum: f32 = W.iter().sum();
        if (sum - 1.0).abs() > 1e-6 {
            return Err(format!("weights sum to {sum}"));
        }
        for i in 0..Q {
            let o = OPP[i];
            if (0..3).any(|d| C[i][d] != -C[o][d]) {
                return Err(format!("{i} and {o} aren't opposite"));
            }
        }
        // Second moment of the weights is cs^2 = 1/3 on the diagonal.
        for a in 0..3 {
            let s: f32 = W.iter().zip(CF.iter()).map(|(w, c)| w * c[a] * c[a]).sum();
            if (s - 1.0 / 3.0).abs() > 1e-6 {
                return Err(format!("second moment {a} is {s}"));
            }
        }
        Ok(())
    }

    #[test]
    fn collision_conserves_mass_and_momentum() -> Result<(), String> {
        let mut g = equilibrium(0.02, [0.05, -0.02, 0.01]);
        // Perturb out of equilibrium.
        for (i, v) in g.iter_mut().enumerate() {
            *v += 1e-3 * ((i as f32) * 0.7).sin();
        }
        let before = moments(&g);
        let k = Kernel { tau: 0.6, smag: 18.0 * 1.414 * 0.01, force: [0.0; 3], forced: false };
        collide::<false>(&mut g, &k);
        let after = moments(&g);
        if (before.0 - after.0).abs() > 1e-6 || (0..3).any(|d| (before.1[d] - after.1[d]).abs() > 1e-6) {
            return Err(format!("{before:?} -> {after:?}"));
        }
        Ok(())
    }
}
