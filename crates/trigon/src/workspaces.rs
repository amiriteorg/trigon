//! Trigon's own workspaces in SolidCraft's switcher: Simulation (static stress on the device,
//! the result coloured on the part) and Drawing (an engineering drawing of the design, shown as
//! the sheet, exported as PDF, SVG or DXF). Both sit over the Design viewport; their panels are
//! finger sized.

use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};

use egui::{Color32, Pos2, Rect, Stroke, Vec2};
use solidcraft_engine::Sel;
use solidcraft_engine::geom::Vec3;
use solidcraft_ui_egui::{HostWorkspace, SolveApp};

pub const SIMULATION: &str = "trigon-simulation";
pub const DRAWING: &str = "trigon-drawing";

/// Add Trigon's workspaces to the switcher.
pub fn register(app: &mut SolveApp) {
    app.services.host_workspaces = vec![
        HostWorkspace { id: SIMULATION.into(), name: "Simulation".into(), icon: String::new(), description: "Static stress on the device".into() },
        HostWorkspace { id: DRAWING.into(), name: "Drawing".into(), icon: "ws_drawing".into(), description: "Drawings of the design".into() },
    ];
}

/// The workspaces' state, kept by the host.
#[derive(Default)]
pub struct Workspaces {
    sim: Simulation,
    drawing: DrawingState,
}

impl Workspaces {
    /// Draw the open workspace's panels.
    pub fn show(&mut self, ctx: &egui::Context, app: &mut SolveApp) {
        match app.ui.host_workspace.as_deref() {
            Some(SIMULATION) => self.sim.show(ctx, app),
            Some(DRAWING) => self.drawing.show(ctx, app),
            _ => {}
        }
    }
}

// ---- Simulation ----

/// How a load acts.
#[derive(Clone, Copy, Debug, PartialEq)]
enum LoadKind {
    /// A force (N) pushing into the faces, along their mean normal.
    Push(f64),
    /// A pressure (MPa) on the faces.
    Pressure(f64),
}

#[derive(Clone, Debug, PartialEq)]
struct LoadSpec {
    faces: Vec<u32>,
    kind: LoadKind,
}

#[derive(Default)]
struct SimJob {
    done: f32,
    result: Option<Result<(crate::analysis::Part, trigon_sim::Results), String>>,
}

struct Simulation {
    body: Option<String>,
    fixed: Vec<u32>,
    loads: Vec<LoadSpec>,
    material: &'static str,
    elements: usize,
    force: f64,
    pressure: f64,
    job: Option<Arc<Mutex<SimJob>>>,
    show_result: bool,
}

impl Default for Simulation {
    fn default() -> Self {
        Simulation {
            body: None,
            fixed: Vec::new(),
            loads: Vec::new(),
            material: "steel",
            elements: 20_000,
            force: 100.0,
            pressure: 0.1,
            job: None,
            show_result: true,
        }
    }
}

const MATERIALS: [(&str, &str); 7] = [
    ("steel", "Steel"),
    ("stainless", "Stainless"),
    ("aluminium", "Aluminium"),
    ("titanium", "Titanium"),
    ("abs", "ABS"),
    ("pla", "PLA"),
    ("nylon", "Nylon"),
];
const QUALITY: [(usize, &str); 3] = [(5_000, "Quick"), (20_000, "Normal"), (60_000, "Fine")];

/// The faces of `body` selected now.
fn selected_faces(app: &SolveApp, body: &str) -> Vec<u32> {
    let mut v: Vec<u32> = app
        .session
        .selection
        .iter()
        .filter_map(|s| match s {
            Sel::Face { body: b, index, .. } if b == body => u32::try_from(*index).ok(),
            _ => None,
        })
        .collect();
    v.sort_unstable();
    v.dedup();
    v
}

/// The part to study: a selected body, else the one kept, else the first.
fn study_body(app: &SolveApp, kept: Option<&str>, parts: &[String]) -> Option<String> {
    let selected = app.session.selection.iter().find_map(|s| match s {
        Sel::Body { name } | Sel::Face { body: name, .. } => Some(name.clone()),
        _ => None,
    });
    selected
        .filter(|n| parts.contains(n))
        .or_else(|| kept.filter(|k| parts.iter().any(|p| p == k)).map(str::to_owned))
        .or_else(|| parts.first().cloned())
}

/// The study from the panel's settings, for `part`.
fn build_study(
    part: &crate::analysis::Part,
    fixed: &[u32],
    loads: &[LoadSpec],
    material: &str,
    elements: usize,
) -> Result<trigon_sim::Study, String> {
    if fixed.is_empty() {
        return Err("Fix at least one face: select faces, then Fix".into());
    }
    if loads.is_empty() {
        return Err("Add a load: select faces, then Push or Pressure".into());
    }
    let faces = crate::analysis::faces(part);
    let mut out = Vec::new();
    for l in loads {
        match l.kind {
            LoadKind::Push(n) => {
                // Into the faces: against their area-weighted outward normal.
                let mut normal = [0.0; 3];
                for f in faces.iter().filter(|f| l.faces.contains(&f.face)) {
                    for (k, c) in normal.iter_mut().enumerate() {
                        *c += f.normal[k] * f.area;
                    }
                }
                let len = normal.iter().map(|c| c * c).sum::<f64>().sqrt();
                if len <= 1e-12 {
                    return Err("The pushed faces face every way: push fewer at once".into());
                }
                out.push(trigon_sim::Load::Force { faces: l.faces.clone(), force: normal.map(|c| -c / len * n) });
            }
            LoadKind::Pressure(p) => out.push(trigon_sim::Load::Pressure { faces: l.faces.clone(), pressure: p }),
        }
    }
    let mut study = trigon_sim::Study::new(crate::analysis::sim_material(material)?, fixed.to_vec(), out);
    study.resolution = trigon_sim::Resolution::TargetElements(elements);
    Ok(study)
}

/// Blue (low) through green and yellow to red (high), for 0..=1.
pub fn stress_colour(t: f64) -> Color32 {
    let t = t.clamp(0.0, 1.0) as f32;
    let stops = [(0.0, [40, 80, 220]), (0.33, [40, 200, 200]), (0.55, [60, 200, 70]), (0.78, [240, 210, 40]), (1.0, [220, 40, 40])];
    let mut c = stops[0].1;
    for w in stops.windows(2) {
        let ((t0, a), (t1, b)) = (w[0], w[1]);
        if t <= t1 {
            let f = ((t - t0) / (t1 - t0)).clamp(0.0, 1.0);
            c = [0, 1, 2].map(|i| (f32::from(a[i]) + (f32::from(b[i]) - f32::from(a[i])) * f).round() as u8);
            break;
        }
        c = b;
    }
    Color32::from_rgb(c[0], c[1], c[2])
}

fn safety_colour(sf: f64) -> Color32 {
    if sf >= 2.0 {
        Color32::from_rgb(60, 190, 90)
    } else if sf >= 1.0 {
        Color32::from_rgb(235, 180, 40)
    } else {
        Color32::from_rgb(230, 70, 60)
    }
}

fn chip(ui: &mut egui::Ui, on: bool, text: &str) -> egui::Response {
    ui.add(egui::Button::selectable(on, text).min_size(Vec2::new(0.0, 36.0)))
}

impl Simulation {
    fn show(&mut self, ctx: &egui::Context, app: &mut SolveApp) {
        let parts = crate::analysis::parts(&app.session).unwrap_or_default();
        let names: Vec<String> = parts.iter().map(|p| p.name.clone()).collect();
        let body = study_body(app, self.body.as_deref(), &names);
        if body != self.body {
            // Another part: its own faces.
            self.fixed.clear();
            self.loads.clear();
            self.body = body.clone();
        }
        let selected = body.as_deref().map(|b| selected_faces(app, b)).unwrap_or_default();
        let running = self.job.as_ref().and_then(|j| j.lock().ok().map(|j| j.result.is_none())).unwrap_or(false);
        let mut solve = false;
        egui::Window::new("Simulation")
            .id(egui::Id::new("trigon_simulation"))
            .anchor(egui::Align2::LEFT_BOTTOM, egui::vec2(16.0, -84.0))
            .resizable(false)
            .default_width(300.0)
            .max_height((ctx.content_rect().height() - 300.0).max(200.0))
            .vscroll(true)
            .show(ctx, |ui| {
                let Some(body) = body.as_deref() else {
                    ui.label("Model a body to study it.");
                    return;
                };
                ui.label(egui::RichText::new(format!("Static stress of {body}")).strong());
                ui.label(egui::RichText::new(format!("{} face(s) selected", selected.len())).small());
                ui.add_space(6.0);
                ui.label(egui::RichText::new("Held fixed").small());
                ui.horizontal_wrapped(|ui| {
                    let mut drop = None;
                    for f in &self.fixed {
                        if chip(ui, true, &format!("Face {f}  ✕")).clicked() {
                            drop = Some(*f);
                        }
                    }
                    if let Some(f) = drop {
                        self.fixed.retain(|x| *x != f);
                    }
                    if ui.add_enabled(!selected.is_empty(), egui::Button::new("Fix selected").min_size(Vec2::new(0.0, 36.0))).clicked() {
                        for f in &selected {
                            if !self.fixed.contains(f) {
                                self.fixed.push(*f);
                            }
                        }
                    }
                });
                ui.add_space(6.0);
                ui.label(egui::RichText::new("Loads").small());
                let mut drop = None;
                for (i, l) in self.loads.iter().enumerate() {
                    let what = match l.kind {
                        LoadKind::Push(n) => format!("Push {n} N on face {:?}  ✕", l.faces),
                        LoadKind::Pressure(p) => format!("{p} MPa on face {:?}  ✕", l.faces),
                    };
                    if chip(ui, true, &what).clicked() {
                        drop = Some(i);
                    }
                }
                if let Some(i) = drop {
                    self.loads.remove(i);
                }
                ui.horizontal(|ui| {
                    ui.add(egui::DragValue::new(&mut self.force).range(0.0..=1e7).suffix(" N").speed(1.0));
                    if ui.add_enabled(!selected.is_empty(), egui::Button::new("Push selected").min_size(Vec2::new(0.0, 36.0))).clicked() {
                        self.loads.push(LoadSpec { faces: selected.clone(), kind: LoadKind::Push(self.force) });
                    }
                });
                ui.horizontal(|ui| {
                    ui.add(egui::DragValue::new(&mut self.pressure).range(0.0..=1e4).suffix(" MPa").speed(0.01));
                    if ui.add_enabled(!selected.is_empty(), egui::Button::new("Pressure").min_size(Vec2::new(0.0, 36.0))).clicked() {
                        self.loads.push(LoadSpec { faces: selected.clone(), kind: LoadKind::Pressure(self.pressure) });
                    }
                });
                ui.add_space(6.0);
                ui.label(egui::RichText::new("Material").small());
                ui.horizontal_wrapped(|ui| {
                    for (id, name) in MATERIALS {
                        if chip(ui, self.material == id, name).clicked() {
                            self.material = id;
                        }
                    }
                });
                ui.label(egui::RichText::new("Detail").small());
                ui.horizontal_wrapped(|ui| {
                    for (n, name) in QUALITY {
                        if chip(ui, self.elements == n, name).clicked() {
                            self.elements = n;
                        }
                    }
                });
                ui.add_space(6.0);
                if ui.add_enabled(!running, egui::Button::new("Solve").min_size(Vec2::new(0.0, 44.0))).clicked() {
                    solve = true;
                }
                if let Some(job) = &self.job
                    && let Ok(j) = job.lock()
                {
                    match &j.result {
                        None => {
                            ui.add(egui::ProgressBar::new(j.done).text("Solving"));
                            ctx.request_repaint_after(std::time::Duration::from_millis(200));
                        }
                        Some(Err(e)) => {
                            ui.colored_label(ui.visuals().error_fg_color, e);
                        }
                        Some(Ok((_, r))) => {
                            ui.label(format!("Peak stress  {:.3} MPa", r.max_von_mises));
                            ui.label(format!("Most movement  {:.4} mm", r.max_displacement));
                            if let Some(sf) = r.safety_factor {
                                ui.colored_label(safety_colour(sf), egui::RichText::new(format!("Safety factor  {sf:.2}")).strong());
                            }
                            ui.label(egui::RichText::new(format!("{} elements, {:.2} mm", r.element_count, r.voxel_size[0])).small());
                            ui.checkbox(&mut self.show_result, "Show stress on the part");
                        }
                    }
                }
            });
        if solve && let Some(part) = parts.iter().find(|p| Some(&p.name) == body.as_ref()) {
            match build_study(part, &self.fixed, &self.loads, self.material, self.elements) {
                Ok(study) => self.start(ctx, part.clone(), study),
                Err(e) => self.job = Some(Arc::new(Mutex::new(SimJob { done: 0.0, result: Some(Err(e)) }))),
            }
        }
        self.overlay(ctx, app);
    }

    fn start(&mut self, ctx: &egui::Context, part: crate::analysis::Part, study: trigon_sim::Study) {
        let job = Arc::new(Mutex::new(SimJob::default()));
        self.job = Some(job.clone());
        let ctx = ctx.clone();
        let spawned = std::thread::Builder::new().name("simulation".into()).spawn(move || {
            let mesh = trigon_sim::Mesh { positions: part.positions.clone(), triangles: part.triangles.clone(), tri_face: part.tri_face.clone() };
            let mut progress = |p: trigon_sim::Progress| {
                if let Ok(mut j) = job.lock() {
                    j.done = p.fraction as f32;
                }
                ctx.request_repaint();
            };
            let result = trigon_sim::solve(&mesh, &study, &AtomicBool::new(false), &mut progress).map_err(|e| e.to_string());
            if let Ok(mut j) = job.lock() {
                j.result = Some(result.map(|r| (part, r)));
            }
            ctx.request_repaint();
        });
        if let Err(e) = spawned {
            self.job = Some(Arc::new(Mutex::new(SimJob { done: 0.0, result: Some(Err(e.to_string())) })));
        }
    }

    /// The result on the part: its triangles coloured by von Mises stress, far ones first, with
    /// a scale bar.
    fn overlay(&self, ctx: &egui::Context, app: &SolveApp) {
        if !self.show_result {
            return;
        }
        let Some(job) = &self.job else { return };
        let Ok(j) = job.lock() else { return };
        let Some(Ok((part, r))) = &j.result else { return };
        let Some(rect) = app.viewport.rect else { return };
        let proj = solidcraft_ui_egui::viewport::projection(app, rect);
        let max = r.max_von_mises.max(1e-12);
        let screen: Vec<Option<(Pos2, f64)>> = part
            .positions
            .iter()
            .map(|p| {
                let w = Vec3::new(p[0], p[1], p[2]);
                let c = proj.vp.apply(w);
                let depth = if c[3].abs() > 1e-12 { c[2] / c[3] } else { 0.0 };
                proj.to_screen(w).map(|s| (s, depth))
            })
            .collect();
        let mut tris: Vec<(f64, [u32; 3])> = part
            .triangles
            .iter()
            .filter_map(|t| {
                let d = t.iter().map(|i| screen.get(*i as usize).copied().flatten().map(|s| s.1)).sum::<Option<f64>>()?;
                Some((d, *t))
            })
            .collect();
        tris.sort_by(|a, b| b.0.total_cmp(&a.0));
        let mut mesh = egui::Mesh::default();
        for (_, t) in &tris {
            // Every corner projects (the filter above).
            let corners: Vec<(Pos2, f64)> = t
                .iter()
                .filter_map(|i| {
                    screen.get(*i as usize).copied().flatten().map(|(pos, _)| (pos, r.vertex_von_mises.get(*i as usize).copied().unwrap_or(0.0)))
                })
                .collect();
            if let [a, b, c] = corners[..] {
                let n = mesh.vertices.len() as u32;
                for (pos, s) in [a, b, c] {
                    mesh.colored_vertex(pos, stress_colour(s / max));
                }
                mesh.add_triangle(n, n + 1, n + 2);
            }
        }
        let painter = ctx.layer_painter(egui::LayerId::background()).with_clip_rect(rect);
        painter.add(egui::Shape::mesh(mesh));
        // The scale: 0 to the peak.
        let bar = Rect::from_min_size(Pos2::new(rect.right() - 300.0, rect.bottom() - 150.0), Vec2::new(220.0, 14.0));
        let steps = 32;
        for k in 0..steps {
            let x0 = bar.left() + bar.width() * k as f32 / steps as f32;
            let x1 = bar.left() + bar.width() * (k + 1) as f32 / steps as f32;
            painter.rect_filled(
                Rect::from_min_max(Pos2::new(x0, bar.top()), Pos2::new(x1, bar.bottom())),
                0.0,
                stress_colour(f64::from(k) / f64::from(steps - 1)),
            );
        }
        let text = ctx.global_style().visuals.text_color();
        painter.text(bar.left_bottom() + Vec2::new(0.0, 4.0), egui::Align2::LEFT_TOP, "0", egui::FontId::proportional(12.0), text);
        painter.text(
            bar.right_bottom() + Vec2::new(0.0, 4.0),
            egui::Align2::RIGHT_TOP,
            format!("{max:.3} MPa"),
            egui::FontId::proportional(12.0),
            text,
        );
        painter.text(bar.left_top() - Vec2::new(0.0, 4.0), egui::Align2::LEFT_BOTTOM, "Von Mises stress", egui::FontId::proportional(12.0), text);
    }
}

// ---- Drawing ----

struct DrawingState {
    options: trigon_drawing::DrawingOptions,
    /// The drawing, for the design revision it was made from.
    made: Option<(u64, Result<trigon_drawing::Drawing, String>)>,
    saved: Option<Result<String, String>>,
}

impl Default for DrawingState {
    fn default() -> Self {
        DrawingState { options: crate::analysis::drawing_options("Drawing"), made: None, saved: None }
    }
}

/// Where exported drawings go: Documents/Trigon Drawings.
fn drawings_dir() -> std::path::PathBuf {
    let home = std::env::var_os("HOME").map(std::path::PathBuf::from).unwrap_or_else(std::env::temp_dir);
    home.join("Documents").join("Trigon Drawings")
}

impl DrawingState {
    fn show(&mut self, ctx: &egui::Context, app: &mut SolveApp) {
        use trigon_drawing::{Orientation, Projection, SheetSize};
        let revision = app.session.revision;
        let name = app.session.doc.name.clone();
        if self.made.as_ref().is_none_or(|(r, _)| *r != revision) {
            self.options.title.clone_from(&name);
            self.options.part_name.clone_from(&name);
            let made = crate::analysis::parts(&app.session).and_then(|p| crate::analysis::drawing(&p, &self.options));
            self.made = Some((revision, made));
        }
        let mut changed = false;
        let screen = ctx.content_rect();
        egui::Window::new(format!("Drawing — {name}"))
            .id(egui::Id::new("trigon_drawing"))
            .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 30.0))
            .resizable(false)
            .collapsible(false)
            .fixed_size(Vec2::new((screen.width() - 120.0).max(400.0), (screen.height() - 260.0).max(300.0)))
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    for (s, label) in [
                        (SheetSize::A4, "A4"),
                        (SheetSize::A3, "A3"),
                        (SheetSize::A2, "A2"),
                        (SheetSize::AnsiA, "Letter"),
                        (SheetSize::AnsiB, "Tabloid"),
                    ] {
                        if chip(ui, self.options.sheet == s, label).clicked() {
                            self.options.sheet = s;
                            changed = true;
                        }
                    }
                    ui.separator();
                    let land = self.options.orientation == Orientation::Landscape;
                    if chip(ui, land, "Landscape").clicked() {
                        self.options.orientation = Orientation::Landscape;
                        changed = true;
                    }
                    if chip(ui, !land, "Portrait").clicked() {
                        self.options.orientation = Orientation::Portrait;
                        changed = true;
                    }
                    ui.separator();
                    let first = self.options.projection == Projection::FirstAngle;
                    if chip(ui, first, "First angle").clicked() {
                        self.options.projection = Projection::FirstAngle;
                        changed = true;
                    }
                    if chip(ui, !first, "Third angle").clicked() {
                        self.options.projection = Projection::ThirdAngle;
                        changed = true;
                    }
                    ui.separator();
                    if chip(ui, self.options.dimensions, "Dimensions").clicked() {
                        self.options.dimensions = !self.options.dimensions;
                        self.options.hole_diameters = self.options.dimensions;
                        changed = true;
                    }
                });
                ui.horizontal(|ui| {
                    let ok = matches!(self.made, Some((_, Ok(_))));
                    for (ext, label) in [("pdf", "Save PDF"), ("svg", "Save SVG"), ("dxf", "Save DXF")] {
                        if ui.add_enabled(ok, egui::Button::new(label).min_size(Vec2::new(0.0, 40.0))).clicked()
                            && let Some((_, Ok(d))) = &self.made
                        {
                            self.saved = Some(save_drawing(d, &name, ext));
                        }
                    }
                    match &self.saved {
                        Some(Ok(path)) => {
                            ui.label(egui::RichText::new(format!("Saved {path}")).small());
                        }
                        Some(Err(e)) => {
                            ui.colored_label(ui.visuals().error_fg_color, e);
                        }
                        None => {}
                    }
                });
                ui.add_space(4.0);
                let area = ui.available_rect_before_wrap();
                ui.allocate_rect(area, egui::Sense::hover());
                match &self.made {
                    Some((_, Ok(d))) => paint_sheet(ui.painter_at(area), area, d),
                    Some((_, Err(e))) => {
                        ui.painter().text(
                            area.center(),
                            egui::Align2::CENTER_CENTER,
                            e,
                            egui::FontId::proportional(16.0),
                            ui.visuals().error_fg_color,
                        );
                    }
                    None => {}
                }
            });
        if changed {
            self.made = None;
            self.saved = None;
        }
    }
}

fn save_drawing(d: &trigon_drawing::Drawing, name: &str, ext: &str) -> Result<String, String> {
    let dir = drawings_dir();
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let stem: String = name.chars().map(|c| if c.is_alphanumeric() || matches!(c, ' ' | '-' | '_') { c } else { '_' }).collect();
    let file = format!("{}.{ext}", if stem.trim().is_empty() { "Drawing" } else { stem.trim() });
    let bytes = match ext {
        "pdf" => d.to_pdf(),
        "svg" => d.to_svg().into_bytes(),
        _ => d.to_dxf().into_bytes(),
    };
    std::fs::write(dir.join(&file), bytes).map_err(|e| e.to_string())?;
    Ok(file)
}

/// The sheet on paper, fitted into `area`: millimetres, y up, to points.
fn paint_sheet(painter: egui::Painter, area: Rect, d: &trigon_drawing::Drawing) {
    use trigon_drawing::{Anchor, Entity, Layer};
    let k = ((area.width() as f64 - 16.0) / d.width).min((area.height() as f64 - 16.0) / d.height).max(0.01);
    let size = Vec2::new((d.width * k) as f32, (d.height * k) as f32);
    let paper = Rect::from_center_size(area.center(), size);
    painter.rect_filled(paper, 2.0, Color32::WHITE);
    let at = |p: [f64; 2]| Pos2::new(paper.left() + (p[0] * k) as f32, paper.bottom() - (p[1] * k) as f32);
    let ink = Color32::from_rgb(20, 22, 26);
    let stroke = |layer: Layer| match layer {
        Layer::Visible => Stroke::new((0.5 * k).max(1.0) as f32, ink),
        Layer::Hidden => Stroke::new((0.25 * k).max(0.6) as f32, ink),
        Layer::Dim => Stroke::new((0.25 * k).max(0.6) as f32, Color32::from_rgb(30, 60, 140)),
        Layer::Border => Stroke::new((0.35 * k).max(0.8) as f32, ink),
    };
    let polyline = |pts: Vec<Pos2>, layer: Layer| {
        if layer == Layer::Hidden {
            let dash = (3.0 * k).max(3.0) as f32;
            for w in pts.windows(2) {
                painter.extend(egui::Shape::dashed_line(&[w[0], w[1]], stroke(layer), dash, dash * 0.5));
            }
        } else {
            painter.add(egui::Shape::line(pts, stroke(layer)));
        }
    };
    for e in &d.entities {
        match e {
            Entity::Line { layer, a, b } => polyline(vec![at(*a), at(*b)], *layer),
            Entity::Circle { layer, center, radius } => {
                let n = 48;
                polyline(
                    (0..=n)
                        .map(|i| {
                            let t = std::f64::consts::TAU * f64::from(i) / f64::from(n);
                            at([center[0] + radius * t.cos(), center[1] + radius * t.sin()])
                        })
                        .collect(),
                    *layer,
                );
            }
            Entity::Arc { layer, center, radius, start_deg, end_deg } => {
                let mut sweep = end_deg - start_deg;
                if sweep <= 0.0 {
                    sweep += 360.0;
                }
                let n = ((sweep / 7.5).ceil() as u32).max(2);
                polyline(
                    (0..=n)
                        .map(|i| {
                            let t = (start_deg + sweep * f64::from(i) / f64::from(n)).to_radians();
                            at([center[0] + radius * t.cos(), center[1] + radius * t.sin()])
                        })
                        .collect(),
                    *layer,
                );
            }
            Entity::Text { layer, pos, height, rotation_deg, anchor, text } => {
                let colour = stroke(*layer).color;
                let font = egui::FontId::proportional(((height * k) * 1.4).max(5.0) as f32);
                let galley = painter.layout_no_wrap(text.clone(), font, colour);
                let w = galley.size().x;
                let shift = match anchor {
                    Anchor::Left => 0.0,
                    Anchor::Center => -w / 2.0,
                    Anchor::Right => -w,
                };
                let angle = -(rotation_deg.to_radians() as f32);
                // Baseline at `pos`: the galley's top-left sits a row above, shifted for the anchor.
                let along = Vec2::new(angle.cos(), angle.sin());
                let up = Vec2::new(angle.sin(), -angle.cos());
                let origin = at(*pos) + along * shift + up * galley.size().y * 0.8;
                painter.add(egui::epaint::TextShape::new(origin, galley, colour).with_angle(angle));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    trait Got<T> {
        fn got(self) -> Result<T, String>;
    }
    impl<T, E: std::fmt::Display> Got<T> for Result<T, E> {
        fn got(self) -> Result<T, String> {
            self.map_err(|e| e.to_string())
        }
    }

    /// The scale runs blue to red through green and yellow; out-of-range values clamp.
    #[test]
    fn the_stress_scale_runs_blue_to_red() {
        let low = stress_colour(0.0);
        let high = stress_colour(1.0);
        assert!(low.b() > low.r() && high.r() > high.b());
        assert_eq!(stress_colour(-1.0), low);
        assert_eq!(stress_colour(7.0), high);
        let mid = stress_colour(0.55);
        assert!(mid.g() > mid.r() && mid.g() > mid.b(), "green in the middle: {mid:?}");
        assert_eq!(safety_colour(3.0), Color32::from_rgb(60, 190, 90));
        assert_eq!(safety_colour(0.5), Color32::from_rgb(230, 70, 60));
    }

    /// Pushing a face pushes into it, with the force asked for; a study needs supports and loads.
    #[test]
    fn a_push_goes_into_the_face() -> Result<(), String> {
        let mut s = solidcraft_engine::Session::default();
        s.execute("solid.box", &json!({"length": 100, "width": 10, "height": 10, "body_name": "Beam"})).got()?;
        let part = crate::analysis::part_named(&s, "Beam")?;
        let faces = crate::analysis::faces(&part);
        let top = faces.iter().find(|f| f.normal[2] > 0.99).ok_or("top")?.face;
        let end = faces.iter().find(|f| f.normal[0] < -0.99).ok_or("end")?.face;
        let loads = vec![LoadSpec { faces: vec![top], kind: LoadKind::Push(50.0) }];
        let study = build_study(&part, &[end], &loads, "aluminium", 2000)?;
        match study.loads.first() {
            Some(trigon_sim::Load::Force { force, .. }) => assert!((force[2] + 50.0).abs() < 1e-9 && force[0].abs() < 1e-9, "{force:?}"),
            other => return Err(format!("{other:?}")),
        }
        assert!(build_study(&part, &[], &loads, "steel", 2000).is_err(), "no supports");
        assert!(build_study(&part, &[end], &[], "steel", 2000).is_err(), "no loads");
        let r = crate::analysis::stress(&part, &study, &AtomicBool::new(false))?;
        assert!((r.reaction_force[2] - 50.0).abs() < 1e-3, "{:?}", r.reaction_force);
        Ok(())
    }

    /// Trigon's workspaces are in the switcher.
    #[test]
    fn the_workspaces_are_registered() {
        let mut app = SolveApp::new(Default::default(), Default::default());
        register(&mut app);
        let names: Vec<&str> = app.services.host_workspaces.iter().map(|w| w.name.as_str()).collect();
        assert_eq!(names, ["Simulation", "Drawing"]);
        assert!(drawings_dir().ends_with("Documents/Trigon Drawings"));
    }
}
