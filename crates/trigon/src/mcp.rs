//! Trigon's AI MCP server: parametric CAD, procedural robotics & URDF, actuated multibody
//! dynamics, photorealistic studio rendering, and on-device engineering analysis (FEA, CFD,
//! engineering drawings) over MCP `2025-06-18` (stdio and Streamable HTTP).
//!
//! All SolidCraft core CAD tools (`find_commands`, `call_command`, `batch`, `inspect_design`,
//! `measure`, `body_topology`, `screenshot`, …) share the exact same live `Session`, `Looks`
//! (`.trigon` materials & scenes), and `PathScope` with Trigon's dedicated robotics, studio and
//! analysis tools.

use std::collections::HashMap;
use std::io::{BufRead, Write};
use std::net::SocketAddr;
use std::path::Path;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde_json::{Value, json};
use solidcraft_engine::Session;
use solidcraft_engine::doc::render_settings::RenderSetup;
use solidcraft_engine::io::vfs::{self, PathScope};
use solidcraft_engine::schema::ParamCheck;
use solidcraft_mcp::{Backend, BatchCallError, DesignState, Headless, Options};
use solidcraft_mcp_server::{
    Contents, Effect, HttpConfig, Info, PROTOCOL_VERSION, ProgressReporter, Server as McpServer, Tools, image_result, object, string, text_result,
    tool,
};
use trigon_core::robots;
use trigon_render::executor::Looks;
use trigon_studio::{Material, Studio, Target};

/// Maximum incoming MCP request line length (64 MiB, generous for inline URDF XML / batches).
const MAX_LINE_BYTES: usize = 64 << 20;

/// Server identity reported during MCP `initialize`.
const SERVER_INFO: Info = Info { name: "trigon", title: "Trigon CAD & Robotics", version: env!("CARGO_PKG_VERSION"), max_line: MAX_LINE_BYTES };

/// Shared in-process backend so both `solidcraft_mcp::Server` and Trigon's native tools operate
/// on the exact same live `Session`.
struct SharedHeadless(Arc<Mutex<Headless>>);

impl SharedHeadless {
    fn lock_headless(&self) -> Result<std::sync::MutexGuard<'_, Headless>, String> {
        self.0.lock().map_err(|_| "internal error: session lock poisoned".to_string())
    }
}

impl Backend for SharedHeadless {
    fn supports_plugin_tools(&mut self) -> bool {
        self.lock_headless().map(|mut h| h.supports_plugin_tools()).unwrap_or(false)
    }
    fn call(&mut self, method: &str, p: Value) -> Result<Value, String> {
        self.lock_headless()?.call(method, p)
    }
    fn call_batch(&mut self, params: Value) -> Result<Value, BatchCallError> {
        match self.lock_headless() {
            Ok(mut h) => h.call_batch(params),
            Err(e) => Err(BatchCallError::AppRefused(e)),
        }
    }
    fn has_ui(&self) -> bool {
        false
    }
    fn describe(&self) -> String {
        "Trigon headless CAD & robotics session".into()
    }
    fn design_path(&self) -> Option<String> {
        self.lock_headless().ok().and_then(|h| h.design_path())
    }
    fn in_process(&self) -> bool {
        true
    }
    fn param_check(&self) -> ParamCheck {
        self.lock_headless().map(|h| h.param_check()).unwrap_or(ParamCheck::Off)
    }
    fn design_state(&mut self) -> Option<DesignState> {
        self.lock_headless().ok().and_then(|mut h| h.design_state())
    }
    fn step_state(&mut self) -> Option<Arc<solidcraft_engine::step_delta::StepState>> {
        self.lock_headless().ok().and_then(|mut h| h.step_state())
    }
}

/// Names of Trigon's dedicated tools (handled directly on the shared `Session` + `Looks`).
const TRIGON_TOOL_NAMES: &[&str] = &[
    "robot_build",
    "robot_import_urdf",
    "robot_inspect",
    "robot_pose",
    "robot_simulate",
    "robot_audit",
    "robot_export",
    "trigon_look",
    "trigon_render",
    "trigon_analyze",
    "trigon_guide",
];

/// Complete Trigon MCP server (SolidCraft CAD core + Trigon Robotics, Studio & Analysis).
pub struct TrigonServer {
    inner: McpServer<TrigonTools>,
}

impl TrigonServer {
    pub fn new(session: Session, looks: Looks, scope: Option<PathScope>, options: Options) -> Self {
        let mut headless = Headless::new(session);
        if let Ok(host) = crate::batch::render_host_with(looks.clone()) {
            let _ = headless.session.register_render_job_host(host);
        }
        let shared = Arc::new(Mutex::new(headless));
        let mut sc = solidcraft_mcp::Server::new(Box::new(SharedHeadless(Arc::clone(&shared))))
            .with_identity("trigon", "Trigon")
            .with_path_scope(scope.clone())
            .with_options(options);
        // Prime the inner SolidCraft MCP server so delegated calls work immediately after our outer
        // server completes its own MCP initialize handshake with the client.
        let _ = sc.handle(json!({
            "jsonrpc": "2.0",
            "id": 0,
            "method": "initialize",
            "params": {
                "protocolVersion": PROTOCOL_VERSION,
                "capabilities": {},
                "clientInfo": { "name": "trigon-mcp", "version": env!("CARGO_PKG_VERSION") }
            }
        }));
        let _ = sc.handle(json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }));

        let tools = TrigonTools { solidcraft: sc, headless: shared, looks, scope, options };
        Self { inner: McpServer::new(SERVER_INFO, tools) }
    }

    /// Process a single JSON-RPC message (used by unit tests and custom transports).
    pub fn handle(&mut self, msg: Value) -> Option<Value> {
        self.inner.handle(msg)
    }

    /// Serve MCP over newline-delimited JSON-RPC stdio until EOF.
    pub fn serve(&mut self, input: impl BufRead, output: impl Write) -> std::io::Result<()> {
        self.inner.serve(input, output)
    }

    /// Serve MCP over Streamable HTTP (`POST /mcp`, `GET /mcp`, `DELETE /mcp`) on loopback `addr`.
    pub fn serve_http(&mut self, addr: SocketAddr, config: HttpConfig) -> std::io::Result<()> {
        self.inner.serve_http(addr, config)
    }
}

struct TrigonTools {
    solidcraft: solidcraft_mcp::Server,
    headless: Arc<Mutex<Headless>>,
    looks: Looks,
    scope: Option<PathScope>,
    options: Options,
}

impl TrigonTools {
    fn format_json(&self, v: &Value) -> String {
        if self.options.compact { v.to_string() } else { serde_json::to_string_pretty(v).unwrap_or_else(|_| v.to_string()) }
    }

    fn ok_json(&self, v: &Value) -> Value {
        let mut r = text_result(self.format_json(v), false);
        if self.options.structured {
            r["structuredContent"] = json!({ "result": v, "notes": [] });
        }
        r
    }

    fn err(&self, msg: impl Into<String>) -> Value {
        text_result(msg.into(), true)
    }

    fn trigon_tool_defs() -> Vec<Value> {
        vec![
            tool(
                "robot_build",
                "Build Robot",
                "Build a genuinely buildable, 3D-printable articulated robot in one call from a starter preset (`so-101` 6-DOF desktop arm, `microduck` 14-DOF bipedal duck) using exact Feetech `sts3215` (30 kg·cm) or `sts3250` (50 kg·cm CNC aluminum) servo hardware, OR a custom declarative spec (`name`, `links`, `joints`) in mm & degrees with B-rep contours (`rounded_plate`, `disc`, `tapered_arm`, `servo`, `servo_cradle`, `cone`, `torus`, `box`, `cylinder`, `sphere`, `mesh`), PBR materials, joint limits and dynamics. Ready immediately for `robot_pose`, `robot_simulate`, `trigon_render` and `robot_export`.",
                object(
                    json!({
                        "preset": { "type": "string", "enum": ["so-101", "microduck"], "description": "Built-in starter robot preset: `so-101` (6-DOF arm) or `microduck` (14-DOF bipedal duck)." },
                        "servo": { "type": "string", "enum": ["sts3215", "sts3250"], "description": "Feetech serial bus servo hardware: `sts3215` (12V, 30 kg·cm / 2.94 N·m, PA+GF charcoal, 55 g, default) or `sts3250` (12V, 50 kg·cm / 4.90 N·m, CNC anodized aluminum ribbed case, 74.5 g, heavier brackets)." },
                        "name": string("Robot name for a custom declarative spec."),
                        "clear": { "type": "boolean", "description": "Start from a clean empty document first (default false)." },
                        "grounded": { "type": "boolean", "description": "Ground the root link so moving chains simulate cleanly (default true)." },
                        "scale": { "type": "number", "description": "Uniform scale factor 0.05..=20 (default 1.0)." },
                        "origin": { "type": "array", "description": "Root link world position [x, y, z] mm (custom spec)." },
                        "rpy": { "type": "array", "description": "Root link world orientation [roll, pitch, yaw] deg (custom spec)." },
                        "base_dir": string("Optional directory for resolving mesh part files in a custom spec."),
                        "links": { "type": "array", "description": "Custom links: [{name, material?, color?: [r,g,b,a?], parts: [{kind: box|cylinder|cone|torus|sphere|rounded_plate|disc|tapered_arm|servo|servo_cradle|mesh, size?|radius?|length?|c2c?|r_a?|r_b?|thickness?|model?|file?, origin?: [x,y,z], rpy?: [r,p,y], material?, color?}]}]." },
                        "joints": { "type": "array", "description": "Custom joints: [{name, type?: revolute|continuous|prismatic|fixed|planar|ball, parent, child, origin: [x,y,z], rpy?: [r,p,y], axis?: [x,y,z], limits?: [lo, hi] (deg/mm), effort?, velocity?, damping?, friction?}]." }
                    }),
                    &[],
                ),
                Effect::Edits,
            ),
            tool(
                "robot_import_urdf",
                "Import URDF Robot",
                "Import a ROS URDF robot from a `.urdf` file `path` or inline `xml` string. Supports multiple visual meshes per link, `<mesh scale>`, root & inline `<material><color rgba>` PBR appearances, `<limit lower upper effort velocity>` and `<dynamics damping friction>`.",
                object(
                    json!({
                        "path": string("Path to a .urdf file (checked against allowed paths)."),
                        "xml": string("Inline URDF XML string (<robot>...</robot>)."),
                        "base_dir": string("Optional folder beside mesh files when using inline `xml`."),
                        "grounded": { "type": "boolean", "description": "Ground the root link (default true)." },
                        "clear": { "type": "boolean", "description": "Start a new empty document before importing (default false)." }
                    }),
                    &[],
                ),
                Effect::Files,
            ),
            tool(
                "robot_inspect",
                "Inspect Robot",
                "Inspect the active robot's kinematic tree: links, occurrences, grounded flags, joints (current values, units, limits, dynamics), DOF count, and total assembly mass & inertia properties.",
                object(json!({}), &[]),
                Effect::ReadOnly,
            ),
            tool(
                "robot_pose",
                "Pose Robot (FK / IK)",
                "Pose the robot by driving one or more joints by name (`values: {joint: deg_or_mm}`) and/or solving inverse kinematics (`reach: {link, target: [x, y, z]}`) to move an end-effector link to a 3D target point in mm.",
                object(
                    json!({
                        "values": { "type": "object", "description": "Forward kinematics map `{joint_name: angle_deg_or_mm}`." },
                        "reach": { "type": "object", "description": "Inverse kinematics `{link, target: [x,y,z], at?, z?, axis?, joints?}`." }
                    }),
                    &[],
                ),
                Effect::Edits,
            ),
            tool(
                "robot_simulate",
                "Simulate Robot Dynamics",
                "Run multibody rigid-body dynamics on the active robot with named motion presets (`auto`, `pick_and_place`, `walk_gait`, `wave`, `head_bob`, `gravity_drop`) or explicit `drives` and `forces` (motors, springs, loads). Returns peak & RMS joint torques (N·m), power (W), end-stop impacts, energy, constraint residual, sampled frames, and optionally renders an animated PNG (`animate_apng`).",
                object(
                    json!({
                        "preset": { "type": "string", "enum": ["auto", "gravity_drop", "wave", "pick_and_place", "walk_gait", "head_bob"], "description": "Motion preset (`auto` picks `pick_and_place` for arms, `walk_gait` for bipeds, `wave` otherwise)." },
                        "duration": { "type": "number", "description": "Simulation duration in seconds (default 2.0)." },
                        "frames": { "type": "integer", "description": "Number of output samples (default 40)." },
                        "step": { "type": "number", "description": "Fixed RK4 step in seconds (default 0.001; use 0.002 for fast 14-DOF bipeds)." },
                        "gravity": { "description": "Boolean (default true = [0,0,-9806.65] mm/s²) or custom [gx, gy, gz] mm/s²." },
                        "drives": { "type": "array", "description": "Explicit `motion.simulate` drives: [{joint, profile: {type: constant|linear|ramp|harmonic|table, ...}}]." },
                        "forces": { "type": "array", "description": "Explicit `motion.simulate` force elements (motor, joint_spring, spring, load)." },
                        "use_joint_dynamics": { "type": "boolean", "description": "Apply joint damping from `joint.dynamics` (default true when actuated)." },
                        "include_reactions": { "type": "boolean", "description": "Compute joint reaction forces & torques (default true)." },
                        "return_frames": { "type": "boolean", "description": "Include sampled joint trajectories in the JSON reply (default false for compact output; peak/RMS summary is always returned)." },
                        "max_frames": { "type": "integer", "description": "Cap returned frames when `return_frames: true` (default 20)." },
                        "animate_apng": string("Optional output `.png` path to render keyframes of the simulated motion into an animated PNG (APNG)."),
                        "animate_frames": { "type": "integer", "description": "Keyframes to render into `animate_apng` (default 12, max 60)." },
                        "animate_preview": { "type": "boolean", "description": "Use fast CPU preview for `animate_apng` frames (default true; false uses GPU path tracer)." }
                    }),
                    &[],
                ),
                Effect::ReadOnly,
            ),
            tool(
                "robot_audit",
                "Audit Robot Clearance & Servo Margin",
                "Run an exact 3D B-rep interference & clearance audit across robot links at rest and optionally across a swept motion preset (`auto`, `pick_and_place`, `walk_gait`, `head_bob`, `wave`, or `extremes`). Reports exact inter-link overlap volumes (mm³), bounding box/grounding, and peak torque margin against Feetech `sts3215` or `sts3250` limits without altering the design.",
                object(
                    json!({
                        "preset": { "type": "string", "enum": ["rest", "auto", "pick_and_place", "walk_gait", "head_bob", "wave", "extremes"], "description": "Poses to audit (default `rest`; motion presets check keyframes along the trajectory; `extremes` sweeps joint limits)." },
                        "samples": { "type": "integer", "description": "Number of keyframes to audit when `preset` is a motion preset (default 5, max 20)." },
                        "min_volume": { "type": "number", "description": "Minimum overlap volume in mm³ counted as a collision (default 0.05)." },
                        "include_internal": { "type": "boolean", "description": "Also check intra-link body pairs inside the same component (default false)." },
                        "servo": { "type": "string", "enum": ["sts3215", "sts3250"], "description": "Optional servo model to report torque safety margin against rated & stall specs." }
                    }),
                    &[],
                ),
                Effect::ReadOnly,
            ),
            tool(
                "robot_export",
                "Export Robot (URDF / MJCF / SDF)",
                "Export the current robot assembly with its STL meshes, joints, limits and dynamics to URDF (ROS/Isaac), MJCF (MuJoCo XML), or SDF (Gazebo model folder).",
                object(
                    json!({
                        "format": { "type": "string", "enum": ["urdf", "mjcf", "sdf"], "description": "Output robotics format." },
                        "path": string("Destination file (.urdf / .xml) or folder (sdf), within allowed paths."),
                        "quality": { "type": "string", "enum": ["standard", "fine", "finest"], "description": "Mesh tessellation quality (default standard)." },
                        "pose": { "type": "string", "enum": ["current", "reference"], "description": "For MJCF: export at `current` joint angles or `reference` zero pose." },
                        "static": { "type": "boolean", "description": "For SDF: whether model is static (default false for dynamic robots)." }
                    }),
                    &["format", "path"],
                ),
                Effect::Files,
            ),
            tool(
                "trigon_look",
                "Studio Materials, Lighting & Document",
                "Manage Trigon Studio appearances, lighting, render camera, and `.trigon` saves. Supports listing Trigon's PBR material library, assigning library or custom RGBA materials to bodies/faces, picking lighting presets (`studio`, `softbox`, `sunset`, `overcast`, `dark`), setting focal length & depth of field, and saving `.trigon` files.",
                object(
                    json!({
                        "action": { "type": "string", "enum": ["list_materials", "inspect", "assign", "unassign", "lighting", "camera", "save"], "description": "Studio action to perform." },
                        "category": string("Filter for `list_materials` (plastic, metal, glass, wood, stone, fabric, leather, rubber, paint, ceramic, light)."),
                        "body": string("Target body name for `assign` / `unassign`."),
                        "face": { "type": "integer", "description": "Optional face index on `body` for face-level material override." },
                        "material": string("Library material id (e.g. `aluminium-brushed`, `plastic-orange-matte`, `rubber-black`)."),
                        "color": { "type": "array", "description": "Custom sRGB [r, g, b] or [r, g, b, a] in 0..=1 when not using a library id." },
                        "metallic": { "type": "number", "description": "Custom material metallic 0..=1 (default 0.05)." },
                        "roughness": { "type": "number", "description": "Custom material roughness 0..=1 (default 0.4)." },
                        "preset": string("Lighting preset: studio, softbox, sunset, overcast, dark."),
                        "exposure": { "type": "number", "description": "Exposure compensation in EV (-5..=5)." },
                        "focal_mm": { "type": "number", "description": "Render camera 35mm-equivalent focal length in mm (12..=300)." },
                        "f_stop": { "type": "number", "description": "Depth-of-field f-stop (e.g. 2.8, 5.6; omit or 0 for pinhole)." },
                        "focus_distance_mm": { "type": "number", "description": "Depth-of-field focus distance in mm." },
                        "path": string("Output `.trigon` file path for `action: \"save\"`.")
                    }),
                    &["action"],
                ),
                Effect::Files,
            ),
            tool(
                "trigon_render",
                "Studio Path-Traced Render",
                "Render the active design or robot with Trigon's studio materials and lighting using the GPU path tracer (or fast CPU `preview: true`). Returns the rendered PNG inline as an image for visual inspection and optionally saves it to `out`.",
                object(
                    json!({
                        "width": { "type": "integer", "description": "Image width in pixels (default 800, max 2048)." },
                        "height": { "type": "integer", "description": "Image height in pixels (default 600, max 2048)." },
                        "samples": { "type": "integer", "description": "Path-traced samples per pixel (default 48)." },
                        "preview": { "type": "boolean", "description": "Fast CPU preview instead of GPU path tracing (default false)." },
                        "transparent": { "type": "boolean", "description": "Transparent PNG background (default false)." },
                        "out": string("Optional output `.png` file path (checked against allowed paths).")
                    }),
                    &[],
                ),
                Effect::Files,
            ),
            tool(
                "trigon_analyze",
                "Engineering Analysis (FEA, CFD, Drawings)",
                "Run Trigon's on-device engineering analyses on the active design: `faces` (inspect face indices/normals/areas), `stress` (voxel FEA static stress & safety factor), `flow` (lattice-Boltzmann wind tunnel drag/lift/Re), or `drawing` (export orthographic + iso engineering drawing as SVG/PDF/DXF).",
                object(
                    json!({
                        "mode": { "type": "string", "enum": ["faces", "stress", "flow", "drawing"], "description": "Analysis mode." },
                        "body": string("Body name for `faces` or `stress`."),
                        "fix": { "type": "array", "description": "Fixed face indices for `stress`, e.g. [0, 2]." },
                        "forces": { "type": "array", "description": "Force loads for `stress`: [{face: 1, vector: [0, 0, -50]}] in Newtons." },
                        "pressures": { "type": "array", "description": "Pressure loads for `stress`: [{face: 1, mpa: 2.0}] in MPa." },
                        "material": string("Structural material for `stress` (steel, stainless, aluminium, titanium, abs, pla, nylon)."),
                        "elements": { "type": "integer", "description": "Target voxel count for `stress` (default 12000)." },
                        "velocity": { "type": "array", "description": "Freestream velocity [vx, vy, vz] in m/s for `flow`." },
                        "fluid": { "type": "string", "enum": ["air", "water"], "description": "Fluid for `flow` (default air)." },
                        "cells": { "type": "integer", "description": "Grid cell count across longest side for `flow` (default 64)." },
                        "flow_times": { "type": "number", "description": "Flow-through times to simulate for `flow` (default 4.0)." },
                        "out": string("Output `.svg`, `.pdf`, or `.dxf` file path for `drawing`."),
                        "sheet": string("Drawing sheet size: A4, A3, A2, A1, A0, ANSI-A..ANSI-E (default A3)."),
                        "title": string("Title block text for `drawing`.")
                    }),
                    &["mode"],
                ),
                Effect::Files,
            ),
            tool(
                "trigon_guide",
                "Trigon AI Building Guide",
                "Get concise reference workflows and copy-paste JSON schemas for Trigon CAD, procedural robot design, SO-101, MicroDuck, URDF import/export, actuated dynamics simulation, and studio rendering.",
                object(
                    json!({
                        "topic": { "type": "string", "enum": ["overview", "robotics", "so-101", "microduck", "urdf", "simulation", "looks", "cad"], "description": "Guide topic (default `overview`)." }
                    }),
                    &[],
                ),
                Effect::ReadOnly,
            ),
        ]
    }

    fn call_trigon_tool(&mut self, name: &str, args: &Value) -> Value {
        let res = match name {
            "robot_build" => self.tool_robot_build(args),
            "robot_import_urdf" => self.tool_robot_import_urdf(args),
            "robot_inspect" => self.tool_robot_inspect(),
            "robot_pose" => self.tool_robot_pose(args),
            "robot_simulate" => self.tool_robot_simulate(args),
            "robot_audit" => {
                let mut h = match self.headless.lock() {
                    Ok(g) => g,
                    Err(_) => return self.err("session lock poisoned"),
                };
                robots::audit_robot(&mut h.session, args)
            }
            "robot_export" => self.tool_robot_export(args),
            "trigon_look" => self.tool_look(args),
            "trigon_render" => return self.tool_render(args),
            "trigon_analyze" => self.tool_analyze(args),
            "trigon_guide" => Ok(
                json!({ "topic": args.get("topic").and_then(Value::as_str).unwrap_or("overview"), "guide": guide_text(args.get("topic").and_then(Value::as_str).unwrap_or("overview")) }),
            ),
            _ => Err(format!("unknown Trigon tool `{name}`")),
        };
        match res {
            Ok(v) => self.ok_json(&v),
            Err(e) => self.err(e),
        }
    }

    fn with_session_and_studio<R>(&self, f: impl FnOnce(&mut Session, &mut Studio) -> Result<R, String>) -> Result<R, String> {
        let mut h = self.headless.lock().map_err(|_| "session lock poisoned".to_string())?;
        // Clone Studio out before running engine commands: `file.new` triggers `TrigonFiles::reset`
        // which acquires `self.looks.write()`, so we must not hold the RwLock across `session.execute`.
        let mut studio = self.looks.read().map_err(|_| "looks lock poisoned".to_string())?.clone().unwrap_or_default();
        let res = f(&mut h.session, &mut studio);
        if res.is_ok()
            && let Ok(mut guard) = self.looks.write()
        {
            *guard = Some(studio);
        }
        res
    }

    fn tool_robot_build(&self, args: &Value) -> Result<Value, String> {
        vfs::scoped(self.scope.clone(), || self.with_session_and_studio(|session, studio| robots::build_robot(session, studio, args)))
    }

    fn tool_robot_import_urdf(&self, args: &Value) -> Result<Value, String> {
        vfs::scoped(self.scope.clone(), || {
            // Enforce PathScope explicitly on `.urdf` file reads before handing off to `robots::import_urdf`.
            let mut checked_args = args.clone();
            if args.get("xml").is_none()
                && let Some(path) = args.get("path").and_then(Value::as_str)
            {
                let bytes = vfs::read(path, 16 * 1024 * 1024).map_err(|e| format!("{path}: {e}"))?;
                let xml = String::from_utf8(bytes).map_err(|e| format!("{path}: invalid UTF-8 ({e})"))?;
                if let Some(obj) = checked_args.as_object_mut() {
                    obj.insert("xml".into(), json!(xml));
                    if !obj.contains_key("base_dir")
                        && let Some(parent) = Path::new(path).parent()
                    {
                        obj.insert("base_dir".into(), json!(parent.to_string_lossy()));
                    }
                }
            }
            self.with_session_and_studio(|session, studio| robots::import_urdf(session, studio, &checked_args))
        })
    }

    fn tool_robot_inspect(&self) -> Result<Value, String> {
        let mut h = self.headless.lock().map_err(|_| "session lock poisoned".to_string())?;
        robots::inspect_robot(&mut h.session)
    }

    fn tool_robot_pose(&self, args: &Value) -> Result<Value, String> {
        let mut h = self.headless.lock().map_err(|_| "session lock poisoned".to_string())?;
        let mut driven = Vec::new();
        if let Some(values) = args.get("values").and_then(Value::as_object) {
            for (joint, val) in values {
                h.session.execute("joint.drive", &json!({ "joint": joint, "value": val })).map_err(|e| format!("joint `{joint}`: {e}"))?;
                driven.push(joint.clone());
            }
        }
        let reach_reply =
            if let Some(reach) = args.get("reach").filter(|v| v.is_object()) { Some(robots::reach_robot(&mut h.session, reach)?) } else { None };
        if driven.is_empty() && reach_reply.is_none() {
            return Err("robot_pose needs `values: {joint: value}` and/or `reach: {link, target: [x,y,z]}`".into());
        }
        Ok(json!({ "driven": driven, "reach": reach_reply }))
    }

    fn tool_robot_simulate(&self, args: &Value) -> Result<Value, String> {
        let mut sim_args = args.clone();
        if sim_args.get("preset").is_none()
            && sim_args.get("drives").is_none()
            && sim_args.get("forces").is_none()
            && let Some(obj) = sim_args.as_object_mut()
        {
            obj.insert("preset".into(), json!("auto"));
        }
        if sim_args.get("frames").is_none()
            && let Some(obj) = sim_args.as_object_mut()
        {
            obj.insert("frames".into(), json!(40));
        }
        let mut out = {
            let mut h = self.headless.lock().map_err(|_| "session lock poisoned".to_string())?;
            robots::simulate_robot(&mut h.session, &sim_args)?
        };

        // Optional animated PNG of the simulated motion, preserving the robot's original rest pose.
        if let Some(apng_path) = args.get("animate_apng").and_then(Value::as_str) {
            let frames = out["frames"].as_array().cloned().unwrap_or_default();
            if frames.is_empty() {
                return Err("simulation produced no frames to animate".into());
            }
            let n_render = args.get("animate_frames").and_then(Value::as_u64).unwrap_or(12).clamp(2, 60) as usize;
            let preview = args.get("animate_preview").and_then(Value::as_bool).unwrap_or(true);
            let apng_bytes = self.render_simulation_apng(&frames, n_render, preview)?;
            vfs::scoped(self.scope.clone(), || vfs::write(apng_path, &apng_bytes)).map_err(|e| format!("{apng_path}: {e}"))?;
            if let Some(obj) = out.as_object_mut() {
                obj.insert("animate_apng".into(), json!(apng_path));
                obj.insert("animated_frames".into(), json!(n_render));
            }
        }

        // Keep responses token-lean unless caller explicitly asks for trajectory frames.
        let return_frames = args.get("return_frames").and_then(Value::as_bool).unwrap_or(false);
        let max_frames = args.get("max_frames").and_then(Value::as_u64).unwrap_or(20).clamp(1, 500) as usize;
        if let Some(obj) = out.as_object_mut() {
            let total_frames = obj.get("frames").and_then(Value::as_array).map_or(0, Vec::len);
            obj.insert("frame_count".into(), json!(total_frames));
            if !return_frames {
                obj.remove("frames");
            } else if let Some(arr) = obj.get_mut("frames").and_then(Value::as_array_mut)
                && arr.len() > max_frames
            {
                let step = arr.len() as f64 / max_frames as f64;
                let sampled: Vec<Value> = (0..max_frames).filter_map(|i| arr.get((i as f64 * step) as usize).cloned()).collect();
                *arr = sampled;
            }
        }
        Ok(out)
    }

    fn render_simulation_apng(&self, frames: &[Value], count: usize, preview: bool) -> Result<Vec<u8>, String> {
        let mut h = self.headless.lock().map_err(|_| "session lock poisoned".to_string())?;
        // Capture current rest joint angles so we leave the design untouched afterwards.
        let jlist = h.session.execute("joint.list", &json!({ "quiet": true })).map_err(|e| e.to_string())?;
        let rest_pose: HashMap<String, f64> = jlist["joints"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|j| {
                let name = j["name"].as_str()?.to_string();
                let val = j["values"].as_array()?.first()?["value"].as_f64()?;
                Some((name, val))
            })
            .collect();

        let studio = self.looks.read().ok().and_then(|l| l.clone());
        let first_scene = solidcraft_engine::product_scene::extract(&h.session).map_err(|e| e.to_string())?;
        let camera = match crate::batch::saved_camera(&h.session, studio.as_ref()) {
            Some(c) => c,
            None => {
                let mut c = RenderSetup::default().camera;
                c.fit(&solidcraft_engine::render::view_bounds(&first_scene.bounds));
                c
            }
        };
        let background = RenderSetup::default().background;
        let tmp_dir = std::env::temp_dir().join(format!("trigon-mcp-sim-{}", std::process::id()));
        std::fs::create_dir_all(&tmp_dir).map_err(|e| e.to_string())?;
        let mut png_paths = Vec::with_capacity(count);
        let render_res = (|| -> Result<Vec<u8>, String> {
            for i in 0..count {
                let idx = if count <= 1 { 0 } else { (i * (frames.len().saturating_sub(1))) / (count - 1) };
                if let Some(vals) = frames.get(idx).and_then(|f| f["values"].as_object()) {
                    for (jname, v) in vals {
                        let _ = h.session.execute("joint.drive", &json!({ "joint": jname, "value": v }));
                    }
                }
                let scene = solidcraft_engine::product_scene::extract(&h.session).map_err(|e| e.to_string())?;
                let req = crate::batch::image_request(camera, 480, 360, background, false);
                let png = crate::batch::render_png(scene, req, Some(16), preview, self.looks.clone(), Duration::from_secs(120))?;
                let frame_path = tmp_dir.join(format!("frame_{:04}.png", i + 1));
                std::fs::write(&frame_path, &png).map_err(|e| e.to_string())?;
                png_paths.push(frame_path);
            }
            let apng_tmp = tmp_dir.join("sim.png");
            crate::animate::write_apng(&png_paths, 12, &apng_tmp)?;
            std::fs::read(&apng_tmp).map_err(|e| e.to_string())
        })();
        // Always restore the original joint pose and clean up temporary files.
        for (jname, v) in rest_pose {
            let _ = h.session.execute("joint.drive", &json!({ "joint": jname, "value": v }));
        }
        let _ = std::fs::remove_dir_all(&tmp_dir);
        render_res
    }

    fn tool_robot_export(&self, args: &Value) -> Result<Value, String> {
        let fmt = args.get("format").and_then(Value::as_str).ok_or("robot_export needs `format`: urdf, mjcf, or sdf")?;
        let path = args.get("path").and_then(Value::as_str).ok_or("robot_export needs `path`")?;
        let mut req = json!({ "path": path });
        if let Some(q) = args.get("quality").and_then(Value::as_str) {
            req["quality"] = json!(q);
        }
        let cmd = match fmt {
            "urdf" => "file.export_urdf",
            "mjcf" => {
                if let Some(pose) = args.get("pose").and_then(Value::as_str) {
                    req["pose"] = json!(pose);
                }
                "file.export_mjcf"
            }
            "sdf" => {
                req["static"] = json!(args.get("static").and_then(Value::as_bool).unwrap_or(false));
                "file.export_sdf"
            }
            other => return Err(format!("unknown format `{other}` (use urdf, mjcf, or sdf)")),
        };
        vfs::scoped(self.scope.clone(), || {
            let mut h = self.headless.lock().map_err(|_| "session lock poisoned".to_string())?;
            h.session.execute(cmd, &req).map_err(|e| e.to_string())
        })
    }

    fn tool_look(&self, args: &Value) -> Result<Value, String> {
        let action = args.get("action").and_then(Value::as_str).ok_or("trigon_look needs `action`")?;
        match action {
            "list_materials" => {
                let cat = args.get("category").and_then(Value::as_str);
                let items: Vec<Value> = trigon_studio::material::library()
                    .into_iter()
                    .filter(|m| cat.is_none_or(|c| trigon_studio::material::category_of(&m.id) == c))
                    .map(|m| json!({ "id": m.id, "name": m.name, "category": trigon_studio::material::category_of(&m.id), "metallic": m.metallic, "roughness": m.roughness }))
                    .collect();
                Ok(json!({ "categories": trigon_studio::material::CATEGORIES, "count": items.len(), "materials": items }))
            }
            "inspect" => {
                let guard = self.looks.read().map_err(|_| "looks lock poisoned".to_string())?;
                let studio = guard.clone().unwrap_or_default();
                serde_json::to_value(studio).map_err(|e| e.to_string())
            }
            "assign" => {
                let body = args.get("body").and_then(Value::as_str).ok_or("assign needs `body`")?;
                let target = match args.get("face").and_then(Value::as_u64) {
                    Some(f) => Target::Face { body: body.to_owned(), face: f as u32 },
                    None => Target::Body { body: body.to_owned() },
                };
                let mut guard = self.looks.write().map_err(|_| "looks lock poisoned".to_string())?;
                let studio = guard.get_or_insert_with(Studio::default);
                let mat_id = if let Some(id) = args.get("material").and_then(Value::as_str) {
                    if let Some(m) = trigon_studio::material::library().into_iter().find(|m| m.id == id) {
                        studio.adopt(&m)
                    } else if studio.materials.iter().any(|m| m.id == id) {
                        id.to_owned()
                    } else {
                        return Err(format!("unknown material `{id}` (call trigon_look with action:\"list_materials\")"));
                    }
                } else if let Some(c) = args.get("color").and_then(Value::as_array) {
                    if c.len() != 3 && c.len() != 4 {
                        return Err("`color` must be [r, g, b] or [r, g, b, a] in 0..=1".into());
                    }
                    let r = c[0].as_f64().ok_or("color must be numbers")? as f32;
                    let g = c[1].as_f64().ok_or("color must be numbers")? as f32;
                    let b = c[2].as_f64().ok_or("color must be numbers")? as f32;
                    let a = c.get(3).and_then(Value::as_f64).unwrap_or(1.0) as f32;
                    let id = format!("custom-{:02x}{:02x}{:02x}{:02x}", (r * 255.0) as u8, (g * 255.0) as u8, (b * 255.0) as u8, (a * 255.0) as u8);
                    let mat = Material {
                        id: id.clone(),
                        name: format!("Custom {id}"),
                        base_color: trigon_core::urdf::srgb_to_linear([r, g, b]),
                        metallic: args.get("metallic").and_then(Value::as_f64).unwrap_or(0.05) as f32,
                        roughness: args.get("roughness").and_then(Value::as_f64).unwrap_or(0.4) as f32,
                        ior: 1.5,
                        clearcoat: 0.0,
                        clearcoat_roughness: 0.03,
                        transmission: if a < 0.98 { (1.0 - a).clamp(0.0, 0.95) } else { 0.0 },
                        emission: [0.0; 3],
                        texture: None,
                    };
                    mat.check().map_err(|e| e.to_string())?;
                    studio.adopt(&mat)
                } else {
                    return Err("assign needs `material` (library id) or `color` ([r,g,b])".into());
                };
                studio.assign(target, &mat_id);
                Ok(json!({ "assigned": mat_id, "body": body, "face": args.get("face") }))
            }
            "unassign" => {
                let body = args.get("body").and_then(Value::as_str).ok_or("unassign needs `body`")?;
                let target = match args.get("face").and_then(Value::as_u64) {
                    Some(f) => Target::Face { body: body.to_owned(), face: f as u32 },
                    None => Target::Body { body: body.to_owned() },
                };
                let mut guard = self.looks.write().map_err(|_| "looks lock poisoned".to_string())?;
                if let Some(studio) = guard.as_mut() {
                    studio.unassign(&target);
                }
                Ok(json!({ "unassigned": body }))
            }
            "lighting" => {
                let mut guard = self.looks.write().map_err(|_| "looks lock poisoned".to_string())?;
                let studio = guard.get_or_insert_with(Studio::default);
                let scene = studio.scene_mut();
                if let Some(preset) = args.get("preset").and_then(Value::as_str) {
                    if !trigon_render::env::Environment::PRESETS.contains(&preset) {
                        return Err(format!("unknown lighting preset `{preset}` ({})", trigon_render::env::Environment::PRESETS.join(", ")));
                    }
                    scene.lighting.preset = preset.to_owned();
                }
                if let Some(exp) = args.get("exposure").and_then(Value::as_f64) {
                    scene.exposure_ev = exp as f32;
                }
                scene.check().map_err(|e| e.to_string())?;
                Ok(json!({ "lighting": scene.lighting.preset, "exposure_ev": scene.exposure_ev }))
            }
            "camera" => {
                let mut guard = self.looks.write().map_err(|_| "looks lock poisoned".to_string())?;
                let studio = guard.get_or_insert_with(Studio::default);
                let scene = studio.scene_mut();
                if let Some(focal) = args.get("focal_mm").and_then(Value::as_f64) {
                    let cam = scene.camera.get_or_insert_with(|| {
                        let c = RenderSetup::default().camera;
                        trigon_studio::Camera {
                            target: [c.target.x, c.target.y, c.target.z],
                            yaw: c.yaw,
                            pitch: c.pitch,
                            distance: c.distance,
                            fov: c.fov,
                            roll: c.roll,
                        }
                    });
                    cam.fov = (12.0 / focal.clamp(12.0, 300.0)).atan() * 2.0;
                }
                if let Some(fstop) = args.get("f_stop").and_then(Value::as_f64) {
                    if fstop <= 0.0 {
                        scene.depth_of_field = None;
                    } else {
                        let dist = args.get("focus_distance_mm").and_then(Value::as_f64).unwrap_or(0.0);
                        scene.depth_of_field = Some(trigon_studio::DepthOfField { f_stop: fstop, focus_mm: dist });
                    }
                }
                scene.check().map_err(|e| e.to_string())?;
                Ok(json!({ "camera": scene.camera, "depth_of_field": scene.depth_of_field }))
            }
            "save" => {
                let path = args.get("path").and_then(Value::as_str).ok_or("save needs `path` ending in `.trigon`")?;
                vfs::scoped(self.scope.clone(), || {
                    let h = self.headless.lock().map_err(|_| "session lock poisoned".to_string())?;
                    let design = solidcraft_engine::io::write_design(&h.session.doc).map_err(|e| e.to_string())?;
                    let studio = self.looks.read().map_err(|_| "looks lock poisoned".to_string())?.clone().unwrap_or_default();
                    let bytes = trigon_studio::Document { design, studio }.to_bytes().map_err(|e| e.to_string())?;
                    vfs::write(path, &bytes).map_err(|e| format!("{path}: {e}"))?;
                    Ok(json!({ "saved": path, "bytes": bytes.len() }))
                })
            }
            other => Err(format!("unknown trigon_look action `{other}`")),
        }
    }

    fn tool_render(&self, args: &Value) -> Value {
        let width = args.get("width").and_then(Value::as_u64).unwrap_or(800).clamp(64, 2048) as u32;
        let height = args.get("height").and_then(Value::as_u64).unwrap_or(600).clamp(64, 2048) as u32;
        let samples = args.get("samples").and_then(Value::as_u64).map(|s| s.clamp(1, 512) as u32);
        let preview = args.get("preview").and_then(Value::as_bool).unwrap_or(false);
        let transparent = args.get("transparent").and_then(Value::as_bool).unwrap_or(false);

        let rendered = (|| -> Result<(Vec<u8>, Value), String> {
            let (scene, camera) = {
                let mut h = self.headless.lock().map_err(|_| "session lock poisoned".to_string())?;
                let _ = h.session.execute("render.scene", &json!({}));
                let scene = solidcraft_engine::product_scene::extract(&h.session).map_err(|e| e.to_string())?;
                if scene.meshes.is_empty() {
                    return Err("nothing visible to render".into());
                }
                let studio = self.looks.read().ok().and_then(|l| l.clone());
                let camera = match crate::batch::saved_camera(&h.session, studio.as_ref()) {
                    Some(c) => c,
                    None => {
                        let mut c = RenderSetup::default().camera;
                        c.fit(&solidcraft_engine::render::view_bounds(&scene.bounds));
                        c
                    }
                };
                (scene, camera)
            };
            let req = crate::batch::image_request(camera, width, height, RenderSetup::default().background, transparent);
            let png = crate::batch::render_png(scene, req, samples.or(Some(48)), preview, self.looks.clone(), Duration::from_secs(300))?;
            if let Some(out) = args.get("out").and_then(Value::as_str) {
                vfs::scoped(self.scope.clone(), || vfs::write(out, &png)).map_err(|e| format!("{out}: {e}"))?;
            }
            let meta = json!({
                "width": width,
                "height": height,
                "mode": if preview { "preview" } else { "path_trace" },
                "samples": if preview { Value::Null } else { json!(samples.unwrap_or(48)) },
                "bytes": png.len(),
                "out": args.get("out"),
            });
            Ok((png, meta))
        })();

        match rendered {
            Ok((png, meta)) => image_result(&png, "image/png", self.format_json(&meta)),
            Err(e) => self.err(e),
        }
    }

    fn tool_analyze(&self, args: &Value) -> Result<Value, String> {
        let mode = args.get("mode").and_then(Value::as_str).ok_or("trigon_analyze needs `mode`: faces, stress, flow, or drawing")?;
        match mode {
            "faces" => {
                let body = args.get("body").and_then(Value::as_str).ok_or("faces needs `body`")?;
                let h = self.headless.lock().map_err(|_| "session lock poisoned".to_string())?;
                let part = crate::analysis::part_named(&h.session, body)?;
                let faces = crate::analysis::faces(&part);
                Ok(json!({ "body": body, "face_count": faces.len(), "faces": faces }))
            }
            "stress" => {
                let body = args.get("body").and_then(Value::as_str).ok_or("stress needs `body`")?;
                let mat_name = args.get("material").and_then(Value::as_str).unwrap_or("aluminium");
                let material = crate::analysis::sim_material(mat_name)?;
                let fix: Vec<u32> = args
                    .get("fix")
                    .and_then(Value::as_array)
                    .ok_or("stress needs `fix`: [face_indices]")?
                    .iter()
                    .filter_map(Value::as_u64)
                    .map(|f| f as u32)
                    .collect();
                if fix.is_empty() {
                    return Err("stress needs at least one fixed face in `fix`".into());
                }
                let mut loads = Vec::new();
                for f in args.get("forces").and_then(Value::as_array).into_iter().flatten() {
                    let face = f["face"].as_u64().ok_or("each force needs integer `face`")? as u32;
                    let vec = f["vector"].as_array().ok_or("each force needs `vector`: [fx, fy, fz] N")?;
                    if vec.len() != 3 {
                        return Err("force `vector` needs 3 numbers".into());
                    }
                    let v = [vec[0].as_f64().ok_or("force number")?, vec[1].as_f64().ok_or("force number")?, vec[2].as_f64().ok_or("force number")?];
                    loads.push(trigon_sim::Load::Force { faces: vec![face], force: v });
                }
                for pr in args.get("pressures").and_then(Value::as_array).into_iter().flatten() {
                    let face = pr["face"].as_u64().ok_or("each pressure needs integer `face`")? as u32;
                    let mpa = pr["mpa"].as_f64().ok_or("each pressure needs numeric `mpa`")?;
                    loads.push(trigon_sim::Load::Pressure { faces: vec![face], pressure: mpa });
                }
                if loads.is_empty() {
                    return Err("stress needs at least one load in `forces` or `pressures`".into());
                }
                let elements = args.get("elements").and_then(Value::as_u64).unwrap_or(12_000).clamp(500, 100_000) as usize;
                let part = {
                    let h = self.headless.lock().map_err(|_| "session lock poisoned".to_string())?;
                    crate::analysis::part_named(&h.session, body)?
                };
                let mut study = trigon_sim::Study::new(material, fix, loads);
                study.resolution = trigon_sim::Resolution::TargetElements(elements);
                let cancel = AtomicBool::new(false);
                let r = crate::analysis::stress(&part, &study, &cancel)?;
                Ok(json!({
                    "body": body,
                    "material": mat_name,
                    "max_von_mises_mpa": r.max_von_mises,
                    "max_displacement_mm": r.max_displacement,
                    "safety_factor": r.safety_factor,
                    "elements": r.element_count,
                }))
            }
            "flow" => {
                let vel = args.get("velocity").and_then(Value::as_array).ok_or("flow needs `velocity`: [vx, vy, vz] m/s")?;
                if vel.len() != 3 {
                    return Err("flow `velocity` needs 3 numbers".into());
                }
                let v =
                    [vel[0].as_f64().ok_or("velocity number")?, vel[1].as_f64().ok_or("velocity number")?, vel[2].as_f64().ok_or("velocity number")?];
                let fluid_name = args.get("fluid").and_then(Value::as_str).unwrap_or("air");
                let fluid = crate::analysis::fluid(fluid_name)?;
                let cells = args.get("cells").and_then(Value::as_u64).unwrap_or(64).clamp(16, 160) as u32;
                let flow_times = args.get("flow_times").and_then(Value::as_f64).unwrap_or(4.0).clamp(0.5, 30.0);
                let part = {
                    let h = self.headless.lock().map_err(|_| "session lock poisoned".to_string())?;
                    crate::analysis::merged(&crate::analysis::parts(&h.session)?)
                };
                let mut case = trigon_flow::Case::new(fluid, v);
                case.resolution = trigon_flow::Resolution::CellsAcross(cells);
                case.duration = trigon_flow::Duration::FlowTimes(flow_times);
                let cancel = AtomicBool::new(false);
                let r = crate::analysis::flow(&part, &case, &cancel, &mut |_| {})?;
                Ok(json!({
                    "fluid": fluid_name,
                    "drag_n": r.drag_n,
                    "lift_n": r.lift_n,
                    "side_n": r.side_n,
                    "drag_coefficient": r.drag_coefficient,
                    "lift_coefficient": r.lift_coefficient,
                    "reynolds": r.reynolds,
                    "converged": r.converged,
                }))
            }
            "drawing" => {
                let out = args.get("out").and_then(Value::as_str).ok_or("drawing needs `out`: .svg, .pdf, or .dxf path")?;
                let sheet_name = args.get("sheet").and_then(Value::as_str).unwrap_or("A3");
                let sheet = match sheet_name.to_ascii_uppercase().as_str() {
                    "A4" => trigon_drawing::SheetSize::A4,
                    "A3" => trigon_drawing::SheetSize::A3,
                    "A2" => trigon_drawing::SheetSize::A2,
                    "A1" => trigon_drawing::SheetSize::A1,
                    "A0" => trigon_drawing::SheetSize::A0,
                    "ANSI-A" => trigon_drawing::SheetSize::AnsiA,
                    "ANSI-B" => trigon_drawing::SheetSize::AnsiB,
                    "ANSI-C" => trigon_drawing::SheetSize::AnsiC,
                    "ANSI-D" => trigon_drawing::SheetSize::AnsiD,
                    "ANSI-E" => trigon_drawing::SheetSize::AnsiE,
                    _ => return Err(format!("unknown sheet `{sheet_name}` (A4..A0, ANSI-A..ANSI-E)")),
                };
                let title = args.get("title").and_then(Value::as_str).unwrap_or("Trigon Drawing").to_owned();
                let parts = {
                    let h = self.headless.lock().map_err(|_| "session lock poisoned".to_string())?;
                    crate::analysis::parts(&h.session)?
                };
                let mut opts = crate::analysis::drawing_options(&title);
                opts.sheet = sheet;
                let drawing = crate::analysis::drawing(&parts, &opts)?;
                let bytes = match Path::new(out).extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase().as_str() {
                    "svg" => drawing.to_svg().into_bytes(),
                    "pdf" => drawing.to_pdf(),
                    "dxf" => drawing.to_dxf().into_bytes(),
                    other => return Err(format!("drawing `out` must end in .svg, .pdf, or .dxf (not .{other})")),
                };
                vfs::scoped(self.scope.clone(), || vfs::write(out, &bytes)).map_err(|e| format!("{out}: {e}"))?;
                Ok(json!({ "out": out, "bytes": bytes.len(), "sheet": sheet_name, "scale": drawing.scale }))
            }
            other => Err(format!("unknown analysis mode `{other}`")),
        }
    }

    fn forward_to_solidcraft(&mut self, method: &str, params: Value) -> Option<Value> {
        self.solidcraft.handle(json!({ "jsonrpc": "2.0", "id": 1, "method": method, "params": params }))
    }
}

impl Tools for TrigonTools {
    fn instructions(&self) -> String {
        "\
You are connected to **Trigon**, a parametric CAD, robotics, multibody physics, studio rendering and engineering analysis engine.

### Core Workflows
1. **Build & Simulate Robots (URDF / SO-101 / MicroDuck / Custom)**:
   - Starter robots: call `robot_build({\"preset\": \"so-101\"})` (6-DOF arm) or `robot_build({\"preset\": \"microduck\"})` (14-DOF bipedal duck).
   - Custom robots: call `robot_build({\"name\": \"...\", \"links\": [...], \"joints\": [...]})` in mm & degrees with PBR materials/colours, joint limits, effort, velocity, and damping.
   - Import URDF: call `robot_import_urdf({\"path\": \"...\"})` or `robot_import_urdf({\"xml\": \"<robot>...</robot>\"})`.
   - Inspect & Pose: call `robot_inspect` to read links, joints, DOF & mass; call `robot_pose` for FK (`values`) or IK (`reach: {link, target}`).
   - Simulate Dynamics: call `robot_simulate({\"preset\": \"auto\"})` (`pick_and_place`, `walk_gait`, `wave`, `head_bob`, `gravity_drop`, or custom `drives`/`forces`) to compute real joint trajectories, peak & RMS torques (N·m), power (W), impacts & energy, and optionally render an APNG (`animate_apng`).
   - Verify Zero Clipping & Torque Margin: call `robot_audit({\"preset\": \"auto\", \"servo\": \"sts3215\"|\"sts3250\", \"samples\": 5})` to run exact 3D B-rep boolean interference detection across multi-pose motion sweeps and verify peak torques stay within rated servo limits.
   - Export: call `robot_export({\"format\": \"urdf\"|\"mjcf\"|\"sdf\", \"path\": \"...\"})` for ROS, MuJoCo or Gazebo.
2. **Parametric CAD**:
   - Use `find_commands`, `call_command`, `batch`, `inspect_design`, `measure`, `body_topology` and `screenshot` to sketch, extrude, revolve, loft, fillet, boolean and assemble precision parts in mm.
   - You can combine parametric CAD commands with robotics (e.g., model custom brackets/end-effectors, make components, join with `joint.as_built`, then run `robot_simulate` and `robot_export`).
3. **Studio Looks, Rendering & Engineering Analysis**:
   - Use `trigon_look` to list/assign PBR materials, set studio lighting/camera/DOF, and save `.trigon` files.
   - Use `trigon_render` to visually verify your design or robot (returns inline PNG).
   - Use `trigon_analyze` for face inspection, voxel FEA static stress, LBM wind-tunnel CFD, or SVG/PDF/DXF engineering drawings.
   - Call `trigon_guide({\"topic\": \"robotics\"|\"so-101\"|\"microduck\"|\"urdf\"|\"simulation\"|\"looks\"|\"cad\"})` for exact copy-paste examples."
            .into()
    }

    fn list(&mut self) -> Vec<Value> {
        let mut defs =
            self.forward_to_solidcraft("tools/list", json!({})).and_then(|r| r.get("result")?.get("tools")?.as_array().cloned()).unwrap_or_default();
        defs.extend(Self::trigon_tool_defs());
        defs
    }

    fn definition(&mut self, name: &str) -> Option<Value> {
        if TRIGON_TOOL_NAMES.contains(&name) {
            return Self::trigon_tool_defs().into_iter().find(|t| t["name"].as_str() == Some(name));
        }
        self.list().into_iter().find(|t| t["name"].as_str() == Some(name))
    }

    fn call(&mut self, name: &str, args: &Value) -> Value {
        if TRIGON_TOOL_NAMES.contains(&name) {
            return self.call_trigon_tool(name, args);
        }
        match self.forward_to_solidcraft("tools/call", json!({ "name": name, "arguments": args })) {
            Some(reply) if reply.get("result").is_some() => reply["result"].clone(),
            Some(reply) => {
                let msg = reply["error"]["message"].as_str().unwrap_or("tool call failed");
                text_result(msg, true)
            }
            None => text_result(format!("tool `{name}` produced no response"), true),
        }
    }

    fn call_with_progress(&mut self, name: &str, args: &Value, _progress: Option<&ProgressReporter>) -> Value {
        self.call(name, args)
    }

    fn resources(&self) -> Vec<Value> {
        vec![
            json!({ "uri": "trigon://robot", "name": "Active Robot", "description": "Live kinematic tree, joints, DOF and mass properties of the active robot.", "mimeType": "application/json" }),
            json!({ "uri": "trigon://looks", "name": "Studio Looks", "description": "Active Trigon Studio PBR materials, body/face assignments, lighting and render camera.", "mimeType": "application/json" }),
            json!({ "uri": "trigon://materials", "name": "Material Library", "description": "Complete catalog of built-in Trigon Studio PBR material ids and categories.", "mimeType": "application/json" }),
        ]
    }

    fn read_resource(&mut self, uri: &str) -> Option<Result<Contents, String>> {
        match uri {
            "trigon://robot" => Some(self.tool_robot_inspect().map(|v| Contents::json(&v))),
            "trigon://looks" => Some(self.tool_look(&json!({ "action": "inspect" })).map(|v| Contents::json(&v))),
            "trigon://materials" => Some(self.tool_look(&json!({ "action": "list_materials" })).map(|v| Contents::json(&v))),
            _ => {
                let reply = self.forward_to_solidcraft("resources/read", json!({ "uri": uri }))?;
                let first = reply.get("result")?.get("contents")?.as_array()?.first()?;
                let mime = first["mimeType"].as_str().unwrap_or("text/plain").to_owned();
                first["text"].as_str().map(|text| Ok(Contents::Text { mime_type: mime, text: text.to_owned() }))
            }
        }
    }

    fn prompts(&self) -> Vec<Value> {
        vec![
            json!({
                "name": "build-so-101",
                "title": "Build & Simulate SO-101 Arm",
                "description": "Spawn the 6-DOF SO-101 desktop robot arm, test inverse kinematics, simulate a pick-and-place trajectory with torque analysis, render a studio shot, and export URDF/MJCF.",
                "arguments": [{ "name": "export_dir", "description": "Optional directory to export URDF/MJCF/render.", "required": false }]
            }),
            json!({
                "name": "build-microduck",
                "title": "Build & Simulate MicroDuck Biped",
                "description": "Spawn the 14-DOF MicroDuck bipedal duck robot, run actuated walk-gait and head-bob dynamics simulations, check peak joint torques, and render a studio visual.",
                "arguments": [{ "name": "export_dir", "description": "Optional directory to export URDF/MJCF/render.", "required": false }]
            }),
            json!({
                "name": "design-custom-robot",
                "title": "Design Custom Robot from Scratch",
                "description": "Design a custom articulated robot (quadruped, gripper arm, rover, pan-tilt turret, biped), verify mass & joint torques in dynamics simulation, and export URDF + MJCF.",
                "arguments": [
                    { "name": "robot_type", "description": "Kind of robot to build (e.g. quadruped, 4-DOF SCARA arm, pan-tilt camera turret).", "required": true }
                ]
            }),
            json!({
                "name": "render-studio",
                "title": "Studio Material & Path-Traced Render",
                "description": "Assign realistic PBR materials, tune studio lighting and camera depth of field, and produce a path-traced render of the active design.",
                "arguments": []
            }),
        ]
    }

    fn get_prompt(&mut self, name: &str, args: &Value) -> Result<Value, String> {
        let dir_note = args.get("export_dir").and_then(Value::as_str).map(|d| format!(" Export URDF and MJCF into `{d}`.")).unwrap_or_default();
        let (desc, text) = match name {
            "build-so-101" => (
                "Build, test, simulate, and render SO-101",
                format!(
                    "1. Call `robot_build({{\"preset\": \"so-101\", \"clear\": true}})`. \
                     2. Call `robot_inspect` to report links, DOF and total mass. \
                     3. Call `robot_audit({{\"preset\": \"pick_and_place\", \"servo\": \"sts3215\", \"samples\": 5}})` to confirm 0 mm³ clipping and check servo rated-torque margin. \
                     4. Call `robot_simulate({{\"preset\": \"pick_and_place\", \"duration\": 2.0}})` and report peak/RMS joint torques (N·m) and power (W). \
                     5. Call `robot_pose({{\"reach\": {{\"link\": \"gripper_base_link\", \"target\": [180, 60, 200]}}}})` to verify IK reach. \
                     6. Call `trigon_render({{\"preview\": false, \"samples\": 48}})` to inspect the robot.{dir_note}"
                ),
            ),
            "build-microduck" => (
                "Build, walk-simulate, and render MicroDuck",
                format!(
                    "1. Call `robot_build({{\"preset\": \"microduck\", \"clear\": true}})`. \
                     2. Call `robot_inspect` to verify all 14 DOF (4 head/neck + 2×5 legs) and mass. \
                     3. Call `robot_audit({{\"preset\": \"walk_gait\", \"servo\": \"sts3215\", \"samples\": 5}})` to verify 0 mm³ B-rep clipping across the walking stride and check servo torque margins. \
                     4. Call `robot_simulate({{\"preset\": \"walk_gait\", \"duration\": 2.0, \"step\": 0.002}})` and `head_bob` to report peak torques and power. \
                     5. Call `trigon_render({{\"preview\": false, \"samples\": 48}})` to show the duck.{dir_note}"
                ),
            ),
            "design-custom-robot" => {
                let kind = args.get("robot_type").and_then(Value::as_str).unwrap_or("articulated robot");
                (
                    "Design, simulate, and export a custom robot",
                    format!(
                        "Design a realistic, well-proportioned `{kind}` using `robot_build` with custom `links` (multi-part geometry in mm, Studio materials & accent colours) and `joints` (realistic limits, effort, velocity, damping). \
                         Then inspect it (`robot_inspect`), run `robot_audit` across motion sweeps to guarantee zero inter-link clipping, simulate an actuated motion (`robot_simulate`), verify torques stay within actuator effort limits, and render (`trigon_render`) to verify proportions visually."
                    ),
                )
            }
            "render-studio" => (
                "Assign Studio materials and render",
                "1. Inspect the design's bodies (`inspect_design` or `robot_inspect`). \
                 2. Call `trigon_look({\"action\": \"list_materials\"})` and assign fitting PBR materials to key bodies. \
                 3. Set lighting (`trigon_look({\"action\": \"lighting\", \"preset\": \"softbox\"})`) and optional camera focal length/DOF. \
                 4. Render with `trigon_render`."
                    .into(),
            ),
            other => return Err(format!("unknown prompt `{other}`")),
        };
        Ok(json!({
            "description": desc,
            "messages": [{ "role": "user", "content": { "type": "text", "text": text } }]
        }))
    }
}

fn guide_text(topic: &str) -> &'static str {
    match topic {
        "so-101" => "\
# SO-101 (6-DOF Desktop Arm · Feetech STS3215 / STS3250)
Build in one call (pass servo: \"sts3215\" or \"sts3250\"):
  robot_build({\"preset\": \"so-101\", \"servo\": \"sts3215\", \"clear\": true})
  robot_build({\"preset\": \"so-101\", \"servo\": \"sts3250\", \"clear\": true})
Hardware: 6× Feetech STS3215 (30 kg·cm, PA+GF) or STS3250 (50 kg·cm, CNC aluminum ribbed) servos in pocketed 45.6×25.1 mm 3D-printable cradles with rear wire notches, double-shear tapered truss booms (4×M3 Ø14 mm BCD horn bolt circles + Ø10.2 mm rear idle bearing bores), 4×M5 desk flange, BusLinker USB-C/12V box, and TPU-padded pinch jaws.
Joints: shoulder_pan (±110°), shoulder_lift (±100°), elbow_flex (-95..55°), wrist_flex (±95°), wrist_roll (±160°), gripper (-5..75°).
Links: base (grounded), shoulder_link, upper_arm_link (116 mm), forearm_link (135 mm), wrist_link, gripper_base_link, moving_jaw_link.
Verify zero clipping & torque margin:
  robot_audit({\"preset\": \"pick_and_place\", \"servo\": \"sts3215\", \"samples\": 5})
Simulate pick & place:
  robot_simulate({\"preset\": \"pick_and_place\", \"duration\": 2.0})
IK reach:
  robot_pose({\"reach\": {\"link\": \"gripper_base_link\", \"target\": [180, 50, 210]}})
Export for ROS / MuJoCo:
  robot_export({\"format\": \"urdf\", \"path\": \"/allowed/so101.urdf\"})
  robot_export({\"format\": \"mjcf\", \"path\": \"/allowed/so101.xml\"})",

        "microduck" => "\
# MicroDuck (Open Duck Mini v2 · 14-DOF Biped · Feetech STS3215 / STS3250)
Build in one call (pass servo: \"sts3215\" or \"sts3250\"):
  robot_build({\"preset\": \"microduck\", \"servo\": \"sts3215\", \"clear\": true})
  robot_build({\"preset\": \"microduck\", \"servo\": \"sts3250\", \"clear\": true})
Hardware: 14× Feetech STS3215 or STS3250 servos in 3D-printable pocketed cradles & double-shear clevises, hollow lofted duck head dome with internal gimbal cavity, dual brushed-aluminum camera eyes, lofted dual-mandible orange duck bill, temple ear antennas, lofted aerodynamic duck torso with neck collar bezel & Pi Zero 2 W / LiPo backpack, athletic 24.5° reverse-knee legs, and 3-toed webbed orange duck feet on 3 mm TPU soles flush at Z=0.
Joints (14 DOF):
  Head/Neck (4): neck_pitch, head_pitch, head_yaw, head_roll
  Left Leg (5): left_hip_yaw, left_hip_roll, left_hip_pitch, left_knee, left_ankle
  Right Leg (5): right_hip_yaw, right_hip_roll, right_hip_pitch, right_knee, right_ankle
Verify zero clipping & torque margin:
  robot_audit({\"preset\": \"walk_gait\", \"servo\": \"sts3215\", \"samples\": 5})
Simulate walking gait:
  robot_simulate({\"preset\": \"walk_gait\", \"duration\": 2.0, \"step\": 0.002})
Simulate duck head bob:
  robot_simulate({\"preset\": \"head_bob\", \"duration\": 1.5, \"step\": 0.002})
Note: root torso is grounded at Z=253.0 mm by default so TPU soles rest flush on Z=0 and all 14 joints animate cleanly; pass grounded:false for free-floating MuJoCo/Gazebo exports.",

        "robotics" => "\
# Building Custom Robots with `robot_build`
Units: millimetres (positions, box sizes, radii, lengths, prismatic limits) and degrees (rpy, revolute limits).
Example 2-DOF pan-tilt turret:
  robot_build({
    \"name\": \"PanTilt\",
    \"clear\": true,
    \"links\": [
      {\"name\": \"base\", \"material\": \"aluminium-brushed\", \"parts\": [{\"kind\": \"cylinder\", \"radius\": 30, \"length\": 15, \"origin\": [0, 0, 7.5]}]},
      {\"name\": \"turret\", \"color\": [0.95, 0.36, 0.08], \"parts\": [{\"kind\": \"box\", \"size\": [32, 32, 40], \"origin\": [0, 0, 20]}]},
      {\"name\": \"head\", \"color\": [0.15, 0.16, 0.18], \"parts\": [{\"kind\": \"box\", \"size\": [45, 24, 24], \"origin\": [12, 0, 0]}]}
    ],
    \"joints\": [
      {\"name\": \"pan\", \"parent\": \"base\", \"child\": \"turret\", \"origin\": [0, 0, 15], \"axis\": [0, 0, 1], \"limits\": [-120, 120], \"effort\": 2.0, \"damping\": 0.05},
      {\"name\": \"tilt\", \"parent\": \"turret\", \"child\": \"head\", \"origin\": [0, 0, 40], \"axis\": [0, 1, 0], \"limits\": [-45, 45], \"effort\": 1.5, \"damping\": 0.05}
    ]
  })",

        "urdf" => "\
# URDF Import & Export
Import from disk or inline XML:
  robot_import_urdf({\"path\": \"/allowed/my_robot/robot.urdf\"})
  robot_import_urdf({\"xml\": \"<robot name=\\\"bot\\\">...</robot>\", \"base_dir\": \"/allowed/my_robot\"})
Supported URDF features:
  - <box>, <cylinder>, <sphere>, and multiple <mesh filename=\"...\" scale=\"sx sy sz\"/> per link
  - Root-level & inline <material name=\"...\"><color rgba=\"r g b a\"/>
  - <limit lower upper effort velocity/> and <dynamics damping friction/>
Export back out with STL meshes:
  robot_export({\"format\": \"urdf\"|\"mjcf\"|\"sdf\", \"path\": \"...\"})",

        "simulation" => "\
# Actuated Multibody Dynamics (`robot_simulate`)
Presets: auto, pick_and_place, walk_gait, wave, head_bob, gravity_drop.
Custom drives:
  drives: [
    {\"joint\": \"shoulder_pan\", \"profile\": {\"type\": \"harmonic\", \"offset\": 0, \"amplitude\": 40, \"frequency\": 0.5, \"phase\": 0}},
    {\"joint\": \"elbow_flex\", \"profile\": {\"type\": \"ramp\", \"from\": 0, \"to\": -45, \"start\": 0.2, \"duration\": 1.0}}
  ]
Important: every drive must start at the joint's current angle at t=0 (for harmonic: offset + amplitude*sin(phase_deg) == current_value).
Returns: summary.peak_torque_nm, summary.peak_power_w, per-joint & per-drive max/RMS effort/torque/power, end-stop impacts, energy, and optional APNG animation (`animate_apng`).",

        "looks" => "\
# Studio Looks & Rendering
1. List library: trigon_look({\"action\": \"list_materials\", \"category\": \"metal\"})
2. Assign material: trigon_look({\"action\": \"assign\", \"body\": \"base\", \"material\": \"aluminium-brushed\"})
   Or custom colour: trigon_look({\"action\": \"assign\", \"body\": \"head\", \"color\": [0.98, 0.45, 0.06], \"roughness\": 0.35})
3. Lighting: trigon_look({\"action\": \"lighting\", \"preset\": \"softbox\", \"exposure\": 0.2})
4. Camera & DOF: trigon_look({\"action\": \"camera\", \"focal_mm\": 50, \"f_stop\": 2.8, \"focus_distance_mm\": 450})
5. Render inline PNG: trigon_render({\"width\": 800, \"height\": 600, \"samples\": 48})
6. Save `.trigon`: trigon_look({\"action\": \"save\", \"path\": \"/allowed/robot.trigon\"})",

        "cad" => "\
# Parametric CAD Tools
Use `find_commands` to discover commands, `batch` to create sketches/extrudes/revolve/fillets/booleans atomically, `inspect_design` to check features/bodies/sketches, `measure` for exact distances/volumes/masses, and `screenshot` or `trigon_render` to inspect visually.",

        _ => "\
# Trigon AI Overview
Trigon combines parametric B-rep CAD (`find_commands`, `call_command`, `batch`, `inspect_design`, `measure`), full articulated robotics (`robot_build`, `robot_import_urdf`, `robot_inspect`, `robot_pose`, `robot_simulate`, `robot_audit`, `robot_export`), photorealistic PBR rendering (`trigon_look`, `trigon_render`), and engineering analysis (`trigon_analyze`: FEA stress, LBM wind-tunnel flow, SVG/PDF/DXF drawings).
Call `trigon_guide` with topic `so-101`, `microduck`, `robotics`, `urdf`, `simulation`, `looks`, or `cad` for exact schemas.",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn initialized_server(scope: Option<PathScope>) -> TrigonServer {
        solidcraft_engine_app::install();
        let looks = crate::document::register();
        let mut srv = TrigonServer::new(Session::default(), looks, scope, Options::default());
        let init = srv.handle(json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "initialize",
            "params": {
                "protocolVersion": PROTOCOL_VERSION,
                "capabilities": {},
                "clientInfo": { "name": "test-agent", "version": "1.0" }
            }
        }));
        assert!(init.is_some());
        let _ = srv.handle(json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }));
        srv
    }

    fn call_tool(srv: &mut TrigonServer, id: u64, name: &str, args: Value) -> Result<Value, String> {
        let reply = srv
            .handle(json!({ "jsonrpc": "2.0", "id": id, "method": "tools/call", "params": { "name": name, "arguments": args } }))
            .ok_or("no JSON-RPC reply")?;
        if let Some(err) = reply.get("error") {
            return Err(format!("RPC error on {name}: {err}"));
        }
        let result = reply.get("result").ok_or("missing result")?;
        if result.get("isError").and_then(Value::as_bool) == Some(true) {
            let txt = result["content"][0]["text"].as_str().unwrap_or("tool error");
            return Err(format!("tool error on {name}: {txt}"));
        }
        let txt = result["content"][0]["text"].as_str().ok_or("missing text content")?;
        serde_json::from_str(txt).map_err(|e| format!("non-JSON reply from {name}: {e} ({txt})"))
    }

    #[test]
    fn mcp_advertises_trigon_identity_tools_resources_and_prompts() -> Result<(), String> {
        let _turn = crate::document::LOOKS_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        solidcraft_engine_app::install();
        let looks = crate::document::register();
        let mut srv = TrigonServer::new(Session::default(), looks, None, Options { core_tools: true, ..Options::default() });

        let init = srv
            .handle(json!({
                "jsonrpc": "2.0", "id": 1, "method": "initialize",
                "params": { "protocolVersion": PROTOCOL_VERSION, "capabilities": {}, "clientInfo": { "name": "agent", "version": "1" } }
            }))
            .ok_or("no init reply")?;
        let info = &init["result"]["serverInfo"];
        if info["name"] != json!("trigon") {
            return Err(format!("expected trigon serverInfo: {init}"));
        }
        let instructions = init["result"]["instructions"].as_str().unwrap_or("");
        if !instructions.contains("so-101") || !instructions.contains("microduck") {
            return Err(format!("expected robotics guidance in instructions: {instructions}"));
        }
        let _ = srv.handle(json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }));

        let list = srv.handle(json!({ "jsonrpc": "2.0", "id": 2, "method": "tools/list", "params": {} })).ok_or("no tools/list")?;
        let names: Vec<&str> = list["result"]["tools"].as_array().into_iter().flatten().filter_map(|t| t["name"].as_str()).collect();
        for required in [
            "find_commands",
            "call_command",
            "batch",
            "robot_build",
            "robot_simulate",
            "robot_audit",
            "robot_export",
            "trigon_render",
            "trigon_guide",
        ] {
            if !names.contains(&required) {
                return Err(format!("missing tool `{required}` in {names:?}"));
            }
        }

        let res_list = srv.handle(json!({ "jsonrpc": "2.0", "id": 3, "method": "resources/list", "params": {} })).ok_or("no resources/list")?;
        let uris: Vec<&str> = res_list["result"]["resources"].as_array().into_iter().flatten().filter_map(|r| r["uri"].as_str()).collect();
        if !uris.contains(&"trigon://robot") || !uris.contains(&"trigon://materials") {
            return Err(format!("missing trigon resources: {uris:?}"));
        }

        let prompts = srv.handle(json!({ "jsonrpc": "2.0", "id": 4, "method": "prompts/list", "params": {} })).ok_or("no prompts/list")?;
        let pnames: Vec<&str> = prompts["result"]["prompts"].as_array().into_iter().flatten().filter_map(|p| p["name"].as_str()).collect();
        if !pnames.contains(&"build-so-101") || !pnames.contains(&"build-microduck") {
            return Err(format!("missing robot prompts: {pnames:?}"));
        }
        Ok(())
    }

    #[test]
    fn mcp_ai_builds_simulates_renders_and_exports_so101_and_microduck() -> Result<(), String> {
        let _turn = crate::document::LOOKS_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let dir = std::env::temp_dir().join(format!("trigon-mcp-robots-{}", std::process::id()));
        std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        let scope = Some(PathScope::new([dir.clone()]));
        let mut srv = initialized_server(scope);

        let result = (|| -> Result<(), String> {
            // 1. Build SO-101, inspect, FK pose, IK reach, actuated pick-and-place sim, export URDF + MJCF.
            let built = call_tool(&mut srv, 10, "robot_build", json!({ "preset": "so-101", "clear": true }))?;
            if built["links"] != json!(7) || built["joints"] != json!(6) {
                return Err(format!("SO-101 build wrong: {built}"));
            }
            let inspected = call_tool(&mut srv, 11, "robot_inspect", json!({}))?;
            if inspected["dof"] != json!(6) {
                return Err(format!("SO-101 inspect wrong: {inspected}"));
            }
            let sim = call_tool(&mut srv, 12, "robot_simulate", json!({ "preset": "pick_and_place", "duration": 0.6, "frames": 8, "step": 0.002 }))?;
            if sim["preset"] != json!("pick_and_place") || sim["summary"]["peak_torque_nm"].as_f64().unwrap_or(0.0) <= 0.0 {
                return Err(format!("SO-101 simulate failed: {sim}"));
            }
            let audit = call_tool(&mut srv, 120, "robot_audit", json!({ "preset": "pick_and_place", "servo": "sts3215", "samples": 3 }))?;
            if audit["clear"] != json!(true) || audit["collision_count"] != json!(0) {
                return Err(format!("SO-101 robot_audit failed: {audit}"));
            }
            let posed = call_tool(
                &mut srv,
                13,
                "robot_pose",
                json!({ "values": { "gripper": 35.0 }, "reach": { "link": "gripper_base_link", "target": [175.0, 40.0, 200.0] } }),
            )?;
            if posed["reach"]["moved"] != json!(true) {
                return Err(format!("SO-101 IK failed: {posed}"));
            }
            let urdf_out = dir.join("so101.urdf");
            call_tool(&mut srv, 14, "robot_export", json!({ "format": "urdf", "path": urdf_out.to_string_lossy() }))?;
            if !urdf_out.is_file() {
                return Err("SO-101 URDF not written".into());
            }

            // 2. Verify PathScope blocks writing outside allowed dir.
            let escaped = call_tool(&mut srv, 15, "robot_export", json!({ "format": "urdf", "path": "/tmp/trigon-forbidden-escape.urdf" }));
            if escaped.is_ok() {
                return Err("expected PathScope to block export outside allowed dir".into());
            }

            // 3. Build MicroDuck (14-DOF biped), simulate walk gait, save .trigon, and preview render inline image!
            let duck = call_tool(&mut srv, 16, "robot_build", json!({ "preset": "microduck", "clear": true }))?;
            if duck["links"] != json!(15) || duck["joints"] != json!(14) {
                return Err(format!("MicroDuck build wrong: {duck}"));
            }
            let walk = call_tool(&mut srv, 17, "robot_simulate", json!({ "preset": "auto", "duration": 0.5, "frames": 6, "step": 0.002 }))?;
            if walk["preset"] != json!("walk_gait") || walk["summary"]["peak_torque_nm"].as_f64().unwrap_or(0.0) <= 0.0 {
                return Err(format!("MicroDuck walk_gait failed: {walk}"));
            }
            let duck_audit = call_tool(&mut srv, 170, "robot_audit", json!({ "preset": "walk_gait", "servo": "sts3215", "samples": 3 }))?;
            if duck_audit["clear"] != json!(true) || duck_audit["collision_count"] != json!(0) {
                return Err(format!("MicroDuck robot_audit failed: {duck_audit}"));
            }
            let saved = dir.join("microduck.trigon");
            call_tool(&mut srv, 18, "trigon_look", json!({ "action": "save", "path": saved.to_string_lossy() }))?;
            if !saved.is_file() {
                return Err("microduck.trigon not saved".into());
            }
            // Preview render returns an MCP image block (base64 PNG) + JSON metadata block.
            let render_reply = srv
                .handle(json!({
                    "jsonrpc": "2.0", "id": 19, "method": "tools/call",
                    "params": { "name": "trigon_render", "arguments": { "width": 160, "height": 120, "preview": true } }
                }))
                .ok_or("no render reply")?;
            let content = render_reply["result"]["content"].as_array().ok_or("missing render content")?;
            if content.first().and_then(|c| c["type"].as_str()) != Some("image")
                || content.first().and_then(|c| c["mimeType"].as_str()) != Some("image/png")
            {
                return Err(format!("expected inline image/png from trigon_render: {render_reply}"));
            }

            // 4. Read live resource `trigon://robot` and call `trigon_guide`.
            let res = srv
                .handle(json!({ "jsonrpc": "2.0", "id": 20, "method": "resources/read", "params": { "uri": "trigon://robot" } }))
                .ok_or("no resource reply")?;
            let robot_json: Value = serde_json::from_str(res["result"]["contents"][0]["text"].as_str().unwrap_or(""))
                .map_err(|e| format!("bad trigon://robot JSON: {e}"))?;
            if robot_json["dof"] != json!(14) {
                return Err(format!("expected 14 DOF from trigon://robot: {robot_json}"));
            }
            let guide = call_tool(&mut srv, 21, "trigon_guide", json!({ "topic": "microduck" }))?;
            if !guide["guide"].as_str().unwrap_or("").contains("walk_gait") {
                return Err(format!("unexpected guide: {guide}"));
            }
            Ok(())
        })();

        let _ = std::fs::remove_dir_all(&dir);
        result
    }
}
