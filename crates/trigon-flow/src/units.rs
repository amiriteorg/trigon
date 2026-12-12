//! Physical units (SI) to lattice units and back.
//!
//! A lattice has cell size 1, time step 1 and reference density 1. Three physical scales fix the
//! conversion: the cell size `dx` (m), the time step `dt` (s) and the fluid's density (kg/m^3).
//! Every other quantity follows by dimensional analysis:
//!
//! | quantity            | physical = lattice x            |
//! |---------------------|---------------------------------|
//! | length              | `dx`                            |
//! | time                | `dt`                            |
//! | velocity            | `dx / dt`                       |
//! | kinematic viscosity | `dx^2 / dt`                     |
//! | density             | `rho`                           |
//! | pressure            | `rho dx^2 / dt^2`               |
//! | force               | `rho dx^4 / dt^2`               |
//!
//! The time step is chosen so the free stream moves at a chosen lattice speed (0.05 by default):
//! `dt = u_lattice dx / U`. That keeps the lattice Mach number `u_lattice / cs` (`cs = 1/sqrt 3`)
//! small, which the method needs (its error grows as Ma^2). The relaxation time follows from the
//! viscosity: `tau = 3 nu_lattice + 1/2`.

use serde::{Deserialize, Serialize};

/// The lattice speed of sound, `1/sqrt(3)`.
pub const CS: f64 = 0.577_350_269_189_625_8;

/// The scales between a lattice and the physical world.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Units {
    /// Cell size, m.
    pub dx: f64,
    /// Time step, s.
    pub dt: f64,
    /// The density that lattice density 1 stands for, kg/m^3.
    pub density: f64,
}

impl Units {
    /// The scales for cell size `dx` (m), with the physical `speed` (m/s) carried at `u_lattice`
    /// cells per step, in a fluid of `density` (kg/m^3).
    pub fn new(dx: f64, speed: f64, u_lattice: f64, density: f64) -> Units {
        Units { dx, dt: u_lattice * dx / speed, density }
    }

    /// m/s to lattice.
    pub fn velocity_to_lattice(&self, v: f64) -> f64 {
        v * self.dt / self.dx
    }

    /// Lattice to m/s.
    pub fn velocity_to_physical(&self, v: f64) -> f64 {
        v * self.dx / self.dt
    }

    /// m^2/s to lattice.
    pub fn viscosity_to_lattice(&self, nu: f64) -> f64 {
        nu * self.dt / (self.dx * self.dx)
    }

    /// Lattice to m^2/s.
    pub fn viscosity_to_physical(&self, nu: f64) -> f64 {
        nu * self.dx * self.dx / self.dt
    }

    /// The force scale `rho dx^4 / dt^2`, N per lattice unit.
    pub fn force_scale(&self) -> f64 {
        self.density * self.dx.powi(4) / (self.dt * self.dt)
    }

    /// Lattice to N.
    pub fn force_to_physical(&self, f: f64) -> f64 {
        f * self.force_scale()
    }

    /// N to lattice.
    pub fn force_to_lattice(&self, f: f64) -> f64 {
        f / self.force_scale()
    }

    /// The pressure scale `rho dx^2 / dt^2`, Pa per lattice unit.
    pub fn pressure_scale(&self) -> f64 {
        self.density * self.dx * self.dx / (self.dt * self.dt)
    }

    /// Lattice pressure to Pa. Lattice pressure is `cs^2 rho`.
    pub fn pressure_to_physical(&self, p: f64) -> f64 {
        p * self.pressure_scale()
    }

    /// Pa to lattice.
    pub fn pressure_to_lattice(&self, p: f64) -> f64 {
        p / self.pressure_scale()
    }

    /// The relaxation time for a kinematic viscosity in m^2/s.
    pub fn tau(&self, nu: f64) -> f64 {
        3.0 * self.viscosity_to_lattice(nu) + 0.5
    }
}
