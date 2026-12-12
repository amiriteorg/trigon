//! The native host core: SolidCraft's UI drawn into a `CAMetalLayer` the platform view owns, fed
//! by the platform's own input (UIKit touches, Apple Pencil, hardware keyboard).
//!
//! Unlike the eframe window (src/desktop.rs), nothing here owns a window or an event loop: the
//! UIKit view calls in through src/ffi.rs on the main thread. That is what lets the iPad app read
//! Apple Pencil directly (coalesced samples, hover, double tap and squeeze), pace frames with
//! `CADisplayLink` at 120 Hz and keep native chrome around the canvas.
//!
//! The frame path follows egui-wgpu's winit painter (egui, MIT OR Apache-2.0; see ATTRIBUTION.md):
//! textures and buffers uploaded, one render pass into the MSAA target resolved to the drawable,
//! with the depth/stencil SolidCraft's viewport callbacks draw into.

use egui_wgpu::wgpu;
use solidcraft_engine::Session;
use solidcraft_ui_egui::SolveApp;

/// SolidCraft's desktop values: 24-bit depth, the stencil the section cap uses, 4x MSAA.
const DEPTH_BITS: u8 = 24;
const STENCIL_BITS: u8 = 8;
const MSAA: u32 = 4;

/// Who produced a pointer sample. Values are the C API's (`trigon.h`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    Finger,
    Pencil,
    /// A trackpad or mouse pointer (iPadOS pointer, or a Mac).
    Indirect,
}

impl Source {
    pub fn from_raw(v: u32) -> Option<Self> {
        match v {
            0 => Some(Self::Finger),
            1 => Some(Self::Pencil),
            2 => Some(Self::Indirect),
            _ => None,
        }
    }
}

/// What a pointer sample is. Values are the C API's (`trigon.h`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    /// Moving without contact: Apple Pencil hover (M2 iPad Pro and later) or a trackpad pointer.
    Hover,
    Down,
    Move,
    Up,
    /// The system took the touch (a gesture, a palm): release without a click.
    Cancel,
    /// The hovering pencil or pointer left the view.
    Leave,
}

impl Phase {
    pub fn from_raw(v: u32) -> Option<Self> {
        match v {
            0 => Some(Self::Hover),
            1 => Some(Self::Down),
            2 => Some(Self::Move),
            3 => Some(Self::Up),
            4 => Some(Self::Cancel),
            5 => Some(Self::Leave),
            _ => None,
        }
    }
}

/// Apple Pencil's own gestures (double tap, squeeze), as the user's system setting names them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PencilAction {
    /// "Switch to the last used tool" / undo-style: Trigon repeats SolidCraft's Esc (finish or
    /// cancel the current tool), the closest CAD equivalent of switching back.
    SwitchPrevious,
    /// Show the command palette at the pencil.
    ShowPalette,
}

/// Bits of [`Core::frame`]'s result for the host.
pub mod flags {
    /// SolidCraft is editing text: show the software keyboard if no hardware one is attached.
    pub const WANTS_KEYBOARD: u32 = 1;
}

/// Hands egui's texture changes to the renderer: uploads (`set`) before drawing, and with `free`
/// the textures egui let go of, once the frame that might still use them is submitted.
fn apply_textures(renderer: &mut egui_wgpu::Renderer, device: &wgpu::Device, queue: &wgpu::Queue, textures: &mut egui::TexturesDelta, free: bool) {
    for (id, deltas) in textures.set.drain() {
        for delta in &deltas {
            renderer.update_texture(device, queue, id, delta);
        }
    }
    if free {
        for id in textures.free.drain() {
            renderer.free_texture(&id);
        }
    }
}

/// One SolidCraft instance drawing into one layer.
pub struct Core {
    ctx: egui::Context,
    app: SolveApp,
    rs: egui_wgpu::RenderState,
    surface: wgpu::Surface<'static>,
    config: wgpu::SurfaceConfiguration,
    depth_format: Option<wgpu::TextureFormat>,
    depth: Option<wgpu::TextureView>,
    msaa: Option<wgpu::TextureView>,
    /// Points per pixel inverse: UIKit's `contentScaleFactor`.
    scale: f32,
    insets: egui::epaint::MarginF32,
    /// The software keyboard's height over the view's bottom, in points.
    keyboard: f32,
    /// Input for the coming frames, one batch per frame. A tap is split over frames (hover,
    /// press, release) because SolidCraft picks what the pointer hovered on the frame before a
    /// press, as a mouse always does; a finger or pencil lands without hovering first.
    queue: std::collections::VecDeque<Vec<egui::Event>>,
    modifiers: egui::Modifiers,
    start: std::time::Instant,
    /// When SolidCraft asked to be drawn again (`None`: only on input).
    repaint_at: Option<std::time::Instant>,
    /// Repaints asked for between frames, from any thread (a save or a rebuild finishing on a
    /// worker): the earliest time asked for.
    woken: std::sync::Arc<std::sync::Mutex<Option<std::time::Instant>>>,
    /// The button a finger's single-touch drag is pressing, if one is down.
    finger_button: Option<egui::PointerButton>,
    /// The system's "Only Draw with Apple Pencil" (`prefersPencilOnlyDrawing`), kept for the log:
    /// fingers press buttons and pick either way, or with it on nothing could be tapped.
    pencil_only: bool,
    clipboard_out: Option<String>,
    wants_keyboard: bool,
    /// Whether a text field had focus last frame.
    editing: bool,
    /// When a finger or the pencil last lifted after touching. The software keyboard comes up
    /// for a text field it tapped, not for one a dialog or tool focused on its own.
    last_tap: Option<std::time::Instant>,
    /// The widget the last tap clicked, and when (`field_tapped`).
    tapped: Option<(std::time::Instant, egui::Id)>,
    /// Trigon's number pad, beside a text field a finger or the pencil tapped (`keypad`).
    keypad: crate::keypad::Keypad,
    /// The number pad is up for the field being edited.
    keypad_open: bool,
    /// The open document's Trigon looks, edited in the Render workspace's Looks panel.
    looks: trigon_render::executor::Looks,
    /// Trigon's Simulation and Drawing workspaces.
    workspaces: crate::workspaces::Workspaces,
    /// ABC asked for the system keyboard for the field being edited.
    full_keyboard: bool,
    /// Where the field being edited is, in egui points.
    field_rect: Option<egui::Rect>,
    /// Where the last pointer sample was, for things opened "at the pencil".
    last_pos: Option<egui::Pos2>,
    /// Whether each primary press queued (in order) came from a fingertip: SolidCraft learns it
    /// as the frame with that press runs (`SolveApp::finger_pointer`), so a finger's drag from
    /// empty space orbits while the pencil's and the trackpad's draw a selection box.
    press_fingers: std::collections::VecDeque<bool>,
    /// Open and Save asks waiting for the view's document picker.
    pickers: crate::pickers::Shared,
    prefs: crate::prefs_file::PrefsFile,
}

impl Core {
    /// Start SolidCraft on `surface` (made from the view's layer) at `width`×`height` pixels.
    pub fn new(instance: wgpu::Instance, surface: wgpu::Surface<'static>, width: u32, height: u32, scale: f32) -> Result<Self, String> {
        let depth_format = egui_wgpu::depth_format_from_bits(DEPTH_BITS, STENCIL_BITS);
        let options = egui_wgpu::RendererOptions { msaa_samples: MSAA, depth_stencil_format: depth_format, ..Default::default() };
        let mut config = egui_wgpu::WgpuConfiguration::default();
        if let egui_wgpu::WgpuSetup::CreateNew(setup) = &mut config.wgpu_setup {
            // Ask for the limits this GPU has, not WebGPU's defaults: the iOS Simulator's Metal
            // device is below them (15 inter-stage variables, not 16) and every iPad is above.
            let base = setup.device_descriptor.clone();
            setup.device_descriptor =
                std::sync::Arc::new(move |adapter| wgpu::DeviceDescriptor { required_limits: adapter.limits(), ..base(adapter) });
        }
        let rs = pollster::block_on(egui_wgpu::RenderState::create(&config, &instance, Some(&surface), options)).map_err(|e| e.to_string())?;
        let defaults = surface.get_default_config(&rs.adapter, width.max(1), height.max(1)).ok_or("the layer offers no surface configuration")?;
        let surface_config = wgpu::SurfaceConfiguration {
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            format: rs.target_format,
            // CADisplayLink paces the frames; Fifo presents on the next vsync without tearing.
            present_mode: wgpu::PresentMode::Fifo,
            alpha_mode: wgpu::CompositeAlphaMode::Auto,
            view_formats: Vec::new(),
            // Two drawables in flight, not three: one frame less between the pencil and the line.
            desired_maximum_frame_latency: 2,
            ..defaults
        };
        surface.configure(&rs.device, &surface_config);

        let ctx = egui::Context::default();
        let woken = std::sync::Arc::new(std::sync::Mutex::new(None::<std::time::Instant>));
        let wake = woken.clone();
        ctx.set_request_repaint_callback(move |info| {
            let at = std::time::Instant::now().checked_add(info.delay);
            if let (Some(at), Ok(mut w)) = (at, wake.lock()) {
                *w = Some(w.map_or(at, |t| t.min(at)));
            }
        });
        solidcraft_ui_egui::fonts::setup_bundled_fonts(&ctx);
        let pickers = crate::pickers::Shared::default();
        let mut services = crate::setup::services();
        crate::pickers::install(&mut services, &pickers);
        let mut app = SolveApp::new(Session::default(), services);
        let looks = crate::setup::configure(&mut app);
        // Saved choices over Trigon's defaults (a touch layout turned off stays off).
        let mut prefs = crate::prefs_file::PrefsFile::for_app();
        let saved = prefs.load(&mut app, crate::setup::TOUCH_DEFAULTS);
        crate::setup::after_prefs(&mut app, saved);
        app.set_wgpu(&rs, DEPTH_BITS, STENCIL_BITS, rs.msaa_samples);
        solidcraft_ui_egui::gpu::install_picture_renderer(&rs);
        log::info!("Trigon graphics: {:?} {}, MSAA {}x", rs.adapter.get_info().backend, rs.adapter.get_info().name, rs.msaa_samples);

        let mut core = Self {
            ctx,
            app,
            looks,
            workspaces: Default::default(),
            rs,
            surface,
            config: surface_config,
            depth_format,
            depth: None,
            msaa: None,
            scale: sane_scale(scale),
            insets: egui::epaint::MarginF32::ZERO,
            keyboard: 0.0,
            queue: std::collections::VecDeque::from([Vec::new()]),
            modifiers: egui::Modifiers::NONE,
            start: std::time::Instant::now(),
            repaint_at: Some(std::time::Instant::now()),
            woken,
            finger_button: None,
            pencil_only: false,
            clipboard_out: None,
            wants_keyboard: false,
            editing: false,
            last_tap: None,
            tapped: None,
            keypad: Default::default(),
            keypad_open: false,
            full_keyboard: false,
            field_rect: None,
            last_pos: None,
            press_fingers: std::collections::VecDeque::new(),
            pickers,
            prefs,
        };
        core.make_targets();
        Ok(core)
    }

    /// The view changed size or moved to a screen of another scale.
    pub fn resize(&mut self, width: u32, height: u32, scale: f32) {
        let (width, height) = (width.max(1), height.max(1));
        self.scale = sane_scale(scale);
        if (width, height) != (self.config.width, self.config.height) {
            self.config.width = width;
            self.config.height = height;
            self.surface.configure(&self.rs.device, &self.config);
            self.make_targets();
        }
        self.request_frame();
    }

    /// The safe area (status bar, home indicator, Stage Manager chrome), in points.
    pub fn set_safe_area(&mut self, top: f32, left: f32, bottom: f32, right: f32) {
        let m = |v: f32| if v.is_finite() { v.max(0.0) } else { 0.0 };
        self.insets = egui::epaint::MarginF32 { left: m(left), right: m(right), top: m(top), bottom: m(bottom) };
        self.request_frame();
    }

    /// The software keyboard covers `height` points of the view's bottom: SolidCraft lays out in
    /// the part above it (its layout doesn't read egui's safe-area insets).
    pub fn set_keyboard(&mut self, height: f32) {
        self.keyboard = if height.is_finite() { height.max(0.0) } else { 0.0 };
        self.request_frame();
    }

    pub fn set_pencil_only(&mut self, on: bool) {
        if on != self.pencil_only {
            log::info!("Trigon: Only Draw with Apple Pencil is {}", if on { "on" } else { "off" });
        }
        self.pencil_only = on;
    }

    /// One pointer sample, in points from the view's top-left. The host sends every coalesced
    /// pencil sample (240 Hz) so a sketch stroke keeps all of them, not one per frame.
    pub fn pointer(&mut self, source: Source, phase: Phase, x: f32, y: f32) {
        if !(x.is_finite() && y.is_finite()) {
            return;
        }
        let pos = to_ui(egui::pos2(x, y), self.ctx.zoom_factor());
        // A touch on the number pad is the pad's: SolidCraft never sees it (a tap outside the
        // field would take its focus).
        let pad_phase = match phase {
            Phase::Down => Some(crate::keypad::Phase::Down),
            Phase::Move => Some(crate::keypad::Phase::Move),
            Phase::Up => Some(crate::keypad::Phase::Up),
            Phase::Cancel => Some(crate::keypad::Phase::Cancel),
            Phase::Hover | Phase::Leave => None,
        };
        if let Some(pad_phase) = pad_phase {
            match self.keypad.touch(pad_phase, pos) {
                crate::keypad::Touch::Pass => {}
                crate::keypad::Touch::Swallow => {
                    self.request_frame();
                    return;
                }
                crate::keypad::Touch::Typed(key) => {
                    self.type_key(key);
                    return;
                }
            }
        }
        self.last_pos = Some(pos);
        // A finger is also a touch to egui: then it knows it is on a touch screen, so lists
        // and panels scroll under a dragging finger and labels don't select text instead.
        if source == Source::Finger
            && let Some(touch) = finger_touch(phase, pos)
        {
            self.push(touch);
        }
        // A finger presses like the pencil, whatever the system's pencil-only setting: a middle
        // button (as it once was) taps no button. Dragging from empty space orbits for a finger
        // (`SolveApp::finger_pointer`).
        let button = egui::PointerButton::Primary;
        let modifiers = self.modifiers;
        match phase {
            Phase::Hover | Phase::Move => self.push(egui::Event::PointerMoved(pos)),
            Phase::Down => {
                self.push(egui::Event::PointerMoved(pos));
                self.frame_break();
                self.push(egui::Event::PointerButton { pos, button, pressed: true, modifiers });
                self.press_fingers.push_back(source == Source::Finger);
                self.frame_break();
                if source == Source::Finger {
                    self.finger_button = Some(button);
                }
            }
            Phase::Cancel => {
                // Not a release where the press was: egui would take that for a click (a second
                // finger starting a pinch would press the button under the first). The pointer
                // leaves first, and the button comes up far off the next frame.
                let button = if source == Source::Finger { self.finger_button.take().unwrap_or(button) } else { button };
                let [gone, release] = cancel_events(button, modifiers);
                self.push(gone);
                self.frame_break();
                self.push(release);
            }
            Phase::Up => {
                if source != Source::Indirect {
                    self.last_tap = Some(std::time::Instant::now());
                }
                let button = if source == Source::Finger { self.finger_button.take().unwrap_or(button) } else { button };
                self.push(egui::Event::PointerMoved(pos));
                self.frame_break();
                self.push(egui::Event::PointerButton { pos, button, pressed: false, modifiers });
                // Fingers don't hover: once lifted, nothing is under them.
                // The next frame: the release's frame still needs the position to click there.
                if source == Source::Finger {
                    self.frame_break();
                    self.push(egui::Event::PointerGone);
                }
            }
            Phase::Leave => self.push(egui::Event::PointerGone),
        }
        self.request_frame();
    }

    /// A touch held in place: a right click there (context menus), as iPadOS does. The view
    /// cancels the touch's own press first.
    pub fn secondary_click(&mut self, x: f32, y: f32) {
        if !(x.is_finite() && y.is_finite()) {
            return;
        }
        let pos = to_ui(egui::pos2(x, y), self.ctx.zoom_factor());
        let (button, modifiers) = (egui::PointerButton::Secondary, self.modifiers);
        self.frame_break();
        self.push(egui::Event::PointerMoved(pos));
        self.frame_break();
        self.push(egui::Event::PointerButton { pos, button, pressed: true, modifiers });
        self.frame_break();
        self.push(egui::Event::PointerButton { pos, button, pressed: false, modifiers });
        self.frame_break();
        self.push(egui::Event::PointerGone);
        self.request_frame();
    }

    /// A two-finger pan (points, content-moving direction), bracketed like a trackpad so
    /// SolidCraft's navigation pans rather than zooms: phase 0 start, 1 move, 2 end.
    pub fn pan(&mut self, dx: f32, dy: f32, phase: u32) {
        let phase = match phase {
            0 => egui::TouchPhase::Start,
            2 => egui::TouchPhase::End,
            3 => egui::TouchPhase::Cancel,
            _ => egui::TouchPhase::Move,
        };
        let delta = if dx.is_finite() && dy.is_finite() { egui::vec2(dx, dy) / zoom_of(self.ctx.zoom_factor()) } else { egui::Vec2::ZERO };
        self.push(egui::Event::MouseWheel { unit: egui::MouseWheelUnit::Point, delta, phase, modifiers: self.modifiers });
        self.request_frame();
    }

    /// A key of the number pad, typed into the field being edited.
    fn type_key(&mut self, key: crate::keypad::Key) {
        use crate::keypad::Key;
        let modifiers = self.modifiers;
        let press = |key: egui::Key, pressed: bool| egui::Event::Key { key, physical_key: None, pressed, repeat: false, modifiers };
        match key {
            Key::Text(text) => self.push(egui::Event::Text(text.to_owned())),
            Key::Backspace => {
                self.push(press(egui::Key::Backspace, true));
                self.push(press(egui::Key::Backspace, false));
            }
            Key::Enter => {
                self.push(press(egui::Key::Enter, true));
                self.push(press(egui::Key::Enter, false));
            }
            Key::Abc => self.full_keyboard = true,
        }
        self.request_frame();
    }

    /// A pinch: the factor since the last call (>1 zooms in).
    pub fn zoom(&mut self, factor: f32) {
        if factor.is_finite() && factor > 0.0 {
            self.push(egui::Event::Zoom(factor));
            self.request_frame();
        }
    }

    /// Two fingers' twist: radians since the last call, clockwise on screen.
    pub fn rotate(&mut self, radians: f32) {
        if radians.is_finite() && radians != 0.0 {
            self.push(egui::Event::Rotate(radians));
            self.request_frame();
        }
    }

    /// Text typed on the software or hardware keyboard.
    pub fn text(&mut self, text: &str) {
        if !text.is_empty() {
            self.push(egui::Event::Text(text.to_owned()));
            self.request_frame();
        }
    }

    /// A hardware key by egui's name for it (`Escape`, `Enter`, `A`, `ArrowLeft`…).
    pub fn key(&mut self, name: &str, pressed: bool, modifiers: egui::Modifiers) {
        self.set_modifiers(modifiers);
        if let Some(key) = egui::Key::from_name(name) {
            self.push(egui::Event::Key { key, physical_key: None, pressed, repeat: false, modifiers });
            // egui turns Cmd+C/X/V into its clipboard events only through the integration.
            if pressed && modifiers.command {
                match key {
                    egui::Key::C => self.push(egui::Event::Copy),
                    egui::Key::X => self.push(egui::Event::Cut),
                    _ => {}
                }
            }
            self.request_frame();
        }
    }

    pub fn paste(&mut self, text: &str) {
        self.push(egui::Event::Paste(text.to_owned()));
        self.request_frame();
    }

    pub fn set_modifiers(&mut self, modifiers: egui::Modifiers) {
        if modifiers != self.modifiers {
            self.modifiers = modifiers;
            self.push(egui::Event::ModifiersChanged(modifiers));
            self.request_frame();
        }
    }

    pub fn pencil_action(&mut self, action: PencilAction) {
        match action {
            PencilAction::SwitchPrevious => {
                for pressed in [true, false] {
                    self.push(egui::Event::Key {
                        key: egui::Key::Escape,
                        physical_key: None,
                        pressed,
                        repeat: false,
                        modifiers: egui::Modifiers::NONE,
                    });
                }
            }
            PencilAction::ShowPalette => solidcraft_ui_egui::shortcut_box::open(&mut self.app, self.last_pos),
        }
        self.request_frame();
    }

    /// Text SolidCraft copied since the last call, for the system pasteboard.
    /// The document picker the view should present next, as JSON (left queued: see `pop_picker`).
    pub fn peek_picker(&self) -> Option<String> {
        self.pickers.borrow().peek().and_then(|r| serde_json::to_string(r).ok())
    }

    pub fn pop_picker(&mut self) {
        self.pickers.borrow_mut().pop();
    }

    /// The picker `id` answered `path` (`None`: cancelled); SolidCraft continues next frame.
    pub fn picker_done(&mut self, id: u64, path: Option<String>) {
        if !self.pickers.borrow_mut().answer(id, path) {
            log::warn!("Trigon: no picker {id} is waiting");
        }
        self.repaint_at = Some(std::time::Instant::now());
    }

    /// Write changed preferences now (the app is going to the background).
    pub fn save_prefs(&mut self) {
        let _ = self.prefs.save_if_changed(&self.app, true);
    }

    pub fn take_clipboard(&mut self) -> Option<String> {
        self.clipboard_out.take()
    }

    /// Put back text the host had no room for, unless something newer was copied.
    pub fn keep_clipboard(&mut self, text: String) {
        self.clipboard_out.get_or_insert(text);
    }

    /// Whether a frame is due now: input arrived or SolidCraft asked to be drawn again.
    pub fn needs_frame(&self) -> bool {
        let now = std::time::Instant::now();
        let woken = self.woken.lock().ok().and_then(|w| *w);
        self.queue.iter().any(|b| !b.is_empty()) || self.repaint_at.is_some_and(|t| t <= now) || woken.is_some_and(|t| t <= now)
    }

    fn push(&mut self, event: egui::Event) {
        match self.queue.back_mut() {
            Some(batch) => batch.push(event),
            None => self.queue.push_back(vec![event]),
        }
    }

    /// What is pushed next goes to the frame after the current batch's.
    fn frame_break(&mut self) {
        if self.queue.back().is_some_and(|b| !b.is_empty()) {
            self.queue.push_back(Vec::new());
        }
    }

    fn next_batch(&mut self) -> Vec<egui::Event> {
        let batch = self.queue.pop_front().unwrap_or_default();
        if self.queue.is_empty() {
            self.queue.push_back(Vec::new());
        }
        // The pointer of this frame's press, if it has one (the pointer's own presses only: a
        // right click from a held touch keeps the last).
        for event in &batch {
            if let egui::Event::PointerButton { pressed: true, button: egui::PointerButton::Primary | egui::PointerButton::Middle, .. } = event
                && let Some(finger) = self.press_fingers.pop_front()
            {
                self.app.finger_pointer = finger;
            }
        }
        batch
    }

    fn request_frame(&mut self) {
        self.repaint_at = Some(std::time::Instant::now());
    }

    /// Run SolidCraft for one frame and present it. Returns [`flags`].
    pub fn frame(&mut self) -> u32 {
        if let Ok(mut w) = self.woken.lock() {
            *w = None;
        }
        // egui's points include SolidCraft's interface scale (zoom), as in egui's own window
        // integration: UIKit's points are divided by it, or a scaled interface overflows the
        // screen and taps land beside what they aim at.
        let zoom = zoom_of(self.ctx.zoom_factor());
        let full = egui::vec2(self.config.width as f32, self.config.height as f32) / self.scale;
        let size = laid_out(full, self.keyboard) / zoom;
        let mut viewports = egui::ViewportIdMap::default();
        viewports.insert(
            egui::ViewportId::ROOT,
            egui::ViewportInfo {
                native_pixels_per_point: Some(self.scale),
                inner_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size)),
                focused: Some(true),
                ..Default::default()
            },
        );
        let mut raw = egui::RawInput {
            viewport_id: egui::ViewportId::ROOT,
            viewports,
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size)),
            safe_area_insets: Some(egui::SafeAreaInsets(self.insets / zoom)),
            max_texture_side: Some(self.rs.device.limits().max_texture_dimension_2d as usize),
            time: Some(self.start.elapsed().as_secs_f64()),
            predicted_dt: 1.0 / 120.0,
            events: self.next_batch(),
            focused: true,
            ..Default::default()
        };
        self.app.raw_input_hook(&mut raw);
        // The number pad beside the field, where it was last frame.
        let pad =
            self.field_rect.filter(|_| self.keypad_open).map(|field| crate::keypad::place(field, egui::Rect::from_min_size(egui::Pos2::ZERO, size)));
        let held = self.keypad.held();
        let looks = &self.looks;
        let workspaces = &mut self.workspaces;
        let app = &mut self.app;
        let output = self.ctx.run_ui(raw, |ui| {
            app.logic(ui.ctx());
            app.ui(ui);
            crate::looks_panel::show(ui.ctx(), app, looks);
            workspaces.show(ui.ctx(), app);
            if let Some(pad) = pad {
                crate::keypad::paint(ui.ctx(), pad, held);
            }
        });
        self.keypad.shown = pad;

        for command in &output.platform_output.commands {
            if let egui::OutputCommand::CopyText(text) = command {
                self.clipboard_out = Some(text.clone());
            }
        }
        // A field the user tapped (now, or again later to bring it back) gets the number pad, not
        // one a dialog or tool focused by itself; the system keyboard, which covers half the
        // screen, only after ABC. Both go when the field does.
        let ime = output.platform_output.ime.as_ref();
        let editing = ime.is_some();
        let tapped_field = field_tapped(&self.ctx, self.last_tap, &mut self.tapped) && editing;
        if !editing {
            self.full_keyboard = false;
        }
        let was_open = self.keypad_open;
        self.keypad_open = editing && !self.full_keyboard && (tapped_field || (self.editing && self.keypad_open));
        self.wants_keyboard = editing && self.full_keyboard;
        self.field_rect = ime.map(|ime| ime.rect);
        self.editing = editing;
        // The pad appears or goes in the next frame.
        let pad_changed = self.keypad_open != was_open || (self.keypad_open && self.keypad.shown.is_none());
        let delay = output.viewport_output.get(&egui::ViewportId::ROOT).map_or(std::time::Duration::MAX, |v| v.repaint_delay);
        self.repaint_at = std::time::Instant::now().checked_add(delay);
        if pad_changed {
            self.request_frame();
        }
        // A deferred preferences check needs a frame of its own once it is due.
        if let Some(at) = self.prefs.save_if_changed(&self.app, false) {
            self.repaint_at = Some(self.repaint_at.map_or(at, |t| t.min(at)));
        }

        let ppp = output.pixels_per_point;
        let primitives = self.ctx.tessellate(output.shapes, ppp);
        self.present(&primitives, output.textures_delta, ppp);
        if self.wants_keyboard { flags::WANTS_KEYBOARD } else { 0 }
    }

    fn present(&mut self, primitives: &[egui::ClippedPrimitive], mut textures: egui::TexturesDelta, ppp: f32) {
        let rs = &self.rs;
        let frame = match self.surface.get_current_texture() {
            wgpu::CurrentSurfaceTexture::Success(f) | wgpu::CurrentSurfaceTexture::Suboptimal(f) => f,
            other => {
                // Outdated or lost (the layer resized, the app came back from the background):
                // configure again and draw on the next tick. Textures are uploaded and freed
                // anyway so the atlas stays in step with egui.
                log::warn!("Trigon: no drawable this frame ({other:?}); reconfiguring");
                self.surface.configure(&rs.device, &self.config);
                apply_textures(&mut rs.renderer.write(), &rs.device, &rs.queue, &mut textures, true);
                self.repaint_at = Some(std::time::Instant::now());
                return;
            }
        };
        let screen = egui_wgpu::ScreenDescriptor { size_in_pixels: [self.config.width, self.config.height], pixels_per_point: ppp };
        let mut encoder = rs.device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("trigon") });
        let user_buffers = {
            let mut renderer = rs.renderer.write();
            apply_textures(&mut renderer, &rs.device, &rs.queue, &mut textures, false);
            renderer.update_buffers(&rs.device, &rs.queue, &mut encoder, primitives, &screen)
        };
        {
            let renderer = rs.renderer.read();
            let target = frame.texture.create_view(&wgpu::TextureViewDescriptor::default());
            let (view, resolve_target) = match &self.msaa {
                Some(msaa) => (msaa, Some(&target)),
                None => (&target, None),
            };
            let pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("trigon_egui"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view,
                    resolve_target,
                    ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::BLACK), store: wgpu::StoreOp::Store },
                    depth_slice: None,
                })],
                depth_stencil_attachment: self.depth.as_ref().map(|view| wgpu::RenderPassDepthStencilAttachment {
                    view,
                    depth_ops: Some(wgpu::Operations { load: wgpu::LoadOp::Clear(1.0), store: wgpu::StoreOp::Discard }),
                    stencil_ops: Some(wgpu::Operations { load: wgpu::LoadOp::Clear(0), store: wgpu::StoreOp::Discard }),
                }),
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            renderer.render(&mut pass.forget_lifetime(), primitives, &screen);
        }
        rs.queue.submit(user_buffers.into_iter().chain(std::iter::once(encoder.finish())));
        rs.queue.present(frame);
        apply_textures(&mut rs.renderer.write(), &rs.device, &rs.queue, &mut textures, true);
    }

    /// The MSAA colour target and the depth/stencil SolidCraft's viewport draws into, at the
    /// drawable's size.
    fn make_targets(&mut self) {
        let samples = self.rs.msaa_samples;
        let size = wgpu::Extent3d { width: self.config.width, height: self.config.height, depth_or_array_layers: 1 };
        let make = |format: wgpu::TextureFormat, label: &str| {
            self.rs
                .device
                .create_texture(&wgpu::TextureDescriptor {
                    label: Some(label),
                    size,
                    mip_level_count: 1,
                    sample_count: samples,
                    dimension: wgpu::TextureDimension::D2,
                    format,
                    usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
                    view_formats: &[],
                })
                .create_view(&wgpu::TextureViewDescriptor::default())
        };
        self.msaa = (samples > 1).then(|| make(self.config.format, "trigon_msaa"));
        self.depth = self.depth_format.map(|f| make(f, "trigon_depth"));
    }
}

/// Where a tap counts as a tap on the focused text field. egui reports only the text's own
/// extent (`IMEOutput::rect`, as wide as "10 mm"), while the field's box runs further right: take
/// the text's row, from just left of the text to 320 points past it (a field's width in
/// Where a cancelled press is let go: off every widget, so it is no click.
const CANCEL_AT: egui::Pos2 = egui::pos2(-10_000.0, -10_000.0);

/// A press let go without being a click or a drag: the pointer leaves, then (next frame) the
/// button comes up off every widget.
/// The one-finger touch egui is told about with a finger's pointer events (`pointer`). Always
/// the same touch: two fingers are Trigon's own gestures, never egui's.
fn finger_touch(phase: Phase, pos: egui::Pos2) -> Option<egui::Event> {
    let phase = match phase {
        Phase::Down => egui::TouchPhase::Start,
        Phase::Move => egui::TouchPhase::Move,
        Phase::Up => egui::TouchPhase::End,
        Phase::Cancel => egui::TouchPhase::Cancel,
        Phase::Hover | Phase::Leave => return None,
    };
    Some(egui::Event::Touch { device_id: egui::TouchDeviceId(0), id: egui::TouchId(0), phase, pos, force: None })
}

fn cancel_events(button: egui::PointerButton, modifiers: egui::Modifiers) -> [egui::Event; 2] {
    [egui::Event::PointerGone, egui::Event::PointerButton { pos: CANCEL_AT, button, pressed: false, modifiers }]
}

/// The part of the view SolidCraft lays out in (points): all of it, less what the keyboard covers
/// (keeping at least a strip, should a keyboard report more than the view).
fn laid_out(full: egui::Vec2, keyboard: f32) -> egui::Vec2 {
    egui::vec2(full.x, (full.y - keyboard).max(full.y.min(120.0)))
}

/// A usable zoom factor (egui's `zoom_factor`: SolidCraft's interface scale).
fn zoom_of(zoom: f32) -> f32 {
    if zoom.is_finite() && zoom > 0.0 { zoom } else { 1.0 }
}

/// A UIKit position (points) in egui's points at this interface scale.
fn to_ui(p: egui::Pos2, zoom: f32) -> egui::Pos2 {
    (p.to_vec2() / zoom_of(zoom)).to_pos2()
}

/// SolidCraft's forms). The label column, to the left, doesn't count.
/// After a frame: whether the text field that has focus is one a finger or the pencil tapped
/// (`lifted`: when it last lifted). egui says which widget each tap clicked; a field that took
/// focus by itself, even right under the finger (a tool's value typed after a tap on the model),
/// was not tapped. `tapped` keeps the last tapped widget between frames, as focus can follow a
/// frame later.
fn field_tapped(ctx: &egui::Context, lifted: Option<std::time::Instant>, tapped: &mut Option<(std::time::Instant, egui::Id)>) -> bool {
    let recent = |at: std::time::Instant| at.elapsed() < std::time::Duration::from_secs(1);
    if let (Some(id), Some(at)) = (ctx.interaction_snapshot(|s| s.clicked), lifted.filter(|at| recent(*at))) {
        *tapped = Some((at, id));
    }
    let focused = ctx.memory(|m| m.focused());
    let hit = tapped.is_some_and(|(at, id)| recent(at) && Some(id) == focused);
    if hit {
        *tapped = None;
    }
    hit
}

fn sane_scale(scale: f32) -> f32 {
    if scale.is_finite() && scale >= 0.5 { scale.min(8.0) } else { 2.0 }
}

#[cfg(test)]
mod tests {
    /// A texture egui lets go of is freed in the renderer and taken out of the frame's delta.
    /// Left in it, the delta's drop asserts (debug builds) inside trigon_frame: the canvas stopped
    /// after opening a design, whose progress dialog frees a texture when it closes.
    #[test]
    fn freed_textures_leave_the_delta() -> Result<(), String> {
        use egui_wgpu::wgpu;
        let mut desc = wgpu::InstanceDescriptor::new_without_display_handle_from_env();
        desc.backends &= wgpu::Backends::PRIMARY;
        let instance = wgpu::Instance::new(desc);
        let Ok(adapter) = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions::default())) else {
            // No GPU on this machine (a CI container): nothing to draw with, nothing to check.
            return Ok(());
        };
        let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor::default())).map_err(|e| e.to_string())?;
        let mut renderer = egui_wgpu::Renderer::new(&device, wgpu::TextureFormat::Bgra8Unorm, egui_wgpu::RendererOptions::default());
        let ctx = egui::Context::default();
        let mut handle = None;
        let mut frees = 0;
        for frame in 0..3 {
            let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
                if frame == 0 {
                    handle = Some(ui.ctx().load_texture("dialog", egui::ColorImage::filled([4, 4], egui::Color32::RED), Default::default()));
                } else {
                    handle = None;
                }
            });
            frees += out.textures_delta.free.len();
            super::apply_textures(&mut renderer, &device, &queue, &mut out.textures_delta, false);
            super::apply_textures(&mut renderer, &device, &queue, &mut out.textures_delta, true);
            if !out.textures_delta.is_empty() {
                return Err(format!("frame {frame}: {} frees left in the delta", out.textures_delta.free.len()));
            }
        }
        if frees == 0 { Err("the texture was never freed".into()) } else { Ok(()) }
    }

    /// A finger's touch tells egui it is on a touch screen: then its panels scroll under a
    /// dragging finger and its labels don't select text instead (egui's `DragScroll::OnTouch`
    /// and label rules). Hover is no touch.
    #[test]
    fn a_finger_makes_egui_a_touch_screen() {
        use super::{Phase, finger_touch};
        let ctx = egui::Context::default();
        let run = |events: Vec<egui::Event>| {
            let raw = egui::RawInput { events, ..Default::default() };
            let mut out = ctx.run_ui(raw, |_| {});
            out.textures_delta.clear();
        };
        run(Vec::new());
        assert!(!egui::scroll_area::DragScroll::OnTouch.enabled(&ctx));
        let pos = egui::pos2(10.0, 10.0);
        run(finger_touch(Phase::Down, pos).into_iter().collect());
        run(finger_touch(Phase::Up, pos).into_iter().collect());
        assert!(ctx.input(|i| i.has_touch_screen()));
        assert!(egui::scroll_area::DragScroll::OnTouch.enabled(&ctx), "panels scroll by finger");
        assert_eq!(finger_touch(Phase::Hover, pos), None);
        assert_eq!(finger_touch(Phase::Leave, pos), None);
    }

    /// A cancelled press (a second finger, a touch held for the context menu) clicks nothing and
    /// drags nothing; a plain release where it was pressed would click.
    #[test]
    fn a_cancelled_press_is_no_click_and_no_drag() {
        use egui::{Event, PointerButton, Rect, pos2, vec2};
        let run = |cancel: bool| {
            let ctx = egui::Context::default();
            let (mut clicked, mut dragged, mut t) = (false, vec2(0.0, 0.0), 0.0);
            let at = pos2(50.0, 30.0);
            let press = Event::PointerButton { pos: at, button: PointerButton::Primary, pressed: true, modifiers: Default::default() };
            let release = Event::PointerButton { pos: at, button: PointerButton::Primary, pressed: false, modifiers: Default::default() };
            let ending: Vec<Vec<Event>> = if cancel {
                super::cancel_events(PointerButton::Primary, Default::default()).into_iter().map(|e| vec![e]).collect()
            } else {
                vec![vec![release]]
            };
            let frames = [vec![Event::PointerMoved(at)], vec![press], vec![]].into_iter().chain(ending).chain([vec![]]);
            for events in frames {
                t += 1.0 / 60.0;
                let raw = egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(800.0, 600.0))),
                    time: Some(t),
                    events,
                    ..Default::default()
                };
                let mut out = ctx.run_ui(raw, |ui| {
                    let r = ui.interact(Rect::from_min_size(pos2(10.0, 10.0), vec2(100.0, 40.0)), egui::Id::new("b"), egui::Sense::click_and_drag());
                    clicked |= r.clicked();
                    dragged += r.drag_delta();
                });
                out.textures_delta.clear();
            }
            (clicked, dragged)
        };
        assert_eq!(run(false), (true, vec2(0.0, 0.0)), "a release where it was pressed is a click");
        assert_eq!(run(true), (false, vec2(0.0, 0.0)), "a cancelled press is neither");
    }

    #[test]
    fn the_interface_lays_out_above_the_keyboard() {
        let full = egui::vec2(1032.0, 1376.0);
        assert_eq!(super::laid_out(full, 0.0), full);
        assert_eq!(super::laid_out(full, 370.0), egui::vec2(1032.0, 1006.0));
        assert_eq!(super::laid_out(full, 5000.0), egui::vec2(1032.0, 120.0), "never nothing");
    }

    #[test]
    fn uikit_points_become_egui_points_at_the_interface_scale() {
        assert_eq!(super::to_ui(egui::pos2(125.0, 250.0), 1.25), egui::pos2(100.0, 200.0));
        assert_eq!(super::to_ui(egui::pos2(40.0, 30.0), 1.0), egui::pos2(40.0, 30.0));
        assert_eq!(super::to_ui(egui::pos2(40.0, 30.0), 0.0), egui::pos2(40.0, 30.0), "a broken zoom leaves points as they are");
        assert_eq!(super::zoom_of(f32::NAN), 1.0);
    }

    /// The software keyboard comes up for a text field the finger tapped, anywhere on its box,
    /// not for one a tool focused under the finger by itself (a circle's diameter, typed after
    /// its centre is tapped), nor for a tap on the field's label.
    #[test]
    fn the_keyboard_is_for_a_tapped_field_not_one_that_appears_under_the_finger() {
        use egui::{Event, PointerButton, pos2};
        let tap = |at: egui::Pos2| {
            let ctx = egui::Context::default();
            let (mut value, mut diameter, mut tapped) = (String::from("10 mm"), String::from("0"), None);
            let mut shown = false;
            let mut keyboard = false;
            let press = |pressed| Event::PointerButton { pos: at, button: PointerButton::Primary, pressed, modifiers: Default::default() };
            let frames = vec![
                vec![],
                vec![Event::PointerMoved(at)],
                vec![press(true)],
                vec![Event::PointerMoved(at), press(false)],
                vec![Event::PointerGone],
                vec![],
                vec![],
            ];
            let mut lifted = None;
            for (i, events) in frames.into_iter().enumerate() {
                if i == 3 {
                    lifted = Some(std::time::Instant::now());
                }
                let raw = egui::RawInput {
                    events,
                    screen_rect: Some(egui::Rect::from_min_size(pos2(0.0, 0.0), egui::vec2(800.0, 600.0))),
                    ..Default::default()
                };
                let mut out = ctx.run_ui(raw, |ui| {
                    ui.horizontal(|ui| {
                        ui.add_sized(egui::vec2(100.0, 24.0), egui::Label::new("Distance"));
                        ui.add_sized(egui::vec2(160.0, 24.0), egui::TextEdit::singleline(&mut value).id(egui::Id::new("distance")));
                    });
                    // A canvas: a tap on it puts a diameter field just where the finger is.
                    let canvas = ui.allocate_response(egui::vec2(800.0, 400.0), egui::Sense::click());
                    if canvas.clicked() {
                        shown = true;
                    }
                    if shown {
                        let field = egui::Rect::from_center_size(at, egui::vec2(120.0, 24.0));
                        let r = ui.put(field, egui::TextEdit::singleline(&mut diameter).id(egui::Id::new("diameter")));
                        r.request_focus();
                    }
                });
                out.textures_delta.clear();
                keyboard |= super::field_tapped(&ctx, lifted, &mut tapped);
            }
            keyboard
        };
        assert!(tap(pos2(240.0, 12.0)), "the field's box, right of its text");
        assert!(!tap(pos2(40.0, 12.0)), "the field's label");
        assert!(!tap(pos2(400.0, 300.0)), "the canvas, where a field then appears");
    }
}
