//! # trigon-sim: linear static stress analysis that runs on the device
//!
//! Given a closed triangle mesh of a part, a material, fixed faces and loads on faces, this crate
//! computes the displacement and stress field of a linear-elastic, small-strain, static analysis.
//! It is pure Rust (no external solver, no network, no FFI) so it runs in-process on an iPad.
//! Units are millimetres, newtons and megapascals throughout (1 MPa = 1 N/mm^2).
//!
//! ## Method
//!
//! 1. **Voxelisation.** The body's bounding box is divided into a regular grid of box cells sized
//!    from [`Resolution`]. A cell is part of the model when its centre is inside the mesh, decided
//!    by ray parity along each of the three axes (rays jittered by a tiny irrational offset so they
//!    miss edges and vertices) with a two-of-three majority vote. Cells are box shaped and fit the
//!    bounding box exactly, so box-aligned faces of the part are reproduced exactly; curved and
//!    slanted faces become stair-stepped.
//! 2. **Elements.** Each cell is an 8-node hexahedron with the **Wilson-Taylor incompatible modes**
//!    (Wilson, Taylor, Doherty & Ghaboussi 1973, "Incompatible displacement models"; Taylor,
//!    Beresford & Wilson 1976): nine internal quadratic "bubble" modes, condensed statically, let a
//!    trilinear hex bend. A plain trilinear hex (full 2x2x2 integration) suffers shear locking:
//!    with one element through the thickness of a slender beam it is several times too stiff. The
//!    incompatible-mode element reproduces pure bending exactly for rectangular elements, and its
//!    cost is paid once, because every voxel is the same box and shares one 24x24 stiffness. B-bar
//!    only cures volumetric locking (near-incompressible material) and leaves shear locking, and
//!    "many elements through the thickness" costs the element budget we do not have on a tablet.
//! 3. **Supports and loads.** A fixed face clamps every voxel boundary node within 0.75 of the
//!    smallest voxel edge of the face's triangles (widened to 1.5 if that catches none). Loads are
//!    integrated over the faces' triangles: each triangle is split into pieces smaller than half a
//!    voxel, each piece carries its share of the force (`force * area / total face area`) or of the
//!    pressure (`-p * area * outward normal`), and that share is spread over the active corners of
//!    the voxel holding it with trilinear weights. The total applied force therefore equals the
//!    requested resultant exactly. Face-connected pieces of the voxel model that touch no support
//!    are removed if they hold less than 1% of the elements (stray voxels at thin features), and
//!    the study fails otherwise, because a free piece is a mechanism.
//! 4. **Solution.** `K u = f` is solved by the **conjugate gradient method preconditioned with the
//!    diagonal (Jacobi)** (Hestenes & Stiefel 1952; Saad, *Iterative Methods for Sparse Linear
//!    Systems*, 2nd ed., ch. 9), matrix-free: K is never assembled; each node gathers the rows of
//!    the shared element stiffness from its elements. The product runs in parallel with `rayon`.
//! 5. **Stress recovery.** The incompatible modes are recovered per element; stress is evaluated
//!    at the element centre (reported per element) and at each corner, and corner stresses are
//!    averaged at the nodes (the field shown in colour, and the reported maximum). Reactions are
//!    `K u - f` at the fixed nodes.
//!
//! ## Accuracy and limits
//!
//! - Linear elasticity, small strains, isotropic material, static loads. No contact, plasticity,
//!   buckling, large deflection or dynamics. A safety factor above 1 is not a design approval.
//! - Geometry is approximated by voxels: walls thinner than about one voxel can vanish or become
//!   disconnected, and stair steps on curved or slanted faces raise local stresses. Refine with a
//!   smaller [`Resolution`] and compare.
//! - Fixed supports are fully rigid, which creates stress concentrations at their edges (real
//!   singularities in elasticity: the peak there grows with refinement). Judge peaks at clamps and
//!   at sharp re-entrant corners with care; stresses a voxel or two away are reliable.
//! - The Jacobi preconditioner needs more iterations for slender or very fine models (roughly
//!   proportional to the number of voxels along the longest load path).
//! - Supports are checked only as a whole: if every fixed node lies on one line the study fails,
//!   but a separate piece held only along a line is not detected (the solve then usually fails
//!   to converge).
//! - Measured by `tests/acceptance.rs` (100 x 10 x 10 mm steel bar, 1 mm voxels, 10 000
//!   elements): uniaxial mid-length stress equals F/A to 2e-10; cantilever tip deflection is 0.3%
//!   above P L^3 / 3 E I (shear deformation, which beam theory ignores, accounts for most of it),
//!   and the peak von Mises stress, at the clamped edge, is 12% above M c / I because of the clamp
//!   singularity. With 5 mm voxels (80 elements, two through the depth) the deflection is still
//!   within 0.3%.

mod buckling;
mod element;
mod mapping;
mod modal;
mod solver;
mod thermal;
mod voxel;

use std::collections::{BTreeSet, HashSet};
use std::fmt;
use std::sync::atomic::{AtomicBool, Ordering};

use rayon::prelude::*;
use serde::{Deserialize, Serialize};

use crate::element::{HexElement, von_mises};
use crate::mapping::{cross, dot3, sub};
use crate::voxel::{Grid, NONE, Topology};

pub use crate::buckling::{BucklingMode, BucklingResults, buckling};
pub use crate::modal::{MAX_MODES, ModalResults, Mode, natural_frequencies};
pub use crate::thermal::{Convection, FaceHeat, FaceTemperature, ThermalResults, ThermalStudy, Transient, heat};

/// A closed, watertight triangle mesh of the body. Each triangle is tagged with its CAD face id.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Mesh {
    /// Vertex positions, mm.
    pub positions: Vec<[f64; 3]>,
    /// Vertex indices of each triangle.
    pub triangles: Vec<[u32; 3]>,
    /// CAD face id of each triangle (same length as `triangles`).
    pub tri_face: Vec<u32>,
}

/// An isotropic linear-elastic material.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Material {
    /// Young's modulus, MPa.
    pub youngs_modulus: f64,
    /// Poisson ratio, in (-1, 0.5).
    pub poisson_ratio: f64,
    /// Yield strength, MPa, for the safety factor.
    pub yield_strength: Option<f64>,
}

/// Typical engineering materials, from handbooks: name, Young's modulus (MPa), Poisson ratio,
/// yield strength (MPa; grey cast iron's tensile strength, as it does not yield), density
/// (kg/m³).
const MATERIALS: [(&str, f64, f64, f64, f64); 14] = [
    ("steel", 210_000.0, 0.30, 250.0, 7850.0),
    ("stainless", 193_000.0, 0.29, 215.0, 8000.0),
    ("aluminium", 69_000.0, 0.33, 276.0, 2700.0),
    ("aluminium_7075", 71_700.0, 0.33, 503.0, 2810.0),
    ("titanium", 114_000.0, 0.34, 880.0, 4430.0),
    ("brass", 97_000.0, 0.31, 310.0, 8500.0),
    ("copper", 117_000.0, 0.34, 70.0, 8960.0),
    ("cast_iron", 110_000.0, 0.26, 200.0, 7200.0),
    ("abs", 2_300.0, 0.35, 40.0, 1050.0),
    ("pla", 3_500.0, 0.36, 60.0, 1240.0),
    ("petg", 2_100.0, 0.38, 50.0, 1270.0),
    ("nylon", 2_700.0, 0.39, 70.0, 1140.0),
    ("polycarbonate", 2_400.0, 0.37, 62.0, 1200.0),
    ("acetal", 2_900.0, 0.35, 65.0, 1410.0),
];

/// Thermal conductivity, W/(m K), of the materials above, at room temperature.
const CONDUCTIVITY: [(&str, f64); 14] = [
    ("steel", 50.0),
    ("stainless", 16.0),
    ("aluminium", 167.0),
    ("aluminium_7075", 130.0),
    ("titanium", 7.0),
    ("brass", 109.0),
    ("copper", 390.0),
    ("cast_iron", 52.0),
    ("abs", 0.17),
    ("pla", 0.13),
    ("petg", 0.2),
    ("nylon", 0.25),
    ("polycarbonate", 0.2),
    ("acetal", 0.31),
];

/// Specific heat, J/(kg K), of the materials above, at room temperature.
const SPECIFIC_HEAT: [(&str, f64); 14] = [
    ("steel", 490.0),
    ("stainless", 500.0),
    ("aluminium", 897.0),
    ("aluminium_7075", 960.0),
    ("titanium", 526.0),
    ("brass", 380.0),
    ("copper", 385.0),
    ("cast_iron", 460.0),
    ("abs", 1400.0),
    ("pla", 1800.0),
    ("petg", 1200.0),
    ("nylon", 1700.0),
    ("polycarbonate", 1200.0),
    ("acetal", 1460.0),
];

/// Linear thermal expansion, per kelvin, of the materials above, at room temperature.
const EXPANSION: [(&str, f64); 14] = [
    ("steel", 12e-6),
    ("stainless", 17.3e-6),
    ("aluminium", 23.1e-6),
    ("aluminium_7075", 23.6e-6),
    ("titanium", 8.6e-6),
    ("brass", 19e-6),
    ("copper", 17e-6),
    ("cast_iron", 10.8e-6),
    ("abs", 90e-6),
    ("pla", 68e-6),
    ("petg", 60e-6),
    ("nylon", 95e-6),
    ("polycarbonate", 65e-6),
    ("acetal", 110e-6),
];

impl Material {
    /// The engineering materials a study can name, as [`Material::named`] takes them.
    pub fn names() -> Vec<&'static str> {
        MATERIALS.iter().map(|m| m.0).collect()
    }

    fn entry(name: &str) -> Option<&'static (&'static str, f64, f64, f64, f64)> {
        let name = if name == "aluminum" { "aluminium" } else { name };
        MATERIALS.iter().find(|m| m.0 == name)
    }

    /// A typical engineering material by name (handbook modulus, Poisson ratio and yield).
    pub fn named(name: &str) -> Option<Material> {
        Self::entry(name).map(|&(_, e, nu, y, _)| Material { youngs_modulus: e, poisson_ratio: nu, yield_strength: Some(y) })
    }

    /// The thermal conductivity, W/(m K), of a material [`Material::named`] knows (handbook
    /// values at room temperature).
    pub fn conductivity(name: &str) -> Option<f64> {
        let name = if name == "aluminum" { "aluminium" } else { name };
        CONDUCTIVITY.iter().find(|c| c.0 == name).map(|c| c.1)
    }

    /// The linear thermal expansion, per kelvin, of a material [`Material::named`] knows
    /// (handbook values at room temperature).
    pub fn expansion(name: &str) -> Option<f64> {
        let name = if name == "aluminum" { "aluminium" } else { name };
        EXPANSION.iter().find(|c| c.0 == name).map(|c| c.1)
    }

    /// The specific heat, J/(kg K), of a material [`Material::named`] knows (handbook values
    /// at room temperature).
    pub fn specific_heat(name: &str) -> Option<f64> {
        let name = if name == "aluminum" { "aluminium" } else { name };
        SPECIFIC_HEAT.iter().find(|c| c.0 == name).map(|c| c.1)
    }

    /// The density, kg/m³, of a material [`Material::named`] knows.
    pub fn density(name: &str) -> Option<f64> {
        Self::entry(name).map(|m| m.4)
    }
}

/// A load applied to one or more CAD faces.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Load {
    /// A total force (N) spread over the faces in proportion to area.
    Force { faces: Vec<u32>, force: [f64; 3] },
    /// A pressure (MPa) acting against the faces' outward normals (positive pushes in).
    Pressure { faces: Vec<u32>, pressure: f64 },
    /// The body's own weight: `density` kg/m³ accelerated by `acceleration` m/s² (gravity is
    /// `[0, 0, -9.81]` with Z up), spread over the whole volume.
    Gravity { density: f64, acceleration: [f64; 3] },
}

/// How finely to voxelise the body.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub enum Resolution {
    /// Aim for about this many elements (the body's volume divided into cubes).
    TargetElements(usize),
    /// Voxel edge length, mm (adjusted per axis so the cells fit the bounding box).
    VoxelSize(f64),
}

/// A static stress study.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Study {
    pub material: Material,
    /// Faces held fixed (all displacements zero).
    pub fixed_faces: Vec<u32>,
    pub loads: Vec<Load>,
    pub resolution: Resolution,
    /// Conjugate gradient stop: residual norm relative to the load norm.
    pub tolerance: f64,
    /// Conjugate gradient iteration cap.
    pub max_iterations: usize,
    /// Refuse models with more elements than this.
    pub max_elements: usize,
    /// The body warmed or cooled: its thermal strain loads it too.
    #[serde(default)]
    pub thermal: Option<ThermalStrain>,
}

/// A body's temperature away from the one it is stress-free at, and how much it expands.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ThermalStrain {
    /// Linear expansion, per kelvin (steel about 12e-6).
    pub expansion: f64,
    /// The temperature the body is unstressed at, °C.
    pub reference_celsius: f64,
    pub temperature: StrainTemperature,
}

/// Where a body's temperature comes from.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum StrainTemperature {
    /// The whole body at one temperature, °C.
    Uniform(f64),
    /// The temperatures a steady heat study gives (run on the same voxels).
    Field(Box<ThermalStudy>),
}

impl Study {
    /// A study with default solver settings: 20 000 target elements, tolerance 1e-9,
    /// 20 000 iterations, at most 1 000 000 elements.
    pub fn new(material: Material, fixed_faces: Vec<u32>, loads: Vec<Load>) -> Self {
        Self {
            material,
            fixed_faces,
            loads,
            resolution: Resolution::TargetElements(20_000),
            tolerance: 1e-9,
            max_iterations: 20_000,
            max_elements: 1_000_000,
            thermal: None,
        }
    }
}

/// Phase of a running study.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Stage {
    Voxelize,
    Setup,
    Solve,
    Recover,
}

/// Progress report: `fraction` runs 0..1 within each stage.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Progress {
    pub stage: Stage,
    pub fraction: f64,
}

/// Why a study could not run.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum SimError {
    /// The mesh has no vertices or triangles.
    EmptyMesh,
    /// The mesh is malformed (non-finite coordinates, bad indices, mismatched face tags).
    InvalidMesh(String),
    /// The mesh encloses no volume, or the voxel grid caught none of it.
    Degenerate(String),
    /// The material constants are out of range.
    InvalidMaterial(String),
    /// A load or setting is not usable.
    InvalidStudy(String),
    /// A face id in the study is not in the mesh.
    UnknownFace(u32),
    /// No fixed faces, or they hold too few nodes to stop rigid-body motion.
    NoSupports(String),
    /// The model would exceed the element limit.
    TooManyElements { elements: usize, limit: usize },
    /// The conjugate gradient solve did not reach the tolerance.
    NotConverged { iterations: usize, relative_residual: f64 },
    /// The cancel flag was raised.
    Cancelled,
}

impl fmt::Display for SimError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::EmptyMesh => write!(f, "the mesh is empty"),
            Self::InvalidMesh(m) => write!(f, "invalid mesh: {m}"),
            Self::Degenerate(m) => write!(f, "degenerate geometry: {m}"),
            Self::InvalidMaterial(m) => write!(f, "invalid material: {m}"),
            Self::InvalidStudy(m) => write!(f, "invalid study: {m}"),
            Self::UnknownFace(id) => write!(f, "face {id} is not in the mesh"),
            Self::NoSupports(m) => write!(f, "insufficient supports: {m}"),
            Self::TooManyElements { elements, limit } => {
                write!(f, "{elements} elements exceeds the limit of {limit}")
            }
            Self::NotConverged { iterations, relative_residual } => {
                write!(f, "solver did not converge after {iterations} iterations (residual {relative_residual:e})")
            }
            Self::Cancelled => write!(f, "cancelled"),
        }
    }
}

impl std::error::Error for SimError {}

/// The results of a study. Positions are in the mesh's coordinates (mm).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Results {
    /// Largest nodal (corner-averaged) von Mises stress, MPa, and where.
    pub max_von_mises: f64,
    pub max_von_mises_at: [f64; 3],
    /// Largest displacement magnitude, mm, and where.
    pub max_displacement: f64,
    pub max_displacement_at: [f64; 3],
    /// Sum of the support reactions, N (balances `applied_force`).
    pub reaction_force: [f64; 3],
    /// Sum of the applied loads as mapped onto the model, N.
    pub applied_force: [f64; 3],
    /// `yield_strength / max_von_mises` when a yield strength was given and stress is non-zero.
    pub safety_factor: Option<f64>,
    /// Voxel edge lengths, mm.
    pub voxel_size: [f64; 3],
    pub element_count: usize,
    pub node_count: usize,
    /// Unsupported stray voxels dropped from the model.
    pub removed_elements: usize,
    pub iterations: usize,
    pub relative_residual: f64,
    /// Centre of each element, mm.
    pub element_centers: Vec<[f64; 3]>,
    /// Von Mises stress at each element centre, MPa.
    pub element_von_mises: Vec<f64>,
    /// Von Mises stress sampled at each input mesh vertex, MPa.
    pub vertex_von_mises: Vec<f64>,
    /// Displacement sampled at each input mesh vertex, mm.
    pub vertex_displacement: Vec<[f64; 3]>,
}

struct MeshInfo {
    /// +1 if the triangles wind outward (positive signed volume), else -1.
    orientation: f64,
    volume: f64,
    lo: [f64; 3],
    hi: [f64; 3],
    faces: BTreeSet<u32>,
}

fn validate_mesh(mesh: &Mesh) -> Result<MeshInfo, SimError> {
    if mesh.positions.is_empty() || mesh.triangles.is_empty() {
        return Err(SimError::EmptyMesh);
    }
    if mesh.tri_face.len() != mesh.triangles.len() {
        return Err(SimError::InvalidMesh(format!("{} face tags for {} triangles", mesh.tri_face.len(), mesh.triangles.len())));
    }
    if mesh.positions.len() > u32::MAX as usize {
        return Err(SimError::InvalidMesh("too many vertices".into()));
    }
    let mut lo = [f64::INFINITY; 3];
    let mut hi = [f64::NEG_INFINITY; 3];
    for (i, p) in mesh.positions.iter().enumerate() {
        if p.iter().any(|v| !v.is_finite() || v.abs() > 1e9) {
            return Err(SimError::InvalidMesh(format!("vertex {i} has a non-finite or out-of-range coordinate")));
        }
        for d in 0..3 {
            lo[d] = lo[d].min(p[d]);
            hi[d] = hi[d].max(p[d]);
        }
    }
    let mut six_volume = 0.0;
    for (t, tri) in mesh.triangles.iter().enumerate() {
        if tri.iter().any(|&i| i as usize >= mesh.positions.len()) {
            return Err(SimError::InvalidMesh(format!("triangle {t} refers to a missing vertex")));
        }
        let [a, b, c] = tri.map(|i| mesh.positions[i as usize]);
        six_volume += dot3(a, cross(b, c));
    }
    let volume = six_volume / 6.0;
    let diag = (0..3).map(|d| (hi[d] - lo[d]).powi(2)).sum::<f64>().sqrt();
    if (0..3).any(|d| hi[d] - lo[d] <= 1e-9 * diag.max(1e-300)) || !volume.is_finite() || volume.abs() <= 1e-12 * diag.powi(3) {
        return Err(SimError::Degenerate("the mesh encloses no volume".into()));
    }
    Ok(MeshInfo { orientation: volume.signum(), volume: volume.abs(), lo, hi, faces: mesh.tri_face.iter().copied().collect() })
}

fn validate_study(study: &Study, info: &MeshInfo) -> Result<(), SimError> {
    let m = &study.material;
    if !(m.youngs_modulus.is_finite() && m.youngs_modulus > 0.0) {
        return Err(SimError::InvalidMaterial("Young's modulus must be positive".into()));
    }
    if !(m.poisson_ratio.is_finite() && m.poisson_ratio > -1.0 && m.poisson_ratio < 0.5) {
        return Err(SimError::InvalidMaterial("Poisson ratio must be in (-1, 0.5)".into()));
    }
    if let Some(y) = m.yield_strength
        && !(y.is_finite() && y > 0.0)
    {
        return Err(SimError::InvalidMaterial("yield strength must be positive".into()));
    }
    if study.fixed_faces.is_empty() {
        return Err(SimError::NoSupports("no fixed faces: the body is free to move".into()));
    }
    let check_faces = |faces: &[u32]| -> Result<(), SimError> {
        if faces.is_empty() {
            return Err(SimError::InvalidStudy("a load names no faces".into()));
        }
        match faces.iter().find(|f| !info.faces.contains(f)) {
            Some(&f) => Err(SimError::UnknownFace(f)),
            None => Ok(()),
        }
    };
    check_faces(&study.fixed_faces)?;
    for load in &study.loads {
        match load {
            Load::Force { faces, force } => {
                check_faces(faces)?;
                if force.iter().any(|v| !v.is_finite()) {
                    return Err(SimError::InvalidStudy("force is not finite".into()));
                }
            }
            Load::Pressure { faces, pressure } => {
                check_faces(faces)?;
                if !pressure.is_finite() {
                    return Err(SimError::InvalidStudy("pressure is not finite".into()));
                }
            }
            Load::Gravity { density, acceleration } => {
                if !(density.is_finite() && *density > 0.0) || acceleration.iter().any(|v| !v.is_finite()) {
                    return Err(SimError::InvalidStudy("gravity needs a positive density and a finite acceleration".into()));
                }
            }
        }
    }
    match study.resolution {
        Resolution::TargetElements(0) => {
            return Err(SimError::InvalidStudy("target element count must be positive".into()));
        }
        Resolution::VoxelSize(h) if !(h.is_finite() && h > 0.0) => {
            return Err(SimError::InvalidStudy("voxel size must be positive".into()));
        }
        _ => {}
    }
    if !(study.tolerance.is_finite() && study.tolerance > 0.0 && study.tolerance < 1.0) {
        return Err(SimError::InvalidStudy("tolerance must be in (0, 1)".into()));
    }
    if study.max_iterations == 0 || study.max_elements == 0 {
        return Err(SimError::InvalidStudy("iteration and element limits must be positive".into()));
    }
    Ok(())
}

fn make_grid(study: &Study, info: &MeshInfo) -> Result<Grid, SimError> {
    let target = match study.resolution {
        Resolution::TargetElements(n) => (info.volume / n as f64).cbrt(),
        Resolution::VoxelSize(h) => h,
    };
    let mut n = [0usize; 3];
    let mut h = [0.0; 3];
    let mut cells = 1.0f64;
    for d in 0..3 {
        let extent = info.hi[d] - info.lo[d];
        let count = (extent / target - 1e-9).ceil().max(1.0);
        cells *= count;
        if !cells.is_finite() || cells > 64.0 * study.max_elements as f64 + 1e6 {
            return Err(SimError::TooManyElements { elements: cells.min(usize::MAX as f64) as usize, limit: study.max_elements });
        }
        n[d] = count as usize;
        h[d] = extent / count;
    }
    Ok(Grid { origin: info.lo, h, n })
}

fn face_triangles(mesh: &Mesh, faces: &[u32]) -> Vec<[[f64; 3]; 3]> {
    let set: HashSet<u32> = faces.iter().copied().collect();
    mesh.triangles.iter().zip(&mesh.tri_face).filter(|(_, f)| set.contains(f)).map(|(t, _)| t.map(|i| mesh.positions[i as usize])).collect()
}

fn fixed_nodes(tris: &[[[f64; 3]; 3]], grid: &Grid, topo: &Topology) -> HashSet<u32> {
    let hmin = grid.h[0].min(grid.h[1]).min(grid.h[2]);
    let near = mapping::nodes_near(tris, grid, topo, 0.75 * hmin);
    if near.is_empty() { mapping::nodes_near(tris, grid, topo, 1.5 * hmin) } else { near }
}

fn check(cancel: &AtomicBool) -> Result<(), SimError> {
    if cancel.load(Ordering::Relaxed) { Err(SimError::Cancelled) } else { Ok(()) }
}

/// The voxel model of a study: the grid, the elements kept (pieces no support reaches
/// dropped), and which nodes are held.
pub(crate) struct Model {
    info: MeshInfo,
    pub(crate) grid: Grid,
    pub(crate) topo: Topology,
    /// Per node: held by a fixed face.
    pub(crate) fixed: Vec<bool>,
    /// Unsupported stray elements dropped.
    pub(crate) removed: usize,
}

/// Checks the mesh and study, voxelises the body, finds the supports and drops the pieces no
/// support reaches (failing when that is more than 1% of the body).
pub(crate) fn build_model(mesh: &Mesh, study: &Study, cancel: &AtomicBool, progress: &mut dyn FnMut(Progress)) -> Result<Model, SimError> {
    let info = validate_mesh(mesh)?;
    validate_study(study, &info)?;
    check(cancel)?;
    progress(Progress { stage: Stage::Voxelize, fraction: 0.0 });
    let grid = make_grid(study, &info)?;
    let mut active = voxel::voxelize(&mesh.positions, &mesh.triangles, &grid, cancel)?;
    let count = active.iter().filter(|&&a| a).count();
    if count == 0 {
        return Err(SimError::Degenerate("no voxel centre is inside the body: use a smaller voxel size".into()));
    }
    if count > study.max_elements {
        return Err(SimError::TooManyElements { elements: count, limit: study.max_elements });
    }
    progress(Progress { stage: Stage::Setup, fraction: 0.0 });
    check(cancel)?;

    // Supports, then drop the pieces no support reaches.
    let support_tris = face_triangles(mesh, &study.fixed_faces);
    let topo0 = Topology::build(&grid, &active);
    let fixed0 = fixed_nodes(&support_tris, &grid, &topo0);
    if fixed0.is_empty() {
        return Err(SimError::NoSupports("the fixed faces touch no voxel nodes".into()));
    }
    let (comp, ncomp) = topo0.components(&grid);
    let mut supported = vec![false; ncomp];
    for &n in &fixed0 {
        for &e in &topo0.node_elems[n as usize] {
            if e != NONE {
                supported[comp[e as usize] as usize] = true;
            }
        }
    }
    let removed = comp.iter().filter(|&&c| !supported[c as usize]).count();
    if removed * 100 > count {
        return Err(SimError::NoSupports(format!("{removed} of {count} elements are in pieces no fixed face holds")));
    }
    let topo = if removed > 0 {
        for (e, c) in topo0.cells.iter().enumerate() {
            if !supported[comp[e] as usize] {
                let idx = grid.cell_index([c[0] as usize, c[1] as usize, c[2] as usize]);
                active[idx] = false;
            }
        }
        Topology::build(&grid, &active)
    } else {
        topo0
    };
    let fixed_set = fixed_nodes(&support_tris, &grid, &topo);
    let nn = topo.node_grid.len();
    let mut fixed = vec![false; nn];
    for &n in &fixed_set {
        fixed[n as usize] = true;
    }
    check_not_collinear(&topo, &grid, &fixed_set)?;
    Ok(Model { info, grid, topo, fixed, removed })
}

/// A static study solved: its model, element, displacements, nodal loads, the load applied
/// and the solver's figures.
pub(crate) struct StaticSolution {
    pub(crate) model: Model,
    pub(crate) el: HexElement,
    pub(crate) u: Vec<f64>,
    pub(crate) f: Vec<f64>,
    pub(crate) applied: [f64; 3],
    pub(crate) stats: solver::SolveStats,
    /// Each element's thermal stress `D eps_th` (the same on xx, yy and zz, MPa), to take away
    /// from the stress the displacements give; empty with no thermal strain.
    pub(crate) thermal_stress: Vec<f64>,
}

impl StaticSolution {
    /// Element `e`'s stress from the table (centre or a corner), less its thermal part.
    pub(crate) fn stress(&self, e: usize, table: &[[f64; 24]; 6]) -> [f64; 6] {
        let nodes = &self.model.topo.elem_nodes[e];
        let mut s = [0.0; 6];
        for (r, row) in table.iter().enumerate() {
            for (a, &n) in nodes.iter().enumerate() {
                for d in 0..3 {
                    s[r] += row[3 * a + d] * self.u[3 * n as usize + d];
                }
            }
        }
        if let Some(th) = self.thermal_stress.get(e) {
            for v in &mut s[..3] {
                *v -= th;
            }
        }
        s
    }
}

/// Builds the model, maps the loads and solves `K u = f`.
pub(crate) fn static_solution(
    mesh: &Mesh,
    study: &Study,
    cancel: &AtomicBool,
    progress: &mut dyn FnMut(Progress),
) -> Result<StaticSolution, SimError> {
    let model = build_model(mesh, study, cancel, progress)?;
    let Model { info, grid, topo, fixed, .. } = &model;
    let (info, grid, topo, fixed) = (info, grid, topo, fixed.as_slice());
    let nn = topo.node_grid.len();
    progress(Progress { stage: Stage::Setup, fraction: 0.5 });

    // Loads.
    let mut f = vec![0.0; 3 * nn];
    let max_edge = 0.5 * grid.h[0].min(grid.h[1]).min(grid.h[2]);
    let mut applied = [0.0; 3];
    for load in &study.loads {
        check(cancel)?;
        let (faces, kind) = match load {
            Load::Force { faces, force } => (faces, Ok(*force)),
            Load::Pressure { faces, pressure } => (faces, Err(*pressure)),
            Load::Gravity { density, acceleration } => {
                // Each element's weight (kg/m³ → kg/mm³), an eighth to each corner.
                let mass = density * 1e-9 * grid.h[0] * grid.h[1] * grid.h[2];
                for nodes in &topo.elem_nodes {
                    for &n in nodes {
                        for d in 0..3 {
                            f[3 * n as usize + d] += mass * acceleration[d] / 8.0;
                        }
                    }
                }
                for d in 0..3 {
                    applied[d] += mass * acceleration[d] * topo.elem_nodes.len() as f64;
                }
                continue;
            }
        };
        let tris = face_triangles(mesh, faces);
        let total_area: f64 = tris
            .iter()
            .map(|t| {
                let n = cross(sub(t[1], t[0]), sub(t[2], t[0]));
                0.5 * dot3(n, n).sqrt()
            })
            .sum();
        if !(total_area.is_finite() && total_area > 0.0) {
            return Err(SimError::InvalidStudy("a loaded face has no area".into()));
        }
        for t in &tris {
            let normal = {
                let n = cross(sub(t[1], t[0]), sub(t[2], t[0]));
                let len = dot3(n, n).sqrt();
                if len > 0.0 { n.map(|v| v / len * info.orientation) } else { [0.0; 3] }
            };
            let mut err = None;
            mapping::sample_triangle(t, max_edge, |p, area| {
                let force = match kind {
                    Ok(total) => total.map(|v| v * area / total_area),
                    Err(pressure) => normal.map(|v| -pressure * area * v),
                };
                let weights = mapping::point_weights(p, grid, topo);
                if weights.is_empty() {
                    err = Some(SimError::Degenerate("a load lies far from the voxel model".into()));
                }
                for (n, w) in weights {
                    for d in 0..3 {
                        f[3 * n as usize + d] += w * force[d];
                    }
                }
                for d in 0..3 {
                    applied[d] += force[d];
                }
            });
            if let Some(e) = err {
                return Err(e);
            }
        }
    }
    let el = HexElement::new(grid.h, study.material.youngs_modulus, study.material.poisson_ratio)
        .ok_or_else(|| SimError::Degenerate("singular element stiffness".into()))?;
    // Thermal strain: each element's alpha dT on xx, yy, zz loads its corners with
    // V B^T D eps (B at the centre, exact for a uniform strain), and is taken off its stress.
    let mut thermal_stress = Vec::new();
    if let Some(th) = &study.thermal {
        if !(th.expansion.is_finite() && th.expansion >= 0.0 && th.reference_celsius.is_finite()) {
            return Err(SimError::InvalidStudy("thermal expansion must be finite and not negative".into()));
        }
        let dt = element_warming(mesh, study, th, grid, topo, cancel)?;
        let (e, nu) = (study.material.youngs_modulus, study.material.poisson_ratio);
        let volume = grid.h[0] * grid.h[1] * grid.h[2];
        for (nodes, &d) in topo.elem_nodes.iter().zip(&dt) {
            let strain = th.expansion * d;
            for (a, &n) in nodes.iter().enumerate() {
                for k in 0..3 {
                    let j = 3 * a + k;
                    f[3 * n as usize + k] += volume * strain * (el.center_stress[0][j] + el.center_stress[1][j] + el.center_stress[2][j]);
                }
            }
        }
        thermal_stress = dt.iter().map(|d| e * th.expansion * d / (1.0 - 2.0 * nu)).collect();
    }
    progress(Progress { stage: Stage::Setup, fraction: 1.0 });

    // Solve.
    let mut u = vec![0.0; 3 * nn];
    let stats = solver::pcg(topo, &el, fixed, &f, &mut u, study.tolerance, study.max_iterations, cancel, progress)?;
    Ok(StaticSolution { el, u, f, applied, stats, model, thermal_stress })
}

/// Each element's warming above the reference, K: uniform, or the mean of its corners'
/// temperatures in a heat study run on the same voxels.
fn element_warming(mesh: &Mesh, study: &Study, th: &ThermalStrain, grid: &Grid, topo: &Topology, cancel: &AtomicBool) -> Result<Vec<f64>, SimError> {
    match &th.temperature {
        StrainTemperature::Uniform(t) if t.is_finite() => Ok(vec![t - th.reference_celsius; topo.cells.len()]),
        StrainTemperature::Uniform(_) => Err(SimError::InvalidStudy("the temperature is not finite".into())),
        StrainTemperature::Field(heat) => {
            let mut heat = (**heat).clone();
            heat.resolution = study.resolution;
            heat.max_elements = study.max_elements;
            let field = thermal::temperatures(mesh, &heat, cancel, &mut |_| {})?;
            let (hg, ht) = (&field.model.grid, &field.model.topo);
            if hg.n != grid.n || hg.origin != grid.origin {
                return Err(SimError::InvalidStudy("the heat study's voxels differ from the stress study's".into()));
            }
            Ok(topo
                .elem_nodes
                .iter()
                .map(|nodes| {
                    let at: Vec<f64> = nodes
                        .iter()
                        .filter_map(|&n| {
                            let g = topo.node_grid[n as usize];
                            let m = ht.node_lookup[grid.node_index([g[0] as usize, g[1] as usize, g[2] as usize])];
                            (m != NONE).then(|| field.t[m as usize])
                        })
                        .collect();
                    if at.is_empty() { 0.0 } else { at.iter().sum::<f64>() / at.len() as f64 - th.reference_celsius }
                })
                .collect())
        }
    }
}

/// Runs a static stress study on `mesh`.
///
/// `cancel` is polled throughout; raising it makes the call return [`SimError::Cancelled`].
/// `progress` is called from the calling thread as the study advances.
pub fn solve(mesh: &Mesh, study: &Study, cancel: &AtomicBool, progress: &mut dyn FnMut(Progress)) -> Result<Results, SimError> {
    let sol = static_solution(mesh, study, cancel, progress)?;
    let thermal_stress = sol.thermal_stress.clone();
    let StaticSolution { model: Model { grid, topo, fixed, removed, .. }, el, u, f, applied, stats, .. } = sol;
    let nn = topo.node_grid.len();
    check(cancel)?;
    progress(Progress { stage: Stage::Recover, fraction: 0.0 });

    // Reactions: K u - f at the fixed nodes.
    let mut ku = vec![0.0; 3 * nn];
    solver::apply_stiffness(&topo, &el, None, &u, &mut ku, &mut Vec::new());
    let mut reaction = [0.0; 3];
    for n in 0..nn {
        if fixed[n] {
            for d in 0..3 {
                reaction[d] += ku[3 * n + d] - f[3 * n + d];
            }
        }
    }

    let gather = |e: usize| -> [f64; 24] {
        let mut ue = [0.0; 24];
        for (a, &n) in topo.elem_nodes[e].iter().enumerate() {
            for d in 0..3 {
                ue[3 * a + d] = u[3 * n as usize + d];
            }
        }
        ue
    };
    // An element's stress from a table and its displacements, less its thermal part.
    let stress = |table: &[[f64; 24]; 6], ue: &[f64; 24], e: usize| -> [f64; 6] {
        let mut s = [0.0; 6];
        for (r, row) in table.iter().enumerate() {
            s[r] = row.iter().zip(ue).map(|(a, b)| a * b).sum();
        }
        if let Some(th) = thermal_stress.get(e) {
            for v in &mut s[..3] {
                *v -= th;
            }
        }
        s
    };
    let element_von_mises: Vec<f64> = (0..topo.cells.len()).into_par_iter().map(|e| von_mises(&stress(&el.center_stress, &gather(e), e))).collect();
    let element_centers: Vec<[f64; 3]> = topo
        .cells
        .iter()
        .map(|c| {
            let p = grid.node_position(*c);
            [p[0] + 0.5 * grid.h[0], p[1] + 0.5 * grid.h[1], p[2] + 0.5 * grid.h[2]]
        })
        .collect();
    let node_von_mises: Vec<f64> = (0..nn)
        .into_par_iter()
        .map(|n| {
            let mut sum = [0.0; 6];
            let mut k = 0.0;
            for (a, &e) in topo.node_elems[n].iter().enumerate() {
                if e != NONE {
                    let s = stress(&el.corner_stress[a], &gather(e as usize), e as usize);
                    for r in 0..6 {
                        sum[r] += s[r];
                    }
                    k += 1.0;
                }
            }
            von_mises(&sum.map(|v| v / k))
        })
        .collect();
    let node_pos = |n: usize| grid.node_position(topo.node_grid[n]);
    let (mut max_vm, mut max_vm_node) = (0.0, 0usize);
    let (mut max_u, mut max_u_node) = (0.0, 0usize);
    for n in 0..nn {
        if node_von_mises[n] > max_vm {
            max_vm = node_von_mises[n];
            max_vm_node = n;
        }
        let du = (u[3 * n].powi(2) + u[3 * n + 1].powi(2) + u[3 * n + 2].powi(2)).sqrt();
        if du > max_u {
            max_u = du;
            max_u_node = n;
        }
    }
    let samples: Vec<(f64, [f64; 3])> = mesh
        .positions
        .par_iter()
        .map(|&p| {
            let mut vm = 0.0;
            let mut disp = [0.0; 3];
            for (n, w) in mapping::point_weights(p, &grid, &topo) {
                let n = n as usize;
                vm += w * node_von_mises[n];
                for d in 0..3 {
                    disp[d] += w * u[3 * n + d];
                }
            }
            (vm, disp)
        })
        .collect();
    progress(Progress { stage: Stage::Recover, fraction: 1.0 });
    Ok(Results {
        max_von_mises: max_vm,
        max_von_mises_at: node_pos(max_vm_node),
        max_displacement: max_u,
        max_displacement_at: node_pos(max_u_node),
        reaction_force: reaction,
        applied_force: applied,
        safety_factor: study.material.yield_strength.filter(|_| max_vm > 0.0).map(|y| y / max_vm),
        voxel_size: grid.h,
        element_count: topo.cells.len(),
        node_count: nn,
        removed_elements: removed,
        iterations: stats.iterations,
        relative_residual: stats.relative_residual,
        element_centers,
        element_von_mises,
        vertex_von_mises: samples.iter().map(|s| s.0).collect(),
        vertex_displacement: samples.iter().map(|s| s.1).collect(),
    })
}

/// Fails when every fixed node lies on one line: the body could still rotate about it.
fn check_not_collinear(topo: &Topology, grid: &Grid, fixed: &HashSet<u32>) -> Result<(), SimError> {
    let pts: Vec<[f64; 3]> = fixed.iter().map(|&n| grid.node_position(topo.node_grid[n as usize])).collect();
    let Some(&a) = pts.first() else {
        return Err(SimError::NoSupports("no fixed nodes".into()));
    };
    let Some(&b) = pts.iter().max_by(|p, q| dot3(sub(**p, a), sub(**p, a)).total_cmp(&dot3(sub(**q, a), sub(**q, a)))) else {
        return Err(SimError::NoSupports("no fixed nodes".into()));
    };
    let ab = sub(b, a);
    let len2 = dot3(ab, ab);
    let tol = 1e-6 * grid.h[0].min(grid.h[1]).min(grid.h[2]);
    let off_line = len2 > 0.0
        && pts.iter().any(|p| {
            let c = cross(ab, sub(*p, a));
            dot3(c, c).sqrt() / len2.sqrt() > tol
        });
    if off_line { Ok(()) } else { Err(SimError::NoSupports("the fixed nodes lie on one line, so the body can rotate".into())) }
}
