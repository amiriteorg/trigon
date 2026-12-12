//! Trigon's command line (desktop): `trigon-cli mcp` serves the design tools to agents over MCP
//! on stdio, as Trigon (the same tools as SolidCraft's, with Trigon's renderer for screenshots);
//! `trigon-cli render` renders a design with Trigon's GPU path tracer, denoised, to a PNG.
//! `trigon-mcp` is `trigon-cli mcp`.

use std::process::ExitCode;

use serde_json::{Value, json};
use solidcraft_engine::Session;
use solidcraft_engine::doc::render_settings::RenderSetup;
use solidcraft_engine::render::RenderMode;
use solidcraft_engine::render::job::{JobId, Phase};

const USAGE: &str = "\
trigon-cli mcp [--in DESIGN|SCRIPT] [--allow-path DIR]... [--allow-any-path]
    The design tools for agents, as an MCP server on stdio (trigon-mcp is this). Files the
    tools reach are limited to the scratch folder, the open design's folder and --allow-path
    folders, unless --allow-any-path.
trigon-cli render DOCUMENT|DESIGN|SCRIPT --out FILE.png [--samples N] [--width W] [--height H]
                  [--preview] [--transparent] [--overwrite] [--timeout SECONDS]
    A final image with Trigon's GPU path tracer (denoised), or --preview with the CPU renderer.
    A .trigon document renders with its materials.
trigon-cli look DESIGN|DOCUMENT --out FILE.trigon [--body BODY=MATERIAL]... [--face BODY:FACE=MATERIAL]...
                [--lighting studio|softbox|sunset|overcast|dark]
    A Trigon document: the design with materials from Trigon's library on bodies and faces,
    lit by a lighting preset.
trigon-cli animate DOCUMENT|DESIGN|SCRIPT --out DIR [--frames N] [--fps N] [--turn DEGREES]
                   [--explode VIEW] [--samples N] [--width W] [--height H] [--preview] [--apng FILE.png]
    An animation, frame by frame with Trigon's path tracer: the document's clip, else a one-turn
    turntable; --explode moves the parts out to a named exploded view and back. Frames go to DIR
    as frame_0001.png…; --apng also joins them into one animated PNG.
trigon-cli materials
    Trigon's material library (id and name).
trigon-cli --version";

/// Run `trigon-cli` with its arguments (the program name left out).
pub fn main(args: &[String]) -> ExitCode {
    let result = match args.first().map(String::as_str) {
        Some("mcp") => mcp(&args[1..]),
        Some("render") => render(&args[1..]),
        Some("look") => look(&args[1..]),
        Some("animate") => animate(&args[1..]),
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

/// A design file (`.solidcraft`), a JSON script (`{"commands": [...]}`), or a file the engine
/// opens itself (STEP, meshes, saved JSON designs).
pub fn load(path: &str) -> Result<Session, String> {
    let bytes = solidcraft_engine::io::vfs::read(path, solidcraft_engine::io::MAX_DESIGN_BYTES).map_err(|e| format!("{path}: {e}"))?;
    if solidcraft_engine::io::is_design_container(&bytes) {
        let doc = solidcraft_engine::io::read_design(&bytes).map_err(|e| format!("{path}: {e}"))?;
        let mut session = Session::new(doc);
        session.path = Some(path.to_owned());
        return Ok(session);
    }
    let mut session = Session::default();
    match serde_json::from_slice::<Value>(&bytes) {
        Ok(script) if script.get("commands").is_some() => {
            session.run_script(&script).map_err(|e| format!("{path}: {e}"))?;
        }
        _ => {
            session.execute("doc.open", &json!({ "path": path })).map_err(|e| format!("{path}: {e}"))?;
        }
    }
    Ok(session)
}

/// A Trigon document (its design and looks) or anything [`load`] opens (no looks).
pub fn load_document(path: &str) -> Result<(Session, Option<trigon_studio::Studio>), String> {
    let bytes = solidcraft_engine::io::vfs::read(path, solidcraft_engine::io::MAX_DESIGN_BYTES).map_err(|e| format!("{path}: {e}"))?;
    if !trigon_studio::Document::is_trigon(&bytes) {
        return load(path).map(|s| (s, None));
    }
    let doc = trigon_studio::Document::from_bytes(&bytes).map_err(|e| format!("{path}: {e}"))?;
    let design = solidcraft_engine::io::read_design(&doc.design).map_err(|e| format!("{path}: its design: {e}"))?;
    let mut session = Session::new(design);
    session.path = Some(path.to_owned());
    Ok((session, Some(doc.studio)))
}

/// `trigon-cli look`: a Trigon document from a design (or document) and library materials.
pub fn look(args: &[String]) -> Result<(), String> {
    let input = args.first().filter(|p| !p.starts_with('-')).ok_or("look needs a design or document")?;
    let out = flag(args, "--out").ok_or("look needs --out FILE.trigon")?;
    let bytes = solidcraft_engine::io::vfs::read(input, solidcraft_engine::io::MAX_DESIGN_BYTES).map_err(|e| format!("{input}: {e}"))?;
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
        let (rgba, renderer) = solidcraft_gpu::capture::headless_rgba(scene, cam, w, h)?;
        Ok(solidcraft_engine::capture::Picture { rgba, renderer })
    }));
}

/// The MCP server: SolidCraft's design tools, named Trigon, rendering with Trigon's host.
pub fn mcp(args: &[String]) -> Result<(), String> {
    install_screenshots();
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
    let mut headless = solidcraft_mcp::Headless::new(session);
    match crate::setup::render_host_with(looks) {
        Ok(host) => {
            if let Err(e) = headless.session.set_render_job_host(Some(host)) {
                eprintln!("trigon mcp: no render jobs: {e}");
            }
        }
        Err(e) => eprintln!("trigon mcp: no render jobs: {e}"),
    }
    let stdin = std::io::stdin();
    let stdout = std::io::stdout();
    solidcraft_mcp::Server::new(Box::new(headless))
        .with_identity("trigon", "Trigon")
        .with_path_scope(scope)
        .serve(stdin.lock(), stdout.lock())
        .map_err(|e| e.to_string())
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
}

fn render_args(args: &[String]) -> Result<RenderArgs, String> {
    let input = args.first().filter(|p| !p.starts_with('-')).ok_or("render needs a design or script")?.clone();
    let number = |name: &str| -> Result<Option<u64>, String> {
        flag(args, name).map(|v| v.parse::<u64>().map_err(|_| format!("{name} wants a whole number, not `{v}`"))).transpose()
    };
    let small = |name: &str| -> Result<Option<u32>, String> {
        number(name)?.map(|v| u32::try_from(v).map_err(|_| format!("{name} is too large"))).transpose()
    };
    let known = ["--out", "--samples", "--width", "--height", "--timeout", "--preview", "--transparent", "--overwrite"];
    if let Some(unknown) = args[1..].iter().filter(|a| a.starts_with("--")).find(|a| !known.contains(&a.as_str())) {
        return Err(format!("render: unknown option {unknown}"));
    }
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
    })
}

/// A render of a design to a PNG through the same engine commands as the Render workspace.
pub fn render(args: &[String]) -> Result<(), String> {
    let a = render_args(args)?;
    let (mut session, studio) = load_document(&a.input)?;
    session.execute("render.scene", &json!({})).map_err(|e| e.to_string())?;
    let mut setup = RenderSetup::default();
    match session.camera {
        Some(camera) => setup.camera = camera,
        None => setup.camera.fit(&solidcraft_engine::product_scene::extract(&session).map_err(|e| e.to_string())?.bounds),
    }
    setup.width = a.width.unwrap_or(setup.width);
    setup.height = a.height.unwrap_or(setup.height);
    setup.mode = if a.preview { RenderMode::Preview } else { RenderMode::Final };
    let looks: trigon_render::executor::Looks = std::sync::Arc::new(std::sync::RwLock::new(studio));
    session.set_render_job_host(Some(crate::setup::render_host_with(looks)?)).map_err(|e| e.to_string())?;
    let mut params = json!({ "settings": setup, "transparent_background": a.transparent });
    if let Some(samples) = a.samples {
        params["samples"] = json!(samples);
    }
    session.execute("render.preflight", &params).map_err(|e| e.to_string())?;
    let started = session.execute("render.start", &params).map_err(|e| e.to_string())?;
    let id: JobId = serde_json::from_value(started["job"].clone()).map_err(|e| e.to_string())?;
    let handle = session.render_job_handle(id).map_err(|e| e.to_string())?;
    let status = match handle.wait_timeout(std::time::Duration::from_secs(a.timeout)) {
        Ok(status) => status,
        Err(e) => {
            let _ = session.execute("render.cancel", &json!({ "job": id }));
            return Err(e.to_string());
        }
    };
    if status.progress.phase != Phase::Completed {
        return Err(status.error.map_or_else(|| "render cancelled".into(), |e| e.to_string()));
    }
    let exported = session.execute("render.export", &json!({ "job": id, "path": a.out, "overwrite": a.overwrite })).map_err(|e| e.to_string())?;
    println!("{}", serde_json::to_string_pretty(&exported).unwrap_or_default());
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
        for bad in [
            "part.solidcraft",
            "--out p.png",
            "part.solidcraft --out p.png --samples x",
            "part.solidcraft --out p.png --sample 4",
            "part.solidcraft --out p.png --timeout 0",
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

    /// A JSON script builds its design, and a missing file says which.
    #[test]
    fn a_script_builds_its_design() {
        let dir = std::env::temp_dir().join(format!("trigon-cli-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let path = dir.join("box.json");
        let script = json!({"commands": [{"command": "solid.box", "params": {"length": 20, "width": 10, "height": 5}}]});
        assert!(std::fs::write(&path, script.to_string()).is_ok());
        let session = load(&path.display().to_string());
        assert!(session.as_ref().is_ok_and(|s| s.world_state().bodies.len() == 1), "{:?}", session.err());
        let missing = load(&dir.join("none.json").display().to_string());
        assert!(missing.is_err_and(|e| e.contains("none.json")));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// `trigon-cli look` makes a Trigon document of a design with library materials, and it opens
    /// back as that design with those materials; a material not in the library is an error.
    #[test]
    fn look_makes_a_document_that_opens_with_its_materials() {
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
        assert!(std::fs::write(&design, solidcraft_engine::io::write_design(&built.doc)).is_ok());
        let made = look(&args(&format!("{} --out {} --body Body1=chrome --face Body1:3=glass-clear", path(&design), path(&doc))));
        assert!(made.is_ok(), "{made:?}");
        let opened = load_document(&path(&doc));
        assert!(opened.is_ok(), "{:?}", opened.as_ref().err());
        let Ok((session, studio)) = opened else { return };
        assert_eq!(session.world_state().bodies.len(), 1, "the design");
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
}
