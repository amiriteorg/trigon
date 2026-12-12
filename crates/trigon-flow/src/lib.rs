//! Trigon's virtual wind tunnel: external flow around a part, in process, in pure Rust.
//!
//! Give it a closed triangle mesh (mm) and a [`Case`] (fluid, free-stream velocity, tunnel size,
//! resolution, how long to run) and [`run`] returns the force on the part, its drag, lift and side
//! coefficients, a pressure coefficient at every mesh vertex for colouring, and velocity and
//! pressure on requested plane slices.
//!
//! # Method
//!
//! The lattice Boltzmann method on a uniform D3Q19 lattice (Krüger et al., *The Lattice Boltzmann
//! Method: Principles and Practice*, Springer 2017, chapters 3, 5, 10):
//!
//! - **Collision**: regularized BGK (Latt & Chopard, "Lattice Boltzmann method with regularized
//!   pre-collision distribution functions", 2006), which projects the non-equilibrium part onto its
//!   stress before relaxing it and is far more stable than plain BGK near `tau = 1/2`. A
//!   Smagorinsky eddy viscosity (Hou, Sterling, Chen & Doolen 1996; Krüger 10.5) is computed locally
//!   from the non-equilibrium stress, so under-resolved flow is damped rather than blowing up.
//! - **Body force** (used for validation): Guo, Zheng & Shi (2002) forcing.
//! - **Body**: the mesh is voxelized (cell centres inside it are solid). Walls are bounce-back:
//!   by default interpolated (Bouzidi, Firdaouss & Lallemand 2001, linear), with the wall where the
//!   surface actually cuts each fluid-to-solid link (found by casting the link against the mesh), so
//!   a curved part isn't a staircase to the flow; or half-way, which puts the wall midway between a
//!   fluid and a solid cell (Krüger 5.3). The force on the body is momentum exchange (Ladd 1994; Mei,
//!   Yu, Shyy & Luo 2002 for curved walls; Krüger 11.4): every link from a fluid cell into the body
//!   transfers `c (f_out + f_back)` per step.
//! - **Tunnel**: the flow runs along the lattice x axis. Inlet (x = 0) is a velocity boundary and the
//!   outlet (x = nx - 1) a constant-pressure boundary with zero-gradient velocity, both by Guo, Zheng
//!   & Shi's non-equilibrium extrapolation (2002). The four sides are periodic: the part sits in a
//!   periodic array of copies, which with the default side padding (2 part lengths each side) is a
//!   small blockage. The part is rotated into the tunnel frame so the free stream can point any way.
//! - **Units**: see [`units`]. The free stream moves at a lattice speed of 0.05 (Ma about 0.09) by
//!   default; the Reynolds number is matched exactly, `Re = U L / nu`, by the lattice viscosity.
//!
//! # Accuracy, honestly
//!
//! Measured with this crate's tests and its `bench` example: plane Poiseuille flow is within 0.3%
//! (L2) of the parabola. A sphere at Re = 50 with 12 cells across its diameter gives a drag
//! coefficient about 8% above the Schiller-Naumann correlation. With 16 cells it is also about 8%,
//! and at Re = 100 about 9%. The excess drops by 1-2% each time the sides or the inlet are moved
//! further out. So at low Reynolds numbers, in a reasonably sized tunnel, expect drag within ~10%.
//!
//! Real CAD parts in air run at `Re = 1e4 ... 1e7`. There, a lattice of a million or so cells is a
//! coarse large-eddy simulation: the boundary layer is not resolved (there is no wall model), so
//! separation points, and with them drag, are approximate. Expect the right flow picture (wake,
//! stagnation, where pressure is high and low) and drag good for comparing design variants with
//! each other, not certification numbers. Thin features under a cell vanish, and sharp edges are
//! only as sharp as the lattice. Slices and vertex pressures are the last time step, not time
//! averages (forces are averaged over the last two flow times). The velocity inlet and pressure
//! outlet reflect sound waves, so at low Re the drag carries a slowly decaying ripple of about 1%.
//!
//! # Cost
//!
//! Memory is about 165 bytes per cell (two `f32` copies of 19 populations, a flag and a link mask).
//! The default budget of a million cells is ~165 MB. Run time scales with cells times steps; the
//! `bench` example times a sphere and a million-cell case.

use std::sync::atomic::{AtomicBool, Ordering};

use serde::{Deserialize, Serialize};

pub mod lbm;
pub mod mesh;
pub mod units;

pub use mesh::Mesh;
pub use units::Units;

/// The most cells any case may ask for (about 5 GB).
pub const HARD_MAX_CELLS: u64 = 32_000_000;

/// The fewest cells across the part's largest dimension.
pub const MIN_CELLS_ACROSS: f64 = 4.0;

/// Lattice speed above which a cell is taken as diverging (well past where the method is valid).
const DIVERGED_SPEED: f64 = 0.5;

/// Why a run didn't produce a result.
#[derive(Clone, Debug, PartialEq)]
pub enum FlowError {
    /// No vertices or no triangles.
    EmptyMesh,
    /// A vertex (its index) has a NaN or infinite coordinate.
    NonFiniteVertex(usize),
    /// A triangle (its index) refers to a vertex that doesn't exist.
    IndexOutOfRange(usize),
    /// The mesh has no extent or no volume.
    DegenerateMesh,
    /// The mesh isn't closed: this many edges aren't shared by exactly two triangles.
    NotWatertight(usize),
    /// Rays through the mesh crossed it an odd number of times (self-intersecting): how many.
    BadInsideOutside(usize),
    /// The free-stream velocity is zero.
    ZeroVelocity,
    /// A case parameter is out of range (which, and why).
    InvalidCase(String),
    /// The lattice would need more cells than allowed.
    BudgetTooLarge {
        /// Cells the case needs.
        cells: u64,
        /// The limit it hit.
        limit: u64,
    },
    /// The part would be resolved by too few cells.
    TooCoarse {
        /// Cells across the part's largest dimension.
        cells_across: f64,
    },
    /// The simulation diverged at this step (a NaN, or a speed far past the lattice's range).
    Unstable {
        /// The step at which it was detected.
        step: u64,
    },
    /// The cancel flag was raised; the run stopped at this step.
    Cancelled {
        /// The step reached.
        step: u64,
    },
}

impl std::fmt::Display for FlowError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            FlowError::EmptyMesh => write!(f, "the mesh is empty"),
            FlowError::NonFiniteVertex(i) => write!(f, "vertex {i} is not a finite point"),
            FlowError::IndexOutOfRange(t) => write!(f, "triangle {t} refers to a vertex that doesn't exist"),
            FlowError::DegenerateMesh => write!(f, "the mesh has no volume"),
            FlowError::NotWatertight(n) => write!(f, "the mesh is not closed ({n} open or non-manifold edges)"),
            FlowError::BadInsideOutside(n) => write!(f, "the mesh's inside can't be told from its outside ({n} rays)"),
            FlowError::ZeroVelocity => write!(f, "the free-stream velocity is zero"),
            FlowError::InvalidCase(why) => write!(f, "invalid case: {why}"),
            FlowError::BudgetTooLarge { cells, limit } => write!(f, "{cells} cells needed, the limit is {limit}"),
            FlowError::TooCoarse { cells_across } => write!(f, "only {cells_across:.1} cells across the part"),
            FlowError::Unstable { step } => write!(f, "the simulation diverged at step {step}"),
            FlowError::Cancelled { step } => write!(f, "cancelled at step {step}"),
        }
    }
}

impl std::error::Error for FlowError {}

/// A fluid's properties.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Fluid {
    /// Density, kg/m^3.
    pub density: f64,
    /// Kinematic viscosity, m^2/s.
    pub kinematic_viscosity: f64,
}

impl Fluid {
    /// Dry air at 20 °C and 1 atm.
    pub const AIR_20C: Fluid = Fluid { density: 1.204, kinematic_viscosity: 1.516e-5 };
    /// Fresh water at 20 °C.
    pub const WATER_20C: Fluid = Fluid { density: 998.2, kinematic_viscosity: 1.004e-6 };
}

/// How much tunnel there is around the part, in multiples of the reference length.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Domain {
    /// In front of the part.
    pub upstream: f64,
    /// Behind it (the wake needs room).
    pub downstream: f64,
    /// On each of the four sides.
    pub lateral: f64,
}

impl Default for Domain {
    fn default() -> Domain {
        Domain { upstream: 2.0, downstream: 6.0, lateral: 2.0 }
    }
}

/// How fine the lattice is.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub enum Resolution {
    /// This many cells across the part's largest dimension.
    CellsAcross(u32),
    /// As fine as fits in this many cells in total.
    CellBudget(u64),
}

/// How long to run.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub enum Duration {
    /// Exactly this many lattice steps (fewer if the drag converges).
    Steps(u64),
    /// This many flow times `L / U` over the reference length (fewer if the drag converges).
    FlowTimes(f64),
}

/// A sampled plane: `samples[0] x samples[1]` points spread over a `width x height` rectangle whose
/// corner is `origin`, spanned by `u_axis` (width) and `v_axis` (height). World frame, mm.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SliceSpec {
    /// A corner of the rectangle, mm.
    pub origin_mm: [f64; 3],
    /// Direction of the width (normalized here).
    pub u_axis: [f64; 3],
    /// Direction of the height (normalized here).
    pub v_axis: [f64; 3],
    /// Width, mm.
    pub width_mm: f64,
    /// Height, mm.
    pub height_mm: f64,
    /// Points along the width and along the height.
    pub samples: [usize; 2],
}

/// The flow on a slice: row-major, `samples[0]` values per row, rows along the height. Points in
/// the part or outside the tunnel have `fluid == false` and zero values.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SliceField {
    /// The slice asked for.
    pub spec: SliceSpec,
    /// Speed, m/s.
    pub speed_m_s: Vec<f32>,
    /// Pressure relative to the free stream, Pa.
    pub pressure_pa: Vec<f32>,
    /// Pressure coefficient `(p - p_inf) / (rho U^2 / 2)`.
    pub cp: Vec<f32>,
    /// Whether the point is in the fluid.
    pub fluid: Vec<bool>,
}

/// A wind-tunnel case.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Case {
    /// The fluid.
    pub fluid: Fluid,
    /// Free-stream velocity, m/s, world frame (the direction the fluid moves).
    pub velocity: [f64; 3],
    /// The world's up: lift is measured along its part perpendicular to the flow.
    pub up: [f64; 3],
    /// Room around the part.
    pub domain: Domain,
    /// Lattice fineness.
    pub resolution: Resolution,
    /// Refuse cases needing more cells than this (at most [`HARD_MAX_CELLS`]).
    pub max_cells: u64,
    /// How long to run.
    pub duration: Duration,
    /// Stop early when the drag, averaged over successive flow times, changes by less than this
    /// fraction twice in a row (after at least five flow times). None runs the full duration.
    pub drag_tolerance: Option<f64>,
    /// Reference area for the coefficients, m^2. None: the frontal (projected) area.
    pub reference_area_m2: Option<f64>,
    /// Reference length for the Reynolds number and the tunnel's size, m. None: the part's largest
    /// dimension.
    pub reference_length_m: Option<f64>,
    /// The free stream's lattice speed (Mach number times `1/sqrt 3`); at most 0.3.
    pub lattice_velocity: f64,
    /// Smagorinsky constant for the subgrid model (0 turns it off).
    pub smagorinsky: f64,
    /// Place the wall where the surface actually cuts each lattice link (Bouzidi interpolated
    /// bounce-back) rather than half-way between cells. More accurate on curved parts.
    pub interpolated_walls: bool,
    /// Planes to sample at the end.
    pub slices: Vec<SliceSpec>,
}

impl Case {
    /// A case with the defaults: 2 lengths of room ahead and to the sides, 6 behind, a million
    /// cells, 30 flow times or 0.5% drag convergence, lattice speed 0.05, Smagorinsky 0.1.
    pub fn new(fluid: Fluid, velocity: [f64; 3]) -> Case {
        Case {
            fluid,
            velocity,
            up: [0.0, 0.0, 1.0],
            domain: Domain::default(),
            resolution: Resolution::CellBudget(1_000_000),
            max_cells: 4_000_000,
            duration: Duration::FlowTimes(30.0),
            drag_tolerance: Some(0.005),
            reference_area_m2: None,
            reference_length_m: None,
            lattice_velocity: 0.05,
            smagorinsky: 0.1,
            interpolated_walls: true,
            slices: Vec::new(),
        }
    }
}

/// The lattice a case runs on.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct LatticeInfo {
    /// Cells along the flow, across, and up.
    pub dims: [usize; 3],
    /// All cells.
    pub cells: u64,
    /// Cells inside the part.
    pub solid_cells: u64,
    /// Cells across the part's largest dimension.
    pub cells_across: f64,
    /// The unit scales.
    pub units: Units,
    /// Free-stream lattice speed.
    pub u_lattice: f64,
    /// Lattice Mach number `u / cs`.
    pub mach: f64,
    /// Lattice kinematic viscosity.
    pub nu_lattice: f64,
    /// Relaxation time of the molecular viscosity.
    pub tau: f64,
    /// Smagorinsky constant used.
    pub smagorinsky: f64,
    /// Steps per flow time `L / U`.
    pub steps_per_flow_time: u64,
    /// Reynolds number `U L / nu` on the reference length.
    pub reynolds: f64,
    /// The same, from lattice quantities: `u (L / dx) / nu_lattice` (equal by construction).
    pub reynolds_lattice: f64,
}

/// Where a run is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Progress {
    /// Steps done.
    pub step: u64,
    /// Steps the run will take at most.
    pub total_steps: u64,
    /// Drag averaged over the last flow time, N.
    pub drag_n: f64,
}

/// What a run found.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct FlowResult {
    /// Force of the fluid on the part, N, world frame (averaged over the last two flow times).
    pub force_n: [f64; 3],
    /// Along the flow, N.
    pub drag_n: f64,
    /// Along `lift_direction`, N.
    pub lift_n: f64,
    /// Along `side_direction`, N.
    pub side_n: f64,
    /// `drag / (q A)`.
    pub drag_coefficient: f64,
    /// `lift / (q A)`.
    pub lift_coefficient: f64,
    /// `side / (q A)`.
    pub side_coefficient: f64,
    /// The free-stream direction (world).
    pub flow_direction: [f64; 3],
    /// Up, made perpendicular to the flow (world).
    pub lift_direction: [f64; 3],
    /// `lift x flow`, completing the frame (world).
    pub side_direction: [f64; 3],
    /// Dynamic pressure `rho U^2 / 2`, Pa.
    pub dynamic_pressure_pa: f64,
    /// Area the coefficients use, m^2.
    pub reference_area_m2: f64,
    /// The part's projected area along the flow, m^2.
    pub frontal_area_m2: f64,
    /// Length the Reynolds number uses, m.
    pub reference_length_m: f64,
    /// The Reynolds number simulated.
    pub reynolds: f64,
    /// The lattice and its parameters.
    pub lattice: LatticeInfo,
    /// Links from fluid into the part (bounce-back links).
    pub wall_links: u64,
    /// Of those, how many have the wall placed where the surface cuts them (interpolated).
    pub walls_located: u64,
    /// Steps taken.
    pub steps: u64,
    /// Physical time simulated, s.
    pub simulated_time_s: f64,
    /// Whether the drag met the tolerance before the duration ran out.
    pub converged: bool,
    /// Drag averaged over each flow time, N.
    pub drag_history_n: Vec<f64>,
    /// Pressure coefficient next to each input vertex (None when no fluid cell is near it).
    pub vertex_cp: Vec<Option<f32>>,
    /// The requested slices.
    pub slices: Vec<SliceField>,
}

fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn norm(a: [f64; 3]) -> f64 {
    dot(a, a).sqrt()
}

fn scale(a: [f64; 3], s: f64) -> [f64; 3] {
    [a[0] * s, a[1] * s, a[2] * s]
}

fn cross(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}

fn invalid(why: &str) -> FlowError {
    FlowError::InvalidCase(why.to_string())
}

/// The tunnel frame: x along the flow, z along up (perpendicular to the flow), y completing it.
#[derive(Clone, Copy)]
struct Frame {
    ex: [f64; 3],
    ey: [f64; 3],
    ez: [f64; 3],
}

impl Frame {
    fn new(flow: [f64; 3], up: [f64; 3]) -> Frame {
        let ex = scale(flow, 1.0 / norm(flow));
        let mut candidates = vec![up, [0.0, 0.0, 1.0], [0.0, 1.0, 0.0], [1.0, 0.0, 0.0]];
        candidates.retain(|c| c.iter().all(|v| v.is_finite()));
        let mut ez = [0.0, 0.0, 1.0];
        for c in candidates {
            let p = [c[0] - dot(c, ex) * ex[0], c[1] - dot(c, ex) * ex[1], c[2] - dot(c, ex) * ex[2]];
            let n = norm(p);
            if n > 1e-3 * norm(c).max(1e-300) {
                ez = scale(p, 1.0 / n);
                break;
            }
        }
        let ey = cross(ez, ex);
        Frame { ex, ey, ez }
    }

    fn to_local(self, p: [f64; 3]) -> [f64; 3] {
        [dot(p, self.ex), dot(p, self.ey), dot(p, self.ez)]
    }

    fn to_world(self, v: [f64; 3]) -> [f64; 3] {
        [
            v[0] * self.ex[0] + v[1] * self.ey[0] + v[2] * self.ez[0],
            v[0] * self.ex[1] + v[1] * self.ey[1] + v[2] * self.ez[1],
            v[0] * self.ex[2] + v[1] * self.ey[2] + v[2] * self.ez[2],
        ]
    }
}

/// A case laid out on its lattice, ready to run.
struct Setup {
    frame: Frame,
    origin: [f64; 3],
    info: LatticeInfo,
    solid: Vec<bool>,
    /// Vertices in lattice coordinates.
    points: Vec<[f64; 3]>,
    checked: mesh::Checked,
    frontal_area_m2: f64,
    reference_length_m: f64,
    total_steps: u64,
}

fn check_case(case: &Case) -> Result<f64, FlowError> {
    let fl = case.fluid;
    if !(fl.density.is_finite() && fl.density > 0.0) {
        return Err(invalid("fluid density must be positive"));
    }
    if !(fl.kinematic_viscosity.is_finite() && fl.kinematic_viscosity > 0.0) {
        return Err(invalid("fluid viscosity must be positive"));
    }
    if case.velocity.iter().any(|v| !v.is_finite()) {
        return Err(invalid("velocity must be finite"));
    }
    let speed = norm(case.velocity);
    if speed == 0.0 {
        return Err(FlowError::ZeroVelocity);
    }
    if !(speed.is_finite() && speed > 0.0) {
        return Err(invalid("velocity must be finite"));
    }
    let d = case.domain;
    if !(d.upstream.is_finite() && d.upstream >= 0.25) {
        return Err(invalid("upstream room must be at least 0.25 lengths"));
    }
    if !(d.downstream.is_finite() && d.downstream >= 0.5) {
        return Err(invalid("downstream room must be at least 0.5 lengths"));
    }
    if !(d.lateral.is_finite() && d.lateral >= 0.25) {
        return Err(invalid("side room must be at least 0.25 lengths"));
    }
    if !(case.lattice_velocity.is_finite() && case.lattice_velocity > 0.0 && case.lattice_velocity <= 0.3) {
        return Err(invalid("lattice velocity must be in (0, 0.3]"));
    }
    if !(case.smagorinsky.is_finite() && (0.0..=1.0).contains(&case.smagorinsky)) {
        return Err(invalid("Smagorinsky constant must be in [0, 1]"));
    }
    match case.duration {
        Duration::Steps(0) => return Err(invalid("at least one step")),
        Duration::FlowTimes(t) if !(t.is_finite() && t > 0.0) => return Err(invalid("flow times must be positive")),
        _ => {}
    }
    if let Some(t) = case.drag_tolerance
        && !(t.is_finite() && t > 0.0)
    {
        return Err(invalid("drag tolerance must be positive"));
    }
    if let Some(a) = case.reference_area_m2
        && !(a.is_finite() && a > 0.0)
    {
        return Err(invalid("reference area must be positive"));
    }
    if let Some(l) = case.reference_length_m
        && !(l.is_finite() && l > 0.0)
    {
        return Err(invalid("reference length must be positive"));
    }
    if case.max_cells > HARD_MAX_CELLS {
        return Err(FlowError::BudgetTooLarge { cells: case.max_cells, limit: HARD_MAX_CELLS });
    }
    for s in &case.slices {
        let finite = s.origin_mm.iter().chain(s.u_axis.iter()).chain(s.v_axis.iter()).all(|v| v.is_finite());
        if !finite || norm(s.u_axis) == 0.0 || norm(s.v_axis) == 0.0 {
            return Err(invalid("slice axes must be finite and non-zero"));
        }
        if !(s.width_mm.is_finite() && s.width_mm > 0.0 && s.height_mm.is_finite() && s.height_mm > 0.0) {
            return Err(invalid("slice size must be positive"));
        }
        if s.samples[0] == 0 || s.samples[1] == 0 || s.samples[0].saturating_mul(s.samples[1]) > 16 << 20 {
            return Err(invalid("slice samples must be 1 to 16M points"));
        }
    }
    Ok(speed)
}

fn grid_dims(extent: [f64; 3], dx: f64) -> ([usize; 3], u64) {
    let dims = [0, 1, 2].map(|d| (extent[d] / dx).ceil().max(1.0) as usize + 1);
    let cells = dims.iter().map(|&n| n as u64).fold(1u64, |a, n| a.saturating_mul(n));
    (dims, cells)
}

fn setup(mesh: &Mesh, case: &Case) -> Result<Setup, FlowError> {
    let speed = check_case(case)?;
    let checked = mesh.check()?;
    let frame = Frame::new(case.velocity, case.up);
    let local: Vec<[f64; 3]> = mesh.positions.iter().map(|p| frame.to_local(scale(*p, 1e-3))).collect();
    let mut lo = [f64::INFINITY; 3];
    let mut hi = [f64::NEG_INFINITY; 3];
    for p in &local {
        for d in 0..3 {
            lo[d] = lo[d].min(p[d]);
            hi[d] = hi[d].max(p[d]);
        }
    }
    let size = [hi[0] - lo[0], hi[1] - lo[1], hi[2] - lo[2]];
    let largest = size[0].max(size[1]).max(size[2]);
    let length = case.reference_length_m.unwrap_or(largest);
    let d = case.domain;
    let dlo = [lo[0] - d.upstream * length, lo[1] - d.lateral * length, lo[2] - d.lateral * length];
    let dhi = [hi[0] + d.downstream * length, hi[1] + d.lateral * length, hi[2] + d.lateral * length];
    let extent = [dhi[0] - dlo[0], dhi[1] - dlo[1], dhi[2] - dlo[2]];
    let limit = case.max_cells;
    let (dx, dims, cells) = match case.resolution {
        Resolution::CellsAcross(n) => {
            if f64::from(n) < MIN_CELLS_ACROSS {
                return Err(FlowError::TooCoarse { cells_across: f64::from(n) });
            }
            let dx = largest / f64::from(n);
            let (dims, cells) = grid_dims(extent, dx);
            if cells > limit {
                return Err(FlowError::BudgetTooLarge { cells, limit });
            }
            (dx, dims, cells)
        }
        Resolution::CellBudget(budget) => {
            if budget > limit {
                return Err(FlowError::BudgetTooLarge { cells: budget, limit });
            }
            let mut dx = (extent[0] * extent[1] * extent[2] / budget.max(1) as f64).cbrt();
            let (mut dims, mut cells) = grid_dims(extent, dx);
            let mut tries = 0;
            while cells > budget && tries < 1000 {
                dx *= 1.005;
                (dims, cells) = grid_dims(extent, dx);
                tries += 1;
            }
            (dx, dims, cells)
        }
    };
    let cells_across = largest / dx;
    if cells_across.is_nan() || cells_across < MIN_CELLS_ACROSS {
        return Err(FlowError::TooCoarse { cells_across });
    }
    let points: Vec<[f64; 3]> = local.iter().map(|p| [(p[0] - dlo[0]) / dx, (p[1] - dlo[1]) / dx, (p[2] - dlo[2]) / dx]).collect();
    let solid = mesh::voxelize(&points, &mesh.triangles, dims).map_err(FlowError::BadInsideOutside)?;
    let solid_cells = solid.iter().filter(|&&s| s).count() as u64;
    if solid_cells == 0 {
        return Err(FlowError::TooCoarse { cells_across });
    }
    let u_lattice = case.lattice_velocity;
    let units = Units::new(dx, speed, u_lattice, case.fluid.density);
    let nu_lattice = units.viscosity_to_lattice(case.fluid.kinematic_viscosity);
    let tau = 3.0 * nu_lattice + 0.5;
    let reynolds = speed * length / case.fluid.kinematic_viscosity;
    let steps_per_flow_time = ((length / dx) / u_lattice).round().max(10.0) as u64;
    let total_steps = match case.duration {
        Duration::Steps(n) => n,
        Duration::FlowTimes(t) => (t * steps_per_flow_time as f64).ceil() as u64,
    };
    let frontal_area_m2 = mesh::frontal_area(&local, &mesh.triangles, 1024);
    let info = LatticeInfo {
        dims,
        cells,
        solid_cells,
        cells_across,
        units,
        u_lattice,
        mach: u_lattice / units::CS,
        nu_lattice,
        tau,
        smagorinsky: case.smagorinsky,
        steps_per_flow_time,
        reynolds,
        reynolds_lattice: u_lattice * (length / dx) / nu_lattice,
    };
    Ok(Setup { frame, origin: dlo, info, solid, points, checked, frontal_area_m2, reference_length_m: length, total_steps })
}

/// Lays the case out without running it: the lattice it would use (size, units, Reynolds number),
/// or why it can't run. Cheap next to [`run`]; useful to show the cost before starting.
pub fn plan(mesh: &Mesh, case: &Case) -> Result<LatticeInfo, FlowError> {
    setup(mesh, case).map(|s| s.info)
}

/// Runs the case without a cancel flag or progress reports.
pub fn simulate(mesh: &Mesh, case: &Case) -> Result<FlowResult, FlowError> {
    run(mesh, case, &AtomicBool::new(false), &mut |_| {})
}

/// Runs the case. `cancel` is checked every step; `progress` is called once per flow time.
pub fn run(mesh: &Mesh, case: &Case, cancel: &AtomicBool, progress: &mut dyn FnMut(&Progress)) -> Result<FlowResult, FlowError> {
    let s = setup(mesh, case)?;
    let info = s.info;
    let [nx, ny, nz] = info.dims;
    let params = lbm::Params {
        tau: info.tau,
        smagorinsky: case.smagorinsky,
        body_force: [0.0; 3],
        x_boundary: lbm::XBoundary::InletOutlet { velocity: info.u_lattice as f32 },
    };
    let mut lattice = lbm::Lattice::new(nx, ny, nz, params, &s.solid).map_err(|e| invalid(&format!("lattice: {e:?}")))?;
    let links = lattice.wall_links();
    let mut walls_located = 0u64;
    if case.interpolated_walls {
        let fractions = mesh::wall_fractions(&s.points, &mesh.triangles, info.dims, &links);
        for (&(cell, i), q) in links.iter().zip(fractions) {
            // Keep q off zero: a wall on the node itself is the half-way scheme's worst case.
            if let Some(q) = q
                && lattice.set_wall(cell, i, q.clamp(0.01, 1.0))
            {
                walls_located += 1;
            }
        }
    }
    let window = info.steps_per_flow_time;
    let force_scale = info.units.force_scale();
    let mut windows: Vec<[f64; 3]> = Vec::new();
    let mut acc = [0.0f64; 3];
    let mut in_window = 0u64;
    let mut calm = 0;
    let mut converged = false;
    let mut step = 0u64;
    while step < s.total_steps {
        if cancel.load(Ordering::Relaxed) {
            return Err(FlowError::Cancelled { step });
        }
        let st = lattice.step();
        step += 1;
        let diverged = st.max_speed.is_nan() || st.max_speed >= DIVERGED_SPEED;
        if !st.finite || diverged || st.force.iter().any(|f| !f.is_finite()) {
            return Err(FlowError::Unstable { step });
        }
        for (a, f) in acc.iter_mut().zip(st.force) {
            *a += f;
        }
        in_window += 1;
        if in_window == window {
            let mean = scale(acc, 1.0 / window as f64);
            windows.push(mean);
            acc = [0.0; 3];
            in_window = 0;
            progress(&Progress { step, total_steps: s.total_steps, drag_n: mean[0] * force_scale });
            if let (Some(tol), [.., prev, last]) = (case.drag_tolerance, windows.as_slice())
                && windows.len() >= 5
            {
                if (last[0] - prev[0]).abs() <= tol * last[0].abs() {
                    calm += 1;
                } else {
                    calm = 0;
                }
                if calm >= 2 {
                    converged = true;
                    break;
                }
            }
        }
    }
    let force_lattice = match windows.as_slice() {
        [] => scale(acc, 1.0 / in_window.max(1) as f64),
        [only] => *only,
        [.., a, b] => scale([a[0] + b[0], a[1] + b[1], a[2] + b[2]], 0.5),
    };
    let local_force = scale(force_lattice, force_scale);
    let force_n = s.frame.to_world(local_force);
    let fluid = case.fluid;
    let speed = norm(case.velocity);
    let q = 0.5 * fluid.density * speed * speed;
    let area = case.reference_area_m2.unwrap_or(s.frontal_area_m2);
    let coefficient = |f: f64| if area > 0.0 { f / (q * area) } else { 0.0 };

    let field = Field::new(&lattice, info);
    let vertex_cp = vertex_cp(&field, &s, mesh);
    let slices = case.slices.iter().map(|spec| slice(&field, &s, spec)).collect();

    Ok(FlowResult {
        force_n,
        drag_n: local_force[0],
        lift_n: local_force[2],
        side_n: local_force[1],
        drag_coefficient: coefficient(local_force[0]),
        lift_coefficient: coefficient(local_force[2]),
        side_coefficient: coefficient(local_force[1]),
        flow_direction: s.frame.ex,
        lift_direction: s.frame.ez,
        side_direction: s.frame.ey,
        dynamic_pressure_pa: q,
        reference_area_m2: area,
        frontal_area_m2: s.frontal_area_m2,
        reference_length_m: s.reference_length_m,
        reynolds: info.reynolds,
        lattice: info,
        wall_links: links.len() as u64,
        walls_located,
        steps: step,
        simulated_time_s: step as f64 * info.units.dt,
        converged,
        drag_history_n: windows.iter().map(|w| w[0] * force_scale).collect(),
        vertex_cp,
        slices,
    })
}

/// The final macroscopic fields, for sampling.
struct Field<'a> {
    lattice: &'a lbm::Lattice,
    dims: [usize; 3],
    /// Free-stream density: the mean over the first fluid layer behind the inlet.
    rho_inf: f64,
    u_lattice: f64,
}

impl Field<'_> {
    fn new(lattice: &lbm::Lattice, info: LatticeInfo) -> Field<'_> {
        let [_, ny, nz] = info.dims;
        let mut sum = 0.0;
        let mut count = 0usize;
        for z in 0..nz {
            for y in 0..ny {
                let n = lattice.index(1, y, z);
                if lattice.flag(n) == lbm::FLUID {
                    sum += lattice.macroscopic(n).0;
                    count += 1;
                }
            }
        }
        let rho_inf = if count > 0 { sum / count as f64 } else { 1.0 };
        Field { lattice, dims: info.dims, rho_inf, u_lattice: info.u_lattice }
    }

    fn cell(&self, x: i64, y: i64, z: i64) -> Option<usize> {
        let [nx, ny, nz] = self.dims;
        if x < 0 || y < 0 || z < 0 || x >= nx as i64 || y >= ny as i64 || z >= nz as i64 {
            return None;
        }
        let n = self.lattice.index(x as usize, y as usize, z as usize);
        (self.lattice.flag(n) != lbm::SOLID).then_some(n)
    }

    fn cp(&self, rho: f64) -> f64 {
        (rho - self.rho_inf) * units::CS * units::CS / (0.5 * self.rho_inf * self.u_lattice * self.u_lattice)
    }

    /// Trilinear density and velocity at a lattice point over the fluid cells around it.
    fn sample(&self, p: [f64; 3]) -> Option<(f64, [f64; 3])> {
        let base = [p[0].floor(), p[1].floor(), p[2].floor()];
        let t = [p[0] - base[0], p[1] - base[1], p[2] - base[2]];
        let mut wsum = 0.0;
        let mut rho = 0.0;
        let mut u = [0.0; 3];
        for corner in 0..8 {
            let o = [corner & 1, (corner >> 1) & 1, (corner >> 2) & 1];
            let mut w = 1.0;
            for d in 0..3 {
                w *= if o[d] == 1 { t[d] } else { 1.0 - t[d] };
            }
            if w <= 0.0 {
                continue;
            }
            let Some(n) = self.cell(base[0] as i64 + o[0] as i64, base[1] as i64 + o[1] as i64, base[2] as i64 + o[2] as i64) else {
                continue;
            };
            let (r, v) = self.lattice.macroscopic(n);
            wsum += w;
            rho += w * r;
            for d in 0..3 {
                u[d] += w * v[d];
            }
        }
        (wsum > 1e-9).then(|| (rho / wsum, scale(u, 1.0 / wsum)))
    }
}

fn vertex_cp(field: &Field, s: &Setup, mesh: &Mesh) -> Vec<Option<f32>> {
    (0..mesh.positions.len())
        .map(|i| {
            let w = *s.checked.weld.get(i)?;
            let n = s.frame.to_local(*s.checked.normals.get(w)?);
            let p = *s.points.get(i)?;
            let along = |d: f64| [p[0] + d * n[0], p[1] + d * n[1], p[2] + d * n[2]];
            // Pressure one and two cells out along the normal (trilinear over fluid cells), taken
            // linearly back to the wall. Across a boundary layer the pressure barely changes, so this
            // costs nothing there; at a stagnation point it recovers the peak a single sample misses.
            let near = field.sample(along(1.0)).map(|(rho, _)| field.cp(rho));
            let far = field.sample(along(2.0)).map(|(rho, _)| field.cp(rho));
            match (near, far) {
                (Some(a), Some(b)) => return Some((2.0 * a - b) as f32),
                (Some(a), None) => return Some(a as f32),
                _ => {}
            }
            // Thin or tight places: the nearest fluid cell to a point half a cell out.
            let q = along(0.5);
            // The nearest fluid cell to that point, searching up to two cells around it.
            let centre = [q[0].round() as i64, q[1].round() as i64, q[2].round() as i64];
            let mut best: Option<(f64, usize)> = None;
            for dz in -2i64..=2 {
                for dy in -2i64..=2 {
                    for dxx in -2i64..=2 {
                        let c = [centre[0] + dxx, centre[1] + dy, centre[2] + dz];
                        if let Some(cell) = field.cell(c[0], c[1], c[2]) {
                            let d2 = (c[0] as f64 - q[0]).powi(2) + (c[1] as f64 - q[1]).powi(2) + (c[2] as f64 - q[2]).powi(2);
                            if best.is_none_or(|(b, _)| d2 < b) {
                                best = Some((d2, cell));
                            }
                        }
                    }
                }
            }
            best.map(|(_, cell)| field.cp(field.lattice.macroscopic(cell).0) as f32)
        })
        .collect()
}

fn slice(field: &Field, s: &Setup, spec: &SliceSpec) -> SliceField {
    let u_axis = scale(spec.u_axis, 1.0 / norm(spec.u_axis));
    let v_axis = scale(spec.v_axis, 1.0 / norm(spec.v_axis));
    let [nu, nv] = spec.samples;
    let units = s.info.units;
    let count = nu * nv;
    let mut out = SliceField {
        spec: spec.clone(),
        speed_m_s: vec![0.0; count],
        pressure_pa: vec![0.0; count],
        cp: vec![0.0; count],
        fluid: vec![false; count],
    };
    let p_scale = units.pressure_scale();
    for j in 0..nv {
        for i in 0..nu {
            let a = (i as f64 + 0.5) / nu as f64 * spec.width_mm;
            let b = (j as f64 + 0.5) / nv as f64 * spec.height_mm;
            let world_mm = [
                spec.origin_mm[0] + a * u_axis[0] + b * v_axis[0],
                spec.origin_mm[1] + a * u_axis[1] + b * v_axis[1],
                spec.origin_mm[2] + a * u_axis[2] + b * v_axis[2],
            ];
            let local = s.frame.to_local(scale(world_mm, 1e-3));
            let p = [(local[0] - s.origin[0]) / units.dx, (local[1] - s.origin[1]) / units.dx, (local[2] - s.origin[2]) / units.dx];
            let nearest = field.cell(p[0].round() as i64, p[1].round() as i64, p[2].round() as i64);
            let Some((rho, u)) = nearest.and_then(|_| field.sample(p)) else {
                continue;
            };
            let k = i + nu * j;
            out.speed_m_s[k] = units.velocity_to_physical(norm(u)) as f32;
            out.pressure_pa[k] = ((rho - field.rho_inf) * units::CS * units::CS * p_scale) as f32;
            out.cp[k] = field.cp(rho) as f32;
            out.fluid[k] = true;
        }
    }
    out
}
