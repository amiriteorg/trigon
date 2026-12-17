//! Procedural robotics, upgraded URDF import, inverse kinematics, and actuated multibody dynamics.
//!
//! Shared by both the native iPadOS/macOS app (`trigon-core`) and the AI MCP / CLI server
//! (`trigon`), so a robot built by an agent or loaded from a starter preset (`so-101`,
//! `microduck`) or imported from URDF looks, moves, simulates and exports identically everywhere.

use std::collections::{HashMap, HashSet};
use std::path::{Component, Path, PathBuf};

use serde_json::{Value, json};
use solidcraft_engine::Session;
use trigon_studio::{Material, Studio, Target};

use crate::urdf::{self, Frame, Geometry, IDENTITY, Joint, Link, Robot, Visual};

/// Built-in robot archetypes anyone (or any AI agent) can spawn in one call.
pub const PRESETS: &[&str] = &["so-101", "microduck"];

/// Built-in motion simulation presets matched automatically to the robot's joints.
pub const MOTION_PRESETS: &[&str] = &["gravity_drop", "wave", "pick_and_place", "walk_gait", "head_bob", "auto"];

/// A single geometric primitive or mesh inside a procedural link.
#[derive(Clone, Debug)]
struct SpecPart {
    geometry: Geometry,
    origin: Frame,
    /// Either a studio library material id (e.g. `"aluminium-brushed"`) or custom sRGB RGBA.
    material_id: Option<String>,
    color: Option<[f32; 4]>,
}

/// A link in a declarative robot specification (units: mm, radians internally).
#[derive(Clone, Debug)]
struct SpecLink {
    name: String,
    parts: Vec<SpecPart>,
}

/// A robot specification ready to be instantiated into a `Session` + `Studio`.
#[derive(Clone, Debug)]
struct RobotSpec {
    name: String,
    root_origin: Frame,
    grounded: bool,
    links: Vec<SpecLink>,
    joints: Vec<Joint>,
}

/// Adopt a studio library material or custom RGBA colour and assign it to `bodies`.
fn apply_appearance(studio: &mut Studio, bodies: &[String], material_id: Option<&str>, color: Option<[f32; 4]>, label: Option<&str>) {
    if bodies.is_empty() {
        return;
    }
    let resolved_id = if let Some(id) = material_id {
        if let Some(lib_mat) = trigon_studio::material::library().into_iter().find(|m| m.id == id) {
            Some(studio.adopt(&lib_mat))
        } else if studio.materials.iter().any(|m| m.id == id) {
            Some(id.to_string())
        } else {
            None
        }
    } else {
        None
    };
    let final_id = resolved_id.or_else(|| {
        let rgba = color?;
        let r8 = (rgba[0].clamp(0.0, 1.0) * 255.0).round() as u8;
        let g8 = (rgba[1].clamp(0.0, 1.0) * 255.0).round() as u8;
        let b8 = (rgba[2].clamp(0.0, 1.0) * 255.0).round() as u8;
        let a8 = (rgba[3].clamp(0.0, 1.0) * 255.0).round() as u8;
        let id = format!("robot-{r8:02x}{g8:02x}{b8:02x}{a8:02x}");
        let name = label.filter(|s| !s.is_empty()).map(str::to_owned).unwrap_or_else(|| format!("Robot #{r8:02X}{g8:02X}{b8:02X}"));
        let lin = urdf::srgb_to_linear([rgba[0], rgba[1], rgba[2]]);
        let transmission = if rgba[3] < 0.98 { (1.0 - rgba[3]).clamp(0.0, 0.95) } else { 0.0 };
        let mat = Material {
            id: id.clone(),
            name,
            base_color: lin,
            metallic: 0.04,
            roughness: if transmission > 0.0 { 0.12 } else { 0.42 },
            ior: 1.5,
            clearcoat: if r8 < 35 && g8 < 35 && b8 < 35 { 0.3 } else { 0.0 },
            clearcoat_roughness: 0.08,
            transmission,
            emission: [0.0; 3],
            texture: None,
        };
        if mat.check().is_ok() { Some(studio.adopt(&mat)) } else { None }
    });
    if let Some(mat_id) = final_id {
        for body in bodies {
            studio.assign(Target::Body { body: body.clone() }, &mat_id);
        }
    }
}

/// Where a URDF's mesh file is: `package://<package>/<path>` and plain paths are looked for
/// beside the URDF, a folder above it, and in a `meshes` folder beside it. Only there: a
/// path that climbs out (`..`) or is absolute is looked for by its file name alone, and
/// only mesh files are taken, so a URDF cannot reach other files.
pub fn resolve_urdf_mesh(dir: &Path, file: &str) -> Option<PathBuf> {
    const MESHES: [&str; 8] = ["stl", "obj", "ply", "3mf", "dae", "glb", "gltf", "off"];
    let rest = file.strip_prefix("file://").unwrap_or(file);
    let in_package = rest.strip_prefix("package://").map(|r| r.split_once('/').map_or(r, |(_, p)| p));
    let tail = Path::new(in_package.unwrap_or(rest));
    let name = tail.file_name()?;
    let ext = Path::new(name).extension()?.to_str()?.to_ascii_lowercase();
    if !MESHES.contains(&ext.as_str()) {
        return None;
    }
    let tame = tail.components().all(|c| matches!(c, Component::Normal(_) | Component::CurDir));
    let roots: Vec<PathBuf> = [Some(dir), dir.parent()].into_iter().flatten().filter_map(|d| d.canonicalize().ok()).collect();
    if roots.is_empty() {
        return None;
    }
    let mut candidates = vec![dir.join("meshes").join(name), dir.join(name)];
    if tame {
        candidates.insert(0, dir.join(tail));
        if let Some(up) = dir.parent() {
            candidates.insert(1, up.join(tail));
        }
    }
    candidates.into_iter().find(|c| c.is_file() && c.canonicalize().is_ok_and(|real| roots.iter().any(|r| real.starts_with(r))))
}

/// Instantiate a `RobotSpec` into `session` and `studio`, returning a structured summary.
fn instantiate_spec(session: &mut Session, studio: &mut Studio, spec: &RobotSpec, mesh_dir: Option<&Path>) -> Result<Value, String> {
    // Build a temporary `urdf::Robot` to reuse `world_frames` tree validation.
    let tree_robot = Robot {
        name: spec.name.clone(),
        links: spec.links.iter().map(|l| Link { name: l.name.clone(), visuals: Vec::new() }).collect(),
        joints: spec.joints.clone(),
    };
    let (root, rel_frames) = urdf::world_frames(&tree_robot)?;
    let frames: HashMap<String, Frame> = rel_frames.into_iter().map(|(k, f)| (k, urdf::mul(&spec.root_origin, &f))).collect();

    let mut warnings: Vec<String> = Vec::new();
    let run = |s: &mut Session, command: &str, params: Value| s.execute(command, &params).map_err(|e| format!("{command}: {e}"));
    let mut used_names: HashSet<String> = HashSet::new();
    // Extra mesh occurrences on a link, rigidly welded to the link's primary occurrence.
    let mut extra_mesh_welds: Vec<(String, String)> = Vec::new();

    for link in &spec.links {
        let at = frames.get(&link.name).copied().unwrap_or(IDENTITY);
        let mut bodies: Vec<String> = Vec::new();
        let mut mesh_component: Option<String> = None;
        let mut fresh = |base: &str| {
            let mut name = base.to_string();
            let mut k = 2usize;
            while !used_names.insert(name.clone()) {
                name = format!("{base} {k}");
                k += 1;
            }
            name
        };

        for (v_idx, part) in link.parts.iter().enumerate() {
            let place = urdf::mul(&at, &part.origin);
            let made: Option<Vec<String>> = match &part.geometry {
                Geometry::Box([x, y, z]) => {
                    let name = fresh(&link.name);
                    run(
                        session,
                        "solid.box",
                        json!({ "length": x, "width": y, "height": z, "corner": [-x / 2.0, -y / 2.0, -z / 2.0], "operation": "new", "body_name": name }),
                    )?;
                    run(session, "solid.move", json!({ "bodies": [name.clone()], "matrix": urdf::rows(&place) }))?;
                    Some(vec![name])
                }
                Geometry::Cylinder { radius, length } => {
                    let name = fresh(&link.name);
                    run(
                        session,
                        "solid.cylinder",
                        json!({ "radius": radius, "height": length, "base": [0.0, 0.0, -length / 2.0], "operation": "new", "body_name": name }),
                    )?;
                    run(session, "solid.move", json!({ "bodies": [name.clone()], "matrix": urdf::rows(&place) }))?;
                    Some(vec![name])
                }
                Geometry::Sphere { radius } => {
                    let name = fresh(&link.name);
                    run(session, "solid.sphere", json!({ "radius": radius, "operation": "new", "body_name": name }))?;
                    run(session, "solid.move", json!({ "bodies": [name.clone()], "matrix": urdf::rows(&place) }))?;
                    Some(vec![name])
                }
                Geometry::Mesh { file, scale } => {
                    let found = mesh_dir.and_then(|d| resolve_urdf_mesh(d, file)).or_else(|| {
                        let p = Path::new(file);
                        p.is_file().then(|| p.to_path_buf())
                    });
                    match found {
                        Some(path) => {
                            let (units, needs_scale) = mesh_units_for_scale(*scale);
                            let comp_name = if mesh_component.is_none() { link.name.clone() } else { format!("{} mesh {}", link.name, v_idx + 1) };
                            let r = run(session, "file.insert_mesh", json!({ "path": path.to_string_lossy(), "units": units, "name": comp_name }))?;
                            let occ = r["occurrence"]
                                .as_u64()
                                .map(Value::from)
                                .or_else(|| r["occurrence"].as_str().map(Value::from))
                                .ok_or("the mesh came in without an occurrence")?;
                            let comp_id = r["component"].as_u64();
                            // Collect bodies belonging to the newly imported mesh component for scaling & colouring.
                            let imported_bodies = component_bodies(session, comp_id, r["component_name"].as_str())?;
                            if needs_scale
                                && !imported_bodies.is_empty()
                                && let Err(err) = run(
                                    session,
                                    "solid.scale",
                                    json!({ "bodies": imported_bodies, "factors": [scale[0], scale[1], scale[2]], "origin": [0.0, 0.0, 0.0] }),
                                )
                            {
                                warnings.push(format!("{}: mesh scale {scale:?} could not be applied ({err})", link.name));
                            }
                            run(session, "occurrence.move", json!({ "occurrence": occ, "space": "world", "matrix": urdf::rows(&place) }))?;
                            apply_appearance(studio, &imported_bodies, part.material_id.as_deref(), part.color, Some(&link.name));
                            if mesh_component.is_none() {
                                mesh_component = comp_id.map(|c| c.to_string()).or_else(|| r["component_name"].as_str().map(str::to_owned));
                            } else if let Some(occ_name) = occurrence_name_for_component(session, comp_id, r["component_name"].as_str())? {
                                extra_mesh_welds.push((link.name.clone(), occ_name));
                            }
                        }
                        None => warnings.push(format!("{}: mesh {file} was not found beside the URDF", link.name)),
                    }
                    None
                }
            };
            if let Some(part_bodies) = made {
                apply_appearance(studio, &part_bodies, part.material_id.as_deref(), part.color, Some(&link.name));
                bodies.extend(part_bodies);
            }
        }

        // A link with nothing to show still participates in its joints via a tiny hidden 2 mm cube.
        if bodies.is_empty() && mesh_component.is_none() {
            let name = fresh(&link.name);
            run(
                session,
                "solid.box",
                json!({ "length": 2, "width": 2, "height": 2, "corner": [-1, -1, -1], "operation": "new", "body_name": name }),
            )?;
            run(session, "solid.move", json!({ "bodies": [name.clone()], "matrix": urdf::rows(&at) }))?;
            run(session, "browser.visibility", json!({ "visible": false, "items": [name.clone()] }))?;
            bodies.push(name);
        }

        let component = match mesh_component {
            Some(c) => c,
            None => {
                let first = bodies.remove(0);
                let r = run(session, "component.from_bodies", json!({ "bodies": [first] }))?;
                let made = r["components"][0]["id"].as_u64().map(|c| c.to_string()).or_else(|| r["components"][0].as_u64().map(|c| c.to_string()));
                made.unwrap_or(first)
            }
        };
        let renamed = run(
            session,
            "component.rename",
            json!({ "component": component.parse::<u64>().map(Value::from).unwrap_or(Value::from(component.clone())), "name": link.name }),
        );
        if renamed.is_err() {
            warnings.push(format!("{}: its component kept its own name", link.name));
        }
        if !bodies.is_empty() {
            run(session, "component.move_bodies", json!({ "bodies": bodies, "component": link.name }))?;
        }
    }

    let list = run(session, "component.list", json!({}))?;
    let occurrence_of = |name: &str| -> Option<String> {
        list["components"].as_array()?.iter().find(|c| c["name"] == name)?["occurrences"].as_array()?.first()?["name"].as_str().map(str::to_owned)
    };

    // Weld any secondary mesh occurrences rigidly to their parent link's primary occurrence.
    for (idx, (link_name, extra_occ)) in extra_mesh_welds.into_iter().enumerate() {
        if let Some(primary) = occurrence_of(&link_name) {
            let at = frames.get(&link_name).copied().unwrap_or(IDENTITY);
            let _ = run(
                session,
                "joint.as_built",
                json!({
                    "type": "rigid",
                    "a": primary,
                    "b": extra_occ,
                    "name": format!("{link_name}_mesh_weld_{}", idx + 1),
                    "at": { "occurrence": extra_occ, "point": [at[0][3], at[1][3], at[2][3]], "z": [0.0, 0.0, 1.0] }
                }),
            );
        }
    }

    let mut joint_names = Vec::new();
    for j in &spec.joints {
        let kind = match j.kind.as_str() {
            "revolute" | "continuous" => "revolute",
            "prismatic" => "slider",
            "fixed" => "rigid",
            "planar" => "planar",
            "ball" | "spherical" => "ball",
            other => {
                warnings.push(format!("joint {}: a {other} joint is left out", j.name));
                continue;
            }
        };
        let (Some(a), Some(b)) = (occurrence_of(&j.parent), occurrence_of(&j.child)) else {
            warnings.push(format!("joint {}: its links were not made", j.name));
            continue;
        };
        let frame = frames.get(&j.child).copied().unwrap_or(IDENTITY);
        let z = urdf::turn(&frame, j.axis);
        let mut params = json!({
            "type": kind,
            "a": a,
            "b": b,
            "name": j.name,
            "at": { "occurrence": b, "point": [frame[0][3], frame[1][3], frame[2][3]], "z": z }
        });
        if let Some((lo, hi)) = j.limit {
            let k = if kind == "revolute" { 180.0 / std::f64::consts::PI } else { 1000.0 };
            params["limits"] = json!([[lo * k, hi * k]]);
        }
        run(session, "joint.as_built", params)?;
        if j.effort.is_some() || j.velocity.is_some() || j.damping.is_some() || j.friction.is_some() {
            let mut dyn_p = json!({ "joint": j.name });
            if let Some(v) = j.effort {
                dyn_p["effort"] = json!(v);
            }
            if let Some(v) = j.velocity {
                dyn_p["velocity"] = json!(v);
            }
            if let Some(v) = j.damping {
                dyn_p["damping"] = json!(v);
            }
            if let Some(v) = j.friction {
                dyn_p["friction"] = json!(v);
            }
            if let Err(err) = run(session, "joint.dynamics", dyn_p) {
                warnings.push(format!("joint {}: dynamics skipped ({err})", j.name));
            }
        }
        joint_names.push(j.name.clone());
    }

    if spec.grounded
        && let Some(base) = occurrence_of(&root)
    {
        run(session, "occurrence.ground", json!({ "occurrence": base, "grounded": true }))?;
    }

    Ok(json!({
        "robot": spec.name,
        "root": root,
        "grounded": spec.grounded,
        "links": spec.links.len(),
        "joints": joint_names.len(),
        "joint_names": joint_names,
        "warnings": warnings,
    }))
}

fn mesh_units_for_scale(scale: [f64; 3]) -> (&'static str, bool) {
    let approx = |target: f64| scale.iter().all(|s| (s - target).abs() <= 1e-6);
    if approx(1.0) {
        ("m", false)
    } else if approx(0.001) {
        ("mm", false)
    } else if approx(0.01) {
        ("cm", false)
    } else if approx(0.0254) {
        ("in", false)
    } else {
        ("m", true)
    }
}

fn component_bodies(session: &mut Session, comp_id: Option<u64>, comp_name: Option<&str>) -> Result<Vec<String>, String> {
    let list = session.execute("component.list", &json!({})).map_err(|e| format!("component.list: {e}"))?;
    let found = list["components"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|c| comp_id.is_some_and(|id| c["id"].as_u64() == Some(id)) || comp_name.is_some_and(|n| c["name"].as_str() == Some(n)));
    Ok(found.and_then(|c| c["bodies"].as_array()).into_iter().flatten().filter_map(|b| b.as_str().map(str::to_owned)).collect())
}

fn occurrence_name_for_component(session: &mut Session, comp_id: Option<u64>, comp_name: Option<&str>) -> Result<Option<String>, String> {
    let list = session.execute("component.list", &json!({})).map_err(|e| format!("component.list: {e}"))?;
    let found = list["components"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|c| comp_id.is_some_and(|id| c["id"].as_u64() == Some(id)) || comp_name.is_some_and(|n| c["name"].as_str() == Some(n)));
    Ok(found.and_then(|c| c["occurrences"].as_array()).and_then(|a| a.first()).and_then(|o| o["name"].as_str()).map(str::to_owned))
}

/// Import a URDF robot from `{path}` or inline `{xml, base_dir?}` (optional `grounded?: bool`,
/// `clear?: bool`).
pub fn import_urdf(session: &mut Session, studio: &mut Studio, p: &Value) -> Result<Value, String> {
    if p.get("clear").and_then(Value::as_bool).unwrap_or(false) {
        let _ = session.execute("file.new", &json!({}));
        studio.assignments.clear();
    }
    let (text, dir): (String, Option<PathBuf>) = if let Some(xml) = p.get("xml").and_then(Value::as_str) {
        let base_dir = p.get("base_dir").and_then(Value::as_str).map(PathBuf::from);
        (xml.to_string(), base_dir)
    } else {
        let path = p.get("path").and_then(Value::as_str).ok_or("a robot needs `path` (a .urdf file) or `xml` (inline URDF XML)")?;
        const LARGEST: u64 = 16 * 1024 * 1024;
        let size = std::fs::metadata(path).map_err(|e| format!("{path}: {e}"))?.len();
        if size > LARGEST {
            return Err(format!("{path} is too big for a URDF ({} MB; at most 16)", size / (1024 * 1024)));
        }
        let content = std::fs::read_to_string(path).map_err(|e| format!("{path}: {e}"))?;
        let parent = Path::new(path).parent().map(Path::to_path_buf);
        (content, parent)
    };
    let grounded = p.get("grounded").and_then(Value::as_bool).unwrap_or(true);
    let robot = urdf::parse(&text)?;
    let spec = RobotSpec {
        name: robot.name,
        root_origin: IDENTITY,
        grounded,
        links: robot
            .links
            .into_iter()
            .map(|l| SpecLink {
                name: l.name,
                parts: l
                    .visuals
                    .into_iter()
                    .map(|v: Visual| SpecPart { geometry: v.geometry, origin: v.origin, material_id: None, color: v.color })
                    .collect(),
            })
            .collect(),
        joints: robot.joints,
    };
    instantiate_spec(session, studio, &spec, dir.as_deref())
}

// ============================================================================
// Procedural Robot Builder + Built-In Archetypes (SO-101, MicroDuck)
// ============================================================================

fn deg(d: f64) -> f64 {
    d.to_radians()
}

fn vec3_param(v: Option<&Value>, default: [f64; 3]) -> Result<[f64; 3], String> {
    let Some(v) = v else { return Ok(default) };
    let a = v.as_array().ok_or("expected [x, y, z] array")?;
    if a.len() != 3 {
        return Err("expected 3 numbers".into());
    }
    let out = [
        a[0].as_f64().filter(|x| x.is_finite()).ok_or("non-finite coordinate")?,
        a[1].as_f64().filter(|x| x.is_finite()).ok_or("non-finite coordinate")?,
        a[2].as_f64().filter(|x| x.is_finite()).ok_or("non-finite coordinate")?,
    ];
    Ok(out)
}

fn color_param(v: Option<&Value>) -> Result<Option<[f32; 4]>, String> {
    let Some(v) = v else { return Ok(None) };
    let a = v.as_array().ok_or("color must be [r, g, b] or [r, g, b, a] in 0..=1")?;
    if a.len() != 3 && a.len() != 4 {
        return Err("color must have 3 or 4 numbers".into());
    }
    let r = a[0].as_f64().ok_or("color channel must be a number")? as f32;
    let g = a[1].as_f64().ok_or("color channel must be a number")? as f32;
    let b = a[2].as_f64().ok_or("color channel must be a number")? as f32;
    let alpha = a.get(3).and_then(Value::as_f64).unwrap_or(1.0) as f32;
    Ok(Some([r.clamp(0.0, 1.0), g.clamp(0.0, 1.0), b.clamp(0.0, 1.0), alpha.clamp(0.0, 1.0)]))
}

fn scale_spec(spec: &mut RobotSpec, s: f64) {
    if (s - 1.0).abs() < 1e-9 {
        return;
    }
    for i in 0..3 {
        spec.root_origin[i][3] *= s;
    }
    for link in &mut spec.links {
        for p in &mut link.parts {
            for i in 0..3 {
                p.origin[i][3] *= s;
            }
            match &mut p.geometry {
                Geometry::Box(sz) => {
                    sz[0] *= s;
                    sz[1] *= s;
                    sz[2] *= s;
                }
                Geometry::Cylinder { radius, length } => {
                    *radius *= s;
                    *length *= s;
                }
                Geometry::Sphere { radius } => {
                    *radius *= s;
                }
                Geometry::Mesh { scale, .. } => {
                    scale[0] *= s;
                    scale[1] *= s;
                    scale[2] *= s;
                }
            }
        }
    }
    for j in &mut spec.joints {
        for i in 0..3 {
            j.origin[i][3] *= s;
        }
        if j.kind == "prismatic"
            && let Some((lo, hi)) = &mut j.limit
        {
            *lo *= s;
            *hi *= s;
        }
    }
}

/// Helper for concisely authoring multi-part robot archetypes.
fn box_part(size: [f64; 3], xyz: [f64; 3], rpy_deg: [f64; 3], mat: Option<&str>, color: Option<[f32; 4]>) -> SpecPart {
    SpecPart { geometry: Geometry::Box(size), origin: urdf::origin_from_xyz_rpy(xyz, rpy_deg.map(deg)), material_id: mat.map(str::to_owned), color }
}

fn cyl_part(radius: f64, length: f64, xyz: [f64; 3], rpy_deg: [f64; 3], mat: Option<&str>, color: Option<[f32; 4]>) -> SpecPart {
    SpecPart {
        geometry: Geometry::Cylinder { radius, length },
        origin: urdf::origin_from_xyz_rpy(xyz, rpy_deg.map(deg)),
        material_id: mat.map(str::to_owned),
        color,
    }
}

fn sph_part(radius: f64, xyz: [f64; 3], mat: Option<&str>, color: Option<[f32; 4]>) -> SpecPart {
    SpecPart { geometry: Geometry::Sphere { radius }, origin: urdf::origin_from_xyz_rpy(xyz, [0.0; 3]), material_id: mat.map(str::to_owned), color }
}

fn rev_joint(name: &str, parent: &str, child: &str, xyz: [f64; 3], axis: [f64; 3], limits_deg: (f64, f64), dynamics: (f64, f64, f64)) -> Joint {
    let (effort, velocity, damping) = dynamics;
    Joint {
        name: name.into(),
        kind: "revolute".into(),
        parent: parent.into(),
        child: child.into(),
        origin: urdf::origin_from_xyz_rpy(xyz, [0.0; 3]),
        axis,
        limit: Some((deg(limits_deg.0), deg(limits_deg.1))),
        effort: Some(effort),
        velocity: Some(velocity),
        damping: Some(damping),
        friction: Some(0.02),
    }
}

/// Parametric **SO-101** (LeRobot / TheRobotStudio SO-ARM101) 6-DOF desktop follower arm.
///
/// Proportions follow real SO-101 hardware (Feetech STS3215 servos, 116 mm upper arm, 135 mm
/// forearm, 6 revolute joints: `shoulder_pan`, `shoulder_lift`, `elbow_flex`, `wrist_flex`,
/// `wrist_roll`, `gripper`), posed upright in its iconic ready L-stance above Z = 0.
fn so101_spec(grounded: bool) -> RobotSpec {
    let shell = Some([0.92, 0.91, 0.88, 1.0]); // Matte warm-white 3D-printed PLA
    let servo = Some([0.14, 0.15, 0.17, 1.0]); // Feetech STS3215 dark charcoal body
    let accent = Some([0.96, 0.36, 0.08, 1.0]); // Signal orange horns & jaw pads
    let metal = Some("aluminium-brushed");
    let rubber = Some("rubber-black");

    let links = vec![
        // Grounded weighted pedestal + base STS3215 servo + rear controller box
        SpecLink {
            name: "base".into(),
            parts: vec![
                cyl_part(52.0, 12.0, [0.0, 0.0, 6.0], [0.0; 3], None, servo),
                cyl_part(42.0, 14.0, [0.0, 0.0, 19.0], [0.0; 3], None, shell),
                box_part([44.0, 26.0, 34.0], [0.0, 0.0, 38.0], [0.0; 3], None, servo),
                box_part([36.0, 42.0, 22.0], [-42.0, 0.0, 23.0], [0.0; 3], None, shell),
                cyl_part(13.0, 8.0, [0.0, 0.0, 58.0], [0.0; 3], None, accent),
            ],
        },
        // Shoulder turret rotating about Z + shoulder-lift servo housing
        SpecLink {
            name: "shoulder_link".into(),
            parts: vec![
                cyl_part(30.0, 10.0, [0.0, 0.0, 5.0], [0.0; 3], None, shell),
                box_part([34.0, 46.0, 36.0], [6.0, 0.0, 28.0], [0.0; 3], None, shell),
                box_part([26.0, 44.0, 34.0], [12.0, 0.0, 34.0], [0.0; 3], None, servo),
                cyl_part(12.0, 54.0, [12.0, 0.0, 42.0], [90.0, 0.0, 0.0], None, accent),
            ],
        },
        // Upper arm (116 mm vertical boom, twin side spars + elbow servo)
        SpecLink {
            name: "upper_arm_link".into(),
            parts: vec![
                box_part([24.0, 8.0, 118.0], [0.0, 22.0, 58.0], [0.0; 3], None, shell),
                box_part([24.0, 8.0, 118.0], [0.0, -22.0, 58.0], [0.0; 3], None, shell),
                box_part([20.0, 38.0, 14.0], [0.0, 0.0, 56.0], [0.0; 3], metal, None),
                box_part([26.0, 42.0, 34.0], [0.0, 0.0, 110.0], [0.0; 3], None, servo),
                cyl_part(11.0, 50.0, [0.0, 0.0, 116.0], [90.0, 0.0, 0.0], None, accent),
            ],
        },
        // Forearm (135 mm forward boom along +X + wrist-flex servo)
        SpecLink {
            name: "forearm_link".into(),
            parts: vec![
                box_part([136.0, 8.0, 22.0], [66.0, 19.0, 0.0], [0.0; 3], None, shell),
                box_part([136.0, 8.0, 22.0], [66.0, -19.0, 0.0], [0.0; 3], None, shell),
                box_part([58.0, 30.0, 14.0], [68.0, 0.0, 0.0], [0.0; 3], metal, None),
                box_part([32.0, 38.0, 26.0], [130.0, 0.0, 0.0], [0.0; 3], None, servo),
                cyl_part(10.0, 46.0, [135.0, 0.0, 0.0], [90.0, 0.0, 0.0], None, accent),
            ],
        },
        // Wrist flex bracket + wrist roll servo
        SpecLink {
            name: "wrist_link".into(),
            parts: vec![
                box_part([38.0, 34.0, 22.0], [18.0, 0.0, 0.0], [0.0; 3], None, shell),
                box_part([28.0, 26.0, 34.0], [34.0, 0.0, 0.0], [0.0; 3], None, servo),
                cyl_part(10.0, 10.0, [48.0, 0.0, 0.0], [0.0, 90.0, 0.0], None, accent),
            ],
        },
        // Gripper palm + fixed jaw finger + gripper drive servo
        SpecLink {
            name: "gripper_base_link".into(),
            parts: vec![
                box_part([26.0, 36.0, 26.0], [13.0, 0.0, 0.0], [0.0; 3], None, shell),
                box_part([22.0, 24.0, 28.0], [16.0, 8.0, 0.0], [0.0; 3], None, servo),
                // Fixed lower finger
                box_part([46.0, 7.0, 16.0], [44.0, -14.0, 0.0], [0.0; 3], None, shell),
                box_part([28.0, 4.0, 14.0], [52.0, -9.5, 0.0], [0.0; 3], rubber, None),
            ],
        },
        // Moving pinch jaw finger
        SpecLink {
            name: "moving_jaw_link".into(),
            parts: vec![
                cyl_part(8.0, 18.0, [0.0, 0.0, 0.0], [0.0; 3], None, accent),
                box_part([44.0, 7.0, 16.0], [20.0, 2.0, 0.0], [0.0; 3], None, accent),
                box_part([28.0, 4.0, 14.0], [28.0, -2.5, 0.0], [0.0; 3], rubber, None),
            ],
        },
    ];

    let joints = vec![
        rev_joint("shoulder_pan", "base", "shoulder_link", [0.0, 0.0, 62.0], [0.0, 0.0, 1.0], (-110.0, 110.0), (3.0, 4.5, 0.12)),
        rev_joint("shoulder_lift", "shoulder_link", "upper_arm_link", [12.0, 0.0, 42.0], [0.0, 1.0, 0.0], (-100.0, 100.0), (3.0, 4.5, 0.14)),
        rev_joint("elbow_flex", "upper_arm_link", "forearm_link", [0.0, 0.0, 116.0], [0.0, 1.0, 0.0], (-95.0, 95.0), (3.0, 4.5, 0.10)),
        rev_joint("wrist_flex", "forearm_link", "wrist_link", [135.0, 0.0, 0.0], [0.0, 1.0, 0.0], (-95.0, 95.0), (2.5, 5.0, 0.08)),
        rev_joint("wrist_roll", "wrist_link", "gripper_base_link", [50.0, 0.0, 0.0], [1.0, 0.0, 0.0], (-160.0, 160.0), (2.0, 6.0, 0.05)),
        rev_joint("gripper", "gripper_base_link", "moving_jaw_link", [24.0, 12.0, 0.0], [0.0, 0.0, 1.0], (-5.0, 75.0), (1.8, 6.0, 0.04)),
    ];

    RobotSpec { name: "SO-101".into(), root_origin: IDENTITY, grounded, links, joints }
}

/// Parametric **MicroDuck** (Open Duck Mini v2 / BDX-style) 14-DOF bipedal duck robot.
///
/// 15 links, 14 revolute joints: 4-DOF expressive head & neck (`neck_pitch`, `head_pitch`,
/// `head_yaw`, `head_roll`) with iconic orange duck bill, glossy black eyes & ear antennas,
/// plus symmetric 5-DOF left & right legs (`hip_yaw`, `hip_roll`, `hip_pitch`, `knee`, `ankle`)
/// resting on flat orange webbed duck feet at `Z = 0`.
fn microduck_spec(grounded: bool) -> RobotSpec {
    let cream = Some([0.96, 0.94, 0.89, 1.0]); // Warm cream duck shell
    let orange = Some([0.98, 0.45, 0.06, 1.0]); // Vibrant duck-orange beak & feet
    let dark = Some([0.16, 0.17, 0.20, 1.0]); // Charcoal servos & leg linkages
    let slate = Some([0.36, 0.39, 0.44, 1.0]); // Accent trim / chest vents
    let eye = Some("plastic-black-gloss");
    let metal = Some("aluminium-brushed");

    let mut links = vec![
        // Torso centered at world Z = 178 mm so the feet touch Z = 0
        SpecLink {
            name: "torso".into(),
            parts: vec![
                // Rounded-proportion duck body shell + chest & backpack
                box_part([92.0, 76.0, 64.0], [0.0, 0.0, 0.0], [0.0; 3], None, cream),
                box_part([66.0, 64.0, 18.0], [6.0, 0.0, 38.0], [0.0; 3], None, cream),
                box_part([22.0, 56.0, 48.0], [-52.0, 0.0, 4.0], [0.0; 3], None, slate), // rear battery pack
                box_part([28.0, 36.0, 16.0], [-62.0, 0.0, -14.0], [0.0, -22.0, 0.0], None, cream), // cute tail fin
                box_part([12.0, 48.0, 32.0], [48.0, 0.0, 0.0], [0.0; 3], None, slate),  // front chest badge
                // Left/right hip actuator pods
                cyl_part(15.0, 24.0, [0.0, 42.0, -28.0], [0.0; 3], None, dark),
                cyl_part(15.0, 24.0, [0.0, -42.0, -28.0], [0.0; 3], None, dark),
            ],
        },
        // 4-DOF neck & head assembly
        SpecLink {
            name: "neck_link".into(),
            parts: vec![
                cyl_part(12.0, 30.0, [0.0, 0.0, 0.0], [90.0, 0.0, 0.0], None, dark),
                box_part([18.0, 22.0, 36.0], [0.0, 0.0, 18.0], [0.0; 3], metal, None),
            ],
        },
        SpecLink { name: "head_pitch_link".into(), parts: vec![cyl_part(11.0, 26.0, [0.0, 0.0, 0.0], [90.0, 0.0, 0.0], None, dark)] },
        SpecLink { name: "head_yaw_link".into(), parts: vec![cyl_part(12.0, 16.0, [0.0, 0.0, 8.0], [0.0; 3], None, dark)] },
        SpecLink {
            name: "head_link".into(),
            parts: vec![
                // Duck head dome
                box_part([74.0, 66.0, 50.0], [6.0, 0.0, 26.0], [0.0; 3], None, cream),
                box_part([62.0, 56.0, 14.0], [4.0, 0.0, 54.0], [0.0; 3], None, cream),
                // Glossy black camera eyes
                sph_part(10.0, [42.0, 19.0, 34.0], eye, None),
                sph_part(10.0, [42.0, -19.0, 34.0], eye, None),
                // Iconic wide orange duck bill (upper + lower)
                box_part([38.0, 48.0, 10.0], [56.0, 0.0, 19.0], [0.0, 5.0, 0.0], None, orange),
                box_part([32.0, 42.0, 7.0], [52.0, 0.0, 10.0], [0.0, -4.0, 0.0], None, orange),
                // Cute charcoal ear antennas
                cyl_part(4.0, 32.0, [-10.0, 34.0, 52.0], [22.0, -15.0, 0.0], None, dark),
                cyl_part(4.0, 32.0, [-10.0, -34.0, 52.0], [-22.0, -15.0, 0.0], None, dark),
                sph_part(6.0, [-15.0, 41.0, 67.0], None, orange),
                sph_part(6.0, [-15.0, -41.0, 67.0], None, orange),
            ],
        },
    ];

    let mut joints = vec![
        rev_joint("neck_pitch", "torso", "neck_link", [14.0, 0.0, 46.0], [0.0, 1.0, 0.0], (-35.0, 45.0), (1.5, 5.0, 0.06)),
        rev_joint("head_pitch", "neck_link", "head_pitch_link", [0.0, 0.0, 36.0], [0.0, 1.0, 0.0], (-40.0, 40.0), (1.2, 5.5, 0.05)),
        rev_joint("head_yaw", "head_pitch_link", "head_yaw_link", [0.0, 0.0, 8.0], [0.0, 0.0, 1.0], (-60.0, 60.0), (1.2, 6.0, 0.05)),
        rev_joint("head_roll", "head_yaw_link", "head_link", [0.0, 0.0, 14.0], [1.0, 0.0, 0.0], (-30.0, 30.0), (1.0, 5.5, 0.05)),
    ];

    // Symmetric 5-DOF left & right legs: hip_yaw -> hip_roll -> hip_pitch -> knee -> ankle
    for (side, sign) in [("left", 1.0_f64), ("right", -1.0_f64)] {
        let yaw_link = format!("{side}_hip_yaw_link");
        let roll_link = format!("{side}_hip_roll_link");
        let thigh_link = format!("{side}_thigh_link");
        let shin_link = format!("{side}_shin_link");
        let foot_link = format!("{side}_foot_link");

        links.push(SpecLink {
            name: yaw_link.clone(),
            parts: vec![
                cyl_part(13.0, 14.0, [0.0, 0.0, -7.0], [0.0; 3], None, dark),
                box_part([28.0, 24.0, 18.0], [0.0, 0.0, -18.0], [0.0; 3], None, slate),
            ],
        });
        links.push(SpecLink {
            name: roll_link.clone(),
            parts: vec![
                cyl_part(11.0, 26.0, [0.0, 0.0, 0.0], [0.0, 90.0, 0.0], None, dark),
                box_part([24.0, 22.0, 20.0], [0.0, sign * 6.0, -8.0], [0.0; 3], None, cream),
            ],
        });
        links.push(SpecLink {
            name: thigh_link.clone(),
            parts: vec![
                cyl_part(12.0, 26.0, [0.0, 0.0, 0.0], [90.0, 0.0, 0.0], None, dark),
                box_part([22.0, 18.0, 62.0], [0.0, 0.0, -30.0], [0.0; 3], None, cream),
                cyl_part(11.0, 24.0, [0.0, 0.0, -60.0], [90.0, 0.0, 0.0], None, dark),
            ],
        });
        links.push(SpecLink {
            name: shin_link.clone(),
            parts: vec![
                box_part([18.0, 16.0, 60.0], [0.0, 0.0, -30.0], [0.0; 3], metal, None),
                cyl_part(10.0, 22.0, [0.0, 0.0, -58.0], [90.0, 0.0, 0.0], None, dark),
            ],
        });
        links.push(SpecLink {
            name: foot_link.clone(),
            parts: vec![
                // Flat webbed orange duck foot (bottom rests right on Z = 0)
                box_part([66.0, 44.0, 9.0], [12.0, 0.0, -9.5], [0.0; 3], None, orange),
                box_part([18.0, 12.0, 8.0], [48.0, -14.0, -10.0], [0.0, 0.0, -12.0], None, orange),
                box_part([18.0, 12.0, 8.0], [50.0, 0.0, -10.0], [0.0; 3], None, orange),
                box_part([18.0, 12.0, 8.0], [48.0, 14.0, -10.0], [0.0, 0.0, 12.0], None, orange),
            ],
        });

        joints.push(rev_joint(
            &format!("{side}_hip_yaw"),
            "torso",
            &yaw_link,
            [0.0, sign * 42.0, -36.0],
            [0.0, 0.0, 1.0],
            (-35.0, 35.0),
            (2.5, 5.0, 0.08),
        ));
        joints.push(rev_joint(
            &format!("{side}_hip_roll"),
            &yaw_link,
            &roll_link,
            [0.0, 0.0, -24.0],
            [1.0, 0.0, 0.0],
            (-30.0, 30.0),
            (3.0, 5.0, 0.10),
        ));
        joints.push(rev_joint(
            &format!("{side}_hip_pitch"),
            &roll_link,
            &thigh_link,
            [0.0, sign * 8.0, -10.0],
            [0.0, 1.0, 0.0],
            (-65.0, 65.0),
            (3.5, 5.0, 0.10),
        ));
        joints.push(rev_joint(&format!("{side}_knee"), &thigh_link, &shin_link, [0.0, 0.0, -60.0], [0.0, 1.0, 0.0], (-90.0, 25.0), (3.5, 5.5, 0.09)));
        joints.push(rev_joint(&format!("{side}_ankle"), &shin_link, &foot_link, [0.0, 0.0, -58.0], [0.0, 1.0, 0.0], (-45.0, 45.0), (2.5, 5.5, 0.07)));
    }

    // Torso sits at Z = 36 + 24 + 10 + 60 + 58 + 14 = 202 mm so feet sit cleanly on Z = 0,
    // turned -90° about Z so MicroDuck faces -Y (FRONT on Trigon's ViewCube).
    RobotSpec { name: "MicroDuck".into(), root_origin: urdf::origin_from_xyz_rpy([0.0, 0.0, 202.0], [0.0, 0.0, deg(-90.0)]), grounded, links, joints }
}

/// Parse a declarative custom robot JSON spec into a `RobotSpec`.
fn parse_custom_spec(p: &Value, grounded: bool) -> Result<RobotSpec, String> {
    let name = p.get("name").and_then(Value::as_str).unwrap_or("CustomRobot").to_string();
    let root_xyz = vec3_param(p.get("origin"), [0.0, 0.0, 0.0])?;
    let root_rpy = vec3_param(p.get("rpy"), [0.0, 0.0, 0.0])?.map(deg);
    let raw_links = p.get("links").and_then(Value::as_array).ok_or("custom robot needs `links`: [{name, parts: [...]}]")?;
    if raw_links.is_empty() {
        return Err("custom robot needs at least one link".into());
    }
    let mut links = Vec::with_capacity(raw_links.len());
    for l in raw_links {
        let lname = l.get("name").and_then(Value::as_str).ok_or("every link needs a string `name`")?.to_string();
        let default_mat = l.get("material").and_then(Value::as_str).map(str::to_owned);
        let default_color = color_param(l.get("color"))?;
        let mut parts = Vec::new();
        for part in l.get("parts").and_then(Value::as_array).into_iter().flatten() {
            let kind = part.get("kind").or_else(|| part.get("type")).and_then(Value::as_str).unwrap_or("box");
            let xyz = vec3_param(part.get("origin"), [0.0; 3])?;
            let rpy =
                if let Some(r) = part.get("rpy_rad") { vec3_param(Some(r), [0.0; 3])? } else { vec3_param(part.get("rpy"), [0.0; 3])?.map(deg) };
            let geometry = match kind {
                "box" => {
                    let s = vec3_param(part.get("size"), [20.0, 20.0, 20.0])?;
                    if s.iter().any(|&d| d <= 0.0) {
                        return Err(format!("link {lname}: box `size` dimensions must be positive mm"));
                    }
                    Geometry::Box(s)
                }
                "cylinder" => {
                    let radius = part.get("radius").and_then(Value::as_f64).ok_or_else(|| format!("link {lname}: cylinder needs `radius` (mm)"))?;
                    let length = part
                        .get("length")
                        .or_else(|| part.get("height"))
                        .and_then(Value::as_f64)
                        .ok_or_else(|| format!("link {lname}: cylinder needs `length` (mm)"))?;
                    if radius <= 0.0 || length <= 0.0 {
                        return Err(format!("link {lname}: cylinder radius and length must be positive"));
                    }
                    Geometry::Cylinder { radius, length }
                }
                "sphere" => {
                    let radius = part.get("radius").and_then(Value::as_f64).ok_or_else(|| format!("link {lname}: sphere needs `radius` (mm)"))?;
                    if radius <= 0.0 {
                        return Err(format!("link {lname}: sphere radius must be positive"));
                    }
                    Geometry::Sphere { radius }
                }
                "mesh" => {
                    let file = part
                        .get("file")
                        .or_else(|| part.get("path"))
                        .and_then(Value::as_str)
                        .ok_or_else(|| format!("link {lname}: mesh needs `file`"))?;
                    let scale = vec3_param(part.get("scale"), [1.0, 1.0, 1.0])?;
                    Geometry::Mesh { file: file.to_string(), scale }
                }
                other => return Err(format!("link {lname}: unknown part kind `{other}` (use box, cylinder, sphere, or mesh)")),
            };
            let material_id = part.get("material").and_then(Value::as_str).map(str::to_owned).or_else(|| default_mat.clone());
            let color = color_param(part.get("color"))?.or(default_color);
            parts.push(SpecPart { geometry, origin: urdf::origin_from_xyz_rpy(xyz, rpy), material_id, color });
        }
        links.push(SpecLink { name: lname, parts });
    }

    let mut joints = Vec::new();
    for j in p.get("joints").and_then(Value::as_array).into_iter().flatten() {
        let jname = j.get("name").and_then(Value::as_str).ok_or("every joint needs a string `name`")?.to_string();
        let kind = j.get("type").or_else(|| j.get("kind")).and_then(Value::as_str).unwrap_or("revolute").to_string();
        let parent = j.get("parent").and_then(Value::as_str).ok_or_else(|| format!("joint {jname} needs `parent`"))?.to_string();
        let child = j.get("child").and_then(Value::as_str).ok_or_else(|| format!("joint {jname} needs `child`"))?.to_string();
        let xyz = vec3_param(j.get("origin"), [0.0; 3])?;
        let rpy = if let Some(r) = j.get("rpy_rad") { vec3_param(Some(r), [0.0; 3])? } else { vec3_param(j.get("rpy"), [0.0; 3])?.map(deg) };
        let raw_axis = vec3_param(j.get("axis"), [0.0, 0.0, 1.0])?;
        let alen = (raw_axis[0] * raw_axis[0] + raw_axis[1] * raw_axis[1] + raw_axis[2] * raw_axis[2]).sqrt();
        if alen < 1e-12 {
            return Err(format!("joint {jname}: `axis` cannot be zero"));
        }
        let axis = [raw_axis[0] / alen, raw_axis[1] / alen, raw_axis[2] / alen];
        let limit = match j.get("limits").and_then(Value::as_array) {
            Some(a) if a.len() == 2 => {
                let lo = a[0].as_f64().ok_or_else(|| format!("joint {jname}: limits must be numbers"))?;
                let hi = a[1].as_f64().ok_or_else(|| format!("joint {jname}: limits must be numbers"))?;
                // Custom spec takes degrees for revolute and millimetres for prismatic; urdf::Joint stores rad / m.
                if kind == "prismatic" { Some((lo / 1000.0, hi / 1000.0)) } else { Some((deg(lo), deg(hi))) }
            }
            _ => None,
        };
        joints.push(Joint {
            name: jname,
            kind,
            parent,
            child,
            origin: urdf::origin_from_xyz_rpy(xyz, rpy),
            axis,
            limit,
            effort: j.get("effort").and_then(Value::as_f64),
            velocity: j.get("velocity").and_then(Value::as_f64),
            damping: j.get("damping").and_then(Value::as_f64),
            friction: j.get("friction").and_then(Value::as_f64),
        });
    }

    Ok(RobotSpec { name, root_origin: urdf::origin_from_xyz_rpy(root_xyz, root_rpy), grounded, links, joints })
}

/// Build a robot from a built-in preset (`{preset: "so-101" | "microduck"}`) or a declarative
/// custom robot specification (`{name, links: [...], joints: [...]}`).
pub fn build_robot(session: &mut Session, studio: &mut Studio, p: &Value) -> Result<Value, String> {
    if p.get("clear").and_then(Value::as_bool).unwrap_or(false) {
        let _ = session.execute("file.new", &json!({}));
        studio.assignments.clear();
    }
    let grounded = p.get("grounded").and_then(Value::as_bool).unwrap_or(true);
    let scale = p.get("scale").and_then(Value::as_f64).unwrap_or(1.0);
    if !(scale.is_finite() && (0.05..=20.0).contains(&scale)) {
        return Err("`scale` must be between 0.05 and 20".into());
    }
    let mut spec = if let Some(preset) = p.get("preset").and_then(Value::as_str) {
        match preset.trim().to_ascii_lowercase().as_str() {
            "so-101" | "so101" | "so_101" | "so-arm101" | "soarm101" => so101_spec(grounded),
            "microduck" | "micro-duck" | "micro_duck" | "open_duck_mini" | "duck" => microduck_spec(grounded),
            other => return Err(format!("unknown robot preset `{other}`; available presets: {}", PRESETS.join(", "))),
        }
    } else {
        parse_custom_spec(p, grounded)?
    };
    scale_spec(&mut spec, scale);
    let base_dir = p.get("base_dir").and_then(Value::as_str).map(PathBuf::from);
    let mut result = instantiate_spec(session, studio, &spec, base_dir.as_deref())?;
    if let Some(obj) = result.as_object_mut() {
        if let Some(preset) = p.get("preset").and_then(Value::as_str) {
            obj.insert("preset".into(), json!(preset));
        }
        obj.insert("scale".into(), json!(scale));
    }
    Ok(result)
}

// ============================================================================
// Kinematic Inspection & Inverse Kinematics (Reach)
// ============================================================================

/// Inspect the current robot assembly: components/links, joints with values & limits, DOF, and
/// mass properties.
pub fn inspect_robot(session: &mut Session) -> Result<Value, String> {
    let comps = session.execute("component.list", &json!({})).map_err(|e| e.to_string())?;
    let jlist = session.execute("joint.list", &json!({ "quiet": true })).map_err(|e| e.to_string())?;
    let mass = session.execute("assembly.mass_properties", &json!({})).ok();

    let links: Vec<Value> = comps["components"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|c| {
            let occ = c["occurrences"].as_array().and_then(|a| a.first());
            json!({
                "id": c["id"],
                "name": c["name"],
                "occurrence": occ.and_then(|o| o["name"].as_str()),
                "grounded": occ.and_then(|o| o["grounded"].as_bool()).unwrap_or(false),
                "bodies": c["bodies"],
            })
        })
        .collect();

    let joints: Vec<Value> = jlist["joints"].as_array().cloned().unwrap_or_default();
    let dof: usize = joints.iter().filter(|j| j["type"].as_str() != Some("rigid")).count();
    let total_mass_kg = mass.as_ref().and_then(|m| m["total"]["mass_kg"].as_f64().or_else(|| m["mass_kg"].as_f64()));

    Ok(json!({
        "links": links,
        "joints": joints,
        "link_count": links.len(),
        "joint_count": joints.len(),
        "dof": dof,
        "total_mass_kg": total_mass_kg,
        "mass_properties": mass,
    }))
}

/// Move an end-effector link to a target 3D point (mm) using the engine's IK solver (`joint.reach`).
pub fn reach_robot(session: &mut Session, p: &Value) -> Result<Value, String> {
    let target = p.get("target").or_else(|| p.get("point")).cloned().ok_or("reach needs `target` (or `point`): [x, y, z] in mm")?;
    let raw_occ =
        p.get("occurrence").or_else(|| p.get("link")).and_then(Value::as_str).ok_or("reach needs `link` (component name) or `occurrence`")?;
    // Resolve a component name (e.g. "gripper_base_link") to its first occurrence name.
    let list = session.execute("component.list", &json!({})).map_err(|e| e.to_string())?;
    let occurrence = list["components"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|c| c["name"].as_str() == Some(raw_occ))
        .and_then(|c| c["occurrences"].as_array())
        .and_then(|a| a.first())
        .and_then(|o| o["name"].as_str())
        .map(str::to_owned)
        .unwrap_or_else(|| raw_occ.to_string());

    let mut req = json!({ "occurrence": occurrence, "point": target });
    for k in ["at", "z", "axis", "joints"] {
        if let Some(v) = p.get(k) {
            req[k] = v.clone();
        }
    }
    session.execute("joint.reach", &req).map_err(|e| e.to_string())
}

// ============================================================================
// Actuated Multibody Dynamics Simulation & Motion Presets
// ============================================================================

#[derive(Clone, Debug)]
struct JointMeta {
    name: String,
    kind: String,
    value: f64,
    lower: Option<f64>,
    upper: Option<f64>,
}

/// Build a smooth harmonic drive centered around `j.value` (zero initial jump at t=0) and
/// clamped safely inside the joint's `[lower, upper]` limits.
fn symmetric_harmonic(j: &JointMeta, amp: f64, freq: f64, phase_deg: f64) -> Option<Value> {
    let margin = 2.0;
    let max_up = j.upper.map_or(amp.abs(), |hi| (hi - margin - j.value).max(0.0));
    let max_dn = j.lower.map_or(amp.abs(), |lo| (j.value - (lo + margin)).max(0.0));
    let safe_amp = amp.abs().min(max_up).min(max_dn);
    if safe_amp < 0.5 {
        return None;
    }
    let signed_amp = if amp < 0.0 { -safe_amp } else { safe_amp };
    Some(json!({
        "joint": j.name,
        "profile": { "type": "harmonic", "offset": j.value, "amplitude": signed_amp, "frequency": freq, "phase": phase_deg }
    }))
}

/// Build a smooth one-sided `(1 - cos)` harmonic drive starting at `j.value` with zero initial
/// position error and zero initial velocity, moving toward `j.value + span` and back!
fn onesided_harmonic(j: &JointMeta, span: f64, freq: f64) -> Option<Value> {
    let margin = 2.0;
    let target = if span >= 0.0 {
        let cap = j.upper.map_or(j.value + span, |hi| (hi - margin).max(j.value));
        (j.value + span).min(cap)
    } else {
        let cap = j.lower.map_or(j.value + span, |lo| (lo + margin).min(j.value));
        (j.value + span).max(cap)
    };
    let actual_span = target - j.value;
    if actual_span.abs() < 0.5 {
        return None;
    }
    let half = actual_span / 2.0;
    // offset + half * sin(-90°) = (cur + half) - half = cur; velocity at t=0 = half*w*cos(-90°) = 0!
    Some(json!({
        "joint": j.name,
        "profile": { "type": "harmonic", "offset": j.value + half, "amplitude": half, "frequency": freq, "phase": -90.0 }
    }))
}

/// Generate smooth, physically valid actuated drives for a named motion preset.
fn preset_drives(preset: &str, joints: &[JointMeta], duration: f64) -> (String, Vec<Value>) {
    let movable: Vec<&JointMeta> = joints.iter().filter(|j| j.kind != "rigid" && j.kind != "ball").collect();
    let has = |needle: &str| movable.iter().any(|j| j.name.to_ascii_lowercase().contains(needle));

    let chosen = match preset.trim().to_ascii_lowercase().as_str() {
        "auto" => {
            if has("hip_pitch") && has("knee") {
                "walk_gait"
            } else if has("shoulder_pan") && has("elbow") {
                "pick_and_place"
            } else {
                "wave"
            }
        }
        "gravity" | "gravity_drop" | "drop" | "passive" => "gravity_drop",
        "pick_and_place" | "pick" | "arm" => "pick_and_place",
        "walk_gait" | "walk" | "gait" => "walk_gait",
        "head_bob" | "head" => "head_bob",
        "wave" => "wave",
        _ => "wave",
    };

    if chosen == "gravity_drop" {
        return (chosen.to_string(), Vec::new());
    }

    let base_freq = (1.0 / duration.max(0.8)).clamp(0.25, 1.5);
    let mut drives = Vec::new();

    match chosen {
        "pick_and_place" => {
            for j in &movable {
                let n = j.name.to_ascii_lowercase();
                let d = if n.contains("pan") || n.contains("base") {
                    symmetric_harmonic(j, 38.0, base_freq * 0.5, 0.0)
                } else if n.contains("shoulder") || n.contains("lift") {
                    onesided_harmonic(j, 24.0, base_freq)
                } else if n.contains("elbow") {
                    onesided_harmonic(j, -28.0, base_freq)
                } else if n.contains("wrist_flex") || n.contains("pitch") {
                    onesided_harmonic(j, 22.0, base_freq)
                } else if n.contains("roll") {
                    symmetric_harmonic(j, 45.0, base_freq * 0.5, 0.0)
                } else if n.contains("grip") || n.contains("jaw") || n.contains("finger") {
                    onesided_harmonic(j, 48.0, base_freq)
                } else {
                    symmetric_harmonic(j, 20.0, base_freq * 0.5, 0.0)
                };
                if let Some(drive) = d {
                    drives.push(drive);
                }
            }
        }
        "walk_gait" => {
            let stride_freq = (base_freq * 1.4).clamp(0.5, 1.8);
            for j in &movable {
                let n = j.name.to_ascii_lowercase();
                let is_right = n.contains("right") || n.starts_with("r_");
                let phase = if is_right { 180.0 } else { 0.0 };
                let d = if n.contains("hip_pitch") {
                    symmetric_harmonic(j, 26.0, stride_freq, phase)
                } else if n.contains("knee") {
                    // Alternating knee flexion (stays cleanly inside [-90, +25])
                    if is_right { onesided_harmonic(j, -36.0, stride_freq) } else { onesided_harmonic(j, -36.0, stride_freq * 0.5) }
                } else if n.contains("ankle") {
                    symmetric_harmonic(j, -16.0, stride_freq, phase)
                } else if n.contains("hip_roll") {
                    symmetric_harmonic(j, 10.0, stride_freq, 0.0)
                } else if n.contains("hip_yaw") {
                    symmetric_harmonic(j, 8.0, stride_freq, phase)
                } else if n.contains("neck") {
                    symmetric_harmonic(j, 12.0, stride_freq, 0.0)
                } else if n.contains("head_yaw") {
                    symmetric_harmonic(j, 24.0, stride_freq * 0.5, 0.0)
                } else if n.contains("head_roll") {
                    symmetric_harmonic(j, 12.0, stride_freq, 0.0)
                } else if n.contains("head_pitch") {
                    symmetric_harmonic(j, 10.0, stride_freq, 180.0)
                } else {
                    symmetric_harmonic(j, 15.0, stride_freq, phase)
                };
                if let Some(drive) = d {
                    drives.push(drive);
                }
            }
        }
        "head_bob" => {
            let freq = (base_freq * 1.2).clamp(0.4, 1.5);
            for j in &movable {
                let n = j.name.to_ascii_lowercase();
                let d = if n.contains("neck") {
                    symmetric_harmonic(j, 18.0, freq, 0.0)
                } else if n.contains("head_pitch") {
                    symmetric_harmonic(j, 22.0, freq, 180.0)
                } else if n.contains("head_yaw") {
                    symmetric_harmonic(j, 38.0, freq * 0.5, 0.0)
                } else if n.contains("head_roll") {
                    symmetric_harmonic(j, 20.0, freq * 0.75, 0.0)
                } else {
                    // Hold legs gently steady while duck looks around
                    Some(json!({ "joint": j.name, "profile": { "type": "constant", "value": j.value } }))
                };
                if let Some(drive) = d {
                    drives.push(drive);
                }
            }
        }
        _ => {
            // "wave": friendly oscillating sweep across all movable joints
            for (idx, j) in movable.iter().enumerate() {
                let phase = if idx % 2 == 0 { 0.0 } else { 180.0 };
                let amp = if j.kind == "slider" { 15.0 } else { 25.0 };
                if let Some(drive) = symmetric_harmonic(j, amp, base_freq, phase) {
                    drives.push(drive);
                }
            }
        }
    }

    (chosen.to_string(), drives)
}

/// Run an actuated or passive multibody dynamics simulation of the current robot, returning
/// playback frames, end-stop impacts, energy, and peak/RMS torque & power summaries.
pub fn simulate_robot(session: &mut Session, p: &Value) -> Result<Value, String> {
    let duration = p.get("duration").and_then(Value::as_f64).unwrap_or(2.0).clamp(0.05, 600.0);
    let frame_count = p.get("frames").and_then(Value::as_u64).unwrap_or(60).clamp(1, 2000) as f64;
    let gravity_vec: [f64; 3] = match p.get("gravity") {
        Some(Value::Array(a)) if a.len() == 3 => [a[0].as_f64().unwrap_or(0.0), a[1].as_f64().unwrap_or(0.0), a[2].as_f64().unwrap_or(-9806.65)],
        Some(Value::Bool(false)) => [0.0, 0.0, 0.0],
        _ => [0.0, 0.0, -9806.65],
    };

    let list = session.execute("joint.list", &json!({ "quiet": true })).map_err(|e| e.to_string())?;
    let mut names: HashMap<u64, String> = HashMap::new();
    let mut metas: Vec<JointMeta> = Vec::new();
    for j in list["joints"].as_array().into_iter().flatten() {
        let (Some(id), Some(name), Some(kind)) = (j["id"].as_u64(), j["name"].as_str(), j["type"].as_str()) else { continue };
        names.insert(id, name.to_string());
        if let Some(v) = j["values"].as_array().and_then(|a| a.first()) {
            let lims = v["limits"].as_array();
            let lower = lims.and_then(|a| a.first()).and_then(Value::as_f64);
            let upper = lims.and_then(|a| a.get(1)).and_then(Value::as_f64);
            metas.push(JointMeta { name: name.to_string(), kind: kind.to_string(), value: v["value"].as_f64().unwrap_or(0.0), lower, upper });
        }
    }

    let explicit_drives = p.get("drives").and_then(Value::as_array).cloned();
    let (preset_used, drives) = match (&explicit_drives, p.get("preset").and_then(Value::as_str)) {
        (Some(d), _) if !d.is_empty() => (Some("custom".to_string()), d.clone()),
        (_, Some(preset)) => {
            let (used, d) = preset_drives(preset, &metas, duration);
            (Some(used), d)
        }
        _ => (Some("gravity_drop".to_string()), Vec::new()),
    };

    let has_actuation = !drives.is_empty() || p.get("forces").and_then(Value::as_array).is_some_and(|f| !f.is_empty());
    let output_interval = duration / frame_count;
    let use_joint_dynamics = p.get("use_joint_dynamics").and_then(Value::as_bool).unwrap_or(has_actuation);
    let include_reactions = p.get("include_reactions").and_then(Value::as_bool).unwrap_or(true);

    let mut req = json!({
        "duration": duration,
        "output_interval": output_interval,
        "gravity": gravity_vec,
        "use_joint_dynamics": use_joint_dynamics,
        "include_reactions": include_reactions,
    });
    if let Some(step) = p.get("step").and_then(Value::as_f64) {
        req["step"] = json!(step.clamp(1e-5, output_interval.max(1e-5)));
    }
    if !drives.is_empty() {
        req["drives"] = Value::Array(drives);
    }
    if let Some(forces) = p.get("forces").filter(|v| v.is_array()) {
        req["forces"] = forces.clone();
    }
    if let Some(stops) = p.get("end_stops").filter(|v| v.is_object()) {
        req["end_stops"] = stops.clone();
    }

    let run = session.execute("motion.simulate", &req).map_err(|e| e.to_string())?;
    let frames: Vec<Value> = run["samples"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|s| {
            let values: serde_json::Map<String, Value> = s["joints"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|j| Some((names.get(&j["joint"].as_u64()?)?.clone(), j["values"].get(0)?.clone())))
                .collect();
            json!({ "time": s["time"], "values": values })
        })
        .collect();
    let joints: Vec<&String> = run["joints"].as_array().into_iter().flatten().filter_map(|j| names.get(&j.as_u64()?)).collect();

    // Extract human-named torque, force & power summary.
    let mut peak_torque_nm = 0.0_f64;
    let mut peak_power_w = 0.0_f64;
    let mut joint_summary = Vec::new();
    for js in run["summary"]["joints"].as_array().into_iter().flatten() {
        let jname = js["joint"].as_u64().and_then(|id| names.get(&id)).cloned().unwrap_or_else(|| js["joint"].to_string());
        let max_t = js["max_torque_nm"].as_f64().unwrap_or(0.0);
        peak_torque_nm = peak_torque_nm.max(max_t);
        joint_summary.push(json!({
            "name": jname,
            "max_torque_nm": max_t,
            "rms_torque_nm": js["rms_torque_nm"],
            "max_force_n": js["max_force_n"],
            "rms_force_n": js["rms_force_n"],
        }));
    }
    let mut drive_summary = Vec::new();
    for ds in run["summary"]["drives"].as_array().into_iter().flatten() {
        let jname = ds["joint"].as_u64().and_then(|id| names.get(&id)).cloned().unwrap_or_else(|| ds["joint"].to_string());
        let max_e = ds["max_effort"].as_f64().unwrap_or(0.0);
        let max_p = ds["max_power_w"].as_f64().unwrap_or(0.0);
        peak_torque_nm = peak_torque_nm.max(max_e);
        peak_power_w = peak_power_w.max(max_p);
        drive_summary.push(json!({
            "name": jname,
            "max_effort_nm": max_e,
            "rms_effort_nm": ds["rms_effort"],
            "max_power_w": max_p,
            "rms_power_w": ds["rms_power_w"],
        }));
    }

    let final_energy = run["samples"].as_array().and_then(|a| a.last()).and_then(|s| s.get("energy")).cloned();
    let impacts_arr = run["impacts"].as_array().cloned().unwrap_or_default();

    Ok(json!({
        "preset": preset_used,
        "joints": joints,
        "frames": frames,
        "impacts": impacts_arr.len(),
        "impact_events": impacts_arr,
        "energy": final_energy,
        "summary": {
            "peak_torque_nm": peak_torque_nm,
            "peak_power_w": peak_power_w,
            "joints": joint_summary,
            "drives": drive_summary,
        },
        "max_constraint_error": run["max_constraint_error"],
        "warnings": run["warnings"],
    }))
}
