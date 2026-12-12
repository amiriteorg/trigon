//! Times the wind tunnel in release:
//!
//! ```text
//! cargo run -p trigon-flow --release --example bench -- sphere [re] [cells_across] [lateral] [downstream] [upstream] [u_lattice] [flow_times] [interpolated 1|0]
//! cargo run -p trigon-flow --release --example bench -- million [steps]
//! ```
//!
//! `sphere` is the drag check against Schiller-Naumann; `million` is a ~1M-cell car-sized box in
//! air at 30 m/s (Re ~ 8e6, coarse LES) run for a fixed number of steps.

#[path = "../tests/common/mod.rs"]
mod common;

use std::time::Instant;

use trigon_flow::{Case, Domain, Duration, Fluid, Resolution};

fn arg(args: &[String], i: usize, default: f64) -> f64 {
    args.get(i).and_then(|a| a.parse().ok()).unwrap_or(default)
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let mode = args.get(1).map(String::as_str).unwrap_or("sphere");
    let threads = rayon::current_num_threads();
    match mode {
        "million" => {
            let steps = arg(&args, 2, 500.0) as u64;
            // A 4.5 m x 1.8 m x 1.4 m box, like a car.
            let mesh = common::cuboid([0.0, 0.0, 0.0], [4500.0, 1800.0, 1400.0]);
            let mut case = Case::new(Fluid::AIR_20C, [30.0, 0.0, 0.0]);
            case.domain = Domain { upstream: 1.0, downstream: 3.0, lateral: 0.6 };
            case.resolution = Resolution::CellBudget(1_000_000);
            case.duration = Duration::Steps(steps);
            case.drag_tolerance = None;
            let t = Instant::now();
            match trigon_flow::simulate(&mesh, &case) {
                Ok(r) => {
                    let secs = t.elapsed().as_secs_f64();
                    let l = r.lattice;
                    println!(
                        "million: dims {:?} = {} cells, {} steps in {:.2} s ({:.1} MLUPS, {} threads); Re {:.3e}, tau {:.6}, Cd {:.3}, drag {:.1} N",
                        l.dims,
                        l.cells,
                        r.steps,
                        secs,
                        l.cells as f64 * r.steps as f64 / secs / 1e6,
                        threads,
                        r.reynolds,
                        l.tau,
                        r.drag_coefficient,
                        r.drag_n
                    );
                }
                Err(e) => println!("million failed: {e}"),
            }
        }
        _ => {
            let re = arg(&args, 2, 50.0);
            let n = arg(&args, 3, 16.0) as u32;
            let lateral = arg(&args, 4, 2.5);
            let downstream = arg(&args, 5, 6.0);
            let upstream = arg(&args, 6, 2.0);
            let u_lat = arg(&args, 7, 0.05);
            let flow_times = arg(&args, 8, 40.0);
            let interpolated = arg(&args, 9, 1.0) != 0.0;
            let d_mm = 10.0;
            let mesh = common::sphere([0.0, 0.0, 0.0], d_mm / 2.0, 4);
            let fluid = Fluid::WATER_20C;
            let speed = re * fluid.kinematic_viscosity / (d_mm * 1e-3);
            let mut case = Case::new(fluid, [speed, 0.0, 0.0]);
            case.domain = Domain { upstream, downstream, lateral };
            case.resolution = Resolution::CellsAcross(n);
            case.max_cells = 32_000_000;
            case.duration = Duration::FlowTimes(flow_times);
            case.drag_tolerance = Some(0.001);
            case.lattice_velocity = u_lat;
            case.interpolated_walls = interpolated;
            case.reference_area_m2 = Some(std::f64::consts::PI * (d_mm * 1e-3 / 2.0).powi(2));
            let t = Instant::now();
            match trigon_flow::simulate(&mesh, &case) {
                Ok(r) => {
                    let secs = t.elapsed().as_secs_f64();
                    let l = r.lattice;
                    let cd_ref = common::schiller_naumann(re);
                    println!(
                        "sphere Re {re}: dims {:?} = {} cells, {:.1} cells/D, u {u_lat}, tau {:.4}, {} steps ({:.1} flow times, converged {}) in {:.1} s ({:.1} MLUPS, {} threads); Cd {:.4} vs Schiller-Naumann {:.4} ({:+.1}%), frontal {:.4e} m2 vs pi r^2 {:.4e}",
                        l.dims,
                        l.cells,
                        l.cells_across,
                        l.tau,
                        r.steps,
                        r.steps as f64 / l.steps_per_flow_time as f64,
                        r.converged,
                        secs,
                        l.cells as f64 * r.steps as f64 / secs / 1e6,
                        threads,
                        r.drag_coefficient,
                        cd_ref,
                        100.0 * (r.drag_coefficient / cd_ref - 1.0),
                        r.frontal_area_m2,
                        r.reference_area_m2
                    );
                    let tail: Vec<String> = r.drag_history_n.iter().rev().take(5).map(|d| format!("{d:.4e}")).collect();
                    println!("  walls: {} links, {} located (interpolated {interpolated})", r.wall_links, r.walls_located);
                    println!("  last drag windows (N, newest first): {}", tail.join(" "));
                }
                Err(e) => println!("sphere failed: {e}"),
            }
        }
    }
}
