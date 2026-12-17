//! Analytic expectations from the pinned engine's step_in tests. Exercise Trigon's public paths.
use serde_json::json;
use trigon_core::Core;

fn check(name: &str, insert: bool, volume: f64, bounds: [f64; 6], faces: u64, count: usize) -> Result<(), String> {
    let path = format!("{}/tests/step-conformance/{name}.step", env!("CARGO_MANIFEST_DIR"));
    let mut core = Core::default();
    if insert {
        core.execute("file.insert_step", &json!({"path": path}))?;
    } else {
        core.open(&path)?;
    }
    let report = core.execute("inspect.measure", &json!({}))?;
    let bodies = report["bodies"].as_array().ok_or("missing bodies")?;
    let actual = report["total"]["volume_mm3"].as_f64().ok_or("missing volume")?;
    if bodies.len() != count || (actual - volume).abs() >= volume * 1e-3 {
        return Err(format!("{} bodies, {actual} mm³, expected {count} bodies, {volume} mm³", bodies.len()));
    }
    let mut measured = [f64::INFINITY, f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY];
    let mut topology = 0;
    for body in bodies {
        if body["closed"] != true {
            return Err(format!("open or unmeasured body: {body}"));
        }
        topology += body["kernel"]["faces"].as_u64().ok_or("missing kernel face count")?;
        for axis in 0..3 {
            measured[axis] = measured[axis].min(body["bbox"]["min"][axis].as_f64().ok_or("missing minimum")?);
            measured[axis + 3] = measured[axis + 3].max(body["bbox"]["max"][axis].as_f64().ok_or("missing maximum")?);
        }
    }
    let diagonal = (0..3).map(|i| (bounds[i + 3] - bounds[i]).powi(2)).sum::<f64>().sqrt();
    for corner in [0, 3] {
        let deviation = (corner..corner + 3).map(|i| (measured[i] - bounds[i]).powi(2)).sum::<f64>().sqrt();
        if deviation > diagonal * 1e-3 || topology != faces {
            return Err(format!("{topology} faces and {measured:?}, expected {faces} faces and {bounds:?}"));
        }
    }
    Ok(())
}

#[test]
fn step_conformance() -> Result<(), String> {
    #[rustfmt::skip]
    let cases = [
        ("cone_point", 1000.0 * std::f64::consts::PI, [-10.0, -10.0, 0.0, 10.0, 10.0, 30.0], 2, 1),
        ("cone_point_vertex", 1000.0 * std::f64::consts::PI, [-10.0, -10.0, 0.0, 10.0, 10.0, 30.0], 2, 1),
        ("cylinder", 9424.778, [-10.0, -10.0, 0.0, 10.0, 10.0, 30.0], 3, 1),
        ("cylinder_inch", 9424.778, [-10.0, -10.0, 0.0, 10.0, 10.0, 30.0], 3, 1),
        ("cylinder_nurbs", 9424.778, [-10.0, -10.0, 0.0, 10.0, 10.0, 30.0], 3, 1),
        ("cylinder_placed", 9424.778, [31.835, -33.165, 1.835, 65.485, 0.485, 35.485], 3, 1),
        ("cylinder_seam", 9424.778, [-10.0, -10.0, 0.0, 10.0, 10.0, 30.0], 3, 1),
        ("cylinder_twice", 18849.556, [-10.0, -10.0, 0.0, 90.0, 10.0, 30.0], 6, 2),
        ("dome", 16755.161, [-20.0, -20.0, 0.0, 20.0, 20.0, 20.0], 2, 1),
        ("dome_nurbs", 16755.161, [-20.0, -20.0, 0.0, 20.0, 20.0, 20.0], 2, 1),
        ("far_cylinder", 9424.778, [99990.0, -10.0, 0.0, 100010.0, 10.0, 30.0], 3, 1),
        ("grooved_shaft", 153532.251, [-10.0, -10.0, 0.0, 10.0, 10.0, 501.0], 753, 1),
        ("plate_100_holes", 71588.321, [0.0, 0.0, 0.0, 100.0, 100.0, 10.0], 110, 1),
        ("plate_900_holes", (300.0 * 300.0 - 16.0 * (4.0 - std::f64::consts::PI) - 900.0 * 9.0 * std::f64::consts::PI) * 10.0, [0.0, 0.0, 0.0, 300.0, 300.0, 10.0], 910, 1),
        ("sheet_disc", 193396443.755, [-1800.0, -1800.0, 0.0, 1800.0, 1800.0, 19.0], 3, 1),
        ("tiny_pin", std::f64::consts::FRAC_PI_8, [-0.25, -0.25, 0.0, 0.25, 0.25, 2.0], 3, 1),
        ("torus_ring", 500.0 * std::f64::consts::PI.powi(2), [-25.0, -25.0, 0.0, 25.0, 25.0, 5.0], 2, 1),
        ("torus_ring_nurbs", 4934.802, [-25.0, -25.0, 0.0, 25.0, 25.0, 5.0], 2, 1),
        ("washer", 3534.292, [-20.0, -20.0, 0.0, 20.0, 20.0, 3.0], 4, 1),
    ];
    let directory = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/step-conformance");
    let mut files = Vec::new();
    for entry in std::fs::read_dir(directory).map_err(|e| e.to_string())? {
        let name = entry.map_err(|e| e.to_string())?.file_name();
        if let Some(part) = name.to_string_lossy().strip_suffix(".step") {
            files.push(part.to_owned());
        }
    }
    files.sort();
    assert_eq!(files, cases.map(|case| case.0), "every STEP file needs one reference measurement");
    let mut passed = 0;
    for (name, volume, bounds, faces, count) in cases {
        let mut ok = true;
        for insert in [false, true] {
            let operation = if insert { "insert" } else { "open" };
            match check(name, insert, volume, bounds, faces, count) {
                Ok(()) => println!("{name} {operation} PASS"),
                Err(error) => {
                    eprintln!("{name} {operation} FAIL {error}");
                    ok = false;
                }
            }
        }
        passed += usize::from(ok);
    }
    let summary = format!("STEP: {passed}/{} files passed both paths ({:.1}%)", cases.len(), 100.0 * passed as f64 / cases.len() as f64);
    println!("{summary}");
    if passed == cases.len() { Ok(()) } else { Err(summary) }
}

#[test]
fn truncated_step_preserves_the_active_design_and_undo() -> Result<(), String> {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/truncated.step");
    let mut core = Core::default();
    core.execute("solid.box", &json!({"length": 20, "width": 10, "height": 5}))?;
    let before = core.execute("inspect.measure", &json!({}))?;
    assert!(core.open(path).is_err());
    assert_eq!(core.execute("inspect.measure", &json!({}))?, before);
    assert!(core.execute("file.insert_step", &json!({"path": path})).is_err());
    assert_eq!(core.execute("inspect.measure", &json!({}))?, before);
    core.execute("edit.undo", &json!({}))?;
    assert_eq!(core.execute("inspect.measure", &json!({}))?["body_count"], 0);
    core.execute("edit.redo", &json!({}))?;
    assert_eq!(core.execute("inspect.measure", &json!({}))?, before);
    Ok(())
}
