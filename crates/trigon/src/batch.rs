//! Work without a window: open a document the way the app does and render it, with the time
//! each part took. `trigon-cli render` runs it on a Mac; the iPad app runs it when launched with
//! `--render` (`trigon_render_file`), so renders can be timed on the device's own GPU.

use serde_json::{Value, json};
use solidcraft_engine::Session;
use solidcraft_engine::doc::render_settings::RenderSetup;
use solidcraft_engine::render::RenderMode;
use solidcraft_engine::render::job::{JobId, Phase};

/// A design file (`.solidcraft`), a JSON script (`{"commands": [...]}`), or a file the engine
/// opens itself (STEP, meshes, saved JSON designs).
pub fn load(path: &str) -> Result<Session, String> {
    let bytes = solidcraft_engine::io::vfs::read(path, solidcraft_engine::io::MAX_DESIGN_BYTES).map_err(|e| format!("{path}: {e}"))?;
    if solidcraft_engine::io::is_design_container(&bytes) {
        let mut session = opened(bytes).map_err(|e| format!("{path}: {e}"))?;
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
    let mut session = opened(doc.design).map_err(|e| format!("{path}: its design: {e}"))?;
    session.path = Some(path.to_owned());
    Ok((session, Some(doc.studio)))
}

/// A design file's session, with the model the file keeps when it is still the design's (as
/// SolidCraft's own Open does): evaluating the timeline again can take minutes.
fn opened(bytes: Vec<u8>) -> Result<Session, String> {
    let (doc, saved) =
        solidcraft_engine::io::read_design_bytes(bytes, None::<fn(solidcraft_engine::io::DesignPreview)>).map_err(|e| e.to_string())?;
    Ok(Session::opened(doc, saved.as_ref()))
}

/// What to render; unset sizes and samples take the render settings' defaults.
#[derive(Clone, Debug, Default)]
pub struct Render {
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub samples: Option<u32>,
    pub preview: bool,
    pub transparent: bool,
    pub overwrite: bool,
    pub timeout_s: u64,
}

/// Renders `input` (a document, design or script) to the PNG `out` with Trigon's path tracer,
/// and says what was written and how long opening and rendering took.
pub fn render(input: &str, out: &str, r: &Render) -> Result<Value, String> {
    let started = std::time::Instant::now();
    let (mut session, studio) = load_document(input)?;
    let opened_ms = started.elapsed().as_secs_f64() * 1e3;
    let started = std::time::Instant::now();
    session.execute("render.scene", &json!({})).map_err(|e| e.to_string())?;
    let mut setup = RenderSetup::default();
    match session.camera {
        Some(camera) => setup.camera = camera,
        None => setup.camera.fit(&solidcraft_engine::product_scene::extract(&session).map_err(|e| e.to_string())?.bounds),
    }
    setup.width = r.width.unwrap_or(setup.width);
    setup.height = r.height.unwrap_or(setup.height);
    setup.mode = if r.preview { RenderMode::Preview } else { RenderMode::Final };
    let looks: trigon_render::executor::Looks = std::sync::Arc::new(std::sync::RwLock::new(studio));
    let host = crate::setup::render_host_with(looks)?;
    session.set_render_job_host(Some(host)).map_err(|e| e.to_string())?;
    let mut params = json!({ "settings": setup, "transparent_background": r.transparent });
    if let Some(samples) = r.samples {
        params["samples"] = json!(samples);
    }
    session.execute("render.preflight", &params).map_err(|e| e.to_string())?;
    let job = session.execute("render.start", &params).map_err(|e| e.to_string())?;
    let id: JobId = serde_json::from_value(job["job"].clone()).map_err(|e| e.to_string())?;
    let handle = session.render_job_handle(id).map_err(|e| e.to_string())?;
    let status = match handle.wait_timeout(std::time::Duration::from_secs(r.timeout_s.max(1))) {
        Ok(status) => status,
        Err(e) => {
            let _ = session.execute("render.cancel", &json!({ "job": id }));
            return Err(e.to_string());
        }
    };
    if status.progress.phase != Phase::Completed {
        return Err(status.error.map_or_else(|| "render cancelled".into(), |e| e.to_string()));
    }
    let rendered_ms = started.elapsed().as_secs_f64() * 1e3;
    let mut exported = session.execute("render.export", &json!({ "job": id, "path": out, "overwrite": r.overwrite })).map_err(|e| e.to_string())?;
    exported["open_ms"] = json!(opened_ms.round());
    exported["render_ms"] = json!(rendered_ms.round());
    exported["width"] = json!(setup.width);
    exported["height"] = json!(setup.height);
    Ok(exported)
}
