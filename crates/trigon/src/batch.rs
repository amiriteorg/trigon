//! Work without a window: open a document the way the app does and render it, with the time
//! each part took. `trigon-cli render` runs it on a Mac; the iPad app runs it when launched with
//! `--render` (`trigon_render_file`), so renders can be timed on the device's own GPU.

use serde_json::{Value, json};
use solidcraft_engine::Session;
use solidcraft_engine::doc::render_settings::RenderSetup;
use solidcraft_engine::render::RenderMode;
use solidcraft_engine::render::job::{JobId, Phase};

/// Trigon's GPU path tracer as a render job host, with SolidCraft's CPU preview beside it,
/// rendering with the Trigon materials in `looks` (shared: whoever edits the document's looks
/// updates them). The tracer has its own device; without a GPU it is listed as unavailable and
/// final renders fail clearly.
pub fn render_host_with(looks: trigon_render::executor::Looks) -> Result<solidcraft_engine::render::job::CpuHost, String> {
    use solidcraft_engine::render::job::{CpuHost, ImageExecutor};
    let extra: Vec<std::sync::Arc<dyn ImageExecutor>> =
        vec![std::sync::Arc::new(trigon_render::executor::PathTraceExecutor::headless().with_looks(looks))];
    CpuHost::for_platform_with(extra).map_err(|e| e.to_string())
}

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

/// The camera a render takes before framing the parts itself: the document's scene camera (its
/// look's own view) first, then the view saved with the design.
pub fn saved_camera(session: &Session, studio: Option<&trigon_studio::Studio>) -> Option<solidcraft_engine::render::Camera> {
    let scene = studio.and_then(|s| s.scene()).and_then(|sc| sc.camera.as_ref());
    match scene {
        Some(c) => {
            let mut camera = solidcraft_engine::render::Camera {
                target: solidcraft_engine::geom::Vec3::new(c.target[0], c.target[1], c.target[2]),
                ..Default::default()
            };
            camera.yaw = c.yaw;
            camera.pitch = c.pitch;
            camera.distance = c.distance;
            camera.fov = c.fov;
            Some(camera)
        }
        None => session.camera,
    }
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
    match saved_camera(&session, studio.as_ref()) {
        Some(camera) => setup.camera = camera,
        None => setup.camera.fit(&solidcraft_engine::product_scene::extract(&session).map_err(|e| e.to_string())?.bounds),
    }
    setup.width = r.width.unwrap_or(setup.width);
    setup.height = r.height.unwrap_or(setup.height);
    setup.mode = if r.preview { RenderMode::Preview } else { RenderMode::Final };
    let looks: trigon_render::executor::Looks = std::sync::Arc::new(std::sync::RwLock::new(studio));
    let host = crate::batch::render_host_with(looks)?;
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

#[cfg(test)]
mod tests {
    use super::*;

    /// A document's scene camera wins over the design's saved view, which wins over framing.
    #[test]
    fn the_scene_camera_comes_first() {
        let mut session = Session::default();
        assert!(saved_camera(&session, None).is_none(), "nothing saved: the render frames the parts");
        let design_view = solidcraft_engine::render::Camera { yaw: 0.1, ..Default::default() };
        session.camera = Some(design_view);
        assert_eq!(saved_camera(&session, None).map(|c| c.yaw), Some(0.1));
        let mut studio = trigon_studio::Studio::default();
        let mut scene = trigon_studio::Scene::default();
        scene.camera = Some(trigon_studio::scene::Camera { target: [1.0, 2.0, 3.0], yaw: -0.6, pitch: 0.5, distance: 300.0, fov: 0.45 });
        studio.scenes.push(scene);
        let c = saved_camera(&session, Some(&studio));
        assert_eq!(c.map(|c| (c.target.x, c.target.y, c.target.z, c.yaw, c.pitch, c.distance, c.fov)), Some((1.0, 2.0, 3.0, -0.6, 0.5, 300.0, 0.45)));
    }
}
