//! The eframe window: Trigon on macOS (and any desktop eframe runs on), `cargo run -p trigon`.
//! The iPad app uses the native host instead (src/host.rs, src/ffi.rs).

use solidcraft_engine::Session;
use solidcraft_ui_egui::SolveApp;

const DEPTH_BITS: u8 = 24;
const STENCIL_BITS: u8 = 8;
const MSAA: u16 = 4;

/// The settings key eframe keeps the window and preferences under.
const APP_ID: &str = "Trigon";

struct App {
    solve: SolveApp,
    looks: trigon_render::executor::Looks,
    workspaces: crate::workspaces::Workspaces,
}

impl eframe::App for App {
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.solve.logic(ctx);
    }
    fn raw_input_hook(&mut self, _ctx: &egui::Context, raw: &mut egui::RawInput) {
        self.solve.raw_input_hook(raw);
    }
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.solve.ui(ui);
        crate::looks_panel::show(ui.ctx(), &mut self.solve, &self.looks);
        self.workspaces.show(ui.ctx(), &mut self.solve);
    }
    fn save(&mut self, storage: &mut dyn eframe::Storage) {
        storage.set_string(solidcraft_ui_egui::prefs::STORAGE_KEY, self.solve.prefs());
    }
    fn on_exit(&mut self) {
        // A save still being written ends before the app does.
        solidcraft_ui_egui::save_job::tick(&mut self.solve, true);
        solidcraft_ui_egui::recovery_ui::close(&mut self.solve);
    }
}

/// Open the window and run SolidCraft until it closes.
pub fn run() -> eframe::Result {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default().with_title("Trigon").with_inner_size([1280.0, 800.0]),
        depth_buffer: DEPTH_BITS,
        stencil_buffer: STENCIL_BITS,
        multisampling: MSAA,
        ..Default::default()
    };
    eframe::run_native(
        APP_ID,
        options,
        Box::new(|cc| {
            solidcraft_ui_egui::fonts::setup_bundled_fonts(&cc.egui_ctx);
            let mut app = SolveApp::new(Session::default(), crate::setup::services());
            let looks = crate::setup::configure(&mut app);
            app.integrated_titlebar = cfg!(target_os = "macos");
            if let Some(p) = cc.storage.and_then(|s| solidcraft_ui_egui::prefs::stored(|k| s.get_string(k))) {
                app.load_prefs(&p);
            }
            crate::setup::after_prefs(&mut app, None);
            if let Some(rs) = &cc.wgpu_render_state {
                app.set_wgpu(rs, DEPTH_BITS, STENCIL_BITS, rs.msaa_samples);
                solidcraft_ui_egui::gpu::install_picture_renderer(rs);
            }
            Ok(Box::new(App { solve: app, looks, workspaces: Default::default() }))
        }),
    )
}
