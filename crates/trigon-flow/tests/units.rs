//! Acceptance 3: physical -> lattice -> physical conversions are consistent, and forces from a run
//! scale between fluids exactly as dimensional analysis says.

mod common;

use common::{Got, cuboid};
use trigon_flow::units::CS;
use trigon_flow::{Case, Domain, Duration, Fluid, Resolution, Units};

fn close(a: f64, b: f64, rel: f64, what: &str) -> Result<(), String> {
    if (a - b).abs() <= rel * a.abs().max(b.abs()) { Ok(()) } else { Err(format!("{what}: {a} vs {b}")) }
}

#[test]
fn conversions_round_trip() -> Result<(), String> {
    // 1 mm cells, 2 m/s carried at 0.05 cells/step, water.
    let u = Units::new(1e-3, 2.0, 0.05, 998.2);
    close(u.dt, 2.5e-5, 1e-12, "dt")?;
    close(u.velocity_to_lattice(2.0), 0.05, 1e-12, "velocity to lattice")?;
    for v in [-3.0, 0.0, 1e-4, 2.0, 40.0] {
        close(u.velocity_to_physical(u.velocity_to_lattice(v)), v, 1e-12, "velocity round trip")?;
    }
    for f in [-7.5, 1e-9, 0.3, 123.0] {
        close(u.force_to_physical(u.force_to_lattice(f)), f, 1e-12, "force round trip")?;
        close(u.force_to_lattice(u.force_to_physical(f)), f, 1e-12, "lattice force round trip")?;
    }
    for p in [-50.0, 1.0, 1e5] {
        close(u.pressure_to_physical(u.pressure_to_lattice(p)), p, 1e-12, "pressure round trip")?;
    }
    let nu = 1.004e-6;
    close(u.viscosity_to_physical(u.viscosity_to_lattice(nu)), nu, 1e-12, "viscosity round trip")?;
    close(u.tau(nu), 3.0 * nu * u.dt / (u.dx * u.dx) + 0.5, 1e-12, "tau")?;

    // A force made of physical pieces agrees with the same force made of lattice pieces: the
    // dynamic pressure on an area, q A = rho U^2 A / 2.
    let area = 3e-4; // m^2
    let physical = 0.5 * 998.2 * 2.0 * 2.0 * area;
    let lattice = 0.5 * 1.0 * 0.05 * 0.05 * (area / (u.dx * u.dx));
    close(u.force_to_physical(lattice), physical, 1e-12, "q A")?;
    // Pressure: lattice p = cs^2 rho; a density rise of d gives cs^2 d rho_phys dx^2/dt^2 Pa.
    let d = 1e-3;
    close(u.pressure_to_physical(CS * CS * d), d / 3.0 * 998.2 * (u.dx / u.dt).powi(2), 1e-12, "pressure")?;
    Ok(())
}

fn small_case(fluid: Fluid, speed: f64) -> Case {
    let mut case = Case::new(fluid, [speed, 0.0, 0.0]);
    case.domain = Domain { upstream: 1.0, downstream: 2.0, lateral: 1.0 };
    case.resolution = Resolution::CellsAcross(8);
    case.duration = Duration::Steps(300);
    case.drag_tolerance = None;
    case
}

#[test]
fn the_same_reynolds_number_gives_the_same_coefficients_in_any_fluid() -> Result<(), String> {
    // A 20 mm cube at Re = 40 in water and in air: the lattices are identical, so the coefficients
    // must be too, and the forces must scale by rho U^2 L^2.
    let mesh = cuboid([0.0, 0.0, 0.0], [20.0, 20.0, 20.0]);
    let re = 40.0;
    let l = 0.02;
    let water = Fluid::WATER_20C;
    let air = Fluid::AIR_20C;
    let uw = re * water.kinematic_viscosity / l;
    let ua = re * air.kinematic_viscosity / l;
    let rw = trigon_flow::simulate(&mesh, &small_case(water, uw)).got()?;
    let ra = trigon_flow::simulate(&mesh, &small_case(air, ua)).got()?;
    close(rw.reynolds, re, 1e-9, "Re water")?;
    close(rw.lattice.reynolds_lattice, rw.reynolds, 1e-9, "lattice Re")?;
    close(rw.lattice.tau, ra.lattice.tau, 1e-12, "tau")?;
    close(rw.drag_coefficient, ra.drag_coefficient, 1e-9, "Cd")?;
    let ratio = (water.density * uw * uw) / (air.density * ua * ua);
    close(rw.drag_n / ra.drag_n, ratio, 1e-9, "force ratio")?;
    // And the coefficient is the force over q A.
    close(rw.drag_coefficient, rw.drag_n / (rw.dynamic_pressure_pa * rw.reference_area_m2), 1e-12, "Cd = F / qA")?;
    close(rw.frontal_area_m2, 4e-4, 0.01, "frontal area")?;
    println!(
        "Re {re}: water drag {:.4e} N, air drag {:.4e} N, ratio {:.6e} (expected {:.6e}), Cd {:.4} / {:.4}",
        rw.drag_n,
        ra.drag_n,
        rw.drag_n / ra.drag_n,
        ratio,
        rw.drag_coefficient,
        ra.drag_coefficient
    );
    Ok(())
}

#[test]
fn a_rotated_tunnel_gives_the_same_drag() -> Result<(), String> {
    // The flow along +y on a cube rotated with it must see the same lattice and the same drag as
    // along +x; the world-frame force points along the flow.
    let mesh = cuboid([0.0, 0.0, 0.0], [20.0, 20.0, 20.0]);
    let fluid = Fluid::WATER_20C;
    let u = 40.0 * fluid.kinematic_viscosity / 0.02;
    let rx = trigon_flow::simulate(&mesh, &small_case(fluid, u)).got()?;
    let mut case = small_case(fluid, u);
    case.velocity = [0.0, u, 0.0];
    let ry = trigon_flow::simulate(&mesh, &case).got()?;
    close(rx.drag_n, ry.drag_n, 1e-4, "drag along x vs y")?;
    close(ry.force_n[1], ry.drag_n, 1e-9, "world force along y")?;
    Ok(())
}
