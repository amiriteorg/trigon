//! Trigon's command line (desktop): `trigon-cli mcp` serves the design tools to agents over MCP
//! on stdio, as Trigon (the same tools as SolidCraft's, with Trigon's renderer for screenshots);
//! `trigon-cli render` renders a design with Trigon's GPU path tracer, denoised, to a PNG.
//! `trigon-mcp` is `trigon-cli mcp`.

use std::process::ExitCode;

use serde_json::json;
use solidcraft_engine::Session;

const USAGE: &str = "\
trigon-cli mcp [--in DESIGN|SCRIPT] [--allow-path DIR]... [--allow-any-path]
               [--http 127.0.0.1:PORT] [--compact] [--structured] [--all-tools] [--step-mode]
    The CAD, robotics, simulation, studio & analysis tools for AI agents over MCP (stdio by
    default, or Streamable HTTP with --http). `trigon-mcp` is this subcommand. Files the tools
    reach are limited to the scratch folder, the open design's folder and --allow-path folders,
    unless --allow-any-path.
trigon-cli run SCRIPT.json [--in DESIGN|DOCUMENT] [--save FILE.trigon|FILE.json] [--results RESULTS.json] [--allow-errors] [--no-backup] [--no-cache]
    Build a design from a command script ({\"commands\": [...]}, the shape of the MCP batch tool),
    exports included as its steps. A failing step or timeline feature fails the run and writes
    nothing; --save keeps the result as a Trigon document (.trigon) or an engine design file,
    and the file it replaces as FILE.bak unless --no-backup. --no-cache leaves out the model
    cache (build times and the build that made it), so the same script saves the same bytes.
trigon-cli robot build so-101|microduck --out FILE.trigon [--servo sts3215|sts3250] [--scale S] [--urdf FILE.urdf] [--mjcf FILE.xml]
trigon-cli robot simulate DESIGN|so-101|microduck [--servo sts3215|sts3250] [--preset auto|pick_and_place|walk_gait|wave|head_bob|gravity_drop]
                          [--duration S] [--frames N] [--out RESULTS.json]
trigon-cli robot audit DESIGN|so-101|microduck [--servo sts3215|sts3250] [--preset rest|auto|pick_and_place|walk_gait|wave|head_bob|extremes]
                       [--samples N] [--min-volume MM3] [--internal]
trigon-cli robot inspect DESIGN|URDF [--servo sts3215|sts3250]
    Build, inspect, audit for exact 3D B-rep clipping, simulate and export articulated robots (SO-101
    6-DOF arm, MicroDuck 14-DOF biped, or URDF/Trigon assemblies) directly from the command line.
trigon-cli render DOCUMENT|DESIGN|SCRIPT --out FILE.png [--samples N] [--width W] [--height H]
                  [--preview] [--transparent] [--overwrite] [--timeout SECONDS]
                  [--view front|back|left|right|top|bottom|iso] [--yaw DEG] [--pitch DEG]
    A final image with Trigon's GPU path tracer (denoised), or --preview with the CPU renderer.
    A .trigon document renders with its materials. --view (and --yaw/--pitch, which turn it
    further or stand alone; yaw 0 looks along +Y) frames the parts from that side instead of the
    saved view.
trigon-cli look DESIGN|DOCUMENT --out FILE.trigon [--body BODY=MATERIAL]... [--face BODY:FACE=MATERIAL]...
                [--lighting studio|softbox|sunset|overcast|dark]
    A Trigon document: the design with materials from Trigon's library on bodies and faces,
    lit by a lighting preset.
trigon-cli animate DOCUMENT|DESIGN|SCRIPT --out DIR [--frames N] [--fps N] [--turn DEGREES]
                   [--explode VIEW] [--samples N] [--width W] [--height H] [--preview] [--apng FILE.png]
    An animation, frame by frame with Trigon's path tracer: the document's clip, else a one-turn
    turntable; --explode moves the parts out to a named exploded view and back. Frames go to DIR
    as frame_0001.png…; --apng also joins them into one animated PNG.
trigon-cli faces DESIGN --body NAME
    A part's faces: number, area, centre and normal (to name faces for stress).
trigon-cli stress DESIGN --body NAME --fix FACE... [--force FACE=X,Y,Z]... [--pressure FACE=MPA]...
                  [--material steel|stainless|aluminium|titanium|abs|pla|nylon] [--elements N] [--out RESULTS.json]
    Linear static stress on the device (voxel finite elements): peak von Mises stress,
    displacement, reactions and safety factor. Forces in N, pressures in MPa, sizes in mm.
trigon-cli drawing DESIGN --out FILE.pdf|svg|dxf [--sheet A4|A3|A2|A1|A0|ANSI-A..ANSI-E] [--portrait]
                   [--third-angle] [--title TEXT] [--no-dimensions]
    An engineering drawing: front, top, right and isometric views with hidden lines, overall
    dimensions and hole diameters, and a title block.
trigon-cli flow DESIGN --velocity X,Y,Z [--fluid air|water] [--cells N] [--flow-times T] [--out RESULTS.json]
    A virtual wind tunnel (lattice Boltzmann, on the device): drag, lift and side force (N), their
    coefficients and the Reynolds number for the design's parts in the stream (m/s).
trigon-cli materials
    Trigon's material library (id and name).
trigon-cli --version";

/// Run `trigon-cli` with its arguments (the program name left out).
pub fn main(args: &[String]) -> ExitCode {
    // The engine needs its command families before the first command.
    solidcraft_engine_app::install();
    let result = match args.first().map(String::as_str) {
        Some("mcp") => mcp(&args[1..]),
        Some("run") => crate::run::main(&args[1..]),
        Some("robot") => robot(&args[1..]),
        Some("render") => render(&args[1..]),
        Some("look") => look(&args[1..]),
        Some("animate") => animate(&args[1..]),
        Some("faces") => faces(&args[1..]),
        Some("stress") => stress(&args[1..]),
        Some("drawing") => drawing(&args[1..]),
        Some("flow") => flow(&args[1..]),
        Some("materials") => {
            for m in trigon_studio::material::library() {
                println!("{:<26} {}", m.id, m.name);
            }
            Ok(())
        }
        Some("--version" | "-V") => {
            println!("trigon-cli {}", env!("CARGO_PKG_VERSION"));
            Ok(())
        }
        Some("--help" | "-h" | "help") => {
            println!("{USAGE}");
            Ok(())
        }
        _ => Err(USAGE.to_string()),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("{e}");
            ExitCode::FAILURE
        }
    }
}

fn flag<'a>(args: &'a [String], name: &str) -> Option<&'a str> {
    args.iter().position(|a| a == name).and_then(|i| args.get(i + 1)).map(String::as_str)
}

fn flags<'a>(args: &'a [String], name: &str) -> Vec<&'a str> {
    args.windows(2).filter(|w| w[0] == name).map(|w| w[1].as_str()).collect()
}

pub use crate::batch::{load, load_document};

/// `trigon-cli look`: a Trigon document from a design (or document) and library materials.
pub fn look(args: &[String]) -> Result<(), String> {
    let input = args.first().filter(|p| !p.starts_with('-')).ok_or("look needs a design or document")?;
    let out = flag(args, "--out").ok_or("look needs --out FILE.trigon")?;
    let mut bytes = solidcraft_engine::io::vfs::read(input, solidcraft_engine::io::MAX_DESIGN_BYTES).map_err(|e| format!("{input}: {e}"))?;
    // A script (or any file `render` opens that is neither a document nor a design) is built
    // first, and the document keeps the built design.
    if !trigon_studio::Document::is_trigon(&bytes) && !solidcraft_engine::io::is_design_container(&bytes) {
        bytes = solidcraft_engine::io::write_design(&load(input)?.doc).map_err(|e| e.to_string())?;
    }
    let mut doc = trigon_studio::Document::open(&bytes).map_err(|e| format!("{input}: {e}"))?;
    let library = trigon_studio::material::library();
    let mut put = |target: trigon_studio::Target, id: &str| -> Result<(), String> {
        let m = library.iter().find(|m| m.id == id).ok_or_else(|| format!("no material `{id}` (trigon-cli materials lists them)"))?;
        if !doc.studio.materials.iter().any(|x| x.id == m.id) {
            doc.studio.materials.push(m.clone());
        }
        doc.studio.assign(target, id);
        Ok(())
    };
    for spec in flags(args, "--body") {
        let (body, id) = spec.split_once('=').ok_or_else(|| format!("--body wants BODY=MATERIAL, not `{spec}`"))?;
        put(trigon_studio::Target::Body { body: body.to_owned() }, id)?;
    }
    for spec in flags(args, "--face") {
        let (at, id) = spec.split_once('=').ok_or_else(|| format!("--face wants BODY:FACE=MATERIAL, not `{spec}`"))?;
        let (body, face) = at.rsplit_once(':').ok_or_else(|| format!("--face wants BODY:FACE=MATERIAL, not `{spec}`"))?;
        let face = face.parse::<u32>().map_err(|_| format!("--face: `{face}` is not a face number"))?;
        put(trigon_studio::Target::Face { body: body.to_owned(), face }, id)?;
    }
    if doc.studio.scenes.is_empty() {
        doc.studio.scenes.push(trigon_studio::Scene::default());
    }
    if let Some(preset) = flag(args, "--lighting") {
        if !trigon_render::env::Environment::PRESETS.contains(&preset) {
            return Err(format!("--lighting: no preset `{preset}` ({})", trigon_render::env::Environment::PRESETS.join(", ")));
        }
        for scene in &mut doc.studio.scenes {
            scene.lighting.preset = preset.to_owned();
        }
    }
    let bytes = doc.to_bytes().map_err(|e| e.to_string())?;
    std::fs::write(out, bytes).map_err(|e| format!("{out}: {e}"))?;
    println!("{out}: {} materials on {} parts", doc.studio.materials.len(), doc.studio.assignments.len());
    Ok(())
}

/// Screenshots (the `screenshot` tool) drawn offscreen on this machine's GPU.
fn install_screenshots() {
    solidcraft_engine::capture::install(std::sync::Arc::new(|scene, cam, w, h| {
        let (rgba, renderer) = solidcraft_gpu::env::headless_rgba(scene, cam, w, h)?;
        Ok(solidcraft_engine::capture::Picture { rgba, renderer })
    }));
}

/// The MCP server: Trigon's CAD, robotics, URDF, dynamics simulation, studio looks and analysis
/// tools over stdio or Streamable HTTP (`--http 127.0.0.1:PORT`).
pub fn mcp(args: &[String]) -> Result<(), String> {
    install_screenshots();
    let options = solidcraft_mcp::Options::from_args_and_env(args)?;
    let scope = (!args.iter().any(|a| a == "--allow-any-path"))
        .then(|| solidcraft_mcp::agent_scope(flags(args, "--allow-path").into_iter().map(std::path::PathBuf::from)));
    if let Some(s) = &scope {
        let roots: Vec<String> = s.roots().iter().map(|r| r.display().to_string()).collect();
        eprintln!("trigon mcp: files limited to {} and the open design's folder (--allow-path DIR adds one)", roots.join(", "));
    }
    // Agents open and save .trigon documents too, rendering with their looks.
    let looks = crate::document::register();
    let session = match flag(args, "--in") {
        Some(path) => {
            let (session, studio) = load_document(path)?;
            if let Ok(mut l) = looks.write() {
                *l = studio;
            }
            session
        }
        None => Session::default(),
    };
    let mut server = crate::mcp::TrigonServer::new(session, looks, scope, options);
    if let Some(addr_str) = flag(args, "--http") {
        let addr: std::net::SocketAddr = addr_str.parse().map_err(|_| format!("--http expects HOST:PORT (e.g. 127.0.0.1:8765), not `{addr_str}`"))?;
        let token = flag(args, "--http-token")
            .map(str::to_owned)
            .or_else(|| std::env::var("TRIGON_MCP_TOKEN").ok().filter(|t| !t.is_empty()))
            .ok_or("--http requires a bearer token via --http-token TOKEN or TRIGON_MCP_TOKEN")?;
        eprintln!("trigon mcp: serving Streamable HTTP on http://{addr}/mcp");
        server.serve_http(addr, solidcraft_mcp_server::HttpConfig::new(token)).map_err(|e| e.to_string())
    } else {
        server.serve(std::io::BufReader::new(std::io::stdin()), std::io::stdout()).map_err(|e| e.to_string())
    }
}

/// `trigon-cli robot build|simulate|inspect`: build starter robots (SO-101, MicroDuck), run
/// actuated dynamics simulations, and export `.trigon` / URDF / MJCF directly from the CLI.
pub fn robot(args: &[String]) -> Result<(), String> {
    match args.first().map(String::as_str) {
        Some("build") => {
            let preset = args.get(1).filter(|a| !a.starts_with('-')).ok_or("robot build needs a preset: so-101 or microduck")?;
            let servo = flag(args, "--servo").unwrap_or("sts3215");
            let scale =
                flag(args, "--scale").map(|s| s.parse::<f64>().map_err(|_| format!("--scale wants a number, not `{s}`"))).transpose()?.unwrap_or(1.0);
            let grounded = !args.iter().any(|a| a == "--free");
            let mut session = Session::default();
            let mut studio = trigon_studio::Studio::default();
            let mut report = trigon_core::robots::build_robot(
                &mut session,
                &mut studio,
                &json!({ "preset": preset, "servo": servo, "scale": scale, "grounded": grounded }),
            )?;
            if let Some(out) = flag(args, "--out") {
                let design = solidcraft_engine::io::write_design(&session.doc).map_err(|e| e.to_string())?;
                let bytes = trigon_studio::Document { design, studio }.to_bytes().map_err(|e| e.to_string())?;
                std::fs::write(out, bytes).map_err(|e| format!("{out}: {e}"))?;
                if let Some(obj) = report.as_object_mut() {
                    obj.insert("out".into(), json!(out));
                }
            }
            if let Some(urdf_out) = flag(args, "--urdf") {
                session.execute("file.export_urdf", &json!({ "path": urdf_out })).map_err(|e| e.to_string())?;
                if let Some(obj) = report.as_object_mut() {
                    obj.insert("urdf".into(), json!(urdf_out));
                }
            }
            if let Some(mjcf_out) = flag(args, "--mjcf") {
                session.execute("file.export_mjcf", &json!({ "path": mjcf_out })).map_err(|e| e.to_string())?;
                if let Some(obj) = report.as_object_mut() {
                    obj.insert("mjcf".into(), json!(mjcf_out));
                }
            }
            println!("{}", serde_json::to_string_pretty(&report).unwrap_or_default());
            Ok(())
        }
        Some("simulate") => {
            let input = args.get(1).filter(|a| !a.starts_with('-')).ok_or("robot simulate needs a preset (so-101|microduck) or design/URDF file")?;
            let servo = flag(args, "--servo").unwrap_or("sts3215");
            let (mut session, _studio) = load_robot_or_preset(input, servo)?;
            let preset = flag(args, "--preset").unwrap_or("auto");
            let duration = flag(args, "--duration")
                .map(|s| s.parse::<f64>().map_err(|_| format!("--duration wants a number, not `{s}`")))
                .transpose()?
                .unwrap_or(2.0);
            let frames = flag(args, "--frames")
                .map(|s| s.parse::<u64>().map_err(|_| format!("--frames wants a whole number, not `{s}`")))
                .transpose()?
                .unwrap_or(40);
            let sim = trigon_core::robots::simulate_robot(
                &mut session,
                &json!({ "preset": preset, "duration": duration, "frames": frames, "step": 0.002 }),
            )?;
            if let Some(out) = flag(args, "--out") {
                std::fs::write(out, serde_json::to_string_pretty(&sim).unwrap_or_default()).map_err(|e| format!("{out}: {e}"))?;
            }
            let summary = json!({
                "preset": sim["preset"],
                "joints": sim["joints"],
                "frames": sim["frames"].as_array().map_or(0, Vec::len),
                "impacts": sim["impacts"],
                "summary": sim["summary"],
                "max_constraint_error": sim["max_constraint_error"],
            });
            println!("{}", serde_json::to_string_pretty(&summary).unwrap_or_default());
            Ok(())
        }
        Some("inspect") => {
            let input = args.get(1).filter(|a| !a.starts_with('-')).ok_or("robot inspect needs a preset (so-101|microduck) or design/URDF file")?;
            let servo = flag(args, "--servo").unwrap_or("sts3215");
            let (mut session, _) = load_robot_or_preset(input, servo)?;
            let info = trigon_core::robots::inspect_robot(&mut session)?;
            println!("{}", serde_json::to_string_pretty(&info).unwrap_or_default());
            Ok(())
        }
        Some("audit") => {
            let input = args.get(1).filter(|a| !a.starts_with('-')).ok_or("robot audit needs a preset (so-101|microduck) or design/URDF file")?;
            let servo = flag(args, "--servo").unwrap_or("sts3215");
            let (mut session, _) = load_robot_or_preset(input, servo)?;
            let preset = flag(args, "--preset").unwrap_or("rest");
            let samples = flag(args, "--samples")
                .map(|s| s.parse::<u64>().map_err(|_| format!("--samples wants a whole number, not `{s}`")))
                .transpose()?
                .unwrap_or(5);
            let min_volume = flag(args, "--min-volume")
                .map(|s| s.parse::<f64>().map_err(|_| format!("--min-volume wants a number, not `{s}`")))
                .transpose()?
                .unwrap_or(0.05);
            let include_internal = args.iter().any(|a| a == "--internal");
            let report = trigon_core::robots::audit_robot(
                &mut session,
                &json!({
                    "preset": preset,
                    "samples": samples,
                    "min_volume": min_volume,
                    "include_internal": include_internal,
                    "servo": servo,
                }),
            )?;
            println!("{}", serde_json::to_string_pretty(&report).unwrap_or_default());
            Ok(())
        }
        _ => Err("robot subcommands: build, simulate, inspect, audit".into()),
    }
}

fn load_robot_or_preset(input: &str, servo: &str) -> Result<(Session, Option<trigon_studio::Studio>), String> {
    if trigon_core::robots::PRESETS.contains(&input.to_ascii_lowercase().as_str()) {
        let mut session = Session::default();
        let mut studio = trigon_studio::Studio::default();
        trigon_core::robots::build_robot(&mut session, &mut studio, &json!({ "preset": input, "servo": servo }))?;
        Ok((session, Some(studio)))
    } else if input.to_ascii_lowercase().ends_with(".urdf") {
        let mut session = Session::default();
        let mut studio = trigon_studio::Studio::default();
        trigon_core::robots::import_urdf(&mut session, &mut studio, &json!({ "path": input }))?;
        Ok((session, Some(studio)))
    } else {
        load_document(input)
    }
}

/// What `trigon-cli render` was asked for.
#[derive(Debug, PartialEq)]
struct RenderArgs {
    input: String,
    out: String,
    samples: Option<u32>,
    width: Option<u32>,
    height: Option<u32>,
    preview: bool,
    transparent: bool,
    overwrite: bool,
    timeout: u64,
    /// (yaw, pitch) in radians, when a view was asked for.
    view: Option<(f64, f64)>,
}

fn render_args(args: &[String]) -> Result<RenderArgs, String> {
    let input = args.first().filter(|p| !p.starts_with('-')).ok_or("render needs a design or script")?.clone();
    let number = |name: &str| -> Result<Option<u64>, String> {
        flag(args, name).map(|v| v.parse::<u64>().map_err(|_| format!("{name} wants a whole number, not `{v}`"))).transpose()
    };
    let small = |name: &str| -> Result<Option<u32>, String> {
        number(name)?.map(|v| u32::try_from(v).map_err(|_| format!("{name} is too large"))).transpose()
    };
    let known = ["--out", "--samples", "--width", "--height", "--timeout", "--preview", "--transparent", "--overwrite", "--view", "--yaw", "--pitch"];
    if let Some(unknown) = args[1..].iter().filter(|a| a.starts_with("--")).find(|a| !known.contains(&a.as_str())) {
        return Err(format!("render: unknown option {unknown}"));
    }
    let named = flag(args, "--view")
        .map(|v| {
            solidcraft_viewport::StandardView::parse(v)
                .map(|s| s.angles())
                .ok_or_else(|| format!("render: --view is front, back, left, right, top, bottom or iso, not `{v}`"))
        })
        .transpose()?;
    let degrees = |name: &str| -> Result<Option<f64>, String> {
        flag(args, name)
            .map(|v| v.parse::<f64>().ok().filter(|d| d.is_finite()).map(f64::to_radians).ok_or_else(|| format!("{name} wants degrees, not `{v}`")))
            .transpose()
    };
    let (yaw, pitch) = (degrees("--yaw")?, degrees("--pitch")?);
    let view = match (named, yaw, pitch) {
        (None, None, None) => None,
        (base, yaw, pitch) => {
            let (y0, p0) = base.unwrap_or((0.0, 0.0));
            let p = p0 + pitch.unwrap_or(0.0);
            if !(-std::f64::consts::FRAC_PI_2..=std::f64::consts::FRAC_PI_2).contains(&p) {
                return Err("render: the view's pitch must stay within ±90°".into());
            }
            Some((y0 + yaw.unwrap_or(0.0), p))
        }
    };
    let timeout = number("--timeout")?.unwrap_or(600);
    if !(1..=3600).contains(&timeout) {
        return Err("render: --timeout must be 1..3600 seconds".into());
    }
    Ok(RenderArgs {
        input,
        out: flag(args, "--out").ok_or("render needs --out FILE.png")?.to_owned(),
        samples: small("--samples")?,
        width: small("--width")?,
        height: small("--height")?,
        preview: args.iter().any(|a| a == "--preview"),
        transparent: args.iter().any(|a| a == "--transparent"),
        overwrite: args.iter().any(|a| a == "--overwrite"),
        timeout,
        view,
    })
}

/// A render of a design to a PNG through the same engine commands as the Render workspace.
pub fn render(args: &[String]) -> Result<(), String> {
    let a = render_args(args)?;
    let request = crate::batch::Render {
        width: a.width,
        height: a.height,
        samples: a.samples,
        preview: a.preview,
        transparent: a.transparent,
        overwrite: a.overwrite,
        timeout_s: a.timeout,
        view: a.view,
    };
    let report = crate::batch::render(&a.input, &a.out, &request)?;
    println!("{}", serde_json::to_string_pretty(&report).unwrap_or_default());
    Ok(())
}

/// The clip `animate` renders: the document scene's, else a turntable, with the options over it.
fn animation_args(args: &[String], from_document: Option<trigon_studio::Animation>) -> Result<trigon_studio::Animation, String> {
    let known = ["--out", "--frames", "--fps", "--turn", "--explode", "--samples", "--width", "--height", "--preview", "--apng"];
    if let Some(unknown) = args.iter().skip(1).filter(|a| a.starts_with("--")).find(|a| !known.contains(&a.as_str())) {
        return Err(format!("animate: unknown option {unknown}"));
    }
    let whole = |name: &str| -> Result<Option<u32>, String> {
        flag(args, name).map(|v| v.parse::<u32>().map_err(|_| format!("{name} wants a whole number, not `{v}`"))).transpose()
    };
    let mut a = from_document.unwrap_or_else(trigon_studio::Animation::turntable);
    if let Some(n) = whole("--frames")? {
        a.frames = n;
    }
    if let Some(n) = whole("--fps")? {
        a.fps = n;
    }
    if let Some(t) = flag(args, "--turn") {
        a.turn_degrees = t.parse::<f32>().map_err(|_| format!("--turn wants degrees, not `{t}`"))?;
    }
    if let Some(view) = flag(args, "--explode") {
        a.explode = Some(view.to_owned());
    }
    a.check().map_err(|e| e.to_string())?;
    Ok(a)
}

/// `trigon-cli animate`.
pub fn animate(args: &[String]) -> Result<(), String> {
    let input = args.first().filter(|p| !p.starts_with('-')).ok_or("animate needs a design or document")?;
    let out = flag(args, "--out").ok_or("animate needs --out DIR")?;
    let (mut session, studio) = load_document(input)?;
    let clip = studio.as_ref().and_then(|s| s.scene().and_then(|s| s.animation.clone()));
    let animation = animation_args(args, clip)?;
    let whole = |name: &str| -> Result<Option<u32>, String> {
        flag(args, name).map(|v| v.parse::<u32>().map_err(|_| format!("{name} wants a whole number, not `{v}`"))).transpose()
    };
    let defaults = crate::animate::Options::default();
    let options = crate::animate::Options {
        width: whole("--width")?.unwrap_or(defaults.width),
        height: whole("--height")?.unwrap_or(defaults.height),
        samples: whole("--samples")?.or(defaults.samples),
        preview: args.iter().any(|a| a == "--preview"),
        ..defaults
    };
    let started = std::time::Instant::now();
    let frames = crate::animate::render(&mut session, studio, &animation, &options, std::path::Path::new(out), |done, total| {
        eprint!("\rframe {done}/{total}");
    })?;
    eprintln!();
    if let Some(apng) = flag(args, "--apng") {
        crate::animate::write_apng(&frames, animation.fps, std::path::Path::new(apng))?;
    }
    println!(
        "{}",
        json!({ "frames": frames.len(), "fps": animation.fps, "seconds": animation.seconds(), "dir": out, "apng": flag(args, "--apng"), "took_s": started.elapsed().as_secs_f64() })
    );
    Ok(())
}

fn check_options(command: &str, args: &[String], known: &[&str], switches: &[&str]) -> Result<(), String> {
    let mut i = 1;
    while let Some(a) = args.get(i) {
        if switches.contains(&a.as_str()) {
            i += 1;
        } else if known.contains(&a.as_str()) {
            if args.get(i + 1).is_none() {
                return Err(format!("{command}: {a} needs a value"));
            }
            i += 2;
        } else {
            return Err(format!("{command}: unknown option {a}"));
        }
    }
    Ok(())
}

/// `trigon-cli faces`.
pub fn faces(args: &[String]) -> Result<(), String> {
    check_options("faces", args, &["--body"], &[])?;
    let input = args.first().filter(|p| !p.starts_with('-')).ok_or("faces needs a design")?;
    let body = flag(args, "--body").ok_or("faces needs --body NAME")?;
    let (session, _) = load_document(input)?;
    let part = crate::analysis::part_named(&session, body)?;
    println!("{}", serde_json::to_string_pretty(&crate::analysis::faces(&part)).map_err(|e| e.to_string())?);
    Ok(())
}

fn face_number(spec: &str, what: &str) -> Result<u32, String> {
    spec.trim().parse::<u32>().map_err(|_| format!("{what}: `{spec}` is not a face number"))
}

/// The study `stress` runs, from its options.
fn stress_study(args: &[String]) -> Result<trigon_sim::Study, String> {
    check_options("stress", args, &["--body", "--fix", "--force", "--pressure", "--material", "--elements", "--out"], &[])?;
    let fixed = flags(args, "--fix").into_iter().map(|f| face_number(f, "--fix")).collect::<Result<Vec<_>, _>>()?;
    if fixed.is_empty() {
        return Err("stress needs at least one --fix FACE (trigon-cli faces lists them)".into());
    }
    let mut loads = Vec::new();
    for spec in flags(args, "--force") {
        let (face, v) = spec.split_once('=').ok_or_else(|| format!("--force wants FACE=X,Y,Z, not `{spec}`"))?;
        let v: Vec<f64> =
            v.split(',').map(|c| c.trim().parse::<f64>()).collect::<Result<_, _>>().map_err(|_| format!("--force: `{v}` is not X,Y,Z"))?;
        let [x, y, z] = v[..] else { return Err(format!("--force: `{spec}` needs three components")) };
        loads.push(trigon_sim::Load::Force { faces: vec![face_number(face, "--force")?], force: [x, y, z] });
    }
    for spec in flags(args, "--pressure") {
        let (face, p) = spec.split_once('=').ok_or_else(|| format!("--pressure wants FACE=MPA, not `{spec}`"))?;
        let pressure = p.trim().parse::<f64>().map_err(|_| format!("--pressure: `{p}` is not a number"))?;
        loads.push(trigon_sim::Load::Pressure { faces: vec![face_number(face, "--pressure")?], pressure });
    }
    if loads.is_empty() {
        return Err("stress needs a load: --force FACE=X,Y,Z or --pressure FACE=MPA".into());
    }
    let material = crate::analysis::sim_material(flag(args, "--material").unwrap_or("steel"))?;
    let mut study = trigon_sim::Study::new(material, fixed, loads);
    if let Some(n) = flag(args, "--elements") {
        let n = n.parse::<usize>().map_err(|_| format!("--elements wants a whole number, not `{n}`"))?;
        study.resolution = trigon_sim::Resolution::TargetElements(n);
    }
    Ok(study)
}

/// `trigon-cli stress`.
pub fn stress(args: &[String]) -> Result<(), String> {
    let input = args.first().filter(|p| !p.starts_with('-')).ok_or("stress needs a design")?;
    let body = flag(args, "--body").ok_or("stress needs --body NAME")?;
    let study = stress_study(args)?;
    let (session, _) = load_document(input)?;
    let part = crate::analysis::part_named(&session, body)?;
    let started = std::time::Instant::now();
    let r = crate::analysis::stress(&part, &study, &std::sync::atomic::AtomicBool::new(false))?;
    let summary = json!({
        "body": body,
        "max_von_mises_mpa": r.max_von_mises,
        "max_von_mises_at": r.max_von_mises_at,
        "max_displacement_mm": r.max_displacement,
        "max_displacement_at": r.max_displacement_at,
        "reaction_n": r.reaction_force,
        "applied_n": r.applied_force,
        "safety_factor": r.safety_factor,
        "elements": r.element_count,
        "voxel_mm": r.voxel_size,
        "iterations": r.iterations,
        "took_s": started.elapsed().as_secs_f64(),
    });
    if let Some(out) = flag(args, "--out") {
        let full = json!({ "summary": summary, "results": r });
        std::fs::write(out, serde_json::to_vec_pretty(&full).map_err(|e| e.to_string())?).map_err(|e| format!("{out}: {e}"))?;
    }
    println!("{}", serde_json::to_string_pretty(&summary).map_err(|e| e.to_string())?);
    Ok(())
}

/// The wind-tunnel case from `flow`'s flags.
fn flow_case(args: &[String]) -> Result<trigon_flow::Case, String> {
    check_options("flow", args, &["--velocity", "--fluid", "--cells", "--flow-times", "--out"], &[])?;
    let v = flag(args, "--velocity").ok_or("flow needs --velocity X,Y,Z (m/s)")?;
    let parts: Vec<f64> =
        v.split(',').map(|c| c.trim().parse::<f64>()).collect::<Result<_, _>>().map_err(|_| format!("--velocity: `{v}` is not X,Y,Z"))?;
    let [x, y, z] = parts[..] else { return Err(format!("--velocity: `{v}` needs three components")) };
    let mut case = trigon_flow::Case::new(crate::analysis::fluid(flag(args, "--fluid").unwrap_or("air"))?, [x, y, z]);
    if let Some(n) = flag(args, "--cells") {
        case.resolution = trigon_flow::Resolution::CellsAcross(n.parse::<u32>().map_err(|_| format!("--cells wants a whole number, not `{n}`"))?);
    }
    if let Some(t) = flag(args, "--flow-times") {
        let t = t.parse::<f64>().map_err(|_| format!("--flow-times wants a number, not `{t}`"))?;
        if !(t.is_finite() && t > 0.0) {
            return Err("--flow-times must be positive".into());
        }
        case.duration = trigon_flow::Duration::FlowTimes(t);
    }
    Ok(case)
}

/// `trigon-cli flow`.
pub fn flow(args: &[String]) -> Result<(), String> {
    let input = args.first().filter(|p| !p.starts_with('-')).ok_or("flow needs a design")?;
    let case = flow_case(args)?;
    let (session, _) = load_document(input)?;
    let part = crate::analysis::merged(&crate::analysis::parts(&session)?);
    let started = std::time::Instant::now();
    let r = crate::analysis::flow(&part, &case, &std::sync::atomic::AtomicBool::new(false), &mut |p| {
        eprint!("\rstep {}/{}  drag {:.4} N", p.step, p.total_steps, p.drag_n);
    })?;
    eprintln!();
    let summary = json!({
        "drag_n": r.drag_n, "lift_n": r.lift_n, "side_n": r.side_n,
        "drag_coefficient": r.drag_coefficient, "lift_coefficient": r.lift_coefficient,
        "reynolds": r.reynolds, "frontal_area_m2": r.frontal_area_m2,
        "cells": r.lattice.cells, "steps": r.steps, "converged": r.converged,
        "took_s": started.elapsed().as_secs_f64(),
    });
    if let Some(out) = flag(args, "--out") {
        std::fs::write(out, serde_json::to_vec_pretty(&json!({ "summary": summary, "results": r })).map_err(|e| e.to_string())?)
            .map_err(|e| format!("{out}: {e}"))?;
    }
    println!("{}", serde_json::to_string_pretty(&summary).map_err(|e| e.to_string())?);
    Ok(())
}

/// The drawing options from `drawing`'s flags.
fn drawing_options(args: &[String], name: &str) -> Result<trigon_drawing::DrawingOptions, String> {
    use trigon_drawing::{Orientation, Projection, SheetSize};
    check_options("drawing", args, &["--out", "--sheet", "--title"], &["--portrait", "--third-angle", "--no-dimensions"])?;
    let mut o = crate::analysis::drawing_options(name);
    if let Some(sheet) = flag(args, "--sheet") {
        o.sheet = match sheet.to_ascii_uppercase().as_str() {
            "A4" => SheetSize::A4,
            "A3" => SheetSize::A3,
            "A2" => SheetSize::A2,
            "A1" => SheetSize::A1,
            "A0" => SheetSize::A0,
            "ANSI-A" => SheetSize::AnsiA,
            "ANSI-B" => SheetSize::AnsiB,
            "ANSI-C" => SheetSize::AnsiC,
            "ANSI-D" => SheetSize::AnsiD,
            "ANSI-E" => SheetSize::AnsiE,
            _ => return Err(format!("--sheet: no sheet `{sheet}` (A4..A0, ANSI-A..ANSI-E)")),
        };
    }
    if args.iter().any(|a| a == "--portrait") {
        o.orientation = Orientation::Portrait;
    }
    if args.iter().any(|a| a == "--third-angle") {
        o.projection = Projection::ThirdAngle;
    }
    if args.iter().any(|a| a == "--no-dimensions") {
        o.dimensions = false;
        o.hole_diameters = false;
    }
    if let Some(t) = flag(args, "--title") {
        o.title = t.to_owned();
    }
    Ok(o)
}

/// `trigon-cli drawing`.
pub fn drawing(args: &[String]) -> Result<(), String> {
    let input = args.first().filter(|p| !p.starts_with('-')).ok_or("drawing needs a design")?;
    let out = flag(args, "--out").ok_or("drawing needs --out FILE.pdf|svg|dxf")?;
    let (session, _) = load_document(input)?;
    let options = drawing_options(args, &session.doc.name)?;
    let d = crate::analysis::drawing(&crate::analysis::parts(&session)?, &options)?;
    let ext = std::path::Path::new(out).extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
    let bytes = match ext.as_str() {
        "pdf" => d.to_pdf(),
        "svg" => d.to_svg().into_bytes(),
        "dxf" => d.to_dxf().into_bytes(),
        _ => return Err(format!("drawing: --out must end in .pdf, .svg or .dxf, not `{out}`")),
    };
    std::fs::write(out, &bytes).map_err(|e| format!("{out}: {e}"))?;
    println!("{}", json!({ "out": out, "bytes": bytes.len(), "scale": format!("{:?}", d.scale) }));
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(s: &str) -> Vec<String> {
        s.split_whitespace().map(str::to_owned).collect()
    }

    /// Render options are read as given; a missing output, a bad number or an unknown option is
    /// an error, not a guess.
    #[test]
    fn render_options_are_read_and_mistakes_are_errors() {
        let parsed = render_args(&args("part.solidcraft --out p.png --samples 16 --width 800 --transparent"));
        assert!(parsed.is_ok(), "{parsed:?}");
        let Ok(a) = parsed else { return };
        assert_eq!((a.input.as_str(), a.out.as_str(), a.samples, a.width, a.height), ("part.solidcraft", "p.png", Some(16), Some(800), None));
        assert!(a.transparent && !a.preview && !a.overwrite);
        assert_eq!(a.timeout, 600);
        assert_eq!(a.view, None);
        let near = |v: Option<(f64, f64)>, yaw: f64, pitch: f64| {
            v.is_some_and(|(y, p)| (y - yaw.to_radians()).abs() < 1e-12 && (p - pitch.to_radians()).abs() < 1e-12)
        };
        let right = render_args(&args("d --out p.png --view right")).map(|a| a.view);
        assert!(matches!(right, Ok(v) if near(v, -90.0, 0.0)), "{right:?}");
        let turned = render_args(&args("d --out p.png --view front --yaw 30 --pitch 20")).map(|a| a.view);
        assert!(matches!(turned, Ok(v) if near(v, 30.0, 20.0)), "{turned:?}");
        for bad in [
            "part.solidcraft",
            "--out p.png",
            "part.solidcraft --out p.png --samples x",
            "part.solidcraft --out p.png --sample 4",
            "part.solidcraft --out p.png --timeout 0",
            "part.solidcraft --out p.png --view sideways",
            "part.solidcraft --out p.png --yaw north",
            "part.solidcraft --out p.png --view top --pitch 10",
        ] {
            assert!(render_args(&args(bad)).is_err(), "{bad}");
        }
    }

    /// `animate` starts from the document's clip, else a turntable, and options override it;
    /// bad values are errors.
    #[test]
    fn animate_options_are_read_over_the_clip() -> Result<(), String> {
        let a = animation_args(&args("doc.trigon --out d --frames 12 --turn 90 --explode Out"), None)?;
        assert_eq!((a.frames, a.fps, a.turn_degrees, a.explode.as_deref()), (12, 24, 90.0, Some("Out")));
        let mine = trigon_studio::Animation { frames: 30, fps: 30, ..trigon_studio::Animation::turntable() };
        let b = animation_args(&args("doc.trigon --out d"), Some(mine.clone()))?;
        assert_eq!(b, mine);
        for bad in ["d --out x --frames 0", "d --out x --fps nope", "d --out x --turn nan", "d --out x --spin 3"] {
            assert!(animation_args(&args(bad), None).is_err(), "{bad}");
        }
        Ok(())
    }

    /// `stress` reads its supports, loads and material; mistakes are errors.
    #[test]
    fn stress_options_are_read_and_mistakes_are_errors() -> Result<(), String> {
        let s = stress_study(&args("d --body B --fix 1 --fix 2 --force 3=0,0,-100 --pressure 4=0.5 --material abs --elements 500"))?;
        assert_eq!(s.fixed_faces, vec![1, 2]);
        assert_eq!(s.loads.len(), 2);
        assert_eq!(s.material.youngs_modulus, 2300.0);
        assert!(matches!(s.resolution, trigon_sim::Resolution::TargetElements(500)));
        for bad in [
            "d --body B --force 3=0,0,-1",
            "d --body B --fix 1",
            "d --body B --fix x --force 3=0,0,1",
            "d --body B --fix 1 --force 3=0,1",
            "d --body B --fix 1 --force 3=0,0,1 --material cheese",
            "d --body B --fix 1 --force 3=0,0,1 --spin",
        ] {
            assert!(stress_study(&args(bad)).is_err(), "{bad}");
        }
        Ok(())
    }

    #[test]
    fn flow_options_are_read_and_mistakes_are_errors() -> Result<(), String> {
        let c = flow_case(&args("d --velocity 0,-12.5,0 --fluid water --cells 48 --flow-times 6"))?;
        assert_eq!(c.velocity, [0.0, -12.5, 0.0]);
        assert_eq!(c.fluid.density, trigon_flow::Fluid::WATER_20C.density);
        assert!(matches!(c.resolution, trigon_flow::Resolution::CellsAcross(48)));
        assert!(matches!(c.duration, trigon_flow::Duration::FlowTimes(t) if t == 6.0));
        for bad in ["d", "d --velocity 1,2", "d --velocity 1,2,3 --fluid lava", "d --velocity 1,0,0 --flow-times -1", "d --velocity 1,0,0 --wind"] {
            assert!(flow_case(&args(bad)).is_err(), "{bad}");
        }
        Ok(())
    }

    #[test]
    fn drawing_options_are_read_and_mistakes_are_errors() -> Result<(), String> {
        let o = drawing_options(&args("d --out x.pdf --sheet a4 --portrait --third-angle --title Bracket"), "Part")?;
        assert_eq!(
            (o.sheet, o.orientation, o.projection, o.title.as_str()),
            (trigon_drawing::SheetSize::A4, trigon_drawing::Orientation::Portrait, trigon_drawing::Projection::ThirdAngle, "Bracket")
        );
        assert!(drawing_options(&args("d --out x.pdf --sheet B7"), "P").is_err());
        assert!(drawing_options(&args("d --out x.pdf --colour"), "P").is_err());
        Ok(())
    }

    /// A JSON script builds its design, and a missing file says which.
    #[test]
    fn a_script_builds_its_design() {
        let dir = std::env::temp_dir().join(format!("trigon-cli-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let path = dir.join("box.json");
        let script = json!({"commands": [{"command": "solid.box", "params": {"length": 20, "width": 10, "height": 5}}]});
        assert!(std::fs::write(&path, script.to_string()).is_ok());
        let session = load(&path.display().to_string());
        assert!(session.as_ref().is_ok_and(|s| s.world_state().is_ok_and(|w| w.bodies.len() == 1)), "{:?}", session.err());
        let missing = load(&dir.join("none.json").display().to_string());
        assert!(missing.is_err_and(|e| e.contains("none.json")));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A saved design opens with the model its file keeps instead of evaluating its timeline
    /// again (a lens with patterned grooves took 16 minutes to open for every render). A
    /// restored model carries the feature times the file saved, bit for bit; evaluating again
    /// measures new ones.
    #[test]
    fn a_saved_design_opens_without_evaluating_again() -> Result<(), String> {
        let dir = std::env::temp_dir().join(format!("trigon-cache-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let path = |p: &std::path::Path| p.display().to_string();
        let design = dir.join("ring.solidcraft");
        let mut s = Session::default();
        for (cmd, p) in [
            ("solid.cylinder", json!({"radius": 34, "height": 20, "body_name": "Ring"})),
            ("solid.cylinder", json!({"radius": 30, "height": 20, "operation": "cut", "targets": ["Ring"]})),
            (
                "solid.box",
                json!({"length": 4, "width": 1.5, "height": 10, "center": [34, 0, 10], "operation": "cut", "targets": ["Ring"], "name": "Slot"}),
            ),
            ("solid.pattern.circular", json!({"features": ["Slot"], "axis": "Z", "count": 12})),
            ("file.save_as", json!({"path": path(&design)})),
        ] {
            s.execute(cmd, &p).map_err(|e| format!("{cmd}: {e}"))?;
        }
        let times = |s: &Session| s.model.results.iter().map(|r| r.ms.to_bits()).collect::<Vec<_>>();
        let bytes = std::fs::read(&design).map_err(|e| e.to_string())?;
        let file = solidcraft_engine::io::read_design_bytes(bytes, None::<fn(solidcraft_engine::io::DesignPreview)>).map_err(|e| e.to_string())?;
        if file.model.is_none() {
            return Err("the file keeps no model".into());
        }
        let restored = times(&Session::opened(file.doc, file.model.as_ref()));
        let plain = load(&path(&design))?;
        if times(&plain) != restored {
            return Err("load evaluated the design again".into());
        }
        let trigon = dir.join("ring.trigon");
        look(&args(&format!("{} --out {} --body Ring=chrome", path(&design), path(&trigon))))?;
        let (wrapped, _) = load_document(&path(&trigon))?;
        if times(&wrapped) != restored {
            return Err("load_document evaluated the design again".into());
        }
        if wrapped.world_state().map_err(|e| e.to_string())?.bodies.len() != 1 {
            return Err("the ring is not there".into());
        }
        let _ = std::fs::remove_dir_all(&dir);
        Ok(())
    }

    /// `trigon-cli look` makes a Trigon document of a design with library materials, and it opens
    /// back as that design with those materials; a material not in the library is an error.
    #[test]
    fn look_makes_a_document_that_opens_with_its_materials() {
        // Building a design clears the process's looks; take turns with the tests that set them.
        let _turn = crate::document::LOOKS_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let dir = std::env::temp_dir().join(format!("trigon-look-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let script = dir.join("box.json");
        let design = dir.join("box.solidcraft");
        let doc = dir.join("box.trigon");
        let path = |p: &std::path::Path| p.display().to_string();
        let box_script = json!({"commands": [{"command": "solid.box", "params": {"length": 20, "width": 10, "height": 5}}]});
        assert!(std::fs::write(&script, box_script.to_string()).is_ok());
        let built = load(&path(&script));
        assert!(built.is_ok(), "{:?}", built.as_ref().err());
        let Ok(built) = built else { return };
        assert!(solidcraft_engine::io::write_design(&built.doc).is_ok_and(|bytes| std::fs::write(&design, bytes).is_ok()));
        let made = look(&args(&format!("{} --out {} --body Body1=chrome --face Body1:3=glass-clear", path(&design), path(&doc))));
        assert!(made.is_ok(), "{made:?}");
        let opened = load_document(&path(&doc));
        assert!(opened.is_ok(), "{:?}", opened.as_ref().err());
        let Ok((session, studio)) = opened else { return };
        assert_eq!(session.world_state().map(|w| w.bodies.len()).ok(), Some(1), "the design");
        let studio = studio.unwrap_or_default();
        assert_eq!(studio.material_for("Body1", 0).map(|m| m.id.as_str()), Some("chrome"));
        assert_eq!(studio.material_for("Body1", 3).map(|m| m.id.as_str()), Some("glass-clear"));
        assert_eq!(studio.scenes.len(), 1, "a default scene");
        let unknown = look(&args(&format!("{} --out {} --body Body1=unobtainium", path(&design), path(&doc))));
        assert!(unknown.is_err_and(|e| e.contains("unobtainium")));
        assert!(look(&args(&format!("{} --out {} --face Body1=chrome", path(&design), path(&doc)))).is_err());
        assert!(look(&args(&format!("{} --out {} --lighting neon", path(&design), path(&doc)))).is_err_and(|e| e.contains("softbox")));
        assert!(look(&args(&format!("{} --out {} --lighting softbox", path(&design), path(&doc)))).is_ok());
        let lit = load_document(&path(&doc)).map(|(_, s)| s.unwrap_or_default());
        assert_eq!(lit.ok().and_then(|s| s.scene().map(|sc| sc.lighting.preset.clone())), Some("softbox".to_string()));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// `trigon-cli look` on a design script builds the design and keeps that, as `render` reads a
    /// script: the document opens as the built design, not the script's text.
    #[test]
    fn look_builds_a_script_before_keeping_it() {
        // Building a design clears the process's looks; take turns with the tests that set them.
        let _turn = crate::document::LOOKS_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let dir = std::env::temp_dir().join(format!("trigon-look-script-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let script = dir.join("box.json");
        let doc = dir.join("box.trigon");
        let path = |p: &std::path::Path| p.display().to_string();
        let box_script = json!({"commands": [{"command": "solid.box", "params": {"length": 20, "width": 10, "height": 5}}]});
        assert!(std::fs::write(&script, box_script.to_string()).is_ok());
        let made = look(&args(&format!("{} --out {} --body Body1=chrome", path(&script), path(&doc))));
        assert!(made.is_ok(), "{made:?}");
        let opened = load_document(&path(&doc));
        assert!(opened.is_ok(), "{:?}", opened.as_ref().err());
        let Ok((session, studio)) = opened else { return };
        assert_eq!(session.world_state().map(|w| w.bodies.len()).ok(), Some(1), "the built box");
        assert_eq!(studio.unwrap_or_default().material_for("Body1", 0).map(|m| m.id.as_str()), Some("chrome"));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
