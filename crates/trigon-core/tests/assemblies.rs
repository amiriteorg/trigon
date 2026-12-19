use serde_json::json;
use std::path::Path;
use trigon_core::Core;

fn plate(path: &Path, length: f64) -> Result<(), String> {
    let mut part = Core::default();
    part.execute("solid.box", &json!({"name":"Base","length":length,"width":10,"height":3}))?;
    part.save(&path.to_string_lossy())?;
    Ok(())
}

fn volume(core: &mut Core) -> Result<f64, String> {
    core.execute("inspect.measure", &json!({}))?["total"]["volume_mm3"].as_f64().ok_or("missing volume".into())
}

#[test]
fn assembly_reuses_parts_and_updates_both_occurrences_after_moving() -> Result<(), String> {
    let dir = std::env::temp_dir().join(format!("trigon-assembly-{}", std::process::id()));
    let origin = dir.join("original");
    let moved = dir.join("moved");
    std::fs::create_dir_all(&origin).map_err(|e| e.to_string())?;
    let source = origin.join("plate.trigon");
    plate(&source, 20.0)?;
    let mut core = Core::default();
    for x in [0, 25] {
        core.execute("component.insert_design", &json!({"path":source,"translate":[x,0,0],"reuse":true,"structure":true}))?;
    }
    let assembly = origin.join("pair.trigon");
    core.save(&assembly.to_string_lossy())?;
    std::fs::rename(&origin, &moved).map_err(|e| e.to_string())?;
    let mut reopened = Core::default();
    let path = moved.join("pair.trigon");
    reopened.open(&path.to_string_lossy())?;
    let links = reopened.execute("component.links", &json!({}))?;
    assert_eq!(links["links"][0]["found"], true, "{links}");
    assert_eq!(links["links"][0]["changed"], false, "{links}");
    assert_eq!(links["links"].as_array().map(Vec::len), Some(1));
    let bom = reopened.execute("assembly.bom", &json!({}))?;
    assert_eq!(bom["rows"][0]["count"], 2, "{bom}");
    assert!((volume(&mut reopened)? - 1200.0).abs() < 1e-5);
    let interference = |c: &mut Core| c.execute("inspect.interference", &json!({"skip_within":"component"}));
    assert_eq!(interference(&mut reopened)?["interferences"], json!([]));
    let source = moved.join("plate.trigon");
    let resolved = Path::new(links["links"][0]["file"].as_str().ok_or("missing resolved path")?);
    assert!(resolved.is_absolute());
    assert_eq!(resolved.canonicalize().map_err(|e| e.to_string())?, source.canonicalize().map_err(|e| e.to_string())?);
    // Edit the resolved source independently, as Open Source does after moving the project.
    let mut editor = Core::default();
    editor.open(&resolved.to_string_lossy())?;
    assert!((volume(&mut editor)? - 600.0).abs() < 1e-5);
    editor.execute("timeline.edit", &json!({"feature":"Base","set":{"length":"30"}}))?;
    editor.save(&resolved.to_string_lossy())?;
    assert_eq!(reopened.execute("component.links", &json!({}))?["links"][0]["changed"], true);
    assert!((volume(&mut reopened)? - 1200.0).abs() < 1e-5);
    reopened.open(&path.to_string_lossy())?;
    let pending = reopened.execute("component.links", &json!({}))?;
    assert_eq!(pending["links"][0]["changed"], true, "{pending}");
    assert!((volume(&mut reopened)? - 1200.0).abs() < 1e-5);
    let updated = reopened.execute("component.update_links", &json!({"component":links["links"][0]["component"]}))?;
    assert_eq!(reopened.execute("component.links", &json!({}))?["links"][0]["changed"], false);
    assert_eq!(updated["updated"], json!(["plate"]), "{updated}");
    assert!((volume(&mut reopened)? - 1800.0).abs() < 1e-5);
    assert_eq!(interference(&mut reopened)?["interferences"].as_array().map(Vec::len), Some(1));
    reopened.execute("edit.undo", &json!({}))?;
    assert!((volume(&mut reopened)? - 1200.0).abs() < 1e-5);
    reopened.execute("edit.redo", &json!({}))?;
    assert!(reopened.execute("component.insert_design", &json!({"path":path})).is_err());
    reopened.save(&path.to_string_lossy())?;
    std::fs::remove_file(&source).map_err(|e| e.to_string())?;
    reopened.open(&path.to_string_lossy())?;
    assert_eq!(reopened.execute("component.links", &json!({}))?["links"][0]["found"], false);
    assert!(reopened.execute("component.update_links", &json!({})).is_err());
    assert!((volume(&mut reopened)? - 1800.0).abs() < 1e-5);
    let replacement = moved.join("new.trigon");
    plate(&replacement, 15.0)?;
    reopened.execute("component.relink", &json!({"component":links["links"][0]["component"],"path":replacement}))?;
    assert!((volume(&mut reopened)? - 900.0).abs() < 1e-5);
    assert_eq!(reopened.execute("assembly.bom", &json!({}))?["rows"][0]["count"], 2);
    std::fs::remove_dir_all(dir).map_err(|e| e.to_string())
}

#[test]
fn flexible_so101_keeps_its_joints_and_bom_after_reopening() -> Result<(), String> {
    let dir = std::env::temp_dir().join(format!("trigon-arm-{}", std::process::id()));
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let arm = dir.join("arm.trigon");
    let cell = dir.join("cell.trigon");
    let mut source = Core::default();
    source.execute("trigon.robot_build", &json!({"preset":"so-101","servo":"sts3250"}))?;
    source.save(&arm.to_string_lossy())?;
    let mut assembly = Core::default();
    assembly.execute("component.insert_design", &json!({"path":arm,"structure":true,"flexible":true,"reuse":true}))?;
    let rows = assembly.execute("assembly.bom", &json!({}))?["rows"].clone();
    assert!(rows.as_array().is_some_and(|r| r.len() >= 7), "{rows}");
    assembly.save(&cell.to_string_lossy())?;
    let mut reopened = Core::default();
    reopened.open(&cell.to_string_lossy())?;
    assert_eq!(reopened.execute("assembly.bom", &json!({}))?["rows"], rows);
    let list = reopened.execute("joint.list", &json!({}))?;
    assert_eq!(list["joints"].as_array().map(Vec::len), Some(6), "{list}");
    assert_eq!(list["conflicts"], json!([]));
    let driven = reopened.execute("joint.drive", &json!({"joint":"shoulder_pan","value":15}))?;
    assert_eq!(driven["moved"], true, "{driven}");
    std::fs::remove_dir_all(dir).map_err(|e| e.to_string())
}

#[test]
fn batch_update_keeps_unreadable_geometry_and_undoes_all_successes_together() -> Result<(), String> {
    let dir = std::env::temp_dir().join(format!("trigon-batch-{}", std::process::id()));
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let mut parent = Core::default();
    let mut ids = Vec::new();
    for (index, name) in ["left", "middle", "right"].iter().enumerate() {
        let path = dir.join(format!("{name}.trigon"));
        plate(&path, 10.0)?;
        let placed = parent.execute("component.insert_design", &json!({"path":path,"translate":[index*50,0,0],"structure":true,"reuse":true}))?;
        ids.push(placed["component"].clone());
    }
    let assembly = dir.join("cell.trigon");
    parent.save(&assembly.to_string_lossy())?;
    plate(&dir.join("left.trigon"), 20.0)?;
    plate(&dir.join("middle.trigon"), 25.0)?;
    plate(&dir.join("right.trigon"), 30.0)?;

    let links = parent.execute("component.links", &json!({}))?;
    assert_eq!(links["links"].as_array().map(Vec::len), Some(3));
    for link in links["links"].as_array().ok_or("missing links")? {
        assert_eq!(link["found"], true, "{link}");
        assert_eq!(link["changed"], true, "{link}");
    }
    assert!((volume(&mut parent)? - 900.0).abs() < 1e-5);
    // A selected file becomes unreadable between Check for Changes and Update Changed.
    std::fs::write(dir.join("middle.trigon"), b"broken design").map_err(|e| e.to_string())?;
    let steps = parent.execute("trigon.history", &json!({}))?["steps"].as_u64().ok_or("missing history")?;
    let result = parent.execute("component.update_links", &json!({"components":ids}))?;
    assert_eq!(result["updated"].as_array().map(Vec::len), Some(2), "{result}");
    assert_eq!(result["failed"][0]["component"], ids[1], "{result}");
    assert_eq!(result["failed"][0]["name"], "middle");
    assert!(result["warnings"].as_array().is_some_and(|w| !w.is_empty()), "{result}");
    assert_eq!(parent.execute("trigon.history", &json!({}))?["steps"], steps + 1);
    assert!((volume(&mut parent)? - 1800.0).abs() < 1e-5);
    parent.execute("edit.undo", &json!({}))?;
    assert!((volume(&mut parent)? - 900.0).abs() < 1e-5);
    parent.execute("edit.redo", &json!({}))?;
    parent.save(&assembly.to_string_lossy())?;
    parent.open(&assembly.to_string_lossy())?;
    assert!((volume(&mut parent)? - 1800.0).abs() < 1e-5);
    let links = parent.execute("component.links", &json!({}))?;
    assert_eq!(links["links"].as_array().map(Vec::len), Some(3));
    for link in links["links"].as_array().ok_or("missing links")? {
        let expected = if link["component"] == ids[1] { json!(null) } else { json!(false) };
        assert_eq!(link["changed"], expected, "{link}");
    }
    // A repaired source still needs an explicit update.
    plate(&dir.join("middle.trigon"), 25.0)?;
    let links = parent.execute("component.links", &json!({}))?;
    assert_eq!(links["links"].as_array().map(Vec::len), Some(3));
    for link in links["links"].as_array().ok_or("missing links")? {
        assert_eq!(link["changed"], link["component"] == ids[1], "{link}");
    }
    std::fs::remove_dir_all(dir).map_err(|e| e.to_string())
}

#[test]
fn nested_refresh_after_move_distinguishes_internal_and_cross_placement_overlaps() -> Result<(), String> {
    let dir = std::env::temp_dir().join(format!("trigon-nested-{}", std::process::id()));
    let origin = dir.join("original");
    let moved = dir.join("moved");
    std::fs::create_dir_all(&origin).map_err(|e| e.to_string())?;
    plate(&origin.join("plate.trigon"), 10.0)?;
    for (source, parent, spacing) in [("plate", "pair", 8), ("pair", "cell", 22)] {
        let mut core = Core::default();
        for x in [0, spacing] {
            core.execute(
                "component.insert_design",
                &json!({"path":origin.join(format!("{source}.trigon")),"translate":[x,0,0],"structure":true,"reuse":true}),
            )?;
        }
        core.save(&origin.join(format!("{parent}.trigon")).to_string_lossy())?;
    }
    std::fs::rename(&origin, &moved).map_err(|e| e.to_string())?;
    plate(&moved.join("plate.trigon"), 16.0)?;
    let path = moved.join("cell.trigon");
    let mut cell = Core::default();
    cell.open(&path.to_string_lossy())?;
    // The cell links to the saved pair, not directly to its plate.
    assert_eq!(cell.execute("component.update_links", &json!({}))?["unchanged"], json!(["pair"]));
    let between = |c: &mut Core| c.execute("inspect.interference", &json!({"skip_within":"component"}));
    assert_eq!(between(&mut cell)?["count"], 0);
    assert_eq!(cell.execute("inspect.interference", &json!({}))?["count"], 2);

    let mut pair = Core::default();
    let pair_path = moved.join("pair.trigon");
    pair.open(&pair_path.to_string_lossy())?;
    assert_eq!(pair.execute("component.update_links", &json!({}))?["updated"], json!(["plate"]));
    pair.save(&pair_path.to_string_lossy())?;
    assert_eq!(cell.execute("component.links", &json!({}))?["links"][0]["changed"], true);
    assert!((volume(&mut cell)? - 1200.0).abs() < 1e-5);
    assert_eq!(cell.execute("component.update_links", &json!({}))?["updated"], json!(["pair"]));
    assert_eq!(cell.execute("inspect.interference", &json!({}))?["count"], 3);
    cell.execute("edit.undo", &json!({}))?;
    assert_eq!(between(&mut cell)?["count"], 0);
    assert!((volume(&mut cell)? - 1200.0).abs() < 1e-5);
    cell.execute("edit.redo", &json!({}))?;
    cell.save(&path.to_string_lossy())?;
    cell.open(&path.to_string_lossy())?;
    assert!((volume(&mut cell)? - 1920.0).abs() < 1e-5);
    assert_eq!(cell.execute("assembly.bom", &json!({}))?["rows"][0]["count"], 4);
    // A flat purchasing list and the nested build list describe the same four plates.
    let history = cell.execute("trigon.history", &json!({}))?;
    let top = cell.execute("assembly.bom", &json!({"levels":"top"}))?;
    assert_eq!(top["rows"].as_array().map(Vec::len), Some(1), "{top}");
    assert_eq!(top["rows"][0]["count"], 2, "{top}");
    let csv = moved.join("build.csv");
    let build = cell.execute("assembly.bom", &json!({"levels":"all","path":csv,"format":"csv"}))?;
    assert_eq!(build["rows"].as_array().map(Vec::len), Some(2), "{build}");
    assert_eq!(build["rows"][1]["item"], "1.1", "{build}");
    assert_eq!(build["rows"][1]["each"], 2);
    assert_eq!(build["rows"][1]["count"], 4);
    let text = std::fs::read_to_string(csv).map_err(|e| e.to_string())?;
    let lines: Vec<_> = text.lines().collect();
    assert_eq!(lines.len(), 3, "{text}");
    assert!(lines[1].starts_with(r#""1","","","","2","pair""#), "{text}");
    assert!(lines[2].starts_with(r#""1.1","","","","4","plate""#), "{text}");
    assert_eq!(cell.execute("trigon.history", &json!({}))?, history);
    let report = between(&mut cell)?;
    assert_eq!(report["unchecked"], json!([]));
    assert_eq!(report["count"], 1, "{report}");
    let hit = &report["interferences"][0];
    assert_ne!(hit["a_part"]["path_ids"][0], hit["b_part"]["path_ids"][0]);
    assert!((hit["volume_mm3"].as_f64().ok_or("missing overlap")? - 60.0).abs() < 1e-5);
    std::fs::remove_dir_all(dir).map_err(|e| e.to_string())
}

#[test]
fn selective_refresh_defers_a_collision_across_save_and_reopen() -> Result<(), String> {
    let dir = std::env::temp_dir().join(format!("trigon-selective-{}", std::process::id()));
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let mut parent = Core::default();
    let mut ids = Vec::new();
    for (i, length) in [15.0, 25.0, 18.0].into_iter().enumerate() {
        let path = dir.join(format!("plate{i}.trigon"));
        plate(&path, 10.0)?;
        let placed = parent.execute("component.insert_design", &json!({"path":path,"translate":[i*20,0,0],"structure":true,"reuse":true}))?;
        ids.push(placed["component"].clone());
        plate(&path, length)?;
    }
    let collisions = |c: &mut Core| c.execute("inspect.interference", &json!({"skip_within":"component"}));
    let reply = parent.execute("component.update_links", &json!({"components":[ids[0],ids[2]]}))?;
    assert_eq!(reply["updated"].as_array().map(Vec::len), Some(2), "{reply}");
    assert!((volume(&mut parent)? - 1290.0).abs() < 1e-5);
    parent.execute("edit.undo", &json!({}))?;
    assert!((volume(&mut parent)? - 900.0).abs() < 1e-5);
    parent.execute("edit.redo", &json!({}))?;
    let cell = dir.join("cell.trigon");
    parent.save(&cell.to_string_lossy())?;
    let mut reopened = Core::default();
    reopened.open(&cell.to_string_lossy())?;
    let links = reopened.execute("component.links", &json!({}))?;
    let rows = links["links"].as_array().ok_or("missing links")?;
    assert_eq!(rows.len(), 3);
    for link in rows {
        assert_eq!(link["changed"], link["component"] == ids[1], "{link}");
    }
    assert!((volume(&mut reopened)? - 1290.0).abs() < 1e-5);
    assert_eq!(collisions(&mut reopened)?["count"], 0);
    reopened.execute("component.update_links", &json!({"components":[ids[1]]}))?;
    assert_eq!(collisions(&mut reopened)?["count"], 1);
    reopened.execute("edit.undo", &json!({}))?;
    assert_eq!(collisions(&mut reopened)?["count"], 0);
    std::fs::remove_dir_all(dir).map_err(|e| e.to_string())
}

#[test]
fn repeated_arms_keep_independent_joint_modes() -> Result<(), String> {
    let dir = std::env::temp_dir().join(format!("trigon-joint-modes-{}", std::process::id()));
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let arm = dir.join("arm.trigon");
    let cell = dir.join("cell.trigon");
    let mut source = Core::default();
    source.execute("trigon.robot_build", &json!({"preset":"so-101","servo":"sts3250"}))?;
    source.save(&arm.to_string_lossy())?;
    let mut parent = Core::default();
    let mut place = |x| parent.execute("component.insert_design", &json!({"path":arm,"structure":true,"reuse":true,"translate":[x,0,0]}));
    let first = place(0)?;
    let second = place(1000)?;
    let component = first["component"].as_u64().ok_or("missing component")?;
    assert_eq!(second["component"], component);
    let first = first["occurrence"].as_u64().ok_or("missing first placement")?;
    let second = second["occurrence"].as_u64().ok_or("missing second placement")?;
    assert_ne!(first, second);
    let list = parent.execute("component.list", &json!({}))?;
    let copies: Vec<_> = list["components"]
        .as_array()
        .ok_or("missing components")?
        .iter()
        .filter_map(|c| c["children"].as_array())
        .flatten()
        .filter(|child| child["component"] == component)
        .map(|child| child["id"].clone())
        .collect();
    assert_eq!(copies, [first, second]);
    let rows = parent.execute("assembly.bom", &json!({}))?["rows"].clone();
    let mode = |id: u64, flexible: bool| json!({"component":component,"occurrence":id,"flexible":flexible});
    let joints = |c: &mut Core| -> Result<usize, String> {
        c.execute("joint.list", &json!({}))?["joints"].as_array().map(Vec::len).ok_or("no joint list".into())
    };
    assert_eq!(joints(&mut parent)?, 0);
    assert_eq!(parent.execute("component.link_mode", &mode(second, true))?["flexible"], json!([second]));
    assert_eq!(joints(&mut parent)?, 6);
    parent.execute("component.link_mode", &mode(first, true))?;
    assert_eq!(joints(&mut parent)?, 12);
    parent.save(&cell.to_string_lossy())?;
    parent.open(&cell.to_string_lossy())?;
    assert_eq!(joints(&mut parent)?, 12);
    std::fs::remove_file(&arm).map_err(|e| e.to_string())?;
    parent.execute("component.link_mode", &mode(second, false))?;
    let links = parent.execute("component.links", &json!({}))?;
    assert_eq!(links["links"][0]["structure"], true);
    assert_eq!(links["links"][0]["flexible"], json!([first]), "{links}");
    assert_eq!(joints(&mut parent)?, 6);
    assert_eq!(parent.execute("assembly.bom", &json!({}))?["rows"], rows);
    parent.execute("edit.undo", &json!({}))?;
    assert_eq!(joints(&mut parent)?, 12);
    parent.execute("edit.redo", &json!({}))?;
    assert_eq!(joints(&mut parent)?, 6);
    let local = parent.execute("component.break_link", &json!({"component":component}))?;
    assert_eq!(local["history"], false);
    assert!(local["notices"].as_array().is_some_and(|n| !n.is_empty()), "{local}");
    assert_eq!(joints(&mut parent)?, 0);
    assert_eq!(parent.execute("assembly.bom", &json!({}))?["rows"], rows);
    parent.execute("edit.undo", &json!({}))?;
    assert_eq!(joints(&mut parent)?, 6);
    assert_eq!(parent.execute("component.links", &json!({}))?["links"][0]["flexible"], json!([first]));
    std::fs::remove_dir_all(dir).map_err(|e| e.to_string())
}

#[test]
fn making_a_shared_part_local_preserves_placements_and_undo_offline() -> Result<(), String> {
    let dir = std::env::temp_dir().join(format!("trigon-local-{}", std::process::id()));
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let source = dir.join("plate.trigon");
    let cell = dir.join("cell.trigon");
    plate(&source, 20.0)?;
    let mut parent = Core::default();
    for x in [0, 15] {
        parent.execute("component.insert_design", &json!({"path":source,"structure":true,"reuse":true,"translate":[x,0,0]}))?;
    }
    parent.save(&cell.to_string_lossy())?;
    let links = |c: &mut Core| c.execute("component.links", &json!({})).map(|r| r["links"].clone());
    let original = links(&mut parent)?;
    let target = json!({"component":original[0]["component"]});
    let online = parent.execute("component.break_link", &target)?;
    assert_eq!(online["history"], true, "{online}");
    assert_eq!(links(&mut parent)?, json!([]));
    parent.execute("edit.undo", &json!({}))?;
    assert_eq!(links(&mut parent)?, original);

    std::fs::remove_file(&source).map_err(|e| e.to_string())?;
    parent.open(&cell.to_string_lossy())?;
    let rows = parent.execute("assembly.bom", &json!({}))?["rows"].clone();
    assert_eq!(rows[0]["count"], 2);
    let offline = parent.execute("component.break_link", &target)?;
    assert_eq!(offline["history"], false);
    assert!(offline["warnings"].as_array().is_some_and(|w| !w.is_empty()), "{offline}");
    assert_eq!(links(&mut parent)?, json!([]));
    parent.execute("edit.undo", &json!({}))?;
    assert_eq!(links(&mut parent)?[0]["found"], false);
    parent.execute("edit.redo", &json!({}))?;
    parent.save(&cell.to_string_lossy())?;
    plate(&source, 40.0)?;
    parent.open(&cell.to_string_lossy())?;
    assert_eq!(links(&mut parent)?, json!([]));
    assert_eq!(parent.execute("assembly.bom", &json!({}))?["rows"], rows);
    assert!((volume(&mut parent)? - 1200.0).abs() < 1e-5);
    let hits = parent.execute("inspect.interference", &json!({"skip_within":"component"}))?;
    assert_eq!(hits["count"], 1);
    assert!((hits["interferences"][0]["volume_mm3"].as_f64().ok_or("missing overlap")? - 150.0).abs() < 1e-5);
    std::fs::remove_dir_all(dir).map_err(|e| e.to_string())
}

#[test]
fn replacing_one_plate_preserves_its_position_and_sibling() -> Result<(), String> {
    let dir = std::env::temp_dir().join(format!("trigon-swap-{}", std::process::id()));
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let short = dir.join("short.trigon");
    let long = dir.join("long.trigon");
    let pair = dir.join("pair.trigon");
    plate(&short, 20.0)?;
    plate(&long, 30.0)?;
    let mut parent = Core::default();
    let mut place = |x| parent.execute("component.insert_design", &json!({"path":short,"structure":true,"reuse":true,"translate":[x,0,0]}));
    let first = place(0)?;
    let second = place(25)?;
    assert_eq!(first["component"], second["component"]);
    let swap = parent.execute("component.relink", &json!({"component":second["component"],"occurrence":second["occurrence"],"path":long}))?;
    assert_ne!(swap["component"], first["component"]);
    let check = |core: &mut Core| -> Result<(), String> {
        let list = core.execute("component.list", &json!({}))?;
        let children: Vec<_> =
            list["components"].as_array().ok_or("missing components")?.iter().filter_map(|c| c["children"].as_array()).flatten().collect();
        for (placement, component, x) in [(&first, &first["component"], 0.0), (&second, &swap["component"], 25.0)] {
            let child = children.iter().find(|c| c["id"] == placement["occurrence"]).ok_or("lost placement")?;
            assert_eq!(&child["component"], component);
            assert_eq!(child["transform"][3], json!([x, 0.0, 0.0, 1.0]));
        }
        let bom = core.execute("assembly.bom", &json!({}))?;
        let rows = bom["rows"].as_array().ok_or("missing rows")?;
        assert_eq!(rows.len(), 2);
        assert!(rows.iter().all(|r| r["count"] == 1));
        assert!((volume(core)? - 1500.0).abs() < 1e-5);
        assert_eq!(core.execute("inspect.interference", &json!({}))?["interferences"], json!([]));
        Ok(())
    };
    check(&mut parent)?;
    parent.execute("edit.undo", &json!({}))?;
    assert_eq!(parent.execute("assembly.bom", &json!({}))?["rows"][0]["count"], 2);
    assert!((volume(&mut parent)? - 1200.0).abs() < 1e-5);
    parent.execute("edit.redo", &json!({}))?;
    parent.save(&pair.to_string_lossy())?;
    let mut reopened = Core::default();
    reopened.open(&pair.to_string_lossy())?;
    check(&mut reopened)?;
    std::fs::remove_dir_all(dir).map_err(|e| e.to_string())
}

#[test]
fn duplicate_from_a_moved_plate_offline_then_update_both() -> Result<(), String> {
    let dir = std::env::temp_dir().join(format!("trigon-duplicate-{}", std::process::id()));
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let source = dir.join("plate.trigon");
    let pair = dir.join("pair.trigon");
    plate(&source, 20.0)?;
    let mut parent = Core::default();
    let first = parent.execute("component.insert_design", &json!({"path":source,"structure":true,"reuse":true,"translate":[40,5,0]}))?;
    parent.save(&pair.to_string_lossy())?;
    std::fs::remove_file(&source).map_err(|e| e.to_string())?;
    parent.open(&pair.to_string_lossy())?;
    let second = parent.execute("occurrence.copy", &json!({"occurrence":first["occurrence"],"translate":[-25,0,0]}))?;
    assert_eq!(second["component"], first["component"]);
    assert_ne!(second["occurrence"], first["occurrence"]);
    let count = |c: &mut Core| -> Result<u64, String> {
        c.execute("assembly.bom", &json!({}))?["rows"][0]["count"].as_u64().ok_or("missing quantity".into())
    };
    assert_eq!(count(&mut parent)?, 2);
    parent.execute("edit.undo", &json!({}))?;
    assert_eq!(count(&mut parent)?, 1);
    parent.execute("edit.redo", &json!({}))?;
    parent.save(&pair.to_string_lossy())?;
    let mut reopened = Core::default();
    reopened.open(&pair.to_string_lossy())?;
    let links = reopened.execute("component.links", &json!({}))?;
    assert_eq!(links["links"].as_array().map(Vec::len), Some(1));
    assert_eq!(links["links"][0]["found"], false);
    assert_eq!(count(&mut reopened)?, 2);
    let list = reopened.execute("component.list", &json!({}))?;
    let children = list["components"][0]["children"].as_array().ok_or("missing children")?;
    for (placement, x) in [(&first, 40.0), (&second, 15.0)] {
        let child = children.iter().find(|c| c["id"] == placement["occurrence"]).ok_or("missing placement")?;
        assert_eq!(child["transform"][3], json!([x, 5.0, 0.0, 1.0]));
    }
    let collisions = |c: &mut Core| c.execute("inspect.interference", &json!({"skip_within":"component"}));
    assert_eq!(collisions(&mut reopened)?["interferences"], json!([]));
    plate(&source, 30.0)?;
    reopened.execute("component.update_links", &json!({"component":first["component"]}))?;
    assert!((volume(&mut reopened)? - 1800.0).abs() < 1e-5);
    assert_eq!(collisions(&mut reopened)?["interferences"].as_array().map(Vec::len), Some(1));
    std::fs::remove_dir_all(dir).map_err(|e| e.to_string())
}

fn reopen_link_offline(name: &str, source: &mut Core, mut parent: Core) -> Result<Core, String> {
    let dir = std::env::temp_dir().join(format!("trigon-bom-{name}-{}", std::process::id()));
    std::fs::create_dir(&dir).map_err(|e| e.to_string())?;
    let unit = dir.join("unit.trigon");
    let assembly = dir.join("parent.trigon");
    source.save(&unit.to_string_lossy())?;
    parent.execute("component.insert_design", &json!({"path":unit,"structure":true}))?;
    parent.save(&assembly.to_string_lossy())?;
    std::fs::remove_file(unit).map_err(|e| e.to_string())?;
    let mut reopened = Core::default();
    reopened.open(&assembly.to_string_lossy())?;
    std::fs::remove_dir_all(dir).map_err(|e| e.to_string())?;
    Ok(reopened)
}

#[test]
fn offline_bom_uses_source_parameters_for_cable_length_and_number() -> Result<(), String> {
    let mut source = Core::default();
    source.execute("parameters.add", &json!({"name":"span","expression":"500 mm"}))?;
    source.execute("solid.box", &json!({"length":10,"width":10,"height":10}))?;
    source.execute("component.create", &json!({"name":"Cable","virtual":true,"bom_quantity":"2 * span + 50 mm"}))?;
    source.execute("component.metadata.set", &json!({"component":"Cable","part_number_expression":"'CAB-' + number(span, 0)"}))?;
    source.execute("component.activate", &json!({"component":"root"}))?;
    let mut parent = Core::default();
    parent.execute("parameters.add", &json!({"name":"span","expression":"3000 mm"}))?;
    let mut reopened = reopen_link_offline("cable", &mut source, parent)?;
    let bom = reopened.execute("assembly.bom", &json!({"levels":"all"}))?;
    let cable = bom["rows"].as_array().and_then(|rows| rows.iter().find(|r| r["definition"] == "Cable")).ok_or("missing cable")?;
    assert_eq!(cable["quantity"], 1050.0);
    assert_eq!(cable["quantity_unit"], "mm");
    assert_eq!(cable["part_number"], "CAB-500");
    Ok(())
}

#[test]
fn offline_bom_retains_suppressed_pin_only_when_requested() -> Result<(), String> {
    let mut source = Core::default();
    source.execute("solid.box", &json!({"name":"Base","length":10,"width":10,"height":10}))?;
    source.execute("component.create", &json!({"name":"Pin","activate":true}))?;
    source.execute("solid.box", &json!({"name":"PinBlock","length":5,"width":5,"height":5}))?;
    source.execute("component.metadata.set", &json!({"component":"Pin","part_number":"PN-040"}))?;
    source.execute("timeline.suppress", &json!({"feature":"PinBlock","suppressed":true}))?;
    source.execute("component.activate", &json!({"component":"root"}))?;
    let mut reopened = reopen_link_offline("pin", &mut source, Core::default())?;
    let csv = std::env::temp_dir().join(format!("trigon-suppressed-{}.csv", std::process::id()));
    for show in [true, false] {
        let options = json!({"levels":"all","show_suppressed_parts":show});
        let bom = reopened.execute("assembly.bom", &options)?;
        let rows = bom["rows"].as_array().ok_or("missing BOM rows")?;
        assert_eq!(rows.iter().any(|r| r["part_number"] == "PN-040"), show, "{bom}");
        assert!(bom.get("warnings").is_none(), "{bom}");
        let mut export = options.clone();
        export["format"] = json!("csv");
        export["path"] = json!(csv);
        reopened.execute("assembly.bom", &export)?;
        let contents = std::fs::read_to_string(&csv).map_err(|e| e.to_string())?;
        std::fs::remove_file(&csv).map_err(|e| e.to_string())?;
        assert!(contents.contains("part_number"), "{contents}");
        assert_eq!(contents.contains("PN-040"), show, "{contents}");
    }
    let default = reopened.execute("assembly.bom", &json!({"levels":"all"}))?;
    assert_eq!(default["show_suppressed_parts"], false);
    Ok(())
}

#[test]
fn moving_one_linked_copy_offline_clears_overlap_and_survives_refresh() -> Result<(), String> {
    let dir = std::env::temp_dir().join(format!("trigon-move-{}", std::process::id()));
    std::fs::create_dir(&dir).map_err(|e| e.to_string())?;
    let source = dir.join("plate.trigon");
    let pair = dir.join("pair.trigon");
    plate(&source, 20.0)?;
    let mut parent = Core::default();
    let first = parent.execute("component.insert_design", &json!({"path":source,"structure":true,"translate":[40,5,0]}))?;
    let second = parent.execute("occurrence.copy", &json!({"occurrence":first["occurrence"],"translate":[-15,0,0]}))?;
    parent.save(&pair.to_string_lossy())?;
    std::fs::remove_file(&source).map_err(|e| e.to_string())?;
    parent.open(&pair.to_string_lossy())?;
    let check = |c: &mut Core, second_x: f64, collisions: usize| -> Result<(), String> {
        let list = c.execute("component.list", &json!({}))?;
        let children = list["components"][0]["children"].as_array().ok_or("missing children")?;
        for (placement, x) in [(&first, 40.0), (&second, second_x)] {
            let child = children.iter().find(|c| c["id"] == placement["occurrence"]).ok_or("missing placement")?;
            assert_eq!(child["transform"][3], json!([x, 5.0, 0.0, 1.0]));
        }
        let report = c.execute("inspect.interference", &json!({"skip_within":"component"}))?;
        assert_eq!(report["interferences"].as_array().map(Vec::len), Some(collisions), "{report}");
        assert_eq!(c.execute("assembly.bom", &json!({}))?["rows"][0]["count"], 2);
        Ok(())
    };
    check(&mut parent, 25.0, 1)?;
    let delta = json!({"occurrence":second["occurrence"],"translate":[-10,0,0],"space":"local"});
    parent.execute("occurrence.ground", &json!({"occurrence":second["occurrence"],"grounded":true}))?;
    assert!(parent.execute("occurrence.move", &delta).is_err());
    check(&mut parent, 25.0, 1)?;
    parent.execute("occurrence.ground", &json!({"occurrence":second["occurrence"],"grounded":false}))?;
    parent.execute("occurrence.move", &delta)?;
    check(&mut parent, 15.0, 0)?;
    parent.execute("edit.undo", &json!({}))?;
    check(&mut parent, 25.0, 1)?;
    parent.execute("edit.redo", &json!({}))?;
    parent.save(&pair.to_string_lossy())?;
    let mut reopened = Core::default();
    reopened.open(&pair.to_string_lossy())?;
    check(&mut reopened, 15.0, 0)?;
    plate(&source, 30.0)?;
    reopened.execute("component.update_links", &json!({"component":first["component"]}))?;
    check(&mut reopened, 15.0, 1)?;
    std::fs::remove_dir_all(dir).map_err(|e| e.to_string())
}

#[test]
fn linked_copy_stops_before_its_sibling_offline() -> Result<(), String> {
    let dir = std::env::temp_dir().join(format!("trigon-stop-{}", std::process::id()));
    std::fs::create_dir(&dir).map_err(|e| e.to_string())?;
    let source = dir.join("plate.trigon");
    let pair = dir.join("pair.trigon");
    plate(&source, 20.0)?;
    let mut parent = Core::default();
    let first = parent.execute("component.insert_design", &json!({"path":source,"structure":true}))?;
    let copy = parent.execute("occurrence.copy", &json!({"occurrence":first["occurrence"],"translate":[50,0,0]}))?;
    parent.save(&pair.to_string_lossy())?;
    std::fs::remove_file(&source).map_err(|e| e.to_string())?;
    parent.open(&pair.to_string_lossy())?;
    let check = |c: &mut Core, gap: f64| -> Result<(), String> {
        let list = c.execute("component.list", &json!({}))?;
        let children = list["components"][0]["children"].as_array().ok_or("missing children")?;
        for (placement, x) in [(&first, 0.0), (&copy, 20.0 + gap)] {
            let child = children.iter().find(|c| c["id"] == placement["occurrence"]).ok_or("missing placement")?;
            let actual = child["transform"][3][0].as_f64().ok_or("missing x")?;
            assert!((x..=x + 0.01).contains(&actual), "{child}");
        }
        let report = c.execute("inspect.interference", &json!({"skip_within":"component"}))?;
        assert_eq!(report["interferences"], json!([]), "{report}");
        assert_eq!(c.execute("assembly.bom", &json!({}))?["rows"][0]["count"], 2);
        Ok(())
    };
    for gap in [2.0, 0.0] {
        let args = json!({"occurrence":copy["occurrence"],"space":"local","translate":[-100,0,0],"until_contact":{"clearance":gap}});
        let moved = parent.execute("occurrence.move", &args)?;
        let stop = &moved["until_contact"];
        let travel = stop["travel_mm"].as_f64().ok_or("missing travel")?;
        assert!((29.99 - gap..=30.0 - gap).contains(&travel), "{stop}");
        assert!(stop["stopped_by"]["b"].is_string(), "{stop}");
        assert_eq!(stop["unchecked"], json!([]));
        check(&mut parent, gap)?;
        parent.execute("edit.undo", &json!({}))?;
        check(&mut parent, 30.0)?;
    }
    parent.execute("edit.redo", &json!({}))?;
    parent.save(&pair.to_string_lossy())?;
    let mut reopened = Core::default();
    reopened.open(&pair.to_string_lossy())?;
    check(&mut reopened, 0.0)?;
    std::fs::remove_dir_all(dir).map_err(|e| e.to_string())
}
