//! Acceptance 2: the drag of a sphere at a low Reynolds number is within 15% of the
//! Schiller-Naumann correlation, and the pressure the run reports on the surface and on a slice
//! looks like flow past a sphere.

mod common;

use std::time::Instant;

use common::{Got, schiller_naumann, sphere};
use trigon_flow::{Case, Domain, Duration, Fluid, Resolution, SliceSpec};

const RE: f64 = 50.0;
const CELLS_ACROSS: u32 = 12;
// Periodic sides 3 D out (7 D wide, 1.6% of the section blocked) and the inlet 4 D upstream. No
// blockage correction is applied: widening the sides to 5 D moved Cd by -1.3% and moving the inlet
// from 3 D to 5 D upstream by -1.9% (12 cells across, bench example), both inside the tolerance.
const DOMAIN: Domain = Domain { upstream: 4.0, downstream: 6.0, lateral: 3.0 };

#[test]
fn sphere_drag_matches_schiller_naumann() -> Result<(), String> {
    let d_mm = 10.0;
    let mesh = sphere([0.0, 0.0, 0.0], d_mm / 2.0, 4);
    let fluid = Fluid::WATER_20C;
    let speed = RE * fluid.kinematic_viscosity / (d_mm * 1e-3);
    let mut case = Case::new(fluid, [speed, 0.0, 0.0]);
    case.domain = DOMAIN;
    case.resolution = Resolution::CellsAcross(CELLS_ACROSS);
    case.max_cells = 8_000_000;
    case.duration = Duration::FlowTimes(30.0);
    case.drag_tolerance = Some(0.002);
    // The sphere's own cross-section, not the tessellation's (0.1% smaller).
    case.reference_area_m2 = Some(std::f64::consts::PI * (d_mm * 1e-3 / 2.0).powi(2));
    // A slice through the axis, in the x-z plane, 4 D by 3 D starting 1.5 D upstream.
    case.slices = vec![SliceSpec {
        origin_mm: [-1.5 * d_mm, 0.0, -1.5 * d_mm],
        u_axis: [1.0, 0.0, 0.0],
        v_axis: [0.0, 0.0, 1.0],
        width_mm: 4.0 * d_mm,
        height_mm: 3.0 * d_mm,
        samples: [80, 60],
    }];
    let started = Instant::now();
    let r = trigon_flow::simulate(&mesh, &case).got()?;
    let seconds = started.elapsed().as_secs_f64();
    let l = r.lattice;
    let expected = schiller_naumann(RE);
    let error = r.drag_coefficient / expected - 1.0;
    println!(
        "sphere Re {:.1}: lattice {:?} ({} cells, {:.1} cells across D), domain {:?}, tau {:.4}, Ma {:.3}, {} steps = {:.1} flow times (converged {}), {:.1} s wall; \
         Cd {:.4} vs Schiller-Naumann {:.4}: {:+.2}%; lift {:.2e} N, side {:.2e} N, drag {:.4e} N; walls {} of {} links located",
        r.reynolds,
        l.dims,
        l.cells,
        l.cells_across,
        DOMAIN,
        l.tau,
        l.mach,
        r.steps,
        r.steps as f64 / l.steps_per_flow_time as f64,
        r.converged,
        seconds,
        r.drag_coefficient,
        expected,
        100.0 * error,
        r.lift_n,
        r.side_n,
        r.drag_n,
        r.walls_located,
        r.wall_links
    );
    if error.abs() > 0.15 {
        return Err(format!("Cd {} is {:+.1}% from {}", r.drag_coefficient, 100.0 * error, expected));
    }
    // Symmetric body: no lift or side force to speak of.
    if r.lift_n.abs() > 0.02 * r.drag_n || r.side_n.abs() > 0.02 * r.drag_n {
        return Err(format!("lift {} / side {} on a sphere with drag {}", r.lift_n, r.side_n, r.drag_n));
    }

    // Surface pressure: stagnation at the front (Cp ~ 1, more at low Re), suction around the
    // shoulder.
    let front = mesh.positions.iter().enumerate().min_by(|a, b| a.1[0].total_cmp(&b.1[0])).map(|(i, _)| i).got()?;
    let shoulder = mesh.positions.iter().enumerate().max_by(|a, b| a.1[2].total_cmp(&b.1[2])).map(|(i, _)| i).got()?;
    let cp_front = r.vertex_cp.get(front).copied().flatten().got()?;
    let cp_shoulder = r.vertex_cp.get(shoulder).copied().flatten().got()?;
    let unresolved = r.vertex_cp.iter().filter(|c| c.is_none()).count();
    println!("vertex Cp: front {cp_front:.3}, shoulder {cp_shoulder:.3}, {unresolved} of {} vertices unresolved", r.vertex_cp.len());
    if !(0.7..=1.8).contains(&cp_front) {
        return Err(format!("front Cp {cp_front}"));
    }
    if cp_shoulder >= 0.0 {
        return Err(format!("shoulder Cp {cp_shoulder}"));
    }
    if unresolved > 0 {
        return Err(format!("{unresolved} vertices without a pressure"));
    }

    // The slice: fluid upstream at about the free-stream speed, solid in the middle.
    let slice = r.slices.first().got()?;
    let [nu, _] = slice.spec.samples;
    let at = |u: usize, v: usize| u + nu * v;
    let upstream = at(0, 0); // 1.5 D ahead of and 1.5 D below the centre
    let centre = at(30, 30); // x = -1.5 D + 30.5/80 * 4 D ~ 0.03 D, z ~ 0.008 D: inside
    let upstream_speed = slice.speed_m_s[upstream] as f64;
    println!(
        "slice: upstream speed {:.5} m/s (free stream {:.5}), centre in fluid: {}, max speed {:.5} m/s",
        upstream_speed,
        speed,
        slice.fluid[centre],
        slice.speed_m_s.iter().cloned().fold(0.0f32, f32::max)
    );
    if !slice.fluid[upstream] || (upstream_speed / speed - 1.0).abs() > 0.1 {
        return Err(format!("upstream speed {upstream_speed} vs {speed}"));
    }
    if slice.fluid[centre] {
        return Err("the sphere's centre reads as fluid".into());
    }
    if slice.speed_m_s.iter().chain(slice.pressure_pa.iter()).any(|v| !v.is_finite()) {
        return Err("non-finite slice values".into());
    }
    Ok(())
}
