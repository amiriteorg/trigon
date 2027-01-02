//! The C API the Swift app calls (`apple/TrigonNative/trigon_core.h`). Strings in are UTF-8 and
//! NUL-terminated; strings out are JSON, `{"ok": ...}` or `{"error": "..."}`, freed with
//! [`tc_string_free`]. A panic inside the engine never crosses into Swift: it comes back as an
//! error. One thread at a time per core (the Swift side keeps it in an actor).
#![allow(unsafe_code)]
#![allow(clippy::not_unsafe_ptr_arg_deref)]

use std::ffi::{CStr, CString, c_char};
use std::panic::{AssertUnwindSafe, catch_unwind};

use serde_json::{Value, json};

use crate::{Core, Scene};

/// One body of a scene as the C side reads it: pointers into the scene, valid until it is freed.
#[repr(C)]
pub struct TcBody {
    pub name: *const c_char,
    pub positions: *const f32,
    pub normals: *const f32,
    pub vertex_count: u32,
    pub indices: *const u32,
    pub index_count: u32,
    pub tri_face: *const u32,
    pub edge_points: *const f32,
    pub edge_ids: *const u32,
    pub segment_count: u32,
    pub color: [f32; 3],
    pub metallic: f32,
    pub roughness: f32,
    /// A study's result per vertex (0 to 1 of its largest), `vertex_count` of them; null when
    /// none is shown.
    pub values: *const f32,
    /// A shown natural mode's movement per vertex (x, y, z, the largest 1), `vertex_count`
    /// of them; null when the body does not swing.
    pub motion: *const f32,
    pub ior: f32,
    pub transmission: f32,
    pub clearcoat: f32,
    pub clearcoat_roughness: f32,
    pub emission: [f32; 3],
    pub tex_kind: u32,
    pub tex: [f32; 4],
}

/// A scene and the C strings of its body names.
pub struct TcScene {
    scene: Scene,
    names: Vec<CString>,
    images: Vec<crate::SceneImage>,
}

/// One picture of a scene (a canvas or a decal) as the C side reads it: pointers into the scene,
/// valid until it is freed.
#[repr(C)]
pub struct TcImage {
    /// Bottom-left, bottom-right, top-right and top-left corners: x, y, z each.
    pub corners: [f32; 12],
    pub opacity: f32,
    pub width: u32,
    pub height: u32,
    /// RGBA, rows from the top, `width * height * 4` bytes.
    pub rgba: *const u8,
    /// Triangles of image coordinates (s, t: six floats each) the picture shows through; none:
    /// the whole picture.
    pub cover: *const f32,
    pub cover_count: u32,
    pub decal: bool,
}

fn arg<'a>(s: *const c_char) -> Option<&'a str> {
    if s.is_null() {
        return None;
    }
    // SAFETY: the caller passes a NUL-terminated string that lives for the call (the header).
    unsafe { CStr::from_ptr(s) }.to_str().ok()
}

fn out(result: Result<Value, String>) -> *mut c_char {
    let v = match result {
        Ok(ok) => json!({ "ok": ok }),
        Err(error) => json!({ "error": error }),
    };
    CString::new(v.to_string()).map_or(std::ptr::null_mut(), CString::into_raw)
}

/// What the kernel asks for, and what a program's own thread has: a cut can go deeper than the half
/// megabyte of the threads that Swift runs an actor on, which ends the app.
const STACK: usize = 8 << 20;

/// What `f` gives, worked out on a thread of its own with so much stack; None when it panicked.
fn deep<T>(f: impl FnOnce() -> T) -> Option<T> {
    struct Lent<T>(T);
    // SAFETY: the thread that lends waits until the other one has ended, so only one of them has it.
    unsafe impl<T> Send for Lent<T> {}
    impl<T> Lent<T> {
        fn back(self) -> T {
            self.0
        }
    }
    let f = Lent(f);
    std::thread::scope(|scope| {
        let worked = std::thread::Builder::new().name("engine".into()).stack_size(STACK).spawn_scoped(scope, move || Lent(f.back()()));
        worked.ok()?.join().ok().map(Lent::back)
    })
}

fn with(core: *mut Core, f: impl FnOnce(&mut Core) -> Result<Value, String>) -> *mut c_char {
    // SAFETY: `core` came from tc_new and is used by one thread at a time until tc_free.
    let Some(core) = (unsafe { core.as_mut() }) else { return out(Err("no core".into())) };
    out(deep(|| f(core)).unwrap_or_else(|| Err("the engine panicked".into())))
}

/// A new, empty design.
#[unsafe(no_mangle)]
pub extern "C" fn tc_new() -> *mut Core {
    // The engine needs its command families before the first command (calling again is free).
    deep(|| {
        solidcraft_engine_app::install();
        Core::default()
    })
    .map_or(std::ptr::null_mut(), |c| Box::into_raw(Box::new(c)))
}

/// Ends a core; `core` must not be used again.
#[unsafe(no_mangle)]
pub extern "C" fn tc_free(core: *mut Core) {
    if !core.is_null() {
        // SAFETY: `core` came from Box::into_raw in tc_new and is freed once.
        let core = unsafe { Box::from_raw(core) };
        let _ = deep(move || drop(core));
    }
}

/// Opens the file at `path` (a design, a Trigon document, STEP, a mesh).
#[unsafe(no_mangle)]
pub extern "C" fn tc_open(core: *mut Core, path: *const c_char) -> *mut c_char {
    with(core, |c| c.open(arg(path).ok_or("no path")?))
}

/// Saves to `path` (`.trigon` keeps the looks).
#[unsafe(no_mangle)]
pub extern "C" fn tc_save(core: *mut Core, path: *const c_char) -> *mut c_char {
    with(core, |c| c.save(arg(path).ok_or("no path")?))
}

/// Read a snapshot, resolving linked components beside the actual document.
#[unsafe(no_mangle)]
pub extern "C" fn tc_open_at(core: *mut Core, snapshot: *const c_char, location: *const c_char) -> *mut c_char {
    with(core, |c| c.open_at(arg(snapshot).ok_or("no path")?, arg(location)))
}

/// Write a snapshot with links relative to the document, or absolute for an unsaved design.
#[unsafe(no_mangle)]
pub extern "C" fn tc_save_at(core: *mut Core, snapshot: *const c_char, location: *const c_char) -> *mut c_char {
    with(core, |c| c.save_at(arg(snapshot).ok_or("no path")?, arg(location)))
}

/// Runs `command` with `params` (a JSON object; null for none).
#[unsafe(no_mangle)]
pub extern "C" fn tc_execute(core: *mut Core, command: *const c_char, params: *const c_char) -> *mut c_char {
    with(core, |c| {
        let command = arg(command).ok_or("no command")?;
        let params = match arg(params) {
            Some(p) if !p.trim().is_empty() => serde_json::from_str(p).map_err(|e| format!("parameters: {e}"))?,
            _ => json!({}),
        };
        c.execute(command, &params)
    })
}

/// The history as JSON (`{"ok": {"features": [...], "marker": n}}`).
#[unsafe(no_mangle)]
pub extern "C" fn tc_timeline(core: *mut Core) -> *mut c_char {
    with(core, |c| Ok(c.timeline()))
}

/// Every body, shown or hidden, as JSON (`{"ok": {"bodies": [{name, visible}]}}`).
#[unsafe(no_mangle)]
pub extern "C" fn tc_bodies(core: *mut Core) -> *mut c_char {
    with(core, |c| Ok(c.bodies()))
}

/// The Render workspace's looks as JSON (`{"ok": {materials, assignments, scene, presets}}`).
#[unsafe(no_mangle)]
pub extern "C" fn tc_looks(core: *mut Core) -> *mut c_char {
    with(core, |c| Ok(c.looks()))
}

/// Changes the looks (`change`: JSON, see `Core::set_look`); answers the looks after it.
#[unsafe(no_mangle)]
pub extern "C" fn tc_set_look(core: *mut Core, change: *const c_char) -> *mut c_char {
    with(core, |c| {
        let change: Value = serde_json::from_str(arg(change).ok_or("no change")?).map_err(|e| e.to_string())?;
        c.set_look(&change)
    })
}

/// A body's faces for a study, as JSON (`{"ok": {"faces": [{face, area, centre, normal}]}}`).
#[unsafe(no_mangle)]
pub extern "C" fn tc_sim_faces(core: *mut Core, body: *const c_char) -> *mut c_char {
    with(core, |c| c.sim_faces(arg(body).ok_or("no body")?))
}

/// Runs a stress study (`study`: JSON, see `Core::simulate`). Blocks: call it off the main thread.
#[unsafe(no_mangle)]
pub extern "C" fn tc_simulate(core: *mut Core, study: *const c_char) -> *mut c_char {
    with(core, |c| {
        let study: Value = serde_json::from_str(arg(study).ok_or("no study")?).map_err(|e| e.to_string())?;
        c.simulate(&study)
    })
}

/// What the viewport shows of the last study: `stress`, `displacement`, or none (null).
#[unsafe(no_mangle)]
pub extern "C" fn tc_set_sim_field(core: *mut Core, field: *const c_char) -> *mut c_char {
    with(core, |c| c.set_sim_field(arg(field)))
}

/// An engineering drawing to `out` with sheet options (`options`: JSON, see
/// `Core::drawing_with`).
#[unsafe(no_mangle)]
pub extern "C" fn tc_drawing_with(core: *mut Core, out: *const c_char, options: *const c_char) -> *mut c_char {
    with(core, |c| {
        let options: Value = serde_json::from_str(arg(options).unwrap_or("{}")).map_err(|e| e.to_string())?;
        c.drawing_with(arg(out).ok_or("no path")?, &options)
    })
}

/// The finished sketches that are shown, as JSON (`{"ok": {"sketches": [{name, polylines}]}}`).
#[unsafe(no_mangle)]
pub extern "C" fn tc_shown_sketches(core: *mut Core) -> *mut c_char {
    with(core, |c| Ok(c.shown_sketches()))
}

/// The sketch being edited as JSON (`{"ok": {"active": ..., "plane": ..., "curves": ...}}`).
#[unsafe(no_mangle)]
pub extern "C" fn tc_sketch(core: *mut Core) -> *mut c_char {
    with(core, |c| Ok(c.sketch()))
}

/// A sketch's closed profiles as JSON (`{"ok": [{outline, holes, point, area}, ...]}`).
#[unsafe(no_mangle)]
pub extern "C" fn tc_profiles(core: *mut Core, sketch: *const c_char) -> *mut c_char {
    with(core, |c| Ok(c.profiles(arg(sketch).ok_or("no sketch")?)))
}

/// Renders what a camera sees (eye, target and up: three floats each; fov in radians) with
/// Trigon's path tracer to the PNG `out`. Blocks until done: call it off the main thread.
#[unsafe(no_mangle)]
pub extern "C" fn tc_render(
    core: *mut Core,
    out: *const c_char,
    width: u32,
    height: u32,
    samples: u32,
    eye: *const f64,
    target: *const f64,
    up: *const f64,
    fov: f64,
) -> *mut c_char {
    let read = |p: *const f64| -> Option<[f64; 3]> {
        if p.is_null() {
            return None;
        }
        // SAFETY: the caller passes three readable doubles (the header).
        Some(unsafe { [*p, *p.add(1), *p.add(2)] })
    };
    with(core, |c| {
        let (Some(eye), Some(target), Some(up)) = (read(eye), read(target), read(up)) else { return Err("no camera".into()) };
        c.render(
            arg(out).ok_or("no path")?,
            width.clamp(16, 8192),
            height.clamp(16, 8192),
            samples.clamp(1, 4096),
            crate::ViewCamera { eye, target, up, fov },
        )
    })
}

/// Opaque progressive path-tracing session for the viewport (`tc_live_trace_*`).
pub struct TcLiveTrace(crate::LiveTrace);

/// Starts a progressive path-tracing session from the core's current geometry and looks.
/// Returns null on empty geometry, invalid camera, or unavailable GPU. Free with
/// [`tc_live_trace_free`].
#[unsafe(no_mangle)]
pub extern "C" fn tc_live_trace_start(
    core: *mut Core,
    width: u32,
    height: u32,
    eye: *const f64,
    target: *const f64,
    up: *const f64,
    fov: f64,
) -> *mut TcLiveTrace {
    let read = |p: *const f64| -> Option<[f64; 3]> {
        if p.is_null() {
            return None;
        }
        // SAFETY: the caller passes three readable doubles (the header).
        Some(unsafe { [*p, *p.add(1), *p.add(2)] })
    };
    let (Some(core), Some(eye), Some(target), Some(up)) = (unsafe { core.as_mut() }, read(eye), read(target), read(up)) else {
        return std::ptr::null_mut();
    };
    let cam = crate::ViewCamera { eye, target, up, fov };
    match deep(|| core.start_live_trace(width, height, cam)) {
        Some(Ok(trace)) => Box::into_raw(Box::new(TcLiveTrace(trace))),
        _ => std::ptr::null_mut(),
    }
}

/// Accumulates `samples` more samples and writes straight-alpha sRGB8 RGBA into `rgba_out`
/// (`rgba_len` must be `width * height * 4`). Returns total accumulated samples, or 0 on error.
#[unsafe(no_mangle)]
pub extern "C" fn tc_live_trace_step(trace: *mut TcLiveTrace, samples: u32, denoise: bool, rgba_out: *mut u8, rgba_len: u32) -> u32 {
    let Some(t) = (unsafe { trace.as_mut() }) else { return 0 };
    if rgba_out.is_null() {
        return 0;
    }
    let (w, h) = t.0.dimensions();
    if u64::from(rgba_len) != u64::from(w) * u64::from(h) * 4 {
        return 0;
    }
    match catch_unwind(AssertUnwindSafe(|| t.0.step(samples, denoise))) {
        Ok(Ok((done, rgba))) if rgba.len() == rgba_len as usize => {
            // SAFETY: checked non-null and exact length above.
            unsafe { std::ptr::copy_nonoverlapping(rgba.as_ptr(), rgba_out, rgba.len()) };
            done
        }
        _ => 0,
    }
}

/// Frees a progressive path-tracing session created by [`tc_live_trace_start`].
#[unsafe(no_mangle)]
pub extern "C" fn tc_live_trace_free(trace: *mut TcLiveTrace) {
    if !trace.is_null() {
        // SAFETY: from Box::into_raw in tc_live_trace_start, freed once.
        drop(unsafe { Box::from_raw(trace) });
    }
}

/// An engineering drawing of the design to `out` (PDF, SVG or DXF by its extension).
#[unsafe(no_mangle)]
pub extern "C" fn tc_drawing(core: *mut Core, out: *const c_char) -> *mut c_char {
    with(core, |c| c.drawing(arg(out).ok_or("no path")?))
}

/// Changes whenever the design does; 0 without a core.
#[unsafe(no_mangle)]
pub extern "C" fn tc_revision(core: *const Core) -> u64 {
    // SAFETY: as in `with`; read only.
    unsafe { core.as_ref() }.map_or(0, Core::revision)
}

/// The scene now; free it with tc_scene_free. Null without a core or if building it failed.
#[unsafe(no_mangle)]
pub extern "C" fn tc_scene(core: *const Core) -> *mut TcScene {
    // SAFETY: as in `with`; read only.
    let Some(core) = (unsafe { core.as_ref() }) else { return std::ptr::null_mut() };
    match deep(|| (core.scene(), core.images())) {
        Some((scene, images)) => {
            let names = scene.bodies.iter().map(|b| CString::new(b.name.replace('\0', " ")).unwrap_or_default()).collect();
            Box::into_raw(Box::new(TcScene { scene, names, images }))
        }
        None => std::ptr::null_mut(),
    }
}

/// How many bodies the scene has.
#[unsafe(no_mangle)]
pub extern "C" fn tc_scene_body_count(scene: *const TcScene) -> u32 {
    // SAFETY: `scene` came from tc_scene and is not freed yet.
    unsafe { scene.as_ref() }.map_or(0, |s| u32::try_from(s.scene.bodies.len()).unwrap_or(u32::MAX))
}

/// The scene's revision (the design's when it was built).
#[unsafe(no_mangle)]
pub extern "C" fn tc_scene_revision(scene: *const TcScene) -> u64 {
    // SAFETY: as above.
    unsafe { scene.as_ref() }.map_or(0, |s| s.scene.revision)
}

/// The scene's box into `min` and `max` (three floats each); false when it has no bodies.
#[unsafe(no_mangle)]
pub extern "C" fn tc_scene_bounds(scene: *const TcScene, min: *mut f32, max: *mut f32) -> bool {
    // SAFETY: as above; `min` and `max` point at three writable floats each.
    let (Some(s), false, false) = (unsafe { scene.as_ref() }, min.is_null(), max.is_null()) else { return false };
    if s.scene.bodies.is_empty() {
        return false;
    }
    for k in 0..3 {
        // SAFETY: k < 3, within the caller's arrays.
        unsafe {
            *min.add(k) = s.scene.min[k];
            *max.add(k) = s.scene.max[k];
        }
    }
    true
}

/// Body `index` into `body`; false past the end.
#[unsafe(no_mangle)]
pub extern "C" fn tc_scene_body(scene: *const TcScene, index: u32, body: *mut TcBody) -> bool {
    // SAFETY: as above; `body` points at a writable TcBody.
    let Some(s) = (unsafe { scene.as_ref() }) else { return false };
    let (Some(b), Some(name)) = (s.scene.bodies.get(index as usize), s.names.get(index as usize)) else { return false };
    if body.is_null() {
        return false;
    }
    let count = |n: usize| u32::try_from(n).unwrap_or(u32::MAX);
    let view = TcBody {
        name: name.as_ptr(),
        positions: b.positions.as_ptr(),
        normals: b.normals.as_ptr(),
        vertex_count: count(b.positions.len() / 3),
        indices: b.indices.as_ptr(),
        index_count: count(b.indices.len()),
        tri_face: b.tri_face.as_ptr(),
        edge_points: b.edge_points.as_ptr(),
        edge_ids: b.edge_ids.as_ptr(),
        segment_count: count(b.edge_ids.len()),
        color: b.color,
        metallic: b.metallic,
        roughness: b.roughness,
        values: if b.values.is_empty() { std::ptr::null() } else { b.values.as_ptr() },
        motion: if b.motion.is_empty() { std::ptr::null() } else { b.motion.as_ptr() },
        ior: b.ior,
        transmission: b.transmission,
        clearcoat: b.clearcoat,
        clearcoat_roughness: b.clearcoat_roughness,
        emission: b.emission,
        tex_kind: b.tex_kind,
        tex: b.tex,
    };
    // SAFETY: checked non-null above.
    unsafe { body.write(view) };
    true
}

/// Frees a scene from tc_scene.
/// How many pictures the scene has.
#[unsafe(no_mangle)]
pub extern "C" fn tc_scene_image_count(scene: *const TcScene) -> u32 {
    // SAFETY: `scene` came from tc_scene and is not freed yet.
    unsafe { scene.as_ref() }.map_or(0, |s| u32::try_from(s.images.len()).unwrap_or(u32::MAX))
}

/// Picture `index` into `image`; false past the end.
#[unsafe(no_mangle)]
pub extern "C" fn tc_scene_image(scene: *const TcScene, index: u32, image: *mut TcImage) -> bool {
    // SAFETY: as above; `image` points at a writable TcImage.
    let Some(s) = (unsafe { scene.as_ref() }) else { return false };
    let Some(i) = s.images.get(index as usize) else { return false };
    if image.is_null() {
        return false;
    }
    let mut corners = [0.0; 12];
    for (k, c) in i.corners.iter().flatten().enumerate() {
        corners[k] = *c;
    }
    let view = TcImage {
        corners,
        opacity: i.opacity,
        width: i.size[0],
        height: i.size[1],
        rgba: i.rgba.as_ptr(),
        cover: i.cover.as_ptr().cast::<f32>(),
        cover_count: u32::try_from(i.cover.len()).unwrap_or(u32::MAX),
        decal: i.decal,
    };
    // SAFETY: checked non-null above; the caller gives a TcImage to fill.
    unsafe { image.write(view) };
    true
}

#[unsafe(no_mangle)]
pub extern "C" fn tc_scene_free(scene: *mut TcScene) {
    if !scene.is_null() {
        // SAFETY: from Box::into_raw in tc_scene, freed once.
        drop(unsafe { Box::from_raw(scene) });
    }
}

/// Frees a string this library returned.
#[unsafe(no_mangle)]
pub extern "C" fn tc_string_free(s: *mut c_char) {
    if !s.is_null() {
        // SAFETY: from CString::into_raw in `out`, freed once.
        drop(unsafe { CString::from_raw(s) });
    }
}

/// The size of lighting environment `name` (a preset) for the viewport's studio, or with
/// `irradiance` of its diffuse light; false for an unknown name.
#[unsafe(no_mangle)]
pub extern "C" fn tc_environment_size(name: *const c_char, irradiance: bool, width: *mut u32, height: *mut u32) -> bool {
    let Some(name) = arg(name) else { return false };
    if width.is_null() || height.is_null() {
        return false;
    }
    let Ok(Some((w, h, _))) = catch_unwind(|| crate::studio_map(name, irradiance)) else { return false };
    // SAFETY: checked non-null; the caller gives two u32s to fill.
    unsafe {
        width.write(w);
        height.write(h);
    }
    true
}

/// Lighting environment `name`'s texels into `out`, `count` floats (width × height × 4: linear
/// RGBA, row by row from the sky down); false when the name is unknown or `count` is not that.
#[unsafe(no_mangle)]
pub extern "C" fn tc_environment_pixels(name: *const c_char, irradiance: bool, out: *mut f32, count: u32) -> bool {
    let Some(name) = arg(name) else { return false };
    let Ok(Some((_, _, rgba))) = catch_unwind(|| crate::studio_map(name, irradiance)) else { return false };
    if out.is_null() || rgba.len() * 4 != count as usize {
        return false;
    }
    // SAFETY: `out` holds `count` floats, which is exactly the texels' length.
    unsafe { std::ptr::copy_nonoverlapping(rgba.as_ptr().cast::<f32>(), out, count as usize) };
    true
}

/// Lighting environment `name`'s dominant upper-hemisphere light: unit direction (`direction`,
/// three floats in the environment's +Z-up frame), concentration in [0, 1] and angular spread in
/// radians. False for an unknown name or null pointers.
#[unsafe(no_mangle)]
pub extern "C" fn tc_environment_key_light(name: *const c_char, direction: *mut f32, concentration: *mut f32, spread: *mut f32) -> bool {
    let Some(name) = arg(name) else { return false };
    if direction.is_null() || concentration.is_null() || spread.is_null() {
        return false;
    }
    let Ok(Some((d, c, s))) = catch_unwind(|| crate::studio_key_light(name)) else { return false };
    // SAFETY: pointers were checked non-null; `direction` points at three writable floats (the header).
    unsafe {
        std::ptr::copy_nonoverlapping(d.as_ptr(), direction, 3);
        concentration.write(c);
        spread.write(s);
    }
    true
}

/// Renders a built-in library material swatch (`material_id`) in Trigon's studio path tracer as
/// `size × size` straight-alpha sRGB8 RGBA into `rgba_out` (`rgba_len == size * size * 4`).
/// Blocks until the swatch finishes: call off the main thread. Returns false on unknown material,
/// wrong buffer length, or unavailable GPU.
#[unsafe(no_mangle)]
pub extern "C" fn tc_render_swatch(material_id: *const c_char, size: u32, samples: u32, rgba_out: *mut u8, rgba_len: u32) -> bool {
    let Some(id) = arg(material_id) else { return false };
    if rgba_out.is_null() || !(16..=512).contains(&size) {
        return false;
    }
    if u64::from(rgba_len) != u64::from(size) * u64::from(size) * 4 {
        return false;
    }
    match catch_unwind(AssertUnwindSafe(|| crate::render_swatch(id, size, samples))) {
        Ok(Ok(rgba)) if rgba.len() == rgba_len as usize => {
            // SAFETY: checked non-null and exact byte count above.
            unsafe { std::ptr::copy_nonoverlapping(rgba.as_ptr(), rgba_out, rgba.len()) };
            true
        }
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Swift calls from threads with half a megabyte of stack. A face pulled right through its body makes
    /// the kernel go deeper than that, which ended the app.
    #[test]
    fn the_kernel_has_the_stack_it_needs() -> Result<(), String> {
        fn ran(core: *mut Core, command: &CStr, params: &CStr) -> Result<(), String> {
            let said = tc_execute(core, command.as_ptr(), params.as_ptr());
            let text = arg(said).unwrap_or_default().to_owned();
            tc_string_free(said);
            if text.contains("\"ok\"") { Ok(()) } else { Err(text) }
        }
        let work = || {
            let core = tc_new();
            let made = ran(core, c"solid.box", c"{\"length\": 40, \"width\": 30, \"height\": 20}")
                .and_then(|()| ran(core, c"solid.press_pull", c"{\"face\": [20, 15, 20], \"distance\": -102}"));
            tc_free(core);
            made
        };
        let ended = std::thread::Builder::new().stack_size(512 << 10).spawn(work).map_err(|e| e.to_string())?.join();
        ended.unwrap_or_else(|_| Err("it panicked".into()))
    }
}
