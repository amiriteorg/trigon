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
trigon-cli render DESIGN|SCRIPT --out FILE.png [--samples N] [--width W] [--height H]
                  [--preview] [--transparent] [--overwrite] [--timeout SECONDS]
    A final image with Trigon's GPU path tracer (denoised), or --preview with the CPU renderer.
trigon-cli --version";

/// Run `trigon-cli` with its arguments (the program name left out).
pub fn main(args: &[String]) -> ExitCode {
    let result = match args.first().map(String::as_str) {
        Some("mcp") => mcp(&args[1..]),
        Some("render") => render(&args[1..]),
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
    let session = match flag(args, "--in") {
        Some(path) => load(path)?,
        None => Session::default(),
    };
    let mut headless = solidcraft_mcp::Headless::new(session);
    match crate::setup::render_host() {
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
    let mut session = load(&a.input)?;
    session.execute("render.scene", &json!({})).map_err(|e| e.to_string())?;
    let mut setup = RenderSetup::default();
    match session.camera {
        Some(camera) => setup.camera = camera,
        None => setup.camera.fit(&solidcraft_engine::product_scene::extract(&session).map_err(|e| e.to_string())?.bounds),
    }
    setup.width = a.width.unwrap_or(setup.width);
    setup.height = a.height.unwrap_or(setup.height);
    setup.mode = if a.preview { RenderMode::Preview } else { RenderMode::Final };
    session.set_render_job_host(Some(crate::setup::render_host()?)).map_err(|e| e.to_string())?;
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
}
