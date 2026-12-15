//! Acceptance tests against closed-form solutions. Run with `--nocapture` to see the numbers.

use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;

use trigon_sim::{
    Convection, FaceHeat, FaceTemperature, Load, Material, Mesh, Resolution, SimError, Stage, StrainTemperature, Study, ThermalStrain, ThermalStudy,
    Transient, buckling, heat, natural_frequencies, solve,
};

trait Got<T> {
    fn got(self) -> Result<T, String>;
}

impl<T, E: std::fmt::Display> Got<T> for Result<T, E> {
    fn got(self) -> Result<T, String> {
        self.map_err(|e| e.to_string())
    }
}

/// Face ids of [`box_mesh`].
const MINUS_X: u32 = 0;
const PLUS_X: u32 = 1;
const MINUS_Z: u32 = 4;
const PLUS_Z: u32 = 5;

/// A closed box `[0, size]` with outward-wound triangles; faces are -x, +x, -y, +y, -z, +z.
/// Each face is split into `div x div` quads so it is not just two big triangles.
fn box_mesh(size: [f64; 3], div: usize) -> Mesh {
    let mut mesh = Mesh::default();
    for axis in 0..3 {
        for (side, face) in [(0.0, 2 * axis as u32), (1.0, 2 * axis as u32 + 1)] {
            let (u, v) = ((axis + 1) % 3, (axis + 2) % 3);
            let base = mesh.positions.len() as u32;
            for i in 0..=div {
                for j in 0..=div {
                    let mut p = [0.0; 3];
                    p[axis] = side * size[axis];
                    p[u] = size[u] * i as f64 / div as f64;
                    p[v] = size[v] * j as f64 / div as f64;
                    mesh.positions.push(p);
                }
            }
            let id = |i: usize, j: usize| base + (i * (div + 1) + j) as u32;
            for i in 0..div {
                for j in 0..div {
                    let (a, b, c, d) = (id(i, j), id(i + 1, j), id(i + 1, j + 1), id(i, j + 1));
                    // (u, v, axis) is right-handed, so u x v points along +axis.
                    let tris = if side > 0.5 { [[a, b, c], [a, c, d]] } else { [[a, c, b], [a, d, c]] };
                    for t in tris {
                        mesh.triangles.push(t);
                        mesh.tri_face.push(face);
                    }
                }
            }
        }
    }
    mesh
}

fn steel() -> Material {
    Material { youngs_modulus: 210_000.0, poisson_ratio: 0.3, yield_strength: Some(250.0) }
}

fn run(mesh: &Mesh, study: &Study) -> Result<trigon_sim::Results, String> {
    let cancel = AtomicBool::new(false);
    solve(mesh, study, &cancel, &mut |_| {}).got()
}

#[test]
fn uniaxial_bar_matches_f_over_a() -> Result<(), String> {
    let mesh = box_mesh([100.0, 10.0, 10.0], 2);
    let force = 1000.0;
    let mut study = Study::new(steel(), vec![MINUS_X], vec![Load::Force { faces: vec![PLUS_X], force: [force, 0.0, 0.0] }]);
    study.resolution = Resolution::VoxelSize(1.0);
    let r = run(&mesh, &study)?;
    let expected = force / 100.0;
    // Elements whose centre is in the middle slice, x in (49, 51).
    let mid: Vec<f64> = r.element_centers.iter().zip(&r.element_von_mises).filter(|(c, _)| (c[0] - 50.0).abs() < 1.0).map(|(_, s)| *s).collect();
    if mid.is_empty() {
        return Err("no mid-length elements".into());
    }
    let worst = mid.iter().map(|s| (s - expected).abs() / expected).fold(0.0, f64::max);
    let reaction_err = (r.reaction_force[0] + force).abs() / force;
    let reaction_off = r.reaction_force[1].abs().max(r.reaction_force[2].abs()) / force;
    println!(
        "bar: {} elements, mid stress {:.6}..{:.6} MPa vs F/A {expected} (worst rel err {worst:.2e}); \
         reaction {:?} N (rel err {reaction_err:.2e}, off-axis {reaction_off:.2e}); {} iterations",
        r.element_count,
        mid.iter().copied().fold(f64::INFINITY, f64::min),
        mid.iter().copied().fold(0.0, f64::max),
        r.reaction_force,
        r.iterations
    );
    if worst > 0.02 {
        return Err(format!("mid-length stress off by {worst}"));
    }
    if reaction_err > 1e-6 || reaction_off > 1e-6 {
        return Err(format!("reaction {:?} vs applied {force}", r.reaction_force));
    }
    Ok(())
}

fn cantilever(voxel: f64) -> Result<(), String> {
    let (l, b, h) = (100.0, 10.0, 10.0);
    let p = 100.0;
    let mesh = box_mesh([l, b, h], 2);
    let mut study = Study::new(steel(), vec![MINUS_X], vec![Load::Force { faces: vec![PLUS_X], force: [0.0, 0.0, -p] }]);
    study.resolution = Resolution::VoxelSize(voxel);
    let r = run(&mesh, &study)?;
    let e = 210_000.0;
    let i = b * h * h * h / 12.0;
    let deflection = p * l.powi(3) / (3.0 * e * i);
    let root_stress = p * l * (h / 2.0) / i;
    let defl_err = (r.max_displacement - deflection).abs() / deflection;
    let stress_err = (r.max_von_mises - root_stress).abs() / root_stress;
    println!(
        "cantilever voxel {voxel} mm: {} elements; tip deflection {:.5} mm vs PL^3/3EI {deflection:.5} \
         (rel err {defl_err:.4}) at {:?}; max von Mises {:.3} MPa vs Mc/I {root_stress:.3} \
         (rel err {stress_err:.4}) at {:?}; {} iterations",
        r.element_count, r.max_displacement, r.max_displacement_at, r.max_von_mises, r.max_von_mises_at, r.iterations
    );
    if defl_err > 0.10 {
        return Err(format!("deflection off by {defl_err}"));
    }
    if stress_err > 0.15 {
        return Err(format!("root stress off by {stress_err}"));
    }
    if r.max_von_mises_at[0] > 0.1 * l {
        return Err(format!("max stress at {:?}, not near the root", r.max_von_mises_at));
    }
    if (r.reaction_force[2] - p).abs() > 1e-6 * p {
        return Err(format!("reaction {:?}", r.reaction_force));
    }
    Ok(())
}

#[test]
fn cantilever_matches_beam_theory_1mm() -> Result<(), String> {
    cantilever(1.0)
}

/// Two elements through the depth: the incompatible modes keep bending accurate even here.
#[test]
fn cantilever_matches_beam_theory_coarse() -> Result<(), String> {
    cantilever(5.0)
}

#[test]
fn pressure_on_plate_totals_p_times_area() -> Result<(), String> {
    let mesh = box_mesh([100.0, 80.0, 5.0], 3);
    let pressure = 0.25;
    let mut study = Study::new(steel(), vec![MINUS_Z], vec![Load::Pressure { faces: vec![PLUS_Z], pressure }]);
    study.resolution = Resolution::VoxelSize(2.5);
    let r = run(&mesh, &study)?;
    let expected = pressure * 100.0 * 80.0;
    // Positive pressure pushes into the +z face: force along -z, reaction along +z.
    let applied_err = (-r.applied_force[2] - expected).abs() / expected;
    let reaction_err = (r.reaction_force[2] - expected).abs() / expected;
    println!(
        "plate: applied {:?} N, reaction {:?} N vs p*A {expected} N (rel err {applied_err:.2e} / {reaction_err:.2e})",
        r.applied_force, r.reaction_force
    );
    if applied_err > 0.01 || reaction_err > 0.01 {
        return Err("pressure resultant off by more than 1%".into());
    }
    Ok(())
}

/// A bar hanging from its top under its own weight: the weight is ρ g V and the bar stretches
/// ρ g L² / 2E.
#[test]
fn a_hanging_bar_stretches_under_its_own_weight() -> Result<(), String> {
    let (length, density, g) = (100.0, 7850.0, 9.81);
    let mesh = box_mesh([10.0, 10.0, length], 2);
    let mut study = Study::new(steel(), vec![PLUS_Z], vec![Load::Gravity { density, acceleration: [0.0, 0.0, -g] }]);
    study.resolution = Resolution::VoxelSize(2.5);
    let r = run(&mesh, &study)?;
    let weight = density * 1e-9 * g * 10.0 * 10.0 * length;
    let stretch = density * 1e-9 * g * length * length / (2.0 * 210_000.0);
    let applied_err = (-r.applied_force[2] - weight).abs() / weight;
    let reaction_err = (r.reaction_force[2] - weight).abs() / weight;
    let stretch_err = (r.max_displacement - stretch).abs() / stretch;
    println!("hanging bar: weight {weight} N, applied {:?}, stretch {} vs {stretch} mm", r.applied_force, r.max_displacement);
    if applied_err > 0.01 || reaction_err > 0.01 || stretch_err > 0.1 {
        return Err(format!("weight off {applied_err:.2e}, reaction {reaction_err:.2e}, stretch {stretch_err:.2e}"));
    }
    Ok(())
}

#[test]
fn hostile_input_returns_errors() -> Result<(), String> {
    let good = box_mesh([10.0, 10.0, 10.0], 1);
    let load = vec![Load::Force { faces: vec![PLUS_X], force: [1.0, 0.0, 0.0] }];
    let study = Study::new(steel(), vec![MINUS_X], load.clone());
    let cancel = AtomicBool::new(false);
    let mut cases: Vec<(&str, Mesh, Study)> = Vec::new();

    let mut nan = good.clone();
    nan.positions[3][1] = f64::NAN;
    cases.push(("NaN position", nan, study.clone()));
    let mut inf = good.clone();
    inf.positions[0][0] = f64::INFINITY;
    cases.push(("infinite position", inf, study.clone()));
    cases.push(("empty mesh", Mesh::default(), study.clone()));
    let mut no_tris = good.clone();
    no_tris.triangles.clear();
    no_tris.tri_face.clear();
    cases.push(("no triangles", no_tris, study.clone()));
    let mut bad_index = good.clone();
    bad_index.triangles[0][2] = 10_000;
    cases.push(("bad index", bad_index, study.clone()));
    let mut short_tags = good.clone();
    short_tags.tri_face.pop();
    cases.push(("missing face tags", short_tags, study.clone()));
    let mut flat = good.clone();
    for p in &mut flat.positions {
        p[2] = 0.0;
    }
    cases.push(("flat mesh", flat, study.clone()));
    cases.push(("no supports", good.clone(), Study::new(steel(), vec![], load.clone())));
    cases.push(("unknown support face", good.clone(), Study::new(steel(), vec![99], load.clone())));
    cases.push(("unknown load face", good.clone(), Study::new(steel(), vec![MINUS_X], vec![Load::Pressure { faces: vec![42], pressure: 1.0 }])));
    cases.push((
        "NaN force",
        good.clone(),
        Study::new(steel(), vec![MINUS_X], vec![Load::Force { faces: vec![PLUS_X], force: [f64::NAN, 0.0, 0.0] }]),
    ));
    let mut bad_mat = study.clone();
    bad_mat.material.poisson_ratio = 0.5;
    cases.push(("incompressible material", good.clone(), bad_mat));
    let mut neg_e = study.clone();
    neg_e.material.youngs_modulus = -1.0;
    cases.push(("negative modulus", good.clone(), neg_e));
    let mut tiny = study.clone();
    tiny.resolution = Resolution::VoxelSize(1e-6);
    cases.push(("too many elements", good.clone(), tiny));
    let mut zero_target = study.clone();
    zero_target.resolution = Resolution::TargetElements(0);
    cases.push(("zero target", good.clone(), zero_target));
    let mut nan_voxel = study.clone();
    nan_voxel.resolution = Resolution::VoxelSize(f64::NAN);
    cases.push(("NaN voxel", good.clone(), nan_voxel));
    let mut capped = study.clone();
    capped.max_iterations = 2;
    capped.resolution = Resolution::VoxelSize(1.0);
    cases.push(("iteration cap", good.clone(), capped));

    for (name, mesh, study) in &cases {
        match solve(mesh, study, &cancel, &mut |_| {}) {
            Ok(_) => return Err(format!("{name}: expected an error")),
            Err(e) => println!("{name}: {e}"),
        }
    }
    Ok(())
}

#[test]
fn cancellation_stops_the_solve() -> Result<(), String> {
    let mesh = box_mesh([100.0, 10.0, 10.0], 2);
    let mut study = Study::new(steel(), vec![MINUS_X], vec![Load::Force { faces: vec![PLUS_X], force: [0.0, 0.0, -100.0] }]);
    study.resolution = Resolution::VoxelSize(1.0);
    let cancel = AtomicBool::new(false);
    let mut solve_reports = 0usize;
    let result = solve(&mesh, &study, &cancel, &mut |p| {
        if p.stage == Stage::Solve {
            solve_reports += 1;
            cancel.store(true, Ordering::Relaxed);
        }
    });
    println!("cancel: {result:?} after {solve_reports} solve progress report(s)");
    match result {
        Err(SimError::Cancelled) if solve_reports == 1 => Ok(()),
        other => Err(format!("expected Cancelled mid-solve, got {other:?}")),
    }
}

#[test]
fn cancel_before_start() -> Result<(), String> {
    let mesh = box_mesh([10.0, 10.0, 10.0], 1);
    let study = Study::new(steel(), vec![MINUS_X], vec![]);
    let cancel = AtomicBool::new(true);
    match solve(&mesh, &study, &cancel, &mut |_| {}) {
        Err(SimError::Cancelled) => Ok(()),
        other => Err(format!("expected Cancelled, got {other:?}")),
    }
}

#[test]
fn vertex_samples_cover_the_mesh() -> Result<(), String> {
    let mesh = box_mesh([100.0, 10.0, 10.0], 2);
    let mut study = Study::new(steel(), vec![MINUS_X], vec![Load::Force { faces: vec![PLUS_X], force: [0.0, 0.0, -100.0] }]);
    study.resolution = Resolution::VoxelSize(2.0);
    let r = run(&mesh, &study)?;
    if r.vertex_von_mises.len() != mesh.positions.len() || r.vertex_displacement.len() != mesh.positions.len() {
        return Err("sample count differs from vertex count".into());
    }
    // Tip vertices move down by about the tip deflection; root vertices stay put.
    for (p, d) in mesh.positions.iter().zip(&r.vertex_displacement) {
        if p[0] == 0.0 && d.iter().any(|v| v.abs() > 1e-12) {
            return Err(format!("root vertex {p:?} moved {d:?}"));
        }
        if p[0] == 100.0 && (d[2] + r.max_displacement).abs() > 0.05 * r.max_displacement {
            return Err(format!("tip vertex {p:?} moved {d:?}, max {}", r.max_displacement));
        }
    }
    if r.safety_factor.is_none_or(|s| !(s.is_finite() && s > 0.0)) {
        return Err(format!("safety factor {:?}", r.safety_factor));
    }
    Ok(())
}

/// A closed cylinder along +z: faces are side 0, bottom 1, top 2.
fn cylinder_mesh(radius: f64, length: f64, segments: usize) -> Mesh {
    let mut mesh = Mesh::default();
    for z in [0.0, length] {
        for i in 0..segments {
            let a = std::f64::consts::TAU * i as f64 / segments as f64;
            mesh.positions.push([radius * a.cos(), radius * a.sin(), z]);
        }
    }
    let (c0, c1) = (2 * segments as u32, 2 * segments as u32 + 1);
    mesh.positions.push([0.0, 0.0, 0.0]);
    mesh.positions.push([0.0, 0.0, length]);
    let s = segments as u32;
    for i in 0..s {
        let j = (i + 1) % s;
        for (t, f) in [([i, j, s + j], 0), ([i, s + j, s + i], 0), ([c0, j, i], 1), ([c1, s + i, s + j], 2)] {
            mesh.triangles.push(t);
            mesh.tri_face.push(f);
        }
    }
    mesh
}

/// A curved body: the voxel volume tracks the mesh volume, and a tension rod carries F/A of its
/// voxel cross-section at mid-length.
#[test]
fn cylinder_voxelizes_and_carries_tension() -> Result<(), String> {
    let (radius, length, segments) = (10.0, 60.0, 96);
    let mesh = cylinder_mesh(radius, length, segments);
    let force = 2000.0;
    let mut study = Study::new(steel(), vec![1], vec![Load::Force { faces: vec![2], force: [0.0, 0.0, force] }]);
    study.resolution = Resolution::VoxelSize(1.0);
    let r = run(&mesh, &study)?;
    let cell = r.voxel_size[0] * r.voxel_size[1] * r.voxel_size[2];
    let mesh_volume = 0.5 * segments as f64 * radius * radius * (std::f64::consts::TAU / segments as f64).sin() * length;
    let volume_err = (r.element_count as f64 * cell - mesh_volume).abs() / mesh_volume;
    let mid: Vec<f64> = r
        .element_centers
        .iter()
        .zip(&r.element_von_mises)
        // The layer of elements just above mid-length.
        .filter(|(c, _)| (c[2] - length / 2.0 - 0.5 * r.voxel_size[2]).abs() < 0.25 * r.voxel_size[2])
        .map(|(_, s)| *s)
        .collect();
    if mid.is_empty() {
        return Err("no mid-length elements".into());
    }
    let section = mid.len() as f64 * r.voxel_size[0] * r.voxel_size[1];
    let expected = force / section;
    let worst = mid.iter().map(|s| (s - expected).abs() / expected).fold(0.0, f64::max);
    let reaction_err = (r.reaction_force[2] + force).abs() / force;
    println!(
        "cylinder: {} elements, voxel volume rel err {volume_err:.4}, mid stress worst rel err \
         {worst:.2e} vs F/A_voxel {expected:.4} MPa, reaction rel err {reaction_err:.2e}, removed {}",
        r.element_count, r.removed_elements
    );
    if volume_err > 0.03 || worst > 0.02 || reaction_err > 1e-6 {
        return Err("cylinder out of tolerance".into());
    }
    Ok(())
}

/// About 50 000 elements. `cargo test -p trigon-sim --release -- --ignored --nocapture perf`
#[test]
#[ignore = "timing run"]
fn perf_50k_elements() -> Result<(), String> {
    let mesh = box_mesh([100.0, 20.0, 20.0], 4);
    let mut study = Study::new(steel(), vec![MINUS_X], vec![Load::Force { faces: vec![PLUS_X], force: [0.0, 0.0, -1000.0] }]);
    study.resolution = Resolution::TargetElements(50_000);
    let cancel = AtomicBool::new(false);
    let start = Instant::now();
    let mut solve_start = None;
    let mut recover_start = None;
    let r = solve(&mesh, &study, &cancel, &mut |p| {
        if p.stage == Stage::Solve && solve_start.is_none() {
            solve_start = Some(Instant::now());
        }
        if p.stage == Stage::Recover && recover_start.is_none() {
            recover_start = Some(Instant::now());
        }
    })
    .got()?;
    let total = start.elapsed();
    let (Some(s0), Some(s1)) = (solve_start, recover_start) else {
        return Err("missing progress reports".into());
    };
    println!(
        "perf: {} elements, {} nodes, voxel {:?}, {} iterations, residual {:.2e}, threads {}: \
         setup {:.2?}, solve {:.2?} ({:.2?}/iteration), recovery {:.2?}, total {:.2?}",
        r.element_count,
        r.node_count,
        r.voxel_size,
        r.iterations,
        r.relative_residual,
        rayon::current_num_threads(),
        s0.duration_since(start),
        s1.duration_since(s0),
        s1.duration_since(s0) / r.iterations.max(1) as u32,
        total - s1.duration_since(start),
        total,
    );
    Ok(())
}

/// Every material a study can name has its stiffness, Poisson ratio, yield and density, each
/// within what engineering materials have; the newer ones read their handbook values.
#[test]
fn every_named_material_is_complete() -> Result<(), String> {
    let names = Material::names();
    for want in ["steel", "brass", "copper", "cast_iron", "aluminium_7075", "polycarbonate", "petg", "acetal"] {
        if !names.contains(&want) {
            return Err(format!("{want} is not offered: {names:?}"));
        }
    }
    for name in &names {
        let m = Material::named(name).ok_or_else(|| format!("{name} is offered but not known"))?;
        let rho = Material::density(name).ok_or_else(|| format!("{name} has no density"))?;
        let ok = (500.0..=500_000.0).contains(&m.youngs_modulus)
            && (0.1..0.5).contains(&m.poisson_ratio)
            && m.yield_strength.is_some_and(|y| (10.0..=2_000.0).contains(&y))
            && (800.0..=20_000.0).contains(&rho);
        if !ok {
            return Err(format!("{name}: {m:?}, {rho} kg/m³"));
        }
    }
    let brass = Material::named("brass").ok_or("no brass")?;
    if brass.youngs_modulus != 97_000.0 || Material::density("brass") != Some(8_500.0) {
        return Err(format!("brass: {brass:?}"));
    }
    Ok(())
}

/// Natural frequencies of a steel cantilever 100 x 10 x 10 mm, clamped at x = 0, against
/// Euler-Bernoulli: f1 = (1.875^2 / 2 pi) sqrt(E I / (rho A L^4)) = 835 Hz. The square section
/// bends alike both ways, so the first two modes are a pair; the modes come lowest first, and
/// each shape is largest (1) at the free end, nothing at the clamp.
#[test]
fn cantilever_natural_frequencies_match_beam_theory() -> Result<(), String> {
    let (l, h) = (100.0, 10.0);
    let mesh = box_mesh([l, h, h], 4);
    let mut study = Study::new(steel(), vec![MINUS_X], vec![]);
    study.resolution = Resolution::VoxelSize(2.5);
    let start = Instant::now();
    let modes = natural_frequencies(&mesh, &study, 7850.0, 4, &AtomicBool::new(false), &mut |_| {}).got()?;
    let (e, i, a, rho) = (210_000.0, h.powi(4) / 12.0, h * h, 7850.0e-12);
    let f1 = 1.875_f64.powi(2) / (2.0 * std::f64::consts::PI) * (e * i / (rho * a * l.powi(4))).sqrt();
    let f: Vec<f64> = modes.modes.iter().map(|m| m.frequency_hz).collect();
    println!(
        "cantilever modes {f:.1?} Hz, beam theory {f1:.1} Hz, {} elements, {} passes, {:?}",
        modes.element_count,
        modes.iterations,
        start.elapsed()
    );
    if f.len() != 4 || f.windows(2).any(|w| w[0] > w[1] + 1e-9) {
        return Err(format!("not four modes lowest first: {f:?}"));
    }
    if ((f[0] - f1) / f1).abs() > 0.05 {
        return Err(format!("the first mode is {:.1} Hz, beam theory {f1:.1} Hz", f[0]));
    }
    if ((f[1] - f[0]) / f[0]).abs() > 0.01 {
        return Err(format!("the square section's two bending modes differ: {f:?}"));
    }
    let first = &modes.modes[0];
    let at = |x: f64| -> f64 {
        mesh.positions
            .iter()
            .zip(&first.vertex_shape)
            .filter(|(p, _)| (p[0] - x).abs() < 1e-9)
            .map(|(_, d)| d.iter().map(|v| v * v).sum::<f64>().sqrt())
            .fold(0.0, f64::max)
    };
    if (at(l) - 1.0).abs() > 0.05 || at(0.0) > 1e-9 {
        return Err(format!("the first shape is {:.3} at the free end and {:.3} at the clamp", at(l), at(0.0)));
    }
    Ok(())
}

/// Steady heat flow along a steel bar 100 x 10 x 10 mm (k = 50 W/m K): one end held at 20 C
/// and 10 W put in at the other, the far end runs P L / (k A) = 200 K hotter, 220 C, and the
/// middle half way; held at 0 C and 100 C at its ends instead, it is 50 C in the middle.
#[test]
fn a_bar_conducts_as_fourier_says() -> Result<(), String> {
    let mesh = box_mesh([100.0, 10.0, 10.0], 4);
    let mut study =
        ThermalStudy::new(50.0, vec![FaceTemperature { faces: vec![MINUS_X], celsius: 20.0 }], vec![FaceHeat { faces: vec![PLUS_X], watts: 10.0 }]);
    study.resolution = Resolution::VoxelSize(2.5);
    let start = Instant::now();
    let r = heat(&mesh, &study, &AtomicBool::new(false), &mut |_| {}).got()?;
    let at = |x: f64| -> f64 {
        let (sum, n) = mesh
            .positions
            .iter()
            .zip(&r.vertex_temperature)
            .filter(|(p, _)| (p[0] - x).abs() < 1e-9)
            .fold((0.0, 0.0), |(s, n), (_, t)| (s + t, n + 1.0));
        sum / n
    };
    println!(
        "bar ends {:.2} C and {:.2} C, largest {:.2} C, {} elements, {:?}",
        at(0.0),
        at(100.0),
        r.max_temperature,
        r.element_count,
        start.elapsed()
    );
    if (at(100.0) - 220.0).abs() > 2.2 || (at(0.0) - 20.0).abs() > 1e-9 {
        return Err(format!("the ends are {:.2} C and {:.2} C, not 20 and 220", at(0.0), at(100.0)));
    }
    if (at(50.0) - 120.0).abs() > 1.2 {
        return Err(format!("the middle is {:.2} C, not 120", at(50.0)));
    }
    let mut held = ThermalStudy::new(
        50.0,
        vec![FaceTemperature { faces: vec![MINUS_X], celsius: 0.0 }, FaceTemperature { faces: vec![PLUS_X], celsius: 100.0 }],
        vec![],
    );
    held.resolution = Resolution::VoxelSize(2.5);
    let r = heat(&mesh, &held, &AtomicBool::new(false), &mut |_| {}).got()?;
    if (at_of(&mesh, &r.vertex_temperature, 50.0) - 50.0).abs() > 0.5 || (r.max_temperature - 100.0).abs() > 1e-6 || r.min_temperature.abs() > 1e-6 {
        return Err(format!(
            "held at 0 and 100: middle {:.2}, range {:.2} to {:.2}",
            at_of(&mesh, &r.vertex_temperature, 50.0),
            r.min_temperature,
            r.max_temperature
        ));
    }
    // Nothing held: no steady state.
    if heat(&mesh, &ThermalStudy::new(50.0, vec![], vec![FaceHeat { faces: vec![PLUS_X], watts: 1.0 }]), &AtomicBool::new(false), &mut |_| {}).is_ok()
    {
        return Err("a study with no face held at a temperature ran".into());
    }
    Ok(())
}

fn at_of(mesh: &Mesh, t: &[f64], x: f64) -> f64 {
    let (sum, n) = mesh.positions.iter().zip(t).filter(|(p, _)| (p[0] - x).abs() < 1e-9).fold((0.0, 0.0), |(s, n), (_, t)| (s + t, n + 1.0));
    sum / n
}

/// Heat lost to the air: a copper cube 20 mm on a side with 1 W put in through one face and every
/// face cooled by air at 20 C (h = 10 W/m² K) settles where the air takes the watt away: about
/// 20 + P / (h A) = 61.7 C all through (copper evens it out). Nothing held at a temperature is
/// needed once the air takes heat away.
#[test]
fn a_cube_cools_in_the_air() -> Result<(), String> {
    let mesh = box_mesh([20.0, 20.0, 20.0], 4);
    let mut study = ThermalStudy::new(390.0, vec![], vec![FaceHeat { faces: vec![PLUS_Z], watts: 1.0 }]);
    study.convection = Some(Convection { coefficient: 10.0, air_celsius: 20.0, faces: vec![], emissivity: 0.0 });
    study.resolution = Resolution::VoxelSize(2.0);
    let start = Instant::now();
    let r = heat(&mesh, &study, &AtomicBool::new(false), &mut |_| {}).got()?;
    let mean = r.vertex_temperature.iter().sum::<f64>() / r.vertex_temperature.len() as f64;
    println!(
        "cube in air: {:.2} to {:.2} C, mean {mean:.2} C, {} elements, {:?}",
        r.min_temperature,
        r.max_temperature,
        r.element_count,
        start.elapsed()
    );
    let want = 20.0 + 1.0 / (10.0e-6 * 2400.0);
    if (mean - want).abs() > 0.02 * (want - 20.0) || r.max_temperature - r.min_temperature > 0.5 {
        return Err(format!("the cube is {:.2} to {:.2} C (mean {mean:.2}), not about {want:.2}", r.min_temperature, r.max_temperature));
    }
    Ok(())
}

/// Linear buckling of a steel column 100 x 10 x 10 mm, clamped at its foot and pushed down on
/// its free top with 1 kN: Euler's fixed-free load is pi^2 E I / (4 L^2) = 43.2 kN, so the
/// load factor is about 43; the square section buckles alike both ways. Pulled instead of
/// pushed, it does not buckle.
#[test]
fn a_column_buckles_where_euler_says() -> Result<(), String> {
    let (l, h) = (100.0, 10.0);
    let mesh = box_mesh([h, h, l], 4);
    let mut study = Study::new(steel(), vec![MINUS_Z], vec![Load::Force { faces: vec![PLUS_Z], force: [0.0, 0.0, -1000.0] }]);
    study.resolution = Resolution::VoxelSize(2.5);
    let start = Instant::now();
    let r = buckling(&mesh, &study, 2, &AtomicBool::new(false), &mut |_| {}).got()?;
    let euler = std::f64::consts::PI.powi(2) * 210_000.0 * h.powi(4) / 12.0 / (4.0 * l * l) / 1000.0;
    let f: Vec<f64> = r.modes.iter().map(|m| m.factor).collect();
    println!("column load factors {f:.2?}, Euler {euler:.2}, {} elements, {:?}", r.element_count, start.elapsed());
    if f.len() != 2 || ((f[0] - euler) / euler).abs() > 0.05 || ((f[1] - f[0]) / f[0]).abs() > 0.01 {
        return Err(format!("load factors {f:?}, Euler {euler:.2}"));
    }
    let mut pulled = study.clone();
    pulled.loads = vec![Load::Force { faces: vec![PLUS_Z], force: [0.0, 0.0, 1000.0] }];
    match buckling(&mesh, &pulled, 1, &AtomicBool::new(false), &mut |_| {}) {
        Err(SimError::InvalidStudy(_)) => Ok(()),
        other => Err(format!("a column pulled should not buckle: {:?}", other.map(|r| r.modes.iter().map(|m| m.factor).collect::<Vec<_>>()))),
    }
}

/// A stubby block held at one side and pressed on top (bending, little compression) settles on
/// its buckling factors, or says it does not buckle; it does not run out of passes.
#[test]
fn a_block_in_bending_settles() -> Result<(), String> {
    let mesh = box_mesh([40.0, 30.0, 20.0], 4);
    let mut study = Study::new(steel(), vec![MINUS_X], vec![Load::Force { faces: vec![PLUS_Z], force: [0.0, 0.0, -1000.0] }]);
    study.resolution = Resolution::VoxelSize(2.5);
    let start = Instant::now();
    let r = buckling(&mesh, &study, 6, &AtomicBool::new(false), &mut |_| {});
    println!("block in bending: {:?} in {:?}", r.as_ref().map(|r| r.modes.iter().map(|m| m.factor).collect::<Vec<_>>()), start.elapsed());
    match r {
        Ok(r) if r.modes.iter().all(|m| m.factor > 0.0) => Ok(()),
        Err(SimError::InvalidStudy(_)) => Ok(()),
        other => Err(format!("{:?}", other.map(|r| r.modes.len()))),
    }
}

/// Thermal stress: a steel bar 100 x 10 x 10 mm (alpha 12e-6 /K) warmed 100 K. Clamped at one end
/// it grows alpha dT L = 0.12 mm and is barely stressed away from the clamp. A bar 300 long clamped
/// at both ends cannot grow, and its middle carries E alpha dT = 252 MPa: long, as the clamps also
/// stop its ends widening, which pushes their share of the growth along the bar and adds a few
/// percent to the middle of a short one (260 MPa at 100 long, 256 at 200, 254.7 at 300).
#[test]
fn a_warmed_bar_grows_or_is_stressed() -> Result<(), String> {
    let mesh = box_mesh([100.0, 10.0, 10.0], 4);
    let warm = Some(ThermalStrain { expansion: 12e-6, reference_celsius: 20.0, temperature: StrainTemperature::Uniform(120.0) });
    let mut free = Study::new(steel(), vec![MINUS_X], vec![]);
    free.thermal = warm.clone();
    free.resolution = Resolution::VoxelSize(2.5);
    let r = solve(&mesh, &free, &AtomicBool::new(false), &mut |_| {}).got()?;
    let mid = |r: &trigon_sim::Results| -> f64 {
        let v: Vec<f64> = r.element_centers.iter().zip(&r.element_von_mises).filter(|(c, _)| (c[0] - 50.0).abs() < 2.0).map(|(_, s)| *s).collect();
        v.iter().sum::<f64>() / v.len() as f64
    };
    println!("warmed bar: grows {:.5} mm (want 0.12), middle {:.2} MPa", r.max_displacement, mid(&r));
    if (r.max_displacement - 0.12).abs() > 0.12 * 0.02 || mid(&r) > 2.0 {
        return Err(format!("clamped at one end it grows {:.5} mm with {:.2} MPa in its middle", r.max_displacement, mid(&r)));
    }
    let long = box_mesh([300.0, 10.0, 10.0], 4);
    let mut held = Study::new(steel(), vec![MINUS_X, PLUS_X], vec![]);
    held.thermal = warm;
    held.resolution = Resolution::VoxelSize(2.5);
    let r = solve(&long, &held, &AtomicBool::new(false), &mut |_| {}).got()?;
    let mid = |r: &trigon_sim::Results| -> f64 {
        let v: Vec<f64> = r.element_centers.iter().zip(&r.element_von_mises).filter(|(c, _)| (c[0] - 150.0).abs() < 2.0).map(|(_, s)| *s).collect();
        v.iter().sum::<f64>() / v.len() as f64
    };
    println!("held bar: middle {:.2} MPa (want 252)", mid(&r));
    if (mid(&r) - 252.0).abs() > 252.0 * 0.03 { Err(format!("held at both ends its middle carries {:.2} MPa, not 252", mid(&r))) } else { Ok(()) }
}

/// Radiation: the same copper cube, 1 W in, losing heat only by radiating (emissivity 1) to
/// surroundings at 20 C, settles where P = e sigma A (T^4 - Ta^4): 75.3 C.
#[test]
fn a_cube_radiates_as_stefan_boltzmann_says() -> Result<(), String> {
    let mesh = box_mesh([20.0, 20.0, 20.0], 4);
    let mut study = ThermalStudy::new(390.0, vec![], vec![FaceHeat { faces: vec![PLUS_Z], watts: 1.0 }]);
    study.convection = Some(Convection { coefficient: 0.0, air_celsius: 20.0, faces: vec![], emissivity: 1.0 });
    study.resolution = Resolution::VoxelSize(2.0);
    let r = heat(&mesh, &study, &AtomicBool::new(false), &mut |_| {}).got()?;
    let mean = r.vertex_temperature.iter().sum::<f64>() / r.vertex_temperature.len() as f64;
    let ta: f64 = 293.15;
    let want = (ta.powi(4) + 1.0 / (5.670_374e-8 * 2.4e-3)).powf(0.25) - 273.15;
    println!("radiating cube: mean {mean:.2} C (want {want:.2})");
    if (mean - want).abs() > 0.01 * (want - 20.0) { Err(format!("the cube is {mean:.2} C, not {want:.2}")) } else { Ok(()) }
}

/// Heat over time: the copper cube (8960 kg/m³, 385 J/kg K) starting at 20 C, 1 W in, cooled by
/// air at 20 C (h = 10): copper evens it out, so it warms as one lump, T = Ta + P/(hA) (1 -
/// e^(-t/tau)), tau = m c / (h A) = 1150 s; after one tau, 46.3 C.
#[test]
fn a_cube_warms_as_one_lump() -> Result<(), String> {
    let mesh = box_mesh([20.0, 20.0, 20.0], 4);
    let mut study = ThermalStudy::new(390.0, vec![], vec![FaceHeat { faces: vec![PLUS_Z], watts: 1.0 }]);
    study.convection = Some(Convection { coefficient: 10.0, air_celsius: 20.0, faces: vec![], emissivity: 0.0 });
    study.resolution = Resolution::VoxelSize(2.0);
    let (rho, c, ha) = (8960.0, 385.0, 10.0e-6 * 2400.0);
    let tau = rho * 8.0e-6 * c / ha;
    study.transient = Some(Transient { seconds: tau, steps: 200, initial_celsius: 20.0, density: rho, specific_heat: c });
    let start = Instant::now();
    let r = heat(&mesh, &study, &AtomicBool::new(false), &mut |_| {}).got()?;
    let mean = r.vertex_temperature.iter().sum::<f64>() / r.vertex_temperature.len() as f64;
    let want = 20.0 + 1.0 / ha * (1.0 - (-1.0f64).exp());
    println!("cube after one tau ({tau:.0} s): mean {mean:.2} C (want {want:.2}), {} steps, {:?}", r.history.len(), start.elapsed());
    if (mean - want).abs() > 0.01 * (want - 20.0) || r.history.len() != 200 {
        return Err(format!("after one tau the cube is {mean:.2} C, not {want:.2} ({} steps kept)", r.history.len()));
    }
    let (t_end, hot) = r.history[199];
    if (t_end - tau).abs() > 1e-6 || hot < want || r.history[0].1 > r.history[199].1 {
        Err(format!("history ends {t_end:.0} s, {hot:.2} C"))
    } else {
        Ok(())
    }
}
