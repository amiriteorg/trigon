//! Work without a window: open a document the way the app does and render it, with the time
//! each part took. `trigon-cli render` runs it on a Mac; the iPad app runs it when launched with
//! `--render` (`trigon_render_file`), so renders can be timed on the device's own GPU.

use serde_json::{Value, json};
use solidcraft_engine::Session;
use solidcraft_engine::doc::render_settings::RenderSetup;

/// Trigon's GPU path tracer as a render job host of its own (the engine's executors never stand
/// in for it), rendering with the Trigon materials in `looks` (shared: whoever edits the
/// document's looks updates them). The tracer has its own device; without a GPU it is listed as
/// unavailable and its renders fail clearly.
pub fn render_host_with(looks: trigon_render::executor::Looks) -> Result<solidcraft_engine::render::job::CpuHost, String> {
    use solidcraft_engine::render::job::CpuHost;
    CpuHost::with_executor(std::sync::Arc::new(trigon_render::executor::PathTraceExecutor::headless().with_looks(looks))).map_err(|e| e.to_string())
}

/// One image of `scene` as a PNG: Trigon's path tracer with `looks` at `samples` (128 when
/// none), or the engine's CPU preview for `preview`. Waits at most `timeout`.
pub fn render_png(
    scene: solidcraft_engine::render::ProductScene,
    request: solidcraft_engine::render::job::ImageRequest,
    samples: Option<u32>,
    preview: bool,
    looks: trigon_render::executor::Looks,
    timeout: std::time::Duration,
) -> Result<Vec<u8>, String> {
    use solidcraft_engine::render::job::{CpuHost, JobId, JobOptions, Phase};
    let host = if preview { CpuHost::for_platform().map_err(|e| e.to_string())? } else { render_host_with(looks)? };
    let options = if preview { JobOptions::default() } else { JobOptions { samples: samples.unwrap_or(128), max_depth: 8, ..Default::default() } };
    let job = host.submit_with_options(JobId { session: 1, serial: 1, generation: 1 }, 1, scene, request, options).map_err(|e| e.to_string())?;
    let status = match job.wait_timeout(timeout) {
        Ok(status) => status,
        Err(e) => {
            let _ = job.cancel();
            return Err(e.to_string());
        }
    };
    if status.progress.phase != Phase::Completed {
        return Err(status.error.map_or_else(|| "render cancelled".into(), |e| e.to_string()));
    }
    Ok(job.frame().map_err(|e| e.to_string())?.ok_or("the render left no image")?.png().to_vec())
}

/// An image request for `camera` at `width` x `height` on `background` (sRGB), or transparent.
pub fn image_request(
    camera: solidcraft_viewport::Camera,
    width: u32,
    height: u32,
    background: [u8; 3],
    transparent: bool,
) -> solidcraft_engine::render::job::ImageRequest {
    solidcraft_engine::render::job::ImageRequest {
        studio_weights: None,
        environment: None,
        textures: None,
        integrator: Default::default(),
        raytrace: None,
        camera,
        width,
        height,
        background,
        transparent_background: transparent,
    }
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
    let file = solidcraft_engine::io::read_design_bytes(bytes, None::<fn(solidcraft_engine::io::DesignPreview)>).map_err(|e| e.to_string())?;
    Ok(Session::opened(file.doc, file.model.as_ref()))
}

/// The camera a render takes before framing the parts itself: the document's scene camera (its
/// look's own view) first, then the view saved with the design.
pub fn saved_camera(session: &Session, studio: Option<&trigon_studio::Studio>) -> Option<solidcraft_viewport::Camera> {
    let scene = studio.and_then(|s| s.scene()).and_then(|sc| sc.camera.as_ref());
    match scene {
        Some(c) => Some(trigon_render::camera::engine(c)),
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
    /// A view to take instead of the saved one, as (yaw, pitch) in radians (yaw 0 looks along
    /// +Y, pitch is the elevation), framed on the parts.
    pub view: Option<(f64, f64)>,
}

/// Renders `input` (a document, design or script) to the PNG `out` with Trigon's path tracer,
/// and says what was written and how long opening and rendering took.
pub fn render(input: &str, out: &str, r: &Render) -> Result<Value, String> {
    if !r.overwrite && std::path::Path::new(out).exists() {
        return Err(format!("{out} exists (--overwrite replaces it)"));
    }
    let started = std::time::Instant::now();
    let (mut session, studio) = load_document(input)?;
    let opened_ms = started.elapsed().as_secs_f64() * 1e3;
    let started = std::time::Instant::now();
    session.execute("render.scene", &json!({})).map_err(|e| e.to_string())?;
    let mut setup = RenderSetup::default();
    setup.width = r.width.unwrap_or(setup.width);
    setup.height = r.height.unwrap_or(setup.height);
    let bounds = || -> Result<_, String> {
        Ok(solidcraft_engine::render::view_bounds(&solidcraft_engine::product_scene::extract(&session).map_err(|e| e.to_string())?.bounds))
    };
    match (r.view, saved_camera(&session, studio.as_ref())) {
        (Some((yaw, pitch)), _) => {
            setup.camera.yaw = yaw;
            setup.camera.pitch = pitch;
            setup.camera.roll = 0.0;
            if !setup.camera.fit_aspect(&bounds()?, f64::from(setup.width) / f64::from(setup.height.max(1))) {
                return Err("render: nothing to frame for the view".into());
            }
        }
        (None, Some(camera)) => setup.camera = camera,
        (None, None) => setup.camera.fit(&bounds()?),
    }
    let scene = solidcraft_engine::product_scene::extract(&session).map_err(|e| e.to_string())?;
    let looks: trigon_render::executor::Looks = std::sync::Arc::new(std::sync::RwLock::new(studio));
    let request = image_request(setup.camera, setup.width, setup.height, setup.background, r.transparent);
    let png = render_png(scene, request, r.samples, r.preview, looks, std::time::Duration::from_secs(r.timeout_s.max(1)))?;
    let rendered_ms = started.elapsed().as_secs_f64() * 1e3;
    std::fs::write(out, &png).map_err(|e| format!("{out}: {e}"))?;
    let mut exported = json!({ "path": out, "bytes": png.len() });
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
        let design_view = solidcraft_viewport::Camera { yaw: 0.1, ..Default::default() };
        session.camera = Some(design_view);
        assert_eq!(saved_camera(&session, None).map(|c| c.yaw), Some(0.1));
        let mut studio = trigon_studio::Studio::default();
        let mut scene = trigon_studio::Scene::default();
        scene.camera = Some(trigon_studio::scene::Camera { target: [1.0, 2.0, 3.0], yaw: -0.6, pitch: 0.5, distance: 300.0, fov: 0.45, roll: 0.0 });
        studio.scenes.push(scene);
        let c = saved_camera(&session, Some(&studio));
        assert_eq!(c.map(|c| (c.target.x, c.target.y, c.target.z, c.yaw, c.pitch, c.distance, c.fov)), Some((1.0, 2.0, 3.0, -0.6, 0.5, 300.0, 0.45)));
    }
}
