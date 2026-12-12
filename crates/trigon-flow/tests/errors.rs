//! Acceptance 4: hostile input returns errors, a deliberately unstable setup is detected, and
//! cancellation works.

mod common;

use std::sync::atomic::{AtomicBool, Ordering};

use common::{cuboid, sphere};
use trigon_flow::{Case, Domain, Duration, FlowError, Fluid, HARD_MAX_CELLS, Mesh, Resolution};

fn expect(result: Result<trigon_flow::FlowResult, FlowError>, ok: impl Fn(&FlowError) -> bool, what: &str) -> Result<(), String> {
    match result {
        Err(e) if ok(&e) => {
            println!("{what}: {e}");
            Ok(())
        }
        Err(e) => Err(format!("{what}: wrong error {e:?}")),
        Ok(_) => Err(format!("{what}: ran")),
    }
}

fn case() -> Case {
    let mut case = Case::new(Fluid::AIR_20C, [10.0, 0.0, 0.0]);
    case.resolution = Resolution::CellsAcross(8);
    case.domain = Domain { upstream: 1.0, downstream: 2.0, lateral: 1.0 };
    case.duration = Duration::Steps(50);
    case
}

#[test]
fn hostile_meshes_are_refused() -> Result<(), String> {
    let c = case();
    expect(trigon_flow::simulate(&Mesh::default(), &c), |e| *e == FlowError::EmptyMesh, "empty")?;
    let mut nan = cuboid([0.0; 3], [10.0; 3]);
    nan.positions[3][1] = f64::NAN;
    expect(trigon_flow::simulate(&nan, &c), |e| *e == FlowError::NonFiniteVertex(3), "NaN vertex")?;
    let mut inf = cuboid([0.0; 3], [10.0; 3]);
    inf.positions[0][0] = f64::INFINITY;
    expect(trigon_flow::simulate(&inf, &c), |e| *e == FlowError::NonFiniteVertex(0), "infinite vertex")?;
    let mut bad_index = cuboid([0.0; 3], [10.0; 3]);
    bad_index.triangles[5][2] = 99;
    expect(trigon_flow::simulate(&bad_index, &c), |e| *e == FlowError::IndexOutOfRange(5), "index out of range")?;
    let mut open = cuboid([0.0; 3], [10.0; 3]);
    open.triangles.truncate(10);
    expect(trigon_flow::simulate(&open, &c), |e| matches!(e, FlowError::NotWatertight(n) if *n > 0), "open box")?;
    let flat = Mesh { positions: vec![[0.0; 3]; 3], triangles: vec![[0, 1, 2], [0, 2, 1]] };
    expect(trigon_flow::simulate(&flat, &c), |e| *e == FlowError::DegenerateMesh, "a point")?;
    Ok(())
}

#[test]
fn hostile_cases_are_refused() -> Result<(), String> {
    let mesh = cuboid([0.0; 3], [10.0; 3]);
    let mut zero = case();
    zero.velocity = [0.0; 3];
    expect(trigon_flow::simulate(&mesh, &zero), |e| *e == FlowError::ZeroVelocity, "zero velocity")?;
    let mut nan_v = case();
    nan_v.velocity = [f64::NAN, 0.0, 0.0];
    expect(trigon_flow::simulate(&mesh, &nan_v), |e| matches!(e, FlowError::InvalidCase(_)), "NaN velocity")?;
    let mut fluid = case();
    fluid.fluid.kinematic_viscosity = 0.0;
    expect(trigon_flow::simulate(&mesh, &fluid), |e| matches!(e, FlowError::InvalidCase(_)), "inviscid fluid")?;
    let mut fast = case();
    fast.lattice_velocity = 0.9;
    expect(trigon_flow::simulate(&mesh, &fast), |e| matches!(e, FlowError::InvalidCase(_)), "lattice speed 0.9")?;
    let mut budget = case();
    budget.resolution = Resolution::CellBudget(HARD_MAX_CELLS + 1);
    budget.max_cells = HARD_MAX_CELLS + 1;
    expect(trigon_flow::simulate(&mesh, &budget), |e| matches!(e, FlowError::BudgetTooLarge { .. }), "budget over the hard cap")?;
    let mut fine = case();
    fine.resolution = Resolution::CellsAcross(400);
    expect(trigon_flow::simulate(&mesh, &fine), |e| matches!(e, FlowError::BudgetTooLarge { .. }), "400 cells across")?;
    let mut coarse = case();
    coarse.resolution = Resolution::CellsAcross(2);
    expect(trigon_flow::simulate(&mesh, &coarse), |e| matches!(e, FlowError::TooCoarse { .. }), "2 cells across")?;
    let mut tight = case();
    tight.resolution = Resolution::CellBudget(100);
    expect(trigon_flow::simulate(&mesh, &tight), |e| matches!(e, FlowError::TooCoarse { .. }), "100-cell budget")?;
    // plan() reports the same refusals without running.
    if trigon_flow::plan(&mesh, &fine).is_ok() {
        return Err("plan accepted 400 cells across".into());
    }
    Ok(())
}

#[test]
fn an_unstable_setup_is_an_error_not_nans() -> Result<(), String> {
    // Air at Mach ~0.5 on the lattice (lattice speed 0.3), Re ~ 7e5 on 8 cells, no subgrid model:
    // far outside what the method can hold.
    let mesh = cuboid([0.0; 3], [100.0; 3]);
    let mut c = case();
    c.velocity = [100.0, 0.0, 0.0];
    c.lattice_velocity = 0.3;
    c.smagorinsky = 0.0;
    c.duration = Duration::Steps(5000);
    c.drag_tolerance = None;
    expect(trigon_flow::simulate(&mesh, &c), |e| matches!(e, FlowError::Unstable { .. }), "unstable")
}

#[test]
fn cancelling_stops_the_run() -> Result<(), String> {
    let mesh = sphere([0.0; 3], 10.0, 2);
    let mut c = case();
    c.duration = Duration::Steps(100_000);
    c.drag_tolerance = None;
    // Raised before it starts.
    let cancel = AtomicBool::new(true);
    expect(trigon_flow::run(&mesh, &c, &cancel, &mut |_| {}), |e| *e == FlowError::Cancelled { step: 0 }, "cancelled before")?;
    // Raised from the progress callback after the first flow time.
    let cancel = AtomicBool::new(false);
    let mut reports = 0;
    let result = trigon_flow::run(&mesh, &c, &cancel, &mut |p| {
        reports += 1;
        if p.step > 0 {
            cancel.store(true, Ordering::Relaxed);
        }
    });
    expect(result, |e| matches!(e, FlowError::Cancelled { step } if *step > 0 && *step < 100_000), "cancelled during")?;
    if reports != 1 {
        return Err(format!("{reports} progress reports before stopping"));
    }
    Ok(())
}
