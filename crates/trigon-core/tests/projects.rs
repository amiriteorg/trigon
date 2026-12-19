//! Exercise the actual documents installed by the Apple apps, including relocated links.
use serde_json::json;
use std::f64::consts::PI;
use std::path::{Path, PathBuf};
use trigon_core::Core;

fn examples() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples")
}

fn load(path: &Path) -> Result<Core, String> {
    let mut core = Core::default();
    core.open(&path.to_string_lossy())?;
    Ok(core)
}

fn volume(core: &mut Core) -> Result<f64, String> {
    core.execute("inspect.measure", &json!({}))?["total"]["volume_mm3"].as_f64().ok_or("missing volume".into())
}

#[test]
fn every_bundled_project_has_renderable_geometry() -> Result<(), String> {
    let mut names = Vec::new();
    for entry in std::fs::read_dir(examples()).map_err(|e| e.to_string())? {
        let path = entry.map_err(|e| e.to_string())?.path();
        if path.extension().is_none_or(|s| s != "trigon") {
            continue;
        }
        let core = load(&path)?;
        let scene = core.scene();
        assert!(!scene.bodies.is_empty(), "{path:?}");
        for body in scene.bodies {
            assert!(!body.positions.is_empty() && body.positions.iter().all(|v| v.is_finite()), "{path:?}");
            assert_eq!(body.positions.len(), body.normals.len());
            assert!(!body.indices.is_empty() && body.indices.len() % 3 == 0);
            assert!(body.indices.iter().all(|&i| (i as usize) < body.positions.len() / 3));
        }
        names.push(path.file_name().ok_or("missing filename")?.to_owned());
    }
    for name in [
        "Planetary Gearbox.trigon",
        "Speaker.trigon",
        "Fixture Assembly.trigon",
        "Fixture Plate.trigon",
        "Fixture Pin.trigon",
        "Fixture Spacer.trigon",
    ] {
        assert!(names.iter().any(|s| s == name), "{name}");
    }
    Ok(())
}

#[test]
fn fixture_solids_match_their_dimensions() -> Result<(), String> {
    let plate = 6.0 * (100.0 * 60.0 - PI * (225.0 + 4.0 * 4.2 * 4.2));
    let spacer = 12.0 * PI * (64.0 - 4.2 * 4.2);
    let pin = PI * (16.0 * 18.0 + 49.0 * 3.0) - 27.0 * 3.0_f64.sqrt();
    for (name, expected) in [("Plate", plate), ("Spacer", spacer), ("Pin", pin), ("Assembly", plate + 4.0 * (spacer + pin))] {
        let mut core = load(&examples().join(format!("Fixture {name}.trigon")))?;
        let actual = volume(&mut core)?;
        assert!((actual - expected).abs() < 1e-5, "{name}: {actual} vs {expected}");
    }
    Ok(())
}

#[test]
fn fixture_survives_relocation_missing_pin_and_refresh() -> Result<(), Box<dyn std::error::Error>> {
    let folder = std::env::temp_dir().join(format!(
        "trigon-project-{}-{}",
        std::process::id(),
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH)?.as_nanos()
    ));
    std::fs::create_dir(&folder)?;
    for name in ["Assembly", "Plate", "Spacer"] {
        let file = format!("Fixture {name}.trigon");
        std::fs::copy(examples().join(&file), folder.join(file))?;
    }
    let path = folder.join("Fixture Assembly.trigon");
    let mut core = load(&path)?;
    let links = core.execute("component.links", &json!({}))?;
    let rows = links["links"].as_array().ok_or("no links")?;
    assert_eq!(rows.len(), 3);
    assert_eq!(rows.iter().filter(|v| v["found"] == false).count(), 1);
    let bom = core.execute("assembly.bom", &json!({}))?;
    let mut counts: Vec<_> = bom["rows"].as_array().ok_or("no BOM")?.iter().filter_map(|v| v["count"].as_u64()).collect();
    counts.sort();
    assert_eq!(counts, [1, 4, 4]);
    let before = volume(&mut core)?;
    let interference = core.execute("inspect.interference", &json!({"skip_within":"component"}))?;
    assert_eq!(interference["interferences"], json!([]));
    let pin = folder.join("Fixture Pin.trigon");
    let mut edited = load(&examples().join("Fixture Pin.trigon"))?;
    edited.execute("solid.cylinder", &json!({"radius":2,"height":1,"base":[0,0,-1],"operation":"join","targets":["Pin"]}))?;
    edited.save(&pin.to_string_lossy())?;
    let update = core.execute("component.update_links", &json!({}))?;
    assert_eq!(update["updated"].as_array().map(Vec::len), Some(1), "{update}");
    assert!((volume(&mut core)? - before - 16.0 * PI).abs() < 1e-5);
    core.execute("edit.undo", &json!({}))?;
    assert!((volume(&mut core)? - before).abs() < 1e-5);
    core.execute("edit.redo", &json!({}))?;
    core.save(&path.to_string_lossy())?;
    assert!((volume(&mut load(&path)?)? - before - 16.0 * PI).abs() < 1e-5);
    std::fs::remove_dir_all(folder)?;
    Ok(())
}
