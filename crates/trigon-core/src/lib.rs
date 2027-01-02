//! Trigon's engine for the native app (SwiftUI on iPadOS and macOS): one design open, commands
//! run on it, and the scene as flat arrays a Metal viewport copies into its buffers. The app
//! keeps its own UI, camera, navigation and picking; this crate is everything below them. The C
//! API is in [`ffi`]; the Swift side wraps it in an actor, off the main thread.

use serde_json::{Value, json};
use solidcraft_engine::Session;
#[allow(unused_imports)]
use solidcraft_engine::geom::prelude::*;

pub mod document;
pub mod ffi;
pub mod robot_cad;
pub mod robots;
pub mod urdf;

/// The open design and its looks.
#[derive(Default)]
pub struct Core {
    session: Session,
    studio: Option<trigon_studio::Studio>,
    path: Option<String>,
    /// Counts changes to the looks (materials, lighting), which the design's revision does not.
    looks_revision: u64,
    /// The last stress study's results, for the design as it was then.
    sim: Option<SimResults>,
    /// What the viewport shows of them: `stress`, `displacement`, `pressure`, or nothing.
    sim_field: Option<String>,
    /// The last modal study's mode shapes (each one's movement at every scene vertex), for
    /// showing another mode without solving again.
    mode_shapes: Vec<Vec<f32>>,
    /// The same modes' movement vectors at every scene vertex (x, y, z each).
    mode_vectors: Vec<Vec<f32>>,
    /// The mode shown, while a modal study's results are.
    shown_mode: Option<usize>,
    /// How far (0 to 1) a clip's frame has the parts towards the design's exploded view, for
    /// `render`; 0, assembled.
    clip_explode: f64,
    /// The last wind-tunnel run's results.
    flow: Option<FlowResults>,
    /// While a motion study is posed: the design as it was, and how far back undo went and
    /// what redo held, for `trigon.motion_rest`.
    motion_rest: Option<MotionRest>,
    /// While a live sketch drag is in progress: the design and undo stack before the first
    /// `trigon.sketch_drag` frame, folded into one undo step on `trigon.sketch_drag_end`.
    sketch_drag_rest: Option<MotionRest>,
    /// Undo steps commands have recorded, for `trigon.history`.
    undo_steps: u64,
    /// The curvature map's radius, mm, while it is shown.
    curvature: Option<f64>,
    /// Pictures decoded for the viewport, so a refresh does not decode them again.
    pictures: std::sync::Mutex<PictureCache>,
}

/// Decoded pictures by their file's bytes and orientation: the pixels as the viewport takes
/// them (turned upright, at most 2048 a side).
#[derive(Default)]
struct PictureCache {
    decoded: std::collections::HashMap<PictureKey, std::sync::Arc<image::RgbaImage>>,
    /// How many decodes there have been (for the test that a picture is decoded once).
    decodes: usize,
}

impl PictureCache {
    /// `bytes` (a PNG or JPEG) turned by `orientation`, decoded now or before; None when it
    /// is not a picture. Its key comes back too, for [`PictureCache::keep`].
    fn get(&mut self, bytes: &[u8], orientation: u8) -> Option<(PictureKey, std::sync::Arc<image::RgbaImage>)> {
        use std::hash::{Hash, Hasher};
        const MAX_SIDE: u32 = 2048;
        let mut h = std::collections::hash_map::DefaultHasher::new();
        bytes.hash(&mut h);
        let key = (h.finish(), bytes.len(), orientation);
        if let Some(found) = self.decoded.get(&key) {
            return Some((key, found.clone()));
        }
        let mut picture = match image::guess_format(bytes) {
            Ok(image::ImageFormat::Png | image::ImageFormat::Jpeg) => image::load_from_memory(bytes).ok()?,
            _ => return None,
        };
        self.decodes += 1;
        solidcraft_engine::render::image_orientation::turn(&mut picture, orientation);
        if picture.width() > MAX_SIDE || picture.height() > MAX_SIDE {
            picture = picture.thumbnail(MAX_SIDE, MAX_SIDE);
        }
        let rgba = std::sync::Arc::new(picture.to_rgba8());
        self.decoded.insert(key, rgba.clone());
        Some((key, rgba))
    }

    /// Forgets the pictures the design no longer shows.
    fn keep(&mut self, used: &std::collections::HashSet<PictureKey>) {
        self.decoded.retain(|k, _| used.contains(k));
    }
}

/// A picture's file, as its bytes' hash and length, and its orientation.
type PictureKey = (u64, usize, u8);

/// The design before a motion study was posed.
struct MotionRest {
    before: solidcraft_engine::Snapshot,
    /// The whole undo list: a pose's joint drives push steps, and with undo full the engine
    /// drops its oldest ones to make room, which a depth alone cannot bring back.
    undo: Vec<solidcraft_engine::Snapshot>,
    redo: Vec<solidcraft_engine::Snapshot>,
}

/// Where an undo step's design is held: two steps are the same step when they hold the same one.
fn doc_addr(s: &solidcraft_engine::Snapshot) -> usize {
    std::sync::Arc::as_ptr(&s.doc) as *const () as usize
}

/// The top of an undo or redo stack, as [`doc_addr`].
fn top_of(stack: &[solidcraft_engine::Snapshot]) -> Option<usize> {
    stack.last().map(doc_addr)
}

struct CustomEnvEntry {
    studio: trigon_studio::CustomEnvironment,
    env: std::sync::Arc<trigon_render::env::Environment>,
}

fn custom_envs() -> &'static std::sync::Mutex<Vec<(String, CustomEnvEntry)>> {
    static CACHE: std::sync::OnceLock<std::sync::Mutex<Vec<(String, CustomEnvEntry)>>> = std::sync::OnceLock::new();
    CACHE.get_or_init(|| std::sync::Mutex::new(Vec::new()))
}

fn register_custom_env(studio: trigon_studio::CustomEnvironment, env: std::sync::Arc<trigon_render::env::Environment>) -> String {
    let id = studio.id();
    if let Ok(mut guard) = custom_envs().lock() {
        guard.retain(|(k, _)| k != &id);
        guard.push((id.clone(), CustomEnvEntry { studio, env }));
        if guard.len() > 16 {
            guard.remove(0);
        }
    }
    id
}

fn lookup_custom_env(id: &str) -> Option<std::sync::Arc<trigon_render::env::Environment>> {
    custom_envs().lock().ok()?.iter().find(|(k, _)| k == id).map(|(_, e)| e.env.clone())
}

fn lookup_custom_studio(id: &str) -> Option<trigon_studio::CustomEnvironment> {
    custom_envs().lock().ok()?.iter().find(|(k, _)| k == id).map(|(_, e)| e.studio.clone())
}

fn ensure_custom_registered(custom: &trigon_studio::CustomEnvironment) -> Option<std::sync::Arc<trigon_render::env::Environment>> {
    let id = custom.id();
    if let Some(env) = lookup_custom_env(&id) {
        return Some(env);
    }
    let bytes = custom.decode_bytes().ok()?;
    let env = std::sync::Arc::new(trigon_render::env::Environment::from_hdr_bytes(&bytes).ok()?);
    let _ = register_custom_env(custom.clone(), env.clone());
    Some(env)
}

fn resolve_named_env(name: &str) -> Option<std::sync::Arc<trigon_render::env::Environment>> {
    if let Some(id) = name.strip_prefix("custom:") {
        return lookup_custom_env(id);
    }
    trigon_render::env::Environment::preset(name).map(std::sync::Arc::new)
}

/// Lighting environment `name` (a preset, or `custom:<id>` for a document's imported HDR) as the
/// viewport's studio draws it: width, height and linear RGBA texels, row by row from the top (+Z).
pub fn environment_map(name: &str) -> Option<(u32, u32, Vec<[f32; 4]>)> {
    let env = resolve_named_env(name)?;
    let rgba = env.pixels().iter().map(|&[r, g, b]| [r, g, b, 1.0]).collect();
    Some((env.width(), env.height(), rgba))
}

/// The diffuse light environment `env` gives a surface facing each direction: its irradiance
/// over pi (so an even sky of radiance L gives L), as a 32 × 16 map laid out as the
/// environment's own. Summed over the environment shrunk to 64 × 32, each texel weighted by
/// the cosine to the normal and its solid angle.
pub fn irradiance_of(env: &trigon_render::env::Environment) -> (u32, u32, Vec<[f32; 4]>) {
    use std::f64::consts::PI;
    const SW: u32 = 64;
    const SH: u32 = 32;
    const OW: u32 = 32;
    const OH: u32 = 16;
    let (w, h, pixels) = (env.width(), env.height(), env.pixels());
    let dir = |x: f64, y: f64, w: u32, h: u32| {
        let theta = PI * y / f64::from(h);
        let phi = 2.0 * PI * x / f64::from(w);
        [theta.sin() * phi.cos(), theta.sin() * phi.sin(), theta.cos()]
    };
    // The environment shrunk by averaging, with each texel's direction and solid angle.
    let mut source = Vec::with_capacity((SW * SH) as usize);
    for sy in 0..SH {
        for sx in 0..SW {
            let (x0, x1) = (sx * w / SW, ((sx + 1) * w / SW).max(sx * w / SW + 1));
            let (y0, y1) = (sy * h / SH, ((sy + 1) * h / SH).max(sy * h / SH + 1));
            let mut sum = [0.0f64; 3];
            for y in y0..y1.min(h) {
                for x in x0..x1.min(w) {
                    let p = pixels[(y * w + x) as usize];
                    for k in 0..3 {
                        sum[k] += f64::from(p[k]);
                    }
                }
            }
            let n = f64::from((x1.min(w) - x0) * (y1.min(h) - y0)).max(1.0);
            let d = dir(f64::from(sx) + 0.5, f64::from(sy) + 0.5, SW, SH);
            let solid = (2.0 * PI / f64::from(SW)) * (PI / f64::from(SH)) * (PI * (f64::from(sy) + 0.5) / f64::from(SH)).sin();
            source.push((d, [sum[0] / n, sum[1] / n, sum[2] / n], solid));
        }
    }
    let mut out = Vec::with_capacity((OW * OH) as usize);
    for oy in 0..OH {
        for ox in 0..OW {
            let n = dir(f64::from(ox) + 0.5, f64::from(oy) + 0.5, OW, OH);
            let mut e = [0.0f64; 3];
            for (d, l, solid) in &source {
                let c = n[0] * d[0] + n[1] * d[1] + n[2] * d[2];
                if c > 0.0 {
                    for k in 0..3 {
                        e[k] += l[k] * c * solid;
                    }
                }
            }
            out.push([(e[0] / PI) as f32, (e[1] / PI) as f32, (e[2] / PI) as f32, 1.0]);
        }
    }
    (OW, OH, out)
}

/// Environment `name`'s map, or with `irradiance` its diffuse light ([`irradiance_of`]).
pub fn studio_map(name: &str, irradiance: bool) -> Option<(u32, u32, Vec<[f32; 4]>)> {
    if irradiance { resolve_named_env(name).map(|e| irradiance_of(&e)) } else { environment_map(name) }
}

/// Environment `name`'s dominant upper-hemisphere light: unit direction (environment frame, +Z up),
/// concentration in [0, 1] and angular spread in radians.
pub fn studio_key_light(name: &str) -> Option<([f32; 3], f32, f32)> {
    let k = resolve_named_env(name)?.key_light()?;
    Some(([k.direction.x as f32, k.direction.y as f32, k.direction.z as f32], k.concentration, k.spread))
}

/// A study's results carried onto a body's scene vertices.
#[derive(Clone, Debug, Default)]
struct SimResults {
    body: String,
    /// The design's revision the study was for: a later design shows no results.
    revision: u64,
    stress: Vec<f32>,
    displacement: Vec<f32>,
}

/// A wind-tunnel run's surface pressure on each body in it (scene vertices, 0 lowest to 1
/// highest over all of them), for the design as it was then.
#[derive(Clone, Debug, Default)]
struct FlowResults {
    revision: u64,
    pressure: std::collections::HashMap<String, Vec<f32>>,
}

/// One body of the scene, in world millimetres: a triangle mesh with the B-rep face of each
/// triangle, and the B-rep edges as line segments with the edge of each segment.
#[derive(Clone, Debug, Default)]
pub struct SceneBody {
    pub name: String,
    /// x, y, z per vertex.
    pub positions: Vec<f32>,
    /// x, y, z per vertex (unit).
    pub normals: Vec<f32>,
    /// A result per vertex, 0 to 1 of its largest (a stress study's), or empty.
    pub values: Vec<f32>,
    /// While a mode of a natural-frequency study is shown: each vertex's movement in it (x, y,
    /// z, the largest 1), for the viewport to swing the body; else empty.
    pub motion: Vec<f32>,
    /// Three per triangle, counter-clockwise seen from outside.
    pub indices: Vec<u32>,
    /// The B-rep face index of each triangle.
    pub tri_face: Vec<u32>,
    /// Two points (six floats) per segment.
    pub edge_points: Vec<f32>,
    /// The B-rep edge index of each segment.
    pub edge_ids: Vec<u32>,
    /// Display colour, linear RGB: the body's material's, else its own colour, else grey.
    pub color: [f32; 3],
    /// The material's metalness (0 plastic, 1 metal) and roughness (0 mirror, 1 matte).
    pub metallic: f32,
    pub roughness: f32,
    /// Index of refraction (1.5 plastic, 1.52 glass), transmission (0 opaque, 1 clear glass),
    /// clearcoat strength and roughness, and linear emitted light.
    pub ior: f32,
    pub transmission: f32,
    pub clearcoat: f32,
    pub clearcoat_roughness: f32,
    pub emission: [f32; 3],
    /// Procedural texture kind (0 none, 1 brushed, 2 noise, 3 wood, 4 stone, 5 fabric, 6 leather)
    /// and its four shader parameters, matching `trigon_render::scene::Texture::gpu()`.
    pub tex_kind: u32,
    pub tex: [f32; 4],
}

/// A picture placed in the design: a canvas, or a decal on a face.
#[derive(Clone, Debug, Default)]
pub struct SceneImage {
    pub id: u64,
    /// The picture's bottom-left, bottom-right, top-right and top-left corners in the world.
    pub corners: [[f32; 3]; 4],
    pub opacity: f32,
    /// Its size in pixels, and its pixels: RGBA, rows from the top.
    pub size: [u32; 2],
    pub rgba: Vec<u8>,
    /// A decal's part its face shows, as triangles of image coordinates [s, t] (0 to 1 from the
    /// bottom-left corner, along the bottom and up the left edge); empty: the whole picture.
    pub cover: Vec<[[f32; 2]; 3]>,
    /// On a face itself, as part of the body's look.
    pub decal: bool,
}

/// The design as it is drawn now.
#[derive(Clone, Debug, Default)]
pub struct Scene {
    /// Changes whenever the design does.
    pub revision: u64,
    pub bodies: Vec<SceneBody>,
    /// The scene's box; empty (min > max) with no bodies.
    pub min: [f32; 3],
    pub max: [f32; 3],
}

impl Core {
    /// The model placed in the world, or the model as it is when it can't be placed (the
    /// engine says why on its own; every reader here shows what there is).
    fn world(&self) -> std::sync::Arc<solidcraft_engine::doc::ModelState> {
        self.session.world_state().unwrap_or_else(|_| self.session.model.state())
    }

    /// Opens a design (`.solidcraft`), a Trigon document (`.trigon`) or anything the engine
    /// imports (STEP, meshes), with the model the file keeps when it is still the design's.
    pub fn open(&mut self, path: &str) -> Result<Value, String> {
        self.open_at(path, Some(path))
    }

    /// SwiftUI supplies snapshot bytes separately from the design's real location.
    fn open_at(&mut self, path: &str, location: Option<&str>) -> Result<Value, String> {
        document::register();
        let bytes = solidcraft_engine::io::vfs::read(path, solidcraft_engine::io::MAX_DESIGN_BYTES).map_err(|e| format!("{path}: {e}"))?;
        let (session, studio) = if trigon_studio::Document::is_trigon(&bytes) {
            let doc = trigon_studio::Document::from_bytes(&bytes).map_err(|e| format!("{path}: {e}"))?;
            (opened(doc.design, location)?, Some(doc.studio))
        } else if solidcraft_engine::io::is_design_container(&bytes) {
            (opened(bytes, location)?, None)
        } else {
            let mut s = Session::default();
            s.execute("doc.open", &json!({ "path": path })).map_err(|e| format!("{path}: {e}"))?;
            (s, None)
        };
        self.session = session;
        self.session.path = location.map(str::to_owned);
        if let Some(custom) = studio.as_ref().and_then(|s| s.scene()).and_then(|sc| sc.lighting.custom.as_ref()) {
            let _ = ensure_custom_registered(custom);
        }
        self.studio = studio;
        self.motion_rest = None;
        self.path = location.map(str::to_owned);
        Ok(json!({ "path": path, "features": self.session.doc.features.len(), "bodies": self.world().bodies.len() }))
    }

    /// Saves to `path`: a Trigon document (with its looks) for `.trigon`, else a design. While a
    /// motion study is posed, the design is saved as it rests.
    pub fn save(&mut self, path: &str) -> Result<Value, String> {
        self.save_at(path, Some(path))
    }

    fn save_at(&mut self, path: &str, location: Option<&str>) -> Result<Value, String> {
        let posed = self.motion_rest.as_ref().map(|r| std::mem::replace(&mut self.session.doc, r.before.doc.clone()));
        let saved = self.save_as_is(path, location);
        if let Some(doc) = posed {
            self.session.doc = doc;
        }
        saved
    }

    fn save_as_is(&mut self, path: &str, location: Option<&str>) -> Result<Value, String> {
        if path.ends_with(".trigon") {
            // The design as the engine saves it: its document with what the session shows and
            // hides (visibility lives on the session, not in `doc`).
            // A design holding pictures (decals, canvases) or other binary data goes in as a
            // container, which keeps them; any other stays the plain design it always was.
            let design = self.session.design_at(location);
            let design = if design.binary_data().is_empty() {
                solidcraft_engine::io::write_design(&design)
            } else {
                solidcraft_engine::io::write_design_container(&design)
            }
            .map_err(|e| e.to_string())?;
            let doc = trigon_studio::Document { design, studio: self.studio.clone().unwrap_or_default() };
            let bytes = doc.to_bytes().map_err(|e| e.to_string())?;
            std::fs::write(path, bytes).map_err(|e| format!("{path}: {e}"))?;
            self.session.path = location.map(str::to_owned);
        } else {
            self.session.execute("file.save_as", &json!({ "path": path })).map_err(|e| e.to_string())?;
        }
        self.path = location.map(str::to_owned);
        Ok(json!({ "path": path }))
    }

    /// Runs one engine command with JSON parameters, as the toolbar, scripts and agents do.
    pub fn execute(&mut self, command: &str, params: &Value) -> Result<Value, String> {
        if command.starts_with("component.") {
            document::register();
        }
        // While a pose is shown, a command that changes the design or its history (an edit,
        // undo, redo) is for the design at rest: rest first and run it there, or rest would
        // later put back the design from before the pose and drop it. Queries run on the pose.
        if self.sketch_drag_rest.is_some()
            && !matches!(command, "trigon.sketch_drag" | "trigon.sketch_drag_end" | "trigon.sketch_drag_cancel" | "trigon.history")
        {
            let _ = self.sketch_drag_end(&json!({}));
        }
        if self.motion_rest.is_some() && !matches!(command, "trigon.motion_pose" | "trigon.robot_pose" | "trigon.motion_rest" | "trigon.preview") {
            let state = |s: &Session| (std::sync::Arc::as_ptr(&s.doc), top_of(&s.undo), top_of(&s.redo), s.undo.len(), s.redo.len());
            let before = state(&self.session);
            let result = self.run(command, params);
            if state(&self.session) == before {
                return result;
            }
            self.motion_rest();
        }
        // A step was recorded when the top of the undo stack is new (its depth stops growing
        // once the engine's limit is reached, so the depth alone cannot say).
        let (depth, before) = (self.session.undo.len(), top_of(&self.session.undo));
        let result = self.run(command, params);
        if self.session.undo.len() >= depth && top_of(&self.session.undo) != before {
            self.undo_steps += 1;
        }
        result
    }

    fn run(&mut self, command: &str, params: &Value) -> Result<Value, String> {
        match command {
            // Trigon's own commands, built on the engine's.
            "trigon.sketch_on_face" => self.sketch_on_face(params),
            "trigon.sketch_drag" => self.sketch_drag(params),
            "trigon.sketch_drag_end" => self.sketch_drag_end(params),
            "trigon.sketch_drag_cancel" => Ok(self.sketch_drag_cancel()),
            "trigon.decal" => self.decal(params),
            "trigon.delete_component" => self.delete_component(params),
            "trigon.config_set" => self.config_set(params),
            "trigon.import_urdf" => self.import_urdf(params),
            "trigon.robot_build" => self.robot_build(params),
            "trigon.robot_inspect" => robots::inspect_robot(&mut self.session),
            "trigon.robot_reach" => robots::reach_robot(&mut self.session, params),
            "trigon.robot_run" => self.robot_run(params),
            "trigon.robot_pose" => self.robot_pose(params),
            "trigon.robot_audit" => robots::audit_robot(&mut self.session, params),
            "trigon.convert_mesh" => self.convert_mesh(params),
            "trigon.motion_pose" => self.motion_pose(params),
            "trigon.motion_rest" => Ok(self.motion_rest()),
            "trigon.preview" => self.preview(params),
            "trigon.construction" => Ok(self.construction()),
            "trigon.units" => self.units(params),
            "trigon.modes" => self.modes(params),
            "trigon.show_mode" => self.show_mode(params),
            "trigon.heat" => self.heat(params),
            "trigon.buckling" => self.buckling(params),
            "trigon.clip_pose" => {
                let amount = params["explode"].as_f64().filter(|a| a.is_finite()).ok_or("a clip pose needs `explode`: 0 to 1")?;
                self.clip_explode = amount.clamp(0.0, 1.0);
                Ok(json!({ "explode": self.clip_explode }))
            }
            "trigon.explode" => self.explode(params),
            "trigon.wind_tunnel" => self.wind_tunnel(params),
            "trigon.curvature_map" => self.curvature_map(params),
            // How deep undo and redo go, and how many undo steps commands have recorded: the app
            // adds an undo step only for a command that made one.
            // Each step's name too, latest first (at most 20 each), for the app to list.
            "trigon.history" => {
                let labels =
                    |stack: &[solidcraft_engine::Snapshot]| -> Vec<String> { stack.iter().rev().take(20).map(|s| s.label.clone()).collect() };
                Ok(json!({ "undo": self.session.undo.len(), "redo": self.session.redo.len(), "steps": self.undo_steps,
                           "undo_labels": labels(&self.session.undo), "redo_labels": labels(&self.session.redo) }))
            }
            _ => self.session.execute(command, params).map_err(|e| e.to_string()),
        }
    }

    /// An exploded view, `{scale?}`: the occurrences pushed apart from the assembly's middle by
    /// `scale` × their offset (one undo step: the design keeps the view), and shown so until
    /// `explode.show` with `none`.
    fn explode(&mut self, p: &Value) -> Result<Value, String> {
        let mut create = json!({});
        if let Some(scale) = p.get("scale") {
            create["scale"] = scale.clone();
        }
        let view = self.session.execute("explode.create", &create).map_err(|e| e.to_string())?;
        self.session.execute("explode.show", &json!({ "view": view["view"] })).map_err(|e| e.to_string())?;
        Ok(view)
    }

    /// A motion study at one step, `{study, step}`, for the Animation workspace's preview and
    /// clip: the joints take the study's values there and no undo step is left. The design as
    /// it was before the first pose comes back with `trigon.motion_rest`.
    fn motion_pose(&mut self, p: &Value) -> Result<Value, String> {
        self.begin_pose();
        let study = p.get("study").cloned().ok_or("a pose needs `study`")?;
        let step = p.get("step").cloned().ok_or("a pose needs `step`")?;
        let result = self.session.execute("motion.play", &json!({ "study": study, "step": step, "quiet": true }));
        self.settle_pose();
        result.map_err(|e| e.to_string())
    }

    /// The units the design is shown in, `{units}`; with `units` (mm, cm, m or in), set first.
    /// Trigon's own (saved in the `.trigon` file): the design stays in millimetres.
    fn units(&mut self, p: &Value) -> Result<Value, String> {
        if let Some(u) = p.get("units") {
            let u = u.as_str().filter(|u| trigon_studio::UNITS.contains(u)).ok_or(format!("no unit {u}: it is mm, cm, m or in"))?;
            let mut studio = self.studio.clone().unwrap_or_default();
            studio.units = (u != "mm").then(|| u.to_owned());
            self.studio = Some(studio);
        }
        let units = self.studio.as_ref().and_then(|s| s.units.clone()).unwrap_or_else(|| "mm".into());
        Ok(json!({ "units": units }))
    }

    /// The construction geometry, to draw: `[{name, kind: plane, origin, x, y} | {name, kind:
    /// axis, origin, dir} | {name, kind: point, at}]`, in the world, each with `visible` (not
    /// hidden by its eye, its folder or its component's placement).
    fn construction(&self) -> Value {
        let v = |p: cad_values::Vec3| [p.x, p.y, p.z];
        let list: Vec<Value> = self
            .world()
            .construct
            .iter()
            .map(|c| {
                let mut item = match &c.geom {
                    solidcraft_engine::doc::construct::ConstructGeom::Plane(p) => {
                        json!({ "name": c.name, "kind": "plane", "origin": v(p.origin), "x": v(p.x), "y": v(p.y) })
                    }
                    solidcraft_engine::doc::construct::ConstructGeom::Axis { origin, dir } => {
                        json!({ "name": c.name, "kind": "axis", "origin": v(*origin), "dir": v(*dir) })
                    }
                    solidcraft_engine::doc::construct::ConstructGeom::Point(p) => json!({ "name": c.name, "kind": "point", "at": v(*p) }),
                };
                item["visible"] = json!(self.session.construction_visible(&c.name));
                item
            })
            .collect();
        json!(list)
    }

    /// A dialog's result shown before OK, `{command, params}`: the command run on the design at
    /// rest, kept on show with no undo step (as a pose is), in place of any earlier preview.
    /// `trigon.motion_rest` takes it away; running the command for real rests first, so it is
    /// one undo step on the design as it was. A preview that fails leaves the design at rest.
    fn preview(&mut self, p: &Value) -> Result<Value, String> {
        let command = p.get("command").and_then(Value::as_str).ok_or("a preview needs `command`")?.to_owned();
        if matches!(command.as_str(), "trigon.preview" | "trigon.motion_pose" | "trigon.robot_pose" | "trigon.motion_rest") {
            return Err(format!("`{command}` cannot be previewed"));
        }
        let params = p.get("params").cloned().unwrap_or_else(|| json!({}));
        self.motion_rest();
        self.begin_pose();
        let result = self.run(&command, &params);
        if result.is_err() {
            self.motion_rest();
        } else {
            self.settle_pose();
        }
        result
    }

    /// Remembers the design at rest before the first pose.
    fn begin_pose(&mut self) {
        if self.motion_rest.is_none() {
            let redo = std::mem::take(&mut self.session.redo);
            let s = &self.session;
            let before = solidcraft_engine::Snapshot::of(s, "Motion");
            self.motion_rest = Some(MotionRest { before, undo: s.undo.clone(), redo });
        }
    }

    /// After a pose: undo as it was at rest (the steps the joint drives pushed taken off, and
    /// any the engine dropped to make room put back), redo empty until rest.
    fn settle_pose(&mut self) {
        let Some(rest) = &self.motion_rest else { return };
        let undo = &self.session.undo;
        // The joint drives only push steps or drop the oldest: the list is intact when its first
        // and last steps at rest are still where they were.
        let n = rest.undo.len();
        let kept =
            n == 0 || (undo.len() >= n && doc_addr(&undo[0]) == doc_addr(&rest.undo[0]) && doc_addr(&undo[n - 1]) == doc_addr(&rest.undo[n - 1]));
        if kept {
            self.session.undo.truncate(rest.undo.len());
        } else {
            self.session.undo = rest.undo.clone();
        }
        self.session.redo.clear();
    }

    /// Folds the undo steps pushed since the stack's top was `before` into the first of them, so
    /// a command built of several engine commands is undone in one step. By the top rather than
    /// the depth: with undo full the depth stays the same while steps are pushed.
    fn fold_since(&mut self, before: Option<usize>) {
        if let Some(start) = self.first_since(before) {
            self.session.undo.truncate(start + 1);
        }
    }

    /// Where the steps pushed since the stack's top was `before` start; None when that top is
    /// gone (nothing to fold).
    fn first_since(&self, before: Option<usize>) -> Option<usize> {
        match before {
            None => Some(0),
            Some(top) => self.session.undo.iter().rposition(|u| doc_addr(u) == top).map(|i| i + 1),
        }
    }

    /// Runs `f`, a command made of several engine commands, as one: one undo step when it
    /// works; when it fails, each step it made is undone and undo and redo are as they were.
    fn as_one_step(&mut self, f: impl FnOnce(&mut Self) -> Result<Value, String>) -> Result<Value, String> {
        let (undo, redo) = (self.session.undo.clone(), self.session.redo.clone());
        let before = top_of(&undo);
        let result = f(self);
        if result.is_ok() {
            self.fold_since(before);
            return result;
        }
        let made = self.first_since(before).map_or(self.session.undo.len(), |start| self.session.undo.len() - start);
        for _ in 0..made {
            if self.session.execute("edit.undo", &json!({})).is_err() {
                break;
            }
        }
        self.session.undo = undo;
        self.session.redo = redo;
        result
    }

    /// Puts the design back as it was before the first `trigon.motion_pose`, its undo and redo
    /// too; nothing to do when nothing is posed.
    fn motion_rest(&mut self) -> Value {
        let Some(rest) = self.motion_rest.take() else { return json!({ "rested": false }) };
        self.session.doc = rest.before.doc;
        self.session.active_sketch = rest.before.active_sketch;
        self.session.pending_moves = rest.before.pending_moves;
        self.session.undo = rest.undo;
        self.session.redo = rest.redo;
        self.session.refresh();
        json!({ "rested": true })
    }

    /// One live frame of dragging a sketch point or curve, `{entity, from: [x, y], to: [x, y],
    /// with?: [id...]}`: solves the sketch in place without rebuilding downstream 3D features and
    /// without pushing intermediate undo steps. Returns `{at, reached, retry, sketch}` so the
    /// viewport can redraw immediately in one call.
    fn sketch_drag(&mut self, p: &Value) -> Result<Value, String> {
        if self.sketch_drag_rest.is_none() {
            let redo = std::mem::take(&mut self.session.redo);
            let before = solidcraft_engine::Snapshot::of(&self.session, "Drag Sketch Geometry");
            self.sketch_drag_rest = Some(MotionRest { before, undo: self.session.undo.clone(), redo });
        }
        let mut live_params = p.as_object().cloned().unwrap_or_default();
        live_params.insert("live".into(), Value::Bool(true));
        let reply = self.session.execute("sketch.drag", &Value::Object(live_params)).map_err(|e| e.to_string())?;
        if let Some(rest) = &self.sketch_drag_rest {
            let undo = &self.session.undo;
            let n = rest.undo.len();
            let kept =
                n == 0 || (undo.len() >= n && doc_addr(&undo[0]) == doc_addr(&rest.undo[0]) && doc_addr(&undo[n - 1]) == doc_addr(&rest.undo[n - 1]));
            if kept {
                self.session.undo.truncate(n);
            } else {
                self.session.undo = rest.undo.clone();
            }
            self.session.redo.clear();
        }
        Ok(json!({
            "at": reply["at"],
            "reached": reply["reached"],
            "retry": reply["retry"],
            "sketch": self.sketch(),
        }))
    }

    /// Finishes a live sketch drag: optionally adds a snapped `constraint`, evaluates the model
    /// once, and collapses the entire drag gesture into a single undo step (zero steps if nothing
    /// moved).
    fn sketch_drag_end(&mut self, p: &Value) -> Result<Value, String> {
        let rest = self.sketch_drag_rest.take();
        let reply = if self.session.live_drag_open() || p.get("constraint").is_some_and(|c| !c.is_null()) {
            self.session.execute("sketch.drag_end", p).map_err(|e| e.to_string())?
        } else {
            json!({ "constraint": Value::Null })
        };
        let moved = if let Some(rest) = rest {
            let changed = *self.session.doc != *rest.before.doc;
            self.session.undo = rest.undo;
            if changed {
                self.session.undo.push(rest.before);
                self.session.redo.clear();
            } else {
                self.session.redo = rest.redo;
            }
            changed
        } else {
            false
        };
        Ok(json!({
            "moved": moved,
            "constraint": reply["constraint"],
            "sketch": self.sketch(),
        }))
    }

    /// Aborts a live sketch drag (e.g. a second finger dropped down to zoom mid-drag), restoring
    /// the sketch and undo/redo stacks to their exact pre-drag state.
    fn sketch_drag_cancel(&mut self) -> Value {
        let Some(rest) = self.sketch_drag_rest.take() else {
            return json!({ "cancelled": false, "sketch": self.sketch() });
        };
        self.session.doc = rest.before.doc;
        self.session.active_sketch = rest.before.active_sketch;
        self.session.pending_moves = rest.before.pending_moves;
        if self.session.live_drag_open() {
            let _ = self.session.execute("sketch.drag_end", &json!({}));
        }
        self.session.undo = rest.undo;
        self.session.redo = rest.redo;
        self.session.refresh();
        json!({ "cancelled": true, "sketch": self.sketch() })
    }

    /// New Sketch on a face, `{face: [x, y, z]}` (a point on it): a flat face is the sketch's
    /// plane; a curved one is sketched on the plane tangent to it at that point (a construction
    /// plane the sketch follows).
    fn sketch_on_face(&mut self, p: &Value) -> Result<Value, String> {
        let face = p.get("face").ok_or("a sketch on a face needs `face`: a point on it")?;
        let flat = self.session.execute("sketch.create", &json!({ "plane": { "face": face } }));
        if flat.is_ok() {
            return flat.map_err(|e| e.to_string());
        }
        // A tap reads back a hair off the face: on the face under it, it may be flat after all.
        if let Some(on) = self.on_nearest_face(face) {
            let flat = self.session.execute("sketch.create", &json!({ "plane": { "face": on } }));
            if flat.is_ok() {
                return flat.map_err(|e| e.to_string());
            }
        }
        let face = face.clone();
        self.as_one_step(|core| {
            let plane = core.session.execute("construct.plane.tangent", &json!({ "face": { "face": face } })).map_err(|e| e.to_string())?;
            let name = plane["name"].as_str().ok_or("the tangent plane has no name")?.to_owned();
            core.session.execute("sketch.create", &json!({ "plane": name })).map_err(|e| e.to_string())
        })
    }

    /// `point` ([x, y, z]) put on the plane of the body triangle it is nearest, within half a
    /// millimetre and inside the triangle seen along its normal: a tap read back from the GPU's
    /// depth, put on the face it was on. None when no triangle is that near.
    fn on_nearest_face(&self, point: &Value) -> Option<[f64; 3]> {
        let at: Vec<f64> = point.as_array()?.iter().filter_map(Value::as_f64).collect();
        let [x, y, z] = at[..] else { return None };
        let q = cad_values::Vec3::new(x, y, z);
        let mut best: Option<(f64, cad_values::Vec3)> = None;
        for body in &self.world().bodies {
            let mesh = body.mesh();
            for t in &mesh.triangles {
                let [a, b, c] = t.map(|v| mesh.positions[v as usize]);
                let n = (b - a).cross(c - a);
                let area = n.len();
                if area <= 0.0 {
                    continue;
                }
                let n = n * (1.0 / area);
                let d = (q - a).dot(n);
                let on = q - n * d;
                // Inside: on the inner side of each edge.
                let inside = [(a, b), (b, c), (c, a)].iter().all(|&(e0, e1)| (e1 - e0).cross(on - e0).dot(n) >= -1e-9);
                if inside && d.abs() <= 0.5 && best.is_none_or(|(bd, _)| d.abs() < bd) {
                    best = Some((d.abs(), on));
                }
            }
        }
        best.map(|(_, p)| [p.x, p.y, p.z])
    }

    /// Delete from the Browser, `{component: id}`: the component and its bodies, as one undo
    /// step. The engine's `component.delete` takes the component's own features, the transfer
    /// that put its bodies in it among them, so its bodies fall back into the parent; they are
    /// then removed too, as deleting a component in the Browser means.
    fn delete_component(&mut self, p: &Value) -> Result<Value, String> {
        let id = p.get("component").and_then(Value::as_u64).ok_or("delete needs `component`: its id")?;
        let list = self.session.execute("component.list", &json!({})).map_err(|e| e.to_string())?;
        let bodies: Vec<Value> = list["components"]
            .as_array()
            .and_then(|c| c.iter().find(|c| c["id"].as_u64() == Some(id)))
            .and_then(|c| c["bodies"].as_array().cloned())
            .unwrap_or_default();
        let (before, redo) = (top_of(&self.session.undo), self.session.redo.clone());
        let deleted = self.session.execute("component.delete", &json!({ "component": id })).map_err(|e| e.to_string())?;
        if !bodies.is_empty() {
            if let Err(e) = self.session.execute("solid.remove", &json!({ "bodies": bodies })) {
                // Leave nothing half done: the component comes back as it was, redo too.
                let _ = self.session.execute("edit.undo", &json!({}));
                self.session.redo = redo;
                return Err(e.to_string());
            }
            // One step: undo goes back to before the component was deleted.
            self.fold_since(before);
        }
        Ok(json!({ "deleted": deleted, "bodies": bodies }))
    }

    /// A configuration's cells, `{row, values}`, as `config.row` sets them; when the row is the
    /// active one the design takes them at once (the engine's `config.row` only records them).
    /// One undo step.
    fn config_set(&mut self, p: &Value) -> Result<Value, String> {
        let row = p.get("row").and_then(Value::as_str).ok_or("`row`: the configuration's name")?;
        let values = p.get("values").cloned().ok_or("`values`: the cells to set")?;
        let active = self.session.execute("config.table", &json!({ "reply": "short" })).map_err(|e| e.to_string())?;
        let is_active = active["active"].as_str() == Some(row);
        let (before, redo) = (top_of(&self.session.undo), self.session.redo.clone());
        let set = self.session.execute("config.row", &json!({ "name": row, "values": values })).map_err(|e| e.to_string())?;
        if !is_active {
            return Ok(set);
        }
        let applied = self.session.execute("config.activate", &json!({ "row": row }));
        self.fold_since(before);
        if applied.is_err() && top_of(&self.session.undo) != before {
            // The row is not kept with values the design cannot take.
            let _ = self.session.execute("edit.undo", &json!({}));
            self.session.redo = redo;
        }
        applied.map_err(|e| e.to_string())
    }

    /// Runs a robot-building or URDF-importing operation with `self.studio` synced (bumping
    /// `looks_revision` whenever materials/assignments changed) and folded into one undo step
    /// unless `clear: true` resets the document.
    fn with_robot_studio(
        &mut self,
        p: &Value,
        f: impl FnOnce(&mut Session, &mut trigon_studio::Studio, &Value) -> Result<Value, String>,
    ) -> Result<Value, String> {
        let clear = p.get("clear").and_then(Value::as_bool).unwrap_or(false);
        let run_inner = |core: &mut Core| -> Result<Value, String> {
            let had_studio = core.studio.is_some();
            let mut studio = core.studio.take().unwrap_or_default();
            let before_mats = studio.materials.len();
            let before_assigns = studio.assignments.len();
            let res = f(&mut core.session, &mut studio, p);
            let changed = studio.materials.len() != before_mats || studio.assignments.len() != before_assigns || clear;
            if had_studio || changed {
                core.studio = Some(studio);
                if changed {
                    core.looks_revision += 1;
                }
            }
            res
        };
        if clear { run_inner(self) } else { self.as_one_step(run_inner) }
    }

    /// A URDF robot in, `{path}` or `{xml, base_dir?}` (see [`urdf`] & [`robots`]): each link a
    /// component of its visual geometry (including multiple meshes, scales & RGBA colours), placed
    /// by the joints' frames, each joint a Trigon joint with limits and dynamics; root grounded
    /// by default.
    fn import_urdf(&mut self, p: &Value) -> Result<Value, String> {
        self.with_robot_studio(p, robots::import_urdf)
    }

    /// Build a robot from a starter preset (`{preset: "so-101" | "microduck"}`) or a custom
    /// declarative specification (`{name, links, joints}`).
    fn robot_build(&mut self, p: &Value) -> Result<Value, String> {
        self.with_robot_studio(p, robots::build_robot)
    }

    /// The robot run as a dynamic simulation (passive gravity drop, named motion preset, or
    /// custom drives/forces), returning frames, impacts, energy and torque/power summaries.
    fn robot_run(&mut self, p: &Value) -> Result<Value, String> {
        robots::simulate_robot(&mut self.session, p)
    }

    /// Shows the robot at `{values: {joint: value}}` (a frame of `trigon.robot_run`), as a
    /// motion study's pose is shown: no undo step, and `trigon.motion_rest` puts the design back.
    fn robot_pose(&mut self, p: &Value) -> Result<Value, String> {
        let values = p.get("values").and_then(Value::as_object).ok_or("a pose needs `values`: each joint's")?.clone();
        self.begin_pose();
        let mut result = Ok(json!({ "posed": values.len() }));
        for (joint, value) in &values {
            if let Err(e) = self.session.execute("joint.drive", &json!({ "joint": joint, "value": value })) {
                result = Err(e.to_string());
                break;
            }
        }
        self.settle_pose();
        result
    }

    #[cfg(test)]
    fn urdf_mesh(dir: &std::path::Path, file: &str) -> Option<std::path::PathBuf> {
        robots::resolve_urdf_mesh(dir, file)
    }

    /// Decal on a tapped face, `{path, face: [x, y, z], body, index, width?}`: the picture
    /// centred where the face was tapped. The point a tap reads back from the GPU's depth lies
    /// a little off the face, which the engine refuses, so it is first put on the face's plane.
    fn decal(&mut self, p: &Value) -> Result<Value, String> {
        let path = p.get("path").and_then(Value::as_str).ok_or("a decal needs `path`: the picture")?;
        let body = p.get("body").and_then(Value::as_str).ok_or("a decal needs the tapped face's `body`")?;
        let index = p.get("index").and_then(Value::as_u64).ok_or("a decal needs the tapped face's `index`")?;
        let at: Vec<f64> = p.get("face").and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_f64).collect();
        let [x, y, z] = at[..] else { return Err("`face` is the tapped point, [x, y, z]".into()) };
        let world = self.world();
        let solid = world.bodies.iter().find(|b| b.name == body).ok_or_else(|| format!("no body {body}"))?;
        let mesh = solid.mesh();
        let triangle = mesh
            .triangles
            .iter()
            .zip(&mesh.tri_face)
            .find(|(_, f)| u64::from(**f) == index)
            .map(|(t, _)| t.map(|v| mesh.positions[v as usize]))
            .ok_or_else(|| format!("{body} has no face {index}"))?;
        let [a, b, c] = triangle;
        let n = (b - a).cross(c - a);
        let length = n.len();
        if length <= 0.0 {
            return Err("the tapped face has no area".into());
        }
        let n = n * (1.0 / length);
        let q = cad_values::Vec3::new(x, y, z);
        let on = q - n * (q - a).dot(n);
        let mut params = json!({ "path": path, "face": { "face": [on.x, on.y, on.z], "body": body, "index": index } });
        if let Some(width) = p.get("width") {
            params["width"] = width.clone();
        }
        self.session.execute("canvas.decal", &params).map_err(|e| e.to_string())
    }

    /// The pictures placed in the design, as the viewport draws them: each visible canvas with
    /// any opacity, where its component's first occurrence puts it, decoded and turned upright.
    /// A decal (a picture on a face itself) covers only what its face shows of it; one its face
    /// no longer reaches is left out.
    pub fn images(&self) -> Vec<SceneImage> {
        let mut cache = self.pictures.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let mut used = std::collections::HashSet::new();
        let doc = &self.session.doc;
        let state = self.world();
        let (vals, _) = doc.param_values();
        let mut out = Vec::new();
        for c in &doc.canvases {
            if !c.visible || c.opacity <= 0.0 || doc.canvas_rolled_back(c) {
                continue;
            }
            let Ok(corners) = doc.canvas_corners(&vals, c, &state) else { continue };
            let decal = c.on_face();
            let cover = if decal { doc.canvas_face_cover(&vals, c, &state) } else { None };
            if cover.as_ref().is_some_and(Vec::is_empty) {
                continue;
            }
            let Some((key, rgba)) = cache.get(c.bytes(), c.orientation) else { continue };
            used.insert(key);
            out.push(SceneImage {
                id: c.id,
                corners: corners.map(|p| [p.x as f32, p.y as f32, p.z as f32]),
                opacity: c.opacity.clamp(0.0, 1.0) as f32,
                size: [rgba.width(), rgba.height()],
                rgba: rgba.as_raw().clone(),
                cover: cover.unwrap_or_default().into_iter().map(|t| t.map(|p| p.map(|x| x as f32))).collect(),
                decal,
            });
        }
        cache.keep(&used);
        out
    }

    /// Changes whenever the design does (render-only changes too).
    pub fn revision(&self) -> u64 {
        self.session.revision
    }

    /// The history: each feature in order with its type, whether it is suppressed, rolled back
    /// (after the marker) or failed, and its error or warning.
    pub fn timeline(&self) -> Value {
        let doc = &self.session.doc;
        let active = doc.marker.unwrap_or(doc.features.len());
        let features: Vec<Value> = doc
            .features
            .iter()
            .enumerate()
            .map(|(i, f)| {
                let result = self.session.model.results.iter().find(|r| r.id == f.id);
                json!({
                    "id": f.id,
                    "name": f.name,
                    "kind": f.kind.base_name(),
                    "suppressed": f.suppressed,
                    "rolled_back": i >= active,
                    // Whether a sketch is drawn (the Browser's eye); other features are.
                    "visible": f.kind.base_name() != "Sketch" || solidcraft_engine::view::sketch_shown(&self.session, f.id),
                    "error": result.and_then(|r| r.error.clone()),
                    "warning": result.and_then(|r| r.warning.clone()),
                })
            })
            .collect();
        json!({ "features": features, "marker": active })
    }

    /// Every body of the design, shown or hidden, for the Browser: `{"bodies": [{name, visible}]}`.
    pub fn bodies(&self) -> Value {
        let world = self.world();
        // Each body's occurrence (the innermost on its path), for joints: none outside one.
        let doc = &self.session.doc;
        let occurrence: std::collections::HashMap<String, String> = doc
            .body_frames(&self.session.model.state())
            .into_iter()
            .filter_map(|(name, _, path, _)| {
                let id = path.last()?;
                doc.occurrences.iter().find(|o| o.id == *id).map(|o| (name, o.name.clone()))
            })
            .collect();
        let bodies: Vec<Value> = world
            .bodies
            .iter()
            .filter(|b| !self.session.body_removed_later(&b.name))
            .map(|b| json!({ "name": b.name, "visible": self.session.body_visible(&b.name), "occurrence": occurrence.get(&b.name) }))
            .collect();
        json!({ "bodies": bodies })
    }

    /// Rebuilds a mesh body as editable faces (`mesh.convert`): its component, as an inserted
    /// mesh has one, is made active for the conversion and the design's again after. `{body,
    /// tolerance?}`.
    fn convert_mesh(&mut self, p: &Value) -> Result<Value, String> {
        let body = p["body"].as_str().ok_or("Convert Mesh needs `body`")?;
        let component = self
            .session
            .doc
            .body_frames(&self.session.model.state())
            .into_iter()
            .find(|(name, ..)| name == body)
            .map_or(0, |(_, component, ..)| component);
        let mut convert = json!({ "body": body });
        if let Some(t) = p.get("tolerance") {
            convert["tolerance"] = t.clone();
        }
        if component != 0 {
            self.session.execute("component.activate", &json!({ "component": component })).map_err(|e| e.to_string())?;
        }
        let result = self.session.execute("mesh.convert", &convert).map_err(|e| e.to_string());
        if component != 0 {
            self.session.execute("component.activate", &json!({ "component": 0 })).map_err(|e| e.to_string())?;
        }
        result
    }

    /// The Render workspace's state: the material library, each body's material and each face's
    /// that has its own (`face_assignments`: [{body, face, material}]), the scene
    /// (lighting preset, intensity, turn, exposure, background) and the lighting presets.
    pub fn looks(&self) -> Value {
        let materials: Vec<Value> = trigon_studio::material::library()
            .iter()
            .map(|m| {
                let (tex_kind, tex) = m.texture.as_ref().map(trigon_render::scene::Texture::from).unwrap_or_default().gpu();
                json!({ "id": m.id, "name": m.name, "color": m.base_color, "metallic": m.metallic,
                        "roughness": m.roughness, "ior": m.ior, "transmission": m.transmission,
                        "emission": m.emission, "clearcoat": m.clearcoat,
                        "clearcoat_roughness": m.clearcoat_roughness,
                        "tex_kind": tex_kind, "tex": tex,
                        "category": trigon_studio::material::category_of(&m.id) })
            })
            .collect();
        let studio = self.studio.clone().unwrap_or_default();
        let mut assignments = serde_json::Map::new();
        let mut faces = Vec::new();
        for a in &studio.assignments {
            match &a.target {
                trigon_studio::Target::Body { body } => {
                    assignments.insert(body.clone(), json!(a.material));
                }
                trigon_studio::Target::Face { body, face } => faces.push(json!({ "body": body, "face": face, "material": a.material })),
            }
        }
        let scene = studio.scene().cloned().unwrap_or_default();
        let custom_environment = scene.lighting.custom.as_ref().map(|c| {
            let _ = ensure_custom_registered(c);
            json!({ "name": c.name, "id": c.id() })
        });
        json!({
            "materials": materials,
            "assignments": assignments,
            "face_assignments": faces,
            "scene": {
                "preset": scene.lighting.preset, "intensity": scene.lighting.intensity,
                "rotation_deg": scene.lighting.rotation_deg, "exposure_ev": scene.exposure_ev,
                "custom_environment": custom_environment,
                "background": scene.background,
                "ground_shadow": scene.ground_shadow,
                "animation": scene.animation,
                "camera": scene.camera.as_ref().map(|c| {
                    let cam = trigon_render::camera::engine(c);
                    let (_, up, _) = cam.basis();
                    let (eye, t) = (cam.eye(), cam.target);
                    json!({ "eye": [eye.x, eye.y, eye.z], "target": [t.x, t.y, t.z], "up": [up.x, up.y, up.z], "fov": cam.fov })
                }),
                "depth_of_field": scene.depth_of_field,
            },
            "presets": trigon_render::env::Environment::PRESETS,
        })
    }

    /// A body, or one of its faces when `face` is given.
    fn look_target(body: &str, face: &Value) -> Result<trigon_studio::Target, String> {
        Ok(match face {
            Value::Null => trigon_studio::Target::Body { body: body.to_owned() },
            f => trigon_studio::Target::Face {
                body: body.to_owned(),
                face: f.as_u64().and_then(|n| u32::try_from(n).ok()).ok_or("a face is its index in the body")?,
            },
        })
    }

    /// Changes the looks: `{"assign": {body, face?, material}}` (a library material's id, on
    /// the body or one of its faces), `{"unassign": body | {body, face}}`, or `{"scene": {preset?, intensity?, rotation_deg?, exposure_ev?, ground_shadow?,
    /// background?}}`. Checked before anything changes.
    pub fn set_look(&mut self, change: &Value) -> Result<Value, String> {
        let mut studio = self.studio.clone().unwrap_or_default();
        if let Some(a) = change.get("assign") {
            let body = a["body"].as_str().ok_or("assign needs `body`")?;
            let id = a["material"].as_str().ok_or("assign needs `material`")?;
            let mut material = trigon_studio::material::library().into_iter().find(|m| m.id == id).ok_or_else(|| format!("no material `{id}`"))?;
            // In a colour of its own: the library's material with that colour, its own material
            // in the document (named by the colour), so two colours of one paint stay two.
            if let Some(c) = a.get("color").filter(|c| !c.is_null()) {
                let rgb: Vec<f32> = c.as_array().into_iter().flatten().filter_map(Value::as_f64).map(|v| v as f32).collect();
                let [r, g, b] = rgb[..] else { return Err("`color` is [r, g, b], each 0 to 1".into()) };
                if ![r, g, b].iter().all(|v| v.is_finite() && (0.0..=1.0).contains(v)) {
                    return Err("`color` is [r, g, b], each 0 to 1".into());
                }
                let hex = [r, g, b].iter().map(|v| format!("{:02x}", (v * 255.0).round() as u8)).collect::<String>();
                material.base_color = [r, g, b];
                material.id = format!("{}-{hex}", material.id);
                material.name = format!("{} #{hex}", material.name);
            }
            let id = studio.adopt(&material);
            studio.assign(Self::look_target(body, &a["face"])?, &id);
        } else if let Some(u) = change.get("unassign") {
            let target = match u {
                Value::String(body) => trigon_studio::Target::Body { body: body.clone() },
                _ => Self::look_target(u["body"].as_str().ok_or("unassign needs a body")?, &u["face"])?,
            };
            studio.unassign(&target);
        } else if let Some(sc) = change.get("scene") {
            let scene = studio.scene_mut();
            if let Some(p) = sc.get("preset").and_then(Value::as_str) {
                if trigon_render::env::Environment::preset(p).is_none() {
                    return Err(format!("no lighting preset `{p}`"));
                }
                scene.lighting.preset = p.to_owned();
                scene.lighting.custom = None;
            }
            if let Some(ce) = sc.get("custom_environment") {
                if ce.is_null() {
                    scene.lighting.custom = None;
                } else if let Some(path) = ce.get("path").and_then(Value::as_str) {
                    let meta = std::fs::metadata(path).map_err(|e| format!("could not read HDR file: {e}"))?;
                    if meta.len() > trigon_render::hdr::MAX_IMPORT_BYTES as u64 {
                        return Err("HDR file exceeds the 64 MiB limit".into());
                    }
                    let raw = std::fs::read(path).map_err(|e| format!("could not read HDR file: {e}"))?;
                    let (env, normalized) = trigon_render::hdr::import_hdr_bytes(&raw).map_err(|e| e.to_string())?;
                    let fallback = std::path::Path::new(path).file_stem().and_then(|s| s.to_str()).filter(|s| !s.is_empty()).unwrap_or("Custom HDR");
                    let name = ce.get("name").and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty()).unwrap_or(fallback);
                    let custom = trigon_studio::CustomEnvironment::from_hdr_bytes(name, &normalized).map_err(|e| e.to_string())?;
                    let _ = register_custom_env(custom.clone(), std::sync::Arc::new(env));
                    scene.lighting.custom = Some(custom);
                } else if let Some(id) = ce.get("id").and_then(Value::as_str) {
                    let found = scene
                        .lighting
                        .custom
                        .as_ref()
                        .filter(|c| c.id() == id)
                        .cloned()
                        .or_else(|| lookup_custom_studio(id))
                        .ok_or_else(|| format!("custom environment `{id}` is no longer cached"))?;
                    let _ = ensure_custom_registered(&found);
                    scene.lighting.custom = Some(found);
                } else {
                    return Err("custom_environment needs `path`, `id`, or null".into());
                }
            }
            if let Some(v) = sc.get("intensity").and_then(Value::as_f64) {
                scene.lighting.intensity = v as f32;
            }
            if let Some(v) = sc.get("rotation_deg").and_then(Value::as_f64) {
                scene.lighting.rotation_deg = v as f32;
            }
            if let Some(v) = sc.get("exposure_ev").and_then(Value::as_f64) {
                scene.exposure_ev = v as f32;
            }
            if let Some(on) = sc.get("ground_shadow").and_then(Value::as_bool) {
                scene.ground_shadow = on;
            }
            if let Some(b) = sc.get("background") {
                scene.background = serde_json::from_value(b.clone()).map_err(|e| format!("background: {e}"))?;
            }
            // The render camera: {eye, target, up, fov} as the viewport has it, or null for the
            // view at render time.
            if let Some(c) = sc.get("camera") {
                scene.camera = if c.is_null() {
                    None
                } else {
                    let v = |k: &str| -> Result<[f64; 3], String> {
                        serde_json::from_value(c[k].clone()).map_err(|_| format!("a render camera needs `{k}` as [x, y, z]"))
                    };
                    let fov = c["fov"].as_f64().ok_or("a render camera needs `fov`, radians")?;
                    let view = ViewCamera { eye: v("eye")?, target: v("target")?, up: v("up")?, fov };
                    Some(trigon_render::camera::saved(&view.to_engine()))
                };
            }
            // The lens: {f_stop, focus_mm?}, or null for everything sharp.
            if let Some(d) = sc.get("depth_of_field") {
                scene.depth_of_field =
                    if d.is_null() { None } else { Some(serde_json::from_value(d.clone()).map_err(|e| format!("depth of field: {e}"))?) };
            }
            // The scene's clip: {name?, frames, fps, turn_degrees, explode?, ease?}, or null for none.
            if let Some(a) = sc.get("animation") {
                scene.animation = if a.is_null() {
                    None
                } else {
                    let mut clip = serde_json::to_value(trigon_studio::Animation::turntable()).map_err(|e| e.to_string())?;
                    if let (Some(m), Some(given)) = (clip.as_object_mut(), a.as_object()) {
                        for (k, v) in given {
                            m.insert(k.clone(), v.clone());
                        }
                    }
                    Some(serde_json::from_value(clip).map_err(|e| format!("animation: {e}"))?)
                };
            }
        } else {
            return Err("a look change is `assign`, `unassign` or `scene`".into());
        }
        studio.check().map_err(|e| e.to_string())?;
        self.studio = Some(studio);
        self.looks_revision += 1;
        Ok(self.looks())
    }

    /// The finished sketches that are shown (the Browser's eye), to draw in the viewport: each
    /// one's curves as world polylines, `{"sketches": [{name, polylines: [[[x, y, z]...]]}]}`.
    /// The sketch being edited is not listed: [`Core::sketch`] has it.
    pub fn shown_sketches(&self) -> Value {
        let world = self.world();
        let sketches: Vec<Value> = world
            .sketches
            .iter()
            .filter(|ss| self.session.active_sketch != Some(ss.feature) && solidcraft_engine::view::sketch_shown(&self.session, ss.feature))
            .map(|ss| {
                let polylines: Vec<Vec<[f64; 3]>> = (0..ss.sketch.curves.len())
                    .map(|i| {
                        ss.sketch
                            .polyline(i)
                            .into_iter()
                            .map(|p| {
                                let q = ss.plane.to_world(p);
                                [q.x, q.y, q.z]
                            })
                            .collect()
                    })
                    .collect();
                // Each polyline's curve id, for picking a sweep's path.
                let ids: Vec<&str> = ss.sketch.curves.iter().map(|c| c.id.as_str()).collect();
                json!({ "name": ss.name, "polylines": polylines, "ids": ids })
            })
            .collect();
        json!({ "sketches": sketches })
    }

    /// The sketch being edited, for drawing on: its plane (origin and axes, world mm) and its
    /// solved curves and points in world millimetres, with how many closed profiles it has.
    /// `{"active": false}` when no sketch is being edited.
    pub fn sketch(&self) -> Value {
        let Some(id) = self.session.active_sketch else { return json!({ "active": false }) };
        let world = if self.session.live_drag_open() { self.session.model.state() } else { self.world() };
        let Some(ss) = world.sketches.iter().find(|s| s.feature == id) else { return json!({ "active": false }) };
        let w = |p: cad_values::Vec2| {
            let q = ss.plane.to_world(p);
            [q.x, q.y, q.z]
        };
        let v = |q: cad_values::Vec3| [q.x, q.y, q.z];
        let curves: Vec<Value> = ss
            .sketch
            .curves
            .iter()
            .enumerate()
            .map(|(i, c)| {
                use solidcraft_engine::sketch::CurveKind;
                let kind = match c.kind {
                    CurveKind::Line { .. } => "line",
                    CurveKind::Circle { .. } => "circle",
                    CurveKind::Arc { .. } => "arc",
                    CurveKind::Ellipse { .. } => "ellipse",
                    CurveKind::Spline { .. } => "spline",
                    #[allow(unreachable_patterns)]
                    _ => "curve",
                };
                json!({
                    "id": c.id,
                    // What the curve is, for the constraints it can take.
                    "kind": kind,
                    "construction": c.construction || c.centerline,
                    // Projected from the model (a face's edges): reference only, drawn dimmer.
                    "reference": c.link.is_some(),
                    // Held entirely by constraints and dimensions (else it can still move).
                    "determined": ss.report.curve_determined.get(i).copied().unwrap_or(false),
                    "points": ss.sketch.polyline(i).into_iter().map(w).collect::<Vec<_>>(),
                })
            })
            .collect();
        let points: Vec<Value> = ss
            .sketch
            .points
            .iter()
            .enumerate()
            .map(|(i, p)| {
                json!({
                    "id": p.id,
                    "at": w(p.pos),
                    "local": [p.pos.x, p.pos.y],
                    "determined": ss.report.point_determined.get(i).copied().unwrap_or(false),
                })
            })
            .collect();
        // Its 3D curves (wires): drawn ones and those taken from the model, as polylines in the
        // component's frame, which is the world's for the design's own sketches.
        let wires: Vec<Value> = ss
            .sketch
            .wires
            .iter()
            .map(|wire| json!({ "id": wire.id, "reference": wire.link.is_some(), "points": wire.pts.iter().map(|p| v(*p)).collect::<Vec<_>>() }))
            .collect();
        // Its constraints and dimensions, to draw on it: each one's kind, where to mark it (the
        // middle of each curve it holds, or the point; between two points for a distance) and a
        // dimension's value (mm, or degrees for an angle).
        let curve_mid = |c: usize| -> Option<[f64; 3]> {
            let line = ss.sketch.polyline(c);
            if line.is_empty() {
                return None;
            }
            let (a, b) = (line[(line.len() - 1) / 2], line[line.len() / 2]);
            Some(w(cad_values::Vec2::new((a.x + b.x) / 2.0, (a.y + b.y) / 2.0)))
        };
        let point = |p: usize| ss.sketch.points.get(p).map(|q| w(q.pos));
        let between = |a: Option<[f64; 3]>, b: Option<[f64; 3]>| -> Option<[f64; 3]> {
            let (a, b) = (a?, b?);
            Some([(a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0, (a[2] + b[2]) / 2.0])
        };
        let constraints: Vec<Value> = ss
            .sketch
            .constraints
            .iter()
            .filter_map(|c| {
                use solidcraft_engine::sketch::ConstraintKind as K;
                let (kind, anchors, value): (&str, Vec<Option<[f64; 3]>>, Option<f64>) = match &c.kind {
                    K::Horizontal { l } => ("horizontal", vec![curve_mid(*l)], None),
                    K::Vertical { l } => ("vertical", vec![curve_mid(*l)], None),
                    K::HorizontalPoints { p, q } => ("horizontal", vec![between(point(*p), point(*q))], None),
                    K::VerticalPoints { p, q } => ("vertical", vec![between(point(*p), point(*q))], None),
                    K::Parallel { a, b } => ("parallel", vec![curve_mid(*a), curve_mid(*b)], None),
                    K::Perpendicular { a, b } => ("perpendicular", vec![curve_mid(*a), curve_mid(*b)], None),
                    K::Collinear { a, b } => ("collinear", vec![curve_mid(*a), curve_mid(*b)], None),
                    K::Tangent { a, b } => ("tangent", vec![curve_mid(*a), curve_mid(*b)], None),
                    K::Equal { a, b } => ("equal", vec![curve_mid(*a), curve_mid(*b)], None),
                    K::Concentric { a, b } => ("concentric", vec![curve_mid(*a), curve_mid(*b)], None),
                    K::Midpoint { p, .. } => ("midpoint", vec![point(*p)], None),
                    K::Symmetric { p, q, .. } => ("symmetric", vec![point(*p), point(*q)], None),
                    K::Fix { p } => ("fix", vec![point(*p)], None),
                    K::Distance { p, q, value } | K::DistanceX { p, q, value } | K::DistanceY { p, q, value } => {
                        ("distance", vec![between(point(*p), point(*q))], Some(*value))
                    }
                    K::PointLineDistance { p, l, value } => ("distance", vec![between(point(*p), curve_mid(*l))], Some(*value)),
                    K::Length { l, value } => ("distance", vec![curve_mid(*l)], Some(*value)),
                    K::Radius { c: r, value } => ("radius", vec![curve_mid(*r)], Some(*value)),
                    K::Diameter { c: r, value } => ("diameter", vec![curve_mid(*r)], Some(*value)),
                    K::Angle { a, b, value, .. } => ("angle", vec![between(curve_mid(*a), curve_mid(*b))], Some(value.to_degrees())),
                    _ => return None,
                };
                let anchors: Vec<[f64; 3]> = anchors.into_iter().flatten().collect();
                if anchors.is_empty() {
                    return None;
                }
                // A dimension's parameter: changing it (`parameters.change`) changes the dimension.
                Some(json!({ "id": c.id, "kind": kind, "anchors": anchors, "value": value, "driven": c.driven, "param": c.param }))
            })
            .collect();
        json!({
            "active": true,
            "id": id,
            "name": ss.name,
            "constraints": constraints,
            // The freedoms left (0: fully constrained), as the solver shows them.
            "dof": ss.report.shown_dof(),
            "plane": { "origin": v(ss.plane.origin), "x": v(ss.plane.x), "y": v(ss.plane.y) },
            "curves": curves,
            "points": points,
            "wires": wires,
            "three_d": ss.sketch.view.three_d,
            "profiles": ss.profiles.len(),
        })
    }

    /// A sketch's closed profiles (finished or being edited), to pick what to extrude: each
    /// one's outline and holes in the world, a point inside it in the sketch's own coordinates
    /// (what `solid.extrude`'s `profiles: [{point}]` takes) and its area.
    pub fn profiles(&self, sketch: &str) -> Value {
        let world = self.world();
        let Some(ss) = world.sketches.iter().find(|s| s.name == sketch) else { return json!([]) };
        let ring = |l: &cad_values::Loop2| {
            l.polyline(1e-3)
                .into_iter()
                .map(|p| {
                    let q = ss.plane.to_world(p);
                    [q.x, q.y, q.z]
                })
                .collect::<Vec<_>>()
        };
        let list: Vec<Value> = ss
            .profiles
            .iter()
            .map(|pr| {
                let inside = pr.region.interior_point();
                json!({
                    "outline": ring(&pr.region.outer),
                    "holes": pr.region.holes.iter().map(ring).collect::<Vec<_>>(),
                    "point": [inside.x, inside.y],
                    "area": pr.area,
                    // The sketch's plane: Revolve's sketch axes, and where the profile lies.
                    "plane": { "origin": [ss.plane.origin.x, ss.plane.origin.y, ss.plane.origin.z],
                               "x": [ss.plane.x.x, ss.plane.x.y, ss.plane.x.z], "y": [ss.plane.y.x, ss.plane.y.y, ss.plane.y.z] },
                })
            })
            .collect();
        json!(list)
    }

    /// What a render sees: the design as shown, or (with a clip's `explode` above 0) its parts
    /// that far from assembled towards the design's latest exploded view, which then shows
    /// assembled again.
    pub fn render_scene(&mut self) -> Result<solidcraft_engine::render::ProductScene, String> {
        let extract = |core: &Core| solidcraft_engine::product_scene::extract(&core.session).map_err(|e| e.to_string());
        if self.clip_explode <= 0.0 {
            return extract(self);
        }
        let views = self.session.execute("explode.list", &json!({})).map_err(|e| e.to_string())?;
        let Some(view) = views["views"].as_array().and_then(|v| v.last()).map(|v| v["id"].clone()) else {
            return extract(self);
        };
        self.session.execute("explode.show", &json!({ "view": "none" })).map_err(|e| e.to_string())?;
        let assembled = extract(self)?;
        self.session.execute("explode.show", &json!({ "view": view })).map_err(|e| e.to_string())?;
        let exploded = extract(self);
        self.session.execute("explode.show", &json!({ "view": "none" })).map_err(|e| e.to_string())?;
        let offsets = trigon_render::explode::explode_offsets(&assembled, &exploded?);
        Ok(trigon_render::explode::posed(&assembled, &offsets, self.clip_explode))
    }

    /// Renders what `camera` sees with Trigon's path tracer (the document's materials and
    /// lighting) to the PNG `out`, and says how long it took.
    pub fn render(&mut self, out: &str, width: u32, height: u32, samples: u32, camera: ViewCamera) -> Result<Value, String> {
        use solidcraft_engine::render::job::{CpuHost, ImageRequest, JobId, JobOptions, Phase};
        let started = std::time::Instant::now();
        self.session.execute("render.scene", &json!({})).map_err(|e| e.to_string())?;
        let scene = self.render_scene()?;
        // Trigon's tracer on a host of its own: SolidCraft's executors never stand in for it.
        let looks: trigon_render::executor::Looks = std::sync::Arc::new(std::sync::RwLock::new(self.studio.clone()));
        // Decals are part of the look; reference canvases are a modelling aid and stay out.
        let decals = self
            .images()
            .into_iter()
            .filter(|i| i.decal)
            .map(|i| trigon_render::scene::Decal {
                corners: i.corners.map(|c| c.map(f64::from)),
                size: i.size,
                rgba: std::sync::Arc::new(i.rgba),
                opacity: i.opacity,
                cover: i.cover,
            })
            .collect();
        let tracer = trigon_render::executor::PathTraceExecutor::headless().with_looks(looks).with_decals(decals);
        let host = CpuHost::with_executor(std::sync::Arc::new(tracer)).map_err(|e| e.to_string())?;
        let request = ImageRequest {
            studio_weights: None,
            environment: None,
            textures: None,
            integrator: Default::default(),
            raytrace: None,
            camera: camera.to_engine(),
            width,
            height,
            background: trigon_render::gpu::Settings::default().background,
            transparent_background: false,
        };
        let options = JobOptions { samples, max_depth: 8, ..Default::default() };
        let job = host.submit_with_options(JobId { session: 1, serial: 1, generation: 1 }, 1, scene, request, options).map_err(|e| e.to_string())?;
        let status = job.wait_timeout(std::time::Duration::from_secs(600)).map_err(|e| e.to_string())?;
        if status.progress.phase != Phase::Completed {
            return Err(status.error.map_or_else(|| "render cancelled".into(), |e| e.to_string()));
        }
        let frame = job.frame().map_err(|e| e.to_string())?.ok_or("the render left no image")?;
        std::fs::write(out, frame.png()).map_err(|e| format!("{out}: {e}"))?;
        let mut exported = json!({ "path": out, "width": width, "height": height });
        exported["render_ms"] = json!((started.elapsed().as_secs_f64() * 1e3).round());
        Ok(exported)
    }

    /// Starts a progressive path-tracing session for the viewport at `width` × `height` from
    /// `camera`, snapshotting the current geometry, materials, decals and studio scene.
    pub fn start_live_trace(&mut self, width: u32, height: u32, camera: ViewCamera) -> Result<LiveTrace, String> {
        self.session.execute("render.scene", &json!({})).map_err(|e| e.to_string())?;
        let product = self.render_scene()?;
        let mut flat = trigon_render::scene::flatten_with(&product, self.studio.as_ref(), &|| false).map_err(|e| e.to_string())?;
        if flat.triangles.is_empty() {
            return Err("nothing to trace".into());
        }
        flat.decals = self
            .images()
            .into_iter()
            .filter(|i| i.decal)
            .map(|i| trigon_render::scene::Decal {
                corners: i.corners.map(|c| c.map(f64::from)),
                size: i.size,
                rgba: std::sync::Arc::new(i.rgba),
                opacity: i.opacity,
                cover: i.cover,
            })
            .collect();
        let bvh = trigon_render::bvh::build(&flat.triangles, &|| false).map_err(|e| e.to_string())?;
        let scene = self.studio.as_ref().and_then(|s| s.scene());
        let env = scene
            .and_then(|s| {
                if let Some(custom) = &s.lighting.custom {
                    ensure_custom_registered(custom).map(|arc| (*arc).clone())
                } else {
                    trigon_render::env::Environment::preset(&s.lighting.preset)
                }
            })
            .unwrap_or_else(trigon_render::env::Environment::studio);
        let (intensity, rotation, exposure) = scene.map_or((1.0, 0.0, 0.0), |s| {
            (f64::from(s.lighting.intensity), f64::from(s.lighting.rotation_deg).to_radians(), f64::from(s.exposure_ev))
        });
        let srgb8 = |c: f32| (trigon_render::tonemap::encode_srgb(if c.is_finite() { c } else { 0.0 }) * 255.0).round().clamp(0.0, 255.0) as u8;
        let mut background = trigon_render::gpu::Settings::default().background;
        // Environment and Transparent backgrounds composite straight over the live Metal backdrop
        // via alpha (so the HDR studio backdrop or checkerboard shows cleanly behind the model
        // and its ground shadow).
        let mut transparent = false;
        match scene.map(|s| &s.background) {
            Some(trigon_studio::Background::Color { color }) => background = color.map(srgb8),
            Some(trigon_studio::Background::Transparent | trigon_studio::Background::Environment) => transparent = true,
            None => {}
        }
        let cam = camera.to_engine();
        let settings = trigon_render::gpu::Settings {
            camera: cam,
            width: width.clamp(16, 4096),
            height: height.clamp(16, 4096),
            max_bounces: 8,
            seed: 0,
            exposure_ev: exposure,
            environment_rotation: rotation,
            environment_intensity: intensity,
            background,
            transparent_background: transparent,
            sample_clamp: 0.0,
            next_event: true,
            denoise: false,
            aperture: scene.and_then(|s| s.depth_of_field.as_ref()).map_or(0.0, |d| d.aperture_radius(cam.fov)),
            focus_distance: scene.and_then(|s| s.depth_of_field.as_ref()).map_or(0.0, |d| d.focus_mm),
            ground_shadow: scene.is_none_or(|s| s.ground_shadow),
        };
        let gpu = shared_gpu()?;
        let tracer = trigon_render::gpu::Tracer::new(gpu, &flat, &bvh, &env, settings).map_err(|e| e.to_string())?;
        Ok(LiveTrace { tracer })
    }

    /// An engineering drawing of the visible bodies (front, top, right and isometric views with
    /// hidden lines, dimensions and hole callouts, at the largest standard scale that fits) to
    /// `out`: PDF, SVG or DXF by its extension. Says the sheet and scale used.
    pub fn drawing(&mut self, out: &str) -> Result<Value, String> {
        self.drawing_with(out, &json!({}))
    }

    /// As [`Core::drawing`], with sheet options laid over the defaults: any of `sheet` (A4…A0,
    /// ANSI sizes), `orientation` (Landscape, Portrait), `projection` (FirstAngle, ThirdAngle),
    /// `views`, `scale` ({num, den}), `dimensions`, `hole_diameters`, `drawn_by`, and
    /// `parts_list` (true: the bill of materials on the title block), `section` ({view, offset}:
    /// that view drawn cut, SECTION A-A).
    pub fn drawing_with(&mut self, out: &str, options: &Value) -> Result<Value, String> {
        self.session.execute("render.scene", &json!({})).map_err(|e| e.to_string())?;
        let scene = solidcraft_engine::product_scene::extract(&self.session).map_err(|e| e.to_string())?;
        let (names, meshes): (Vec<String>, Vec<trigon_drawing::Mesh>) = scene
            .meshes
            .iter()
            .map(|m| {
                let positions: Vec<[f64; 3]> = m.mesh.positions.iter().map(|p| [p.x, p.y, p.z]).collect();
                (m.name.clone(), trigon_drawing::Mesh::welded(&positions, &m.mesh.triangles, &m.mesh.tri_face))
            })
            .filter(|(_, m)| !m.triangles.is_empty())
            .unzip();
        if meshes.is_empty() {
            return Err("nothing to draw: the design has no visible bodies".into());
        }
        // Named as the file is (the app writes `<document name>.pdf`); the engine's own name
        // otherwise.
        let name = std::path::Path::new(out)
            .file_stem()
            .map(|n| n.to_string_lossy().into_owned())
            .filter(|n| !n.is_empty())
            .unwrap_or_else(|| self.session.doc.name.clone());
        // Written in the units the design is shown in (its lengths stay in mm).
        let units = self.studio.as_ref().and_then(|s| s.units.clone()).unwrap_or_else(|| "mm".into());
        let units: trigon_drawing::LengthUnit = serde_json::from_value(json!(units)).map_err(|e| format!("drawing units: {e}"))?;
        let base = trigon_drawing::DrawingOptions { title: name.clone(), part_name: name, units, ..Default::default() };
        let mut merged = serde_json::to_value(&base).map_err(|e| e.to_string())?;
        if let (Some(m), Some(given)) = (merged.as_object_mut(), options.as_object()) {
            for (k, v) in given {
                if k == "parts_list" {
                    if v.as_bool() == Some(true) {
                        m.insert(k.clone(), serde_json::to_value(self.parts_list(&names)?).map_err(|e| e.to_string())?);
                    }
                } else if m.contains_key(k) {
                    m.insert(k.clone(), v.clone());
                } else {
                    return Err(format!("no drawing option `{k}`"));
                }
            }
        }
        let mut options: trigon_drawing::DrawingOptions = serde_json::from_value(merged).map_err(|e| format!("drawing options: {e}"))?;
        options.edges.tangent_angle_deg = 12.0;
        let d = trigon_drawing::make_drawing(&meshes, &options).map_err(|e| e.to_string())?;
        let bytes = match out.rsplit('.').next().map(str::to_ascii_lowercase).as_deref() {
            Some("svg") => d.to_svg().into_bytes(),
            Some("dxf") => d.to_dxf().into_bytes(),
            _ => d.to_pdf(),
        };
        std::fs::write(out, bytes).map_err(|e| format!("{out}: {e}"))?;
        Ok(json!({ "path": out, "sheet": d.sheet.name(), "scale": d.scale.to_string() }))
    }

    /// The parts list's rows: the design's bill of materials (every part at any depth, one row
    /// per part number or definition); a design without components lists its visible bodies.
    /// Each row names its bodies among `drawn` (the drawing's bodies, in order) for its balloon.
    fn parts_list(&mut self, drawn: &[String]) -> Result<Vec<trigon_drawing::PartsRow>, String> {
        let bom = self.session.execute("assembly.bom", &json!({})).map_err(|e| e.to_string())?;
        // Each drawn body's component.
        let component: std::collections::HashMap<String, u64> =
            self.session.doc.body_frames(&self.session.model.state()).into_iter().map(|(name, c, ..)| (name, c)).collect();
        let index = |name: &str| drawn.iter().position(|n| n == name);
        let text = |v: &Value| v.as_str().unwrap_or_default().to_string();
        // Without components the engine lists the design itself as its one part: the bodies
        // are the parts then.
        let rows_of_bom = !self.session.doc.occurrences.is_empty();
        let mut rows: Vec<trigon_drawing::PartsRow> = bom["rows"]
            .as_array()
            .filter(|_| rows_of_bom)
            .into_iter()
            .flatten()
            .map(|r| {
                let number = text(&r["part_number"]);
                trigon_drawing::PartsRow {
                    item: String::new(),
                    part: if number.is_empty() { text(&r["definition"]) } else { number },
                    description: text(&r["description"]),
                    quantity: r["count"].as_u64().and_then(|n| u32::try_from(n).ok()).unwrap_or(1),
                    bodies: {
                        let of: Vec<u64> = r["components"].as_array().into_iter().flatten().filter_map(Value::as_u64).collect();
                        drawn.iter().enumerate().filter(|(_, n)| component.get(*n).is_some_and(|c| of.contains(c))).map(|(i, _)| i).collect()
                    },
                }
            })
            .collect();
        if rows.is_empty() {
            let world = self.world();
            rows = world
                .bodies
                .iter()
                .filter(|b| self.session.body_visible(&b.name) && !self.session.body_removed_later(&b.name))
                .map(|b| trigon_drawing::PartsRow {
                    part: b.name.clone(),
                    quantity: 1,
                    bodies: index(&b.name).into_iter().collect(),
                    ..Default::default()
                })
                .collect();
        }
        for (i, r) in rows.iter_mut().enumerate() {
            r.item = (i + 1).to_string();
        }
        Ok(rows)
    }

    /// The visible bodies as flat arrays for the GPU.
    pub fn scene(&self) -> Scene {
        let world = self.world();
        let mut scene =
            Scene { revision: self.revision() + self.looks_revision, bodies: Vec::new(), min: [f32::INFINITY; 3], max: [f32::NEG_INFINITY; 3] };
        for body in world.bodies.iter().filter(|b| self.session.body_visible(&b.name)) {
            let mesh = body.mesh();
            let mut out = SceneBody {
                name: body.name.clone(),
                color: [0.69, 0.73, 0.78],
                roughness: 0.5,
                ior: 1.5,
                clearcoat_roughness: 0.03,
                ..Default::default()
            };
            out.positions.reserve(mesh.positions.len() * 3);
            for p in &mesh.positions {
                let p = [p.x as f32, p.y as f32, p.z as f32];
                for ((lo, hi), v) in scene.min.iter_mut().zip(scene.max.iter_mut()).zip(p) {
                    *lo = lo.min(v);
                    *hi = hi.max(v);
                }
                out.positions.extend(p);
            }
            out.normals.extend(mesh.normals.iter().flat_map(|n| [n.x as f32, n.y as f32, n.z as f32]));
            out.indices.extend(mesh.triangles.iter().flatten());
            out.tri_face.extend(&mesh.tri_face);
            let normals = FaceNormals::of(&mesh);
            for (id, line) in mesh.edges.iter().enumerate() {
                // Seams join pieces of one smooth surface, and tangent joins (a fillet meeting
                // its faces) are no crease: neither is drawn, as a CAD view draws only creases.
                let sharp = mesh.sharp_edges.get(id).copied().unwrap_or(false);
                let smooth =
                    mesh.smooth_edges.get(id).copied().unwrap_or(false) || mesh.edge_faces.get(id).is_some_and(|faces| normals.tangent(faces, line));
                if mesh.seams.get(id).copied().unwrap_or(false) || (smooth && !sharp) {
                    continue;
                }
                for w in line.windows(2) {
                    if let [a, b] = w {
                        out.edge_points.extend([a.x as f32, a.y as f32, a.z as f32, b.x as f32, b.y as f32, b.z as f32]);
                        out.edge_ids.push(u32::try_from(id).unwrap_or(u32::MAX));
                    }
                }
            }
            if let Some(c) = self.session.doc.body_color(body) {
                out.color = c;
            }
            if let Some(m) = self.studio.as_ref().and_then(|s| s.material_for(&body.name, 0)) {
                out.color = m.base_color;
                out.metallic = m.metallic;
                out.roughness = m.roughness;
                out.ior = m.ior;
                out.transmission = m.transmission;
                out.clearcoat = m.clearcoat;
                out.clearcoat_roughness = m.clearcoat_roughness;
                out.emission = m.emission;
                let (tex_kind, tex) = m.texture.as_ref().map(trigon_render::scene::Texture::from).unwrap_or_default().gpu();
                out.tex_kind = tex_kind;
                out.tex = tex;
            }
            let field = self.sim_field.as_deref();
            let shown: Option<&Vec<f32>> = match (field, &self.sim, &self.flow) {
                (Some("pressure"), _, Some(flow)) if flow.revision == self.session.revision => flow.pressure.get(&body.name),
                (Some(f @ ("stress" | "displacement" | "temperature")), Some(sim), _)
                    if sim.body == body.name && sim.revision == self.session.revision =>
                {
                    Some(if f == "displacement" { &sim.displacement } else { &sim.stress })
                }
                _ => None,
            };
            if field == Some("displacement")
                && let (Some(i), Some(sim)) = (self.shown_mode, &self.sim)
                && sim.body == body.name
                && sim.revision == self.session.revision
                && let Some(v) = self.mode_vectors.get(i)
                && v.len() == out.positions.len()
            {
                out.motion = v.clone();
            }
            if let Some(radius) = self.curvature {
                out.values = curvature_values(&out.positions, &out.normals, &out.indices, radius);
            } else if let Some(v) = shown
                && v.len() == out.positions.len() / 3
            {
                // Pressure is on one scale over every body in the tunnel already; a study's
                // numbers go 0 to 1 of their largest.
                let max = if matches!(field, Some("pressure" | "temperature")) {
                    1.0
                } else {
                    v.iter().copied().fold(0.0_f32, f32::max).max(f32::MIN_POSITIVE)
                };
                out.values = v.iter().map(|x| (x / max).clamp(0.0, 1.0)).collect();
            }
            scene.bodies.push(out);
        }
        scene
    }

    /// A visible body's mesh welded as the solvers take it, with the welded vertex of each of
    /// the scene's vertices.
    fn sim_mesh(&self, name: &str) -> Result<(trigon_drawing::Mesh, Vec<u32>), String> {
        let world = self.world();
        let body =
            world.bodies.iter().find(|b| b.name == name && self.session.body_visible(&b.name)).ok_or_else(|| format!("no visible body `{name}`"))?;
        let mesh = body.mesh();
        let positions: Vec<[f64; 3]> = mesh.positions.iter().map(|p| [p.x, p.y, p.z]).collect();
        Ok(trigon_drawing::Mesh::welded_with_map(&positions, &mesh.triangles, &mesh.tri_face))
    }

    /// Natural frequencies of a body held by its fixed faces: `{body, material, fixed: [face],
    /// modes? (6), elements? (4000)}` → `{frequencies_hz, elements, voxel_size}`, lowest
    /// first. The first mode's movement shows on the body; `trigon.show_mode` shows another.
    fn modes(&mut self, p: &Value) -> Result<Value, String> {
        let name = p["body"].as_str().ok_or("a study needs `body`")?;
        let (material_name, material, density) = Self::study_material(&p["material"])?;
        let density = density.or_else(|| p["material"]["density"].as_f64()).ok_or("natural frequencies need the material's density")?;
        let fixed: Vec<u32> = p["fixed"].as_array().into_iter().flatten().filter_map(Value::as_u64).filter_map(|f| u32::try_from(f).ok()).collect();
        if fixed.is_empty() {
            return Err("hold at least one face fixed".into());
        }
        let count = usize::try_from(p["modes"].as_u64().unwrap_or(6)).unwrap_or(6).clamp(1, trigon_sim::MAX_MODES);
        let mut study = trigon_sim::Study::new(material, fixed, vec![]);
        let elements = usize::try_from(p["elements"].as_u64().unwrap_or(4000)).unwrap_or(4000).clamp(200, 100_000);
        study.resolution = trigon_sim::Resolution::TargetElements(elements);
        let (mesh, map) = self.sim_mesh(name)?;
        let sim_mesh = trigon_sim::Mesh { positions: mesh.positions.clone(), triangles: mesh.triangles.clone(), tri_face: mesh.tri_face.clone() };
        let cancel = std::sync::atomic::AtomicBool::new(false);
        let r = trigon_sim::natural_frequencies(&sim_mesh, &study, density, count, &cancel, &mut |_| {}).map_err(|e| e.to_string())?;
        let shapes: Vec<&Vec<[f64; 3]>> = r.modes.iter().map(|m| &m.vertex_shape).collect();
        self.show_shapes(name, &shapes, &map);
        Ok(json!({
            "body": name, "material": material_name,
            "frequencies_hz": r.modes.iter().map(|m| m.frequency_hz).collect::<Vec<_>>(),
            "elements": r.element_count, "voxel_size": r.voxel_size,
        }))
    }

    /// Steady heat conduction through a body: `{body, material (a name, or {conductivity}
    /// W/(m K)), temperatures: [{faces, celsius}], heat: [{faces, watts}], convection?
    /// {coefficient? W/(m² K), emissivity? (0 to 1), air_celsius?, faces? (every face not held)}, elements? (20000)}` →
    /// `{min_temperature, max_temperature, max_at, heat_in, elements}`. The body shows its
    /// temperatures, coolest to hottest.
    fn heat(&mut self, p: &Value) -> Result<Value, String> {
        let name = p["body"].as_str().ok_or("a study needs `body`")?;
        let study = Self::heat_study(&p["material"], p)?;
        let (mesh, map) = self.sim_mesh(name)?;
        let sim_mesh = trigon_sim::Mesh { positions: mesh.positions.clone(), triangles: mesh.triangles.clone(), tri_face: mesh.tri_face.clone() };
        let cancel = std::sync::atomic::AtomicBool::new(false);
        let r = trigon_sim::heat(&sim_mesh, &study, &cancel, &mut |_| {}).map_err(|e| e.to_string())?;
        let conductivity = study.conductivity;
        self.show_heat(name, &r, &map);
        Ok(json!({
            "body": name, "conductivity": conductivity,
            "min_temperature": r.min_temperature, "max_temperature": r.max_temperature, "max_at": r.max_at,
            "heat_in": r.heat_in, "elements": r.element_count, "voxel_size": r.voxel_size,
            "history": r.history,
        }))
    }

    /// A heat study's parameters read (`trigon.heat`'s, the material given apart).
    fn heat_study(material: &Value, p: &Value) -> Result<trigon_sim::ThermalStudy, String> {
        let conductivity = match material {
            Value::Object(m) => m.get("conductivity").and_then(Value::as_f64),
            v => trigon_sim::Material::conductivity(v.as_str().unwrap_or("steel")),
        }
        .filter(|k| *k > 0.0 && k.is_finite())
        .ok_or("the material needs its thermal conductivity (W/m K)")?;
        let faces =
            |v: &Value| -> Vec<u32> { v.as_array().into_iter().flatten().filter_map(Value::as_u64).filter_map(|f| u32::try_from(f).ok()).collect() };
        let temperatures: Vec<trigon_sim::FaceTemperature> = p["temperatures"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|t| Some(trigon_sim::FaceTemperature { faces: faces(&t["faces"]), celsius: t["celsius"].as_f64()? }))
            .collect();
        let heat: Vec<trigon_sim::FaceHeat> = p["heat"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|h| Some(trigon_sim::FaceHeat { faces: faces(&h["faces"]), watts: h["watts"].as_f64()? }))
            .collect();
        let mut study = trigon_sim::ThermalStudy::new(conductivity, temperatures, heat);
        if let Some(c) = p["convection"].as_object() {
            study.convection = Some(trigon_sim::Convection {
                coefficient: c.get("coefficient").and_then(Value::as_f64).unwrap_or(0.0),
                air_celsius: c.get("air_celsius").and_then(Value::as_f64).unwrap_or(20.0),
                faces: faces(c.get("faces").unwrap_or(&Value::Null)),
                emissivity: c.get("emissivity").and_then(Value::as_f64).unwrap_or(0.0),
            });
        }
        // Over time: `transient: {seconds, steps? (50), initial_celsius? (the air's, else 20),
        // density?, specific_heat?}` (the material's own unless given).
        if let Some(tr) = p["transient"].as_object() {
            let named = material.as_str().unwrap_or("steel");
            let number = |k: &str| tr.get(k).and_then(Value::as_f64).or_else(|| material[k].as_f64());
            study.transient = Some(trigon_sim::Transient {
                seconds: tr.get("seconds").and_then(Value::as_f64).ok_or("over time needs `seconds`")?,
                steps: usize::try_from(tr.get("steps").and_then(Value::as_u64).unwrap_or(50)).unwrap_or(50),
                initial_celsius: tr
                    .get("initial_celsius")
                    .and_then(Value::as_f64)
                    .or_else(|| study.convection.as_ref().map(|c| c.air_celsius))
                    .unwrap_or(20.0),
                density: number("density").or_else(|| trigon_sim::Material::density(named)).ok_or("over time needs the material's density")?,
                specific_heat: number("specific_heat")
                    .or_else(|| trigon_sim::Material::specific_heat(named))
                    .ok_or("over time needs the material's specific heat (J/kg K)")?,
            });
        }
        if let Some(n) = p["elements"].as_u64() {
            study.resolution = trigon_sim::Resolution::TargetElements(usize::try_from(n).unwrap_or(20_000).clamp(500, 200_000));
        }
        Ok(study)
    }

    /// Shows a heat study's temperatures on body `name`, coolest to hottest.
    fn show_heat(&mut self, name: &str, r: &trigon_sim::ThermalResults, map: &[u32]) {
        let span = (r.max_temperature - r.min_temperature).max(1e-12);
        let shown: Vec<f32> = map
            .iter()
            .map(|i| ((r.vertex_temperature.get(*i as usize).copied().unwrap_or(r.min_temperature) - r.min_temperature) / span) as f32)
            .collect();
        self.mode_shapes.clear();
        self.mode_vectors.clear();
        self.shown_mode = None;
        self.sim = Some(SimResults { body: name.to_owned(), revision: self.session.revision, stress: shown.clone(), displacement: shown });
        self.sim_field = Some("temperature".into());
        self.looks_revision += 1;
    }

    /// Linear buckling under a stress study's loads (its parameters, as `tc_simulate` takes
    /// them, with `modes`? (3)) → `{factors}`: the loads times each factor buckle the body,
    /// lowest first. The first buckled shape shows on the body (and swings, as a mode does);
    /// `trigon.show_mode` shows another.
    fn buckling(&mut self, p: &Value) -> Result<Value, String> {
        let (name, material_name, _, mut study) = Self::stress_study(p)?;
        if p["elements"].as_u64().is_none() {
            study.resolution = trigon_sim::Resolution::TargetElements(4000);
        }
        let count = usize::try_from(p["modes"].as_u64().unwrap_or(3)).unwrap_or(3).clamp(1, trigon_sim::MAX_MODES);
        let (mesh, map) = self.sim_mesh(name)?;
        let sim_mesh = trigon_sim::Mesh { positions: mesh.positions.clone(), triangles: mesh.triangles.clone(), tri_face: mesh.tri_face.clone() };
        let cancel = std::sync::atomic::AtomicBool::new(false);
        let r = trigon_sim::buckling(&sim_mesh, &study, count, &cancel, &mut |_| {}).map_err(|e| e.to_string())?;
        let shapes: Vec<&Vec<[f64; 3]>> = r.modes.iter().map(|m| &m.vertex_shape).collect();
        self.show_shapes(name, &shapes, &map);
        Ok(json!({
            "body": name, "material": material_name,
            "factors": r.modes.iter().map(|m| m.factor).collect::<Vec<_>>(),
            "elements": r.element_count, "voxel_size": r.voxel_size,
        }))
    }

    /// Keeps mode shapes (natural or buckled) at every scene vertex and shows the first on
    /// body `name`, coloured by how far each place moves, and swinging.
    fn show_shapes(&mut self, name: &str, shapes: &[&Vec<[f64; 3]>], map: &[u32]) {
        self.mode_shapes = shapes
            .iter()
            .map(|s| map.iter().map(|i| s.get(*i as usize).map_or(0.0, |d| (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt()) as f32).collect())
            .collect();
        self.mode_vectors =
            shapes.iter().map(|s| map.iter().flat_map(|i| s.get(*i as usize).copied().unwrap_or([0.0; 3]).map(|v| v as f32)).collect()).collect();
        self.shown_mode = Some(0);
        let first = self.mode_shapes.first().cloned().unwrap_or_default();
        self.sim = Some(SimResults { body: name.to_owned(), revision: self.session.revision, stress: first.clone(), displacement: first });
        self.sim_field = Some("displacement".into());
        self.looks_revision += 1;
    }

    /// Shows mode `{mode}` (0 the lowest) of the last modal study on its body.
    fn show_mode(&mut self, p: &Value) -> Result<Value, String> {
        let i = p["mode"].as_u64().and_then(|i| usize::try_from(i).ok()).ok_or("which `mode`?")?;
        let shape = self.mode_shapes.get(i).cloned().ok_or(format!("no mode {i}: the last study found {}", self.mode_shapes.len()))?;
        let sim = self.sim.as_mut().ok_or("no modal study yet")?;
        sim.stress = shape.clone();
        sim.displacement = shape;
        self.shown_mode = Some(i);
        self.sim_field = Some("displacement".into());
        self.looks_revision += 1;
        Ok(json!({ "mode": i }))
    }

    /// A body's faces for a study (the numbers the viewport picks): each one's area (mm²),
    /// centre and mean outward normal. `{"faces": [{face, area, centre, normal}]}`.
    pub fn sim_faces(&self, name: &str) -> Result<Value, String> {
        let (mesh, _) = self.sim_mesh(name)?;
        let mut by: std::collections::BTreeMap<u32, ([f64; 3], [f64; 3], f64)> = Default::default();
        for (t, face) in mesh.triangles.iter().zip(&mesh.tri_face) {
            let [a, b, c] = t.map(|i| mesh.positions.get(i as usize).copied().unwrap_or_default());
            let (e1, e2) = ([b[0] - a[0], b[1] - a[1], b[2] - a[2]], [c[0] - a[0], c[1] - a[1], c[2] - a[2]]);
            let n = [e1[1] * e2[2] - e1[2] * e2[1], e1[2] * e2[0] - e1[0] * e2[2], e1[0] * e2[1] - e1[1] * e2[0]];
            let area = 0.5 * (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt();
            let e = by.entry(*face).or_default();
            for k in 0..3 {
                e.0[k] += area * (a[k] + b[k] + c[k]) / 3.0;
                e.1[k] += n[k] * 0.5;
            }
            e.2 += area;
        }
        let faces: Vec<Value> = by
            .into_iter()
            .map(|(face, (c, n, area))| {
                let len = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt().max(1e-300);
                json!({ "face": face, "area": area, "centre": c.map(|v| v / area.max(1e-300)), "normal": n.map(|v| v / len) })
            })
            .collect();
        Ok(json!({ "faces": faces }))
    }

    /// Runs a static stress study on one body: `{body, material (steel, aluminium, abs…, or
    /// {youngs_modulus, poisson_ratio, yield_strength?, density?}),
    /// fixed: [faces], loads: [{faces, force: [x, y, z] N} | {faces, pressure: MPa} |
    /// {gravity: [x, y, z] m/s²}, the body's own weight from its material's density],
    /// elements?}`. Answers the numbers (largest stress and displacement, safety factor,
    /// reaction and applied force); the field shows on the body (see [`Core::set_sim_field`]).
    /// A stress study's parameters read: the body's name, the material's name and numbers, and
    /// the study (fixed faces, loads, resolution).
    fn stress_study(p: &Value) -> Result<(&str, String, trigon_sim::Material, trigon_sim::Study), String> {
        let name = p["body"].as_str().ok_or("a study needs `body`")?;
        let (material_name, material, density) = Self::study_material(&p["material"])?;
        let faces =
            |v: &Value| -> Vec<u32> { v.as_array().into_iter().flatten().filter_map(Value::as_u64).filter_map(|f| u32::try_from(f).ok()).collect() };
        let fixed = faces(&p["fixed"]);
        if fixed.is_empty() {
            return Err("hold at least one face fixed".into());
        }
        let mut loads = Vec::new();
        for l in p["loads"].as_array().into_iter().flatten() {
            let on = faces(&l["faces"]);
            if let Some(g) = l["gravity"].as_array() {
                let v: Vec<f64> = g.iter().filter_map(Value::as_f64).collect();
                let [x, y, z] = v[..] else { return Err("gravity is [x, y, z] m/s²".into()) };
                let density = density.ok_or("the material's own weight needs its density")?;
                loads.push(trigon_sim::Load::Gravity { density, acceleration: [x, y, z] });
            } else if let Some(f) = l["force"].as_array() {
                let v: Vec<f64> = f.iter().filter_map(Value::as_f64).collect();
                let [x, y, z] = v[..] else { return Err("a force is [x, y, z] newtons".into()) };
                loads.push(trigon_sim::Load::Force { faces: on, force: [x, y, z] });
            } else if let Some(pr) = l["pressure"].as_f64() {
                loads.push(trigon_sim::Load::Pressure { faces: on, pressure: pr });
            }
        }
        // The body warmed: `thermal: {expansion? (the material's), reference_celsius? (20),
        // celsius | heat: {a heat study's temperatures, heat, convection}}`.
        let thermal = match p.get("thermal").filter(|t| t.is_object()) {
            None => None,
            Some(t) => {
                let expansion = t["expansion"]
                    .as_f64()
                    .or_else(|| p["material"]["expansion"].as_f64())
                    .or_else(|| trigon_sim::Material::expansion(p["material"].as_str().unwrap_or("steel")))
                    .ok_or("the material needs its thermal expansion (per kelvin)")?;
                let temperature = if let Some(c) = t["celsius"].as_f64() {
                    trigon_sim::StrainTemperature::Uniform(c)
                } else if t["heat"].is_object() {
                    trigon_sim::StrainTemperature::Field(Box::new(Self::heat_study(&p["material"], &t["heat"])?))
                } else {
                    return Err("a warmed body needs its `celsius` or a `heat` study".into());
                };
                Some(trigon_sim::ThermalStrain { expansion, reference_celsius: t["reference_celsius"].as_f64().unwrap_or(20.0), temperature })
            }
        };
        if loads.is_empty() && thermal.is_none() {
            return Err("load at least one face".into());
        }
        let mut study = trigon_sim::Study::new(material, fixed, loads);
        study.thermal = thermal;
        if let Some(n) = p["elements"].as_u64() {
            study.resolution = trigon_sim::Resolution::TargetElements(usize::try_from(n).unwrap_or(20_000).clamp(500, 200_000));
        }
        Ok((name, material_name, material, study))
    }

    pub fn simulate(&mut self, p: &Value) -> Result<Value, String> {
        let (name, material_name, material, study) = Self::stress_study(p)?;
        let (mesh, map) = self.sim_mesh(name)?;
        let sim_mesh = trigon_sim::Mesh { positions: mesh.positions.clone(), triangles: mesh.triangles.clone(), tri_face: mesh.tri_face.clone() };
        let cancel = std::sync::atomic::AtomicBool::new(false);
        let r = trigon_sim::solve(&sim_mesh, &study, &cancel, &mut |_| {}).map_err(|e| e.to_string())?;
        self.mode_shapes.clear();
        self.mode_vectors.clear();
        self.shown_mode = None;
        let at = |v: &[f64], i: &u32| v.get(*i as usize).copied().unwrap_or(0.0) as f32;
        let magnitude: Vec<f64> = r.vertex_displacement.iter().map(|d| (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt()).collect();
        self.sim = Some(SimResults {
            body: name.to_owned(),
            revision: self.session.revision,
            stress: map.iter().map(|i| at(&r.vertex_von_mises, i)).collect(),
            displacement: map.iter().map(|i| at(&magnitude, i)).collect(),
        });
        if self.sim_field.as_deref() == Some("pressure") {
            self.sim_field = Some("stress".into());
        }
        if self.sim_field.is_none() {
            self.sim_field = Some("stress".into());
        }
        self.looks_revision += 1;
        Ok(json!({
            "body": name, "material": material_name,
            "max_von_mises": r.max_von_mises, "max_von_mises_at": r.max_von_mises_at,
            "max_displacement": r.max_displacement, "max_displacement_at": r.max_displacement_at,
            "safety_factor": r.safety_factor, "yield_strength": material.yield_strength,
            "reaction_force": r.reaction_force, "applied_force": r.applied_force,
            "elements": r.element_count, "voxel_size": r.voxel_size,
        }))
    }

    /// A study's material: a name trigon-sim knows (default steel), or the numbers of one,
    /// `{youngs_modulus: MPa, poisson_ratio, yield_strength?: MPa, density?: kg/m³}`.
    fn study_material(v: &Value) -> Result<(String, trigon_sim::Material, Option<f64>), String> {
        if let Some(m) = v.as_object() {
            let num = |k: &str| m.get(k).and_then(Value::as_f64);
            let e = num("youngs_modulus").ok_or("a custom material needs `youngs_modulus` (MPa)")?;
            let nu = num("poisson_ratio").ok_or("a custom material needs `poisson_ratio`")?;
            if !(e > 0.0 && e.is_finite()) || !(0.0..0.5).contains(&nu) {
                return Err("a material's stiffness is above 0 and its Poisson ratio from 0 to below 0.5".into());
            }
            let yield_strength = num("yield_strength").filter(|y| *y > 0.0);
            let density = num("density").filter(|d| *d > 0.0 && d.is_finite());
            return Ok(("custom".into(), trigon_sim::Material { youngs_modulus: e, poisson_ratio: nu, yield_strength }, density));
        }
        let name = v.as_str().unwrap_or("steel");
        let material =
            trigon_sim::Material::named(name).ok_or_else(|| format!("no material `{name}` ({})", trigon_sim::Material::names().join(", ")))?;
        Ok((name.to_owned(), material, trigon_sim::Material::density(name)))
    }

    /// A virtual wind tunnel run (trigon-flow) on one body or several together: `{body | bodies:
    /// [names], fluid?: air|water, speed?: m/s, direction?: [x, y, z] (the way the fluid moves;
    /// default +X), cells?: the lattice's budget (default 300 000), flow_times?: how long
    /// (default 12)}`. Answers the forces on them all (drag, lift, side, N), their
    /// coefficients, the Reynolds number, the frontal area and whether the drag converged; each
    /// body shows its surface pressure on one scale (`pressure`).
    fn wind_tunnel(&mut self, p: &Value) -> Result<Value, String> {
        let names: Vec<String> = match (p["bodies"].as_array(), p["body"].as_str()) {
            (Some(list), _) => list.iter().filter_map(|v| v.as_str().map(str::to_owned)).collect(),
            (None, Some(one)) => vec![one.to_owned()],
            (None, None) => Vec::new(),
        };
        if names.is_empty() {
            return Err("a wind tunnel run needs `body` or `bodies`".into());
        }
        let fluid = match p["fluid"].as_str().unwrap_or("air") {
            "air" => trigon_flow::Fluid::AIR_20C,
            "water" => trigon_flow::Fluid::WATER_20C,
            other => return Err(format!("no fluid `{other}` (air, water)")),
        };
        let speed = p["speed"].as_f64().unwrap_or(10.0);
        if !(speed > 0.0 && speed.is_finite()) {
            return Err("the speed must be above 0".into());
        }
        let dir: Vec<f64> = p["direction"].as_array().map(|a| a.iter().filter_map(Value::as_f64).collect()).unwrap_or_else(|| vec![1.0, 0.0, 0.0]);
        let len = dir.iter().map(|d| d * d).sum::<f64>().sqrt();
        let [x, y, z] = <[f64; 3]>::try_from(dir).map_err(|_| "a direction is [x, y, z]")?;
        if len < 1e-9 {
            return Err("the direction has no length".into());
        }
        let mut case = trigon_flow::Case::new(fluid, [x / len * speed, y / len * speed, z / len * speed]);
        case.resolution = trigon_flow::Resolution::CellBudget(p["cells"].as_u64().unwrap_or(300_000).clamp(20_000, 4_000_000));
        case.duration = trigon_flow::Duration::FlowTimes(p["flow_times"].as_f64().unwrap_or(12.0).clamp(2.0, 60.0));
        // The bodies as one mesh, each one's welded vertices from `start`.
        let mut flow_mesh = trigon_flow::Mesh { positions: Vec::new(), triangles: Vec::new() };
        let mut parts = Vec::new();
        for name in &names {
            let (mesh, map) = self.sim_mesh(name)?;
            let start = u32::try_from(flow_mesh.positions.len()).map_err(|_| "too many vertices")?;
            flow_mesh.positions.extend(&mesh.positions);
            flow_mesh.triangles.extend(mesh.triangles.iter().map(|t| t.map(|i| i + start)));
            parts.push((name.clone(), start, map));
        }
        case.slices = vec![Self::wind_slice(&flow_mesh, [x / len, y / len, z / len])?];
        let r = trigon_flow::simulate(&flow_mesh, &case).map_err(|e| e.to_string())?;
        // Pressure coefficient on each body's scene vertices, 0 (lowest) to 1 (highest) of all.
        let cp = |i: u32| r.vertex_cp.get(i as usize).copied().flatten().unwrap_or(0.0);
        let per: Vec<(String, Vec<f32>)> = parts.iter().map(|(n, start, map)| (n.clone(), map.iter().map(|i| cp(i + start)).collect())).collect();
        let (lo, hi) = per.iter().flat_map(|(_, v)| v).fold((f32::MAX, f32::MIN), |(lo, hi), v| (lo.min(*v), hi.max(*v)));
        let span = (hi - lo).max(f32::MIN_POSITIVE);
        self.flow = Some(FlowResults {
            revision: self.session.revision,
            pressure: per.into_iter().map(|(n, v)| (n, v.iter().map(|c| (c - lo) / span).collect())).collect(),
        });
        self.sim_field = Some("pressure".into());
        self.looks_revision += 1;
        Ok(json!({
            "bodies": names, "speed": speed,
            "drag_n": r.drag_n, "lift_n": r.lift_n, "side_n": r.side_n,
            "drag_coefficient": r.drag_coefficient, "lift_coefficient": r.lift_coefficient,
            "reynolds": r.reynolds, "frontal_area_m2": r.frontal_area_m2,
            "cp_min": lo, "cp_max": hi, "converged": r.converged, "steps": r.steps, "cells": r.lattice.cells,
            "slice": r.slices.first().map(|f| json!({
                "origin": f.spec.origin_mm, "u_axis": f.spec.u_axis, "v_axis": f.spec.v_axis,
                "width": f.spec.width_mm, "height": f.spec.height_mm, "samples": f.spec.samples,
                "speed": f.speed_m_s, "fluid": f.fluid,
            })),
        }))
    }

    /// The wind tunnel's slice: a vertical plane along the flow through the bodies' middle, from
    /// a body length ahead of them to three behind, and as high as half that (a 2:1 picture).
    fn wind_slice(mesh: &trigon_flow::Mesh, flow: [f64; 3]) -> Result<trigon_flow::SliceSpec, String> {
        let (lo, hi) = mesh.bounds().ok_or("the bodies have no faces")?;
        let mid = [0, 1, 2].map(|i| (lo[i] + hi[i]) / 2.0);
        let size = (0..3).map(|i| hi[i] - lo[i]).fold(0.0_f64, f64::max).max(1.0);
        // Up is Z, or Y when the air blows along Z.
        let up = if flow[2].abs() > 0.9 { [0.0, 1.0, 0.0] } else { [0.0, 0.0, 1.0] };
        let along = flow.iter().zip(up).map(|(f, u)| f * u).sum::<f64>();
        let v = [0, 1, 2].map(|i| up[i] - along * flow[i]);
        let v_len = v.iter().map(|c| c * c).sum::<f64>().sqrt();
        let v_axis = v.map(|c| c / v_len);
        let (ahead, high) = (1.5 * size, 1.125 * size);
        Ok(trigon_flow::SliceSpec {
            origin_mm: [0, 1, 2].map(|i| mid[i] - ahead * flow[i] - high * v_axis[i]),
            u_axis: flow,
            v_axis,
            width_mm: 4.5 * size,
            height_mm: 2.0 * high,
            samples: [180, 90],
        })
    }

    /// Shows the curvature map at `radius` mm (1 / radius reads as the tightest), or hides it
    /// with `radius: null`.
    fn curvature_map(&mut self, p: &Value) -> Result<Value, String> {
        self.curvature = match &p["radius"] {
            Value::Null => None,
            r => Some(r.as_f64().filter(|r| *r > 0.0 && r.is_finite()).ok_or("the radius must be above 0 mm")?),
        };
        self.looks_revision += 1;
        Ok(json!({ "radius": self.curvature }))
    }

    /// What the viewport shows of the last study: `stress`, `displacement`, or none.
    pub fn set_sim_field(&mut self, field: Option<&str>) -> Result<Value, String> {
        if let Some(f) = field
            && !["stress", "displacement", "pressure", "temperature"].contains(&f)
        {
            return Err(format!("no result `{f}` (stress, displacement, pressure, temperature)"));
        }
        self.sim_field = field.map(str::to_owned);
        self.looks_revision += 1;
        Ok(json!({ "field": field }))
    }
}

/// How sharply the surface bends at each vertex in its tightest direction, 1 at `radius` (mm)
/// or tighter. Each triangle's normals give its shape operator (fitted to how the normal turns
/// along its three edges, after Rusinkiewicz); its larger principal curvature goes to its
/// corners, and a vertex keeps the largest. A face's mesh keeps its own vertices, so a crease
/// between faces counts for nothing.
fn curvature_values(positions: &[f32], normals: &[f32], indices: &[u32], radius: f64) -> Vec<f32> {
    type V = [f64; 3];
    let at = |v: &[f32], i: u32| -> V {
        let k = i as usize * 3;
        v.get(k..k + 3).map_or([0.0; 3], |c| [f64::from(c[0]), f64::from(c[1]), f64::from(c[2])])
    };
    let sub = |a: V, b: V| [a[0] - b[0], a[1] - b[1], a[2] - b[2]];
    let dot = |a: V, b: V| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
    let cross = |a: V, b: V| [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]];
    let unit = |a: V| {
        let l = dot(a, a).sqrt();
        (l > 1e-12).then(|| a.map(|c| c / l))
    };
    let mut most = vec![0.0_f64; positions.len() / 3];
    for t in indices.as_chunks::<3>().0 {
        let p = [at(positions, t[0]), at(positions, t[1]), at(positions, t[2])];
        let n = [at(normals, t[0]), at(normals, t[1]), at(normals, t[2])];
        let (Some(u), Some(face)) = (unit(sub(p[1], p[0])), unit(cross(sub(p[1], p[0]), sub(p[2], p[0])))) else { continue };
        let w = cross(face, u);
        // Least squares for the symmetric operator [[a, b], [b, c]] taking each edge (eu, ew) to
        // its normal's turn (du, dw): du = a eu + b ew, dw = b eu + c ew.
        let (mut m, mut r) = ([[0.0_f64; 3]; 3], [0.0_f64; 3]);
        for k in 0..3 {
            let (e, d) = (sub(p[(k + 2) % 3], p[(k + 1) % 3]), sub(n[(k + 2) % 3], n[(k + 1) % 3]));
            let (eu, ew) = (dot(e, u), dot(e, w));
            for (row, rhs) in [([eu, ew, 0.0], dot(d, u)), ([0.0, eu, ew], dot(d, w))] {
                for i in 0..3 {
                    for j in 0..3 {
                        m[i][j] += row[i] * row[j];
                    }
                    r[i] += row[i] * rhs;
                }
            }
        }
        let det = |m: [[f64; 3]; 3]| {
            m[0][0] * (m[1][1] * m[2][2] - m[1][2] * m[2][1]) - m[0][1] * (m[1][0] * m[2][2] - m[1][2] * m[2][0])
                + m[0][2] * (m[1][0] * m[2][1] - m[1][1] * m[2][0])
        };
        let d = det(m);
        if d.abs() < 1e-18 {
            continue;
        }
        // Cramer's rule.
        let [a, b, c] = [0, 1, 2].map(|col| {
            let mut mc = m;
            for (row, rhs) in mc.iter_mut().zip(r) {
                row[col] = rhs;
            }
            det(mc) / d
        });
        let k = ((a + c) / 2.0).abs() + (((a - c) / 2.0).powi(2) + b * b).sqrt();
        for i in t {
            if let Some(v) = most.get_mut(*i as usize) {
                *v = v.max(k);
            }
        }
    }
    most.iter().map(|m| (m * radius).clamp(0.0, 1.0) as f32).collect()
}

/// Each B-rep face's vertex normals by position, to tell a crease from a tangent join.
struct FaceNormals {
    by_face: std::collections::HashMap<u32, std::collections::HashMap<[i64; 3], [f64; 3]>>,
    cell: f64,
}

impl FaceNormals {
    /// Two faces meeting within this angle along an edge meet smoothly (a fillet, a blend).
    const TANGENT_DEG: f64 = 12.0;

    fn of(mesh: &solidcraft_engine::geom::Mesh) -> Self {
        let size = mesh.positions.iter().fold(0.0f64, |m, p| m.max(p.x.abs()).max(p.y.abs()).max(p.z.abs()));
        let cell = (size * 1e-6).max(1e-9);
        let mut by_face: std::collections::HashMap<u32, std::collections::HashMap<[i64; 3], [f64; 3]>> = Default::default();
        for (t, face) in mesh.triangles.iter().zip(&mesh.tri_face) {
            let normals = by_face.entry(*face).or_default();
            for &i in t {
                let (Some(p), Some(n)) = (mesh.positions.get(i as usize), mesh.normals.get(i as usize)) else { continue };
                normals.entry(Self::key(cell, [p.x, p.y, p.z])).or_insert([n.x, n.y, n.z]);
            }
        }
        FaceNormals { by_face, cell }
    }

    fn key(cell: f64, p: [f64; 3]) -> [i64; 3] {
        p.map(|v| (v / cell).round() as i64)
    }

    /// Whether the edge's two faces have (nearly) the same normal wherever both have one along
    /// it: then the edge is a tangent join, not a crease.
    fn tangent(&self, faces: &[u32], line: &[cad_values::Vec3]) -> bool {
        let [a, b] = faces else { return false };
        let (Some(fa), Some(fb)) = (self.by_face.get(a), self.by_face.get(b)) else { return false };
        let cos = Self::TANGENT_DEG.to_radians().cos();
        let mut compared = 0;
        for p in line {
            let k = Self::key(self.cell, [p.x, p.y, p.z]);
            if let (Some(na), Some(nb)) = (fa.get(&k), fb.get(&k)) {
                let dot = na[0] * nb[0] + na[1] * nb[1] + na[2] * nb[2];
                if dot < cos {
                    return false;
                }
                compared += 1;
            }
        }
        compared > 0
    }
}

/// One progressive viewport path-tracing session, detached from [`Core`] so background
/// sampling never blocks editing, lighting tweaks, or instant cancellation.
pub struct LiveTrace {
    tracer: trigon_render::gpu::Tracer,
}

impl LiveTrace {
    /// Width and height of the traced frame in pixels.
    pub fn dimensions(&self) -> (u32, u32) {
        let s = self.tracer.settings();
        (s.width, s.height)
    }

    /// Accumulates `samples` more path-traced samples per pixel and develops the current frame as
    /// straight-alpha sRGB8 RGBA. When `denoise` is true, denoises a copy without mutating the
    /// GPU accumulation buffer so subsequent calls keep refining without bias.
    pub fn step(&mut self, samples: u32, denoise: bool) -> Result<(u32, Vec<u8>), String> {
        self.tracer.sample(samples.max(1)).map_err(|e| e.to_string())?;
        let rgba = if denoise { self.tracer.rgba8_denoised() } else { self.tracer.rgba8() }.map_err(|e| e.to_string())?;
        Ok((self.tracer.samples(), rgba))
    }
}

/// Process-wide GPU device reused across progressive viewport sessions so stopping the camera
/// skips WGSL shader compilation; recreated automatically if the device is ever lost.
fn shared_gpu() -> Result<std::sync::Arc<trigon_render::gpu::Gpu>, String> {
    static GPU: std::sync::Mutex<Option<std::sync::Arc<trigon_render::gpu::Gpu>>> = std::sync::Mutex::new(None);
    let mut slot = GPU.lock().map_err(|_| "gpu lock poisoned".to_string())?;
    if let Some(gpu) = slot.as_ref()
        && !gpu.is_lost()
    {
        return Ok(gpu.clone());
    }
    let gpu = std::sync::Arc::new(trigon_render::gpu::Gpu::headless().map_err(|e| e.to_string())?);
    *slot = Some(gpu.clone());
    Ok(gpu)
}

/// Renders a material from Trigon's built-in library onto a studio-lit 30 mm sphere using the
/// shared GPU path tracer, returning `size * size * 4` straight-alpha sRGB8 RGBA bytes.
pub fn render_swatch(material_id: &str, size: u32, samples: u32) -> Result<Vec<u8>, String> {
    let lib = trigon_studio::material::library();
    let material = lib.iter().find(|m| m.id == material_id).ok_or_else(|| format!("unknown material `{material_id}`"))?;
    let size = size.clamp(16, 512);
    let samples = samples.clamp(1, 256);
    static STUDIO: std::sync::Mutex<Option<trigon_render::swatch::SwatchStudio>> = std::sync::Mutex::new(None);
    let mut slot = STUDIO.lock().map_err(|_| "swatch studio lock poisoned".to_string())?;
    let rebuild = match slot.as_ref() {
        Some(s) => s.size() != size || s.is_lost(),
        None => true,
    };
    if rebuild {
        let gpu = shared_gpu()?;
        *slot = Some(trigon_render::swatch::SwatchStudio::new(gpu, size).map_err(|e| e.to_string())?);
    }
    let Some(studio) = slot.as_mut() else {
        return Err("swatch studio unavailable".into());
    };
    studio.render(material, samples).map_err(|e| e.to_string())
}

/// The native viewport's camera, for a render of what it shows: eye and target in world mm,
/// the screen's up direction, and the vertical field of view in radians.
#[derive(Clone, Copy, Debug)]
pub struct ViewCamera {
    pub eye: [f64; 3],
    pub target: [f64; 3],
    pub up: [f64; 3],
    pub fov: f64,
}

impl ViewCamera {
    /// SolidCraft's camera (target, yaw, pitch, roll, distance) looking the same way.
    pub fn to_engine(self) -> solidcraft_viewport::Camera {
        let v = |a: [f64; 3]| cad_values::Vec3::new(a[0], a[1], a[2]);
        let (eye, target, up) = (v(self.eye), v(self.target), v(self.up));
        let mut cam = solidcraft_viewport::Camera::default();
        let offset = eye - target;
        let distance = offset.len().max(1e-6);
        let back = offset.normalized().unwrap_or(cad_values::Vec3::Z);
        cam.target = target;
        cam.distance = distance;
        cam.fov = self.fov;
        cam.pitch = back.z.clamp(-1.0, 1.0).asin();
        cam.yaw = (-back.x).atan2(-back.y);
        cam.roll = 0.0;
        // With no roll the camera's up is the base one; the roll turns it to the screen's.
        let (right, base_up, _) = cam.basis();
        cam.roll = (-up.dot(right)).atan2(up.dot(base_up));
        cam
    }
}

/// A design file's session, with the model the file keeps when it is still the design's.
fn opened(bytes: Vec<u8>, location: Option<&str>) -> Result<Session, String> {
    let mut file = solidcraft_engine::io::read_design_bytes(bytes, None::<fn(solidcraft_engine::io::DesignPreview)>).map_err(|e| e.to_string())?;
    solidcraft_engine::resolve_design_links(&mut file.doc, location);
    Ok(Session::opened(file.doc, file.model.as_ref()))
}

#[cfg(test)]
mod tests {
    use super::*;

    trait Got<T> {
        fn got(self) -> Result<T, String>;
    }
    impl<T, E: std::fmt::Display> Got<T> for Result<T, E> {
        fn got(self) -> Result<T, String> {
            self.map_err(|e| e.to_string())
        }
    }

    #[test]
    fn snapshot_links_follow_the_document_folder_and_reject_a_nested_cycle() -> Result<(), String> {
        let root = std::env::temp_dir().join(format!("trigon-snapshots-{}", std::process::id()));
        let folder = root.join("designs");
        let moved = root.join("moved");
        std::fs::create_dir_all(&folder).got()?;
        let source = folder.join("source.trigon");
        let snapshot = root.join("snapshot.trigon");
        let document = folder.join("assembly.trigon");
        let mut part = Core::default();
        part.execute("solid.box", &json!({"length": 10, "width": 10, "height": 10}))?;
        part.save(&source.to_string_lossy())?;
        let mut parent = Core::default();
        parent.execute("component.insert_design", &json!({"path": source}))?;
        parent.save_at(&snapshot.to_string_lossy(), document.to_str())?;
        std::fs::copy(&snapshot, &document).got()?;
        std::fs::rename(&folder, &moved).got()?;
        let moved_doc = moved.join("assembly.trigon");
        let mut loaded = Core::default();
        loaded.open_at(&snapshot.to_string_lossy(), moved_doc.to_str())?;
        let links = loaded.execute("component.links", &json!({}))?;
        assert_eq!(links["links"][0]["found"], true, "{links}");
        part.open(&moved.join("source.trigon").to_string_lossy())?;
        assert!(part.execute("component.insert_design", &json!({"path": moved_doc})).is_err());
        std::fs::remove_dir_all(root).got()
    }

    /// A box is 8 corners' worth of mesh: 12 triangles on 6 faces, 12 edges, inside its box; a
    /// command changes the revision and the scene follows.
    #[test]
    fn a_box_is_a_scene_of_six_faces_and_twelve_edges() -> Result<(), String> {
        let mut core = Core::default();
        let empty = core.scene();
        if !empty.bodies.is_empty() {
            return Err("a new design is empty".into());
        }
        let before = core.revision();
        core.execute("solid.box", &json!({ "length": 20, "width": 10, "height": 5 }))?;
        if core.revision() == before {
            return Err("the revision did not change".into());
        }
        let scene = core.scene();
        let body = scene.bodies.first().ok_or("no body")?;
        let faces: std::collections::BTreeSet<u32> = body.tri_face.iter().copied().collect();
        let edges: std::collections::BTreeSet<u32> = body.edge_ids.iter().copied().collect();
        let checks = [
            (body.indices.len() == 36, format!("{} indices", body.indices.len())),
            (body.tri_face.len() * 3 == body.indices.len(), "a face per triangle".to_owned()),
            (faces.len() == 6, format!("{} faces", faces.len())),
            (edges.len() == 12, format!("{} edges", edges.len())),
            (body.edge_points.len() == body.edge_ids.len() * 6, "six floats per segment".to_owned()),
            (body.normals.len() == body.positions.len(), "a normal per vertex".to_owned()),
            (scene.max[0] - scene.min[0] == 20.0 && scene.max[2] - scene.min[2] == 5.0, format!("{:?} to {:?}", scene.min, scene.max)),
        ];
        match checks.into_iter().find(|(ok, _)| !ok) {
            Some((_, why)) => Err(why),
            None => Ok(()),
        }
    }

    /// A filleted edge's two tangent lines (where the round meets its faces) are not drawn;
    /// every crease still is.
    #[test]
    fn tangent_joins_are_not_drawn() -> Result<(), String> {
        let mut core = Core::default();
        core.execute("solid.box", &json!({ "length": 20, "width": 10, "height": 5 }))?;
        core.execute("solid.fillet", &json!({ "edges": [[10, 0, 5]], "radius": 2 }))?;
        let scene = core.scene();
        let body = scene.bodies.first().ok_or("no body")?;
        let drawn: std::collections::BTreeSet<u32> = body.edge_ids.iter().copied().collect();
        let world = core.world();
        let mesh = world.bodies.first().ok_or("no body")?.mesh();
        let all = (0..mesh.edges.len()).filter(|&i| !mesh.seams.get(i).copied().unwrap_or(false)).count();
        if drawn.len() + 2 == all { Ok(()) } else { Err(format!("{} of {all} edges drawn, want all but the 2 tangent lines", drawn.len())) }
    }

    /// The history lists each feature in order; rolling back marks the later ones.
    #[test]
    fn the_timeline_lists_features_and_the_marker() -> Result<(), String> {
        let mut core = Core::default();
        core.execute("solid.box", &json!({ "length": 20, "width": 10, "height": 5 }))?;
        core.execute("solid.fillet", &json!({ "edges": [[10, 0, 5]], "radius": 2 }))?;
        let t = core.timeline();
        let kinds: Vec<&str> = t["features"].as_array().ok_or("no features")?.iter().filter_map(|f| f["kind"].as_str()).collect();
        if kinds != ["Box", "Fillet"] {
            return Err(format!("{kinds:?}"));
        }
        core.execute("timeline.rollback", &json!({ "position": 1 }))?;
        let t = core.timeline();
        let back: Vec<bool> = t["features"].as_array().ok_or("no features")?.iter().filter_map(|f| f["rolled_back"].as_bool()).collect();
        if back != [false, true] { Err(format!("{back:?}")) } else { Ok(()) }
    }

    /// The Browser's eye: a hidden body leaves the scene but stays in the list of bodies, and
    /// a sketch the timeline lists says whether it is shown.
    #[test]
    fn hidden_bodies_are_listed_but_not_drawn() -> Result<(), String> {
        let mut core = Core::default();
        core.execute("solid.box", &json!({ "length": 20, "width": 10, "height": 5 }))?;
        let name = core.bodies()["bodies"][0]["name"].as_str().ok_or("no body")?.to_string();
        core.execute("browser.visibility", &json!({ "visible": false, "items": [name] }))?;
        let listed = core.bodies();
        if listed["bodies"][0]["visible"] != json!(false) || !core.scene().bodies.is_empty() {
            return Err(format!("hidden: {listed}, {} drawn", core.scene().bodies.len()));
        }
        core.execute("browser.visibility", &json!({ "visible": true, "items": [name] }))?;
        if core.bodies()["bodies"][0]["visible"] != json!(true) || core.scene().bodies.len() != 1 {
            return Err("not shown again".into());
        }
        core.execute("sketch.create", &json!({ "plane": "XY" }))?;
        core.execute("sketch.finish", &json!({}))?;
        let sketch = core.timeline()["features"][1].clone();
        if sketch["visible"] != json!(true) { Err(format!("{sketch}")) } else { Ok(()) }
    }

    /// A finished sketch that is shown is drawn: its curves as polylines in the world, until
    /// it is hidden (or a feature uses it, which hides it unless shown on its own).
    #[test]
    fn shown_sketches_are_drawn() -> Result<(), String> {
        let mut core = Core::default();
        core.execute("sketch.create", &json!({ "plane": "XY" }))?;
        for (a, b) in [([0.0, 0.0], [30.0, 0.0]), ([30.0, 0.0], [0.0, 20.0]), ([0.0, 20.0], [0.0, 0.0])] {
            core.execute("sketch.line", &json!({ "points": [a, b] }))?;
        }
        if core.shown_sketches()["sketches"].as_array().is_some_and(|s| !s.is_empty()) {
            return Err("the sketch being edited is drawn by the app, not listed".into());
        }
        core.execute("sketch.finish", &json!({}))?;
        let shown = core.shown_sketches();
        let lines = shown["sketches"][0]["polylines"].as_array().map_or(0, Vec::len);
        if lines != 3 {
            return Err(format!("{shown}"));
        }
        core.execute("browser.visibility", &json!({ "visible": false, "items": ["Sketch1"] }))?;
        let hidden = core.shown_sketches();
        if hidden["sketches"].as_array().map_or(1, Vec::len) != 0 { Err(format!("{hidden}")) } else { Ok(()) }
    }

    /// What the inspector does: a feature's inputs come from timeline.inspect, and a new value
    /// for one goes through parameters.change and rebuilds the design.
    #[test]
    fn a_feature_input_changes_the_design() -> Result<(), String> {
        let mut core = Core::default();
        core.execute("solid.box", &json!({ "length": 20, "width": 10, "height": 5 }))?;
        let info = core.execute("timeline.inspect", &json!({ "feature": "Box1" }))?;
        let length = info["inputs"].as_array().and_then(|a| a.iter().find(|i| i["label"] == "Length")).ok_or("no Length input")?;
        let name = length["param"].as_str().ok_or("no parameter")?;
        core.execute("parameters.change", &json!({ "name": name, "expression": "35" }))?;
        let scene = core.scene();
        let x = scene.max[0] - scene.min[0];
        if (x - 35.0).abs() < 1e-3 { Ok(()) } else { Err(format!("{x} mm long")) }
    }

    /// The sketch being edited comes with its plane and its curves in the world: a rectangle on
    /// a face 5 mm up lies at z = 5, with the face's own edges projected in as references, and
    /// two profiles: the rectangle, and the ring between it and the face's outline.
    #[test]
    fn the_active_sketch_is_on_its_plane() -> Result<(), String> {
        let mut core = Core::default();
        if core.sketch()["active"] != json!(false) {
            return Err("no sketch yet".into());
        }
        core.execute("solid.box", &json!({ "length": 40, "width": 40, "height": 5, "center": [0, 0, 2.5] }))?;
        core.execute("sketch.create", &json!({ "plane": { "face": [0, 0, 5] } }))?;
        core.execute("sketch.rectangle.two_point", &json!({ "p0": [-5, -5], "p1": [5, 5] }))?;
        let s = core.sketch();
        let all = s["curves"].as_array().ok_or("no curves")?;
        // The face's own edges come in projected, as references; the rectangle is the rest.
        let curves: Vec<&Value> = all.iter().filter(|c| c["reference"] == json!(false)).collect();
        let zs: Vec<f64> = curves.iter().flat_map(|c| c["points"].as_array().into_iter().flatten()).filter_map(|p| p[2].as_f64()).collect();
        if curves.len() != 4 || zs.is_empty() || zs.iter().any(|z| (z - 5.0).abs() > 1e-6) {
            return Err(format!("{} curves at {zs:?}", curves.len()));
        }
        if s["profiles"] != json!(2) { Err(format!("{} profiles", s["profiles"])) } else { Ok(()) }
    }

    /// The app's sketch flow, command for command: a sketch on the ground, three lines tapped
    /// as a chain (each starting where the last ended) close a triangle, finishing and
    /// extruding it by name makes a solid.
    #[test]
    fn chained_lines_close_a_profile_that_extrudes() -> Result<(), String> {
        let mut core = Core::default();
        core.execute("sketch.create", &json!({ "plane": "XY" }))?;
        for (a, b) in [([0.0, 0.0], [30.0, 0.0]), ([30.0, 0.0], [0.0, 20.0]), ([0.0, 20.0], [0.0, 0.0])] {
            core.execute("sketch.line", &json!({ "points": [a, b] }))?;
        }
        let profiles = core.sketch()["profiles"].clone();
        let name = core.sketch()["name"].as_str().unwrap_or("Sketch1").to_owned();
        core.execute("sketch.finish", &json!({}))?;
        core.execute("solid.extrude", &json!({ "sketch": name, "distance": 10 }))?;
        let scene = core.scene();
        if profiles != json!(1) || scene.bodies.len() != 1 || (scene.max[2] - scene.min[2] - 10.0).abs() > 1e-6 {
            return Err(format!("{profiles} profiles, {} bodies, {:?}..{:?}", scene.bodies.len(), scene.min, scene.max));
        }
        Ok(())
    }

    /// A finished sketch on a face lists its two profiles with a point inside each: extruding
    /// only the rectangle's point raises only the rectangle.
    #[test]
    fn a_profile_picked_by_its_point_extrudes_alone() -> Result<(), String> {
        let mut core = Core::default();
        core.execute("solid.box", &json!({ "length": 40, "width": 40, "height": 5, "center": [0, 0, 2.5] }))?;
        core.execute("sketch.create", &json!({ "plane": { "face": [0, 0, 5] } }))?;
        core.execute("sketch.rectangle.two_point", &json!({ "p0": [-5, -5], "p1": [5, 5] }))?;
        let name = core.sketch()["name"].as_str().ok_or("no sketch")?.to_owned();
        core.execute("sketch.finish", &json!({}))?;
        let list = core.profiles(&name);
        let profiles = list.as_array().ok_or("no profiles")?;
        let small =
            profiles.iter().find(|p| p["area"].as_f64().is_some_and(|a| (a - 100.0).abs() < 1e-6)).ok_or(format!("no 10 x 10 profile in {list}"))?;
        if profiles.len() != 2 || small["outline"].as_array().is_none_or(|o| o.len() < 4) {
            return Err(format!("{list}"));
        }
        core.execute("solid.extrude", &json!({ "sketch": name, "distance": 10, "profiles": [{ "point": small["point"] }], "operation": "join" }))?;
        // The plate (8000 mm³) and the raised square (1000), not the ring around it too (16000).
        let volume = core.execute("inspect.measure", &json!({}))?["total"]["volume_mm3"].as_f64().ok_or("no volume")?;
        if (volume - 9000.0).abs() > 1.0 { Err(format!("{volume} mm³")) } else { Ok(()) }
    }

    /// A sketch's constraints and dimensions come with it, to draw on it: a rectangle's sides
    /// held horizontal and vertical, each marked at its middle; a length dimension with its
    /// value at the middle of the side it sizes.
    #[test]
    fn a_sketch_lists_its_constraints_to_draw() -> Result<(), String> {
        let mut core = Core::default();
        core.execute("sketch.create", &json!({ "plane": "XY" }))?;
        let reply = core.execute("sketch.rectangle.two_point", &json!({ "p0": [0, 0], "p1": [18.3, 7.1] }))?;
        let bottom = reply["sides"]["bottom"].as_str().ok_or("no sides")?.to_owned();
        core.execute("sketch.dimension", &json!({ "entities": [bottom], "type": "length", "value": "25 mm" }))?;
        let s = core.sketch();
        let list = s["constraints"].as_array().ok_or(format!("no constraints in {s}"))?;
        let count = |k: &str| list.iter().filter(|c| c["kind"] == k).count();
        if count("horizontal") < 2 || count("vertical") < 2 {
            return Err(format!("{} horizontal, {} vertical: {list:?}", count("horizontal"), count("vertical")));
        }
        let dim = list.iter().find(|c| c["kind"] == "distance").ok_or(format!("no dimension: {list:?}"))?;
        let at: Vec<f64> = dim["anchors"][0].as_array().ok_or("no anchor")?.iter().filter_map(Value::as_f64).collect();
        if (dim["value"].as_f64().unwrap_or(0.0) - 25.0).abs() > 1e-6 || at.len() != 3 || (at[0] - 12.5).abs() > 1e-6 || at[1].abs() > 1e-6 {
            return Err(format!("dimension {dim}"));
        }
        Ok(())
    }

    /// A sketch dimension takes an expression with the design's parameters, as the
    /// Parameters table does: `width / 2` with width 40 makes the side 20 mm, and changing
    /// width changes it.
    #[test]
    fn a_sketch_dimension_takes_an_expression() -> Result<(), String> {
        let mut core = Core::default();
        core.execute("parameters.add", &json!({ "name": "width", "expression": "40 mm" }))?;
        core.execute("sketch.create", &json!({ "plane": "XY" }))?;
        let reply = core.execute("sketch.rectangle.two_point", &json!({ "p0": [0, 0], "p1": [18.3, 7.1] }))?;
        let bottom = reply["sides"]["bottom"].as_str().ok_or("no sides")?.to_owned();
        core.execute("sketch.dimension", &json!({ "entities": [bottom], "type": "length", "value": "width / 2" }))?;
        let wide = |core: &Core| {
            let xs: Vec<f64> = core.sketch()["points"].as_array().into_iter().flatten().filter_map(|p| p["local"][0].as_f64()).collect();
            xs.iter().cloned().fold(f64::NEG_INFINITY, f64::max) - xs.iter().cloned().fold(f64::INFINITY, f64::min)
        };
        if (wide(&core) - 20.0).abs() > 1e-6 {
            return Err(format!("{} mm wide", wide(&core)));
        }
        core.execute("parameters.change", &json!({ "name": "width", "expression": "60 mm" }))?;
        if (wide(&core) - 30.0).abs() < 1e-6 { Ok(()) } else { Err(format!("after width 60: {} mm", wide(&core))) }
    }

    /// How constrained a sketch is comes with it: a rectangle just drawn has freedoms left and
    /// its sides free; sized and its bottom side fixed, every side is held and none are left.
    #[test]
    fn a_sketch_says_how_constrained_it_is() -> Result<(), String> {
        let mut core = Core::default();
        core.execute("sketch.create", &json!({ "plane": "XY" }))?;
        let reply = core.execute("sketch.rectangle.two_point", &json!({ "p0": [0, 0], "p1": [18.3, 7.1] }))?;
        let side = |k: &str| reply["sides"][k].as_str().map(str::to_owned).ok_or(format!("no {k} side in {reply}"));
        let (bottom, left) = (side("bottom")?, side("left")?);
        let held = |core: &Core| -> (u64, Vec<bool>) {
            let s = core.sketch();
            (s["dof"].as_u64().unwrap_or(u64::MAX), s["curves"].as_array().into_iter().flatten().map(|c| c["determined"] == true).collect())
        };
        let (dof, curves) = held(&core);
        if dof == 0 || dof == u64::MAX || curves.iter().any(|d| *d) {
            return Err(format!("just drawn: {dof} freedoms, held {curves:?}"));
        }
        core.execute("sketch.dimension", &json!({ "entities": [bottom.clone()], "type": "length", "value": "25 mm" }))?;
        core.execute("sketch.dimension", &json!({ "entities": [left], "type": "length", "value": "10 mm" }))?;
        core.execute("sketch.constraint.fix", &json!({ "entities": [bottom] }))?;
        let (dof, curves) = held(&core);
        if dof == 0 && curves.len() == 4 && curves.iter().all(|d| *d) {
            Ok(())
        } else {
            Err(format!("sized and fixed: {dof} freedoms, held {curves:?}"))
        }
    }

    /// A dimension drawn on the sketch can be changed where it is (through its parameter, as a
    /// tap on its value does) and a constraint removed (by its id, as a tap on its mark does).
    #[test]
    fn a_dimension_changes_and_a_constraint_goes_from_the_sketch() -> Result<(), String> {
        let mut core = Core::default();
        core.execute("sketch.create", &json!({ "plane": "XY" }))?;
        let reply = core.execute("sketch.rectangle.two_point", &json!({ "p0": [0, 0], "p1": [18.3, 7.1] }))?;
        let bottom = reply["sides"]["bottom"].as_str().ok_or("no sides")?.to_owned();
        core.execute("sketch.dimension", &json!({ "entities": [bottom], "type": "length", "value": "25 mm" }))?;
        let list = |core: &Core| core.sketch()["constraints"].as_array().cloned().unwrap_or_default();
        let dim = list(&core).into_iter().find(|c| c["kind"] == "distance").ok_or("no dimension")?;
        let param = dim["param"].as_str().ok_or(format!("no parameter on {dim}"))?.to_owned();
        core.execute("parameters.change", &json!({ "name": param, "expression": "40 mm" }))?;
        let now = list(&core).into_iter().find(|c| c["kind"] == "distance").ok_or("dimension gone")?;
        if (now["value"].as_f64().unwrap_or(0.0) - 40.0).abs() > 1e-6 {
            return Err(format!("changed to 40, reads {now}"));
        }
        let horizontal = list(&core).into_iter().find(|c| c["kind"] == "horizontal").ok_or("no horizontal")?;
        let id = horizontal["id"].as_str().ok_or("no id")?.to_owned();
        core.execute("sketch.delete", &json!({ "entities": [id.clone()] }))?;
        if list(&core).iter().any(|c| c["id"] == id.as_str()) { Err(format!("{id} still there")) } else { Ok(()) }
    }

    /// Points dimension as curves do: a horizontal distance between two opposite corners of a
    /// rectangle sets its width; an aligned one between the same corners its diagonal.
    #[test]
    fn points_take_dimensions() -> Result<(), String> {
        let mut core = Core::default();
        core.execute("sketch.create", &json!({ "plane": "XY" }))?;
        core.execute("sketch.rectangle.two_point", &json!({ "p0": [0, 0], "p1": [18.3, 7.1] }))?;
        let points = core.sketch()["points"].as_array().cloned().unwrap_or_default();
        let corner = |x: f64, y: f64| {
            points
                .iter()
                .find(|p| {
                    (p["local"][0].as_f64().unwrap_or(f64::NAN) - x).abs() < 1e-6 && (p["local"][1].as_f64().unwrap_or(f64::NAN) - y).abs() < 1e-6
                })
                .and_then(|p| p["id"].as_str().map(str::to_owned))
                .ok_or(format!("no corner at {x}, {y} in {points:?}"))
        };
        let (a, b) = (corner(0.0, 0.0)?, corner(18.3, 7.1)?);
        core.execute("sketch.dimension", &json!({ "entities": [a.clone(), b.clone()], "type": "horizontal", "value": "30 mm" }))?;
        let xs: Vec<f64> = core.sketch()["points"].as_array().into_iter().flatten().filter_map(|p| p["local"][0].as_f64()).collect();
        let width = xs.iter().cloned().fold(f64::NEG_INFINITY, f64::max) - xs.iter().cloned().fold(f64::INFINITY, f64::min);
        if (width - 30.0).abs() > 1e-6 {
            return Err(format!("{width} mm wide"));
        }
        let marks = core.sketch()["constraints"].as_array().cloned().unwrap_or_default();
        if marks.iter().any(|c| c["kind"] == "distance" && (c["value"].as_f64().unwrap_or(0.0) - 30.0).abs() < 1e-6) {
            Ok(())
        } else {
            Err(format!("no 30 mm dimension drawn: {marks:?}"))
        }
    }

    /// A finished sketch's profiles say the sketch's plane (origin, x, y), so Revolve can turn
    /// about the sketch's own axes: a rectangle on XZ lies in that plane.
    #[test]
    fn profiles_carry_their_sketch_plane() -> Result<(), String> {
        let mut core = Core::default();
        core.execute("sketch.create", &json!({ "plane": "XZ" }))?;
        core.execute("sketch.rectangle.two_point", &json!({ "p0": [5, 0], "p1": [15, 10] }))?;
        let name = core.sketch()["name"].as_str().ok_or("no sketch")?.to_owned();
        core.execute("sketch.finish", &json!({}))?;
        let list = core.profiles(&name);
        let first = list.as_array().and_then(|l| l.first()).ok_or(format!("no profiles: {list}"))?;
        let v = |k: &str| -> Option<[f64; 3]> {
            let a: Vec<f64> = first["plane"][k].as_array()?.iter().filter_map(Value::as_f64).collect();
            Some([*a.first()?, *a.get(1)?, *a.get(2)?])
        };
        let (o, x, y) = (v("origin").ok_or("no origin")?, v("x").ok_or("no x")?, v("y").ok_or("no y")?);
        let n = [x[1] * y[2] - x[2] * y[1], x[2] * y[0] - x[0] * y[2], x[0] * y[1] - x[1] * y[0]];
        for p in first["outline"].as_array().into_iter().flatten() {
            let q: Vec<f64> = p.as_array().into_iter().flatten().filter_map(Value::as_f64).collect();
            let off = (q[0] - o[0]) * n[0] + (q[1] - o[1]) * n[1] + (q[2] - o[2]) * n[2];
            if off.abs() > 1e-6 {
                return Err(format!("{q:?} is {off} off the plane {o:?} {x:?} {y:?}"));
            }
        }
        Ok(())
    }

    /// What the inspector does with a size typed after drawing: the rectangle's reply names its
    /// sides, and a length dimension on the bottom one makes it exactly 25 mm wide.
    #[test]
    fn a_typed_size_dimensions_the_shape_just_drawn() -> Result<(), String> {
        let mut core = Core::default();
        core.execute("sketch.create", &json!({ "plane": "XY" }))?;
        let reply = core.execute("sketch.rectangle.two_point", &json!({ "p0": [0, 0], "p1": [18.3, 7.1] }))?;
        let bottom = reply["sides"]["bottom"].as_str().ok_or(format!("no sides in {reply}"))?.to_owned();
        core.execute("sketch.dimension", &json!({ "entities": [bottom], "type": "length", "value": "25 mm" }))?;
        let s = core.sketch();
        let xs: Vec<f64> = s["points"].as_array().ok_or("no points")?.iter().filter_map(|p| p["local"][0].as_f64()).collect();
        let width = xs.iter().cloned().fold(f64::NEG_INFINITY, f64::max) - xs.iter().cloned().fold(f64::INFINITY, f64::min);
        if (width - 25.0).abs() < 1e-6 { Ok(()) } else { Err(format!("{width} mm wide")) }
    }

    /// The app's undo stack replays edit.undo and edit.redo: a value change steps back and
    /// forth exactly.
    #[test]
    fn undo_and_redo_step_a_change_back_and_forth() -> Result<(), String> {
        let mut core = Core::default();
        core.execute("solid.box", &json!({ "length": 20, "width": 10, "height": 5 }))?;
        let info = core.execute("timeline.inspect", &json!({ "feature": "Box1" }))?;
        let name = info["inputs"][0]["param"].as_str().ok_or("no parameter")?.to_owned();
        core.execute("parameters.change", &json!({ "name": name, "expression": "35" }))?;
        let length = |c: &Core| {
            let s = c.scene();
            s.max[0] - s.min[0]
        };
        let mut seen = vec![length(&core)];
        for step in ["edit.undo", "edit.redo", "edit.undo"] {
            core.execute(step, &json!({}))?;
            seen.push(length(&core));
        }
        let want = [35.0, 20.0, 35.0, 20.0];
        if seen.iter().zip(want).all(|(a, b)| (a - b).abs() < 1e-6) { Ok(()) } else { Err(format!("{seen:?}")) }
    }

    /// The viewport's camera, turned into the engine's, sees from the same eye with the same
    /// up, rolled or not.
    #[test]
    fn the_view_camera_becomes_the_engines() -> Result<(), String> {
        for up in [[0.0, 0.0, 1.0], [0.3, -0.2, 0.93]] {
            let view = ViewCamera { eye: [120.0, -80.0, 60.0], target: [5.0, 2.0, 1.0], up, fov: 0.5 };
            let cam = view.to_engine();
            let eye = cam.eye();
            let dist = ((eye.x - 120.0).powi(2) + (eye.y + 80.0).powi(2) + (eye.z - 60.0).powi(2)).sqrt();
            // The up given need not be square to the view: compare it with the camera's, both
            // made square to the view direction.
            let back = cam.back();
            let u = cad_values::Vec3::new(up[0], up[1], up[2]);
            let want = (u - back * u.dot(back)).normalized().ok_or("up along the view")?;
            let (_, got, _) = cam.basis();
            if dist > 1e-9 || want.dot(got) < 1.0 - 1e-9 {
                return Err(format!("eye off by {dist}, up {got:?} for {want:?}"));
            }
        }
        Ok(())
    }

    /// A render of the view comes back as a PNG of the size asked for.
    #[test]
    fn the_view_renders() -> Result<(), String> {
        let mut core = Core::default();
        core.execute("solid.box", &json!({ "length": 20, "width": 10, "height": 5 }))?;
        let out = std::env::temp_dir().join(format!("trigon-core-render-{}.png", std::process::id()));
        let path = out.display().to_string();
        let camera = ViewCamera { eye: [60.0, -60.0, 40.0], target: [10.0, 5.0, 2.5], up: [0.0, 0.0, 1.0], fov: 0.5 };
        match core.render(&path, 64, 48, 4, camera) {
            // No GPU on this machine (a CI container): nothing to render with.
            Err(e) if e.contains("adapter") || e.contains("GPU") || e.contains("unavailable") => return Ok(()),
            Err(e) => return Err(e),
            Ok(_) => {}
        }
        let bytes = std::fs::read(&out).got()?;
        let _ = std::fs::remove_file(&out);
        let size =
            (u32::from_be_bytes([bytes[16], bytes[17], bytes[18], bytes[19]]), u32::from_be_bytes([bytes[20], bytes[21], bytes[22], bytes[23]]));
        if bytes.starts_with(b"\x89PNG") && size == (64, 48) { Ok(()) } else { Err(format!("{size:?}")) }
    }

    /// What a drag on a selected face sends: the point it was held at and the distance read;
    /// pulling a box's top 5 mm makes it 10 mm tall, pushing it back 3 mm leaves 7.
    #[test]
    fn a_dragged_face_pushes_and_pulls() -> Result<(), String> {
        let mut core = Core::default();
        core.execute("solid.box", &json!({ "length": 20, "width": 10, "height": 5 }))?;
        let height = |c: &Core| {
            let s = c.scene();
            s.max[2] - s.min[2]
        };
        core.execute("solid.press_pull", &json!({ "face": [10, 5, 5], "distance": 5.0 }))?;
        let pulled = height(&core);
        core.execute("solid.press_pull", &json!({ "face": [10, 5, 10], "distance": -3.0 }))?;
        let pushed = height(&core);
        if (pulled - 10.0).abs() < 1e-6 && (pushed - 7.0).abs() < 1e-6 { Ok(()) } else { Err(format!("{pulled}, then {pushed}")) }
    }

    /// A level line sent with `infer` comes back with a horizontal constraint (what keeps a
    /// squared-up line square through later edits).
    #[test]
    fn an_inferred_level_line_is_constrained_level() -> Result<(), String> {
        let mut core = Core::default();
        core.execute("sketch.create", &json!({ "plane": "XY" }))?;
        let reply = core.execute("sketch.line", &json!({ "points": [[0, 0], [20, 0]], "infer": true }))?;
        let constraints = reply["created"]["constraints"].as_array().map_or(0, Vec::len);
        if constraints >= 1 { Ok(()) } else { Err(format!("no constraint in {reply}")) }
    }

    /// A box draws to a PDF, and its SVG shows its true sizes.
    #[test]
    fn a_box_draws() -> Result<(), String> {
        let mut core = Core::default();
        core.execute("solid.box", &json!({ "length": 100, "width": 40, "height": 10 }))?;
        let dir = std::env::temp_dir().join(format!("trigon-core-drawing-{}", std::process::id()));
        std::fs::create_dir_all(&dir).got()?;
        let pdf = dir.join("box.pdf").display().to_string();
        let svg = dir.join("box.svg").display().to_string();
        core.drawing(&pdf)?;
        let said = core.drawing(&svg)?;
        let (pdf_bytes, svg_text) = (std::fs::read(&pdf).got()?, std::fs::read_to_string(&svg).got()?);
        let _ = std::fs::remove_dir_all(&dir);
        if !pdf_bytes.starts_with(b"%PDF") || !svg_text.contains(">100<") || !svg_text.contains(">40<") {
            return Err(format!("not a drawing of the box ({said})"));
        }
        Ok(())
    }

    /// Saved and opened again, a design is the same; a Trigon document too.
    #[test]
    fn a_design_saves_and_opens_again() -> Result<(), String> {
        let dir = std::env::temp_dir().join(format!("trigon-core-{}", std::process::id()));
        std::fs::create_dir_all(&dir).got()?;
        let mut core = Core::default();
        core.execute("solid.cylinder", &json!({ "radius": 10, "height": 30 }))?;
        for name in ["c.solidcraft", "c.trigon"] {
            let path = dir.join(name).display().to_string();
            core.save(&path)?;
            let mut again = Core::default();
            again.open(&path)?;
            let n = again.scene().bodies.len();
            if n != 1 {
                return Err(format!("{name}: {n} bodies"));
            }
        }
        let _ = std::fs::remove_dir_all(&dir);
        Ok(())
    }

    /// What is hidden stays hidden when the design is saved and opened again.
    #[test]
    fn visibility_is_saved_with_the_design() -> Result<(), String> {
        let dir = std::env::temp_dir().join(format!("trigon-core-vis-{}", std::process::id()));
        std::fs::create_dir_all(&dir).got()?;
        let mut core = Core::default();
        core.execute("solid.box", &json!({ "length": 20, "width": 10, "height": 5 }))?;
        let name = core.bodies()["bodies"][0]["name"].as_str().ok_or("no body")?.to_string();
        core.execute("browser.visibility", &json!({ "visible": false, "items": [name] }))?;
        let path = dir.join("v.trigon").display().to_string();
        core.save(&path)?;
        let mut again = Core::default();
        again.open(&path)?;
        let listed = again.bodies();
        let _ = std::fs::remove_dir_all(&dir);
        if listed["bodies"][0]["visible"] != json!(false) { Err(format!("after opening: {listed}")) } else { Ok(()) }
    }

    /// A drawing's title block names the design as its file does (the app writes the drawing
    /// as `<document name>.pdf`), not the engine's default name.
    #[test]
    fn a_drawing_is_titled_after_its_file() -> Result<(), String> {
        let dir = std::env::temp_dir().join(format!("trigon-core-title-{}", std::process::id()));
        std::fs::create_dir_all(&dir).got()?;
        let mut core = Core::default();
        core.execute("solid.box", &json!({ "length": 20, "width": 10, "height": 5 }))?;
        let out = dir.join("Bracket 7.svg");
        core.drawing(&out.display().to_string())?;
        let svg = std::fs::read_to_string(&out).got()?;
        let _ = std::fs::remove_dir_all(&dir);
        if svg.contains("Bracket 7") { Ok(()) } else { Err("the title block does not name the design".into()) }
    }

    /// A section as the app asks for it: the front view cut through the middle of a box with
    /// a hole, labelled and hatched.
    #[test]
    fn a_drawing_cuts_a_section() -> Result<(), String> {
        let dir = std::env::temp_dir().join(format!("trigon-core-section-{}", std::process::id()));
        std::fs::create_dir_all(&dir).got()?;
        let mut core = Core::default();
        core.execute("solid.box", &json!({ "length": 40, "width": 20, "height": 10 }))?;
        let out = dir.join("cut.svg");
        let said = core.drawing_with(&out.display().to_string(), &json!({ "section": { "view": "Front", "offset": 0.0 } }));
        let svg = std::fs::read_to_string(&out).unwrap_or_default();
        let _ = std::fs::remove_dir_all(&dir);
        said?;
        if svg.contains(">SECTION A-A<") { Ok(()) } else { Err("the drawing has no section".into()) }
    }

    /// A half section as the app asks for it: the front view's right half cut, the cutting
    /// plane with one letter.
    #[test]
    fn a_drawing_cuts_a_half_section() -> Result<(), String> {
        let dir = std::env::temp_dir().join(format!("trigon-core-half-{}", std::process::id()));
        std::fs::create_dir_all(&dir).got()?;
        let mut core = Core::default();
        core.execute("solid.box", &json!({ "length": 40, "width": 20, "height": 10 }))?;
        let out = dir.join("half.svg");
        let said = core.drawing_with(&out.display().to_string(), &json!({ "section": { "view": "Front", "offset": 0.0, "half": true } }));
        let svg = std::fs::read_to_string(&out).unwrap_or_default();
        let _ = std::fs::remove_dir_all(&dir);
        said?;
        let letters = svg.matches(">A<").count();
        if svg.contains(">SECTION A-A<") && letters == 1 { Ok(()) } else { Err(format!("a half section with {letters} letters")) }
    }

    /// An offset section as the app asks for it: the plane steps from 5 mm behind the middle to
    /// 5 mm in front of it half way along; the sheet is cut and labelled, with both letters.
    #[test]
    fn a_drawing_cuts_an_offset_section() -> Result<(), String> {
        let dir = std::env::temp_dir().join(format!("trigon-core-offset-{}", std::process::id()));
        std::fs::create_dir_all(&dir).got()?;
        let mut core = Core::default();
        core.execute("solid.box", &json!({ "length": 40, "width": 20, "height": 10 }))?;
        let out = dir.join("offset.svg");
        let section = json!({ "view": "Front", "offset": -5.0, "half": false, "steps": [{ "at": 0.0, "offset": 5.0 }] });
        let said = core.drawing_with(&out.display().to_string(), &json!({ "section": section }));
        let svg = std::fs::read_to_string(&out).unwrap_or_default();
        let _ = std::fs::remove_dir_all(&dir);
        said?;
        let letters = svg.matches(">A<").count();
        if svg.contains(">SECTION A-A<") && letters == 2 { Ok(()) } else { Err(format!("an offset section with {letters} letters")) }
    }

    /// Measure with nothing picked gives each body's centre of mass and mass, which the app
    /// combines: a 40 × 20 × 10 box from the origin balances at its middle.
    #[test]
    fn measure_gives_each_bodys_centre_of_mass() -> Result<(), String> {
        let mut core = Core::default();
        core.execute("solid.box", &json!({ "length": 40, "width": 20, "height": 10 }))?;
        let m = core.execute("inspect.measure", &json!({}))?;
        let c: Vec<f64> = m["bodies"][0]["center_of_mass"].as_array().into_iter().flatten().filter_map(Value::as_f64).collect();
        let ok = c.len() == 3
            && c.iter().zip([20.0, 10.0, 5.0]).all(|(x, y)| (x - y).abs() < 1e-6)
            && m["bodies"][0]["mass_g"].as_f64().is_some_and(|g| g > 0.0);
        if ok { Ok(()) } else { Err(format!("centre {c:?}; {m}")) }
    }

    /// A hole table as the app asks for it: the top view's hole tagged and listed.
    #[test]
    fn a_drawing_lists_the_holes() -> Result<(), String> {
        let dir = std::env::temp_dir().join(format!("trigon-core-holes-{}", std::process::id()));
        std::fs::create_dir_all(&dir).got()?;
        let mut core = Core::default();
        core.execute("solid.box", &json!({ "length": 40, "width": 20, "height": 10 }))?;
        core.execute("solid.hole", &json!({ "position": [12.0, 10.0, 10.0], "diameter": 6.0, "depth": 10.0 }))?;
        let out = dir.join("holes.svg");
        core.drawing_with(&out.display().to_string(), &json!({ "hole_table": "Top" }))?;
        let svg = std::fs::read_to_string(&out).unwrap_or_default();
        let _ = std::fs::remove_dir_all(&dir);
        if svg.contains(">TAG<") && svg.contains(">A1<") { Ok(()) } else { Err("no hole table".into()) }
    }

    /// A detail view as the app asks for it: the top view's hole drawn twice as large.
    #[test]
    fn a_drawing_details_the_hole() -> Result<(), String> {
        let dir = std::env::temp_dir().join(format!("trigon-core-detail-{}", std::process::id()));
        std::fs::create_dir_all(&dir).got()?;
        let mut core = Core::default();
        core.execute("solid.box", &json!({ "length": 40, "width": 20, "height": 10 }))?;
        core.execute("solid.hole", &json!({ "position": [12.0, 10.0, 10.0], "diameter": 6.0, "depth": 10.0 }))?;
        let out = dir.join("detail.svg");
        core.drawing_with(&out.display().to_string(), &json!({ "detail": { "view": "Top", "factor": 2.0 } }))?;
        let svg = std::fs::read_to_string(&out).unwrap_or_default();
        let _ = std::fs::remove_dir_all(&dir);
        if svg.contains(">DETAIL A (") { Ok(()) } else { Err("no detail view".into()) }
    }

    /// The parts list: an assembly's components counted from its bill of materials, two of one
    /// part as one row of two; a design without components lists its bodies.
    #[test]
    fn a_drawing_lists_the_parts() -> Result<(), String> {
        let dir = std::env::temp_dir().join(format!("trigon-core-parts-{}", std::process::id()));
        std::fs::create_dir_all(&dir).got()?;
        let draw = |core: &mut Core, name: &str| -> Result<String, String> {
            let out = dir.join(name);
            core.drawing_with(&out.display().to_string(), &json!({ "parts_list": true }))?;
            std::fs::read_to_string(&out).got()
        };
        let mut core = Core::default();
        core.execute("solid.box", &json!({ "length": 40, "width": 40, "height": 10, "operation": "new", "body_name": "Base" }))?;
        core.execute("solid.box", &json!({ "length": 20, "width": 4, "height": 4, "operation": "new", "body_name": "Arm" }))?;
        let bodies = draw(&mut core, "bodies.svg")?;
        core.execute("component.from_bodies", &json!({ "bodies": ["Base", "Arm"] }))?;
        core.execute("occurrence.copy", &json!({ "component": "Arm", "translate": [0, 30, 0] }))?;
        let parts = draw(&mut core, "parts.svg")?;
        let plain = {
            let out = dir.join("plain.svg");
            core.drawing(&out.display().to_string())?;
            std::fs::read_to_string(&out).got()?
        };
        let _ = std::fs::remove_dir_all(&dir);
        let cell = |text: &str| format!(">{text}<");
        for want in ["QTY", "Base", "Arm"] {
            if !bodies.contains(&cell(want)) {
                return Err(format!("the bodies' parts list lacks {want}"));
            }
        }
        if !(parts.contains(&cell("Arm")) && parts.contains(&cell("2"))) {
            return Err("the assembly's parts list does not count two arms".into());
        }
        // A balloon for each row, the bodies' and the assembly's: a circle of radius 5 mm.
        for (svg, what) in [(&bodies, "bodies"), (&parts, "assembly")] {
            let balloons = svg.matches(r#"r="5""#).count();
            if balloons != 2 {
                return Err(format!("{balloons} balloons on the {what}' drawing"));
            }
        }
        if plain.contains(&cell("QTY")) { Err("a parts list nobody asked for".into()) } else { Ok(()) }
    }

    /// A material on one face: listed under the face, over the body's own, saved with the
    /// design, and cleared from that face alone.
    #[test]
    fn a_face_takes_its_own_material() -> Result<(), String> {
        let mut core = Core::default();
        core.execute("solid.box", &json!({ "length": 20, "width": 10, "height": 5, "body_name": "Block" }))?;
        core.set_look(&json!({ "assign": { "body": "Block", "material": "gold" } }))?;
        core.set_look(&json!({ "assign": { "body": "Block", "face": 2, "material": "glass-clear" } }))?;
        let faces = |core: &Core| core.looks()["face_assignments"].as_array().cloned().unwrap_or_default();
        let listed = faces(&core);
        if listed.len() != 1 || listed[0]["body"] != "Block" || listed[0]["face"] != 2 || listed[0]["material"] != "glass-clear" {
            return Err(format!("face materials: {listed:?}"));
        }
        if core.looks()["assignments"]["Block"] != "gold" {
            return Err("the body keeps its own material".into());
        }
        let dir = std::env::temp_dir().join(format!("trigon-core-face-look-{}", std::process::id()));
        std::fs::create_dir_all(&dir).got()?;
        let path = dir.join("faces.trigon").display().to_string();
        core.save(&path)?;
        let mut again = Core::default();
        again.open(&path)?;
        let _ = std::fs::remove_dir_all(&dir);
        if faces(&again).len() != 1 {
            return Err("the face material is not saved".into());
        }
        core.set_look(&json!({ "unassign": { "body": "Block", "face": 2 } }))?;
        if !faces(&core).is_empty() || core.looks()["assignments"]["Block"] != "gold" {
            return Err(format!("clearing the face: faces {:?}, body {}", faces(&core), core.looks()["assignments"]["Block"]));
        }
        Ok(())
    }

    /// The Render workspace: a library material put on a body shows in the scene (and the
    /// scene's revision moves, so the viewport redraws), is listed as the body's, and is
    /// saved with the design; the lighting changes and is checked.
    #[test]
    fn looks_are_assigned_shown_and_saved() -> Result<(), String> {
        let mut core = Core::default();
        core.execute("solid.box", &json!({ "length": 20, "width": 10, "height": 5 }))?;
        let name = core.bodies()["bodies"][0]["name"].as_str().ok_or("no body")?.to_string();
        let looks = core.looks();
        if looks["materials"].as_array().map_or(0, Vec::len) < 12 || looks["presets"].as_array().map_or(0, Vec::len) < 3 {
            return Err(format!("library or presets missing: {looks}"));
        }
        let before = core.scene().revision;
        core.set_look(&json!({ "assign": { "body": name, "material": "gold" } }))?;
        let scene = core.scene();
        if scene.revision == before || scene.bodies[0].metallic < 0.99 {
            return Err("the gold did not show".into());
        }
        if core.looks()["assignments"][&name] != json!("gold") {
            return Err(format!("not listed: {}", core.looks()["assignments"]));
        }
        core.set_look(&json!({ "scene": { "preset": "sunset", "intensity": 1.5, "exposure_ev": 0.5 } }))?;
        if core.looks()["scene"]["preset"] != json!("sunset") {
            return Err("the lighting did not change".into());
        }
        if core.looks()["scene"]["ground_shadow"] != json!(true) {
            return Err(format!("a scene's ground shadow is not on to begin with: {}", core.looks()["scene"]));
        }
        core.set_look(&json!({ "scene": { "ground_shadow": false } }))?;
        if core.set_look(&json!({ "scene": { "preset": "nowhere" } })).is_ok() || core.looks()["scene"]["preset"] != json!("sunset") {
            return Err("an unknown preset was taken".into());
        }
        if core.set_look(&json!({ "assign": { "body": name, "material": "unobtainium" } })).is_ok() {
            return Err("an unknown material was taken".into());
        }
        let dir = std::env::temp_dir().join(format!("trigon-core-looks-{}", std::process::id()));
        std::fs::create_dir_all(&dir).got()?;
        let path = dir.join("l.trigon").display().to_string();
        core.save(&path)?;
        let mut again = Core::default();
        again.open(&path)?;
        let _ = std::fs::remove_dir_all(&dir);
        if again.looks()["assignments"][&name] != json!("gold") {
            return Err("not saved".into());
        }
        if again.looks()["scene"]["ground_shadow"] != json!(false) {
            return Err(format!("the ground shadow switched off was not saved: {}", again.looks()["scene"]));
        }
        again.set_look(&json!({ "unassign": name }))?;
        if again.scene().bodies[0].metallic > 0.01 { Err("unassigned body kept its metal".into()) } else { Ok(()) }
    }

    /// A custom material: the bar under its own weight in a material given by its numbers
    /// (steel's) answers as steel does; a custom one without a density cannot take gravity, and
    /// impossible numbers are refused.
    #[test]
    fn a_stress_study_takes_a_custom_material() -> Result<(), String> {
        let mut core = Core::default();
        core.execute("solid.box", &json!({ "length": 60, "width": 10, "height": 10 }))?;
        let name = core.bodies()["bodies"][0]["name"].as_str().ok_or("no body")?.to_string();
        let faces = core.sim_faces(&name)?;
        let fixed = faces["faces"]
            .as_array()
            .and_then(|f| f.iter().find(|f| f["normal"][0].as_f64() == Some(-1.0)))
            .and_then(|f| f["face"].as_u64())
            .ok_or("no end")?;
        let study = |material: Value| json!({ "body": name, "material": material, "fixed": [fixed], "loads": [{ "gravity": [0.0, 0.0, -9.81] }], "elements": 3000 });
        let steel = core.simulate(&study(json!("steel")))?;
        let custom =
            core.simulate(&study(json!({ "youngs_modulus": 210000.0, "poisson_ratio": 0.3, "yield_strength": 250.0, "density": 7850.0 })))?;
        let f = |r: &Value, k: &str| r[k].as_f64().unwrap_or(f64::NAN);
        for k in ["max_von_mises", "max_displacement", "safety_factor"] {
            if (f(&steel, k) - f(&custom, k)).abs() > 1e-9 * f(&steel, k).abs().max(1.0) {
                return Err(format!("{k}: steel {} vs custom {}", f(&steel, k), f(&custom, k)));
            }
        }
        if core.simulate(&study(json!({ "youngs_modulus": 1000.0, "poisson_ratio": 0.3 }))).is_ok() {
            return Err("gravity without a density".into());
        }
        if core.simulate(&study(json!({ "youngs_modulus": -5.0, "poisson_ratio": 0.3, "density": 1000.0 }))).is_ok() {
            return Err("a negative stiffness was taken".into());
        }
        Ok(())
    }

    /// The wind tunnel as the app runs it: a block in air along +X is pushed downstream
    /// (drag along +X, a plausible bluff-body coefficient), and its surface is coloured by
    /// pressure, highest where the flow meets it.
    #[test]
    fn a_wind_tunnel_run_pushes_and_colours_the_body() -> Result<(), String> {
        let mut core = Core::default();
        core.execute("solid.box", &json!({ "length": 20, "width": 20, "height": 20 }))?;
        let name = core.bodies()["bodies"][0]["name"].as_str().ok_or("no body")?.to_string();
        let r = core.execute(
            "trigon.wind_tunnel",
            &json!({ "body": name, "fluid": "air", "speed": 2.0, "direction": [1.0, 0.0, 0.0], "cells": 40000, "flow_times": 6.0 }),
        )?;
        let cd = r["drag_coefficient"].as_f64().unwrap_or(f64::NAN);
        if !(r["drag_n"].as_f64().unwrap_or(0.0) > 0.0 && (0.3..4.0).contains(&cd)) {
            return Err(format!("no drag downstream: {r}"));
        }
        if r["reynolds"].as_f64().unwrap_or(0.0) <= 0.0 {
            return Err(format!("no Reynolds number: {r}"));
        }
        let scene = core.scene();
        let (positions, values) = (&scene.bodies[0].positions, &scene.bodies[0].values);
        if values.len() != positions.len() / 3 {
            return Err(format!("{} pressure values for {} vertices", values.len(), positions.len() / 3));
        }
        // The upstream face (x = 0) is pressed harder than the downstream one (x = 20).
        let mean = |x: f32| {
            let v: Vec<f32> = values.iter().enumerate().filter(|(i, _)| (positions[i * 3] - x).abs() < 1e-3).map(|(_, v)| *v).collect();
            v.iter().sum::<f32>() / v.len().max(1) as f32
        };
        if mean(0.0) <= mean(20.0) { Err(format!("front {} not above back {}", mean(0.0), mean(20.0))) } else { Ok(()) }
    }

    /// The curvature map: each vertex's value is how sharply its face bends there, 1 at the
    /// map's radius or tighter. A cylinder of that radius reads 1 on its side and 0 on its flat
    /// caps; switched off, nothing is shown.
    #[test]
    fn the_curvature_map_reads_a_cylinder() -> Result<(), String> {
        let mut core = Core::default();
        core.execute("solid.cylinder", &json!({ "radius": 20, "height": 30 }))?;
        core.execute("trigon.curvature_map", &json!({ "radius": 10 }))?;
        let scene = core.scene();
        let body = scene.bodies.first().ok_or("no body")?;
        if body.values.len() * 3 != body.positions.len() {
            return Err(format!("{} values for {} vertices", body.values.len(), body.positions.len() / 3));
        }
        // Side vertices have a normal across the axis (Z), cap vertices along it.
        let (mut side, mut cap) = (Vec::new(), Vec::new());
        for (v, n) in body.values.iter().zip(body.normals.chunks(3)) {
            if n[2].abs() > 0.99 {
                cap.push(*v)
            } else if n[2].abs() < 0.01 {
                side.push(*v)
            }
        }
        let mean = |v: &[f32]| v.iter().sum::<f32>() / v.len().max(1) as f32;
        // A radius of 20 against the map's 10: half way.
        if side.is_empty() || cap.is_empty() || (mean(&side) - 0.5).abs() > 0.06 || mean(&cap) > 0.01 {
            return Err(format!("side {:.3} over {}, caps {:.3} over {}", mean(&side), side.len(), mean(&cap), cap.len()));
        }
        core.execute("trigon.curvature_map", &json!({ "radius": null }))?;
        if !core.scene().bodies[0].values.is_empty() {
            return Err("the map stays after it is switched off".into());
        }
        Ok(())
    }

    /// The flow on a slice: a vertical plane along the flow through the part's middle, sampled
    /// on a grid; far ahead of the part the air moves at the free stream's speed, inside the
    /// part there is no fluid, and in the wake behind it the air is slower.
    #[test]
    fn a_wind_tunnel_run_samples_a_slice() -> Result<(), String> {
        let mut core = Core::default();
        core.execute("solid.box", &json!({ "length": 20, "width": 20, "height": 20 }))?;
        let name = core.bodies()["bodies"][0]["name"].as_str().ok_or("no body")?.to_string();
        let r = core.execute(
            "trigon.wind_tunnel",
            &json!({ "body": name, "speed": 2.0, "direction": [1.0, 0.0, 0.0], "cells": 120000, "flow_times": 10.0 }),
        )?;
        let slice = &r["slice"];
        let (w, h) = (slice["samples"][0].as_u64().unwrap_or(0) as usize, slice["samples"][1].as_u64().unwrap_or(0) as usize);
        let speed: Vec<f64> = slice["speed"].as_array().into_iter().flatten().filter_map(Value::as_f64).collect();
        let fluid: Vec<bool> = slice["fluid"].as_array().into_iter().flatten().filter_map(Value::as_bool).collect();
        if w < 40 || h < 20 || speed.len() != w * h || fluid.len() != w * h {
            return Err(format!("a {w} × {h} slice with {} speeds, {} flags", speed.len(), fluid.len()));
        }
        // Where along the slice (0…1 of its width) the part is, from the slice's own extent.
        let (x0, width) = (slice["origin"][0].as_f64().unwrap_or(0.0), slice["width"].as_f64().unwrap_or(1.0));
        let column = |x: f64| (((x - x0) / width) * w as f64) as usize;
        let mid = h / 2;
        let at = |c: usize| speed.get(mid * w + c.min(w - 1)).copied().unwrap_or(0.0);
        let solid = !fluid.get(mid * w + column(10.0)).copied().unwrap_or(true);
        let ahead = at(column(-15.0));
        let wake = at(column(30.0));
        if !solid || (ahead - 2.0).abs() > 0.5 || wake >= ahead {
            return Err(format!("solid at the part: {solid}, speed ahead {ahead:.2}, in the wake {wake:.2}"));
        }
        Ok(())
    }

    /// Several bodies in the tunnel: two blocks in a row, run together, both coloured on one
    /// pressure scale; the second sits in the first's wake, so its face to the flow is pressed
    /// less than the first's.
    #[test]
    fn a_wind_tunnel_takes_several_bodies() -> Result<(), String> {
        let mut core = Core::default();
        core.execute("solid.box", &json!({ "length": 20, "width": 20, "height": 20, "operation": "new", "body_name": "Front" }))?;
        core.execute(
            "solid.box",
            &json!({ "length": 20, "width": 20, "height": 20, "corner": [40.0, 0.0, 0.0], "operation": "new", "body_name": "Back" }),
        )?;
        let r = core.execute(
            "trigon.wind_tunnel",
            // Long and fine enough for the flow to develop (at 60 000 cells and 6 flow times the
            // front face had not yet reached its stagnation pressure).
            &json!({ "bodies": ["Front", "Back"], "fluid": "air", "speed": 2.0, "direction": [1.0, 0.0, 0.0], "cells": 200000, "flow_times": 15.0 }),
        )?;
        if r["drag_n"].as_f64().unwrap_or(0.0) <= 0.0 || r["bodies"].as_array().map_or(0, Vec::len) != 2 {
            return Err(format!("two bodies, pushed downstream: {r}"));
        }
        let scene = core.scene();
        let values = |name: &str| scene.bodies.iter().find(|b| b.name == name).map(|b| (b.values.clone(), b.positions.len() / 3));
        let (front, front_n) = values("Front").ok_or("no front")?;
        let (back, back_n) = values("Back").ok_or("no back")?;
        if front.len() != front_n || back.len() != back_n {
            return Err(format!("pressure on both: {}/{front_n}, {}/{back_n}", front.len(), back.len()));
        }
        // The back block's face to the flow (x = 40) is in the first one's wake: pressed less
        // than the first one's (x = 0).
        let face_mean = |name: &str, x: f32| {
            let b = scene.bodies.iter().find(|b| b.name == name)?;
            let v: Vec<f32> = b.values.iter().enumerate().filter(|(i, _)| (b.positions[i * 3] - x).abs() < 1e-3).map(|(_, v)| *v).collect();
            (!v.is_empty()).then(|| v.iter().sum::<f32>() / v.len() as f32)
        };
        let (first, second) = (face_mean("Front", 0.0).ok_or("no front face")?, face_mean("Back", 40.0).ok_or("no back face")?);
        if first <= second { Err(format!("the shielded face {second} is pressed as hard as the open one {first}")) } else { Ok(()) }
    }

    /// A study in one of the newer materials: the same bar pulled the same way in brass and
    /// in steel carries about the same stress (statics), stretches by their stiffnesses' ratio,
    /// and is as safe as brass's yield allows.
    #[test]
    fn a_stress_study_takes_the_newer_materials() -> Result<(), String> {
        let mut core = Core::default();
        core.execute("solid.box", &json!({ "length": 60, "width": 10, "height": 10 }))?;
        let name = core.bodies()["bodies"][0]["name"].as_str().ok_or("no body")?.to_string();
        let faces = core.sim_faces(&name)?;
        let along = |x: f64| -> Option<u64> {
            faces["faces"].as_array()?.iter().find(|f| f["normal"][0].as_f64().is_some_and(|n| (n - x).abs() < 1e-6))?["face"].as_u64()
        };
        let (fixed, pulled) = (along(-1.0).ok_or("no fixed face")?, along(1.0).ok_or("no pulled face")?);
        let mut run = |material: &str| {
            core.simulate(&json!({ "body": name, "material": material, "fixed": [fixed],
                "loads": [{ "faces": [pulled], "force": [1000.0, 0.0, 0.0] }], "elements": 3000 }))
        };
        let (steel, brass) = (run("steel")?, run("brass")?);
        let f = |r: &Value, k: &str| r[k].as_f64().unwrap_or(f64::NAN);
        let stretch = f(&brass, "max_displacement") / f(&steel, "max_displacement");
        let safety = f(&brass, "safety_factor") * f(&brass, "max_von_mises");
        if (stretch - 210.0 / 97.0).abs() > 0.2 || (safety - 310.0).abs() > 1.0 {
            return Err(format!("brass stretches {stretch}× steel (want {}), yield {safety} (want 310)", 210.0 / 97.0));
        }
        Ok(())
    }

    /// The Simulation workspace: a bar held at one end and pulled at the other carries stress,
    /// shown on the scene's vertices (0 to 1 of the largest) until the design changes; the
    /// study's numbers balance (reaction against load) and a steel bar is safe.
    #[test]
    fn a_stress_study_colours_the_body() -> Result<(), String> {
        let mut core = Core::default();
        core.execute("solid.box", &json!({ "length": 60, "width": 10, "height": 10 }))?;
        let name = core.bodies()["bodies"][0]["name"].as_str().ok_or("no body")?.to_string();
        let faces = core.sim_faces(&name)?;
        let along = |x: f64| -> Result<u32, String> {
            faces["faces"]
                .as_array()
                .ok_or("no faces")?
                .iter()
                .find(|f| f["normal"][0].as_f64().is_some_and(|n| (n - x).abs() < 1e-6))
                .and_then(|f| f["face"].as_u64())
                .map(|f| f as u32)
                .ok_or_else(|| format!("no face facing x = {x}"))
        };
        let (fixed, pulled) = (along(-1.0)?, along(1.0)?);
        let r = core.simulate(&json!({ "body": name, "material": "steel", "fixed": [fixed],
            "loads": [{ "faces": [pulled], "force": [1000.0, 0.0, 0.0] }], "elements": 3000 }))?;
        let reaction = r["reaction_force"][0].as_f64().ok_or("no reaction")?;
        if (reaction + 1000.0).abs() > 20.0 || r["max_von_mises"].as_f64().unwrap_or(0.0) <= 0.0 {
            return Err(format!("unbalanced or no stress: {r}"));
        }
        if r["safety_factor"].as_f64().unwrap_or(0.0) < 1.0 {
            return Err(format!("a steel bar under 1 kN should be safe: {r}"));
        }
        core.set_sim_field(Some("stress"))?;
        let scene = core.scene();
        let values = &scene.bodies[0].values;
        if values.len() != scene.bodies[0].positions.len() / 3 || !values.iter().any(|v| *v > 0.5) || values.iter().any(|v| !(0.0..=1.0).contains(v))
        {
            return Err(format!("{} values for {} vertices", values.len(), scene.bodies[0].positions.len() / 3));
        }
        core.execute("solid.box", &json!({ "length": 5, "width": 5, "height": 5 }))?;
        if core.scene().bodies.iter().any(|b| !b.values.is_empty()) { Err("results outlived the design they were for".into()) } else { Ok(()) }
    }

    /// Natural frequencies: a steel bar 60 x 10 x 10 mm clamped at one end comes back with its
    /// lowest modes, the first near beam theory's 2320 Hz (shear lowers a bar this stubby a
    /// little); the body is coloured by the mode shown, and another mode can be shown.
    #[test]
    fn a_clamped_bar_has_its_natural_frequencies() -> Result<(), String> {
        let mut core = Core::default();
        core.execute("solid.box", &json!({ "length": 60, "width": 10, "height": 10 }))?;
        let name = core.bodies()["bodies"][0]["name"].as_str().ok_or("no body")?.to_string();
        let faces = core.sim_faces(&name)?;
        let clamp = faces["faces"]
            .as_array()
            .ok_or("no faces")?
            .iter()
            .find(|f| f["normal"][0].as_f64().is_some_and(|n| (n + 1.0).abs() < 1e-6))
            .and_then(|f| f["face"].as_u64())
            .ok_or("no face facing -x")?;
        let r = core.execute("trigon.modes", &json!({ "body": name, "material": "steel", "fixed": [clamp], "modes": 3, "elements": 2000 }))?;
        let f: Vec<f64> = r["frequencies_hz"].as_array().ok_or(format!("no frequencies: {r}"))?.iter().filter_map(Value::as_f64).collect();
        if f.len() != 3 || f.windows(2).any(|w| w[0] > w[1]) {
            return Err(format!("not three modes lowest first: {f:?}"));
        }
        if !(2320.0 * 0.9..2320.0 * 1.02).contains(&f[0]) {
            return Err(format!("the first mode is {:.0} Hz, beam theory 2320 Hz", f[0]));
        }
        let shown = |core: &Core| core.scene().bodies[0].values.clone();
        let first = shown(&core);
        if first.len() != core.scene().bodies[0].positions.len() / 3 || !first.iter().any(|v| *v > 0.99) {
            return Err("the mode's movement is not shown on the body".into());
        }
        core.execute("trigon.show_mode", &json!({ "mode": 2 }))?;
        if shown(&core) == first {
            return Err("showing the third mode changed nothing".into());
        }
        if core.execute("trigon.show_mode", &json!({ "mode": 3 })).is_ok() {
            return Err("a mode that was not found was shown".into());
        }
        // The mode shown swings: each vertex's movement in it goes with the scene, largest 1,
        // none at the clamp.
        let body = &core.scene().bodies[0];
        if body.motion.len() != body.positions.len() {
            return Err(format!("{} motion floats for {} position floats", body.motion.len(), body.positions.len()));
        }
        let largest = body.motion.chunks(3).map(|m| (m[0] * m[0] + m[1] * m[1] + m[2] * m[2]).sqrt()).fold(0.0_f32, f32::max);
        let at_clamp = body
            .positions
            .chunks(3)
            .zip(body.motion.chunks(3))
            .filter(|(p, _)| p[0].abs() < 1e-4)
            .map(|(_, m)| (m[0] * m[0] + m[1] * m[1] + m[2] * m[2]).sqrt())
            .fold(0.0_f32, f32::max);
        if (largest - 1.0).abs() > 0.05 || at_clamp > 1e-4 {
            return Err(format!("the swing is {largest} at most and {at_clamp} at the clamp"));
        }
        core.set_sim_field(Some("stress"))?;
        if core.scene().bodies[0].motion.is_empty() { Ok(()) } else { Err("a body swings with stress shown".into()) }
    }

    /// Steady heat: a steel bar 60 x 10 x 10 mm held at 20 C at one end with 5 W put in at the
    /// other runs P L / (k A) = 60 K hotter there (k = 50 W/m K): 80 C. The body shows its
    /// temperatures, coolest to hottest; an unknown conductivity is refused.
    #[test]
    fn a_heated_bar_has_its_temperatures() -> Result<(), String> {
        let mut core = Core::default();
        core.execute("solid.box", &json!({ "length": 60, "width": 10, "height": 10 }))?;
        let name = core.bodies()["bodies"][0]["name"].as_str().ok_or("no body")?.to_string();
        let faces = core.sim_faces(&name)?;
        let facing = |x: f64| {
            faces["faces"]
                .as_array()
                .into_iter()
                .flatten()
                .find(|f| f["normal"][0].as_f64().is_some_and(|n| (n - x).abs() < 1e-6))
                .and_then(|f| f["face"].as_u64())
                .ok_or(format!("no face facing x = {x}"))
        };
        let (cold, hot) = (facing(-1.0)?, facing(1.0)?);
        let r = core.execute(
            "trigon.heat",
            &json!({ "body": name, "material": "steel", "temperatures": [{ "faces": [cold], "celsius": 20.0 }],
                     "heat": [{ "faces": [hot], "watts": 5.0 }], "elements": 3000 }),
        )?;
        let max = r["max_temperature"].as_f64().ok_or(format!("no temperature: {r}"))?;
        if (max - 80.0).abs() > 1.0 || (r["min_temperature"].as_f64().unwrap_or(0.0) - 20.0).abs() > 1e-6 {
            return Err(format!("not 20 to 80 C: {r}"));
        }
        let values = core.scene().bodies[0].values.clone();
        if !values.iter().any(|v| *v > 0.99) || !values.iter().any(|v| *v < 0.01) {
            return Err("the temperatures are not shown coolest to hottest".into());
        }
        let custom = json!({ "body": name, "material": { "youngs_modulus": 1000.0, "poisson_ratio": 0.3 },
                             "temperatures": [{ "faces": [cold], "celsius": 0.0 }], "heat": [] });
        if core.execute("trigon.heat", &custom).is_ok() {
            return Err("a material with no conductivity ran".into());
        }
        // Cooled by the air instead of held: the bar's 2 600 mm² at h = 25 W/m² K take 5 W away
        // 77 K above the air on average, so the bar (copper: within a few degrees end to end)
        // runs from just below that at its far end to just above it where it is heated.
        let r = core.execute(
            "trigon.heat",
            &json!({ "body": name, "material": "copper", "temperatures": [], "heat": [{ "faces": [hot], "watts": 5.0 }],
                     "convection": { "coefficient": 25.0, "air_celsius": 20.0 }, "elements": 3000 }),
        )?;
        let want = 20.0 + 5.0 / (25.0e-6 * 2600.0);
        let (min, max) = (r["min_temperature"].as_f64().unwrap_or(0.0), r["max_temperature"].as_f64().unwrap_or(0.0));
        if !(min < want && want < max && max - min < 0.1 * (want - 20.0)) {
            return Err(format!("cooled by the air it runs {min:.1} to {max:.1} C, not about {want:.1}: {r}"));
        }
        // Radiating only (no film coefficient), a black body: 5 W from 2 600 mm² is
        // (Ta^4 + P / (sigma A))^(1/4), about 189 C.
        let r = core.execute(
            "trigon.heat",
            &json!({ "body": name, "material": "copper", "temperatures": [], "heat": [{ "faces": [hot], "watts": 5.0 }],
                     "convection": { "emissivity": 1.0, "air_celsius": 20.0 }, "elements": 3000 }),
        )?;
        let want = (293.15f64.powi(4) + 5.0 / (5.670_374e-8 * 2.6e-3)).powf(0.25) - 273.15;
        let (min, max) = (r["min_temperature"].as_f64().unwrap_or(0.0), r["max_temperature"].as_f64().unwrap_or(0.0));
        if !(min < want && want < max) { Err(format!("radiating it runs {min:.1} to {max:.1} C, not about {want:.1}: {r}")) } else { Ok(()) }
    }

    /// Buckling: a steel column 10 x 10 mm, 60 tall, clamped at its foot with 1 kN down on its
    /// top buckles at about Euler's pi^2 E I / (4 L^2) = 120 kN: a load factor near 120. The
    /// buckled shape shows (and swings) on the body as a mode does.
    #[test]
    fn a_column_has_its_buckling_factor() -> Result<(), String> {
        let mut core = Core::default();
        core.execute("solid.box", &json!({ "length": 10, "width": 10, "height": 60 }))?;
        let name = core.bodies()["bodies"][0]["name"].as_str().ok_or("no body")?.to_string();
        let faces = core.sim_faces(&name)?;
        let facing = |z: f64| {
            faces["faces"]
                .as_array()
                .into_iter()
                .flatten()
                .find(|f| f["normal"][2].as_f64().is_some_and(|n| (n - z).abs() < 1e-6))
                .and_then(|f| f["face"].as_u64())
                .ok_or(format!("no face facing z = {z}"))
        };
        let (foot, top) = (facing(-1.0)?, facing(1.0)?);
        let r = core.execute(
            "trigon.buckling",
            &json!({ "body": name, "material": "steel", "fixed": [foot],
                     "loads": [{ "faces": [top], "force": [0.0, 0.0, -1000.0] }], "modes": 2, "elements": 3000 }),
        )?;
        let f: Vec<f64> = r["factors"].as_array().ok_or(format!("no factors: {r}"))?.iter().filter_map(Value::as_f64).collect();
        let euler = std::f64::consts::PI.powi(2) * 210_000.0 * 10f64.powi(4) / 12.0 / (4.0 * 60.0 * 60.0) / 1000.0;
        if f.len() != 2 || ((f[0] - euler) / euler).abs() > 0.08 {
            return Err(format!("load factors {f:?}, Euler {euler:.1}"));
        }
        let body = &core.scene().bodies[0];
        if body.values.is_empty() || body.motion.len() != body.positions.len() {
            return Err("the buckled shape is not shown".into());
        }
        core.execute("trigon.show_mode", &json!({ "mode": 1 }))?;
        Ok(())
    }

    /// Thermal stress through a stress study: a steel bar 60 x 10 x 10 mm clamped at one end and
    /// warmed from 20 to 120 C grows about alpha dT L = 0.072 mm (steel's own expansion); warmed
    /// by a heat study instead (20 C held at the clamp, 5 W in at the far end: 80 C there), it
    /// grows by its mean warming, about half that.
    #[test]
    fn a_warmed_bar_grows_by_its_expansion() -> Result<(), String> {
        let mut core = Core::default();
        core.execute("solid.box", &json!({ "length": 60, "width": 10, "height": 10 }))?;
        let name = core.bodies()["bodies"][0]["name"].as_str().ok_or("no body")?.to_string();
        let faces = core.sim_faces(&name)?;
        let facing = |x: f64| {
            faces["faces"]
                .as_array()
                .into_iter()
                .flatten()
                .find(|f| f["normal"][0].as_f64().is_some_and(|n| (n - x).abs() < 1e-6))
                .and_then(|f| f["face"].as_u64())
                .ok_or(format!("no face facing x = {x}"))
        };
        let (clamp, far) = (facing(-1.0)?, facing(1.0)?);
        let warmed = core.simulate(&json!({ "body": name, "material": "steel", "fixed": [clamp], "loads": [],
            "thermal": { "celsius": 120.0, "reference_celsius": 20.0 }, "elements": 3000 }))?;
        let grows = warmed["max_displacement"].as_f64().unwrap_or(0.0);
        if (grows - 0.072).abs() > 0.072 * 0.03 {
            return Err(format!("warmed 100 K it grows {grows:.4} mm, not about 0.072"));
        }
        let heated = core.simulate(&json!({ "body": name, "material": "steel", "fixed": [clamp], "loads": [],
            "thermal": { "reference_celsius": 20.0, "heat": { "temperatures": [{ "faces": [clamp], "celsius": 20.0 }],
                                                              "heat": [{ "faces": [far], "watts": 5.0 }] } },
            "elements": 3000 }))?;
        let grows = heated["max_displacement"].as_f64().unwrap_or(0.0);
        // 0 to 60 K along it, linearly: the mean 30 K over 60 mm, 12e-6 /K: 0.0216 mm.
        if (grows - 0.0216).abs() > 0.0216 * 0.05 { Err(format!("heated it grows {grows:.4} mm, not about 0.0216")) } else { Ok(()) }
    }

    /// Heat over time: the copper bar cooled by the air, 5 W in from 20 C, warms towards its
    /// steady state; the answer carries the hottest temperature at each step, rising, and the
    /// material's own density and specific heat are used.
    #[test]
    fn a_bar_warms_over_time() -> Result<(), String> {
        let mut core = Core::default();
        core.execute("solid.box", &json!({ "length": 60, "width": 10, "height": 10 }))?;
        let name = core.bodies()["bodies"][0]["name"].as_str().ok_or("no body")?.to_string();
        let r = core.execute(
            "trigon.heat",
            &json!({ "body": name, "material": "copper", "temperatures": [], "heat": [{ "faces": [0], "watts": 5.0 }],
                     "convection": { "coefficient": 25.0, "air_celsius": 20.0 },
                     "transient": { "seconds": 600.0, "steps": 30, "initial_celsius": 20.0 }, "elements": 2000 }),
        )?;
        let history = r["history"].as_array().ok_or(format!("no history: {r}"))?;
        let hot: Vec<f64> = history.iter().filter_map(|h| h[1].as_f64()).collect();
        if hot.len() != 30 || hot.windows(2).any(|w| w[1] < w[0] - 1e-9) || hot[0] <= 20.0 {
            return Err(format!("not 30 rising steps: {hot:?}"));
        }
        // Copper's m c = 8960 * 6e-6 * 385 = 20.7 J/K; h A = 0.065 W/K: tau 318 s. After 600 s the
        // lump is 1 - e^(-1.89) = 85% of the way to its 77 K rise.
        let steady = 20.0 + 5.0 / 0.065;
        let lump = 20.0 + (steady - 20.0) * (1.0 - (-600.0 / (8960.0 * 6.0e-6 * 385.0 / 0.065f64)).exp());
        let end = *hot.last().unwrap_or(&0.0);
        if (end - lump).abs() > 0.05 * (lump - 20.0) { Err(format!("after 600 s the hottest is {end:.1} C, the lump {lump:.1}")) } else { Ok(()) }
    }

    /// A scene keeps a render camera and a lens: set from the view, read back as the view had
    /// it, cleared with null; a lens out of range is refused and the old one kept.
    #[test]
    fn a_scene_keeps_its_render_camera_and_lens() -> Result<(), String> {
        let mut core = Core::default();
        let camera = json!({ "eye": [120.0, -80.0, 60.0], "target": [5.0, 0.0, 2.0], "up": [0.0, 0.0, 1.0], "fov": 0.47 });
        core.set_look(&json!({ "scene": { "camera": camera, "depth_of_field": { "f_stop": 2.8, "focus_mm": 150.0 } } }))?;
        let scene = core.looks()["scene"].clone();
        let near = |a: &Value, b: &Value| {
            let (a, b) = (a.as_array().cloned().unwrap_or_default(), b.as_array().cloned().unwrap_or_default());
            a.len() == 3 && b.len() == 3 && a.iter().zip(&b).all(|(x, y)| (x.as_f64().unwrap_or(f64::NAN) - y.as_f64().unwrap_or(0.0)).abs() < 1e-6)
        };
        if !near(&scene["camera"]["eye"], &camera["eye"]) || !near(&scene["camera"]["target"], &camera["target"]) {
            return Err(format!("the camera came back as {}", scene["camera"]));
        }
        if scene["depth_of_field"] != json!({ "f_stop": 2.8, "focus_mm": 150.0 }) {
            return Err(format!("the lens came back as {}", scene["depth_of_field"]));
        }
        // Saved to a .trigon file and opened again, the camera and lens come back.
        let dir = std::env::temp_dir().join(format!("trigon-core-camera-{}", std::process::id()));
        std::fs::create_dir_all(&dir).got()?;
        let path = dir.join("cam.trigon").display().to_string();
        core.save(&path)?;
        let mut reopened = Core::default();
        reopened.open(&path)?;
        let _ = std::fs::remove_dir_all(&dir);
        let saved_scene = reopened.looks()["scene"].clone();
        if !near(&saved_scene["camera"]["eye"], &camera["eye"]) || saved_scene["depth_of_field"] != json!({ "f_stop": 2.8, "focus_mm": 150.0 }) {
            return Err(format!("reopening lost the camera or lens: {saved_scene}"));
        }
        if core.set_look(&json!({ "scene": { "depth_of_field": { "f_stop": 0.1 } } })).is_ok() {
            return Err("an f/0.1 lens was taken".into());
        }
        if core.looks()["scene"]["depth_of_field"]["f_stop"] != json!(2.8) {
            return Err("a refused lens changed the scene".into());
        }
        core.set_look(&json!({ "scene": { "camera": null, "depth_of_field": null } }))?;
        let scene = core.looks()["scene"].clone();
        if scene["camera"].is_null() && scene["depth_of_field"].is_null() { Ok(()) } else { Err(format!("not cleared: {scene}")) }
    }

    /// Each preset reports a dominant upper-hemisphere light for the viewport's shadow map;
    /// unknown presets return none.
    #[test]
    fn studio_presets_report_their_key_light() -> Result<(), String> {
        for name in trigon_render::env::Environment::PRESETS {
            let (dir, conc, spread) = studio_key_light(name).ok_or_else(|| format!("missing key light for {name}"))?;
            let len = (dir[0] * dir[0] + dir[1] * dir[1] + dir[2] * dir[2]).sqrt();
            if (len - 1.0).abs() > 1e-4 || dir[2] <= 0.0 || !(0.0..=1.0).contains(&conc) || spread <= 0.0 {
                return Err(format!("bad key light for {name}: {dir:?} conc={conc} spread={spread}"));
            }
        }
        if studio_key_light("unknown").is_some() { Err("unknown preset returned a key light".into()) } else { Ok(()) }
    }

    /// The scene passes full optical properties (transmission, IOR, clearcoat, emission) for the
    /// viewport to draw glass, car paint and lights distinctly.
    #[test]
    fn scene_bodies_carry_optical_material_properties() -> Result<(), String> {
        let mut core = Core::default();
        core.execute("solid.box", &json!({ "length": 20, "width": 20, "height": 20 }))?;
        let name = core.bodies()["bodies"][0]["name"].as_str().ok_or("no body")?.to_string();

        core.set_look(&json!({ "assign": { "body": name, "material": "glass-clear" } }))?;
        let glass = core.scene().bodies.into_iter().next().ok_or("no scene body")?;
        if (glass.transmission - 1.0).abs() > 1e-6 || (glass.ior - 1.52).abs() > 1e-4 {
            return Err(format!("glass optical properties wrong: T={} ior={}", glass.transmission, glass.ior));
        }

        core.set_look(&json!({ "assign": { "body": name, "material": "paint-red-car" } }))?;
        let paint = core.scene().bodies.into_iter().next().ok_or("no scene body")?;
        if (paint.clearcoat - 1.0).abs() > 1e-6 || (paint.clearcoat_roughness - 0.02).abs() > 1e-4 {
            return Err(format!("car paint clearcoat wrong: cc={} ccr={}", paint.clearcoat, paint.clearcoat_roughness));
        }

        core.set_look(&json!({ "assign": { "body": name, "material": "light-warm" } }))?;
        let light = core.scene().bodies.into_iter().next().ok_or("no scene body")?;
        if light.emission[0] < 4.0 || light.emission[2] < 1.5 {
            return Err(format!("light emission wrong: {:?}", light.emission));
        }
        Ok(())
    }

    /// Progressive live path tracing starts from a core snapshot, accumulates samples across
    /// calls without resetting, and produces straight-alpha RGBA frames (raw and denoised).
    #[test]
    fn live_trace_refines_progressively_and_denoises() -> Result<(), String> {
        let mut core = Core::default();
        core.execute("solid.box", &json!({ "length": 30, "width": 30, "height": 30 }))?;
        let camera = ViewCamera { eye: [90.0, -90.0, 70.0], target: [15.0, 15.0, 15.0], up: [0.0, 0.0, 1.0], fov: 0.55 };
        let Ok(mut trace) = core.start_live_trace(32, 32, camera) else {
            return Ok(()); // headless machine without GPU adapter
        };
        let (s1, img1) = trace.step(2, false)?;
        let (s2, img2) = trace.step(2, true)?;
        let (s3, img3) = trace.step(4, false)?;
        if (s1, s2, s3) != (2, 4, 8) {
            return Err(format!("samples did not accumulate: {s1}, {s2}, {s3}"));
        }
        if img1.len() != 32 * 32 * 4 || img2.len() != 32 * 32 * 4 || img3.len() != 32 * 32 * 4 {
            return Err("unexpected RGBA frame size".into());
        }
        Ok(())
    }

    /// A design shown in inches is drawn in inches: its dimensions and the title block's units.
    #[test]
    fn a_drawing_is_in_the_units_shown() -> Result<(), String> {
        let dir = std::env::temp_dir().join(format!("trigon-core-units-{}", std::process::id()));
        std::fs::create_dir_all(&dir).got()?;
        let mut core = Core::default();
        core.execute("solid.box", &json!({ "length": 50.8, "width": 25.4, "height": 12.7 }))?;
        core.execute("trigon.units", &json!({ "units": "in" }))?;
        let out = dir.join("Inches.svg").display().to_string();
        core.drawing_with(&out, &json!({}))?;
        let svg = std::fs::read_to_string(&out).got()?;
        let _ = std::fs::remove_dir_all(&dir);
        for want in [">2<", ">1<", ">0.5<", ">in<"] {
            if !svg.contains(want) {
                return Err(format!("no {want} in the drawing"));
            }
        }
        if svg.contains(">50.8<") { Err("still in millimetres".into()) } else { Ok(()) }
    }

    /// The Drawing workspace's sheet options: given ones replace the defaults (an A4 portrait
    /// third-angle sheet here), the rest stay; an unknown sheet is refused.
    #[test]
    fn a_drawing_takes_sheet_options() -> Result<(), String> {
        let dir = std::env::temp_dir().join(format!("trigon-core-sheet-{}", std::process::id()));
        std::fs::create_dir_all(&dir).got()?;
        let mut core = Core::default();
        core.execute("solid.box", &json!({ "length": 20, "width": 10, "height": 5 }))?;
        let out = dir.join("Sheet.svg").display().to_string();
        let r = core.drawing_with(&out, &json!({ "sheet": "A4", "orientation": "Portrait", "projection": "ThirdAngle" }))?;
        let svg = std::fs::read_to_string(&out).got()?;
        let bad = core.drawing_with(&out, &json!({ "sheet": "B9" }));
        let _ = std::fs::remove_dir_all(&dir);
        if r["sheet"] != json!("A4") || !svg.to_uppercase().contains("THIRD ANGLE") {
            return Err(format!("options not taken: {r}"));
        }
        if bad.is_ok() { Err("an unknown sheet was taken".into()) } else { Ok(()) }
    }

    /// The Animation workspace's clip is part of the scene: set, checked (a clip of no frames
    /// is refused), listed and saved with the design; null takes it away.
    #[test]
    fn a_clip_is_set_checked_and_saved() -> Result<(), String> {
        let mut core = Core::default();
        core.execute("solid.box", &json!({ "length": 20, "width": 10, "height": 5 }))?;
        core.set_look(&json!({ "scene": { "animation": { "frames": 48, "fps": 24, "turn_degrees": 180.0 } } }))?;
        let clip = core.looks()["scene"]["animation"].clone();
        if clip["frames"] != json!(48) || clip["turn_degrees"] != json!(180.0) {
            return Err(format!("{clip}"));
        }
        if core.set_look(&json!({ "scene": { "animation": { "frames": 0 } } })).is_ok() || core.looks()["scene"]["animation"]["frames"] != json!(48) {
            return Err("a clip of no frames was taken".into());
        }
        let dir = std::env::temp_dir().join(format!("trigon-core-clip-{}", std::process::id()));
        std::fs::create_dir_all(&dir).got()?;
        let path = dir.join("c.trigon").display().to_string();
        core.save(&path)?;
        let mut again = Core::default();
        again.open(&path)?;
        let _ = std::fs::remove_dir_all(&dir);
        if again.looks()["scene"]["animation"]["frames"] != json!(48) {
            return Err("not saved".into());
        }
        again.set_look(&json!({ "scene": { "animation": null } }))?;
        if again.looks()["scene"]["animation"].is_null() { Ok(()) } else { Err("not taken away".into()) }
    }

    /// The native sketch tools' commands, with the parameters the app sends, all draw: centre
    /// rectangle, 3-point circle and arc, centre arc, polygon, slot and point.
    #[test]
    fn the_native_sketch_tools_draw() -> Result<(), String> {
        let mut core = Core::default();
        core.execute("sketch.create", &json!({ "plane": "XY" }))?;
        let tools = [
            ("sketch.rectangle.center", json!({ "center": [0.0, 0.0], "corner": [4.0, 3.0] })),
            ("sketch.circle.three_point", json!({ "p0": [20.0, 0.0], "p1": [25.0, 5.0], "p2": [30.0, 0.0] })),
            ("sketch.arc.three_point", json!({ "start": [40.0, 0.0], "end": [50.0, 0.0], "through": [45.0, 5.0] })),
            ("sketch.arc.center_point", json!({ "center": [60.0, 0.0], "start": [65.0, 0.0], "end": [60.0, 5.0] })),
            ("sketch.polygon.inscribed", json!({ "center": [80.0, 0.0], "radius": 5.0, "sides": 6, "angle": 30.0 })),
            ("sketch.slot.overall", json!({ "p0": [0.0, 20.0], "p1": [20.0, 20.0], "width": 4.0 })),
            ("sketch.point", json!({ "point": [0.0, 40.0] })),
        ];
        let mut curves = core.sketch()["curves"].as_array().map_or(0, Vec::len);
        for (command, params) in tools {
            core.execute(command, &params).map_err(|e| format!("{command}: {e}"))?;
            let now = core.sketch()["curves"].as_array().map_or(0, Vec::len);
            if now <= curves && command != "sketch.point" {
                return Err(format!("{command} drew nothing"));
            }
            curves = now;
        }
        Ok(())
    }

    /// New Sketch on a face: a flat face is the sketch's plane; a curved one (a cylinder's
    /// side) is sketched on the plane tangent to it where it was tapped, not refused.
    #[test]
    fn a_sketch_on_a_curved_face_is_on_its_tangent_plane() -> Result<(), String> {
        let mut core = Core::default();
        core.execute("solid.cylinder", &json!({ "radius": 10, "height": 30 }))?;
        core.execute("trigon.sketch_on_face", &json!({ "face": [10.0, 0.0, 15.0] }))?;
        let plane = core.sketch()["plane"].clone();
        let v = |k: &str, i: usize| plane[k][i].as_f64().unwrap_or(f64::NAN);
        let (x, y) = ([v("x", 0), v("x", 1), v("x", 2)], [v("y", 0), v("y", 1), v("y", 2)]);
        let normal = [x[1] * y[2] - x[2] * y[1], x[2] * y[0] - x[0] * y[2], x[0] * y[1] - x[1] * y[0]];
        if (v("origin", 0) - 10.0).abs() > 1e-6 || (normal[0].abs() - 1.0).abs() > 1e-6 {
            return Err(format!("not tangent at the tap: {plane}"));
        }
        core.execute("sketch.finish", &json!({}))?;
        let before = core.timeline()["features"].as_array().map_or(0, Vec::len);
        core.execute("trigon.sketch_on_face", &json!({ "face": [0.0, 0.0, 30.0] }))?;
        let added = core.timeline()["features"].as_array().map_or(0, Vec::len) - before;
        if (v("origin", 2) - 30.0).abs() > 1e-6 && (core.sketch()["plane"]["origin"][2].as_f64().unwrap_or(0.0) - 30.0).abs() > 1e-6 {
            return Err(format!("the flat top is not the plane: {}", core.sketch()["plane"]));
        }
        if added != 1 { Err(format!("a flat face made {added} features, not just the sketch")) } else { Ok(()) }
    }

    /// Sketching on a curved surface end to end: a sketch on a cylinder's side (its tangent
    /// plane), a rectangle on it, embossed onto the cylinder as the app sends it: the body
    /// grows outward past the radius.
    #[test]
    fn a_sketch_embosses_onto_a_cylinder() -> Result<(), String> {
        let mut core = Core::default();
        core.execute("solid.cylinder", &json!({ "radius": 10, "height": 30 }))?;
        core.execute("trigon.sketch_on_face", &json!({ "face": [10.0, 0.0, 15.0] }))?;
        let name = core.sketch()["name"].as_str().ok_or("no sketch")?.to_owned();
        core.execute("sketch.rectangle.center", &json!({ "center": [0.0, 0.0], "corner": [3.0, 4.0] }))?;
        core.execute("sketch.finish", &json!({}))?;
        core.execute("solid.emboss", &json!({ "sketch": name, "depth": 1.0, "mode": "emboss", "face": [10.0, 0.0, 15.0] }))?;
        let scene = core.scene();
        let reach = scene.max[0].max(-scene.min[0]);
        if (reach - 11.0).abs() > 0.05 { Err(format!("the emboss reaches x = {reach}, not 11")) } else { Ok(()) }
    }

    /// A pressure load: 1 MPa on a 60 × 10 mm top face is 600 N, balanced by the reactions.
    #[test]
    fn a_pressure_study_balances() -> Result<(), String> {
        let mut core = Core::default();
        core.execute("solid.box", &json!({ "length": 60, "width": 10, "height": 10 }))?;
        let name = core.bodies()["bodies"][0]["name"].as_str().ok_or("no body")?.to_string();
        let faces = core.sim_faces(&name)?;
        let facing = |axis: usize, sign: f64| -> Result<u64, String> {
            faces["faces"]
                .as_array()
                .ok_or("no faces")?
                .iter()
                .find(|f| f["normal"][axis].as_f64().is_some_and(|n| (n - sign).abs() < 1e-6))
                .and_then(|f| f["face"].as_u64())
                .ok_or_else(|| "no such face".to_string())
        };
        let r = core.simulate(&json!({ "body": name, "material": "aluminium", "fixed": [facing(0, -1.0)?],
            "loads": [{ "faces": [facing(2, 1.0)?], "pressure": 1.0 }], "elements": 3000 }))?;
        let applied = r["applied_force"][2].as_f64().ok_or("no applied force")?;
        let reaction = r["reaction_force"][2].as_f64().ok_or("no reaction")?;
        if (applied + 600.0).abs() > 15.0 || (applied + reaction).abs() > 15.0 {
            return Err(format!("applied {applied} N, reaction {reaction} N"));
        }
        Ok(())
    }

    /// New Sketch on an origin plane or a construction plane, by name, as the app sends it; the
    /// timeline names a construction plane's kind so the app can offer it.
    #[test]
    fn sketches_go_on_origin_and_construction_planes() -> Result<(), String> {
        let mut core = Core::default();
        core.execute("construct.plane.offset", &json!({ "base": "XZ", "offset": 12.0 }))?;
        let timeline = core.timeline();
        let plane = timeline["features"][0].clone();
        let name = plane["name"].as_str().ok_or("no plane")?.to_string();
        if !plane["kind"].as_str().is_some_and(|k| k.contains("Plane")) {
            return Err(format!("the plane's kind: {plane}"));
        }
        core.execute("construct.plane.offset", &json!({ "base": name, "offset": 3.0 }))?;
        for p in ["YZ", "XZ", name.as_str()] {
            core.execute("sketch.create", &json!({ "plane": p }))?;
            core.execute("sketch.rectangle.center", &json!({ "center": [0.0, 0.0], "corner": [2.0, 2.0] }))?;
            core.execute("sketch.finish", &json!({}))?;
        }
        let shown = core.shown_sketches();
        let y = shown["sketches"][2]["polylines"][0][0][1].as_f64().ok_or("no point")?;
        if (y.abs() - 12.0).abs() > 1e-6 { Err(format!("the sketch on {name} is at y = {y}")) } else { Ok(()) }
    }

    /// The sketch modify tools as the app sends them: trim the piece around a tap, extend the
    /// Insert as the app sends it for a drawing file: an SVG outline into the sketch being
    /// edited, and a DXF with no sketch open becomes a new sketch on XY; each closes a profile.
    #[test]
    fn the_apps_insert_dxf_and_svg_run() -> Result<(), String> {
        let dir = std::env::temp_dir().join(format!("trigon-core-dxf-{}", std::process::id()));
        std::fs::create_dir_all(&dir).got()?;
        let svg = dir.join("plate.svg");
        std::fs::write(&svg, r#"<svg xmlns="http://www.w3.org/2000/svg" width="40mm" height="20mm" viewBox="0 0 40 20"><rect x="0" y="0" width="40" height="20"/></svg>"#).got()?;
        let dxf = dir.join("square.dxf");
        let line = |a: (f64, f64), b: (f64, f64)| format!("0\nLINE\n8\n0\n10\n{}\n20\n{}\n11\n{}\n21\n{}\n", a.0, a.1, b.0, b.1);
        let body: String = [((0.0, 0.0), (10.0, 0.0)), ((10.0, 0.0), (10.0, 10.0)), ((10.0, 10.0), (0.0, 10.0)), ((0.0, 10.0), (0.0, 0.0))]
            .iter()
            .map(|(a, b)| line(*a, *b))
            .collect();
        std::fs::write(&dxf, format!("0\nSECTION\n2\nENTITIES\n{body}0\nENDSEC\n0\nEOF\n")).got()?;
        let mut core = Core::default();
        core.execute("sketch.create", &json!({ "plane": "XY" }))?;
        core.execute("sketch.insert_svg", &json!({ "path": svg.display().to_string() }))?;
        let curves = core.sketch()["curves"].as_array().map_or(0, Vec::len);
        core.execute("sketch.finish", &json!({}))?;
        core.execute("sketch.insert_dxf", &json!({ "path": dxf.display().to_string() }))?;
        let sketches = core.timeline()["features"].as_array().map_or(0, |f| f.iter().filter(|f| f["kind"] == "Sketch").count());
        let _ = std::fs::remove_dir_all(&dir);
        if curves < 4 || sketches != 2 { Err(format!("SVG curves {curves}, sketches {sketches}")) } else { Ok(()) }
    }

    /// Spline and Text as the app sends them: an open spline through tapped points, a closed
    /// one (a profile), and a line of text at a tapped point.
    #[test]
    fn the_apps_spline_and_text_run() -> Result<(), String> {
        let mut core = Core::default();
        core.execute("sketch.create", &json!({ "plane": "XY" }))?;
        let kinds = |core: &Core| -> Vec<String> {
            core.sketch()["curves"].as_array().into_iter().flatten().filter_map(|c| c["kind"].as_str().map(str::to_owned)).collect()
        };
        core.execute("sketch.spline.fit_point", &json!({ "points": [[0.0, 0.0], [10.0, 5.0], [20.0, 0.0]], "periodic": false }))?;
        if kinds(&core).last().map(String::as_str) != Some("spline") {
            return Err(format!("no spline: {:?}", kinds(&core)));
        }
        let before = core.sketch()["profiles"].as_u64().unwrap_or(0);
        core.execute("sketch.spline.fit_point", &json!({ "points": [[40.0, 0.0], [50.0, 10.0], [60.0, 0.0], [50.0, -10.0]], "periodic": true }))?;
        let after = core.sketch()["profiles"].as_u64().unwrap_or(0);
        if after != before + 1 {
            return Err(format!("a closed spline is a profile: {before} → {after}"));
        }
        let curves = kinds(&core).len();
        core.execute("sketch.text", &json!({ "text": "TRIGON", "at": [0.0, 30.0], "height": 5.0 }))?;
        if kinds(&core).len() <= curves { Err("the text added no curves".into()) } else { Ok(()) }
    }

    /// Sketch patterns as the app sends them: a circle in a row of four along X, and a circle
    /// six times round the origin.
    #[test]
    fn the_apps_sketch_patterns_run() -> Result<(), String> {
        let mut core = Core::default();
        core.execute("sketch.create", &json!({ "plane": "XY" }))?;
        let curves = |core: &Core| core.sketch()["curves"].as_array().cloned().unwrap_or_default();
        let last_id = |core: &Core| curves(core).last().and_then(|c| c["id"].as_str().map(str::to_owned)).ok_or("no curve".to_string());
        core.execute("sketch.circle.center", &json!({ "center": [0.0, 0.0], "radius": 2.0 }))?;
        let a = last_id(&core)?;
        let n = curves(&core).len();
        core.execute("sketch.pattern.rectangular", &json!({ "entities": [a], "count": 4, "spacing": 10.0 }))?;
        if curves(&core).len() != n + 3 {
            return Err(format!("a row of four: {} → {} curves", n, curves(&core).len()));
        }
        core.execute("sketch.circle.center", &json!({ "center": [30.0, 30.0], "radius": 1.0 }))?;
        let b = last_id(&core)?;
        let n = curves(&core).len();
        core.execute("sketch.pattern.circular", &json!({ "entities": [b], "center": [0.0, 0.0], "count": 6, "angle": 360.0 }))?;
        if curves(&core).len() != n + 5 { Err(format!("six round: {} → {} curves", n, curves(&core).len())) } else { Ok(()) }
    }

    /// Midpoint and collinear as the app sends them (`a`, `b`, two lines in pick order): the
    /// second line's middle moves onto the first's; then a third line is made one with the first.
    #[test]
    fn the_apps_midpoint_and_collinear_run() -> Result<(), String> {
        let mut core = Core::default();
        core.execute("sketch.create", &json!({ "plane": "XY" }))?;
        let curves = |core: &Core| core.sketch()["curves"].as_array().cloned().unwrap_or_default();
        let last_id = |core: &Core| curves(core).last().and_then(|c| c["id"].as_str().map(str::to_owned)).ok_or("no curve".to_string());
        let ends = |core: &Core, id: &str| -> Vec<[f64; 2]> {
            let c = curves(core).into_iter().find(|c| c["id"] == id).unwrap_or_default();
            c["points"].as_array().into_iter().flatten().map(|p| [p[0].as_f64().unwrap_or(f64::NAN), p[1].as_f64().unwrap_or(f64::NAN)]).collect()
        };
        core.execute("sketch.line", &json!({ "points": [[0.0, 0.0], [20.0, 0.0]] }))?;
        let base = last_id(&core)?;
        core.execute("sketch.line", &json!({ "points": [[30.0, 5.0], [30.0, 15.0]] }))?;
        let cross = last_id(&core)?;
        core.execute("sketch.constraint.midpoint", &json!({ "a": base, "b": cross }))?;
        let e = ends(&core, &cross);
        let (Some(a), Some(b)) = (e.first(), e.last()) else { return Err("the line is gone".into()) };
        let mid = [(a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0];
        if (mid[0] - 10.0).abs() > 1e-6 || mid[1].abs() > 1e-6 {
            return Err(format!("the second line's middle is at {mid:?}, not (10, 0)"));
        }
        core.execute("sketch.line", &json!({ "points": [[40.0, 3.0], [50.0, 4.0]] }))?;
        let other = last_id(&core)?;
        core.execute("sketch.constraint.collinear", &json!({ "a": base, "b": other }))?;
        let e = ends(&core, &other);
        if e.is_empty() || e.iter().any(|p| p[1].abs() > 1e-6) {
            return Err(format!("not on the first line's line: {e:?}"));
        }
        Ok(())
    }

    /// Dimensions between two curves as the app sends them: parallel lines set 12 mm apart,
    /// angled lines set to 30°, a line and a circle 5 mm apart, and two circles' centres 25 mm.
    #[test]
    fn the_apps_two_curve_dimensions_run() -> Result<(), String> {
        let first = |r: &Value| r["created"]["curves"][0].as_str().map(str::to_owned).ok_or_else(|| format!("no curve in {r}"));
        let cases = [
            (json!({"points": [[0.0, 0.0], [20.0, 0.0]]}), json!({"points": [[0.0, 7.0], [20.0, 7.0]]}), "auto", "12 mm", 12.0),
            (json!({"points": [[0.0, 0.0], [20.0, 0.0]]}), json!({"points": [[0.0, 5.0], [20.0, 15.0]]}), "auto", "30 deg", 30.0),
        ];
        for (a, b, kind, value, want) in cases {
            let mut core = Core::default();
            core.execute("sketch.create", &json!({ "plane": "XY" }))?;
            let (a, b) = (first(&core.execute("sketch.line", &a)?)?, first(&core.execute("sketch.line", &b)?)?);
            let r = core.execute("sketch.dimension", &json!({ "entities": [a, b], "type": kind, "value": value }))?;
            if (r["measured"].as_f64().unwrap_or(f64::NAN) - want).abs() > 1e-6 {
                return Err(format!("{value}: {r}"));
            }
        }
        let mut core = Core::default();
        core.execute("sketch.create", &json!({ "plane": "XY" }))?;
        let c1 = first(&core.execute("sketch.circle.center", &json!({"center": [0.0, 0.0], "radius": 2.0}))?)?;
        let c2 = first(&core.execute("sketch.circle.center", &json!({"center": [10.0, 0.0], "radius": 3.0}))?)?;
        let line = first(&core.execute("sketch.line", &json!({"points": [[-10.0, 10.0], [20.0, 10.0]]}))?)?;
        let r = core.execute("sketch.dimension", &json!({ "entities": [line, c1], "type": "auto", "value": "5 mm" }))?;
        if (r["measured"].as_f64().unwrap_or(f64::NAN) - 5.0).abs() > 1e-6 {
            return Err(format!("gap: {r}"));
        }
        let r = core.execute(
            "sketch.dimension",
            &json!({ "entities": [format!("{c1}.center"), format!("{c2}.center")], "type": "distance", "value": "25 mm" }),
        )?;
        if (r["measured"].as_f64().unwrap_or(f64::NAN) - 25.0).abs() > 1e-6 { Err(format!("centres: {r}")) } else { Ok(()) }
    }

    /// The 3-point rectangle, edge polygon and conic as the app sends them: a rectangle on a
    /// tilted edge reaching 5 mm across, a hexagon on an edge (to its left, as the preview
    /// draws it), and a conic through its ends.
    #[test]
    fn the_apps_rectangle_polygon_and_conic_run() -> Result<(), String> {
        let mut core = Core::default();
        core.execute("sketch.create", &json!({ "plane": "XY" }))?;
        let curves = |core: &Core| core.sketch()["curves"].as_array().cloned().unwrap_or_default();
        let points = |c: &Value| -> Vec<[f64; 2]> {
            c["points"].as_array().into_iter().flatten().map(|p| [p[0].as_f64().unwrap_or(f64::NAN), p[1].as_f64().unwrap_or(f64::NAN)]).collect()
        };
        let r = core.execute("sketch.rectangle.three_point", &json!({ "p0": [0.0, 0.0], "p1": [8.0, 6.0], "p2": [5.0, 9.0] }))?;
        let ids: Vec<String> = r["created"]["curves"].as_array().into_iter().flatten().filter_map(|v| v.as_str().map(str::to_owned)).collect();
        if ids.len() != 4 {
            return Err(format!("a rectangle of {} lines", ids.len()));
        }
        // Edge (0,0)→(8,6) has length 10; the opposite edge's distance from it is 5 (the
        // third point's distance from that line: |−6·5 + 8·9| / 10 = 4.2) — the far corner.
        let far = curves(&core)
            .iter()
            .filter(|c| ids.iter().any(|i| c["id"] == i.as_str()))
            .flat_map(points)
            .fold(0.0_f64, |m, p| m.max((-6.0 * p[0] + 8.0 * p[1]) / 10.0));
        if (far - 4.2).abs() > 1e-6 {
            return Err(format!("the rectangle reaches {far} across, not 4.2"));
        }
        let n = curves(&core).len();
        core.execute("sketch.polygon.edge", &json!({ "p0": [20.0, 0.0], "p1": [30.0, 0.0], "sides": 6 }))?;
        // Its six sides (the construction circle it is drawn in aside).
        let sides: Vec<Value> = curves(&core).into_iter().skip(n).filter(|c| c["construction"] != true).collect();
        let top = sides.iter().flat_map(points).map(|p| p[1]).fold(f64::NEG_INFINITY, f64::max);
        if sides.len() != 6 || (top - 10.0 * 3f64.sqrt()).abs() > 1e-6 {
            return Err(format!("{} sides reaching y = {top}", sides.len()));
        }
        let n = curves(&core).len();
        core.execute("sketch.conic", &json!({ "start": [40.0, 0.0], "end": [50.0, 0.0], "apex": [45.0, 8.0], "rho": 0.5 }))?;
        let conic = curves(&core).get(n).map(points).unwrap_or_default();
        let peak = conic.iter().map(|p| p[1]).fold(f64::NEG_INFINITY, f64::max);
        // A parabola (rho ½) through its ends peaks half way to the apex.
        if (peak - 4.0).abs() > 0.05 { Err(format!("the conic peaks at {peak}")) } else { Ok(()) }
    }

    /// Tangent arc and centerline as the app sends them: an arc on from a line's end, and the
    /// line made an axis (no longer part of a profile).
    #[test]
    fn the_apps_tangent_arc_and_centerline_run() -> Result<(), String> {
        let mut core = Core::default();
        core.execute("sketch.create", &json!({ "plane": "XY" }))?;
        let curves = |core: &Core| core.sketch()["curves"].as_array().cloned().unwrap_or_default();
        let last_id = |core: &Core| curves(core).last().and_then(|c| c["id"].as_str().map(str::to_owned)).ok_or("no curve".to_string());
        core.execute("sketch.line", &json!({ "points": [[0.0, 0.0], [20.0, 0.0]] }))?;
        let line = last_id(&core)?;
        core.execute("sketch.arc.tangent", &json!({ "start": format!("{line}.end"), "end": [30.0, 10.0] }))?;
        let arc = curves(&core).last().cloned().unwrap_or_default();
        if arc["kind"] != "arc" {
            return Err(format!("no arc: {arc}"));
        }
        core.execute("sketch.centerline", &json!({ "curves": [line], "value": true }))?;
        let shown = curves(&core).into_iter().find(|c| c["id"] == line.as_str()).unwrap_or_default();
        if shown["construction"] != true && shown["centerline"] != true {
            return Err(format!("the line is no axis: {shown}"));
        }
        Ok(())
    }

    /// Moving, copying, scaling and pasting sketch curves as the app sends them: a circle moved
    /// 10 mm along X, a moved copy, the circle scaled twice its size about the origin, and the
    /// circle copied into a second sketch.
    #[test]
    fn the_apps_sketch_transforms_run() -> Result<(), String> {
        let mut core = Core::default();
        core.execute("sketch.create", &json!({ "plane": "XY", "name": "First" }))?;
        let curves = |core: &Core| core.sketch()["curves"].as_array().cloned().unwrap_or_default();
        let last_id = |core: &Core| curves(core).last().and_then(|c| c["id"].as_str().map(str::to_owned)).ok_or("no curve".to_string());
        let max_x = |core: &Core| {
            curves(core)
                .iter()
                .flat_map(|c| c["points"].as_array().cloned().unwrap_or_default())
                .filter_map(|p| p[0].as_f64())
                .fold(f64::MIN, f64::max)
        };
        core.execute("sketch.circle.center", &json!({ "center": [5.0, 0.0], "radius": 1.0 }))?;
        let c = last_id(&core)?;
        core.execute("sketch.move", &json!({ "entities": [c], "translate": [10.0, 0.0], "angle": 0.0, "center": [0.0, 0.0], "copy": false }))?;
        if (max_x(&core) - 16.0).abs() > 1e-3 {
            return Err(format!("moved 10 along X: reaches {}", max_x(&core)));
        }
        let n = curves(&core).len();
        core.execute("sketch.move", &json!({ "entities": [c], "translate": [0.0, 10.0], "angle": 0.0, "center": [0.0, 0.0], "copy": true }))?;
        if curves(&core).len() != n + 1 {
            return Err("a moved copy adds a curve".into());
        }
        core.execute("sketch.scale", &json!({ "entities": [c], "base": [0.0, 0.0], "factor": 2.0 }))?;
        if (max_x(&core) - 32.0).abs() > 1e-3 {
            return Err(format!("scaled twice about the origin: reaches {}", max_x(&core)));
        }
        core.execute("sketch.copy", &json!({ "entities": [c] }))?;
        core.execute("sketch.finish", &json!({}))?;
        core.execute("sketch.create", &json!({ "plane": "XY", "offset": 5.0, "name": "Second" }))?;
        core.execute("sketch.paste", &json!({}))?;
        if curves(&core).len() != 1 { Err(format!("pasted into the second sketch: {} curves", curves(&core).len())) } else { Ok(()) }
    }

    /// Scaling and a round pattern about a point other than the origin: a circle scaled about
    /// its own centre doubles in place; six round a point surround it.
    #[test]
    fn sketch_transforms_go_about_a_point() -> Result<(), String> {
        let mut core = Core::default();
        core.execute("sketch.create", &json!({ "plane": "XY" }))?;
        let curves = |core: &Core| core.sketch()["curves"].as_array().cloned().unwrap_or_default();
        let last_id = |core: &Core| curves(core).last().and_then(|c| c["id"].as_str().map(str::to_owned)).ok_or("no curve".to_string());
        let span = |core: &Core, axis: usize| {
            let v: Vec<f64> =
                curves(core).iter().flat_map(|c| c["points"].as_array().cloned().unwrap_or_default()).filter_map(|p| p[axis].as_f64()).collect();
            (v.iter().copied().fold(f64::MAX, f64::min), v.iter().copied().fold(f64::MIN, f64::max))
        };
        core.execute("sketch.circle.center", &json!({ "center": [20.0, 5.0], "radius": 1.0 }))?;
        let c = last_id(&core)?;
        core.execute("sketch.scale", &json!({ "entities": [c], "base": [20.0, 5.0], "factor": 2.0 }))?;
        let (lo, hi) = span(&core, 0);
        if (lo - 18.0).abs() > 1e-3 || (hi - 22.0).abs() > 1e-3 {
            return Err(format!("scaled about its centre: x {lo}…{hi}"));
        }
        core.execute("sketch.pattern.circular", &json!({ "entities": [c], "center": [20.0, 15.0], "count": 6, "angle": 360.0 }))?;
        let (lo, hi) = span(&core, 1);
        if (lo - 3.0).abs() > 1e-3 || (hi - 27.0).abs() > 1e-3 { Err(format!("six round (20, 15): y {lo}…{hi}")) } else { Ok(()) }
    }

    /// More sketch tools as the app sends them: a chamfer where two lines meet, an ellipse,
    /// a mirror of a circle about a line, and the concentric, symmetry and fix constraints.
    #[test]
    fn the_apps_sketch_extras_run() -> Result<(), String> {
        let mut core = Core::default();
        core.execute("sketch.create", &json!({ "plane": "XY" }))?;
        let curves = |core: &Core| core.sketch()["curves"].as_array().cloned().unwrap_or_default();
        let last_id = |core: &Core| curves(core).last().and_then(|c| c["id"].as_str().map(str::to_owned)).ok_or("no curve".to_string());
        core.execute("sketch.line", &json!({ "points": [[0.0, 0.0], [20.0, 0.0]] }))?;
        let a = last_id(&core)?;
        core.execute("sketch.line", &json!({ "points": [[20.0, 0.0], [20.0, 20.0]] }))?;
        let b = last_id(&core)?;
        let before = curves(&core).len();
        core.execute("sketch.chamfer.equal_distance", &json!({ "a": a, "b": b, "distance": 3.0 }))?;
        if curves(&core).len() != before + 1 {
            return Err(format!("a chamfer adds a line: {} → {}", before, curves(&core).len()));
        }
        core.execute("sketch.ellipse", &json!({ "center": [50.0, 0.0], "major": [60.0, 0.0], "minor": [50.0, 4.0] }))?;
        // The engine adds the ellipse's axes as construction lines with it.
        if !curves(&core).iter().any(|c| c["kind"].as_str() == Some("ellipse")) {
            return Err(format!("no ellipse: {:?}", curves(&core)));
        }
        core.execute("sketch.line", &json!({ "points": [[0.0, 40.0], [0.0, 60.0]] }))?;
        let axis = last_id(&core)?;
        core.execute("sketch.circle.center", &json!({ "center": [-10.0, 50.0], "radius": 3.0 }))?;
        let circle = last_id(&core)?;
        core.execute("sketch.mirror", &json!({ "entities": [circle], "line": axis }))?;
        let mirrored = curves(&core).last().cloned().unwrap_or_default();
        if mirrored["kind"] != "circle" {
            return Err(format!("the mirror is no circle: {mirrored}"));
        }
        core.execute("sketch.circle.center", &json!({ "center": [-10.0, 51.0], "radius": 1.0 }))?;
        let inner = last_id(&core)?;
        core.execute("sketch.constraint.concentric", &json!({ "a": circle, "b": inner }))?;
        let mirror_id = mirrored["id"].as_str().unwrap_or_default().to_owned();
        core.execute("sketch.constraint.symmetry", &json!({ "a": circle, "b": mirror_id, "line": axis }))?;
        core.execute("sketch.constraint.fix", &json!({ "entities": [a] }))?;
        Ok(())
    }

    /// end nearest a tap, offset a curve toward a point, fillet two lines.
    #[test]
    fn the_apps_sketch_modify_tools_run() -> Result<(), String> {
        let mut core = Core::default();
        core.execute("sketch.create", &json!({ "plane": "XY" }))?;
        let curves = |core: &Core| core.sketch()["curves"].as_array().cloned().unwrap_or_default();
        let last_id = |core: &Core| curves(core).last().and_then(|c| c["id"].as_str().map(str::to_owned)).ok_or("no curve".to_string());
        core.execute("sketch.line", &json!({ "points": [[0.0, 0.0], [20.0, 0.0]] }))?;
        core.execute("sketch.line", &json!({ "points": [[10.0, -5.0], [10.0, 5.0]] }))?;
        let upright = last_id(&core)?;
        core.execute("sketch.trim", &json!({ "curve": upright, "at": [10.0, 3.0] }))?;
        let top = curves(&core)
            .iter()
            .flat_map(|c| c["points"].as_array().cloned().unwrap_or_default())
            .filter_map(|p| p[1].as_f64())
            .fold(f64::MIN, f64::max);
        if top > 1e-6 {
            return Err(format!("the trimmed piece is still there (top y = {top})"));
        }
        core.execute("sketch.line", &json!({ "points": [[15.0, 2.0], [15.0, 20.0]] }))?;
        core.execute("sketch.line", &json!({ "points": [[0.0, 10.0], [5.0, 10.0]] }))?;
        let short = last_id(&core)?;
        core.execute("sketch.extend", &json!({ "curve": short, "at": [5.0, 10.0] }))?;
        let reach = curves(&core).iter().find(|c| c["id"] == short.as_str()).and_then(|c| c["points"].as_array().cloned()).unwrap_or_default();
        if !reach.iter().any(|p| p[0].as_f64().is_some_and(|x| (x - 15.0).abs() < 1e-6)) {
            return Err(format!("extend did not reach x = 15: {reach:?}"));
        }
        core.execute("sketch.circle.center", &json!({ "center": [40.0, 0.0], "radius": 5.0 }))?;
        let circle = last_id(&core)?;
        let before = curves(&core).len();
        core.execute("sketch.offset", &json!({ "curves": [circle], "distance": 2.0, "side": [40.0, 0.0] }))?;
        if curves(&core).len() != before + 1 {
            return Err("offset made no curve".into());
        }
        core.execute("sketch.line", &json!({ "points": [[50.0, 0.0], [60.0, 0.0]] }))?;
        let a = last_id(&core)?;
        core.execute("sketch.line", &json!({ "points": [[60.0, 0.0], [60.0, 10.0]] }))?;
        let b = last_id(&core)?;
        core.execute("sketch.fillet", &json!({ "a": a, "b": b, "radius": 2.0 }))?;
        if !curves(&core).iter().any(|c| c["kind"] == "arc") { Err("fillet made no arc".into()) } else { Ok(()) }
    }

    /// The Parameters panel's commands: add a user parameter, drive a feature input with it,
    /// change it (the model follows), undo the change, delete one nothing uses; the list gives
    /// each row's name, expression, value, unit and source.
    #[test]
    fn the_apps_parameters_work() -> Result<(), String> {
        let mut core = Core::default();
        core.execute("parameters.change", &json!({ "name": "w", "expression": "15 mm", "comment": "width" }))?;
        core.execute("solid.box", &json!({ "length": 10, "width": 10, "height": 10 }))?;
        let list = core.execute("parameters.list", &json!({}))?;
        let rows = list["parameters"].as_array().ok_or("no rows")?;
        let length = rows.iter().find(|r| r["input"] == "Length").ok_or_else(|| format!("no Length row: {list}"))?;
        let name = length["name"].as_str().ok_or("unnamed")?.to_string();
        for key in ["expression", "value", "unit", "source"] {
            if length.get(key).is_none() {
                return Err(format!("a row has no {key}: {length}"));
            }
        }
        core.execute("parameters.change", &json!({ "name": name, "expression": "2 * w" }))?;
        if (core.scene().max[0] - core.scene().min[0] - 30.0).abs() > 1e-6 {
            return Err("the box did not follow its length".into());
        }
        core.execute("edit.undo", &json!({}))?;
        if (core.scene().max[0] - core.scene().min[0] - 10.0).abs() > 1e-6 {
            return Err("undo did not set the length back".into());
        }
        core.execute("parameters.change", &json!({ "name": "spare", "expression": "3" }))?;
        core.execute("parameters.delete", &json!({ "name": "spare" }))?;
        let after = core.execute("parameters.list", &json!({}))?;
        if after["parameters"].as_array().is_some_and(|r| r.iter().any(|p| p["name"] == "spare")) {
            Err("spare is still there".into())
        } else {
            Ok(())
        }
    }

    /// History as the app edits it: move a feature earlier or later by its new index (refused
    /// when that would break it), delete one (undoable).
    #[test]
    fn the_apps_history_edits_run() -> Result<(), String> {
        let mut core = Core::default();
        core.execute("solid.box", &json!({ "length": 10, "width": 10, "height": 10, "name": "A" }))?;
        core.execute("solid.cylinder", &json!({ "radius": 3, "height": 20, "name": "C" }))?;
        core.execute("solid.sphere", &json!({ "radius": 2, "name": "S" }))?;
        let names = |core: &Core| -> Vec<String> {
            core.timeline()["features"].as_array().into_iter().flatten().filter_map(|f| f["name"].as_str().map(str::to_owned)).collect()
        };
        core.execute("timeline.reorder", &json!({ "feature": "S", "position": 0 }))?;
        if names(&core) != ["S", "A", "C"] {
            return Err(format!("after moving S first: {:?}", names(&core)));
        }
        core.execute("timeline.reorder", &json!({ "feature": "S", "position": 1 }))?;
        if names(&core) != ["A", "S", "C"] {
            return Err(format!("after moving S later: {:?}", names(&core)));
        }
        core.execute("timeline.delete", &json!({ "feature": "C" }))?;
        if names(&core) != ["A", "S"] {
            return Err(format!("after deleting C: {:?}", names(&core)));
        }
        core.execute("edit.undo", &json!({}))?;
        if names(&core) != ["A", "S", "C"] { Err(format!("undo did not bring C back: {:?}", names(&core))) } else { Ok(()) }
    }

    /// Export and Insert as the app sends them: a box out as STEP and as STL, each back into a
    /// new design as a body.
    #[test]
    fn the_apps_export_and_insert_round_trip() -> Result<(), String> {
        let dir = std::env::temp_dir().join(format!("trigon-io-{}", std::process::id()));
        std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        let mut core = Core::default();
        core.execute("solid.box", &json!({ "length": 12, "width": 8, "height": 5 }))?;
        for (ext, insert) in [("step", "file.insert_step"), ("stl", "file.insert_mesh")] {
            let path = dir.join(format!("Part.{ext}"));
            core.execute("file.export", &json!({ "path": path.to_string_lossy() }))?;
            let mut other = Core::default();
            other.execute(insert, &json!({ "path": path.to_string_lossy() }))?;
            let scene = other.scene();
            if (scene.max[0] - scene.min[0] - 12.0).abs() > 0.01 {
                return Err(format!("the {ext} came back {:?} to {:?}", scene.min, scene.max));
            }
        }
        std::fs::remove_dir_all(&dir).map_err(|e| e.to_string())
    }

    /// A body that no mesh can be made of is left out of an STL, 3MF or OBJ, and the reply's `skipped` names it: the app
    /// makes no file then. STEP takes it, but no body that is a mesh, which is no fault of the file.
    #[test]
    fn a_body_left_out_of_an_export_is_named() -> Result<(), String> {
        let dir = std::env::temp_dir().join(format!("trigon-left-out-{}", std::process::id()));
        std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        let mut core = Core::default();
        core.execute("solid.box", &json!({ "length": 20, "width": 20, "height": 5, "center": [100, 0, 2.5], "body_name": "Plate" }))?;
        for (whole, file) in [(true, None), (false, Some("crossed_sheet.step"))] {
            if let Some(file) = file {
                let path = format!("{}/tests/{file}", env!("CARGO_MANIFEST_DIR"));
                core.execute("file.insert_step", &json!({ "path": path }))?;
            }
            for ext in ["stl", "3mf", "obj", "step"] {
                let path = dir.join(format!("Case.{ext}"));
                let said = core.execute("file.export", &json!({ "path": path.to_string_lossy() }))?;
                let want = if whole || ext == "step" { Value::Null } else { json!(["Bow"]) };
                if said["skipped"] != want {
                    return Err(format!("{ext}: {said}"));
                }
            }
        }
        let mut core = Core::default();
        core.execute("solid.box", &json!({ "length": 20, "width": 20, "height": 5, "center": [100, 0, 2.5], "body_name": "Plate" }))?;
        core.execute("file.export", &json!({ "path": dir.join("Scan.stl").to_string_lossy() }))?;
        core.execute("file.insert_mesh", &json!({ "path": dir.join("Scan.stl").to_string_lossy() }))?;
        let names: Vec<String> = core.scene().bodies.iter().map(|b| b.name.clone()).filter(|n| n != "Plate").collect();
        for (ext, want) in [("stl", Value::Null), ("step", json!(names))] {
            let path = dir.join(format!("Both.{ext}"));
            let said = core.execute("file.export", &json!({ "path": path.to_string_lossy() }))?;
            if said["skipped"] != want || names.len() != 1 {
                return Err(format!("{names:?} as {ext}: {said}"));
            }
        }
        std::fs::remove_dir_all(&dir).map_err(|e| e.to_string())
    }

    /// Interference as the Inspect panel asks for it: of three bodies, the box and the
    /// cylinder standing in it clash, with the overlap's volume and box; the sphere apart does not.
    #[test]
    fn interference_finds_the_overlap() -> Result<(), String> {
        let mut core = Core::default();
        core.execute("solid.box", &json!({ "length": 10, "width": 10, "height": 10, "operation": "new" }))?;
        core.execute("solid.cylinder", &json!({ "radius": 3, "height": 20, "operation": "new" }))?;
        core.execute("solid.sphere", &json!({ "radius": 2, "center": [40, 0, 0], "operation": "new" }))?;
        let r = core.execute("inspect.interference", &json!({}))?;
        let clashes = r["interferences"].as_array().ok_or("no list")?;
        let [c] = &clashes[..] else { return Err(format!("{} clashes: {r}", clashes.len())) };
        // A quarter of the cylinder (r 3) is in the box, 10 high: π 9 10 / 4.
        let volume = c["volume_mm3"].as_f64().ok_or("no volume")?;
        let want = std::f64::consts::PI * 9.0 * 10.0 / 4.0;
        let top = c["bbox"]["max"][2].as_f64().ok_or("no box")?;
        if (volume - want).abs() > 0.02 * want || (top - 10.0).abs() > 1e-6 {
            return Err(format!("overlap {volume} mm³, not {want}: {c}"));
        }
        if c["a"].as_str().is_none() || c["b"].as_str().is_none() || c["center"].as_array().map_or(0, Vec::len) != 3 {
            return Err(format!("a clash names its bodies and centre: {c}"));
        }
        Ok(())
    }

    /// The Surface tab as the app sends it: walls extruded from a sketch, a floor and a roof
    /// patched, the three stitched into a closed solid; a surface thickened, offset, revolved
    /// and lofted.
    #[test]
    fn the_apps_surface_commands_run() -> Result<(), String> {
        let mut core = Core::default();
        let names = |core: &Core| -> Vec<String> {
            core.bodies()["bodies"].as_array().into_iter().flatten().filter_map(|b| b["name"].as_str().map(str::to_owned)).collect()
        };
        for (name, offset) in [("Floor", 0.0), ("Roof", 10.0)] {
            core.execute("sketch.create", &json!({ "plane": "XY", "offset": offset, "name": name }))?;
            core.execute("sketch.rectangle.center", &json!({ "center": [0.0, 0.0], "corner": [5.0, 5.0] }))?;
            core.execute("sketch.finish", &json!({}))?;
        }
        core.execute("surface.extrude", &json!({ "sketch": "Floor", "distance": 10.0 }))?;
        core.execute("surface.patch", &json!({ "sketch": "Floor" }))?;
        core.execute("surface.patch", &json!({ "sketch": "Roof" }))?;
        let parts = names(&core);
        if parts.len() != 3 {
            return Err(format!("walls, floor and roof: {parts:?}"));
        }
        core.execute("surface.stitch", &json!({ "bodies": parts }))?;
        let closed = core.execute("inspect.measure", &json!({}))?;
        let volume = closed["total"]["volume_mm3"].as_f64().unwrap_or(0.0);
        if (volume - 1000.0).abs() > 1.0 {
            return Err(format!("the stitched box holds {volume} mm³, not 1000: {closed}"));
        }
        // A lone surface thickened, then a face of the box offset.
        core.execute("surface.patch", &json!({ "sketch": "Roof" }))?;
        let sheet = names(&core).last().cloned().ok_or("no patch")?;
        core.execute("surface.thicken", &json!({ "bodies": [sheet], "thickness": 1.0, "operation": "new" }))?;
        core.execute("surface.offset", &json!({ "faces": [[0.0, 0.0, 0.0]], "distance": 2.0 }))?;
        core.execute("sketch.create", &json!({ "plane": "XY", "name": "Side" }))?;
        core.execute("sketch.rectangle.two_point", &json!({ "p0": [10.0, 0.0], "p1": [15.0, 5.0] }))?;
        core.execute("sketch.finish", &json!({}))?;
        core.execute("surface.revolve", &json!({ "sketch": "Side", "axis": "Y", "angle": "90 deg" }))?;
        core.execute("surface.loft", &json!({ "sections": [{ "sketch": "Floor" }, { "sketch": "Roof" }] }))?;
        Ok(())
    }

    /// The rest of the Surface tab as the app sends it, on a 10 mm square sheet at z = 0 and
    /// another at z = 10: trim by a plane keeping the tapped side, extend a tapped edge, a
    /// ruled strip off an edge, a blend between the two sheets' edges, reverse normal, and
    /// unstitch a four-walled surface into its walls.
    #[test]
    fn the_apps_surface_modify_runs() -> Result<(), String> {
        let mut core = Core::default();
        let names = |core: &Core| -> Vec<String> {
            core.bodies()["bodies"].as_array().into_iter().flatten().filter_map(|b| b["name"].as_str().map(str::to_owned)).collect()
        };
        let span = |core: &Core, name: &str, axis: usize| -> (f32, f32) {
            let scene = core.scene();
            let v: Vec<f32> =
                scene.bodies.iter().filter(|b| b.name == name).flat_map(|b| b.positions.chunks(3).map(|p| p[axis]).collect::<Vec<_>>()).collect();
            (v.iter().copied().fold(f32::MAX, f32::min), v.iter().copied().fold(f32::MIN, f32::max))
        };
        for (name, offset) in [("Floor", 0.0), ("Roof", 10.0)] {
            core.execute("sketch.create", &json!({ "plane": "XY", "offset": offset, "name": name }))?;
            core.execute("sketch.rectangle.center", &json!({ "center": [0.0, 0.0], "corner": [5.0, 5.0] }))?;
            core.execute("sketch.finish", &json!({}))?;
        }
        core.execute("surface.patch", &json!({ "sketch": "Floor" }))?;
        let floor = names(&core).last().cloned().ok_or("no floor")?;
        core.execute("surface.trim", &json!({ "body": floor, "plane": "YZ", "keep": [2.0, 0.0, 0.0] }))?;
        let (lo, hi) = span(&core, &floor, 0);
        if lo.abs() > 1e-3 || (hi - 5.0).abs() > 1e-3 {
            return Err(format!("trimmed at x = 0 keeping +x: spans {lo}…{hi}"));
        }
        core.execute("surface.extend", &json!({ "body": floor, "edges": [[5.0, 0.0, 0.0]], "distance": 3.0, "mode": "natural" }))?;
        let (_, hi) = span(&core, &floor, 0);
        if (hi - 8.0).abs() > 1e-3 {
            return Err(format!("extended 3 mm past x = 5: reaches {hi}"));
        }
        let before = names(&core).len();
        core.execute("surface.ruled", &json!({ "body": floor, "edges": [[2.0, 5.0, 0.0]], "distance": 4.0, "mode": "normal" }))?;
        core.execute("surface.reverse_normal", &json!({ "body": floor }))?;
        core.execute("surface.patch", &json!({ "sketch": "Roof" }))?;
        let roof = names(&core).last().cloned().ok_or("no roof")?;
        core.execute(
            "surface.blend",
            &json!({ "from": { "body": floor, "edges": [[2.0, -5.0, 0.0]] }, "to": { "body": roof, "edges": [[2.0, -5.0, 10.0]] }, "continuity": ["g1", "g1"] }),
        )?;
        if names(&core).len() < before + 3 {
            return Err(format!("a ruled strip, a roof and a blend: {:?}", names(&core)));
        }
        core.execute("surface.extrude", &json!({ "sketch": "Floor", "distance": 5.0 }))?;
        let walls = names(&core).last().cloned().ok_or("no walls")?;
        let count = names(&core).len();
        core.execute("surface.unstitch", &json!({ "body": walls }))?;
        if names(&core).len() != count + 3 { Err(format!("four walls unstitched: {:?}", names(&core))) } else { Ok(()) }
    }

    /// The Sheet Metal tab as the app sends it: the active rule made 2 mm, a base flange from a
    /// sketch, a fold along a sketch line (a fold may not cross a flange's bend yet), an edge
    /// flange and a hem on tapped edges, unfold, the flat pattern out as DXF, refold.
    #[test]
    fn the_apps_sheet_metal_runs() -> Result<(), String> {
        let mut core = Core::default();
        let rule = core.execute("sheet.rules", &json!({}))?["active"].as_str().ok_or("no active rule")?.to_string();
        core.execute("sheet.manage_rules", &json!({ "name": rule, "thickness": "2 mm", "bend_radius": "2 mm" }))?;
        core.execute("sketch.create", &json!({ "plane": "XY", "name": "Base" }))?;
        core.execute("sketch.rectangle.two_point", &json!({ "p0": [0.0, 0.0], "p1": [40.0, 30.0] }))?;
        core.execute("sketch.finish", &json!({}))?;
        core.execute("sheet.flange", &json!({ "base": { "sketch": "Base" } }))?;
        if (core.scene().max[2] - 2.0).abs() > 1e-6 {
            return Err(format!("the sheet is {} thick, not the rule's 2 mm", core.scene().max[2]));
        }
        core.execute("sketch.create", &json!({ "plane": { "face": [20.0, 15.0, 2.0] }, "name": "Bend" }))?;
        let line = core.execute("sketch.line", &json!({ "points": [[30.0, -5.0], [30.0, 35.0]] }))?;
        let curve = core.sketch()["curves"]
            .as_array()
            .and_then(|c| c.iter().rev().find(|c| c["kind"] == "line"))
            .and_then(|c| c["id"].as_str().map(str::to_owned))
            .ok_or_else(|| format!("no line: {line}"))?;
        let bend = core.sketch()["name"].as_str().ok_or("no sketch")?.to_string();
        core.execute("sketch.finish", &json!({}))?;
        core.execute("sheet.fold", &json!({ "sketch": bend, "curve": curve, "angle": "45 deg" }))?;
        core.execute("sheet.flange", &json!({ "edges": [[20.0, 0.0, 2.0]], "height": 15.0, "angle": "90 deg" }))?;
        core.execute("sheet.hem", &json!({ "edges": [[20.0, 30.0, 2.0]], "length": 6.0 }))?;
        let body = core.bodies()["bodies"][0]["name"].as_str().ok_or("no body")?.to_string();
        core.execute("sheet.unfold", &json!({ "body": body }))?;
        let dir = std::env::temp_dir().join(format!("trigon-sheet-{}", std::process::id()));
        std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        let dxf = dir.join("Flat.dxf");
        core.execute("sheet.export_dxf", &json!({ "body": body, "path": dxf.to_string_lossy() }))?;
        let text = std::fs::read_to_string(&dxf).map_err(|e| e.to_string())?;
        std::fs::remove_dir_all(&dir).map_err(|e| e.to_string())?;
        if !text.contains("ENTITIES") {
            return Err("the DXF has no entities".into());
        }
        core.execute("sheet.refold", &json!({ "body": body }))?;
        Ok(())
    }

    /// Assembly as the app does it: two bodies made components, each body reports its
    /// occurrence, a revolute joint between a face of each (a tap on the pin's foot and on the
    /// base's top), then driven a quarter turn: the pin stands on the base and turns.
    #[test]
    fn the_apps_joint_runs() -> Result<(), String> {
        let mut core = Core::default();
        core.execute("solid.box", &json!({ "length": 40, "width": 40, "height": 10, "operation": "new", "body_name": "Base" }))?;
        core.execute("solid.box", &json!({ "length": 20, "width": 4, "height": 4, "operation": "new", "body_name": "Arm" }))?;
        core.execute("component.from_bodies", &json!({ "bodies": ["Base", "Arm"] }))?;
        let bodies = core.bodies();
        let occ = |name: &str| -> Result<String, String> {
            bodies["bodies"]
                .as_array()
                .and_then(|b| b.iter().find(|b| b["name"] == name))
                .and_then(|b| b["occurrence"].as_str().map(str::to_owned))
                .ok_or_else(|| format!("{name} has no occurrence: {bodies}"))
        };
        let (base, arm) = (occ("Base")?, occ("Arm")?);
        core.execute(
            "joint.create",
            &json!({ "type": "revolute",
            "a": { "occurrence": base, "face": [20.0, 20.0, 10.0] }, "b": { "occurrence": arm, "face": [10.0, 2.0, 0.0] }, "name": "Hinge" }),
        )?;
        if (core.scene().max[2] - 14.0).abs() > 1e-6 {
            return Err(format!("the arm does not stand on the base: top at {}", core.scene().max[2]));
        }
        // The arm's extent along X: 20 lying along it, 4 once turned a quarter about Z.
        let arm_x = |core: &Core| -> f32 {
            let scene = core.scene();
            let xs: Vec<f32> =
                scene.bodies.iter().filter(|b| b.name == "Arm").flat_map(|b| b.positions.chunks(3).map(|p| p[0]).collect::<Vec<_>>()).collect();
            xs.iter().copied().fold(f32::MIN, f32::max) - xs.iter().copied().fold(f32::MAX, f32::min)
        };
        let list = core.execute("joint.list", &json!({}))?;
        if !list["joints"].as_array().is_some_and(|j| j.iter().any(|j| j["name"] == "Hinge")) {
            return Err(format!("the joint list names Hinge: {list}"));
        }
        let before = arm_x(&core);
        let drive = core.execute("joint.drive", &json!({ "joint": "Hinge", "value": 90.0 }))?;
        let after = arm_x(&core);
        if (before - after).abs() < 10.0 { Err(format!("the arm spans {before} then {after} along X: {drive}")) } else { Ok(()) }
    }

    /// A cam as the app sends it: an eccentric disc (radius 30 about (10, 0)) on a revolute
    /// joint about Z, a tappet on a slider along X touching it, and the cam joint between them
    /// with the cam's outline picked as a point on its top edge. Turned 90°, the tappet's tip
    /// moves to √(30² − 10²), as a knife edge on that circle does.
    #[test]
    fn the_apps_cam_runs() -> Result<(), String> {
        let mut core = Core::default();
        core.execute(
            "solid.box",
            &json!({ "length": 180, "width": 180, "height": 10, "corner": [-90, -90, -20], "operation": "new", "body_name": "Base" }),
        )?;
        core.execute("sketch.create", &json!({ "plane": "XY" }))?;
        core.execute("sketch.circle.center", &json!({ "center": [10.0, 0.0], "radius": 30.0 }))?;
        core.execute("sketch.finish", &json!({}))?;
        core.execute("solid.extrude", &json!({ "distance": 5.0, "operation": "new", "body_name": "Disc" }))?;
        core.execute(
            "solid.box",
            &json!({ "length": 20, "width": 4, "height": 5, "corner": [40, -2, 0], "operation": "new", "body_name": "Tappet" }),
        )?;
        core.execute("component.from_bodies", &json!({ "bodies": ["Base", "Disc", "Tappet"] }))?;
        core.execute("occurrence.ground", &json!({ "occurrence": "Base:1", "grounded": true }))?;
        let at = |o: &str, p: [f64; 3], z: [f64; 3]| json!({ "occurrence": o, "point": p, "z": z });
        for (kind, name, occ, p, z) in
            [("revolute", "Cam", "Disc:1", [0.0, 0.0, 0.0], [0.0, 0.0, 1.0]), ("slider", "Follower", "Tappet:1", [0.0, 0.0, 2.5], [1.0, 0.0, 0.0])]
        {
            core.execute("joint.create", &json!({ "type": kind, "name": name, "a": at(occ, p, z), "b": at("Base:1", p, z), "flip": true }))?;
        }
        let r = core.execute(
            "joint.cam",
            &json!({ "a": "Cam", "b": "Follower", "profile": { "edges": [[10.0, 30.0, 5.0]], "occurrence": "Disc:1" }, "follower": "knife" }),
        )?;
        let start = joint_value(&mut core, "Follower")?;
        core.execute("joint.drive", &json!({ "joint": "Cam", "value": 90.0 }))?;
        let moved = joint_value(&mut core, "Follower")? - start;
        let want = (30.0f64 * 30.0 - 10.0 * 10.0).sqrt() - 40.0;
        if (moved.abs() - want.abs()).abs() > 1e-2 { Err(format!("the tappet moved {moved}, not {want}: {r}")) } else { Ok(()) }
    }

    /// Contact as the app sends it: an arm hinged on a base, a grounded stop block in its
    /// sweep. Without a contact set a quarter turn goes through the block; with the arm and
    /// the block in one, the drive stops short where they meet.
    #[test]
    fn the_apps_contact_set_runs() -> Result<(), String> {
        let turned = |contact: bool| -> Result<f64, String> {
            let mut core = Core::default();
            core.execute("solid.box", &json!({ "length": 40, "width": 40, "height": 10, "operation": "new", "body_name": "Base" }))?;
            core.execute("solid.box", &json!({ "length": 20, "width": 4, "height": 4, "operation": "new", "body_name": "Arm" }))?;
            core.execute(
                "solid.box",
                &json!({ "length": 4, "width": 4, "height": 4, "corner": [21, 25, 10], "operation": "new", "body_name": "Stop" }),
            )?;
            core.execute("component.from_bodies", &json!({ "bodies": ["Base", "Arm", "Stop"] }))?;
            for o in ["Base:1", "Stop:1"] {
                core.execute("occurrence.ground", &json!({ "occurrence": o, "grounded": true }))?;
            }
            core.execute(
                "joint.create",
                &json!({ "type": "revolute", "name": "Hinge",
                "a": { "occurrence": "Base:1", "face": [15.0, 20.0, 10.0] }, "b": { "occurrence": "Arm:1", "face": [10.0, 2.0, 0.0] } }),
            )?;
            if contact {
                core.execute("contact.create", &json!({ "occurrences": ["Arm:1", "Stop:1"] }))?;
            }
            let start = joint_value(&mut core, "Hinge")?;
            for target in [90.0, -90.0] {
                core.execute("joint.drive", &json!({ "joint": "Hinge", "value": start + target }))?;
                let v = joint_value(&mut core, "Hinge")? - start;
                if (v - target).abs() > 1e-3 {
                    return Ok(v);
                }
                core.execute("joint.drive", &json!({ "joint": "Hinge", "value": start }))?;
            }
            Ok(f64::NAN)
        };
        let free = turned(false)?;
        if !free.is_nan() {
            return Err(format!("without contact the arm stopped at {free}"));
        }
        let stopped = turned(true)?;
        if stopped.is_nan() || stopped.abs() < 1.0 { Err(format!("with contact the arm turned to {stopped}")) } else { Ok(()) }
    }

    /// A decal on a box's top face comes back as one picture lying on that face, its pixels
    /// decoded, and covering only the face: one 60 mm wide on a 40 mm face shows the middle
    /// two thirds of it.
    #[test]
    fn a_decal_comes_back_on_its_face() -> Result<(), String> {
        let dir = std::env::temp_dir().join(format!("trigon-decal-{}", std::process::id()));
        std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        let path = dir.join("logo.png");
        image::RgbaImage::from_fn(8, 4, |x, _| image::Rgba([if x < 4 { 255 } else { 0 }, 0, 0, 255])).save(&path).map_err(|e| e.to_string())?;
        let mut core = Core::default();
        core.execute("solid.box", &json!({ "length": 40, "width": 40, "height": 10, "operation": "new" }))?;
        if !core.images().is_empty() {
            return Err("a picture before any was placed".into());
        }
        core.execute("canvas.decal", &json!({ "path": path.to_string_lossy(), "face": [20.0, 20.0, 10.0], "width": 60.0 }))?;
        let images = core.images();
        let [image] = images.as_slice() else { return Err(format!("{} pictures", images.len())) };
        if image.size != [8, 4] || image.rgba.len() != 8 * 4 * 4 || image.rgba[0] != 255 {
            return Err(format!("pixels {:?}, first {:?}", image.size, &image.rgba[..4.min(image.rgba.len())]));
        }
        if image.corners.iter().any(|c| (c[2] - 10.0).abs() > 1e-4) {
            return Err(format!("not on the top: {:?}", image.corners));
        }
        let s: Vec<f32> = image.cover.iter().flatten().map(|p| p[0]).collect();
        let (lo, hi) = (s.iter().copied().fold(f32::MAX, f32::min), s.iter().copied().fold(f32::MIN, f32::max));
        if s.is_empty() || (lo - 1.0 / 6.0).abs() > 1e-3 || (hi - 5.0 / 6.0).abs() > 1e-3 {
            return Err(format!("the cover spans s {lo}..{hi}, not the face's 1/6..5/6"));
        }
        std::fs::remove_dir_all(&dir).ok();
        Ok(())
    }

    /// A decal as the app places it: on the face tapped, named by its body and index, centred
    /// at the tapped point, which the GPU reads back a little off the face (here 0.0134 mm
    /// above the top, which `canvas.decal` refuses as on no face).
    #[test]
    fn a_decal_goes_on_the_tapped_face() -> Result<(), String> {
        let dir = std::env::temp_dir().join(format!("trigon-tapped-decal-{}", std::process::id()));
        std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        let path = dir.join("logo.png");
        image::RgbaImage::from_pixel(4, 2, image::Rgba([40, 40, 45, 255])).save(&path).map_err(|e| e.to_string())?;
        let mut core = Core::default();
        core.execute("solid.box", &json!({ "length": 40, "width": 40, "height": 20, "operation": "new" }))?;
        let scene = core.scene();
        let b = &scene.bodies[0];
        let top = b
            .indices
            .chunks(3)
            .zip(&b.tri_face)
            .find(|(t, _)| t.iter().all(|&v| (b.positions[v as usize * 3 + 2] - 20.0).abs() < 1e-4))
            .map(|(_, f)| *f)
            .ok_or("no top face")?;
        let tapped = [16.8477, 12.7403, 20.0134];
        core.execute("trigon.decal", &json!({ "path": path.to_string_lossy(), "face": tapped, "body": b.name, "index": top }))?;
        let images = core.images();
        std::fs::remove_dir_all(&dir).ok();
        let [image] = images.as_slice() else { return Err(format!("{} pictures", images.len())) };
        let centre: Vec<f32> = (0..3).map(|k| image.corners.iter().map(|c| c[k]).sum::<f32>() / 4.0).collect();
        if (centre[2] - 20.0).abs() > 1e-3 || (centre[0] - 16.8477).abs() > 0.05 || (centre[1] - 12.7403).abs() > 0.05 {
            Err(format!("centred at {centre:?}"))
        } else {
            Ok(())
        }
    }

    /// New Sketch on a flat face tapped a hair off it (as the GPU reads a tap back) is on the
    /// face itself, not on a construction plane tangent to it.
    #[test]
    fn a_sketch_on_a_flat_face_tapped_off_it_is_on_the_face() -> Result<(), String> {
        let mut core = Core::default();
        core.execute("solid.box", &json!({ "length": 40, "width": 40, "height": 20, "operation": "new" }))?;
        core.execute("trigon.sketch_on_face", &json!({ "face": [16.8477, 12.7403, 20.0134] }))?;
        let planes = core.timeline().to_string().matches("\"Plane\"").count() + core.timeline().to_string().matches("Tangent").count();
        if planes > 0 { Err(format!("a construction plane was made: {}", core.timeline())) } else { Ok(()) }
    }

    /// A render shows a decal: a red picture laid over a box's whole top, seen from above,
    /// turns the box red in the image.
    #[test]
    fn a_render_shows_a_decal() -> Result<(), String> {
        if trigon_render::gpu::Gpu::headless().is_err() {
            eprintln!("skipping: no GPU");
            return Ok(());
        }
        let dir = std::env::temp_dir().join(format!("trigon-render-decal-{}", std::process::id()));
        std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        let picture = dir.join("red.png");
        image::RgbaImage::from_pixel(4, 4, image::Rgba([220, 20, 20, 255])).save(&picture).map_err(|e| e.to_string())?;
        let mut core = Core::default();
        core.execute("solid.box", &json!({ "length": 40, "width": 40, "height": 10, "operation": "new" }))?;
        core.execute("canvas.decal", &json!({ "path": picture.to_string_lossy(), "face": [20.0, 20.0, 10.0], "width": 80.0 }))?;
        let out = dir.join("render.png");
        let camera = ViewCamera { eye: [20.0, 20.0, 200.0], target: [20.0, 20.0, 10.0], up: [0.0, 1.0, 0.0], fov: 0.4 };
        core.render(&out.to_string_lossy(), 32, 32, 16, camera)?;
        let png = image::open(&out).map_err(|e| e.to_string())?.to_rgba8();
        std::fs::remove_dir_all(&dir).ok();
        let centre = png.get_pixel(16, 16).0;
        let (r, g) = (u16::from(centre[0]), u16::from(centre[1]));
        if r > 60 && r > 2 * g { Ok(()) } else { Err(format!("the top's centre is {centre:?}, not red")) }
    }

    /// A Trigon document keeps its decals: saved and opened again, the picture is still on
    /// the face (a design holding pictures is written as a container inside the document).
    #[test]
    fn a_trigon_document_keeps_its_decals() -> Result<(), String> {
        let dir = std::env::temp_dir().join(format!("trigon-keeps-decal-{}", std::process::id()));
        std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        let picture = dir.join("logo.png");
        image::RgbaImage::from_pixel(4, 2, image::Rgba([200, 30, 30, 255])).save(&picture).map_err(|e| e.to_string())?;
        let mut core = Core::default();
        core.execute("solid.box", &json!({ "length": 40, "width": 40, "height": 10, "operation": "new" }))?;
        core.execute("canvas.decal", &json!({ "path": picture.to_string_lossy(), "face": [20.0, 20.0, 10.0] }))?;
        let file = dir.join("Decal.trigon");
        core.save(&file.to_string_lossy())?;
        let mut again = Core::default();
        again.open(&file.to_string_lossy())?;
        let images = again.images();
        std::fs::remove_dir_all(&dir).ok();
        match images.as_slice() {
            [image] if image.decal && image.size == [4, 2] => Ok(()),
            other => Err(format!("{} pictures after opening it again", other.len())),
        }
    }

    /// Delete from the Browser as the app sends it: a body by name (gone from there on), and
    /// a component by the id its placement names, its body with it; one undo brings the
    /// component and its body back.
    #[test]
    fn the_browser_deletes_bodies_and_components() -> Result<(), String> {
        let names = |core: &Core| -> Vec<String> {
            core.bodies()["bodies"].as_array().into_iter().flatten().filter_map(|b| b["name"].as_str().map(str::to_owned)).collect()
        };
        let mut core = Core::default();
        for (name, length) in [("Base", 40), ("Arm", 20), ("Loose", 10)] {
            core.execute("solid.box", &json!({ "length": length, "width": 4, "height": 4, "operation": "new", "body_name": name }))?;
        }
        core.execute("component.from_bodies", &json!({ "bodies": ["Base", "Arm"] }))?;
        core.execute("solid.remove", &json!({ "bodies": ["Loose"] }))?;
        if names(&core).contains(&"Loose".to_string()) {
            return Err(format!("Loose is still there: {:?}", names(&core)));
        }
        let list = core.execute("component.list", &json!({}))?;
        let arm = list["components"][0]["children"]
            .as_array()
            .and_then(|c| c.iter().find(|o| o["name"] == "Arm:1"))
            .and_then(|o| o["component"].as_u64())
            .ok_or("no Arm placement")?;
        let deleted = core.execute("trigon.delete_component", &json!({ "component": arm }))?;
        if names(&core) != ["Base"] {
            return Err(format!("left {:?}, not just Base: {deleted} {}", names(&core), core.execute("component.list", &json!({}))?));
        }
        core.execute("edit.undo", &json!({}))?;
        let placed = core.execute("component.list", &json!({}))?.to_string().contains("Arm:1");
        if names(&core).len() == 2 && placed { Ok(()) } else { Err(format!("undo brought back {:?}, Arm:1 placed: {placed}", names(&core))) }
    }

    /// Configurations as the app makes them: a parameter and a fillet's suppression become
    /// columns (the current design the Default row), a Large row without the fillet is added,
    /// and activating each row rebuilds the design as that row says; one undo step each.
    #[test]
    fn the_apps_configurations_run() -> Result<(), String> {
        let mut core = Core::default();
        core.execute("parameters.add", &json!({ "name": "width", "expression": "40 mm" }))?;
        core.execute("solid.box", &json!({ "length": "width", "width": 30, "height": 10, "operation": "new" }))?;
        core.execute("solid.fillet", &json!({ "edges": [[20.0, 0.0, 10.0]], "radius": 2.0 }))?;
        core.execute("config.configure", &json!({ "params": ["width"], "features": ["Fillet1"] }))?;
        core.execute("config.row", &json!({ "name": "Large", "values": { "param:width": "80 mm", "suppress:Fillet1": "true" } }))?;
        let fillet_suppressed = |core: &Core| {
            core.timeline()["features"].as_array().and_then(|f| f.iter().find(|f| f["name"] == "Fillet1")).map(|f| f["suppressed"] == true)
        };
        core.execute("config.activate", &json!({ "row": "Large" }))?;
        let (large, suppressed) = (core.scene().max[0], fillet_suppressed(&core));
        core.execute("config.activate", &json!({ "row": "Default" }))?;
        let (small, kept) = (core.scene().max[0], fillet_suppressed(&core));
        if (large - 80.0).abs() > 1e-3 || (small - 40.0).abs() > 1e-3 || suppressed != Some(true) || kept != Some(false) {
            return Err(format!("Large {large} (fillet suppressed {suppressed:?}), Default {small} (suppressed {kept:?})"));
        }
        core.execute("edit.undo", &json!({}))?;
        if (core.scene().max[0] - 80.0).abs() > 1e-3 {
            return Err("undo does not go back to Large".into());
        }
        // A cell of the active row changes the design at once.
        core.execute("config.activate", &json!({ "row": "Large" }))?;
        core.execute("trigon.config_set", &json!({ "row": "Large", "values": { "param:width": "100 mm" } }))?;
        if (core.scene().max[0] - 100.0).abs() > 1e-3 {
            return Err(format!("the active row's new width shows {}", core.scene().max[0]));
        }
        core.execute("edit.undo", &json!({}))?;
        if (core.scene().max[0] - 80.0).abs() > 1e-3 {
            return Err(format!("one undo takes the cell back: {}", core.scene().max[0]));
        }
        // The panel's other commands: a copy of a row, renamed, a cell set, a column dropped,
        // the design taken into a row, a row deleted.
        core.execute("config.row", &json!({ "name": "Config 3", "from": "Large" }))?;
        core.execute("config.row", &json!({ "name": "Config 3", "rename": "Wide" }))?;
        core.execute("config.row", &json!({ "name": "Wide", "values": { "param:width": "120 mm" } }))?;
        core.execute("config.activate", &json!({ "row": "Wide" }))?;
        let wide = core.scene().max[0];
        core.execute("config.column", &json!({ "feature": "Fillet1", "delete": true }))?;
        core.execute("parameters.change", &json!({ "name": "width", "expression": "60 mm" }))?;
        core.execute("config.update_from_design", &json!({ "row": "Wide" }))?;
        core.execute("config.row", &json!({ "name": "Large", "delete": true }))?;
        let table = core.execute("config.table", &json!({}))?;
        let names: Vec<&str> = table["rows"].as_array().into_iter().flatten().filter_map(|r| r["name"].as_str()).collect();
        let wide_now = table["rows"].as_array().and_then(|r| r.iter().find(|r| r["name"] == "Wide")).map(|r| r["values"]["param:width"].clone());
        if (wide - 120.0).abs() > 1e-3
            || names != ["Default", "Wide"]
            || table["columns"] != json!(["param:width"])
            || wide_now != Some(json!("60 mm"))
        {
            Err(format!("wide {wide}, rows {names:?}, table {table}"))
        } else {
            Ok(())
        }
    }

    /// Extrude's options as the app sends them, each on a 10 × 10 square sketched on XY with a
    /// 20 mm block standing 30 to 50 mm above it: To Object up to the block's underside, To Next
    /// (the same, found), Through All cutting a slot through a slab, Symmetric, Two Sides, a
    /// taper, and a start offset.
    #[test]
    fn the_apps_extrude_options_run() -> Result<(), String> {
        let square = |core: &mut Core| -> Result<String, String> {
            let r = core.execute("sketch.create", &json!({ "plane": "XY" }))?;
            let name = r["name"].as_str().ok_or("no sketch")?.to_string();
            core.execute("sketch.rectangle.two_point", &json!({ "p0": [-5.0, -5.0], "p1": [5.0, 5.0] }))?;
            core.execute("sketch.finish", &json!({}))?;
            Ok(name)
        };
        let span = |core: &Core, name: &str| -> [f32; 2] {
            let s = core.scene();
            let zs: Vec<f32> =
                s.bodies.iter().filter(|b| b.name == name).flat_map(|b| b.positions.chunks(3).map(|p| p[2]).collect::<Vec<_>>()).collect();
            [zs.iter().copied().fold(f32::MAX, f32::min), zs.iter().copied().fold(f32::MIN, f32::max)]
        };
        let near = |a: [f32; 2], b: [f32; 2]| (a[0] - b[0]).abs() < 1e-3 && (a[1] - b[1]).abs() < 1e-3;
        let cases: [(&str, Value, [f32; 2]); 6] = [
            ("to object", json!({ "to": [0.0, 0.0, 30.0], "operation": "new" }), [0.0, 30.0]),
            ("to next", json!({ "to_next": true, "operation": "new" }), [0.0, 30.0]),
            ("symmetric", json!({ "distance": 10.0, "direction": "symmetric", "operation": "new" }), [-5.0, 5.0]),
            ("two sides", json!({ "distance": 10.0, "distance2": 4.0, "operation": "new" }), [-4.0, 10.0]),
            ("flipped", json!({ "distance": 10.0, "direction": "negative", "operation": "new" }), [-10.0, 0.0]),
            ("start offset", json!({ "distance": 10.0, "start_offset": 5.0, "operation": "new" }), [5.0, 15.0]),
        ];
        for (what, extra, want) in cases {
            let mut core = Core::default();
            core.execute(
                "solid.box",
                &json!({ "length": 20, "width": 20, "height": 20, "corner": [-10, -10, 30], "operation": "new", "body_name": "Block" }),
            )?;
            let sketch = square(&mut core)?;
            let mut p = json!({ "sketch": sketch, "body_name": "Post" });
            for (k, v) in extra.as_object().into_iter().flatten() {
                p[k] = v.clone();
            }
            core.execute("solid.extrude", &p).map_err(|e| format!("{what}: {e}"))?;
            let got = span(&core, "Post");
            if !near(got, want) {
                return Err(format!("{what}: the post spans z {got:?}, not {want:?}"));
            }
        }
        // A taper: the far end of a 10 mm post drafted 10° in is smaller than its foot.
        let mut core = Core::default();
        let sketch = square(&mut core)?;
        core.execute("solid.extrude", &json!({ "sketch": sketch, "distance": 10.0, "taper": "-10 deg", "operation": "new" }))?;
        let s = core.scene();
        let top: Vec<f32> = s.bodies[0].positions.chunks(3).filter(|p| (p[2] - 10.0).abs() < 1e-3).map(|p| p[0]).collect();
        let half = top.iter().copied().fold(f32::MIN, f32::max);
        if !(half < 5.0 - 1.0 && half > 0.0) {
            return Err(format!("the tapered post's top reaches x = {half}, not inside the foot's 5"));
        }
        // Through All: a cut through a slab from a sketch beneath it.
        let mut core = Core::default();
        core.execute("solid.box", &json!({ "length": 40, "width": 40, "height": 6, "corner": [-20, -20, 10], "operation": "new" }))?;
        let sketch = square(&mut core)?;
        let before = core.execute("inspect.measure", &json!({}))?["bodies"][0]["volume_mm3"].as_f64().unwrap_or(0.0);
        core.execute("solid.extrude", &json!({ "sketch": sketch, "through_all": true, "operation": "cut" }))?;
        let after = core.execute("inspect.measure", &json!({}))?["bodies"][0]["volume_mm3"].as_f64().unwrap_or(0.0);
        if (before - after - 600.0).abs() > 1e-3 { Err(format!("through all cut {} mm³, not 600", before - after)) } else { Ok(()) }
    }

    /// Revolve's options as the app sends them, turning a 10 × 10 profile 10 to 20 mm from the
    /// Z axis: the volume is the turn's share of the whole ring (π (20² − 10²) 10), and where it
    /// lies shows the side: One Side 90° (into +Y), Flipped (−Y), Symmetric 90° (±45°), Two
    /// Sides 60° and 30°, and To Object up to a face lying in the YZ plane, a quarter turn.
    #[test]
    fn the_apps_revolve_options_run() -> Result<(), String> {
        let ring = std::f64::consts::PI * (400.0 - 100.0) * 10.0;
        let cases: [(&str, Value, f64, [f32; 2]); 5] = [
            ("one side", json!({ "angle": "90 deg" }), 0.25, [0.0, 20.0]),
            ("flipped", json!({ "angle": "-90 deg" }), 0.25, [-20.0, 0.0]),
            ("symmetric", json!({ "angle": "90 deg", "direction": "symmetric" }), 0.25, [-14.142, 14.142]),
            ("two sides", json!({ "angle": "60 deg", "angle2": "30 deg" }), 0.25, [-10.0, 17.32]),
            ("to object", json!({ "to": [0.0, 20.0, 5.0] }), 0.25, [0.0, 20.0]),
        ];
        for (what, extra, share, ys) in cases {
            let mut core = Core::default();
            if what == "to object" {
                core.execute(
                    "solid.box",
                    &json!({ "length": 10, "width": 30, "height": 10, "corner": [-10, 5, 0], "operation": "new", "body_name": "Stop" }),
                )?;
            }
            let r = core.execute("sketch.create", &json!({ "plane": "XZ" }))?;
            let sketch = r["name"].as_str().ok_or("no sketch")?.to_string();
            core.execute("sketch.rectangle.two_point", &json!({ "p0": [10.0, 0.0], "p1": [20.0, 10.0] }))?;
            core.execute("sketch.finish", &json!({}))?;
            let mut p = json!({ "sketch": sketch, "axis": "Z", "operation": "new", "body_name": "Ring" });
            for (k, v) in extra.as_object().into_iter().flatten() {
                p[k] = v.clone();
            }
            core.execute("solid.revolve", &p).map_err(|e| format!("{what}: {e}"))?;
            let m = core.execute("inspect.measure", &json!({}))?;
            let volume =
                m["bodies"].as_array().and_then(|b| b.iter().find(|b| b["name"] == "Ring")).and_then(|b| b["volume_mm3"].as_f64()).unwrap_or(0.0);
            let scene = core.scene();
            let y: Vec<f32> =
                scene.bodies.iter().filter(|b| b.name == "Ring").flat_map(|b| b.positions.chunks(3).map(|p| p[1]).collect::<Vec<_>>()).collect();
            let got = [y.iter().copied().fold(f32::MAX, f32::min), y.iter().copied().fold(f32::MIN, f32::max)];
            if (volume / ring - share).abs() > 0.01 || (got[0] - ys[0]).abs() > 0.1 || (got[1] - ys[1]).abs() > 0.1 {
                return Err(format!("{what}: {:.3} of the ring, y {got:?} (want {share}, {ys:?})", volume / ring));
            }
        }
        Ok(())
    }

    /// Combine and Join as the app sends them, on two overlapping 20 mm cubes (A at the
    /// origin, B moved 10 along X; 4000 mm³ shared): Join makes one body of 12000 mm³, Cut
    /// leaves A 4000 (B consumed, or kept with Keep), Intersect the shared 4000; and an
    /// Extrude with Join on top of A makes it taller, still one body.
    #[test]
    fn the_apps_combine_and_join_run() -> Result<(), String> {
        let bodies = |core: &mut Core| -> Result<Vec<(String, f64)>, String> {
            let m = core.execute("inspect.measure", &json!({}))?;
            Ok(m["bodies"]
                .as_array()
                .into_iter()
                .flatten()
                .map(|b| (b["name"].as_str().unwrap_or("").to_string(), b["volume_mm3"].as_f64().unwrap_or(0.0)))
                .collect())
        };
        let two = || -> Result<Core, String> {
            let mut core = Core::default();
            core.execute("solid.box", &json!({ "length": 20, "width": 20, "height": 20, "operation": "new", "body_name": "A" }))?;
            core.execute(
                "solid.box",
                &json!({ "length": 20, "width": 20, "height": 20, "corner": [10, 0, 0], "operation": "new", "body_name": "B" }),
            )?;
            Ok(core)
        };
        // Operation, whether the tools are kept, and each body left with its volume.
        type Case<'a> = (&'a str, bool, &'a [(&'a str, f64)]);
        let cases: [Case; 4] = [
            ("join", false, &[("A", 12000.0)]),
            ("cut", false, &[("A", 4000.0)]),
            ("cut", true, &[("A", 4000.0), ("B", 8000.0)]),
            ("intersect", false, &[("A", 4000.0)]),
        ];
        for (operation, keep, want) in cases {
            let mut core = two()?;
            core.execute("solid.combine", &json!({ "target": "A", "tools": ["B"], "operation": operation, "keep_tools": keep }))
                .map_err(|e| format!("{operation}: {e}"))?;
            let mut got = bodies(&mut core)?;
            got.sort_by(|a, b| a.0.cmp(&b.0));
            let ok = got.len() == want.len() && got.iter().zip(want.iter()).all(|((n, v), (wn, wv))| n == wn && (v - wv).abs() < 1e-3);
            if !ok {
                return Err(format!("{operation} (keep {keep}): {got:?}, not {want:?}"));
            }
        }
        // Extrude Join: a 10 × 10 square on A's top, 5 up, joined to A.
        let mut core = Core::default();
        core.execute("solid.box", &json!({ "length": 20, "width": 20, "height": 20, "operation": "new", "body_name": "A" }))?;
        core.execute("trigon.sketch_on_face", &json!({ "face": [10.0, 10.0, 20.0] }))?;
        core.execute("sketch.rectangle.two_point", &json!({ "p0": [5.0, 5.0], "p1": [15.0, 15.0] }))?;
        core.execute("sketch.finish", &json!({}))?;
        let sketch = core.timeline()["features"]
            .as_array()
            .and_then(|f| f.iter().rev().find(|f| f["kind"] == "Sketch"))
            .and_then(|f| f["name"].as_str().map(str::to_owned))
            .ok_or("no sketch")?;
        core.execute("solid.extrude", &json!({ "sketch": sketch, "distance": 5.0, "operation": "join" }))?;
        let got = bodies(&mut core)?;
        if got.len() == 1 && (got[0].1 - 8500.0).abs() < 1e-3 { Ok(()) } else { Err(format!("extrude join: {got:?}, not one body of 8500")) }
    }

    /// The feature tree's commands as the app sends them: a feature renamed (the fillet on it
    /// still builds), what fails without it, rolled back to just after it, and back to the end.
    #[test]
    fn the_feature_tree_commands_run() -> Result<(), String> {
        let mut core = Core::default();
        core.execute("solid.box", &json!({ "length": 20, "width": 20, "height": 20, "operation": "new" }))?;
        core.execute("solid.fillet", &json!({ "edges": [[10.0, 0.0, 20.0]], "radius": 2.0 }))?;
        core.execute("timeline.rename", &json!({ "feature": "Box1", "name": "Base Block" }))?;
        let features = |core: &Core| core.timeline()["features"].as_array().cloned().unwrap_or_default();
        let names: Vec<String> = features(&core).iter().filter_map(|f| f["name"].as_str().map(str::to_owned)).collect();
        if names != ["Base Block", "Fillet1"] || features(&core).iter().any(|f| !f["error"].is_null()) {
            return Err(format!("after the rename: {:?}", core.timeline()));
        }
        let d = core.execute("timeline.dependents", &json!({ "feature": "Base Block" }))?;
        if d["would_fail"] != json!(["Fillet1"]) {
            return Err(format!("dependents {d}"));
        }
        core.execute("timeline.roll_to", &json!({ "feature": "Base Block" }))?;
        let rolled: Vec<bool> = features(&core).iter().map(|f| f["rolled_back"] == true).collect();
        core.execute("timeline.roll_to", &json!({ "position": "end" }))?;
        let back: Vec<bool> = features(&core).iter().map(|f| f["rolled_back"] == true).collect();
        if rolled == [false, true] && back == [false, false] { Ok(()) } else { Err(format!("rolled {rolled:?}, back {back:?}")) }
    }

    /// A 3D sketch as the app draws it: started with 3D on, a 3D line through three points
    /// off any plane, a 3D spline after it; the sketch the app reads says it is 3D and gives
    /// each drawn 3D curve with its points in the world, so the viewport can draw them.
    #[test]
    fn a_3d_sketch_reads_back_its_curves() -> Result<(), String> {
        let mut core = Core::default();
        core.execute("sketch.create3d", &json!({}))?;
        core.execute("sketch.line3d", &json!({ "points": [[0.0, 0.0, 0.0], [10.0, 0.0, 5.0], [10.0, 10.0, 20.0]] }))?;
        core.execute("sketch.spline3d", &json!({ "points": [[10.0, 10.0, 20.0], [0.0, 20.0, 30.0], [-10.0, 10.0, 40.0]] }))?;
        let sk = core.sketch();
        let wires = sk["wires"].as_array().cloned().unwrap_or_default();
        let ends = |w: &Value| -> Option<([f64; 3], [f64; 3])> {
            let pts: Vec<[f64; 3]> = w["points"].as_array()?.iter().filter_map(|p| Some([p[0].as_f64()?, p[1].as_f64()?, p[2].as_f64()?])).collect();
            Some((*pts.first()?, *pts.last()?))
        };
        let got: Vec<_> = wires.iter().filter_map(ends).collect();
        let near = |a: [f64; 3], b: [f64; 3]| (0..3).all(|k| (a[k] - b[k]).abs() < 1e-6);
        let ok = sk["three_d"] == true
            && got.len() == 3
            && near(got[0].0, [0.0, 0.0, 0.0])
            && near(got[1].1, [10.0, 10.0, 20.0])
            && near(got[2].1, [-10.0, 10.0, 40.0])
            && wires.iter().all(|w| w["id"].as_str().is_some_and(|s| !s.is_empty()));
        if ok { Ok(()) } else { Err(format!("3D sketch read back as {sk}")) }
    }

    /// A small arm in URDF: a 0.2 m base block, a link on a revolute joint 0.1 m above it
    /// turning about Y (limits ±90°) whose visual is a cylinder lifted 0.15 m in its frame, and a
    /// gripper box on a prismatic joint along X at the top of that link (0 to 0.05 m).
    pub(crate) const TEST_ARM_URDF: &str = r#"<?xml version="1.0"?>
<robot name="test_arm">
  <link name="base">
    <visual><geometry><box size="0.2 0.2 0.1"/></geometry><origin xyz="0 0 0.05" rpy="0 0 0"/></visual>
  </link>
  <link name="upper">
    <visual><origin xyz="0 0 0.15" rpy="0 0 0"/><geometry><cylinder radius="0.02" length="0.3"/></geometry></visual>
  </link>
  <link name="gripper">
    <visual><origin xyz="0 0 0"/><geometry><box size="0.04 0.04 0.04"/></geometry></visual>
  </link>
  <joint name="shoulder" type="revolute">
    <parent link="base"/><child link="upper"/>
    <origin xyz="0 0 0.1" rpy="0 0 0"/><axis xyz="0 1 0"/>
    <limit lower="-1.5707963" upper="1.5707963" effort="10" velocity="1"/>
  </joint>
  <joint name="slide" type="prismatic">
    <parent link="upper"/><child link="gripper"/>
    <origin xyz="0 0 0.3"/><axis xyz="1 0 0"/>
    <limit lower="0" upper="0.05" effort="5" velocity="0.1"/>
  </joint>
</robot>"#;

    /// A URDF's meshes are looked for beside it (and a folder up, as ROS packages lay them
    /// out), never wherever its text points: not by `..` out of there, not at an absolute path,
    /// and only mesh files. An oversized URDF is refused before it is read.
    #[test]
    fn a_urdf_reads_only_meshes_beside_it() -> Result<(), String> {
        let root = std::env::temp_dir().join(format!("trigon-urdf-paths-{}", std::process::id()));
        let dir = root.join("pkg").join("urdf");
        std::fs::create_dir_all(dir.join("meshes")).map_err(|e| e.to_string())?;
        std::fs::write(dir.join("meshes").join("arm.stl"), "solid a\nendsolid a\n").map_err(|e| e.to_string())?;
        std::fs::write(root.join("secret.stl"), "solid s\nendsolid s\n").map_err(|e| e.to_string())?;
        std::fs::write(dir.join("notes.txt"), "not a mesh").map_err(|e| e.to_string())?;
        let found = |f: &str| Core::urdf_mesh(&dir, f).is_some();
        let outside = root.join("secret.stl").display().to_string();
        let cases = [
            ("package://pkg/urdf/meshes/arm.stl", true),
            ("meshes/arm.stl", true),
            ("../../secret.stl", false),
            (outside.as_str(), false),
            ("notes.txt", false),
        ];
        let wrong: Vec<_> = cases.iter().filter(|(f, want)| found(f) != *want).map(|(f, _)| f.to_string()).collect();
        let big = root.join("big.urdf");
        std::fs::write(&big, vec![b' '; 17 * 1024 * 1024]).map_err(|e| e.to_string())?;
        let refused = Core::default().execute("trigon.import_urdf", &json!({ "path": big.to_string_lossy() }));
        std::fs::remove_dir_all(&root).ok();
        if !wrong.is_empty() {
            return Err(format!("looked up wrongly: {wrong:?}"));
        }
        match refused {
            Err(e) if e.contains("too big") => Ok(()),
            other => Err(format!("a 17 MB URDF: {other:?}")),
        }
    }

    /// A URDF robot comes in as one undo step: one undo takes the whole robot away.
    #[test]
    fn a_urdf_import_is_one_step() -> Result<(), String> {
        let dir = std::env::temp_dir().join(format!("trigon-urdf-step-{}", std::process::id()));
        std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        let path = dir.join("arm.urdf");
        std::fs::write(&path, TEST_ARM_URDF).map_err(|e| e.to_string())?;
        let mut core = Core::default();
        let undo = undo_tops(&core);
        let imported = core.execute("trigon.import_urdf", &json!({ "path": path.to_string_lossy() }));
        std::fs::remove_dir_all(&dir).ok();
        imported?;
        core.execute("edit.undo", &json!({}))?;
        let n = core.bodies()["bodies"].as_array().map_or(0, Vec::len);
        if n == 0 && undo_tops(&core) == undo { Ok(()) } else { Err(format!("one undo left {n} bodies, undo {} steps", core.session.undo.len())) }
    }

    /// A failed import leaves nothing: no bodies, the same undo, and redo kept.
    #[test]
    fn a_failed_urdf_import_leaves_nothing() -> Result<(), String> {
        let dir = std::env::temp_dir().join(format!("trigon-urdf-fail-{}", std::process::id()));
        std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        let bad = dir.join("bad.urdf");
        let broken = r#"<robot name="broken">
  <link name="base"><visual><geometry><box size="0.1 0.1 0.1"/></geometry></visual></link>
  <link name="tool"><visual><geometry><mesh filename="tool.stl"/></geometry></visual></link>
  <joint name="j" type="fixed"><parent link="base"/><child link="tool"/></joint>
</robot>"#;
        std::fs::write(&bad, broken).map_err(|e| e.to_string())?;
        std::fs::write(dir.join("tool.stl"), "this is not a mesh").map_err(|e| e.to_string())?;
        let mut core = Core::default();
        core.execute("solid.box", &json!({ "length": 5, "width": 5, "height": 5, "operation": "new", "body_name": "Spare" }))?;
        core.execute("edit.undo", &json!({}))?;
        let (undo, redo) = (undo_tops(&core), core.session.redo.len());
        let failed = core.execute("trigon.import_urdf", &json!({ "path": bad.to_string_lossy() }));
        std::fs::remove_dir_all(&dir).ok();
        if failed.is_ok() {
            return Err("a URDF with a broken mesh imported".into());
        }
        let left = core.bodies()["bodies"].as_array().map_or(0, Vec::len);
        if left != 0 || undo_tops(&core) != undo || core.session.redo.len() != redo {
            return Err(format!(
                "left {left} bodies, undo {} (was {}), redo {} (was {redo})",
                core.session.undo.len(),
                undo.len(),
                core.session.redo.len()
            ));
        }
        Ok(())
    }

    /// A sketch on a curved face (its tangent plane, then the sketch) is one undo step.
    #[test]
    fn a_sketch_on_a_curved_face_is_one_step() -> Result<(), String> {
        let mut core = Core::default();
        core.execute("solid.cylinder", &json!({ "radius": 10, "height": 30 }))?;
        let before = core.timeline()["features"].as_array().map_or(0, Vec::len);
        core.execute("trigon.sketch_on_face", &json!({ "face": [10.0, 0.0, 15.0] }))?;
        core.execute("edit.undo", &json!({}))?;
        let after = core.timeline()["features"].as_array().map_or(0, Vec::len);
        if after == before { Ok(()) } else { Err(format!("one undo left {after} features (was {before})")) }
    }

    /// A URDF robot imported: a component per link, placed by the joints' frames (metres to
    /// millimetres), the joints as Trigon joints with their limits, the base grounded.
    #[test]
    fn a_urdf_robot_imports() -> Result<(), String> {
        let dir = std::env::temp_dir().join(format!("trigon-urdf-{}", std::process::id()));
        std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        let path = dir.join("arm.urdf");
        std::fs::write(&path, TEST_ARM_URDF).map_err(|e| e.to_string())?;
        let mut core = Core::default();
        let r = core.execute("trigon.import_urdf", &json!({ "path": path.to_string_lossy() }));
        std::fs::remove_dir_all(&dir).ok();
        let r = r?;
        if r["links"] != 3 || r["joints"] != 2 {
            return Err(format!("imported {r}"));
        }
        // Placed: the base 0..100 mm up, the arm's cylinder 100..400, the gripper about 400.
        let scene = core.scene();
        if (scene.min[2] - 0.0).abs() > 1e-3 || (scene.max[2] - 420.0).abs() > 1e-3 {
            return Err(format!("the robot spans z {} to {}", scene.min[2], scene.max[2]));
        }
        let list = core.execute("joint.list", &json!({}))?;
        let joint = |name: &str| list["joints"].as_array().and_then(|j| j.iter().find(|j| j["name"] == name)).cloned().unwrap_or_default();
        let (shoulder, slide) = (joint("shoulder"), joint("slide"));
        if shoulder["type"] != "revolute" || slide["type"] != "slider" {
            return Err(format!("joints {list}"));
        }
        let limits = |j: &Value| -> Vec<f64> { j["values"][0]["limits"].as_array().into_iter().flatten().filter_map(Value::as_f64).collect() };
        let near = |got: Vec<f64>, want: [f64; 2]| got.len() == 2 && (got[0] - want[0]).abs() < 1e-3 && (got[1] - want[1]).abs() < 1e-3;
        if !near(limits(&shoulder), [-90.0, 90.0]) || !near(limits(&slide), [0.0, 50.0]) {
            return Err(format!("limits: shoulder {:?}, slide {:?}", limits(&shoulder), limits(&slide)));
        }
        let components = core.execute("component.list", &json!({}))?;
        let grounded =
            components["components"][0]["children"].as_array().is_some_and(|c| c.iter().any(|o| o["name"] == "base:1" && o["grounded"] == true));
        if grounded { Ok(()) } else { Err(format!("the base is not grounded: {components}")) }
    }

    /// A robot runs as the Robotics workspace runs it: the URDF arm tipped 30° falls under
    /// gravity to its 90° stop (the gripper slides to its 50 mm one); the run comes back as
    /// frames of joint values by name; a frame posed shows it without an undo step, and resting
    /// puts the design back as it was.
    #[test]
    fn a_robot_runs_and_poses() -> Result<(), String> {
        let dir = std::env::temp_dir().join(format!("trigon-robot-run-{}", std::process::id()));
        std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        let path = dir.join("arm.urdf");
        std::fs::write(&path, TEST_ARM_URDF).map_err(|e| e.to_string())?;
        let mut core = Core::default();
        let imported = core.execute("trigon.import_urdf", &json!({ "path": path.to_string_lossy() }));
        std::fs::remove_dir_all(&dir).ok();
        imported?;
        core.execute("joint.drive", &json!({ "joint": "shoulder", "value": 30.0 }))?;
        let undo = core.session.undo.len();
        let run = core.execute("trigon.robot_run", &json!({ "duration": 1.0, "frames": 20 }))?;
        let frames = run["frames"].as_array().cloned().unwrap_or_default();
        let shoulder = |f: &Value| f["values"]["shoulder"].as_f64().unwrap_or(f64::NAN);
        if frames.len() != 21 || (shoulder(&frames[0]) - 30.0).abs() > 1e-6 || (shoulder(&frames[20]) - 90.0).abs() > 1e-3 {
            return Err(format!(
                "{} frames, shoulder {} to {}",
                frames.len(),
                shoulder(&frames[0]),
                shoulder(&frames[frames.len().saturating_sub(1)])
            ));
        }
        if !frames.windows(2).all(|w| shoulder(&w[1]) >= shoulder(&w[0]) - 1e-6) {
            return Err("the arm rises again while it falls".into());
        }
        let mid = frames[3]["values"].clone();
        core.execute("trigon.robot_pose", &json!({ "values": mid }))?;
        let posed = joint_value(&mut core, "shoulder")?;
        if (posed - mid["shoulder"].as_f64().unwrap_or(f64::NAN)).abs() > 1e-3 || core.session.undo.len() != undo {
            return Err(format!("posed at {posed}, undo {} (was {undo})", core.session.undo.len()));
        }
        core.execute("trigon.motion_rest", &json!({}))?;
        let rested = joint_value(&mut core, "shoulder")?;
        if (rested - 30.0).abs() > 1e-6 { Err(format!("rested at {rested}")) } else { Ok(()) }
    }

    /// A robot goes out and back in: the URDF arm imported, exported as URDF (with its meshes
    /// beside it) and imported again has the same links and joints, and the same height.
    #[test]
    fn a_robot_round_trips_through_urdf() -> Result<(), String> {
        let dir = std::env::temp_dir().join(format!("trigon-urdf-trip-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("out")).map_err(|e| e.to_string())?;
        let path = dir.join("arm.urdf");
        std::fs::write(&path, TEST_ARM_URDF).map_err(|e| e.to_string())?;
        let result = (|| -> Result<(), String> {
            let mut first = Core::default();
            first.execute("trigon.import_urdf", &json!({ "path": path.to_string_lossy() }))?;
            let out = dir.join("out").join("arm.urdf");
            first.execute("file.export_urdf", &json!({ "path": out.to_string_lossy() }))?;
            let mut again = Core::default();
            let r = again.execute("trigon.import_urdf", &json!({ "path": out.to_string_lossy() }))?;
            let (h0, h1) = (first.scene().max[2] - first.scene().min[2], again.scene().max[2] - again.scene().min[2]);
            // The export may add a root link fixed to the world; the moving joints come back.
            let list = again.execute("joint.list", &json!({}))?;
            let kind = |name: &str| list["joints"].as_array().and_then(|j| j.iter().find(|j| j["name"] == name)).map(|j| j["type"].clone());
            if kind("shoulder") != Some(json!("revolute")) || kind("slide") != Some(json!("slider")) || (h0 - h1).abs() > 0.5 {
                return Err(format!("back in: {r}; height {h0} then {h1}; {list}"));
            }
            Ok(())
        })();
        std::fs::remove_dir_all(&dir).ok();
        result
    }

    /// A grounded base with two arms, each on a revolute joint (A, B) to the base's top.
    fn two_hinges() -> Result<Core, String> {
        let mut core = Core::default();
        core.execute("solid.box", &json!({ "length": 60, "width": 40, "height": 10, "operation": "new", "body_name": "Base" }))?;
        core.execute("solid.box", &json!({ "length": 20, "width": 4, "height": 4, "operation": "new", "body_name": "ArmA" }))?;
        core.execute("solid.box", &json!({ "length": 20, "width": 4, "height": 4, "operation": "new", "body_name": "ArmB" }))?;
        core.execute("component.from_bodies", &json!({ "bodies": ["Base", "ArmA", "ArmB"] }))?;
        core.execute("occurrence.ground", &json!({ "occurrence": "Base:1", "grounded": true }))?;
        for (name, arm, x) in [("A", "ArmA:1", 15.0), ("B", "ArmB:1", 45.0)] {
            core.execute(
                "joint.create",
                &json!({ "type": "revolute", "name": name,
                "a": { "occurrence": "Base:1", "face": [x, 20.0, 10.0] }, "b": { "occurrence": arm, "face": [10.0, 2.0, 0.0] } }),
            )?;
        }
        Ok(core)
    }

    /// A joint's first value, as `joint.list` gives it.
    fn joint_value(core: &mut Core, joint: &str) -> Result<f64, String> {
        let list = core.execute("joint.list", &json!({}))?;
        list["joints"]
            .as_array()
            .and_then(|j| j.iter().find(|j| j["name"] == joint))
            .and_then(|j| j["values"][0]["value"].as_f64())
            .ok_or_else(|| format!("no value for {joint}: {list}"))
    }

    /// The joint extras as the app sends them: limits clamp a drive; a gear turns B half as
    /// far as A, the other way; a motion link drives B at a ratio; rigid groups and as-built
    /// joints are made between occurrences where they stand.
    #[test]
    fn the_apps_joint_extras_run() -> Result<(), String> {
        let mut core = two_hinges()?;
        core.execute("joint.limits", &json!({ "joint": "A", "min": -30.0, "max": 30.0 }))?;
        core.execute("joint.drive", &json!({ "joint": "A", "value": 90.0 }))?;
        let a = joint_value(&mut core, "A")?;
        if (a - 30.0).abs() > 1e-6 {
            return Err(format!("the limit lets A turn to {a}"));
        }
        core.execute("joint.gear", &json!({ "a": "A", "b": "B", "ra": 10.0, "rb": 20.0 }))?;
        let b0 = joint_value(&mut core, "B")?;
        core.execute("joint.drive", &json!({ "joint": "A", "value": 10.0 }))?;
        let turned = joint_value(&mut core, "B")? - b0;
        if (turned - 10.0).abs() > 1e-3 {
            return Err(format!("A back 20° turns B {turned}° (want 10)"));
        }

        let mut core = two_hinges()?;
        core.execute("joint.motion_link", &json!({ "a": "A", "b": "B", "ratio": 2.0, "offset": 0.0 }))?;
        core.execute("joint.drive", &json!({ "joint": "A", "value": 15.0 }))?;
        let b = joint_value(&mut core, "B")?;
        if (b - 30.0).abs() > 1e-3 {
            return Err(format!("a 2:1 link turns B to {b} for A at 15"));
        }

        let mut core = two_hinges()?;
        core.execute("joint.rigid_group", &json!({ "occurrences": ["ArmA:1", "ArmB:1"] }))?;
        let mut core2 = Core::default();
        core2.execute("solid.box", &json!({ "length": 40, "width": 40, "height": 10, "operation": "new", "body_name": "Base" }))?;
        core2.execute("solid.box", &json!({ "length": 20, "width": 4, "height": 4, "operation": "new", "body_name": "Arm" }))?;
        core2.execute("component.from_bodies", &json!({ "bodies": ["Base", "Arm"] }))?;
        let before = core2.scene().max;
        core2.execute("joint.as_built", &json!({ "type": "rigid", "a": "Base:1", "b": "Arm:1" }))?;
        let joints = core2.execute("joint.list", &json!({}))?["joints"].as_array().map_or(0, Vec::len);
        if joints != 1 || core2.scene().max != before {
            return Err(format!("as-built: {joints} joints, moved: {:?} → {:?}", before, core2.scene().max));
        }
        Ok(())
    }

    /// A motion study played for the Animation workspace: each pose sets the joints to the
    /// study's values at a step and leaves no undo step; rest puts the design back as it was
    /// before the first pose, its undo and redo too.
    #[test]
    fn a_motion_study_poses_and_rests() -> Result<(), String> {
        let mut core = two_hinges()?;
        core.execute("motion.study", &json!({ "name": "Swing", "steps": 10, "keys": [{ "joint": "A", "points": [[0, 0.0], [10, 90.0]] }] }))?;
        // Something to redo, which posing must not lose.
        core.execute("solid.box", &json!({ "length": 5, "width": 5, "height": 5, "operation": "new", "body_name": "Spare" }))?;
        core.execute("edit.undo", &json!({}))?;
        let (undo, redo) = (core.session.undo.len(), core.session.redo.len());
        let start = joint_value(&mut core, "A")?;
        for (step, want) in [(5, 45.0), (10, 90.0)] {
            core.execute("trigon.motion_pose", &json!({ "study": "Swing", "step": step }))?;
            let a = joint_value(&mut core, "A")?;
            if (a - want).abs() > 1e-3 {
                return Err(format!("at step {step} A is {a}, not {want}"));
            }
            if core.session.undo.len() != undo {
                return Err(format!("a pose left an undo step ({} → {})", undo, core.session.undo.len()));
            }
        }
        // Saved while posed, the design is saved at rest.
        let dir = std::env::temp_dir().join(format!("trigon-core-motion-{}", std::process::id()));
        std::fs::create_dir_all(&dir).got()?;
        let file = dir.join("posed.trigon").display().to_string();
        core.save(&file)?;
        let mut reopened = Core::default();
        reopened.open(&file)?;
        let _ = std::fs::remove_dir_all(&dir);
        let saved = joint_value(&mut reopened, "A")?;
        if (saved - start).abs() > 1e-6 || (joint_value(&mut core, "A")? - 90.0).abs() > 1e-3 {
            return Err(format!("saved posed: A {saved} in the file (rest {start}); the pose kept?"));
        }
        let posed = core.revision();
        core.execute("trigon.motion_rest", &json!({}))?;
        let a = joint_value(&mut core, "A")?;
        if (a - start).abs() > 1e-6 || core.revision() == posed {
            return Err(format!("rest leaves A at {a} (was {start}), revision {posed} → {}", core.revision()));
        }
        if (core.session.undo.len(), core.session.redo.len()) != (undo, redo) {
            return Err(format!("undo/redo {undo}/{redo} → {}/{}", core.session.undo.len(), core.session.redo.len()));
        }
        // Resting when nothing is posed changes nothing.
        let r = core.revision();
        core.execute("trigon.motion_rest", &json!({}))?;
        if core.revision() != r { Err("an idle rest refreshed the design".into()) } else { Ok(()) }
    }

    /// The pull handle dragged back through the profile asks for a negative distance: the
    /// extrusion goes the other way, below the sketch. A distance of 0 is refused.
    #[test]
    fn an_extrude_dragged_through_goes_the_other_way() -> Result<(), String> {
        let mut core = Core::default();
        core.execute("sketch.create", &json!({ "plane": "XY" }))?;
        core.execute("sketch.rectangle.center", &json!({ "center": [0.0, 0.0], "corner": [10.0, 5.0] }))?;
        let name = core.sketch()["name"].as_str().unwrap_or("Sketch1").to_owned();
        core.execute("sketch.finish", &json!({}))?;
        if core.execute("solid.extrude", &json!({ "sketch": name, "distance": 0 })).is_ok() {
            return Err("a zero extrude was made".into());
        }
        core.execute("solid.extrude", &json!({ "sketch": name, "distance": -10 }))?;
        let scene = core.scene();
        if (scene.min[2] + 10.0).abs() < 1e-6 && scene.max[2].abs() < 1e-6 { Ok(()) } else { Err(format!("{:?}..{:?}", scene.min, scene.max)) }
    }

    /// A picture is decoded once, not at every refresh of the scene: asked again, and after a
    /// change elsewhere in the design, the same pixels come back without decoding.
    #[test]
    fn a_picture_is_decoded_once() -> Result<(), String> {
        let dir = std::env::temp_dir().join(format!("trigon-decode-once-{}", std::process::id()));
        std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        let path = dir.join("logo.png");
        image::RgbaImage::from_fn(8, 4, |x, _| image::Rgba([if x < 4 { 255 } else { 0 }, 0, 0, 255])).save(&path).map_err(|e| e.to_string())?;
        let mut core = Core::default();
        core.execute("solid.box", &json!({ "length": 40, "width": 40, "height": 10, "operation": "new" }))?;
        let placed = core.execute("canvas.decal", &json!({ "path": path.to_string_lossy(), "face": [20.0, 20.0, 10.0], "width": 60.0 }));
        std::fs::remove_dir_all(&dir).ok();
        placed?;
        let first = core.images();
        core.execute("parameters.add", &json!({ "name": "elsewhere", "expression": "1 mm" }))?;
        let again = core.images();
        let decodes = core.pictures.lock().map_err(|e| e.to_string())?.decodes;
        if first.len() != 1 || again.len() != 1 || first[0].rgba != again[0].rgba {
            return Err(format!("{} then {} pictures", first.len(), again.len()));
        }
        if decodes == 1 { Ok(()) } else { Err(format!("decoded {decodes} times")) }
    }

    /// The viewport's studio gets the same lighting the path tracer uses: each preset's map,
    /// linear RGBA from the top (sky) row down, finite and not negative; a studio's sky
    /// brighter than its floor; an unknown preset none.
    #[test]
    fn the_viewport_gets_each_lighting_environment() -> Result<(), String> {
        for name in trigon_render::env::Environment::PRESETS {
            let (w, h, rgba) = environment_map(name).ok_or(format!("no map for {name}"))?;
            if w == 0 || h == 0 || rgba.len() != (w * h) as usize || rgba.iter().flatten().any(|v| !v.is_finite() || *v < 0.0) {
                return Err(format!("{name}: {w}×{h}, {} texels", rgba.len()));
            }
            if rgba.iter().any(|t| t[3] != 1.0) {
                return Err(format!("{name}: alpha is not 1"));
            }
        }
        let (w, h, studio) = environment_map("studio").ok_or("no studio")?;
        let row = |y: u32| (0..w).map(|x| studio[(y * w + x) as usize][1]).sum::<f32>() / w as f32;
        if row(h / 8) <= row(h - 1 - h / 8) {
            return Err(format!("the studio's sky {} is not brighter than its floor {}", row(h / 8), row(h - 1 - h / 8)));
        }
        if environment_map("nowhere").is_some() { Err("a map for an unknown preset".into()) } else { Ok(()) }
    }

    /// The studio's diffuse light is the environment's irradiance, cosine-weighted over the
    /// half of the sky a surface faces, over pi: under an even sky of radiance L that is L in
    /// every direction; under the studio, a face turned up gets more than one turned down.
    #[test]
    fn the_studio_lights_diffuse_surfaces_by_irradiance() -> Result<(), String> {
        let even = trigon_render::env::Environment::constant([0.5, 0.25, 1.0]).map_err(|e| e.to_string())?;
        let (w, h, map) = irradiance_of(&even);
        if w == 0 || h == 0 || map.len() != (w * h) as usize {
            return Err(format!("{w}×{h}, {} texels", map.len()));
        }
        for t in &map {
            if (t[0] - 0.5).abs() > 0.02 || (t[1] - 0.25).abs() > 0.01 || (t[2] - 1.0).abs() > 0.04 || t[3] != 1.0 {
                return Err(format!("under an even sky: {t:?}"));
            }
        }
        let (w, h, studio) = environment_map("studio").map(|_| irradiance_of(&trigon_render::env::Environment::studio())).ok_or("no studio")?;
        let (up, down) = (studio[(w / 2) as usize][1], studio[((h - 1) * w + w / 2) as usize][1]);
        if up > down { Ok(()) } else { Err(format!("facing up {up}, facing down {down}")) }
    }

    /// Materials come grouped (each with its category) and can be put on in any colour: the
    /// library's material with that colour, its own material in the document, so two colours
    /// of one paint stay two; a colour out of range is refused.
    #[test]
    fn a_material_goes_on_in_any_colour() -> Result<(), String> {
        let mut core = Core::default();
        core.execute("solid.box", &json!({ "length": 10, "width": 10, "height": 10, "operation": "new", "body_name": "A" }))?;
        core.execute("solid.box", &json!({ "length": 5, "width": 5, "height": 5, "operation": "new", "body_name": "B" }))?;
        let looks = core.looks();
        let library = looks["materials"].as_array().ok_or("no materials")?;
        if library.len() < 60 || library.iter().any(|m| m["category"].as_str().is_none_or(|c| c == "other")) {
            return Err(format!("{} library materials, some without a category", library.len()));
        }
        core.set_look(&json!({ "assign": { "body": "A", "material": "paint-red-car", "color": [0.1, 0.5, 0.2] } }))?;
        core.set_look(&json!({ "assign": { "body": "B", "material": "paint-red-car", "color": [0.9, 0.9, 0.1] } }))?;
        let color = |core: &Core, body: &str| core.scene().bodies.iter().find(|b| b.name == body).map(|b| b.color);
        if color(&core, "A") != Some([0.1, 0.5, 0.2]) || color(&core, "B") != Some([0.9, 0.9, 0.1]) {
            return Err(format!("A {:?}, B {:?}", color(&core, "A"), color(&core, "B")));
        }
        if core.set_look(&json!({ "assign": { "body": "A", "material": "paint-red-car", "color": [2.0, 0.0, 0.0] } })).is_ok() {
            return Err("a colour of 2 was taken".into());
        }
        Ok(())
    }

    /// A dialog's result previewed before OK: the command's effect shown with no undo step,
    /// each new preview in place of the last; rest takes it away; the command run for real
    /// after a preview is one undo step on the design as it was; a preview that fails leaves
    /// the design as it was.
    #[test]
    fn a_dialog_previews_its_result() -> Result<(), String> {
        let mut core = Core::default();
        core.execute("solid.box", &json!({ "length": 20, "width": 20, "height": 10, "operation": "new", "body_name": "Base" }))?;
        let (undo, height) = (undo_tops(&core), |core: &Core| core.scene().max[2]);
        for h in [30.0, 50.0] {
            core.execute(
                "trigon.preview",
                &json!({ "command": "solid.box", "params": { "length": 5, "width": 5, "height": h, "operation": "new" } }),
            )?;
            if (height(&core) - h).abs() > 1e-6 || undo_tops(&core) != undo || core.scene().bodies.len() != 2 {
                return Err(format!(
                    "previewing {h}: top {}, {} bodies, undo {} steps",
                    height(&core),
                    core.scene().bodies.len(),
                    core.session.undo.len()
                ));
            }
        }
        core.execute("trigon.motion_rest", &json!({}))?;
        if (height(&core) - 10.0).abs() > 1e-6 || core.scene().bodies.len() != 1 {
            return Err(format!("after rest: top {}, {} bodies", height(&core), core.scene().bodies.len()));
        }
        if core.execute("trigon.preview", &json!({ "command": "solid.fillet", "params": { "edges": [[999.0, 0.0, 0.0]], "radius": 1 } })).is_ok() {
            return Err("a preview of a fillet on no edge worked".into());
        }
        if core.scene().bodies.len() != 1 || undo_tops(&core) != undo {
            return Err("a failed preview changed the design".into());
        }
        core.execute("trigon.preview", &json!({ "command": "solid.box", "params": { "length": 5, "width": 5, "height": 40, "operation": "new" } }))?;
        core.execute("solid.box", &json!({ "length": 5, "width": 5, "height": 40, "operation": "new" }))?;
        core.execute("edit.undo", &json!({}))?;
        if core.scene().bodies.len() == 1 && undo_tops(&core) == undo {
            Ok(())
        } else {
            Err("the command after a preview was not one undo step".into())
        }
    }

    /// History says what each undo and redo step is, latest first, so the app can list them.
    #[test]
    fn history_names_its_steps() -> Result<(), String> {
        let mut core = Core::default();
        core.execute("solid.box", &json!({ "length": 10, "width": 10, "height": 10, "operation": "new" }))?;
        core.execute("solid.cylinder", &json!({ "radius": 3, "height": 20 }))?;
        let h = core.execute("trigon.history", &json!({}))?;
        let undo: Vec<String> = h["undo_labels"].as_array().into_iter().flatten().filter_map(|l| l.as_str().map(str::to_owned)).collect();
        if undo.len() != 2 || undo.iter().any(String::is_empty) {
            return Err(format!("undo labels {undo:?} in {h}"));
        }
        core.execute("edit.undo", &json!({}))?;
        let h = core.execute("trigon.history", &json!({}))?;
        let redo = h["redo_labels"].as_array().map_or(0, Vec::len);
        if redo == 1 && h["undo_labels"].as_array().map_or(0, Vec::len) == 1 { Ok(()) } else { Err(format!("after undo: {h}")) }
    }

    /// The construction geometry the app offers, by taps on faces and edges as it sends them:
    /// each adds a feature to the timeline.
    #[test]
    fn construction_from_taps() -> Result<(), String> {
        let mut core = Core::default();
        core.execute("solid.box", &json!({ "length": 20, "width": 20, "height": 10, "operation": "new", "body_name": "B" }))?;
        core.execute("solid.cylinder", &json!({ "radius": 4, "height": 10, "base": [40, 0, 0], "operation": "new" }))?;
        let count = |core: &Core| core.timeline()["features"].as_array().map_or(0, Vec::len);
        let cases = [
            ("construct.plane.two_edges", json!({ "a": { "edge": [10.0, 0.0, 10.0] }, "b": { "edge": [10.0, 20.0, 10.0] } })),
            ("construct.plane.tangent", json!({ "face": { "face": [44.0, 0.0, 5.0] }, "at": [44.0, 0.0, 5.0] })),
            ("construct.axis.through_cylinder", json!({ "face": { "face": [44.0, 0.0, 5.0] } })),
            ("construct.axis.edge", json!({ "edge": { "edge": [10.0, 0.0, 0.0] } })),
            ("construct.axis.two_planes", json!({ "a": { "face": [10.0, 10.0, 10.0] }, "b": { "face": [10.0, 0.0, 5.0] } })),
            ("construct.point.center", json!({ "of": { "edge": [44.0, 0.0, 10.0] } })),
            ("construct.point.two_edges", json!({ "a": { "edge": [10.0, 0.0, 10.0] }, "b": { "edge": [0.0, 10.0, 10.0] } })),
        ];
        for (command, params) in cases {
            let before = count(&core);
            core.execute(command, &params).map_err(|e| format!("{command}: {e}"))?;
            if count(&core) != before + 1 {
                return Err(format!("{command} added no feature"));
            }
        }
        Ok(())
    }

    /// The construction geometry, to draw: each plane, axis and point by name with where it is.
    #[test]
    fn construction_comes_back_to_draw() -> Result<(), String> {
        let mut core = Core::default();
        core.execute("solid.cylinder", &json!({ "radius": 4, "height": 10, "operation": "new" }))?;
        core.execute("construct.plane.offset", &json!({ "base": "XY", "offset": 7 }))?;
        core.execute("construct.axis.through_cylinder", &json!({ "face": { "face": [4.0, 0.0, 5.0] } }))?;
        core.execute("construct.point.center", &json!({ "of": { "edge": [4.0, 0.0, 10.0] } }))?;
        let list = core.execute("trigon.construction", &json!({}))?;
        let items = list.as_array().ok_or(format!("{list}"))?;
        let kind = |k: &str| items.iter().find(|i| i["kind"] == k).cloned().ok_or(format!("no {k} in {list}"));
        let (plane, axis, point) = (kind("plane")?, kind("axis")?, kind("point")?);
        let z = |v: &Value| v[2].as_f64().unwrap_or(f64::NAN);
        if (z(&plane["origin"]) - 7.0).abs() > 1e-6 {
            return Err(format!("the plane is not 7 up: {plane}"));
        }
        if (z(&axis["dir"]).abs() - 1.0).abs() > 1e-6 {
            return Err(format!("the axis is not upright: {axis}"));
        }
        if (z(&point["at"]) - 10.0).abs() > 1e-6 { Err(format!("the centre is not on top: {point}")) } else { Ok(()) }
    }

    /// The Browser's eye on construction geometry: an item hidden by name, or by its folder,
    /// comes back not visible (the app does not draw it); shown again, it is.
    #[test]
    fn hidden_construction_comes_back_not_visible() -> Result<(), String> {
        let mut core = Core::default();
        let r = core.execute("construct.plane.offset", &json!({ "base": "XY", "offset": 5 }))?;
        let name = r["name"].as_str().ok_or(format!("unnamed: {r}"))?.to_string();
        let visible = |core: &mut Core| -> Result<bool, String> {
            let list = core.execute("trigon.construction", &json!({}))?;
            list.as_array()
                .and_then(|a| a.iter().find(|i| i["name"] == name.as_str()))
                .and_then(|i| i["visible"].as_bool())
                .ok_or(format!("no visible flag: {list}"))
        };
        if !visible(&mut core)? {
            return Err("a new plane is hidden".into());
        }
        core.execute("browser.visibility", &json!({ "visible": false, "items": [name] }))?;
        if visible(&mut core)? {
            return Err("hidden by its eye, it still shows".into());
        }
        core.execute("browser.visibility", &json!({ "visible": true, "items": [name] }))?;
        core.execute("browser.visibility", &json!({ "visible": false, "folder": "construction" }))?;
        if visible(&mut core)? {
            return Err("hidden by its folder, it still shows".into());
        }
        core.execute("browser.visibility", &json!({ "visible": true, "folder": "construction" }))?;
        if visible(&mut core)? { Ok(()) } else { Err("shown again, it stays hidden".into()) }
    }

    /// A construction axis by name turns a Revolve and a circular Pattern.
    #[test]
    fn construction_axis_by_name_turns_revolve_and_pattern() -> Result<(), String> {
        let mut core = Core::default();
        // An upright axis at x = 100, where an offset plane meets XZ.
        let at = core.execute("construct.plane.offset", &json!({ "base": "YZ", "offset": 100 }))?;
        let at = at["name"].as_str().ok_or(format!("unnamed plane: {at}"))?.to_string();
        core.execute("construct.axis.two_planes", &json!({ "a": at, "b": "XZ" }))?;
        let axis = core
            .execute("trigon.construction", &json!({}))?
            .as_array()
            .and_then(|a| a.iter().find(|i| i["kind"] == "axis").cloned())
            .ok_or("no axis")?;
        if (axis["origin"][0].as_f64().unwrap_or(0.0) - 100.0).abs() > 1e-6 {
            return Err(format!("the axis is not at x = 100: {axis}"));
        }
        let name = axis["name"].as_str().ok_or("unnamed axis")?.to_string();
        let volume = |core: &mut Core, body: &str| -> Result<f64, String> {
            let m = core.execute("inspect.measure", &json!({}))?;
            Ok(m["bodies"].as_array().into_iter().flatten().filter(|b| b["name"] == body).filter_map(|b| b["volume_mm3"].as_f64()).sum())
        };
        let r = core.execute("sketch.create", &json!({ "plane": "XZ" }))?;
        let sketch = r["name"].as_str().ok_or("no sketch")?.to_string();
        core.execute("sketch.rectangle.two_point", &json!({ "p0": [110.0, 0.0], "p1": [120.0, 10.0] }))?;
        core.execute("sketch.finish", &json!({}))?;
        core.execute("solid.revolve", &json!({ "sketch": sketch, "axis": name, "operation": "new", "body_name": "Ring" }))
            .map_err(|e| format!("revolve about {name}: {e}"))?;
        // Radii 10 to 20 about the axis, 10 tall: pi (400 - 100) 10.
        let ring = volume(&mut core, "Ring")?;
        let want = std::f64::consts::PI * 300.0 * 10.0;
        if (ring - want).abs() > want * 0.02 {
            return Err(format!("the ring is {ring:.0} mm3, not {want:.0}: not turned about {name}"));
        }
        core.execute("solid.box", &json!({ "length": 2, "width": 2, "height": 2, "corner": [130, 0, 30], "operation": "new", "body_name": "Tab" }))?;
        let before = core.execute("inspect.measure", &json!({}))?["bodies"].as_array().map_or(0, Vec::len);
        core.execute("solid.pattern.circular", &json!({ "bodies": ["Tab"], "axis": name, "count": 4, "angle": "360 deg" }))
            .map_err(|e| format!("pattern about {name}: {e}"))?;
        let m = core.execute("inspect.measure", &json!({}))?;
        let after = m["bodies"].as_array().map_or(0, Vec::len);
        if after != before + 3 {
            return Err(format!("the pattern made {} bodies, not 3: {m}", after - before));
        }
        Ok(())
    }

    /// The units a design is shown in (mm, cm, m or in) are Trigon's, saved in the `.trigon`
    /// file: mm when never set, refused when unknown, and the design itself stays in mm (a
    /// box 10 long is 10 mm whatever is shown).
    #[test]
    fn display_units_are_saved_and_the_design_stays_in_mm() -> Result<(), String> {
        let mut core = Core::default();
        if core.execute("trigon.units", &json!({}))?["units"] != json!("mm") {
            return Err("a new design is not shown in mm".into());
        }
        if core.execute("trigon.units", &json!({ "units": "furlong" })).is_ok() {
            return Err("an unknown unit was taken".into());
        }
        core.execute("trigon.units", &json!({ "units": "in" }))?;
        core.execute("solid.box", &json!({ "length": 10, "width": 10, "height": 10, "operation": "new" }))?;
        let volume = |core: &mut Core| -> Result<f64, String> {
            let m = core.execute("inspect.measure", &json!({}))?;
            m["bodies"][0]["volume_mm3"].as_f64().ok_or(format!("no volume: {m}"))
        };
        if (volume(&mut core)? - 1000.0).abs() > 1e-6 {
            return Err("with inches shown, a box 10 long is not 10 mm".into());
        }
        let dir = std::env::temp_dir().join(format!("trigon-core-units-{}", std::process::id()));
        std::fs::create_dir_all(&dir).got()?;
        let path = dir.join("u.trigon").display().to_string();
        core.save(&path)?;
        let mut again = Core::default();
        again.open(&path)?;
        let _ = std::fs::remove_dir_all(&dir);
        if again.execute("trigon.units", &json!({}))?["units"] != json!("in") {
            return Err("the units were not saved".into());
        }
        if (volume(&mut again)? - 1000.0).abs() > 1e-6 { Err("the box changed size on opening".into()) } else { Ok(()) }
    }

    /// Fills undo to the engine's limit with cheap steps (a parameter each).
    fn fill_undo(core: &mut Core) -> Result<(), String> {
        for i in 0..210 {
            core.execute("parameters.add", &json!({ "name": format!("fill{i}"), "expression": "1 mm" }))?;
        }
        Ok(())
    }

    fn undo_tops(core: &Core) -> Vec<usize> {
        core.session.undo.iter().map(|u| std::sync::Arc::as_ptr(&u.doc) as *const () as usize).collect()
    }

    /// Posing with undo full keeps every step: the engine drops its oldest step when a joint
    /// drive pushes one past the limit, and rest must bring the whole list back.
    #[test]
    fn a_pose_at_the_undo_limit_keeps_every_step() -> Result<(), String> {
        let mut core = two_hinges()?;
        core.execute("motion.study", &json!({ "name": "Swing", "steps": 10, "keys": [{ "joint": "A", "points": [[0, 0.0], [10, 90.0]] }] }))?;
        fill_undo(&mut core)?;
        let before = undo_tops(&core);
        for step in [3, 6, 9] {
            core.execute("trigon.motion_pose", &json!({ "study": "Swing", "step": step }))?;
        }
        core.execute("trigon.motion_rest", &json!({}))?;
        if undo_tops(&core) == before {
            Ok(())
        } else {
            Err(format!("undo had {} steps, now {} (or different ones)", before.len(), core.session.undo.len()))
        }
    }

    /// Deleting a component is one undo step with undo full too.
    #[test]
    fn a_component_delete_is_one_step_at_the_undo_limit() -> Result<(), String> {
        let mut core = Core::default();
        for (name, length) in [("Base", 40), ("Arm", 20)] {
            core.execute("solid.box", &json!({ "length": length, "width": 4, "height": 4, "operation": "new", "body_name": name }))?;
        }
        core.execute("component.from_bodies", &json!({ "bodies": ["Base", "Arm"] }))?;
        fill_undo(&mut core)?;
        let list = core.execute("component.list", &json!({}))?;
        let arm = list["components"][0]["children"]
            .as_array()
            .and_then(|c| c.iter().find(|o| o["name"] == "Arm:1"))
            .and_then(|o| o["component"].as_u64())
            .ok_or("no Arm placement")?;
        core.execute("trigon.delete_component", &json!({ "component": arm }))?;
        core.execute("edit.undo", &json!({}))?;
        let n = core.bodies()["bodies"].as_array().map_or(0, Vec::len);
        let placed = core.execute("component.list", &json!({}))?.to_string().contains("Arm:1");
        if n == 2 && placed { Ok(()) } else { Err(format!("one undo brought back {n} bodies, Arm:1 placed: {placed}")) }
    }

    /// An edit made while posed is kept: the design rests first, the edit lands on the rested
    /// design, and undo takes it back. Undo while posed undoes the last real step.
    #[test]
    fn an_edit_while_posed_is_kept() -> Result<(), String> {
        let mut core = two_hinges()?;
        core.execute("motion.study", &json!({ "name": "Swing", "steps": 10, "keys": [{ "joint": "A", "points": [[0, 0.0], [10, 90.0]] }] }))?;
        let start = joint_value(&mut core, "A")?;
        core.execute("trigon.motion_pose", &json!({ "study": "Swing", "step": 5 }))?;
        core.execute("parameters.add", &json!({ "name": "kept", "expression": "3 mm" }))?;
        core.execute("trigon.motion_rest", &json!({}))?;
        let has = |core: &mut Core| core.execute("parameters.list", &json!({})).map(|l| l.to_string().contains("\"kept\""));
        if !has(&mut core)? {
            return Err("the edit made while posed is gone after rest".into());
        }
        let a = joint_value(&mut core, "A")?;
        if (a - start).abs() > 1e-6 {
            return Err(format!("A at {a}, not back at {start}"));
        }
        core.execute("trigon.motion_pose", &json!({ "study": "Swing", "step": 5 }))?;
        core.execute("edit.undo", &json!({}))?;
        core.execute("trigon.motion_rest", &json!({}))?;
        if has(&mut core)? { Err("undo while posed did not take back the parameter".into()) } else { Ok(()) }
    }

    /// Explode as the app sends it: the parts pushed apart and shown so (one undo step, for
    /// the view the design keeps), then assembled again (none); the history says how deep undo
    /// goes, so the app adds an undo step only for a command that made one.
    #[test]
    fn the_apps_explode_runs() -> Result<(), String> {
        let mut core = two_hinges()?;
        let depth = |core: &mut Core| -> Result<u64, String> {
            core.execute("trigon.history", &json!({}))?["steps"].as_u64().ok_or_else(|| "no step count".to_string())
        };
        let (before, size) = (depth(&mut core)?, core.scene().max);
        core.execute("trigon.explode", &json!({ "scale": 1.0 }))?;
        let exploded = core.scene().max;
        if exploded == size || depth(&mut core)? != before + 1 {
            return Err(format!("explode: {size:?} → {exploded:?}, undo {before} → {}", depth(&mut core)?));
        }
        core.execute("explode.show", &json!({ "view": "none" }))?;
        if core.scene().max != size || depth(&mut core)? != before + 1 {
            return Err(format!("assembled again: {:?} (was {size:?}), undo {}", core.scene().max, depth(&mut core)?));
        }
        // Past the engine's 200 undo steps each change still counts; a read counts none.
        let mut core = Core::default();
        for i in 0..205 {
            core.execute("parameters.change", &json!({ "name": "w", "expression": format!("{} mm", i + 1) }))?;
        }
        core.execute("joint.list", &json!({}))?;
        let steps = depth(&mut core)?;
        if steps != 205 { Err(format!("{steps} steps counted for 205 changes and a read")) } else { Ok(()) }
    }

    /// A clip's explode, for its frames: with an exploded view made (and the design shown
    /// assembled), `trigon.clip_pose` with `explode` 0 renders the parts assembled, 1 as in the
    /// view and 0.5 half way; the design itself is not changed.
    #[test]
    fn a_clip_frame_explodes_part_of_the_way() -> Result<(), String> {
        let mut core = two_hinges()?;
        let assembled = core.render_scene()?.bounds;
        core.execute("trigon.explode", &json!({ "scale": 1.0 }))?;
        core.execute("explode.show", &json!({ "view": "none" }))?;
        let span = |b: &solidcraft_engine::geom::Aabb3| (b.max - b.min).length();
        let at = |core: &mut Core, amount: f64| -> Result<f64, String> {
            core.execute("trigon.clip_pose", &json!({ "explode": amount }))?;
            Ok(span(&core.render_scene()?.bounds))
        };
        let (none, half, full) = (at(&mut core, 0.0)?, at(&mut core, 0.5)?, at(&mut core, 1.0)?);
        if (none - span(&assembled)).abs() > 1e-6 || !(none < half && half < full) {
            return Err(format!("explode 0, 0.5, 1 spans {none:.2}, {half:.2}, {full:.2} (assembled {:.2})", span(&assembled)));
        }
        Ok(())
    }

    /// The Plastic tab as the app sends it, on a box shelled open at the top: the rule's wall
    /// and draft, a lip on the rim, a boss on the floor, a rest under it, a snap fit on a wall.
    #[test]
    fn the_apps_plastic_features_run() -> Result<(), String> {
        let mut core = Core::default();
        core.execute("plastic.manage_rules", &json!({ "name": "Trigon", "thickness": "2 mm", "draft": "1 deg", "active": true }))?;
        core.execute("solid.box", &json!({ "length": 40, "width": 30, "height": 20 }))?;
        core.execute("solid.shell", &json!({ "faces": [[20.0, 15.0, 20.0]], "thickness": 2.0 }))?;
        let volume = |core: &mut Core| -> Result<f64, String> {
            core.execute("inspect.measure", &json!({}))?["total"]["volume_mm3"].as_f64().ok_or_else(|| "no volume".to_string())
        };
        let mut last = volume(&mut core)?;
        let steps = [
            ("plastic.lip", json!({ "face": [1.0, 15.0, 20.0], "width": 1.0, "height": 1.5, "type": "lip" })),
            ("plastic.boss", json!({ "position": [20.0, 15.0, 2.0], "diameter": 8.0, "height": 10.0, "hole_diameter": 3.0 })),
            ("plastic.rest", json!({ "position": [20.0, 15.0, 0.0], "width": 10.0, "height": 2.0 })),
            (
                "plastic.snap_fit",
                json!({ "position": [2.0, 15.0, 10.0], "hook": [0.0, 0.0, 1.0], "length": 8.0, "thickness": 1.5,
                                         "width": 5.0, "catch_depth": 1.0, "catch_length": 2.0 }),
            ),
        ];
        for (command, params) in steps {
            core.execute(command, &params).map_err(|e| format!("{command}: {e}"))?;
            let now = volume(&mut core)?;
            if (now - last).abs() < 1e-6 {
                return Err(format!("{command} changed nothing"));
            }
            last = now;
        }
        Ok(())
    }

    /// Convert Mesh as the Mesh tab sends it: a box out as STL, in as a mesh body, then rebuilt
    /// as editable faces (six planes) at its size.
    #[test]
    fn the_apps_mesh_convert_runs() -> Result<(), String> {
        let dir = std::env::temp_dir().join(format!("trigon-mesh-{}", std::process::id()));
        std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        let stl = dir.join("Block.stl");
        let mut core = Core::default();
        core.execute("solid.box", &json!({ "length": 30, "width": 20, "height": 10 }))?;
        core.execute("file.export", &json!({ "path": stl.to_string_lossy() }))?;
        let mut other = Core::default();
        other.execute("file.insert_mesh", &json!({ "path": stl.to_string_lossy() }))?;
        std::fs::remove_dir_all(&dir).map_err(|e| e.to_string())?;
        let body = other.bodies()["bodies"][0]["name"].as_str().ok_or("no mesh body")?.to_string();
        other.execute("trigon.convert_mesh", &json!({ "body": body }))?;
        let m = other.execute("inspect.measure", &json!({}))?;
        let faces = m["bodies"][0]["faces"].as_u64().unwrap_or(0);
        let volume = m["total"]["volume_mm3"].as_f64().unwrap_or(0.0);
        if faces != 6 || (volume - 6000.0).abs() > 1.0 { Err(format!("converted: {faces} faces, {volume} mm³: {m}")) } else { Ok(()) }
    }

    /// Grounding as the Browser's component menu sends it: an occurrence grounded shows so in
    /// the component list, and stays put when a joint moves the other part to it.
    #[test]
    fn grounding_an_occurrence_holds_it() -> Result<(), String> {
        let mut core = Core::default();
        core.execute("solid.box", &json!({ "length": 40, "width": 40, "height": 10, "operation": "new", "body_name": "Base" }))?;
        core.execute("solid.box", &json!({ "length": 20, "width": 4, "height": 4, "operation": "new", "body_name": "Arm" }))?;
        core.execute("component.from_bodies", &json!({ "bodies": ["Base", "Arm"] }))?;
        // Components made from bodies start grounded (they stay where they were made); free the
        // base so the joint has something to move.
        core.execute("occurrence.ground", &json!({ "occurrence": "Base:1", "grounded": false }))?;
        core.execute("occurrence.ground", &json!({ "occurrence": "Arm:1", "grounded": true }))?;
        let list = core.execute("component.list", &json!({}))?;
        let grounded = |list: &Value, name: &str| {
            list["components"][0]["children"].as_array().and_then(|c| c.iter().find(|o| o["name"] == name)).and_then(|o| o["grounded"].as_bool())
        };
        if grounded(&list, "Arm:1") != Some(true) || grounded(&list, "Base:1") != Some(false) {
            return Err(format!("grounding shows in the list: {list}"));
        }
        // The joint moves the base to the grounded arm, not the arm.
        let arm_before = core.scene().bodies.iter().find(|b| b.name == "Arm").map(|b| b.positions.clone()).unwrap_or_default();
        core.execute(
            "joint.create",
            &json!({ "type": "rigid", "a": { "occurrence": "Arm:1", "face": [10.0, 2.0, 4.0] },
            "b": { "occurrence": "Base:1", "face": [20.0, 20.0, 0.0] } }),
        )?;
        let arm_after = core.scene().bodies.iter().find(|b| b.name == "Arm").map(|b| b.positions.clone()).unwrap_or_default();
        if arm_before != arm_after {
            return Err("the grounded arm moved".into());
        }
        core.execute("occurrence.ground", &json!({ "occurrence": "Arm:1", "grounded": false }))?;
        let list = core.execute("component.list", &json!({}))?;
        if grounded(&list, "Arm:1") != Some(false) { Err("ungrounding shows in the list".into()) } else { Ok(()) }
    }

    /// Loft as the app sends it: the sections are sketches, by name, in the order tapped.
    #[test]
    fn the_apps_loft_runs() -> Result<(), String> {
        let mut core = Core::default();
        for (name, offset, half) in [("Bottom", 0.0, 10.0), ("Top", 30.0, 4.0)] {
            core.execute("sketch.create", &json!({ "plane": "XY", "offset": offset, "name": name }))?;
            core.execute("sketch.rectangle.center", &json!({ "center": [0.0, 0.0], "corner": [half, half] }))?;
            core.execute("sketch.finish", &json!({}))?;
        }
        core.execute("solid.loft", &json!({ "sections": [{ "sketch": "Bottom" }, { "sketch": "Top" }], "operation": "new" }))?;
        let scene = core.scene();
        if (scene.max[2] - 30.0).abs() > 0.01 || (scene.max[0] - 10.0).abs() > 0.01 {
            return Err(format!("the loft spans {:?} to {:?}", scene.min, scene.max));
        }
        Ok(())
    }

    /// Sweep as the app sends it: a profile sketch, and the path as curves of a shown sketch,
    /// by the ids `shown_sketches` gives them.
    #[test]
    fn the_apps_sweep_runs_along_shown_curves() -> Result<(), String> {
        let mut core = Core::default();
        core.execute("sketch.create", &json!({ "plane": "XY", "name": "Path" }))?;
        core.execute("sketch.line", &json!({ "points": [[0.0, 0.0], [0.0, 50.0], [30.0, 80.0]] }))?;
        core.execute("sketch.finish", &json!({}))?;
        core.execute("sketch.create", &json!({ "plane": "XZ", "name": "Profile" }))?;
        core.execute("sketch.rectangle.center", &json!({ "center": [0.0, 0.0], "corner": [2.0, 2.0] }))?;
        core.execute("sketch.finish", &json!({}))?;
        let shown = core.shown_sketches();
        let path = shown["sketches"].as_array().and_then(|s| s.iter().find(|s| s["name"] == "Path")).ok_or("no path shown")?;
        let ids = path["ids"].as_array().ok_or_else(|| format!("no curve ids: {path}"))?.clone();
        if ids.len() != 2 || ids.len() != path["polylines"].as_array().map_or(0, Vec::len) {
            return Err(format!("ids {ids:?} for {path}"));
        }
        core.execute("solid.sweep", &json!({ "sketch": "Profile", "path_sketch": "Path", "path": ids, "operation": "new" }))?;
        let scene = core.scene();
        if scene.max[1] < 79.0 || scene.max[0] < 29.0 {
            return Err(format!("the sweep spans {:?} to {:?}", scene.min, scene.max));
        }
        Ok(())
    }

    /// Sweep with an end scale, and with a guide rail: a 4 x 4 square along a straight 50 mm path
    /// grows to 8 x 8 with scale 2 (a frustum of 50 (16 + 32 + 64) / 3 = 1867 mm³), and to 12 x 12
    /// following a rail from its edge out to x = 6 (50 (16 + 48 + 144) / 3 = 3467 mm³).
    #[test]
    fn a_sweep_scales_and_follows_a_rail() -> Result<(), String> {
        let volume = |scale: Option<f64>, rail: bool| -> Result<f64, String> {
            let mut core = Core::default();
            core.execute("sketch.create", &json!({ "plane": "XY", "name": "Path" }))?;
            core.execute("sketch.line", &json!({ "points": [[0.0, 0.0], [0.0, 50.0]] }))?;
            core.execute("sketch.finish", &json!({}))?;
            core.execute("sketch.create", &json!({ "plane": "XY", "name": "Rail" }))?;
            core.execute("sketch.line", &json!({ "points": [[2.0, 0.0], [6.0, 50.0]] }))?;
            core.execute("sketch.finish", &json!({}))?;
            core.execute("sketch.create", &json!({ "plane": "XZ", "name": "Profile" }))?;
            core.execute("sketch.rectangle.center", &json!({ "center": [0.0, 0.0], "corner": [2.0, 2.0] }))?;
            core.execute("sketch.finish", &json!({}))?;
            let shown = core.shown_sketches();
            let ids = |name: &str| -> Result<Value, String> {
                shown["sketches"]
                    .as_array()
                    .and_then(|s| s.iter().find(|s| s["name"] == name))
                    .map(|s| s["ids"].clone())
                    .ok_or(format!("{name} not shown"))
            };
            let mut p = json!({ "sketch": "Profile", "path_sketch": "Path", "path": ids("Path")?, "operation": "new" });
            if let Some(k) = scale {
                p["scale"] = json!(k);
            }
            if rail {
                p["rails"] = json!([{ "sketch": "Rail", "curves": ids("Rail")? }]);
            }
            core.execute("solid.sweep", &p)?;
            let m = core.execute("inspect.measure", &json!({}))?;
            m["bodies"][0]["volume_mm3"].as_f64().ok_or(format!("no volume: {m}"))
        };
        let plain = volume(None, false)?;
        let scaled = volume(Some(2.0), false)?;
        let railed = volume(None, true)?;
        for (what, got, want) in [("plain", plain, 800.0), ("scaled", scaled, 50.0 * 112.0 / 3.0), ("railed", railed, 50.0 * 208.0 / 3.0)] {
            if (got - want).abs() > want * 0.01 {
                return Err(format!("{what}: {got:.1} mm³, not {want:.1}"));
            }
        }
        Ok(())
    }

    /// Loft with a guide rail, and along a centre line, as the app sends them: a 4 x 4 square at
    /// the floor to an 8 x 8 one 40 up lofts plainly to a frustum (40 (16 + 32 + 64) / 3 = 1493
    /// mm³); along a straight rail on both squares' edges it is the same solid. A centre line is
    /// taken (the sections stay where their sketches put them, so a slanted line through both
    /// builds the same frustum here; how it bends the walls between is the engine's own test).
    #[test]
    fn a_loft_follows_a_rail_and_a_centre_line() -> Result<(), String> {
        let loft = |extra: &str| -> Result<(f64, [f32; 3]), String> {
            let mut core = Core::default();
            core.execute("sketch.create", &json!({ "plane": "XY", "name": "Low" }))?;
            core.execute("sketch.rectangle.center", &json!({ "center": [0.0, 0.0], "corner": [2.0, 2.0] }))?;
            core.execute("sketch.finish", &json!({}))?;
            core.execute("sketch.create", &json!({ "plane": "XY", "offset": 40.0, "name": "High" }))?;
            core.execute("sketch.rectangle.center", &json!({ "center": [0.0, 0.0], "corner": [4.0, 4.0] }))?;
            core.execute("sketch.finish", &json!({}))?;
            core.execute("sketch.create", &json!({ "plane": "XZ", "name": "Guide" }))?;
            // An XZ sketch's y runs down world Z: up is negative.
            let line = if extra == "centerline" { [[0.0, 0.0], [10.0, -40.0]] } else { [[2.0, 0.0], [4.0, -40.0]] };
            core.execute("sketch.line", &json!({ "points": line }))?;
            core.execute("sketch.finish", &json!({}))?;
            let shown = core.shown_sketches();
            let ids = shown["sketches"]
                .as_array()
                .and_then(|s| s.iter().find(|s| s["name"] == "Guide"))
                .map(|s| s["ids"].clone())
                .ok_or("no guide shown")?;
            let mut p = json!({ "sections": [{ "sketch": "Low" }, { "sketch": "High" }], "operation": "new" });
            match extra {
                "rails" => p["rails"] = json!([{ "sketch": "Guide", "curves": ids }]),
                "centerline" => p["centerline"] = json!({ "sketch": "Guide", "curves": ids }),
                _ => {}
            }
            core.execute("solid.loft", &p).map_err(|e| format!("{extra}: {e}"))?;
            let m = core.execute("inspect.measure", &json!({}))?;
            Ok((m["bodies"][0]["volume_mm3"].as_f64().ok_or(format!("no volume: {m}"))?, core.scene().max))
        };
        let want = 40.0 * 112.0 / 3.0;
        let (plain, _) = loft("")?;
        let (railed, _) = loft("rails")?;
        let (along, _) = loft("centerline")?;
        if (plain - want).abs() > want * 0.01 || (railed - want).abs() > want * 0.02 {
            return Err(format!("plain {plain:.1}, railed {railed:.1} mm³, not {want:.1}"));
        }
        if (along - want).abs() > want * 0.05 { Err(format!("along the centre line: {along:.1} mm³, not about {want:.1}")) } else { Ok(()) }
    }

    /// Patterns as the app sends them: a 4 mm cube patterned 5 times along a 100 mm line makes 5
    /// cubes (320 mm³); a hole (a cylinder cut through a plate) patterned as a feature, 4 in a
    /// row, takes out 4 holes.
    #[test]
    fn patterns_run_along_a_path_and_repeat_features() -> Result<(), String> {
        let total = |core: &mut Core| -> Result<(usize, f64), String> {
            let m = core.execute("inspect.measure", &json!({}))?;
            let b = m["bodies"].as_array().ok_or(format!("{m}"))?;
            Ok((b.len(), b.iter().filter_map(|b| b["volume_mm3"].as_f64()).sum()))
        };
        let mut core = Core::default();
        core.execute("solid.box", &json!({ "length": 4, "width": 4, "height": 4, "operation": "new", "body_name": "Cube" }))?;
        core.execute("sketch.create", &json!({ "plane": "XY", "name": "Path" }))?;
        core.execute("sketch.line", &json!({ "points": [[0.0, 0.0], [100.0, 0.0]] }))?;
        core.execute("sketch.finish", &json!({}))?;
        let shown = core.shown_sketches();
        let ids = shown["sketches"].as_array().and_then(|s| s.iter().find(|s| s["name"] == "Path")).map(|s| s["ids"].clone()).ok_or("no path")?;
        core.execute("solid.pattern.path", &json!({ "bodies": ["Cube"], "path_sketch": "Path", "path": ids, "count": 5, "distance": 80.0 }))?;
        let (n, v) = total(&mut core)?;
        if n != 5 || (v - 320.0).abs() > 1e-6 {
            return Err(format!("along the path: {n} bodies, {v} mm³"));
        }

        let mut core = Core::default();
        core.execute("solid.box", &json!({ "length": 100, "width": 20, "height": 10, "operation": "new", "body_name": "Plate" }))?;
        let cut = core.execute("solid.cylinder", &json!({ "radius": 2, "height": 10, "base": [10, 10, 0], "operation": "cut" }))?;
        let hole = cut["feature"]
            .as_str()
            .or_else(|| cut["name"].as_str())
            .map(str::to_owned)
            .or_else(|| core.timeline()["features"].as_array().and_then(|f| f.last()).and_then(|f| f["name"].as_str()).map(str::to_owned))
            .ok_or(format!("no feature named: {cut}"))?;
        let (_, one) = total(&mut core)?;
        core.execute("solid.pattern.rectangular", &json!({ "features": [hole], "dir1": [1.0, 0.0, 0.0], "count1": 4, "spacing1": 20.0 }))?;
        let (_, four) = total(&mut core)?;
        let hole_volume = std::f64::consts::PI * 4.0 * 10.0;
        if ((one - four) - 3.0 * hole_volume).abs() > hole_volume * 0.05 {
            return Err(format!("4 holes took out {:.1} mm³ more than 1, not {:.1}", one - four, 3.0 * hole_volume));
        }
        Ok(())
    }

    /// Fillets as the app sends them: one 40 mm edge of a box rounded at 4 mm takes out
    /// (1 - pi/4) r² L = 137.4 mm³; varying from 2 to 6 mm along it (straight between), (1 - pi/4)
    /// L (r1² + r1 r2 + r2²) / 3 = 148.8 mm³; a smooth (G2) round is also taken.
    #[test]
    fn fillets_vary_along_an_edge() -> Result<(), String> {
        let removed = |extra: Value| -> Result<f64, String> {
            let mut core = Core::default();
            core.execute("solid.box", &json!({ "length": 40, "width": 30, "height": 20 }))?;
            let before = core.execute("inspect.measure", &json!({}))?["bodies"][0]["volume_mm3"].as_f64().unwrap_or(0.0);
            let mut p = json!({ "edges": [[20.0, 0.0, 20.0]], "radius": 4.0 });
            for (k, v) in extra.as_object().into_iter().flatten() {
                p[k] = v.clone();
            }
            core.execute("solid.fillet", &p)?;
            let after = core.execute("inspect.measure", &json!({}))?["bodies"][0]["volume_mm3"].as_f64().unwrap_or(0.0);
            Ok(before - after)
        };
        let k = 1.0 - std::f64::consts::PI / 4.0;
        let constant = removed(json!({}))?;
        let varying = removed(json!({ "type": "variable", "radius": 2.0, "radius2": 6.0, "start": [5.0, 0.0, 20.0] }))?;
        let smooth = removed(json!({ "type": "curvature" }))?;
        if (constant - k * 16.0 * 40.0).abs() > 1.0 || (varying - k * 40.0 * 52.0 / 3.0).abs() > 2.0 || smooth <= 0.0 {
            return Err(format!("removed: constant {constant:.1}, varying {varying:.1}, smooth {smooth:.1} mm³"));
        }
        Ok(())
    }

    /// A path (contour) flange as the app sends it: a 40 x 30 sheet, 2 mm thick (bend radius 2),
    /// and a chain of two lines drawn across its front edge (up 10, then out 10) makes two flanges
    /// with a bend at each corner. The lines' lengths run to the virtual sharps, and each 90° bend
    /// takes back about 2 x 4 - pi/2 (2 + 0.4 x 2) = 3.6 mm of flat: (20 - 7.2) x 2 x 40, about
    /// 1020 mm³ more. Its bend table lists the bends.
    #[test]
    fn a_path_flange_follows_its_lines_and_lists_its_bends() -> Result<(), String> {
        let mut core = Core::default();
        let rule = core.execute("sheet.rules", &json!({}))?["active"].as_str().ok_or("no active rule")?.to_string();
        core.execute("sheet.manage_rules", &json!({ "name": rule, "thickness": "2 mm", "bend_radius": "2 mm" }))?;
        core.execute("sketch.create", &json!({ "plane": "XY", "name": "Base" }))?;
        core.execute("sketch.rectangle.two_point", &json!({ "p0": [0.0, 0.0], "p1": [40.0, 30.0] }))?;
        core.execute("sketch.finish", &json!({}))?;
        core.execute("sheet.flange", &json!({ "base": { "sketch": "Base" } }))?;
        let volume = |core: &mut Core| -> f64 {
            core.execute("inspect.measure", &json!({})).ok().and_then(|m| m["bodies"][0]["volume_mm3"].as_f64()).unwrap_or(0.0)
        };
        let before = volume(&mut core);
        // A plane across the front edge (y = 0): its x runs along -y (out), its y up.
        core.execute(
            "sketch.create",
            &json!({ "plane": { "origin": [20.0, 0.0, 0.0], "x_dir": [0.0, -1.0, 0.0], "y_dir": [0.0, 0.0, 1.0] }, "name": "Contour" }),
        )?;
        core.execute("sketch.line", &json!({ "points": [[0.0, 2.0], [0.0, 12.0], [10.0, 12.0]] }))?;
        core.execute("sketch.finish", &json!({}))?;
        let shown = core.shown_sketches();
        let ids = shown["sketches"]
            .as_array()
            .and_then(|s| s.iter().find(|s| s["name"] == "Contour"))
            .map(|s| s["ids"].clone())
            .ok_or("no contour shown")?;
        core.execute("sheet.path_flange", &json!({ "edge": [20.0, 0.0, 2.0], "sketch": "Contour", "curves": ids }))?;
        let added = volume(&mut core) - before;
        if !(900.0..1200.0).contains(&added) {
            return Err(format!("the path flange added {added:.0} mm³, not about 1020"));
        }
        let dir = std::env::temp_dir().join(format!("trigon-bends-{}", std::process::id()));
        std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        let csv = dir.join("bends.csv");
        let body = core.bodies()["bodies"][0]["name"].as_str().ok_or("no body")?.to_string();
        core.execute("sheet.export_bend_table", &json!({ "body": body, "format": "csv", "path": csv.to_string_lossy() }))?;
        let text = std::fs::read_to_string(&csv).map_err(|e| e.to_string())?;
        std::fs::remove_dir_all(&dir).map_err(|e| e.to_string())?;
        let rows = text.lines().filter(|l| !l.trim().is_empty()).count();
        if rows < 3 { Err(format!("the bend table has {rows} lines: {text}")) } else { Ok(()) }
    }

    /// Jog, bead and perforation as the app sends them, on a 60 x 40 sheet 2 mm thick: a jog along
    /// a line across it steps the sheet up by its offset; a bead along a line raises a rib (the
    /// sheet's top higher); a perforation cut into the model takes out holes.
    #[test]
    fn a_sheet_jogs_beads_and_perforates() -> Result<(), String> {
        let sheet = |core: &mut Core| -> Result<String, String> {
            let rule = core.execute("sheet.rules", &json!({}))?["active"].as_str().ok_or("no active rule")?.to_string();
            core.execute("sheet.manage_rules", &json!({ "name": rule, "thickness": "2 mm", "bend_radius": "2 mm" }))?;
            core.execute("sketch.create", &json!({ "plane": "XY", "name": "Base" }))?;
            core.execute("sketch.rectangle.two_point", &json!({ "p0": [0.0, 0.0], "p1": [60.0, 40.0] }))?;
            core.execute("sketch.finish", &json!({}))?;
            core.execute("sheet.flange", &json!({ "base": { "sketch": "Base" } }))?;
            core.execute("sketch.create", &json!({ "plane": { "face": [30.0, 20.0, 2.0] }, "name": "Lines" }))?;
            // Across the panel from edge to edge, on its face (a jog's line lies on the face).
            core.execute("sketch.line", &json!({ "points": [[30.0, 0.0], [30.0, 40.0]] }))?;
            core.execute("sketch.finish", &json!({}))?;
            let shown = core.shown_sketches();
            // The sketch on the face also has the face's outline projected into it: the line drawn
            // is the last curve (the app sends the one tapped).
            let id = shown["sketches"]
                .as_array()
                .and_then(|s| s.iter().find(|s| s["name"] == "Lines"))
                .and_then(|s| s["ids"].as_array()?.last()?.as_str().map(str::to_owned))
                .ok_or("no line")?;
            Ok(id)
        };
        let mut core = Core::default();
        let line = sheet(&mut core)?;
        // An offset above the 8 mm two 90° bends of radius 2 need.
        core.execute("sheet.jog", &json!({ "sketch": "Lines", "curve": line, "offset": 12.0 })).map_err(|e| format!("jog: {e}"))?;
        // Measured outside to outside, the 12 mm step lifts the 2 mm sheet's top from 2 to 12.
        if (core.scene().max[2] - 12.0).abs() > 0.01 {
            return Err(format!("the jog did not step the sheet up: top at {}", core.scene().max[2]));
        }

        let mut core = Core::default();
        let line = sheet(&mut core)?;
        // A bead needs room at its ends: a line short of the edges.
        core.execute("sketch.create", &json!({ "plane": { "face": [30.0, 20.0, 2.0] }, "name": "Rib" }))?;
        core.execute("sketch.line", &json!({ "points": [[10.0, 20.0], [50.0, 20.0]] }))?;
        core.execute("sketch.finish", &json!({}))?;
        let shown = core.shown_sketches();
        let rib = shown["sketches"]
            .as_array()
            .and_then(|s| s.iter().find(|s| s["name"] == "Rib"))
            .and_then(|s| s["ids"].as_array()?.last().cloned())
            .ok_or("no rib")?;
        let _ = line;
        core.execute("sheet.bead", &json!({ "sketch": "Rib", "curves": [rib], "depth": 3.0, "width": 12.0 })).map_err(|e| format!("bead: {e}"))?;
        if core.scene().max[2] < 4.0 {
            return Err(format!("the bead raised nothing: top at {}", core.scene().max[2]));
        }

        let mut core = Core::default();
        sheet(&mut core)?;
        let volume =
            |core: &mut Core| core.execute("inspect.measure", &json!({})).ok().and_then(|m| m["bodies"][0]["volume_mm3"].as_f64()).unwrap_or(0.0);
        let before = volume(&mut core);
        core.execute("sheet.perforate", &json!({ "diameter": 3.0, "pitch": 8.0, "cut": "model" })).map_err(|e| format!("perforate: {e}"))?;
        let holes = (before - volume(&mut core)) / (std::f64::consts::PI * 2.25 * 2.0);
        if holes < 10.0 { Err(format!("the perforation cut {holes:.1} holes' worth")) } else { Ok(()) }
    }

    /// A tab as the app sends it: a 10 x 20 rectangle drawn on a 40 x 30 sheet's face, reaching
    /// 10 past its right edge, joins that panel through the sheet's 2 mm: 10 x 20 x 2 = 400 mm³.
    #[test]
    fn a_tab_joins_its_panel() -> Result<(), String> {
        let mut core = Core::default();
        let rule = core.execute("sheet.rules", &json!({}))?["active"].as_str().ok_or("no active rule")?.to_string();
        core.execute("sheet.manage_rules", &json!({ "name": rule, "thickness": "2 mm", "bend_radius": "2 mm" }))?;
        core.execute("sketch.create", &json!({ "plane": "XY", "name": "Base" }))?;
        core.execute("sketch.rectangle.two_point", &json!({ "p0": [0.0, 0.0], "p1": [40.0, 30.0] }))?;
        core.execute("sketch.finish", &json!({}))?;
        core.execute("sheet.flange", &json!({ "base": { "sketch": "Base" } }))?;
        let volume =
            |core: &mut Core| core.execute("inspect.measure", &json!({})).ok().and_then(|m| m["bodies"][0]["volume_mm3"].as_f64()).unwrap_or(0.0);
        let before = volume(&mut core);
        // Level with the top face, in world XY (z = 2): the rectangle overlaps the edge at x = 40.
        core.execute("sketch.create", &json!({ "plane": "XY", "offset": 2.0, "name": "Tab" }))?;
        core.execute("sketch.rectangle.two_point", &json!({ "p0": [35.0, 5.0], "p1": [50.0, 25.0] }))?;
        core.execute("sketch.finish", &json!({}))?;
        core.execute("sheet.tab", &json!({ "sketch": "Tab" })).map_err(|e| format!("tab: {e}"))?;
        let added = volume(&mut core) - before;
        if (added - 400.0).abs() > 1.0 { Err(format!("the tab added {added:.1} mm³, not 400")) } else { Ok(()) }
    }

    /// A study with a force and the body's own weight: the applied load is both together, with
    /// the weight from the material's density (60 × 10 × 10 mm of steel is 0.462 N).
    #[test]
    fn a_study_takes_gravity_with_a_force() -> Result<(), String> {
        let mut core = Core::default();
        core.execute("solid.box", &json!({ "length": 60, "width": 10, "height": 10 }))?;
        let name = core.bodies()["bodies"][0]["name"].as_str().ok_or("no body")?.to_string();
        let faces = core.sim_faces(&name)?;
        let face = |i: usize| faces["faces"][i]["face"].as_u64().ok_or("no face");
        let r = core.simulate(&json!({ "body": name, "material": "steel", "fixed": [face(0)?],
            "loads": [{ "faces": [face(1)?], "force": [0.0, 0.0, -1.0] }, { "gravity": [0.0, 0.0, -9.81] }],
            "elements": 3000 }))?;
        let applied = r["applied_force"][2].as_f64().ok_or("no applied force")?;
        let weight = 7850.0e-9 * 9.81 * 6000.0;
        if (applied + 1.0 + weight).abs() > 0.02 { Err(format!("applied {applied} N, not -{}", 1.0 + weight)) } else { Ok(()) }
    }

    /// The commands the native app sends for Draft, Offset Face, Split Body, Thread, Scale,
    /// Torus, Plane at Angle and Midplane, as it sends them, all run.
    #[test]
    fn the_native_solid_batch_runs() -> Result<(), String> {
        let mut core = Core::default();
        core.execute("solid.box", &json!({ "length": 40, "width": 30, "height": 20, "operation": "new" }))?;
        let body = core.bodies()["bodies"][0]["name"].as_str().ok_or("no body")?.to_string();
        let steps = [
            // The box spans 0..40, 0..30, 0..20.
            ("solid.offset_face", json!({ "faces": [[20.0, 15.0, 20.0]], "distance": 2.0 })),
            ("solid.draft", json!({ "faces": [[40.0, 15.0, 10.0]], "angle": "3 deg", "neutral": "XY" })),
            ("construct.plane.at_angle", json!({ "base": "XY", "axis": "X", "angle": "30 deg" })),
            ("construct.plane.midplane", json!({ "a": { "face": [20.0, 0.0, 10.0] }, "b": { "face": [20.0, 30.0, 10.0] } })),
            ("solid.scale", json!({ "bodies": [body], "factor": 1.5 })),
            ("solid.torus", json!({ "major": 20.0, "minor": 4.0, "operation": "new" })),
            // Through the point the body was tapped at, across X.
            ("solid.split_body", json!({ "body": body, "plane": { "origin": [30.0, 15.0, 10.0], "normal": [1.0, 0.0, 0.0] } })),
        ];
        for (command, params) in steps {
            core.execute(command, &params).map_err(|e| format!("{command}: {e}"))?;
        }
        let mut shaft = Core::default();
        shaft.execute("solid.cylinder", &json!({ "radius": 4, "height": 20, "operation": "new" }))?;
        shaft.execute("solid.thread", &json!({ "face": [4.0, 0.0, 10.0], "modeled": false })).map_err(|e| format!("solid.thread: {e}"))?;
        Ok(())
    }

    /// Rib, Web and Coil as the native app sends them: a 2 mm rib and a web down from lines
    /// across the top of a shelled box, each adding material, and a coil of two turns.
    #[test]
    fn the_apps_rib_web_and_coil_run() -> Result<(), String> {
        let volume = |core: &mut Core| {
            let all = core.execute("inspect.measure", &json!({})).unwrap_or_default();
            all["bodies"].as_array().into_iter().flatten().filter_map(|b| b["volume_mm3"].as_f64()).sum::<f64>()
        };
        for (command, side) in [("solid.rib", json!({})), ("solid.web", json!({ "symmetric": true }))] {
            let mut core = Core::default();
            core.execute("solid.box", &json!({ "length": 60, "width": 40, "height": 10, "operation": "new" }))?;
            core.execute("solid.shell", &json!({ "faces": [[30.0, 20.0, 10.0]], "thickness": 1.0 }))?;
            let r = core.execute("sketch.create", &json!({ "plane": { "origin": [0, 0, 10], "x_dir": [1, 0, 0], "y_dir": [0, 1, 0] } }))?;
            let sketch = r["name"].as_str().ok_or(format!("no sketch in {r}"))?.to_string();
            let r = core.execute("sketch.line", &json!({ "points": [[30.0, 1.0], [30.0, 39.0]] }))?;
            let line = r["created"]["curves"][0].as_str().ok_or(format!("no line in {r}"))?.to_string();
            core.execute("sketch.finish", &json!({}))?;
            let before = volume(&mut core);
            let mut p = json!({ "sketch": sketch, "curves": [line], "thickness": 2.0, "direction": "normal" });
            for (k, v) in side.as_object().into_iter().flatten() {
                p[k] = v.clone();
            }
            core.execute(command, &p).map_err(|e| format!("{command}: {e}"))?;
            let after = volume(&mut core);
            if after.is_nan() || after <= before + 1.0 {
                return Err(format!("{command} added no material: {before} → {after}"));
            }
        }
        let mut core = Core::default();
        core.execute(
            "solid.coil",
            &json!({ "diameter": 40.0, "revolutions": 2.0, "pitch": 8.0, "section_size": 4.0, "section": "square", "operation": "new" }),
        )
        .map_err(|e| format!("solid.coil: {e}"))?;
        if core.bodies()["bodies"].as_array().map_or(0, Vec::len) != 1 { Err("no coil".into()) } else { Ok(()) }
    }

    /// Measure as the app asks: a face by body, index and a point on it gives its area; two
    /// parallel faces their distance; nothing, the whole design's volume.
    #[test]
    fn measure_takes_the_apps_selections() -> Result<(), String> {
        let mut core = Core::default();
        core.execute("solid.box", &json!({ "length": 40, "width": 30, "height": 20, "operation": "new" }))?;
        let scene = core.scene();
        let b = &scene.bodies[0];
        // The face of the triangle whose corners are all at z = 20 (the top), and at z = 0.
        let face_at = |z: f32| -> Option<u32> {
            b.indices.chunks(3).zip(&b.tri_face).find(|(t, _)| t.iter().all(|&v| (b.positions[v as usize * 3 + 2] - z).abs() < 1e-4)).map(|(_, f)| *f)
        };
        let (top, bottom) = (face_at(20.0).ok_or("no top")?, face_at(0.0).ok_or("no bottom")?);
        let sel = |f: u32, z: f64| json!({ "type": "face", "body": "Body1", "index": f, "point": [20.0, 15.0, z] });
        let one = core.execute("inspect.measure", &json!({ "items": [sel(top, 20.0)] }))?;
        let two = core.execute("inspect.measure", &json!({ "items": [sel(top, 20.0), sel(bottom, 0.0)] }))?;
        let all = core.execute("inspect.measure", &json!({}))?;
        if one["items"][0]["area_mm2"] != json!(1200.0) {
            return Err(format!("top area: {one}"));
        }
        if (two["distance_mm"].as_f64().unwrap_or(0.0) - 20.0).abs() > 1e-6 {
            return Err(format!("top to bottom: {two}"));
        }
        if (all["bodies"][0]["volume_mm3"].as_f64().unwrap_or(0.0) - 24000.0).abs() > 1e-3 { Err(format!("{all}")) } else { Ok(()) }
    }

    /// Edit Sketch as the app asks (`sketch.edit` by name) opens a finished sketch again, with
    /// what was drawn in it.
    #[test]
    fn a_finished_sketch_opens_again_to_edit() -> Result<(), String> {
        let mut core = Core::default();
        core.execute("sketch.create", &json!({ "plane": "XY" }))?;
        let name = core.sketch()["name"].as_str().ok_or("no sketch")?.to_owned();
        core.execute("sketch.rectangle.two_point", &json!({ "p0": [0.0, 0.0], "p1": [10.0, 5.0] }))?;
        core.execute("sketch.finish", &json!({}))?;
        if core.sketch()["active"] != json!(false) {
            return Err("still open".into());
        }
        core.execute("sketch.edit", &json!({ "sketch": name }))?;
        let s = core.sketch();
        if s["active"] != json!(true) || s["curves"].as_array().map_or(0, Vec::len) < 4 { Err(format!("{s}")) } else { Ok(()) }
    }

    /// The sketch being edited says what each curve is (line, circle, arc), which the app's
    /// constraints need.
    #[test]
    fn sketch_curves_say_what_they_are() -> Result<(), String> {
        let mut core = Core::default();
        core.execute("sketch.create", &json!({ "plane": "XY" }))?;
        core.execute("sketch.line", &json!({ "points": [[0.0, 0.0], [10.0, 0.0]] }))?;
        core.execute("sketch.circle.center", &json!({ "center": [20.0, 0.0], "radius": 3.0 }))?;
        core.execute("sketch.arc.three_point", &json!({ "start": [30.0, 0.0], "end": [40.0, 0.0], "through": [35.0, 4.0] }))?;
        let kinds: Vec<String> =
            core.sketch()["curves"].as_array().ok_or("no curves")?.iter().filter_map(|c| c["kind"].as_str().map(str::to_owned)).collect();
        if kinds != ["line", "circle", "arc"] { Err(format!("{kinds:?}")) } else { Ok(()) }
    }

    /// The Select tool's constraints, dimension, construction and delete, as the app sends
    /// them, all run: two sloping lines made level and parallel, a circle dimensioned.
    #[test]
    fn the_apps_constraints_run() -> Result<(), String> {
        let mut core = Core::default();
        core.execute("sketch.create", &json!({ "plane": "XY" }))?;
        core.execute("sketch.line", &json!({ "points": [[0.0, 0.0], [10.0, 1.0]] }))?;
        core.execute("sketch.line", &json!({ "points": [[0.0, 5.0], [10.0, 7.0]] }))?;
        core.execute("sketch.circle.center", &json!({ "center": [20.0, 0.0], "radius": 3.0 }))?;
        let ids: Vec<String> =
            core.sketch()["curves"].as_array().ok_or("no curves")?.iter().filter_map(|c| c["id"].as_str().map(str::to_owned)).collect();
        let [a, b, c] = &ids[..] else { return Err(format!("{ids:?}")) };
        let steps = [
            ("sketch.constraint.horizontal_vertical", json!({ "line": a })),
            ("sketch.constraint.parallel", json!({ "a": a, "b": b })),
            ("sketch.dimension", json!({ "entities": [c], "type": "diameter", "value": "12.0 mm" })),
            ("sketch.construction", json!({ "curves": [b] })),
            ("sketch.delete", json!({ "entities": [b] })),
        ];
        for (command, params) in steps {
            core.execute(command, &params).map_err(|e| format!("{command}: {e}"))?;
        }
        let curves = core.sketch()["curves"].clone();
        let level = curves[0]["points"].as_array().and_then(|p| Some((p.first()?[1].as_f64()?, p.last()?[1].as_f64()?)));
        match level {
            Some((y0, y1)) if (y0 - y1).abs() < 1e-6 && curves.as_array().map_or(0, Vec::len) == 2 => Ok(()),
            _ => Err(format!("{curves}")),
        }
    }

    /// An imported Radiance `.hdr` file lights the viewport (`studio_map`, `studio_key_light`),
    /// saves inside `.trigon` and reloads cleanly, supports undo/redo by content id, and runs in
    /// progressive viewport tracing.
    #[test]
    fn custom_hdr_environment_loads_saves_and_lights_viewport_and_tracer() -> Result<(), String> {
        let dir = std::env::temp_dir().join(format!("trigon-custom-hdr-{}", std::process::id()));
        std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        let hdr_path = dir.join("warm_loft.hdr");
        let bad_path = dir.join("bad.hdr");
        let doc_path = dir.join("lit.trigon");
        let (w, h) = (64u32, 32u32);
        let mut pixels = vec![[0.05f32, 0.05, 0.06]; (w * h) as usize];
        // Bright warm sun in upper hemisphere (+X/+Y/+Z quadrant) so key_light picks it up.
        for y in 2..6 {
            for x in 4..10 {
                pixels[(y * w + x) as usize] = [24.0, 14.0, 4.0];
            }
        }
        let encoded = trigon_render::hdr::encode_hdr(w, h, &pixels).map_err(|e| e.to_string())?;
        std::fs::write(&hdr_path, &encoded).map_err(|e| e.to_string())?;
        std::fs::write(&bad_path, b"not an hdr").map_err(|e| e.to_string())?;

        let mut core = Core::default();
        core.execute("solid.box", &json!({ "length": 20, "width": 20, "height": 20 }))?;
        let looks = core.set_look(&json!({
            "scene": { "custom_environment": { "name": "Warm Loft", "path": hdr_path.to_string_lossy() } }
        }))?;
        let custom = &looks["scene"]["custom_environment"];
        let id = custom["id"].as_str().ok_or("missing custom environment id")?.to_owned();
        if custom["name"].as_str() != Some("Warm Loft") || id.len() != 16 {
            return Err(format!("unexpected custom_environment metadata: {custom}"));
        }
        let key = format!("custom:{id}");
        let (mw, mh, map) = studio_map(&key, false).ok_or("studio_map(custom) returned None")?;
        if (mw, mh) != (w, h) || map.len() != (w * h) as usize {
            return Err(format!("unexpected custom studio_map {mw}×{mh}"));
        }
        let (iw, ih, _) = studio_map(&key, true).ok_or("studio_map(custom, irradiance) returned None")?;
        if (iw, ih) != (32, 16) {
            return Err(format!("unexpected irradiance size {iw}×{ih}"));
        }
        let (dir_v, conc, _) = studio_key_light(&key).ok_or("studio_key_light(custom) returned None")?;
        if dir_v[2] <= 0.2 || conc <= 0.2 {
            return Err(format!("expected concentrated upper-hemisphere key light, got dir={dir_v:?} conc={conc}"));
        }
        // Corrupt file is refused without disturbing the active custom HDR.
        if core.set_look(&json!({ "scene": { "custom_environment": { "path": bad_path.to_string_lossy() } } })).is_ok() {
            return Err("corrupt HDR file was accepted".into());
        }
        if core.looks()["scene"]["custom_environment"]["id"].as_str() != Some(id.as_str()) {
            return Err("failed import mutated active custom environment".into());
        }
        // Save to `.trigon` and reopen in a fresh `Core`.
        core.save(&doc_path.to_string_lossy())?;
        let mut reopened = Core::default();
        reopened.open(&doc_path.to_string_lossy())?;
        let rlooks = reopened.looks();
        if rlooks["scene"]["custom_environment"]["name"].as_str() != Some("Warm Loft")
            || rlooks["scene"]["custom_environment"]["id"].as_str() != Some(id.as_str())
        {
            return Err(format!("reopened .trigon lost custom environment: {}", rlooks["scene"]));
        }
        // Switching to a built-in preset clears custom_environment, and undo restores it by id.
        let back_to_studio = reopened.set_look(&json!({ "scene": { "preset": "studio" } }))?;
        if !back_to_studio["scene"]["custom_environment"].is_null() {
            return Err("choosing a preset did not clear custom_environment".into());
        }
        let restored = reopened.set_look(&json!({ "scene": { "custom_environment": { "id": id } } }))?;
        if restored["scene"]["custom_environment"]["name"].as_str() != Some("Warm Loft") {
            return Err(format!("restore by id failed: {}", restored["scene"]));
        }
        // Progressive live tracing runs cleanly with the custom HDR (if a GPU is available).
        let cam = ViewCamera { eye: [60.0, -60.0, 50.0], target: [0.0, 0.0, 10.0], up: [0.0, 0.0, 1.0], fov: 0.6 };
        if let Ok(mut live) = reopened.start_live_trace(32, 32, cam) {
            let (done, rgba) = live.step(2, false)?;
            if done != 2 || rgba.len() != 32 * 32 * 4 {
                return Err(format!("live trace with custom HDR gave {done} spp, {} bytes", rgba.len()));
            }
        }
        let _ = std::fs::remove_dir_all(&dir);
        Ok(())
    }

    #[test]
    fn render_swatch_renders_library_material_and_refuses_unknown() -> Result<(), String> {
        if render_swatch("not-a-real-material", 32, 4).is_ok() {
            return Err("unknown material id should be refused".into());
        }
        // On hosts with a GPU adapter, rendering a real library material yields RGBA8 pixels.
        if let Ok(rgba) = render_swatch("wood-oak", 32, 4) {
            if rgba.len() != 32 * 32 * 4 {
                return Err(format!("expected 4096 swatch bytes, got {}", rgba.len()));
            }
            let mid = (16 * 32 + 16) * 4;
            if rgba[mid + 3] != 255 {
                return Err(format!("expected opaque center pixel, got alpha {}", rgba[mid + 3]));
            }
        }
        Ok(())
    }

    #[test]
    fn live_sketch_drag_moves_points_and_curves_in_one_undo_step() -> Result<(), String> {
        let mut core = Core::default();
        core.execute("sketch.create", &json!({ "plane": "XY" }))?;
        let line = core.execute("sketch.line", &json!({ "points": [[5.0, 0.0], [25.0, 0.0]], "infer": false }))?;
        let line_id = line["curves"][0].as_str().ok_or("missing line id")?.to_owned();
        let sk_before = core.sketch();
        let p_start_id = sk_before["points"]
            .as_array()
            .and_then(|pts| pts.iter().find(|p| p["local"][0].as_f64().is_some_and(|x| (x - 5.0).abs() < 1e-6)))
            .and_then(|p| p["id"].as_str())
            .ok_or("missing start point")?
            .to_owned();
        let p_end_id = sk_before["points"]
            .as_array()
            .and_then(|pts| pts.iter().find(|p| p["local"][0].as_f64().is_some_and(|x| (x - 25.0).abs() < 1e-6)))
            .and_then(|p| p["id"].as_str())
            .ok_or("missing end point")?
            .to_owned();
        let undo_before = core.execute("trigon.history", &json!({}))?["undo"].as_u64().unwrap_or(0);
        let steps_before = core.execute("trigon.history", &json!({}))?["steps"].as_u64().unwrap_or(0);

        // Multi-frame live drag of the endpoint: zero intermediate undo steps.
        let f1 = core.execute("trigon.sketch_drag", &json!({ "entity": p_end_id, "from": [25.0, 0.0], "to": [30.0, 4.0] }))?;
        let at1 = [f1["at"][0].as_f64().unwrap_or(0.0), f1["at"][1].as_f64().unwrap_or(0.0)];
        let f2 = core.execute("trigon.sketch_drag", &json!({ "entity": p_end_id, "from": at1, "to": [37.0, 12.0] }))?;
        let hist_mid = core.execute("trigon.history", &json!({}))?;
        if hist_mid["undo"].as_u64().unwrap_or(99) != undo_before || hist_mid["steps"].as_u64().unwrap_or(99) != steps_before {
            return Err(format!("live drag leaked undo step before drag_end: {hist_mid}"));
        }
        let moved_pt = f2["sketch"]["points"]
            .as_array()
            .and_then(|pts| pts.iter().find(|p| p["id"] == p_end_id))
            .ok_or("missing dragged point in inline sketch")?;
        let mx = moved_pt["local"][0].as_f64().unwrap_or(0.0);
        let my = moved_pt["local"][1].as_f64().unwrap_or(0.0);
        if (mx - 37.0).abs() > 1e-3 || (my - 12.0).abs() > 1e-3 {
            return Err(format!("expected endpoint at (37, 12), got ({mx}, {my})"));
        }

        // Ending the drag records exactly one undo step, and undo restores (25, 0).
        let ended = core.execute("trigon.sketch_drag_end", &json!({}))?;
        if ended["moved"] != json!(true) {
            return Err(format!("expected moved: true, got {ended}"));
        }
        let hist_after = core.execute("trigon.history", &json!({}))?;
        if hist_after["undo"].as_u64().unwrap_or(0) != undo_before + 1 || hist_after["steps"].as_u64().unwrap_or(0) != steps_before + 1 {
            return Err(format!("expected +1 undo step after drag_end, got {hist_after} (before {undo_before}/{steps_before})"));
        }
        core.execute("edit.undo", &json!({}))?;
        let sk_undone = core.sketch();
        let undone_pt = sk_undone["points"].as_array().and_then(|pts| pts.iter().find(|p| p["id"] == p_end_id)).ok_or("missing point after undo")?;
        if (undone_pt["local"][0].as_f64().unwrap_or(0.0) - 25.0).abs() > 1e-3 || undone_pt["local"][1].as_f64().unwrap_or(0.0).abs() > 1e-3 {
            return Err(format!("undo did not restore endpoint: {undone_pt}"));
        }

        // Dragging the whole free line slides both endpoints, and cancel restores them with 0 undo steps.
        let undo_before_cancel = core.execute("trigon.history", &json!({}))?["undo"].as_u64().unwrap_or(0);
        let dragged_line = core.execute("trigon.sketch_drag", &json!({ "entity": line_id, "from": [15.0, 0.0], "to": [15.0, 15.0] }))?;
        let moved_start_y = dragged_line["sketch"]["points"]
            .as_array()
            .and_then(|pts| pts.iter().find(|p| p["id"] == p_start_id))
            .and_then(|p| p["local"][1].as_f64())
            .unwrap_or(0.0);
        if (moved_start_y - 15.0).abs() > 1e-3 {
            return Err(format!("expected free line start to slide to y=15, got {moved_start_y}"));
        }
        let cancelled = core.execute("trigon.sketch_drag_cancel", &json!({}))?;
        if cancelled["cancelled"] != json!(true) {
            return Err(format!("expected cancelled: true, got {cancelled}"));
        }
        let restored_y = core.sketch()["points"]
            .as_array()
            .and_then(|pts| pts.iter().find(|p| p["id"] == p_start_id))
            .and_then(|p| p["local"][1].as_f64())
            .unwrap_or(99.0);
        let undo_after_cancel = core.execute("trigon.history", &json!({}))?["undo"].as_u64().unwrap_or(99);
        if restored_y.abs() > 1e-3 || undo_after_cancel != undo_before_cancel {
            return Err(format!("cancel failed: y={restored_y}, undo={undo_after_cancel} vs {undo_before_cancel}"));
        }

        // Dragging a point onto a second line's endpoint with a coincident snap constraint joins them in 1 step.
        let line2 = core.execute("sketch.line", &json!({ "points": [[40.0, 10.0], [55.0, 10.0]], "infer": false }))?;
        let line2_id = line2["curves"][0].as_str().ok_or("missing line2")?;
        core.execute("trigon.sketch_drag", &json!({ "entity": p_end_id, "from": [25.0, 0.0], "to": [40.0, 10.0] }))?;
        let joined = core.execute(
            "trigon.sketch_drag_end",
            &json!({ "constraint": { "command": "sketch.constraint.coincident", "params": { "a": p_end_id, "b": format!("{line2_id}.start") } } }),
        )?;
        let snapped_pt =
            joined["sketch"]["points"].as_array().and_then(|pts| pts.iter().find(|p| p["id"] == p_end_id)).ok_or("missing snapped point")?;
        if (snapped_pt["local"][0].as_f64().unwrap_or(0.0) - 40.0).abs() > 1e-3
            || (snapped_pt["local"][1].as_f64().unwrap_or(0.0) - 10.0).abs() > 1e-3
        {
            return Err(format!("expected snapped point at (40, 10), got {snapped_pt}"));
        }
        Ok(())
    }

    #[test]
    fn so101_preset_builds_reaches_simulates_and_exports() -> Result<(), String> {
        let mut core = Core::default();
        let built = core.execute("trigon.robot_build", &json!({ "preset": "so-101", "servo": "sts3250" }))?;
        if built["links"] != json!(7)
            || built["joints"] != json!(6)
            || built["servo"] != json!("sts3250")
            || built["servo_count"] != json!(6)
            || built["warnings"] != json!([])
        {
            return Err(format!("expected 7 links, 6 STS3250 joints & 0 warnings for SO-101: {built}"));
        }
        // Studio appearances should have been populated automatically (including CNC aluminum heatsinks & gold horns).
        let studio = core.studio.as_ref().ok_or("expected studio materials on SO-101")?;
        if studio.assignments.len() < 40 {
            return Err(format!("expected rich multi-part appearances on SO-101, got {} assignments", studio.assignments.len()));
        }
        let info = core.execute("trigon.robot_inspect", &json!({}))?;
        if info["dof"] != json!(6) {
            return Err(format!("expected 6 DOF: {info}"));
        }
        // Actuated pick-and-place simulation moves joints and reports non-zero torque & power.
        let sim = core.execute("trigon.robot_run", &json!({ "preset": "pick_and_place", "duration": 1.0, "frames": 10 }))?;
        if sim["preset"] != json!("pick_and_place") {
            return Err(format!("expected pick_and_place preset: {sim}"));
        }
        let frames = sim["frames"].as_array().ok_or("missing frames")?;
        if frames.len() < 10 {
            return Err(format!("too few frames: {}", frames.len()));
        }
        let max_pan = frames.iter().filter_map(|f| f["values"]["shoulder_pan"].as_f64()).map(f64::abs).fold(0.0_f64, f64::max);
        let peak_torque = sim["summary"]["peak_torque_nm"].as_f64().unwrap_or(0.0);
        if max_pan < 5.0 || peak_torque <= 0.0 {
            return Err(format!("expected SO-101 to move with torque > 0: max_pan={max_pan}, summary={}", sim["summary"]));
        }
        // Inverse kinematics reach moves gripper_base_link toward a reachable target.
        let reach = core.execute("trigon.robot_reach", &json!({ "link": "gripper_base_link", "target": [180.0, 50.0, 210.0] }))?;
        if reach["moved"].as_bool() != Some(true) {
            return Err(format!("expected IK reach to move joints: {reach}"));
        }
        // Round-trip export to URDF & MJCF.
        let dir = std::env::temp_dir().join(format!("trigon-so101-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        let urdf_path = dir.join("so101.urdf");
        let mjcf_path = dir.join("so101.xml");
        let export_res = (|| -> Result<(), String> {
            core.execute("file.export_urdf", &json!({ "path": urdf_path.to_string_lossy() }))?;
            core.execute("file.export_mjcf", &json!({ "path": mjcf_path.to_string_lossy() }))?;
            if !urdf_path.is_file() || !mjcf_path.is_file() {
                return Err("expected URDF and MJCF files to exist".into());
            }
            Ok(())
        })();
        std::fs::remove_dir_all(&dir).ok();
        export_res?;

        // Default STS3215 variant also builds cleanly with 6×55 g servo mass.
        let built_3215 = core.execute("trigon.robot_build", &json!({ "preset": "so-101", "clear": true }))?;
        if built_3215["servo"] != json!("sts3215") || built_3215["estimated_servo_mass_g"] != json!(330.0) {
            return Err(format!("unexpected STS3215 SO-101 metadata: {built_3215}"));
        }
        Ok(())
    }

    #[test]
    fn microduck_preset_builds_and_walks() -> Result<(), String> {
        let mut core = Core::default();
        let built = core.execute("trigon.robot_build", &json!({ "preset": "microduck", "servo": "sts3215" }))?;
        if built["links"] != json!(15)
            || built["joints"] != json!(14)
            || built["servo"] != json!("sts3215")
            || built["servo_count"] != json!(14)
            || built["warnings"] != json!([])
        {
            return Err(format!("expected 15 links, 14 STS3215 joints & 0 warnings for MicroDuck: {built}"));
        }
        let scene = core.scene();
        // TPU duck foot soles rest flush on Z = 0, and duck stands ~380-430 mm tall including antennas.
        if scene.min[2].abs() > 1.5 || scene.max[2] < 340.0 {
            return Err(format!("unexpected MicroDuck Z span: {}..{}", scene.min[2], scene.max[2]));
        }
        // Auto preset detects bipedal legs and runs walk_gait with positive torque.
        let sim = core.execute("trigon.robot_run", &json!({ "preset": "auto", "duration": 0.6, "frames": 8, "step": 0.002 }))?;
        if sim["preset"] != json!("walk_gait") {
            return Err(format!("expected auto -> walk_gait for MicroDuck: {}", sim["preset"]));
        }
        let frames = sim["frames"].as_array().ok_or("missing frames")?;
        let hip_range = frames.iter().filter_map(|f| f["values"]["left_hip_pitch"].as_f64()).map(f64::abs).fold(0.0_f64, f64::max);
        let head_range = frames.iter().filter_map(|f| f["values"]["head_yaw"].as_f64()).map(f64::abs).fold(0.0_f64, f64::max);
        if hip_range < 5.0 || head_range < 3.0 {
            return Err(format!("expected MicroDuck legs and head to move: hip={hip_range}, head={head_range}"));
        }
        Ok(())
    }

    #[test]
    fn custom_robot_and_colored_inline_urdf_work() -> Result<(), String> {
        let mut core = Core::default();
        // Custom 2-DOF pan-tilt robot using B-rep CAD primitives & real Feetech STS3250 servo hardware.
        let built = core.execute(
            "trigon.robot_build",
            &json!({
                "name": "PanTilt",
                "servo": "sts3250",
                "links": [
                    {
                        "name": "stand",
                        "material": "aluminium-brushed",
                        "parts": [
                            { "kind": "disc", "radius": 28, "thickness": 8, "horn_holes": true, "origin": [0, 0, 4] },
                            { "kind": "servo_cradle", "origin": [0, 0, 34] },
                            { "kind": "servo", "model": "sts3250", "origin": [0, 0, 34] }
                        ]
                    },
                    {
                        "name": "turret",
                        "color": [0.95, 0.35, 0.1],
                        "parts": [
                            { "kind": "rounded_plate", "size": [32, 32, 8], "radius": 4, "origin": [0, 0, 4] },
                            { "kind": "tapered_arm", "c2c": 40, "r_a": 14, "r_b": 10, "thickness": 4, "origin": [0, 0, 12], "rpy": [0, -90, 0] }
                        ]
                    },
                    { "name": "camera", "color": [0.1, 0.1, 0.12], "parts": [{ "kind": "box", "size": [40, 20, 20], "origin": [10, 0, 0] }] }
                ],
                "joints": [
                    { "name": "pan", "parent": "stand", "child": "turret", "origin": [0, 0, 38.5], "axis": [0, 0, 1], "limits": [-120, 120], "damping": 0.05 },
                    { "name": "tilt", "parent": "turret", "child": "camera", "origin": [0, 0, 52], "axis": [0, 1, 0], "limits": [-45, 45], "damping": 0.05 }
                ]
            }),
        )?;
        if built["links"] != json!(3) || built["joints"] != json!(2) || built["servo_count"] != json!(1) {
            return Err(format!("custom robot failed: {built}"));
        }
        // Inline colored URDF with clear: true replaces the robot cleanly.
        let xml = r#"
        <robot name="InlineColorBot">
          <material name="blue"><color rgba="0.1 0.4 0.9 1.0"/></material>
          <link name="base">
            <visual><geometry><box size="0.06 0.06 0.02"/></geometry><material name="blue"/></visual>
          </link>
          <link name="arm">
            <visual><origin xyz="0.05 0 0"/><geometry><box size="0.1 0.02 0.02"/></geometry><material name="red"><color rgba="0.9 0.1 0.1 1.0"/></material></visual>
          </link>
          <joint name="hinge" type="revolute">
            <parent link="base"/><child link="arm"/>
            <origin xyz="0 0 0.02"/><axis xyz="0 1 0"/>
            <limit lower="-1.2" upper="1.2" effort="2.0" velocity="3.0"/>
            <dynamics damping="0.08" friction="0.01"/>
          </joint>
        </robot>"#;
        let imp = core.execute("trigon.import_urdf", &json!({ "xml": xml, "clear": true }))?;
        if imp["robot"] != json!("InlineColorBot") || imp["links"] != json!(2) || imp["joints"] != json!(1) {
            return Err(format!("inline URDF failed: {imp}"));
        }
        let studio = core.studio.as_ref().ok_or("expected studio materials from URDF")?;
        if studio.assignments.len() < 2 {
            return Err(format!("expected URDF colors applied, got {:?}", studio.assignments));
        }
        Ok(())
    }

    #[test]
    fn so101_is_collision_free_across_motion_sweeps_and_servos() -> Result<(), String> {
        for (servo, preset) in [("sts3215", "pick_and_place"), ("sts3250", "pick_and_place"), ("sts3250", "wave")] {
            let mut core = Core::default();
            core.execute("trigon.robot_build", &json!({ "preset": "so-101", "servo": servo }))?;
            let audit = core.execute("trigon.robot_audit", &json!({ "preset": preset, "servo": servo, "samples": 5 }))?;
            if audit["clear"] != json!(true) || audit["collision_count"] != json!(0) || audit["unchecked_count"] != json!(0) {
                return Err(format!("SO-101 ({servo}, {preset}) failed zero-collision audit: {audit}"));
            }
            // The pairs left unchecked are listed, not only counted: none here.
            if audit["unchecked"] != json!([]) {
                return Err(format!("SO-101 ({servo}, {preset}) lists unchecked pairs: {}", audit["unchecked"]));
            }
            if audit["servo_margin"]["within_rated"] != json!(true) {
                return Err(format!("SO-101 ({servo}, {preset}) exceeded rated servo torque: {}", audit["servo_margin"]));
            }
            let min_z = audit["bounds_mm"]["min"][2].as_f64().unwrap_or(999.0);
            if min_z.abs() > 0.5 {
                return Err(format!("SO-101 ({servo}) not flush on Z=0: min_z={min_z}"));
            }
        }
        Ok(())
    }

    #[test]
    fn microduck_is_collision_free_across_motion_sweeps_and_extremes() -> Result<(), String> {
        for (servo, preset) in [("sts3215", "walk_gait"), ("sts3250", "walk_gait"), ("sts3250", "head_bob"), ("sts3250", "extremes")] {
            let mut core = Core::default();
            core.execute("trigon.robot_build", &json!({ "preset": "microduck", "servo": servo }))?;
            let audit = core.execute("trigon.robot_audit", &json!({ "preset": preset, "servo": servo, "samples": 5 }))?;
            if audit["clear"] != json!(true) || audit["collision_count"] != json!(0) || audit["unchecked_count"] != json!(0) {
                return Err(format!("MicroDuck ({servo}, {preset}) failed zero-collision audit: {audit}"));
            }
            if preset != "extremes" && audit["servo_margin"]["within_rated"] != json!(true) {
                return Err(format!("MicroDuck ({servo}, {preset}) exceeded rated servo torque: {}", audit["servo_margin"]));
            }
            let min_z = audit["bounds_mm"]["min"][2].as_f64().unwrap_or(999.0);
            if min_z.abs() > 0.5 {
                return Err(format!("MicroDuck ({servo}) not flush on Z=0: min_z={min_z}"));
            }
        }
        Ok(())
    }
}
