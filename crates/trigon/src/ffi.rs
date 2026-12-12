//! The C API the UIKit host calls (declared in `apple/Trigon/trigon.h`). Every call comes from the
//! main thread with the pointer `trigon_new` returned.
//!
//! The only `unsafe` in Trigon lives here: exporting unmangled symbols, making a wgpu surface from
//! the view's `CAMetalLayer`, and turning the host's opaque pointer and C strings back into Rust
//! values. Each entry point also catches a panic from below (wgpu, SolidCraft), so it never
//! unwinds into Swift: the core is marked broken and later calls do nothing.
#![allow(unsafe_code)]
// No safe API exists for any of the above; see the module docs.
// The pointer contract is C's, stated in trigon.h; Swift can't call `unsafe fn` differently anyway.
#![allow(clippy::not_unsafe_ptr_arg_deref)]

use std::ffi::{CStr, c_char, c_void};
use std::panic::{AssertUnwindSafe, catch_unwind};

use egui_wgpu::wgpu;

use crate::host::{Core, PencilAction, Phase, Source};

/// What the host holds: the core, or nothing once a panic broke it.
pub struct Trigon {
    core: Option<Core>,
}

fn with(t: *mut Trigon, f: impl FnOnce(&mut Core) -> u32) -> u32 {
    // SAFETY: the host passes back the pointer trigon_new returned, from one thread, and stops
    // using it after trigon_free (trigon.h).
    let Some(t) = (unsafe { t.as_mut() }) else { return 0 };
    let Some(core) = t.core.as_mut() else { return 0 };
    match catch_unwind(AssertUnwindSafe(|| f(core))) {
        Ok(v) => v,
        Err(_) => {
            log::error!("Trigon: a panic inside SolidCraft or wgpu; the canvas stops here");
            t.core = None;
            0
        }
    }
}

/// Rust's log records to stderr (Xcode's console), info and up.
struct StderrLog;

impl log::Log for StderrLog {
    fn enabled(&self, m: &log::Metadata<'_>) -> bool {
        m.level() <= log::Level::Info
    }
    fn log(&self, r: &log::Record<'_>) {
        if self.enabled(r.metadata()) {
            eprintln!("[{} {}] {}", r.level(), r.target(), r.args());
        }
    }
    fn flush(&self) {}
}

static LOGGER: StderrLog = StderrLog;

fn str_arg<'a>(s: *const c_char) -> Option<&'a str> {
    if s.is_null() {
        return None;
    }
    // SAFETY: the host passes a NUL-terminated string that lives for the call (trigon.h).
    unsafe { CStr::from_ptr(s) }.to_str().ok()
}

/// Start SolidCraft drawing into `layer` (a `CAMetalLayer *`). Null if no GPU device would start.
#[unsafe(no_mangle)]
pub extern "C" fn trigon_new(layer: *mut c_void, width: u32, height: u32, scale: f32) -> *mut Trigon {
    if log::set_logger(&LOGGER).is_ok() {
        log::set_max_level(log::LevelFilter::Info);
    }
    crate::crash_log::install();
    if layer.is_null() {
        return std::ptr::null_mut();
    }
    let made = catch_unwind(AssertUnwindSafe(|| {
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor {
            backends: wgpu::Backends::METAL,
            ..wgpu::InstanceDescriptor::new_without_display_handle()
        });
        // SAFETY: `layer` is the CAMetalLayer backing the host's view; the view keeps it alive
        // until trigon_free, after which the surface is gone.
        let surface = unsafe { instance.create_surface_unsafe(wgpu::SurfaceTargetUnsafe::CoreAnimationLayer(layer)) }.map_err(|e| e.to_string())?;
        Core::new(instance, surface, width, height, scale)
    }));
    match made {
        Ok(Ok(core)) => Box::into_raw(Box::new(Trigon { core: Some(core) })),
        Ok(Err(e)) => {
            log::error!("Trigon could not start the GPU: {e}");
            std::ptr::null_mut()
        }
        Err(_) => {
            log::error!("Trigon: a panic while starting the GPU");
            std::ptr::null_mut()
        }
    }
}

/// End SolidCraft and release the layer's surface. `t` must not be used again.
#[unsafe(no_mangle)]
pub extern "C" fn trigon_free(t: *mut Trigon) {
    if !t.is_null() {
        // SAFETY: `t` came from Box::into_raw in trigon_new and is freed once (trigon.h).
        let mut t = unsafe { Box::from_raw(t) };
        if let Some(core) = t.core.take() {
            let _ = catch_unwind(AssertUnwindSafe(move || drop(core)));
        }
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn trigon_resize(t: *mut Trigon, width: u32, height: u32, scale: f32) {
    with(t, |c| {
        c.resize(width, height, scale);
        0
    });
}

#[unsafe(no_mangle)]
pub extern "C" fn trigon_set_safe_area(t: *mut Trigon, top: f32, left: f32, bottom: f32, right: f32) {
    with(t, |c| {
        c.set_safe_area(top, left, bottom, right);
        0
    });
}

/// How far the software keyboard covers the view from the bottom, in points (0: hidden).
#[unsafe(no_mangle)]
pub extern "C" fn trigon_set_keyboard(t: *mut Trigon, height: f32) {
    with(t, |c| {
        c.set_keyboard(height);
        0
    });
}

#[unsafe(no_mangle)]
pub extern "C" fn trigon_set_pencil_only(t: *mut Trigon, on: bool) {
    with(t, |c| {
        c.set_pencil_only(on);
        0
    });
}

/// A touch held in place at (x, y) points: a right click there (a context menu). Cancel the
/// touch's own press (`TRIGON_CANCEL`) first.
#[unsafe(no_mangle)]
pub extern "C" fn trigon_secondary_click(t: *mut Trigon, x: f32, y: f32) {
    with(t, |c| {
        c.secondary_click(x, y);
        0
    });
}

/// One pointer sample: `source` 0 finger, 1 pencil, 2 trackpad/mouse; `phase` 0 hover, 1 down,
/// 2 move, 3 up, 4 cancel, 5 leave; position in points.
#[unsafe(no_mangle)]
pub extern "C" fn trigon_pointer(t: *mut Trigon, source: u32, phase: u32, x: f32, y: f32) {
    with(t, |c| {
        if let (Some(s), Some(p)) = (Source::from_raw(source), Phase::from_raw(phase)) {
            c.pointer(s, p, x, y);
        }
        0
    });
}

/// Two-finger pan in points; `phase` 0 start, 1 move, 2 end, 3 cancel.
#[unsafe(no_mangle)]
pub extern "C" fn trigon_pan(t: *mut Trigon, dx: f32, dy: f32, phase: u32) {
    with(t, |c| {
        c.pan(dx, dy, phase);
        0
    });
}

#[unsafe(no_mangle)]
pub extern "C" fn trigon_zoom(t: *mut Trigon, factor: f32) {
    with(t, |c| {
        c.zoom(factor);
        0
    });
}

#[unsafe(no_mangle)]
pub extern "C" fn trigon_rotate(t: *mut Trigon, radians: f32) {
    with(t, |c| {
        c.rotate(radians);
        0
    });
}

#[unsafe(no_mangle)]
pub extern "C" fn trigon_text(t: *mut Trigon, text: *const c_char) {
    with(t, |c| {
        if let Some(s) = str_arg(text) {
            c.text(s);
        }
        0
    });
}

#[unsafe(no_mangle)]
pub extern "C" fn trigon_paste(t: *mut Trigon, text: *const c_char) {
    with(t, |c| {
        if let Some(s) = str_arg(text) {
            c.paste(s);
        }
        0
    });
}

/// Modifier bits: 1 shift, 2 control, 4 option, 8 command.
fn modifiers(bits: u32) -> egui::Modifiers {
    let mac_cmd = bits & 8 != 0;
    egui::Modifiers { alt: bits & 4 != 0, ctrl: bits & 2 != 0, shift: bits & 1 != 0, mac_cmd, command: mac_cmd }
}

/// A hardware key by egui's name (`Escape`, `Enter`, `A`, `ArrowLeft`…) with modifier bits.
#[unsafe(no_mangle)]
pub extern "C" fn trigon_key(t: *mut Trigon, name: *const c_char, pressed: bool, mods: u32) {
    with(t, |c| {
        if let Some(n) = str_arg(name) {
            c.key(n, pressed, modifiers(mods));
        }
        0
    });
}

#[unsafe(no_mangle)]
pub extern "C" fn trigon_modifiers(t: *mut Trigon, mods: u32) {
    with(t, |c| {
        c.set_modifiers(modifiers(mods));
        0
    });
}

/// Apple Pencil double tap or squeeze: 0 switch to previous (Esc), 1 show the command palette.
#[unsafe(no_mangle)]
pub extern "C" fn trigon_pencil_action(t: *mut Trigon, action: u32) {
    with(t, |c| {
        match action {
            0 => c.pencil_action(PencilAction::SwitchPrevious),
            1 => c.pencil_action(PencilAction::ShowPalette),
            _ => {}
        }
        0
    });
}

/// Whether a frame is due (input arrived or SolidCraft asked to redraw).
#[unsafe(no_mangle)]
pub extern "C" fn trigon_needs_frame(t: *mut Trigon) -> bool {
    with(t, |c| u32::from(c.needs_frame())) != 0
}

/// Run and present one frame. Returns flag bits: 1 wants the keyboard.
#[unsafe(no_mangle)]
pub extern "C" fn trigon_frame(t: *mut Trigon) -> u32 {
    with(t, Core::frame)
}

/// Copy text SolidCraft put on the clipboard into `buf` (NUL-terminated, at most `len` bytes
/// with the NUL). Returns the text's full length in bytes, 0 if nothing new; call again with a
/// larger buffer if it didn't fit (the text is kept until it does).
#[unsafe(no_mangle)]
pub extern "C" fn trigon_take_clipboard(t: *mut Trigon, buf: *mut c_char, len: usize) -> usize {
    with(t, |c| {
        let Some(text) = c.take_clipboard() else { return 0 };
        let n = text.len();
        if !copy_out(&text, buf, len) {
            c.keep_clipboard(text);
        }
        u32::try_from(n).unwrap_or(u32::MAX)
    }) as usize
}

/// The next document picker to present, as JSON (`{"id","kind","name","extensions"}`), copied
/// like `trigon_take_clipboard`: 0 if none; if the length is >= `len` the request stays queued.
#[unsafe(no_mangle)]
pub extern "C" fn trigon_take_picker(t: *mut Trigon, buf: *mut c_char, len: usize) -> usize {
    with(t, |c| {
        let Some(json) = c.peek_picker() else { return 0 };
        if copy_out(&json, buf, len) {
            c.pop_picker();
        }
        u32::try_from(json.len()).unwrap_or(u32::MAX)
    }) as usize
}

/// The user answered picker `id` with `path` (a file path), or cancelled (`path` NULL).
#[unsafe(no_mangle)]
pub extern "C" fn trigon_picker_done(t: *mut Trigon, id: u64, path: *const c_char) {
    let path = (!path.is_null()).then(|| {
        // SAFETY: a non-NULL `path` is a NUL-terminated string the host keeps for this call.
        unsafe { std::ffi::CStr::from_ptr(path) }.to_string_lossy().into_owned()
    });
    with(t, |c| {
        c.picker_done(id, path);
        0
    });
}

/// Save changed preferences now: call when the app moves to the background.
#[unsafe(no_mangle)]
pub extern "C" fn trigon_save_prefs(t: *mut Trigon) {
    with(t, |c| {
        c.save_prefs();
        0
    });
}

/// Write `text` and a NUL into `buf` if they fit in `len` bytes.
fn copy_out(text: &str, buf: *mut c_char, len: usize) -> bool {
    let bytes = text.as_bytes();
    let n = bytes.len();
    if buf.is_null() || len <= n {
        return false;
    }
    // SAFETY: the host gives `buf` with room for `len` bytes, and n + 1 <= len.
    let out = unsafe { std::slice::from_raw_parts_mut(buf.cast::<u8>(), n + 1) };
    out[..n].copy_from_slice(bytes);
    out[n] = 0;
    true
}

/// Render the document at `input` to the PNG `output` with Trigon's path tracer, without a
/// window (the app launched with `--render`). `width`, `height` or `samples` 0 take the render
/// settings' defaults. A report goes beside the image (`output` + `.json`): what was written and
/// how long opening and rendering took, or why it failed. Blocks: call it off the main thread.
#[unsafe(no_mangle)]
pub extern "C" fn trigon_render_file(input: *const c_char, output: *const c_char, width: u32, height: u32, samples: u32) -> bool {
    if log::set_logger(&LOGGER).is_ok() {
        log::set_max_level(log::LevelFilter::Info);
    }
    crate::crash_log::install();
    let (Some(input), Some(output)) = (str_arg(input), str_arg(output)) else { return false };
    let some = |v: u32| (v > 0).then_some(v);
    let request = crate::batch::Render {
        width: some(width),
        height: some(height),
        samples: some(samples),
        overwrite: true,
        timeout_s: 3600,
        ..Default::default()
    };
    let result = catch_unwind(AssertUnwindSafe(|| crate::batch::render(input, output, &request)))
        .unwrap_or_else(|_| Err("a panic while rendering (Library/Logs/Trigon/panic.log)".into()));
    let report = match &result {
        Ok(v) => v.clone(),
        Err(e) => serde_json::json!({ "error": e }),
    };
    let _ = std::fs::write(format!("{output}.json"), serde_json::to_string_pretty(&report).unwrap_or_default());
    result.is_ok()
}
