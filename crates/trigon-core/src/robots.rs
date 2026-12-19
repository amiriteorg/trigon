//! Procedural robotics, upgraded URDF import, inverse kinematics, and actuated multibody dynamics.
//!
//! Shared by both the native iPadOS/macOS app (`trigon-core`) and the AI MCP / CLI server
//! (`trigon`), so a robot built by an agent or loaded from a starter preset (`so-101`,
//! `microduck`) or imported from URDF looks, moves, simulates and exports identically everywhere.
//!
//! Both starter presets are genuinely buildable, 3D-printable B-rep CAD assemblies built around
//! exact **Feetech STS3215** (`30 kg·cm`, PA+GF charcoal case) and **Feetech STS3250**
//! (`50 kg·cm`, CNC anodized aluminum ribbed case) serial bus servo hardware.

use std::collections::{HashMap, HashSet};
use std::path::{Component, Path, PathBuf};

use serde_json::{Value, json};
use solidcraft_engine::Session;
use trigon_studio::{Material, Studio, Target};

use crate::robot_cad::{
    self, CadGeometry, CadPart, EllipseSection, Hole2D, PartFinish, ServoModel, Slot2D, bolt_circle, centered_servo_frame, double_shear_boom,
    double_shear_clevis, frame_from_xz, horn_bolt_holes, horn_flush_servo_frame, normalize3, servo_cradle, servo_unit, sts,
};
use crate::urdf::{self, Frame, IDENTITY, Joint, Link, Robot, Visual};

/// Built-in robot archetypes anyone (or any AI agent) can spawn in one call.
pub const PRESETS: &[&str] = &["so-101", "microduck"];

/// Supported Feetech serial bus servo hardware variants.
pub const SERVOS: &[&str] = &["sts3215", "sts3250"];

/// Built-in motion simulation presets matched automatically to the robot's joints.
pub const MOTION_PRESETS: &[&str] = &["gravity_drop", "wave", "pick_and_place", "walk_gait", "head_bob", "auto"];

/// A link in a declarative robot specification (units: mm, radians internally).
#[derive(Clone, Debug)]
struct SpecLink {
    name: String,
    parts: Vec<CadPart>,
}

/// A robot specification ready to be instantiated into a `Session` + `Studio`.
#[derive(Clone, Debug)]
struct RobotSpec {
    name: String,
    root_origin: Frame,
    grounded: bool,
    servo: Option<ServoModel>,
    servo_count: usize,
    links: Vec<SpecLink>,
    joints: Vec<Joint>,
}

/// Adopt a studio library material or custom RGBA colour and assign it to `bodies`.
fn apply_appearance(studio: &mut Studio, bodies: &[String], finish: &PartFinish, label: Option<&str>) {
    if bodies.is_empty() {
        return;
    }
    let resolved_id = if let Some(id) = finish.material_id.as_deref() {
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
        let rgba = finish.color?;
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
            roughness: if transmission > 0.0 { 0.12 } else { 0.38 },
            ior: 1.5,
            clearcoat: if r8 < 45 && g8 < 45 && b8 < 45 { 0.25 } else { 0.08 },
            clearcoat_roughness: 0.14,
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
    let mut sketch_counter: usize = 0;
    // Extra mesh occurrences on a link, rigidly welded to the link's primary occurrence.
    let mut extra_mesh_welds: Vec<(String, String)> = Vec::new();

    for link in &spec.links {
        let at = frames.get(&link.name).copied().unwrap_or(IDENTITY);
        let mut bodies: Vec<String> = Vec::new();
        let mut mesh_component: Option<String> = None;

        for (v_idx, part) in link.parts.iter().enumerate() {
            let place = urdf::mul(&at, &part.origin);
            let made: Option<Vec<String>> = match &part.geometry {
                CadGeometry::Mesh { file, scale } => {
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
                            apply_appearance(studio, &imported_bodies, &part.finish, Some(&link.name));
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
                other => {
                    let mut fresh = |base: &str| {
                        let mut name = base.to_string();
                        let mut k = 2usize;
                        while !used_names.insert(name.clone()) {
                            name = format!("{base} {k}");
                            k += 1;
                        }
                        name
                    };
                    let name = robot_cad::execute_cad_geometry(session, other, &place, &link.name, &mut fresh, &mut sketch_counter)?;
                    Some(vec![name])
                }
            };
            if let Some(part_bodies) = made {
                apply_appearance(studio, &part_bodies, &part.finish, Some(&link.name));
                bodies.extend(part_bodies);
            }
        }

        // A link with nothing to show still participates in its joints via a tiny hidden 2 mm cube.
        if bodies.is_empty() && mesh_component.is_none() {
            let mut name = link.name.clone();
            let mut k = 2usize;
            while !used_names.insert(name.clone()) {
                name = format!("{} {k}", link.name);
                k += 1;
            }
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
                let made = r["components"][0]["id"].as_u64().map(|c| c.to_string());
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

    // Keep all helper construction sketches hidden so the assembly renders spotless.
    if sketch_counter > 0 {
        let _ = session.execute("browser.visibility", &json!({ "folder": "sketches", "visible": false }));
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

    let mut summary = json!({
        "robot": spec.name,
        "root": root,
        "grounded": spec.grounded,
        "links": spec.links.len(),
        "joints": joint_names.len(),
        "joint_names": joint_names,
        "warnings": warnings,
    });
    if let (Some(servo), Some(obj)) = (spec.servo, summary.as_object_mut()) {
        obj.insert("servo".into(), json!(servo.code()));
        obj.insert("servo_display".into(), json!(servo.display_name()));
        obj.insert("servo_count".into(), json!(spec.servo_count));
        obj.insert("estimated_servo_mass_g".into(), json!(servo.mass_g() * (spec.servo_count as f64)));
    }
    Ok(summary)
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
        servo: None,
        servo_count: 0,
        links: robot
            .links
            .into_iter()
            .map(|l| SpecLink {
                name: l.name,
                parts: l
                    .visuals
                    .into_iter()
                    .map(|v: Visual| CadPart::new(CadGeometry::from(v.geometry), v.origin, PartFinish { material_id: None, color: v.color }))
                    .collect(),
            })
            .collect(),
        joints: robot.joints,
    };
    instantiate_spec(session, studio, &spec, dir.as_deref())
}

// ============================================================================
// Procedural Robot Builder + Buildable Engineering Archetypes (SO-101, MicroDuck)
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
            p.scale(s);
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

/// Buildable **SO-101** (LeRobot / TheRobotStudio SO-ARM101) 6-DOF desktop follower arm.
///
/// Built around 6 exact **Feetech STS3215** (`30 kg·cm`) or **STS3250** (`50 kg·cm`) serial bus
/// servos with:
/// - Flanged 4×M5 desk-clamp pedestal + rear BusLinker USB-C/12V controller housing
/// - Pocketed 3D-printable servo cradles (`45.6 × 25.1 mm` clearance + rear cable exit slots)
/// - Double-shear `TaperedArm` upper arm (`116 mm`) & forearm (`135 mm`) with `4×M3` (`Ø14 mm` BCD)
///   horn bolt circles, `Ø10.2 mm` rear idle bearing bores, stadium lightening truss windows, and
///   brushed-aluminum cross tie spacers
/// - Double-shear wrist U-clevis, axial wrist roll drive, and contoured TPU-padded pinch jaws.
fn so101_spec(servo: ServoModel, grounded: bool) -> RobotSpec {
    let wall = servo.bracket_wall();
    let shell = PartFinish::rgb(0.93, 0.92, 0.89); // Matte warm ceramic-white 3D-printed PETG/PLA
    let trim = PartFinish::rgb(0.22, 0.24, 0.28); // Satin dark graphite controller & trim
    let accent = PartFinish::rgb(0.96, 0.36, 0.08); // Industrial signal-orange moving jaw & accents
    let metal = PartFinish::mat("aluminium-brushed");
    let steel = PartFinish::mat("steel-stainless");
    let brass = PartFinish::mat("brass");
    let rubber = PartFinish::mat("rubber-black");

    // --- Link 1: Base pedestal + shoulder_pan servo + rear BusLinker controller enclosure ---
    let pan_f = horn_flush_servo_frame([0.0, 0.0, 61.0], [1.0, 0.0, 0.0], [0.0, 0.0, 1.0]);
    let mut base_parts = vec![
        // Anti-slip rubber base ring (`Z ∈ [0, 2]`)
        CadPart::new(
            CadGeometry::Disc { radius: 54.0, thickness: 2.0, holes: Vec::new(), slots: Vec::new() },
            urdf::origin_from_xyz_rpy([0.0, 0.0, 1.0], [0.0; 3]),
            rubber.clone(),
        ),
        // 4×M5 desk-mount circular flange (`Z ∈ [2, 9]`) with scalloped lightening slots
        CadPart::new(
            CadGeometry::Disc {
                radius: 54.0,
                thickness: 7.0,
                holes: bolt_circle(0.0, 0.0, 45.5, 4, 2.75, 45.0),
                slots: vec![
                    Slot2D { p0: [24.0, -7.0], p1: [24.0, 7.0], width: 8.0 },
                    Slot2D { p0: [-7.0, 28.0], p1: [7.0, 28.0], width: 8.0 },
                    Slot2D { p0: [-7.0, -28.0], p1: [7.0, -28.0], width: 8.0 },
                ],
            },
            urdf::origin_from_xyz_rpy([0.0, 0.0, 5.5], [0.0; 3]),
            shell.clone(),
        ),
        // Tapered conical turret riser (`Z ∈ [9, 23]`)
        CadPart::new(
            CadGeometry::Cone { radius: 44.0, top_radius: 36.0, height: 14.0 },
            urdf::origin_from_xyz_rpy([0.0, 0.0, 16.0], [0.0; 3]),
            shell.clone(),
        ),
        // Low-profile open-back C-cradle clamping shoulder_pan while showing STS3250 heatsink ribs
        servo_cradle(pan_f, wall, 16.5, -24.5, true, shell.clone()),
        // Rear support deck + BusLinker serial servo controller housing (`X ∈ [-70, -35]`)
        CadPart::new(
            CadGeometry::RoundedPlate {
                x: 38.0,
                y: 46.0,
                z: 7.0,
                radius: 5.0,
                taper_deg: 0.0,
                holes: vec![Hole2D { cx: -12.0, cy: 16.0, r: 2.75 }, Hole2D { cx: -12.0, cy: -16.0, r: 2.75 }],
                slots: Vec::new(),
            },
            urdf::origin_from_xyz_rpy([-52.0, 0.0, 5.5], [0.0; 3]),
            shell.clone(),
        ),
        CadPart::new(
            CadGeometry::RoundedPlate { x: 34.0, y: 42.0, z: 24.0, radius: 4.0, taper_deg: 0.0, holes: Vec::new(), slots: Vec::new() },
            urdf::origin_from_xyz_rpy([-53.0, 0.0, 21.0], [0.0; 3]),
            trim.clone(),
        ),
        // USB-C data port bezel & brass 12V DC barrel power jack on rear panel
        CadPart::new(
            CadGeometry::RoundedPlate { x: 3.0, y: 11.0, z: 5.5, radius: 2.2, taper_deg: 0.0, holes: Vec::new(), slots: Vec::new() },
            urdf::origin_from_xyz_rpy([-70.2, -9.5, 20.0], [0.0; 3]),
            metal.clone(),
        ),
        CadPart::new(CadGeometry::Cylinder { radius: 4.8, length: 4.5 }, urdf::origin_from_xyz_rpy([-70.5, 9.5, 20.0], [0.0, deg(90.0), 0.0]), brass),
    ];
    // 4×M5 stainless steel socket-head cap screws seated on the base flange
    for h in bolt_circle(0.0, 0.0, 45.5, 4, 2.75, 45.0) {
        base_parts.push(CadPart::new(
            CadGeometry::Cylinder { radius: 4.0, length: 2.6 },
            urdf::origin_from_xyz_rpy([h.cx, h.cy, 10.3], [0.0; 3]),
            steel.clone(),
        ));
    }
    base_parts.extend(servo_unit(servo, pan_f));

    // --- Link 2: Shoulder turret + horizontal shoulder_lift servo (horn faces -Y toward hero camera!) ---
    let lift_f = centered_servo_frame([12.0, 0.0, 44.0], [0.0, 0.0, 1.0], [0.0, -1.0, 0.0]);
    let mut shoulder_parts = vec![
        // Horn-bolted circular turret disc (`4×M3` on Ø14 mm BCD + center spline screw clearance)
        CadPart::new(
            CadGeometry::Disc { radius: 26.0, thickness: wall, holes: horn_bolt_holes(0.0, 0.0, true), slots: Vec::new() },
            urdf::origin_from_xyz_rpy([0.0, 0.0, wall * 0.5], [0.0; 3]),
            shell.clone(),
        ),
        // Sculpted turret bridge pedestal connecting disc cleanly into shoulder_lift cradle
        CadPart::new(
            CadGeometry::RoundedPlate {
                x: 32.0,
                y: 26.0,
                z: 10.0,
                radius: 4.0,
                taper_deg: 0.0,
                holes: vec![Hole2D { cx: 0.0, cy: 0.0, r: 5.5 }],
                slots: Vec::new(),
            },
            urdf::origin_from_xyz_rpy([8.0, 0.0, wall + 4.0], [0.0; 3]),
            shell.clone(),
        ),
        servo_cradle(lift_f, wall, 15.5, -17.5, true, shell.clone()),
    ];
    shoulder_parts.extend(servo_unit(servo, lift_f));

    // --- Link 3: Upper arm (`116 mm` c2c double-shear truss boom + elbow_flex servo) ---
    let upper_clevis_f = centered_servo_frame([0.0, 0.0, 0.0], [0.0, 0.0, 1.0], [0.0, -1.0, 0.0]);
    let elbow_f = centered_servo_frame([0.0, 0.0, 116.0], [0.0, 0.0, 1.0], [0.0, -1.0, 0.0]);
    let mut upper_parts = double_shear_boom(upper_clevis_f, wall, 66.0, 16.0, 12.5, 1, &[56.0], shell.clone(), metal.clone());
    // Inner saddle strictly between cheeks (`INNER_CLEVIS_SPAN - 0.4`) connecting into elbow cradle bottom.
    upper_parts.push(CadPart::new(
        CadGeometry::RoundedPlate {
            x: 26.0,
            y: sts::INNER_CLEVIS_SPAN - 0.4,
            z: wall + 2.0,
            radius: 3.5,
            taper_deg: 0.0,
            holes: vec![Hole2D { cx: 0.0, cy: 0.0, r: 5.0 }],
            slots: Vec::new(),
        },
        urdf::origin_from_xyz_rpy([0.0, -(sts::CENTERED_HORN_Z + sts::CENTERED_IDLE_Z) * 0.5, 75.5], [0.0; 3]),
        shell.clone(),
    ));
    upper_parts.push(servo_cradle(elbow_f, wall, 15.5, -17.5, true, shell.clone()));
    upper_parts.extend(servo_unit(servo, elbow_f));

    // --- Link 4: Forearm (`135 mm` c2c double-shear truss boom + wrist_flex servo) ---
    let forearm_clevis_f = centered_servo_frame([0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, -1.0, 0.0]);
    let wflex_f = centered_servo_frame([135.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, -1.0, 0.0]);
    let mut forearm_parts = double_shear_boom(forearm_clevis_f, wall, 86.0, 15.0, 12.5, 2, &[76.0], shell.clone(), metal.clone());
    forearm_parts.push(CadPart::new(
        CadGeometry::RoundedPlate {
            x: 24.0,
            y: sts::INNER_CLEVIS_SPAN - 0.4,
            z: wall + 2.0,
            radius: 3.5,
            taper_deg: 0.0,
            holes: vec![Hole2D { cx: 0.0, cy: 0.0, r: 5.0 }],
            slots: Vec::new(),
        },
        frame_from_xz([94.5, -(sts::CENTERED_HORN_Z + sts::CENTERED_IDLE_Z) * 0.5, 0.0], [0.0, 0.0, 1.0], [1.0, 0.0, 0.0]),
        shell.clone(),
    ));
    forearm_parts.push(servo_cradle(wflex_f, wall, 15.5, -17.5, true, shell.clone()));
    forearm_parts.extend(servo_unit(servo, wflex_f));

    // --- Link 5: Wrist double-shear clevis + axial wrist_roll servo (`X = 70.0`) ---
    let wclevis_f = centered_servo_frame([0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, -1.0, 0.0]);
    let wroll_f = horn_flush_servo_frame([70.0, 0.0, 0.0], [0.0, 0.0, 1.0], [1.0, 0.0, 0.0]);
    let mut wrist_parts = double_shear_clevis(wclevis_f, wall, 18.0, 13.5, 11.5, shell.clone());
    wrist_parts.push(servo_cradle(wroll_f, wall, 20.5, -24.5, true, shell.clone()));
    wrist_parts.extend(servo_unit(servo, wroll_f));

    // --- Link 6: Gripper palm + 6th servo + sculpted fixed lower finger with TPU grip pad ---
    let grip_f = centered_servo_frame([42.0, 12.0, 0.0], [1.0, 0.0, 0.0], [0.0, 0.0, 1.0]);
    let mut grip_base_parts = vec![
        // Horn-bolted wrist roll flange (`4×M3` on Ø14 mm BCD)
        CadPart::new(
            CadGeometry::Disc { radius: 18.0, thickness: wall, holes: horn_bolt_holes(0.0, 0.0, true), slots: Vec::new() },
            frame_from_xz([wall * 0.5, 0.0, 0.0], [0.0, 1.0, 0.0], [1.0, 0.0, 0.0]),
            shell.clone(),
        ),
        // Palm bridge connecting wrist collar cleanly to gripper servo cradle & lower jaw root
        CadPart::new(
            CadGeometry::RoundedPlate {
                x: 42.0,
                y: 34.0,
                z: 14.0,
                radius: 4.5,
                taper_deg: 0.0,
                holes: vec![Hole2D { cx: -8.0, cy: -6.0, r: 4.5 }],
                slots: Vec::new(),
            },
            urdf::origin_from_xyz_rpy([23.0, -3.0, 0.0], [0.0; 3]),
            shell.clone(),
        ),
        servo_cradle(grip_f, wall, 15.5, -17.5, true, shell.clone()),
        // Sculpted tapered lower fixed finger with weight-relief truss slot
        CadPart::new(
            CadGeometry::TaperedArm {
                c2c: 64.0,
                r_a: 9.5,
                r_b: 5.0,
                thickness: 18.0,
                holes: vec![Hole2D { cx: 0.0, cy: 0.0, r: 3.0 }],
                slots: vec![Slot2D { p0: [16.0, 0.0], p1: [44.0, 0.0], width: 6.5 }],
            },
            urdf::origin_from_xyz_rpy([40.0, -14.0, 0.0], [0.0, 0.0, deg(2.5)]),
            shell.clone(),
        ),
        // Matte-black TPU anti-slip grip pad along inner face of fixed finger
        CadPart::new(
            CadGeometry::RoundedPlate { x: 38.0, y: 4.0, z: 16.0, radius: 1.4, taper_deg: 0.0, holes: Vec::new(), slots: Vec::new() },
            urdf::origin_from_xyz_rpy([82.0, -6.5, 0.0], [0.0, 0.0, deg(2.5)]),
            rubber.clone(),
        ),
    ];
    grip_base_parts.extend(servo_unit(servo, grip_f));

    // --- Link 7: Double-shear moving pinch jaw clearing gripper cradle cleanly across `-5°..+75°` ---
    let jaw_clevis_f = centered_servo_frame([0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 0.0, 1.0]);
    let mut moving_jaw_parts = double_shear_clevis(jaw_clevis_f, wall, 19.0, 13.0, 9.5, accent.clone());
    moving_jaw_parts.push(CadPart::new(
        CadGeometry::TaperedArm {
            c2c: 36.0,
            r_a: 7.5,
            r_b: 5.0,
            thickness: 18.0,
            holes: Vec::new(),
            slots: vec![Slot2D { p0: [10.0, 0.0], p1: [24.0, 0.0], width: 5.0 }],
        },
        urdf::origin_from_xyz_rpy([32.0, -1.5, 0.0], [0.0, 0.0, deg(-3.5)]),
        accent,
    ));
    moving_jaw_parts.push(CadPart::new(
        CadGeometry::RoundedPlate { x: 30.0, y: 3.6, z: 16.0, radius: 1.4, taper_deg: 0.0, holes: Vec::new(), slots: Vec::new() },
        urdf::origin_from_xyz_rpy([50.0, -7.8, 0.0], [0.0, 0.0, deg(-3.5)]),
        rubber,
    ));

    let links = vec![
        SpecLink { name: "base".into(), parts: base_parts },
        SpecLink { name: "shoulder_link".into(), parts: shoulder_parts },
        SpecLink { name: "upper_arm_link".into(), parts: upper_parts },
        SpecLink { name: "forearm_link".into(), parts: forearm_parts },
        SpecLink { name: "wrist_link".into(), parts: wrist_parts },
        SpecLink { name: "gripper_base_link".into(), parts: grip_base_parts },
        SpecLink { name: "moving_jaw_link".into(), parts: moving_jaw_parts },
    ];

    let joints = vec![
        rev_joint("shoulder_pan", "base", "shoulder_link", [0.0, 0.0, 61.0], [0.0, 0.0, 1.0], (-110.0, 110.0), servo.dynamics(1.0, 1.0)),
        rev_joint("shoulder_lift", "shoulder_link", "upper_arm_link", [12.0, 0.0, 44.0], [0.0, 1.0, 0.0], (-100.0, 100.0), servo.dynamics(1.0, 1.15)),
        rev_joint("elbow_flex", "upper_arm_link", "forearm_link", [0.0, 0.0, 116.0], [0.0, 1.0, 0.0], (-95.0, 55.0), servo.dynamics(1.0, 0.85)),
        rev_joint("wrist_flex", "forearm_link", "wrist_link", [135.0, 0.0, 0.0], [0.0, 1.0, 0.0], (-95.0, 95.0), servo.dynamics(0.9, 0.7)),
        rev_joint("wrist_roll", "wrist_link", "gripper_base_link", [70.0, 0.0, 0.0], [1.0, 0.0, 0.0], (-160.0, 160.0), servo.dynamics(0.8, 0.45)),
        rev_joint("gripper", "gripper_base_link", "moving_jaw_link", [42.0, 12.0, 0.0], [0.0, 0.0, 1.0], (-5.0, 75.0), servo.dynamics(0.75, 0.35)),
    ];

    RobotSpec { name: "SO-101".into(), root_origin: IDENTITY, grounded, servo: Some(servo), servo_count: 6, links, joints }
}

/// Buildable **MicroDuck** (Open Duck Mini v2 / BDX-style) 14-DOF bipedal duck robot.
///
/// Built around 14 exact **Feetech STS3215** (`30 kg·cm`) or **STS3250** (`50 kg·cm`) serial bus
/// servos (~`382 mm` standing height, facing `-Y` / `FRONT`):
/// - **Sculpted lofted teardrop duck head dome** with flush dark visor brow, dual brushed-aluminum
///   Raspberry Pi camera-lens bezels & glossy optical glass domes, **lofted dual-mandible curved
///   orange duck bill**, and temple-mounted tapered ear antennas
/// - **Sculpted lofted aerodynamic duck torso** integrating the lower pelvis cleanly over both
///   hip-yaw pods, flush front cooling-louver badge, rear LiPo + Pi Zero 2 W backpack, and swept
///   duck tail fairing
/// - **Symmetric 5-DOF athletic reverse-knee bird legs** (`hip_yaw`, `hip_roll`, `hip_pitch`,
///   `knee` angled forward `+14 mm`, `ankle` centered back under COM) with double-shear U-clevises,
///   contoured `TaperedArm` truss cheeks, brushed-aluminum cross spacers, and contoured 3-toed
///   webbed orange duck feet on 3 mm matte-black TPU anti-slip soles resting flush on `Z = 0`.
fn microduck_spec(servo: ServoModel, grounded: bool) -> RobotSpec {
    let wall = servo.bracket_wall();
    let cream = PartFinish::rgb(0.96, 0.94, 0.89); // Sculpted ivory-cream PLA outer shell
    let orange = PartFinish::rgb(0.97, 0.43, 0.05); // Iconic BDX duck-orange bill, webbed feet & tips
    let frame_grey = PartFinish::rgb(0.36, 0.39, 0.44); // Satin structural PETG chassis & clevises
    let visor_dark = PartFinish::rgb(0.14, 0.16, 0.20); // Deep matte graphite face visor & chest vents
    let pcb_green = PartFinish::rgb(0.10, 0.42, 0.20); // Raspberry Pi Zero 2 W board edge
    let eye_gloss = PartFinish::mat("plastic-black-gloss");
    let lens_blue = PartFinish::mat("glass-tinted-blue");
    let metal = PartFinish::mat("aluminium-brushed");
    let anodized_black = PartFinish::mat("aluminium-anodised-black");
    let rubber = PartFinish::mat("rubber-black");

    // --- Link 1: Sculpted broad lofted duck torso + electronics bay + neck_pitch & 2 hip_yaw servos ---
    // Hip-yaw horns sit at `Z = -31.5` (`3.5 mm` air gap below torso bottom `Z = -28.0`), oriented
    // laterally inward (`Y ∈ ±[6.3, 60.7]`) inside broad hips (`ry = 66`). `neck_pitch` sits at
    // `[8, 0, 44]` inside a sculpted recessed neck collar pocket (`Z ∈ [+28, +46]`) with zero overlap!
    let neck_f = centered_servo_frame([8.0, 0.0, 44.0], [0.0, 0.0, 1.0], [0.0, 1.0, 0.0]);
    let l_hip_yaw_f = horn_flush_servo_frame([0.0, 46.0, -31.5], [0.0, 1.0, 0.0], [0.0, 0.0, -1.0]);
    let r_hip_yaw_f = horn_flush_servo_frame([0.0, -46.0, -31.5], [0.0, -1.0, 0.0], [0.0, 0.0, -1.0]);

    let mut torso_parts = vec![
        // Organic lofted aerodynamic duck body shell (`Z ∈ [-28, +40]`) with carved open neck socket
        CadPart::new(
            CadGeometry::LoftEllipses {
                sections: vec![
                    EllipseSection { z: -28.0, cx: -2.0, cy: 0.0, rx: 46.0, ry: 64.0 },
                    EllipseSection { z: -12.0, cx: 0.0, cy: 0.0, rx: 53.0, ry: 66.0 },
                    EllipseSection { z: 8.0, cx: 4.0, cy: 0.0, rx: 54.0, ry: 62.0 },
                    EllipseSection { z: 26.0, cx: 5.0, cy: 0.0, rx: 46.0, ry: 50.0 },
                    EllipseSection { z: 40.0, cx: 6.0, cy: 0.0, rx: 35.0, ry: 39.0 },
                ],
                cavity_box: Some(([8.0, 0.0, 38.0], [34.0, 55.0, 16.0])),
            },
            IDENTITY,
            cream.clone(),
        ),
        // Precision machined dark-graphite neck gimbal bezel framing the torso neck socket cleanly
        CadPart::new(
            CadGeometry::ServoPocketCradle { pocket_x: 34.6, pocket_y: 55.6, wall: 3.4, depth: 3.2, rear_slot_y: 0.0 },
            urdf::origin_from_xyz_rpy([8.0, 0.0, 39.8], [0.0; 3]),
            visor_dark.clone(),
        ),
        // Proud contoured front chest cooling-louver badge (clears curved chest cleanly at X = 58.2)
        CadPart::new(
            CadGeometry::RoundedPlate {
                x: 40.0,
                y: 24.0,
                z: 4.5,
                radius: 5.5,
                taper_deg: 0.0,
                holes: Vec::new(),
                slots: vec![
                    Slot2D { p0: [-12.5, 6.2], p1: [12.5, 6.2], width: 2.6 },
                    Slot2D { p0: [-12.5, 0.0], p1: [12.5, 0.0], width: 2.6 },
                    Slot2D { p0: [-12.5, -6.2], p1: [12.5, -6.2], width: 2.6 },
                ],
            },
            frame_from_xz([58.2, 0.0, 4.0], [0.0, 1.0, 0.0], [0.99, 0.0, 0.14]),
            visor_dark.clone(),
        ),
        // Brushed aluminum chest badge trim collar + status LED lens
        CadPart::new(
            CadGeometry::Torus { major: 5.0, minor: 1.1 },
            frame_from_xz([54.2, 0.0, 23.0], [0.0, 1.0, 0.0], [0.94, 0.0, 0.34]),
            metal.clone(),
        ),
        CadPart::new(CadGeometry::Sphere { radius: 3.8 }, urdf::origin_from_xyz_rpy([53.4, 0.0, 23.0], [0.0; 3]), lens_blue.clone()),
        // Rear sculpted LiPo + Raspberry Pi Zero 2 W electronics backpack cowling
        CadPart::new(
            CadGeometry::RoundedPlate { x: 24.0, y: 60.0, z: 46.0, radius: 8.0, taper_deg: 0.0, holes: Vec::new(), slots: Vec::new() },
            urdf::origin_from_xyz_rpy([-49.0, 0.0, 4.0], [0.0; 3]),
            frame_grey.clone(),
        ),
        // Visible Pi Zero 2 W PCB & aluminum heatsink fin recessed on rear service bay
        CadPart::new(CadGeometry::Box([3.0, 40.0, 22.0]), urdf::origin_from_xyz_rpy([-61.5, 0.0, 10.0], [0.0; 3]), pcb_green),
        CadPart::new(CadGeometry::Box([4.0, 15.0, 13.0]), urdf::origin_from_xyz_rpy([-63.5, 0.0, 10.0], [0.0; 3]), metal.clone()),
        // Rear power toggle bezel
        CadPart::new(
            CadGeometry::Cylinder { radius: 4.2, length: 4.5 },
            urdf::origin_from_xyz_rpy([-62.0, 18.0, -9.0], [0.0, deg(90.0), 0.0]),
            orange.clone(),
        ),
        // Swept sculpted cream duck tail fin
        CadPart::new(
            CadGeometry::LoftEllipses {
                sections: vec![
                    EllipseSection { z: 0.0, cx: 0.0, cy: 0.0, rx: 8.5, ry: 22.0 },
                    EllipseSection { z: 16.0, cx: -1.5, cy: 0.0, rx: 6.0, ry: 17.0 },
                    EllipseSection { z: 27.0, cx: -3.0, cy: 0.0, rx: 2.8, ry: 9.5 },
                ],
                cavity_box: None,
            },
            urdf::origin_from_xyz_rpy([-51.0, 0.0, -12.0], [0.0, deg(-116.0), 0.0]),
            cream.clone(),
        ),
        // Sleek open-back servo C-cradles for neck_pitch and both hip_yaw servos
        servo_cradle(neck_f, wall, 15.5, -17.5, true, frame_grey.clone()),
        servo_cradle(l_hip_yaw_f, wall, 15.5, -17.5, true, frame_grey.clone()),
        servo_cradle(r_hip_yaw_f, wall, 15.5, -17.5, true, frame_grey.clone()),
    ];
    torso_parts.extend(servo_unit(servo, neck_f));
    torso_parts.extend(servo_unit(servo, l_hip_yaw_f));
    torso_parts.extend(servo_unit(servo, r_hip_yaw_f));

    // --- Link 2: Forward-angled twin-cheek bird neck (`[+12, 0, +40]`, 41.8 mm c2c) + head_pitch servo ---
    let neck_vec = [12.0_f64, 0.0, 40.0];
    let neck_dir = normalize3(neck_vec);
    let neck_boom_f = centered_servo_frame([0.0, 0.0, 0.0], neck_dir, [0.0, 1.0, 0.0]);
    let hpitch_f = centered_servo_frame(neck_vec, [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]);
    let mut neck_parts = double_shear_boom(neck_boom_f, wall, 16.5, 12.5, 10.0, 0, &[], frame_grey.clone(), metal.clone());
    // Inner saddle bridging both neck cheeks cleanly into head_pitch cradle bottom (clears neck_pitch corner 22.44 mm).
    neck_parts.push(CadPart::new(
        CadGeometry::RoundedPlate {
            x: 16.0,
            y: sts::INNER_CLEVIS_SPAN - 0.6,
            z: 3.4,
            radius: 3.0,
            taper_deg: 0.0,
            holes: Vec::new(),
            slots: Vec::new(),
        },
        urdf::mul(&neck_boom_f, &frame_from_xz([24.2, 0.0, (sts::HORN_Z_TOP + sts::IDLE_FLANGE_Z_BOT) * 0.5], [0.0, 1.0, 0.0], [1.0, 0.0, 0.0])),
        frame_grey.clone(),
    ));
    neck_parts.push(servo_cradle(hpitch_f, wall, 15.5, -17.5, true, frame_grey.clone()));
    neck_parts.extend(servo_unit(servo, hpitch_f));

    // --- Link 3: Head pitch double-shear yoke cradling vertical head_yaw servo + sculpted cream throat cowl ---
    // `hyaw` nose points `-X` (`X ∈ [-14.71, +39.69]`) so pitching `-20°..+26°` clears `head_pitch` cradle cleanly!
    let hp_clevis_f = centered_servo_frame([0.0, 0.0, 0.0], [0.0, 0.0, 1.0], [0.0, 1.0, 0.0]);
    let hyaw_f = horn_flush_servo_frame([0.0, 0.0, 64.0], [-1.0, 0.0, 0.0], [0.0, 0.0, 1.0]);
    let mut head_pitch_parts = double_shear_boom(hp_clevis_f, wall, 33.0, 12.5, 10.5, 0, &[], frame_grey.clone(), metal.clone());
    // Cross-bridge tying both cheeks solidly into the head_yaw cradle (`Z = 33.5`, strictly inside cheek span).
    head_pitch_parts.push(CadPart::new(
        CadGeometry::RoundedPlate {
            x: 16.0,
            y: sts::INNER_CLEVIS_SPAN - 0.6,
            z: 4.5,
            radius: 3.0,
            taper_deg: 0.0,
            holes: Vec::new(),
            slots: Vec::new(),
        },
        urdf::mul(&hp_clevis_f, &frame_from_xz([33.5, 0.0, (sts::HORN_Z_TOP + sts::IDLE_FLANGE_Z_BOT) * 0.5], [0.0, 1.0, 0.0], [1.0, 0.0, 0.0])),
        frame_grey.clone(),
    ));
    // Sculpted cream aerodynamic front neck fairing wrapping cleanly over head_yaw servo nose (`Z ∈ [34, 56]`).
    head_pitch_parts.push(CadPart::new(
        CadGeometry::RoundedPlate { x: 16.0, y: 36.0, z: 22.0, radius: 7.0, taper_deg: 0.0, holes: Vec::new(), slots: Vec::new() },
        urdf::origin_from_xyz_rpy([34.0, 0.0, 45.0], [0.0; 3]),
        cream.clone(),
    ));
    head_pitch_parts.push(servo_cradle(hyaw_f, wall, 16.5, -23.0, true, frame_grey.clone()));
    head_pitch_parts.extend(servo_unit(servo, hyaw_f));

    // --- Link 4: Head yaw disc + symmetric vertical head_roll servo (centered inside hollow cranium!) ---
    let hroll_f = centered_servo_frame([0.0, 0.0, 21.0], [0.0, 0.0, -1.0], [1.0, 0.0, 0.0]);
    let mut head_yaw_parts = vec![
        CadPart::new(
            CadGeometry::Disc { radius: 15.0, thickness: wall, holes: horn_bolt_holes(0.0, 0.0, true), slots: Vec::new() },
            urdf::origin_from_xyz_rpy([0.0, 0.0, wall * 0.5], [0.0; 3]),
            frame_grey.clone(),
        ),
        CadPart::new(
            CadGeometry::RoundedPlate { x: 15.0, y: 24.0, z: 3.6, radius: 2.5, taper_deg: 0.0, holes: Vec::new(), slots: Vec::new() },
            urdf::origin_from_xyz_rpy([0.0, 0.0, wall + 1.5], [0.0; 3]),
            frame_grey.clone(),
        ),
        servo_cradle(hroll_f, wall, 15.0, -17.5, false, frame_grey.clone()),
    ];
    head_yaw_parts.extend(servo_unit(servo, hroll_f));

    // --- Link 5: Hollow sculpted BDX-droid duck head, camera eyes, dual-mandible bill & ear antennas ---
    let mut head_parts = vec![
        // Hollow lofted teardrop duck head dome (`Z_head ∈ [-11, +56]`) with real carved open-bottom gimbal
        // cavity (`X ∈ [-28.1, +23.2]`, `Y ∈ [-30.0, +30.0]`, `Z ∈ [-14.0, +44.5]`) clearing servo + spline!
        CadPart::new(
            CadGeometry::LoftEllipses {
                sections: vec![
                    EllipseSection { z: -11.0, cx: 0.0, cy: 0.0, rx: 47.0, ry: 42.0 },
                    EllipseSection { z: 6.0, cx: 4.0, cy: 0.0, rx: 56.0, ry: 55.0 },
                    EllipseSection { z: 24.0, cx: 5.0, cy: 0.0, rx: 58.0, ry: 57.0 },
                    EllipseSection { z: 44.0, cx: 1.0, cy: 0.0, rx: 47.0, ry: 48.0 },
                    EllipseSection { z: 56.0, cx: -3.0, cy: 0.0, rx: 24.0, ry: 25.0 },
                ],
                cavity_box: Some(([-2.45, 0.0, 15.25], [51.3, 60.0, 58.5])),
            },
            IDENTITY,
            cream.clone(),
        ),
        // Sleek flush dark graphite curved visor band strictly on front brow (`X ≥ +28.0`, outside cavity!)
        CadPart::new(
            CadGeometry::LoftEllipses {
                sections: vec![
                    EllipseSection { z: 10.0, cx: 45.0, cy: 0.0, rx: 16.5, ry: 35.0 },
                    EllipseSection { z: 21.0, cx: 46.5, cy: 0.0, rx: 17.0, ry: 36.0 },
                    EllipseSection { z: 32.0, cx: 43.0, cy: 0.0, rx: 15.0, ry: 33.0 },
                ],
                cavity_box: None,
            },
            IDENTITY,
            visor_dark.clone(),
        ),
        // Sculpted lofted UPPER orange duck bill (curved paddle sweeping forward `X ∈ [+45, +95]`)
        CadPart::new(
            CadGeometry::LoftEllipses {
                sections: vec![
                    EllipseSection { z: 0.0, cx: 0.0, cy: 0.0, rx: 8.5, ry: 32.0 },
                    EllipseSection { z: 18.0, cx: 1.0, cy: 0.0, rx: 7.2, ry: 29.5 },
                    EllipseSection { z: 36.0, cx: 1.8, cy: 0.0, rx: 5.2, ry: 25.0 },
                    EllipseSection { z: 50.0, cx: 2.6, cy: 0.0, rx: 1.8, ry: 12.0 },
                ],
                cavity_box: None,
            },
            urdf::origin_from_xyz_rpy([45.0, 0.0, 2.0], [0.0, deg(94.0), 0.0]),
            orange.clone(),
        ),
        // Sculpted lofted LOWER orange duck bill with friendly smile gap underneath
        CadPart::new(
            CadGeometry::LoftEllipses {
                sections: vec![
                    EllipseSection { z: 0.0, cx: 0.0, cy: 0.0, rx: 5.5, ry: 27.0 },
                    EllipseSection { z: 20.0, cx: -0.6, cy: 0.0, rx: 4.5, ry: 23.0 },
                    EllipseSection { z: 39.0, cx: -1.2, cy: 0.0, rx: 1.6, ry: 10.5 },
                ],
                cavity_box: None,
            },
            urdf::origin_from_xyz_rpy([43.0, 0.0, -8.5], [0.0, deg(86.0), 0.0]),
            orange.clone(),
        ),
        // Internal horn-mount coupling plate linking head_link cleanly to head_roll servo horn (`X = +22.05`)
        CadPart::new(
            CadGeometry::Disc { radius: 14.0, thickness: wall, holes: horn_bolt_holes(0.0, 0.0, true), slots: Vec::new() },
            frame_from_xz([sts::CENTERED_HORN_Z + wall * 0.5 + 0.05, 0.0, 0.0], [0.0, 1.0, 0.0], [1.0, 0.0, 0.0]),
            frame_grey.clone(),
        ),
    ];

    // Dual precision wide-angle camera eyes + temple ear antennas (symmetric left/right)
    for sign in [1.0_f64, -1.0_f64] {
        let eye_f = urdf::origin_from_xyz_rpy([54.5, sign * 20.5, 20.5], [0.0, deg(90.0), deg(sign * 15.0)]);
        // Flanged brushed-aluminum camera lens barrel
        head_parts.push(CadPart::new(CadGeometry::Cone { radius: 13.0, top_radius: 10.8, height: 7.5 }, eye_f, metal.clone()));
        // Black anodized camera bezel ring
        head_parts.push(CadPart::new(
            CadGeometry::Torus { major: 10.2, minor: 1.3 },
            urdf::mul(&eye_f, &urdf::origin_from_xyz_rpy([0.0, 0.0, 3.6], [0.0; 3])),
            anodized_black.clone(),
        ));
        // Glossy optical camera eye dome
        head_parts.push(CadPart::new(
            CadGeometry::Sphere { radius: 9.6 },
            urdf::mul(&eye_f, &urdf::origin_from_xyz_rpy([0.0, 0.0, 2.2], [0.0; 3])),
            eye_gloss.clone(),
        ));
        // Inner blue-tinted optical sensor element glint
        head_parts.push(CadPart::new(
            CadGeometry::Cylinder { radius: 3.6, length: 1.4 },
            urdf::mul(&eye_f, &urdf::origin_from_xyz_rpy([0.0, 0.0, 11.4], [0.0; 3])),
            lens_blue.clone(),
        ));

        // Temple ear antenna pod, tapered mast & smooth orange dome tip
        let ear_pod_f = urdf::origin_from_xyz_rpy([-4.0, sign * 54.0, 32.0], [deg(-sign * 90.0), 0.0, 0.0]);
        head_parts.push(CadPart::new(CadGeometry::Cone { radius: 12.5, top_radius: 9.0, height: 7.5 }, ear_pod_f, visor_dark.clone()));
        head_parts.push(CadPart::new(
            CadGeometry::Torus { major: 8.8, minor: 1.2 },
            urdf::mul(&ear_pod_f, &urdf::origin_from_xyz_rpy([0.0, 0.0, 3.4], [0.0; 3])),
            metal.clone(),
        ));
        let ant_f = urdf::origin_from_xyz_rpy([-9.0, sign * 62.0, 50.0], [deg(-sign * 24.0), deg(-16.0), 0.0]);
        head_parts.push(CadPart::new(CadGeometry::Cone { radius: 4.0, top_radius: 2.4, height: 36.0 }, ant_f, anodized_black.clone()));
        head_parts.push(CadPart::new(
            CadGeometry::Sphere { radius: 6.2 },
            urdf::mul(&ant_f, &urdf::origin_from_xyz_rpy([0.0, 0.0, 20.0], [0.0; 3])),
            orange.clone(),
        ));
    }

    let mut links = vec![
        SpecLink { name: "torso".into(), parts: torso_parts },
        SpecLink { name: "neck_link".into(), parts: neck_parts },
        SpecLink { name: "head_pitch_link".into(), parts: head_pitch_parts },
        SpecLink { name: "head_yaw_link".into(), parts: head_yaw_parts },
        SpecLink { name: "head_link".into(), parts: head_parts },
    ];

    let mut joints = vec![
        rev_joint("neck_pitch", "torso", "neck_link", [8.0, 0.0, 44.0], [0.0, 1.0, 0.0], (-35.0, 45.0), servo.dynamics(0.75, 0.55)),
        rev_joint("head_pitch", "neck_link", "head_pitch_link", neck_vec, [0.0, 1.0, 0.0], (-20.0, 26.0), servo.dynamics(0.65, 0.45)),
        rev_joint("head_yaw", "head_pitch_link", "head_yaw_link", [0.0, 0.0, 64.0], [0.0, 0.0, 1.0], (-60.0, 60.0), servo.dynamics(0.65, 0.45)),
        rev_joint("head_roll", "head_yaw_link", "head_link", [0.0, 0.0, 21.0], [1.0, 0.0, 0.0], (-18.0, 18.0), servo.dynamics(0.60, 0.40)),
    ];

    // --- Symmetric 5-DOF Athletic Reverse-Knee Bird Legs (10 servos total!) ---
    // Bold athletic 24.5° reverse-knee crouch: thigh angles forward (+26 mm, -57 mm) & shin angles
    // back (-26 mm, -57 mm) (`62.65 mm` c2c) so ankles land cleanly under COM with 0.00 mm³ clash!
    let thigh_vec = [26.0_f64, 0.0, -57.0];
    let shin_vec = [-26.0_f64, 0.0, -57.0];
    let thigh_dir = normalize3(thigh_vec);
    let shin_dir = normalize3(shin_vec);

    for (side, sign) in [("left", 1.0_f64), ("right", -1.0_f64)] {
        let yaw_link = format!("{side}_hip_yaw_link");
        let roll_link = format!("{side}_hip_roll_link");
        let thigh_link = format!("{side}_thigh_link");
        let shin_link = format!("{side}_shin_link");
        let foot_link = format!("{side}_foot_link");

        // Hip yaw bracket: horn-bolted disc + open-back hip_roll servo cradle tucked cleanly inward
        let hip_roll_f = centered_servo_frame([0.0, 0.0, -23.0], [0.0, sign, 0.0], [1.0, 0.0, 0.0]);
        let mut yaw_parts = vec![
            CadPart::new(
                CadGeometry::Disc { radius: 15.5, thickness: wall, holes: horn_bolt_holes(0.0, 0.0, true), slots: Vec::new() },
                urdf::origin_from_xyz_rpy([0.0, 0.0, -wall * 0.5], [0.0; 3]),
                frame_grey.clone(),
            ),
            CadPart::new(
                CadGeometry::Box([20.0, 24.0, 4.0]),
                urdf::origin_from_xyz_rpy([0.0, -sign * 6.0, -wall - 1.5], [0.0; 3]),
                frame_grey.clone(),
            ),
            servo_cradle(hip_roll_f, wall, 15.5, -17.5, true, frame_grey.clone()),
        ];
        yaw_parts.extend(servo_unit(servo, hip_roll_f));

        // Hip roll double-shear clevis + outward-facing hip_pitch servo cradle (`Z = -45.5`)
        let roll_clevis_f = centered_servo_frame([0.0, 0.0, 0.0], [0.0, 0.0, -1.0], [1.0, 0.0, 0.0]);
        let hip_pitch_f = centered_servo_frame([0.0, sign * 10.0, -45.5], [1.0, 0.0, 0.0], [0.0, sign, 0.0]);
        let mut roll_parts = double_shear_clevis(roll_clevis_f, wall, 18.0, 13.0, 9.5, frame_grey.clone());
        // Narrow bridge plate tucked cleanly above thigh hub (`Z_min = -30.6 > -31.5`) & inside cheek span.
        roll_parts.push(CadPart::new(
            CadGeometry::RoundedPlate { x: 24.0, y: 18.0, z: 3.6, radius: 3.0, taper_deg: 0.0, holes: Vec::new(), slots: Vec::new() },
            urdf::origin_from_xyz_rpy([0.0, sign * 8.0, -28.8], [0.0; 3]),
            cream.clone(),
        ));
        roll_parts.push(servo_cradle(hip_pitch_f, wall, 15.5, -17.5, true, frame_grey.clone()));
        roll_parts.extend(servo_unit(servo, hip_pitch_f));

        // Contoured reverse-knee thigh (`[+26, 0, -57]`, 62.65 mm) + sculpted cream fairing + knee servo
        let thigh_boom_f = centered_servo_frame([0.0, 0.0, 0.0], thigh_dir, [0.0, sign, 0.0]);
        let knee_f = centered_servo_frame(thigh_vec, thigh_dir, [0.0, sign, 0.0]);
        let mut thigh_parts = double_shear_boom(thigh_boom_f, wall, 34.0, 14.0, 11.5, 1, &[], frame_grey.clone(), metal.clone());
        // Sculpted cream aerodynamic outer thigh fairing cleanly offset proud of outer cheek (zero Z-fighting!)
        thigh_parts.push(CadPart::new(
            CadGeometry::TaperedArm {
                c2c: 32.0,
                r_a: 15.0,
                r_b: 12.0,
                thickness: 4.0,
                holes: vec![Hole2D { cx: 0.0, cy: 0.0, r: 7.5 }],
                slots: vec![Slot2D { p0: [12.0, 0.0], p1: [21.0, 0.0], width: 7.0 }],
            },
            urdf::mul(&thigh_boom_f, &urdf::origin_from_xyz_rpy([0.0, 0.0, sts::HORN_Z_TOP + wall + 2.3], [0.0; 3])),
            cream.clone(),
        ));
        // Inner bridge strictly inside cheek span (`t = 25.5`, clearing hip_pitch cradle & meeting knee cradle!)
        thigh_parts.push(CadPart::new(
            CadGeometry::RoundedPlate {
                x: 16.0,
                y: sts::INNER_CLEVIS_SPAN - 0.6,
                z: wall + 1.4,
                radius: 3.0,
                taper_deg: 0.0,
                holes: Vec::new(),
                slots: Vec::new(),
            },
            urdf::mul(&thigh_boom_f, &frame_from_xz([25.5, 0.0, (sts::HORN_Z_TOP + sts::IDLE_FLANGE_Z_BOT) * 0.5], [0.0, 1.0, 0.0], [1.0, 0.0, 0.0])),
            frame_grey.clone(),
        ));
        thigh_parts.push(servo_cradle(knee_f, wall, 15.5, -17.5, true, frame_grey.clone()));
        thigh_parts.extend(servo_unit(servo, knee_f));

        // Contoured reverse-knee shin (`[-26, 0, -57]`, 62.65 mm back to ankle under COM) + ankle servo
        let shin_boom_f = centered_servo_frame([0.0, 0.0, 0.0], shin_dir, [0.0, sign, 0.0]);
        let ankle_f = centered_servo_frame(shin_vec, shin_dir, [0.0, sign, 0.0]);
        let mut shin_parts = double_shear_boom(shin_boom_f, wall, 34.0, 13.5, 11.5, 1, &[], cream.clone(), metal.clone());
        // Clean proud orange shin guard mounted forward of ankle cradle (`+19.5 mm` normal offset — zero Z-fighting!)
        let shin_fwd = [-shin_dir[2], 0.0, shin_dir[0]];
        shin_parts.push(CadPart::new(
            CadGeometry::RoundedPlate { x: 15.0, y: 16.0, z: 3.6, radius: 3.0, taper_deg: 0.0, holes: Vec::new(), slots: Vec::new() },
            frame_from_xz([shin_dir[0] * 35.0 + shin_fwd[0] * 19.2, 0.0, shin_dir[2] * 35.0 + shin_fwd[2] * 19.2], [0.0, 1.0, 0.0], shin_fwd),
            orange.clone(),
        ));
        shin_parts.push(CadPart::new(
            CadGeometry::RoundedPlate {
                x: 16.0,
                y: sts::INNER_CLEVIS_SPAN - 0.6,
                z: wall + 1.4,
                radius: 3.0,
                taper_deg: 0.0,
                holes: Vec::new(),
                slots: Vec::new(),
            },
            urdf::mul(&shin_boom_f, &frame_from_xz([25.5, 0.0, (sts::HORN_Z_TOP + sts::IDLE_FLANGE_Z_BOT) * 0.5], [0.0, 1.0, 0.0], [1.0, 0.0, 0.0])),
            frame_grey.clone(),
        ));
        shin_parts.push(servo_cradle(ankle_f, wall, 15.5, -17.5, true, frame_grey.clone()));
        shin_parts.extend(servo_unit(servo, ankle_f));

        // Double-shear ankle yoke (`arm_len = 19.0`, clearing ankle cradle 22.44 mm through ±45°)
        // + sculpted 3-toed webbed orange duck foot + 3 mm black TPU sole (`Z_bot = -39.0`)
        let ankle_clevis_f = centered_servo_frame([0.0, 0.0, 0.0], [0.0, 0.0, -1.0], [0.0, sign, 0.0]);
        let mut foot_parts = double_shear_clevis(ankle_clevis_f, wall, 19.0, 12.5, 9.5, frame_grey.clone());
        // Contoured rounded heel & midfoot duck paddle (`Z ∈ [-36.0, -29.0]`)
        foot_parts.push(CadPart::new(
            CadGeometry::RoundedPlate {
                x: 62.0,
                y: 52.0,
                z: 7.0,
                radius: 14.0,
                taper_deg: 0.0,
                holes: vec![Hole2D { cx: -20.0, cy: 0.0, r: 5.5 }],
                slots: Vec::new(),
            },
            urdf::origin_from_xyz_rpy([12.0, 0.0, -32.5], [0.0; 3]),
            orange.clone(),
        ));
        // 3 fanned contoured tapered webbed duck toes + matching 3 mm black TPU anti-slip sole pads
        for (toe_yaw, toe_len) in [(-24.0_f64, 30.0_f64), (0.0, 34.0), (24.0, 30.0)] {
            foot_parts.push(CadPart::new(
                CadGeometry::TaperedArm { c2c: toe_len, r_a: 9.5, r_b: 7.2, thickness: 7.0, holes: Vec::new(), slots: Vec::new() },
                urdf::origin_from_xyz_rpy([28.0, 0.0, -32.5], [0.0, 0.0, deg(toe_yaw)]),
                orange.clone(),
            ));
            foot_parts.push(CadPart::new(
                CadGeometry::TaperedArm { c2c: toe_len - 2.0, r_a: 8.5, r_b: 6.4, thickness: 3.0, holes: Vec::new(), slots: Vec::new() },
                urdf::origin_from_xyz_rpy([28.0, 0.0, -37.5], [0.0, 0.0, deg(toe_yaw)]),
                rubber.clone(),
            ));
        }
        // Main 3 mm black TPU anti-slip midfoot sole (`Z ∈ [-39.0, -36.0]`, flush on `Z = 0`!)
        foot_parts.push(CadPart::new(
            CadGeometry::RoundedPlate { x: 58.0, y: 48.0, z: 3.0, radius: 12.0, taper_deg: 0.0, holes: Vec::new(), slots: Vec::new() },
            urdf::origin_from_xyz_rpy([12.0, 0.0, -37.5], [0.0; 3]),
            rubber.clone(),
        ));

        links.push(SpecLink { name: yaw_link.clone(), parts: yaw_parts });
        links.push(SpecLink { name: roll_link.clone(), parts: roll_parts });
        links.push(SpecLink { name: thigh_link.clone(), parts: thigh_parts });
        links.push(SpecLink { name: shin_link.clone(), parts: shin_parts });
        links.push(SpecLink { name: foot_link.clone(), parts: foot_parts });

        joints.push(rev_joint(
            &format!("{side}_hip_yaw"),
            "torso",
            &yaw_link,
            [0.0, sign * 46.0, -31.5],
            [0.0, 0.0, 1.0],
            (-35.0, 35.0),
            servo.dynamics(0.85, 0.70),
        ));
        joints.push(rev_joint(
            &format!("{side}_hip_roll"),
            &yaw_link,
            &roll_link,
            [0.0, 0.0, -23.0],
            [1.0, 0.0, 0.0],
            (-22.0, 22.0),
            servo.dynamics(1.0, 0.90),
        ));
        joints.push(rev_joint(
            &format!("{side}_hip_pitch"),
            &roll_link,
            &thigh_link,
            [0.0, sign * 10.0, -45.5],
            [0.0, 1.0, 0.0],
            (-65.0, 45.0),
            servo.dynamics(1.15, 0.95),
        ));
        joints.push(rev_joint(
            &format!("{side}_knee"),
            &thigh_link,
            &shin_link,
            thigh_vec,
            [0.0, 1.0, 0.0],
            (-90.0, 25.0),
            servo.dynamics(1.15, 0.85),
        ));
        joints.push(rev_joint(
            &format!("{side}_ankle"),
            &shin_link,
            &foot_link,
            shin_vec,
            [0.0, 1.0, 0.0],
            (-45.0, 45.0),
            servo.dynamics(0.90, 0.65),
        ));
    }

    // Exact standing height: 31.5 + 23.0 + 45.5 + 57.0 + 57.0 + 39.0 = 253.0 mm so TPU soles rest
    // flush on Z = 0, turned -90° about Z so MicroDuck faces -Y (FRONT on Trigon's ViewCube).
    RobotSpec {
        name: "MicroDuck".into(),
        root_origin: urdf::origin_from_xyz_rpy([0.0, 0.0, 253.0], [0.0, 0.0, deg(-90.0)]),
        grounded,
        servo: Some(servo),
        servo_count: 14,
        links,
        joints,
    }
}

/// Parse a declarative custom robot JSON spec into a `RobotSpec`.
///
/// Supports both classic URDF primitives (`box`, `cylinder`, `cone`, `torus`, `sphere`, `mesh`)
/// and precision 3D-printable B-rep CAD primitives (`rounded_plate`, `disc`, `tapered_arm`,
/// `loft_ellipses`, `servo`, `servo_cradle`).
fn parse_custom_spec(p: &Value, grounded: bool, default_servo: ServoModel) -> Result<RobotSpec, String> {
    let name = p.get("name").and_then(Value::as_str).unwrap_or("CustomRobot").to_string();
    let root_xyz = vec3_param(p.get("origin"), [0.0, 0.0, 0.0])?;
    let root_rpy = vec3_param(p.get("rpy"), [0.0, 0.0, 0.0])?.map(deg);
    let raw_links = p.get("links").and_then(Value::as_array).ok_or("custom robot needs `links`: [{name, parts: [...]}]")?;
    if raw_links.is_empty() {
        return Err("custom robot needs at least one link".into());
    }
    let mut servo_count = 0usize;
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
            let origin = urdf::origin_from_xyz_rpy(xyz, rpy);
            let finish = PartFinish {
                material_id: part.get("material").and_then(Value::as_str).map(str::to_owned).or_else(|| default_mat.clone()),
                color: color_param(part.get("color"))?.or(default_color),
            };
            match kind {
                "box" => {
                    let s = vec3_param(part.get("size"), [20.0, 20.0, 20.0])?;
                    if s.iter().any(|&d| d <= 0.0) {
                        return Err(format!("link {lname}: box `size` dimensions must be positive mm"));
                    }
                    parts.push(CadPart::new(CadGeometry::Box(s), origin, finish));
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
                    parts.push(CadPart::new(CadGeometry::Cylinder { radius, length }, origin, finish));
                }
                "cone" => {
                    let radius = part.get("radius").and_then(Value::as_f64).ok_or_else(|| format!("link {lname}: cone needs `radius` (mm)"))?;
                    let top_radius = part.get("top_radius").and_then(Value::as_f64).unwrap_or(0.0);
                    let height = part
                        .get("height")
                        .or_else(|| part.get("length"))
                        .and_then(Value::as_f64)
                        .ok_or_else(|| format!("link {lname}: cone needs `height` (mm)"))?;
                    if radius <= 0.0 || top_radius < 0.0 || height <= 0.0 {
                        return Err(format!("link {lname}: cone radius/height must be positive"));
                    }
                    parts.push(CadPart::new(CadGeometry::Cone { radius, top_radius, height }, origin, finish));
                }
                "torus" => {
                    let major = part.get("major").and_then(Value::as_f64).ok_or_else(|| format!("link {lname}: torus needs `major` (mm)"))?;
                    let minor = part.get("minor").and_then(Value::as_f64).ok_or_else(|| format!("link {lname}: torus needs `minor` (mm)"))?;
                    if major <= 0.0 || minor <= 0.0 {
                        return Err(format!("link {lname}: torus major/minor must be positive"));
                    }
                    parts.push(CadPart::new(CadGeometry::Torus { major, minor }, origin, finish));
                }
                "sphere" => {
                    let radius = part.get("radius").and_then(Value::as_f64).ok_or_else(|| format!("link {lname}: sphere needs `radius` (mm)"))?;
                    if radius <= 0.0 {
                        return Err(format!("link {lname}: sphere radius must be positive"));
                    }
                    parts.push(CadPart::new(CadGeometry::Sphere { radius }, origin, finish));
                }
                "rounded_plate" => {
                    let s = vec3_param(part.get("size"), [40.0, 30.0, 6.0])?;
                    let radius = part.get("radius").and_then(Value::as_f64).unwrap_or(3.0);
                    if s.iter().any(|&d| d <= 0.0) || radius <= 0.0 {
                        return Err(format!("link {lname}: rounded_plate size and radius must be positive"));
                    }
                    parts.push(CadPart::new(
                        CadGeometry::RoundedPlate {
                            x: s[0],
                            y: s[1],
                            z: s[2],
                            radius,
                            taper_deg: part.get("taper").and_then(Value::as_f64).unwrap_or(0.0),
                            holes: Vec::new(),
                            slots: Vec::new(),
                        },
                        origin,
                        finish,
                    ));
                }
                "disc" => {
                    let radius = part.get("radius").and_then(Value::as_f64).ok_or_else(|| format!("link {lname}: disc needs `radius` (mm)"))?;
                    let thickness = part.get("thickness").or_else(|| part.get("length")).and_then(Value::as_f64).unwrap_or(4.0);
                    let horn_holes = part.get("horn_holes").and_then(Value::as_bool).unwrap_or(false);
                    if radius <= 0.0 || thickness <= 0.0 {
                        return Err(format!("link {lname}: disc radius and thickness must be positive"));
                    }
                    parts.push(CadPart::new(
                        CadGeometry::Disc {
                            radius,
                            thickness,
                            holes: if horn_holes { horn_bolt_holes(0.0, 0.0, true) } else { Vec::new() },
                            slots: Vec::new(),
                        },
                        origin,
                        finish,
                    ));
                }
                "tapered_arm" | "slot" => {
                    let c2c = part
                        .get("c2c")
                        .or_else(|| part.get("length"))
                        .and_then(Value::as_f64)
                        .ok_or_else(|| format!("link {lname}: tapered_arm needs `c2c` (mm)"))?;
                    let r_a = part.get("r_a").or_else(|| part.get("radius")).and_then(Value::as_f64).unwrap_or(14.0);
                    let r_b = part.get("r_b").and_then(Value::as_f64).unwrap_or(r_a);
                    let thickness = part.get("thickness").and_then(Value::as_f64).unwrap_or(default_servo.bracket_wall());
                    if c2c <= 0.0 || r_a <= 0.0 || r_b <= 0.0 || thickness <= 0.0 {
                        return Err(format!("link {lname}: tapered_arm dimensions must be positive"));
                    }
                    parts.push(CadPart::new(
                        CadGeometry::TaperedArm { c2c, r_a, r_b, thickness, holes: Vec::new(), slots: Vec::new() },
                        origin,
                        finish,
                    ));
                }
                "servo" => {
                    let model = match part.get("model").or_else(|| part.get("servo")).and_then(Value::as_str) {
                        Some(m) => ServoModel::parse(m)?,
                        None => default_servo,
                    };
                    servo_count += 1;
                    parts.extend(servo_unit(model, origin));
                }
                "servo_cradle" => {
                    let wall = part.get("wall").and_then(Value::as_f64).unwrap_or(default_servo.bracket_wall());
                    let depth = part.get("depth").and_then(Value::as_f64).unwrap_or(26.0);
                    let wire_notch = part.get("wire_notch").and_then(Value::as_bool).unwrap_or(true);
                    parts.push(servo_cradle(origin, wall, depth, -17.5, wire_notch, finish));
                }
                "mesh" => {
                    let file = part
                        .get("file")
                        .or_else(|| part.get("path"))
                        .and_then(Value::as_str)
                        .ok_or_else(|| format!("link {lname}: mesh needs `file`"))?;
                    let scale = vec3_param(part.get("scale"), [1.0, 1.0, 1.0])?;
                    parts.push(CadPart::new(CadGeometry::Mesh { file: file.to_string(), scale }, origin, finish));
                }
                other => {
                    return Err(format!(
                        "link {lname}: unknown part kind `{other}` (use box, cylinder, cone, torus, sphere, rounded_plate, disc, tapered_arm, servo, servo_cradle, or mesh)"
                    ));
                }
            }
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

    Ok(RobotSpec {
        name,
        root_origin: urdf::origin_from_xyz_rpy(root_xyz, root_rpy),
        grounded,
        servo: (servo_count > 0).then_some(default_servo),
        servo_count,
        links,
        joints,
    })
}

/// Build a robot from a built-in preset (`{preset: "so-101" | "microduck", servo?: "sts3215" | "sts3250"}`)
/// or a declarative custom robot specification (`{name, links: [...], joints: [...]}`).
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
    let servo = match p.get("servo").and_then(Value::as_str) {
        Some(raw) => ServoModel::parse(raw)?,
        None => ServoModel::default(),
    };
    let mut spec = if let Some(preset) = p.get("preset").and_then(Value::as_str) {
        match preset.trim().to_ascii_lowercase().as_str() {
            "so-101" | "so101" | "so_101" | "so-arm101" | "soarm101" => so101_spec(servo, grounded),
            "microduck" | "micro-duck" | "micro_duck" | "open_duck_mini" | "duck" => microduck_spec(servo, grounded),
            other => return Err(format!("unknown robot preset `{other}`; available presets: {}", PRESETS.join(", "))),
        }
    } else {
        parse_custom_spec(p, grounded, servo)?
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
                    Some(json!({ "joint": j.name, "profile": { "type": "constant", "value": j.value } }))
                };
                if let Some(drive) = d {
                    drives.push(drive);
                }
            }
        }
        _ => {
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

// ============================================================================
// Exact B-Rep Interference, Clearance & Servo Margin Auditor
// ============================================================================

/// Map each body name (and occurrence prefix) to its owning robot link (component) name.
fn body_link_map(session: &mut Session) -> (HashMap<String, String>, HashMap<String, String>) {
    let mut body_to_link = HashMap::new();
    let mut occ_to_link = HashMap::new();
    if let Ok(list) = session.execute("component.list", &json!({})) {
        for c in list["components"].as_array().into_iter().flatten() {
            let Some(lname) = c["name"].as_str() else { continue };
            for occ in c["occurrences"].as_array().into_iter().flatten() {
                if let Some(oname) = occ["name"].as_str() {
                    occ_to_link.insert(oname.to_string(), lname.to_string());
                }
            }
            for b in c["bodies"].as_array().into_iter().flatten() {
                if let Some(bname) = b.as_str() {
                    body_to_link.insert(bname.to_string(), lname.to_string());
                }
            }
        }
    }
    (body_to_link, occ_to_link)
}

fn link_for_body<'a>(body: &'a str, body_to_link: &'a HashMap<String, String>, occ_to_link: &'a HashMap<String, String>) -> &'a str {
    if let Some((occ, _)) = body.split_once('/')
        && let Some(link) = occ_to_link.get(occ)
    {
        return link.as_str();
    }
    if let Some(link) = body_to_link.get(body) {
        return link.as_str();
    }
    if let Some((occ, _)) = body.split_once(':') {
        return occ;
    }
    body
}

/// World-space AABB of all visible solid bodies in `session` (mm).
fn world_bounds_mm(session: &Session) -> Option<([f64; 3], [f64; 3])> {
    let st = session.world_state().ok()?;
    let mut lo = [f64::INFINITY; 3];
    let mut hi = [f64::NEG_INFINITY; 3];
    let mut any = false;
    for body in st.bodies.iter().filter(|b| session.body_visible(&b.name)) {
        let mesh = body.mesh();
        for p in &mesh.positions {
            let v = [p.x, p.y, p.z];
            for k in 0..3 {
                lo[k] = lo[k].min(v[k]);
                hi[k] = hi[k].max(v[k]);
            }
            any = true;
        }
    }
    any.then_some((lo, hi))
}

/// Run an exact 3D B-rep interference & clearance audit on the active robot assembly.
///
/// Checks every pair of bodies across distinct robot links (`skip_within: "component"` by default,
/// or every pair including intra-link bodies when `include_internal: true`) using the kernel's
/// exact `inspect.interference` boolean overlap engine. Optionally sweeps multiple poses from a
/// motion preset (`preset: "auto" | "pick_and_place" | "walk_gait" | "head_bob" | "wave" | "extremes"`)
/// and evaluates peak joint torque against `servo` (`"sts3215"` or `"sts3250"`) rated/stall limits.
/// Always leaves the session's document and undo stack completely untouched.
pub fn audit_robot(session: &mut Session, p: &Value) -> Result<Value, String> {
    let min_volume = p.get("min_volume").and_then(Value::as_f64).unwrap_or(0.05).max(0.0);
    let include_internal = p.get("include_internal").and_then(Value::as_bool).unwrap_or(false);
    let sample_count = p.get("samples").and_then(Value::as_u64).unwrap_or(5).clamp(1, 20) as usize;
    let budget_s = p.get("budget_s").and_then(Value::as_f64).unwrap_or(60.0).clamp(1.0, 300.0);
    let servo_model = match p.get("servo").and_then(Value::as_str) {
        Some(raw) => Some(ServoModel::parse(raw)?),
        None => None,
    };

    let (body_to_link, occ_to_link) = body_link_map(session);
    let bounds = world_bounds_mm(session);

    // Snapshot document + undo/redo so pose sweeps are 100% non-destructive.
    let saved_doc = session.doc.clone();
    let saved_undo = session.undo.clone();
    let saved_redo = session.redo.clone();

    let audit_result = (|| -> Result<Value, String> {
        let mut poses: Vec<(String, serde_json::Map<String, Value>)> = vec![("rest".into(), serde_json::Map::new())];
        let mut servo_margin: Option<Value> = None;

        if let Some(preset) = p.get("preset").and_then(Value::as_str).filter(|s| !s.is_empty() && *s != "rest") {
            if preset.eq_ignore_ascii_case("extremes") {
                // Build representative extreme poses safely within joint limits.
                let jlist = session.execute("joint.list", &json!({ "quiet": true })).map_err(|e| e.to_string())?;
                let mut pos_pose = serde_json::Map::new();
                let mut neg_pose = serde_json::Map::new();
                let mut alt_pose = serde_json::Map::new();
                for (idx, j) in jlist["joints"].as_array().into_iter().flatten().enumerate() {
                    let (Some(name), Some(kind)) = (j["name"].as_str(), j["type"].as_str()) else { continue };
                    if kind == "rigid" || kind == "ball" {
                        continue;
                    }
                    let Some(v) = j["values"].as_array().and_then(|a| a.first()) else { continue };
                    let lims = v["limits"].as_array();
                    let lo = lims.and_then(|a| a.first()).and_then(Value::as_f64).unwrap_or(-45.0);
                    let hi = lims.and_then(|a| a.get(1)).and_then(Value::as_f64).unwrap_or(45.0);
                    let pos_v = (hi * 0.65).clamp(lo + 1.0, hi - 1.0);
                    let neg_v = (lo * 0.65).clamp(lo + 1.0, hi - 1.0);
                    pos_pose.insert(name.to_string(), json!(pos_v));
                    neg_pose.insert(name.to_string(), json!(neg_v));
                    alt_pose.insert(name.to_string(), json!(if idx % 2 == 0 { pos_v } else { neg_v }));
                }
                if !pos_pose.is_empty() {
                    poses.push(("extreme_pos".into(), pos_pose));
                    poses.push(("extreme_neg".into(), neg_pose));
                    poses.push(("extreme_alt".into(), alt_pose));
                }
            } else {
                let sim = simulate_robot(session, &json!({ "preset": preset, "duration": 1.6, "frames": 24, "step": 0.002 }))?;
                if let Some(frames) = sim["frames"].as_array()
                    && frames.len() > 1
                {
                    let want = sample_count.saturating_sub(1).max(1);
                    for i in 1..=want {
                        let idx = ((i * (frames.len() - 1)) / want).min(frames.len() - 1);
                        if let Some(vals) = frames[idx]["values"].as_object() {
                            let t = frames[idx]["time"].as_f64().unwrap_or(0.0);
                            poses.push((format!("{preset}@{t:.2}s"), vals.clone()));
                        }
                    }
                }
                let peak_t = sim["summary"]["peak_torque_nm"].as_f64().unwrap_or(0.0);
                let peak_p = sim["summary"]["peak_power_w"].as_f64().unwrap_or(0.0);
                if let Some(model) = servo_model {
                    let stall = model.stall_torque_nm();
                    let rated = stall / 3.0;
                    servo_margin = Some(json!({
                        "servo": model.code(),
                        "display_name": model.display_name(),
                        "peak_torque_nm": peak_t,
                        "peak_power_w": peak_p,
                        "rated_torque_nm": rated,
                        "stall_torque_nm": stall,
                        "pct_of_rated": if rated > 0.0 { (peak_t / rated) * 100.0 } else { 0.0 },
                        "pct_of_stall": if stall > 0.0 { (peak_t / stall) * 100.0 } else { 0.0 },
                        "within_rated": peak_t <= rated,
                        "within_stall": peak_t <= stall,
                    }));
                }
            }
        }

        let skip_param = if include_internal { Value::Null } else { json!("component") };
        let mut collisions: Vec<Value> = Vec::new();
        let mut total_overlap = 0.0_f64;
        let mut worst_overlap = 0.0_f64;
        let mut unchecked: Vec<Value> = Vec::new();
        let mut pairs_candidate_total = 0u64;
        let mut pairs_cleared_total = 0u64;
        let mut total_ms = 0.0_f64;

        for (pose_label, joint_vals) in &poses {
            if !joint_vals.is_empty() {
                for (jname, val) in joint_vals {
                    let _ = session.execute("joint.drive", &json!({ "joint": jname, "value": val }));
                }
            }
            let req = json!({ "skip_within": skip_param, "budget_s": budget_s });
            let rep = session.execute("inspect.interference", &req).map_err(|e| format!("inspect.interference: {e}"))?;
            pairs_candidate_total += rep["pairs_candidate"].as_u64().unwrap_or(0);
            pairs_cleared_total += rep["pairs_cleared"].as_u64().unwrap_or(0);
            // A pair the check could not settle (a failed boolean, the budget run out) leaves the
            // robot unproven: say which pair, in which pose, and why.
            for pair in rep["unchecked"].as_array().into_iter().flatten() {
                let mut entry = pair.clone();
                if let Some(o) = entry.as_object_mut() {
                    o.insert("pose".into(), json!(pose_label));
                } else {
                    entry = json!({ "pose": pose_label, "pair": pair });
                }
                unchecked.push(entry);
            }
            total_ms += rep["ms"].as_f64().unwrap_or(0.0);

            for hit in rep["interferences"].as_array().into_iter().flatten() {
                let vol = hit["volume_mm3"].as_f64().unwrap_or(0.0);
                if vol < min_volume {
                    continue;
                }
                let a = hit["a"].as_str().unwrap_or("?");
                let b = hit["b"].as_str().unwrap_or("?");
                let link_a = link_for_body(a, &body_to_link, &occ_to_link);
                let link_b = link_for_body(b, &body_to_link, &occ_to_link);
                total_overlap += vol;
                worst_overlap = worst_overlap.max(vol);
                collisions.push(json!({
                    "pose": pose_label,
                    "link_a": link_a,
                    "body_a": a,
                    "link_b": link_b,
                    "body_b": b,
                    "volume_mm3": vol,
                    "center": hit["center"],
                }));
            }
        }

        // Sort worst collisions first so engineers see the biggest clash at the top.
        collisions.sort_by(|x, y| {
            let vx = x["volume_mm3"].as_f64().unwrap_or(0.0);
            let vy = y["volume_mm3"].as_f64().unwrap_or(0.0);
            vy.total_cmp(&vx)
        });

        let bounds_json = bounds.map(|(lo, hi)| {
            json!({
                "min": lo,
                "max": hi,
                "size": [hi[0] - lo[0], hi[1] - lo[1], hi[2] - lo[2]],
            })
        });

        Ok(json!({
            "clear": collisions.is_empty() && unchecked.is_empty(),
            "collision_count": collisions.len(),
            "total_overlap_mm3": total_overlap,
            "worst_overlap_mm3": worst_overlap,
            "unchecked_count": unchecked.len(),
            "unchecked": unchecked,
            "poses_checked": poses.len(),
            "pairs_candidate": pairs_candidate_total,
            "pairs_cleared": pairs_cleared_total,
            "elapsed_ms": total_ms,
            "min_volume_mm3": min_volume,
            "include_internal": include_internal,
            "bounds_mm": bounds_json,
            "collisions": collisions,
            "servo_margin": servo_margin,
        }))
    })();

    session.doc = saved_doc;
    session.undo = saved_undo;
    session.redo = saved_redo;
    audit_result
}
