//! Trigon's own workspaces in SolidCraft's switcher: Simulation (static stress on the device,
//! the result coloured on the part), Drawing (an engineering drawing of the design, shown as
//! the sheet, exported as PDF, SVG or DXF) and Wind Tunnel (flow around the design: drag, lift
//! and the pressure on its surface). Both sit over the Design viewport; their panels are
//! finger sized.

use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};

use egui::{Color32, Pos2, Rect, Stroke, Vec2};
use solidcraft_engine::Sel;
use solidcraft_engine::geom::Vec3;
use solidcraft_ui_egui::{HostWorkspace, SolveApp};

pub const SIMULATION: &str = "trigon-simulation";
pub const DRAWING: &str = "trigon-drawing";
pub const WIND_TUNNEL: &str = "trigon-wind-tunnel";

/// Add Trigon's workspaces to the switcher.
pub fn register(app: &mut SolveApp) {
    app.services.host_workspaces = vec![
        HostWorkspace {
            id: SIMULATION.into(),
            name: "Simulation".into(),
            icon: "ws_simulation".into(),
            description: "Static stress on the device".into(),
        },
        HostWorkspace { id: DRAWING.into(), name: "Drawing".into(), icon: "ws_drawing".into(), description: "Drawings of the design".into() },
        HostWorkspace {
            id: WIND_TUNNEL.into(),
            name: "Wind Tunnel".into(),
            icon: "ws_wind_tunnel".into(),
            description: "Air or water flow around the design: drag, lift, surface pressure".into(),
        },
    ];
}

/// The workspaces' state, kept by the host.
#[derive(Default)]
pub struct Workspaces {
    sim: Simulation,
    drawing: DrawingState,
    wind: WindTunnel,
    /// The user's selection filter while Simulation narrows it to faces.
    saved_pick_off: Option<Vec<String>>,
}

impl Workspaces {
    /// Draw the open workspace's panels.
    pub fn show(&mut self, ctx: &egui::Context, app: &mut SolveApp) {
        let faces_only = app.ui.host_workspace.as_deref() == Some(SIMULATION);
        pick_faces_only(&mut app.ui.pick_off, &mut self.saved_pick_off, faces_only);
        match app.ui.host_workspace.as_deref() {
            Some(SIMULATION) => self.sim.show(ctx, app),
            Some(DRAWING) => self.drawing.show(ctx, app),
            Some(WIND_TUNNEL) => self.wind.show(ctx, app),
            _ => {}
        }
    }
}

/// What a tap can pick besides faces (SolidCraft's selection filter names).
const NOT_FACES: [&str; 7] = ["edges", "vertices", "sketch", "sketch_curves", "sketch_points", "dimensions", "constraints"];

/// Simulation fixes and loads faces only, and a finger on a small face (between a grille's holes)
/// would otherwise pick an edge: while `on`, the filter picks faces alone, and the user's own
/// filter comes back afterwards.
fn pick_faces_only(pick_off: &mut Vec<String>, saved: &mut Option<Vec<String>>, on: bool) {
    match (on, saved.is_some()) {
        (true, false) => {
            *saved = Some(pick_off.clone());
            for k in NOT_FACES {
                if !pick_off.iter().any(|x| x == k) {
                    pick_off.push(k.to_owned());
                }
            }
            pick_off.retain(|x| x != "faces");
        }
        (false, true) => {
            if let Some(own) = saved.take() {
                *pick_off = own;
            }
        }
        _ => {}
    }
}

/// The design's parts, extracted again only when the design changes (extraction meshes every
/// body, too slow to repeat each frame).
struct PartsCache {
    revision: Option<u64>,
    parts: Arc<Result<Vec<crate::analysis::Part>, String>>,
    /// The parts as one, made when first asked for at this revision.
    merged: Option<Arc<crate::analysis::Part>>,
}

impl Default for PartsCache {
    fn default() -> Self {
        PartsCache { revision: None, parts: Arc::new(Ok(Vec::new())), merged: None }
    }
}

impl PartsCache {
    fn get(&mut self, session: &solidcraft_engine::Session) -> Arc<Result<Vec<crate::analysis::Part>, String>> {
        if self.revision != Some(session.revision) {
            self.parts = Arc::new(crate::analysis::parts(session));
            self.merged = None;
            self.revision = Some(session.revision);
        }
        self.parts.clone()
    }

    /// The parts as one body (the wind tunnel's), if the design has any.
    fn merged(&mut self, session: &solidcraft_engine::Session) -> Option<Arc<crate::analysis::Part>> {
        let parts = self.get(session);
        let parts = parts.as_ref().as_ref().ok()?;
        Some(self.merged.get_or_insert_with(|| Arc::new(crate::analysis::merged(parts))).clone())
    }
}

/// A result is out of date once the part it was solved for is no longer the design's shape.
fn outdated(solved: &crate::analysis::Part, now: Option<&crate::analysis::Part>) -> bool {
    now != Some(solved)
}

const OUTDATED: &str = "The design changed since this result: run again to update it.";

/// What a run the user stopped says: not an error.
const STOPPED: &str = "Stopped";

/// A run's error as the panel shows it: a stop as a plain note, anything else as an error.
fn show_error(ui: &mut egui::Ui, e: &str) {
    if e == STOPPED {
        ui.label(egui::RichText::new(STOPPED).weak());
    } else {
        ui.colored_label(ui.visuals().error_fg_color, e);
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
    /// How long the solve took.
    seconds: f64,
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
    cancel: Arc<AtomicBool>,
    show_result: bool,
    parts: PartsCache,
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
            cancel: Arc::new(AtomicBool::new(false)),
            show_result: true,
            parts: PartsCache::default(),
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
    // Faces picked before an edit may be gone from the part now.
    let named = fixed.iter().chain(loads.iter().flat_map(|l| l.faces.iter()));
    if let Some(lost) = named.into_iter().find(|f| !faces.iter().any(|x| x.face == **f)) {
        return Err(format!("Face {lost} is no longer on {}: remove it and pick again", part.name));
    }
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

/// A workspace's panel: on the right under the view cube, clear of the Browser on the left,
/// tall enough that its buttons show without scrolling on an iPad in landscape.
fn side_panel<R>(ctx: &egui::Context, title: &str, id: &str, add: impl FnOnce(&mut egui::Ui) -> R) -> Option<egui::InnerResponse<Option<R>>> {
    const TOP: f32 = 270.0;
    // The window's own scroll area never shrinks, so a panel would keep the tallest height its
    // content ever had; this one shrinks to the content and scrolls when it is taller.
    let max_height = (ctx.content_rect().height() - TOP - 100.0).max(200.0);
    egui::Window::new(title.to_owned())
        .id(egui::Id::new(id.to_owned()))
        .anchor(egui::Align2::RIGHT_TOP, egui::vec2(-16.0, TOP))
        .resizable(false)
        .default_width(300.0)
        .show(ctx, |ui| egui::ScrollArea::vertical().max_height(max_height).auto_shrink([false, true]).show(ui, add).inner)
}

/// How long a run took: "0.84 s", "12.3 s", "2 min 05 s".
fn duration(seconds: f64) -> String {
    if seconds < 10.0 {
        format!("{seconds:.2} s")
    } else if seconds < 60.0 {
        format!("{seconds:.1} s")
    } else {
        let whole = seconds.round() as u64;
        format!("{} min {:02} s", whole / 60, whole % 60)
    }
}

/// "1 face", "3 faces".
fn faces_text(n: usize) -> String {
    if n == 1 { "1 face".into() } else { format!("{n} faces") }
}

/// "face 3", "faces 3, 4".
fn face_list(faces: &[u32]) -> String {
    let numbers: Vec<String> = faces.iter().map(u32::to_string).collect();
    format!("{} {}", if faces.len() == 1 { "face" } else { "faces" }, numbers.join(", "))
}

fn chip(ui: &mut egui::Ui, on: bool, text: &str) -> egui::Response {
    ui.add(egui::Button::selectable(on, text).min_size(Vec2::new(0.0, 36.0)))
}

impl Simulation {
    fn show(&mut self, ctx: &egui::Context, app: &mut SolveApp) {
        let all = self.parts.get(&app.session);
        let parts: &[crate::analysis::Part] = all.as_ref().as_ref().map_or(&[], |p| p.as_slice());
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
        let stale = self.job.as_ref().and_then(|j| {
            let j = j.lock().ok()?;
            let Some(Ok((solved, _))) = &j.result else { return None };
            Some(outdated(solved, parts.iter().find(|p| p.name == solved.name)))
        }) == Some(true);
        let mut solve = false;
        side_panel(ctx, "Simulation", "trigon_simulation", |ui| {
            let Some(body) = body.as_deref() else {
                ui.label("Model a body to study it.");
                return;
            };
            ui.label(egui::RichText::new(format!("Static stress of {body}")).strong());
            ui.label(egui::RichText::new(format!("{} selected", faces_text(selected.len()))).small());
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                if ui.add_enabled(!running, egui::Button::new("Solve").min_size(Vec2::new(0.0, 44.0))).clicked() {
                    solve = true;
                }
                if running && ui.add(egui::Button::new("Stop").min_size(Vec2::new(0.0, 44.0))).clicked() {
                    self.cancel.store(true, std::sync::atomic::Ordering::Relaxed);
                }
            });
            if let Some(job) = &self.job
                && let Ok(j) = job.lock()
            {
                match &j.result {
                    None => {
                        ui.add(egui::ProgressBar::new(j.done).text("Solving"));
                        ctx.request_repaint_after(std::time::Duration::from_millis(200));
                    }
                    Some(Err(e)) => show_error(ui, e),
                    Some(Ok((_, r))) => {
                        if stale {
                            ui.colored_label(ui.visuals().warn_fg_color, OUTDATED);
                        }
                        ui.label(format!("Peak stress  {:.3} MPa", r.max_von_mises));
                        ui.label(format!("Most movement  {:.4} mm", r.max_displacement));
                        if let Some(sf) = r.safety_factor {
                            ui.colored_label(safety_colour(sf), egui::RichText::new(format!("Safety factor  {sf:.2}")).strong());
                        }
                        ui.label(
                            egui::RichText::new(format!("{} elements, {:.2} mm, {}", r.element_count, r.voxel_size[0], duration(j.seconds))).small(),
                        );
                        ui.checkbox(&mut self.show_result, "Show stress on the part");
                    }
                }
            }
            ui.separator();
            ui.add_space(6.0);
            ui.label(egui::RichText::new("Held fixed").small());
            ui.horizontal_wrapped(|ui| {
                let mut drop = None;
                for f in &self.fixed {
                    if chip(ui, true, &format!("Face {f}  ×")).clicked() {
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
                    LoadKind::Push(n) => format!("Push {n} N on {}  ×", face_list(&l.faces)),
                    LoadKind::Pressure(p) => format!("{p} MPa on {}  ×", face_list(&l.faces)),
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
        });
        if solve && let Some(part) = parts.iter().find(|p| Some(&p.name) == body.as_ref()) {
            match build_study(part, &self.fixed, &self.loads, self.material, self.elements) {
                Ok(study) => self.start(ctx, part.clone(), study),
                Err(e) => self.job = Some(Arc::new(Mutex::new(SimJob { result: Some(Err(e)), ..Default::default() }))),
            }
        }
        let painted = !stale && self.overlay(ctx, app);
        if !painted && let Some(part) = parts.iter().find(|p| Some(&p.name) == body.as_ref()) {
            // Where the part is held and pushed, so it shows after the selection moves on.
            let loaded: Vec<u32> = self.loads.iter().flat_map(|l| l.faces.iter().copied()).collect();
            paint_faces(
                ctx,
                app,
                part,
                &[(&self.fixed, Color32::from_rgba_unmultiplied(60, 200, 120, 160)), (&loaded, Color32::from_rgba_unmultiplied(255, 150, 40, 170))],
            );
        }
    }

    fn start(&mut self, ctx: &egui::Context, part: crate::analysis::Part, study: trigon_sim::Study) {
        let job = Arc::new(Mutex::new(SimJob::default()));
        self.job = Some(job.clone());
        self.cancel = Arc::new(AtomicBool::new(false));
        let cancel = self.cancel.clone();
        let ctx = ctx.clone();
        let spawned = std::thread::Builder::new().name("simulation".into()).spawn(move || {
            let began = std::time::Instant::now();
            let mesh = trigon_sim::Mesh { positions: part.positions.clone(), triangles: part.triangles.clone(), tri_face: part.tri_face.clone() };
            let mut progress = |p: trigon_sim::Progress| {
                if let Ok(mut j) = job.lock() {
                    j.done = p.fraction as f32;
                }
                ctx.request_repaint();
            };
            let result = trigon_sim::solve(&mesh, &study, &cancel, &mut progress).map_err(|e| match e {
                trigon_sim::SimError::Cancelled => STOPPED.to_string(),
                e => e.to_string(),
            });
            if let Ok(mut j) = job.lock() {
                j.seconds = began.elapsed().as_secs_f64();
                j.result = Some(result.map(|r| (part, r)));
            }
            ctx.request_repaint();
        });
        if let Err(e) = spawned {
            self.job = Some(Arc::new(Mutex::new(SimJob { result: Some(Err(e.to_string())), ..Default::default() })));
        }
    }

    /// The result on the part: its triangles coloured by von Mises stress, far ones first, with
    /// a scale bar. Whether it painted one.
    fn overlay(&self, ctx: &egui::Context, app: &SolveApp) -> bool {
        if !self.show_result {
            return false;
        }
        let Some(job) = &self.job else { return false };
        let Ok(j) = job.lock() else { return false };
        let Some(Ok((part, r))) = &j.result else { return false };
        let values: Vec<Option<f64>> = r.vertex_von_mises.iter().map(|v| Some(*v)).collect();
        let max = r.max_von_mises.max(1e-12);
        paint_field(ctx, app, part, &values, (0.0, max), ("Von Mises stress", "0".into(), format!("{max:.3} MPa")));
        true
    }
}

/// A value per vertex of `part` drawn on it in the viewport, coloured over `range` blue to red
/// (no value: grey), far triangles first, with a labelled scale (title, low, high).
fn paint_field(
    ctx: &egui::Context,
    app: &SolveApp,
    part: &crate::analysis::Part,
    values: &[Option<f64>],
    range: (f64, f64),
    scale: (&str, String, String),
) {
    let Some(rect) = app.viewport.rect else { return };
    let proj = solidcraft_ui_egui::viewport::projection(app, rect);
    let span = (range.1 - range.0).max(1e-12);
    let colour = |v: Option<f64>| v.map_or(Color32::from_gray(140), |v| stress_colour((v - range.0) / span));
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
        let corners: Vec<(Pos2, Option<f64>)> = t
            .iter()
            .filter_map(|i| screen.get(*i as usize).copied().flatten().map(|(pos, _)| (pos, values.get(*i as usize).copied().flatten())))
            .collect();
        if let [a, b, c] = corners[..] {
            let n = mesh.vertices.len() as u32;
            for (pos, v) in [a, b, c] {
                mesh.colored_vertex(pos, colour(v));
            }
            mesh.add_triangle(n, n + 1, n + 2);
        }
    }
    let painter = ctx.layer_painter(egui::LayerId::background()).with_clip_rect(rect);
    painter.add(egui::Shape::mesh(mesh));
    // Bottom left, clear of the workspace panel on the right and the view bar in the middle.
    let bar = Rect::from_min_size(Pos2::new(rect.left() + 24.0, rect.bottom() - 150.0), Vec2::new(220.0, 14.0));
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
    let font = egui::FontId::proportional(12.0);
    painter.text(bar.left_bottom() + Vec2::new(0.0, 4.0), egui::Align2::LEFT_TOP, scale.1, font.clone(), text);
    painter.text(bar.right_bottom() + Vec2::new(0.0, 4.0), egui::Align2::RIGHT_TOP, scale.2, font.clone(), text);
    painter.text(bar.left_top() - Vec2::new(0.0, 4.0), egui::Align2::LEFT_BOTTOM, scale.0, font, text);
}

/// Faces of `part` tinted in the viewport, one colour per list: the triangles that face the
/// camera, so a face on the far side does not show through.
fn paint_faces(ctx: &egui::Context, app: &SolveApp, part: &crate::analysis::Part, sets: &[(&[u32], Color32)]) {
    if sets.iter().all(|(f, _)| f.is_empty()) {
        return;
    }
    let Some(rect) = app.viewport.rect else { return };
    let proj = solidcraft_ui_egui::viewport::projection(app, rect);
    let screen: Vec<Option<(Pos2, f32)>> = part
        .positions
        .iter()
        .map(|p| {
            let v = Vec3::new(p[0], p[1], p[2]);
            let c = proj.vp.apply(v);
            proj.to_screen(v).map(|s| (s, (c[2] / c[3]) as f32))
        })
        .collect();
    let mesh = marks_mesh(&screen, &part.triangles, &part.tri_face, sets, rect);
    ctx.layer_painter(egui::LayerId::background()).with_clip_rect(rect).add(egui::Shape::mesh(mesh));
}

/// The marked faces' triangles on screen, each in its set's colour, where nothing nearer covers
/// them. `screen` is every vertex's screen point and depth (smaller is nearer), `None` behind
/// the camera.
///
/// The part is drawn into a coarse buffer of which face is nearest in each [`MARK_CELL`]-point
/// cell; a marked triangle is cut into pieces of at most [`MARK_PIECE`] points, and a piece shows
/// where its own face is the nearest one. A depth test with a tolerance would flicker on the face
/// itself; asking "is this face in front here" does not.
fn marks_mesh(screen: &[Option<(Pos2, f32)>], triangles: &[[u32; 3]], tri_face: &[u32], sets: &[(&[u32], Color32)], rect: egui::Rect) -> egui::Mesh {
    let mut mesh = egui::Mesh::default();
    let front: Vec<([(Pos2, f32); 3], u32)> = triangles
        .iter()
        .zip(tri_face)
        .filter_map(|(t, &face)| {
            let [Some(a), Some(b), Some(c)] = t.map(|i| screen.get(i as usize).copied().flatten()) else { return None };
            faces_viewer(a.0, b.0, c.0).then_some(([a, b, c], face))
        })
        .collect();
    if !front.iter().any(|(_, face)| sets.iter().any(|(f, _)| f.contains(face))) {
        return mesh;
    }
    let buffer = FaceBuffer::draw(&front, rect);
    for (tri, face) in &front {
        let Some(colour) = sets.iter().find(|(f, _)| f.contains(face)).map(|(_, c)| *c) else { continue };
        let mut pieces = vec![tri.map(|v| v.0)];
        while let Some([a, b, c]) = pieces.pop() {
            let longest = [(a, b), (b, c), (c, a)].into_iter().map(|(p, q)| (p - q).length()).fold(0.0, f32::max);
            if longest > MARK_PIECE {
                // Four pieces from the edges' midpoints, wound as the triangle is.
                let (ab, bc, ca) = (a.lerp(b, 0.5), b.lerp(c, 0.5), c.lerp(a, 0.5));
                pieces.extend([[a, ab, ca], [ab, b, bc], [ca, bc, c], [ab, bc, ca]]);
                continue;
            }
            let centre = Pos2::new((a.x + b.x + c.x) / 3.0, (a.y + b.y + c.y) / 3.0);
            // Hidden where another face is nearest; shown where it is this one, or where no
            // cell sample landed (along the outline).
            if buffer.at(centre).is_some_and(|f| f != *face) {
                continue;
            }
            let n = mesh.vertices.len() as u32;
            for p in [a, b, c] {
                mesh.colored_vertex(p, colour);
            }
            mesh.add_triangle(n, n + 1, n + 2);
        }
    }
    mesh
}

/// The face buffer's cell, in points.
const MARK_CELL: f32 = 3.0;
/// The longest edge of a marked triangle's piece, in points.
const MARK_PIECE: f32 = 6.0;

/// Which face is nearest in each cell of the viewport.
struct FaceBuffer {
    rect: egui::Rect,
    w: usize,
    h: usize,
    depth: Vec<f32>,
    face: Vec<u32>,
}

impl FaceBuffer {
    fn draw(tris: &[([(Pos2, f32); 3], u32)], rect: egui::Rect) -> Self {
        let w = (rect.width() / MARK_CELL).ceil().max(1.0) as usize;
        let h = (rect.height() / MARK_CELL).ceil().max(1.0) as usize;
        let mut buf = FaceBuffer { rect, w, h, depth: vec![f32::INFINITY; w * h], face: vec![u32::MAX; w * h] };
        for ([a, b, c], face) in tris {
            let (lo, hi) = (a.0.min(b.0).min(c.0), a.0.max(b.0).max(c.0));
            let cell = |p: f32, o: f32, n: usize| (((p - o) / MARK_CELL).floor().max(0.0) as usize).min(n.saturating_sub(1));
            let (x0, x1) = (cell(lo.x, rect.left(), w), cell(hi.x, rect.left(), w));
            let (y0, y1) = (cell(lo.y, rect.top(), h), cell(hi.y, rect.top(), h));
            let area = cross(a.0, b.0, c.0);
            if area.abs() < 1e-6 {
                continue;
            }
            for y in y0..=y1 {
                for x in x0..=x1 {
                    let p = Pos2::new(rect.left() + (x as f32 + 0.5) * MARK_CELL, rect.top() + (y as f32 + 0.5) * MARK_CELL);
                    let (u, v, t) = (cross(b.0, c.0, p) / area, cross(c.0, a.0, p) / area, cross(a.0, b.0, p) / area);
                    if u < 0.0 || v < 0.0 || t < 0.0 {
                        continue;
                    }
                    let z = u * a.1 + v * b.1 + t * c.1;
                    let i = y * w + x;
                    if buf.depth.get(i).is_some_and(|&d| z < d) {
                        buf.depth[i] = z;
                        buf.face[i] = *face;
                    }
                }
            }
        }
        buf
    }

    /// The nearest face at `p`, if any covers it.
    fn at(&self, p: Pos2) -> Option<u32> {
        let x = ((p.x - self.rect.left()) / MARK_CELL).floor();
        let y = ((p.y - self.rect.top()) / MARK_CELL).floor();
        if x < 0.0 || y < 0.0 || x as usize >= self.w || y as usize >= self.h {
            return None;
        }
        self.face.get(y as usize * self.w + x as usize).copied().filter(|&f| f != u32::MAX)
    }
}

/// Twice the signed area of a, b, c.
fn cross(a: Pos2, b: Pos2, c: Pos2) -> f32 {
    (b - a).x * (c - a).y - (b - a).y * (c - a).x
}

/// Does a triangle wound counter-clockwise seen from outside face the viewer, given its
/// corners on screen? It does if it still turns counter-clockwise as seen, which in y-down
/// screen coordinates is a negative cross product.
fn faces_viewer(a: Pos2, b: Pos2, c: Pos2) -> bool {
    (b - a).x * (c - a).y - (b - a).y * (c - a).x < 0.0
}

// ---- Wind tunnel ----

#[derive(Default)]
struct FlowJob {
    step: u64,
    /// How long the run took.
    seconds: f64,
    total: u64,
    drag: f64,
    result: Option<Result<(crate::analysis::Part, trigon_flow::FlowResult), String>>,
}

struct WindTunnel {
    /// Index into [`DIRECTIONS`].
    direction: usize,
    speed: f64,
    water: bool,
    /// The tunnel's cell budget (the part gets what of it fits).
    cells: u64,
    job: Option<Arc<Mutex<FlowJob>>>,
    cancel: Arc<AtomicBool>,
    show_result: bool,
    parts: PartsCache,
}

impl Default for WindTunnel {
    fn default() -> Self {
        WindTunnel {
            direction: 0,
            speed: 10.0,
            water: false,
            cells: 1_000_000,
            job: None,
            cancel: Arc::new(AtomicBool::new(false)),
            show_result: true,
            parts: PartsCache::default(),
        }
    }
}

/// Where the flow comes from, as the user thinks of it, and the direction it moves.
const DIRECTIONS: [(&str, [f64; 3]); 6] = [
    ("From front", [0.0, 1.0, 0.0]),
    ("From back", [0.0, -1.0, 0.0]),
    ("From left", [1.0, 0.0, 0.0]),
    ("From right", [-1.0, 0.0, 0.0]),
    ("From above", [0.0, 0.0, -1.0]),
    ("From below", [0.0, 0.0, 1.0]),
];
/// Cell budgets for the whole tunnel (about nine part lengths long and five wide), so a quick
/// run stays quick on an iPad.
const FLOW_DETAIL: [(u64, &str); 3] = [(300_000, "Quick"), (1_000_000, "Normal"), (3_000_000, "Fine")];

impl WindTunnel {
    fn show(&mut self, ctx: &egui::Context, app: &mut SolveApp) {
        let running = self.job.as_ref().and_then(|j| j.lock().ok().map(|j| j.result.is_none())).unwrap_or(false);
        let parts = self.parts.get(&app.session);
        let now = self.parts.merged(&app.session);
        let stale = self.job.as_ref().and_then(|j| {
            let j = j.lock().ok()?;
            let Some(Ok((solved, _))) = &j.result else { return None };
            Some(outdated(solved, now.as_deref()))
        }) == Some(true);
        let mut start = false;
        side_panel(ctx, "Wind Tunnel", "trigon_wind_tunnel", |ui| {
            ui.label(egui::RichText::new("The design in a steady stream").strong());
            ui.label(egui::RichText::new("Flow").small());
            ui.horizontal_wrapped(|ui| {
                for (i, (name, _)) in DIRECTIONS.iter().enumerate() {
                    if chip(ui, self.direction == i, name).clicked() {
                        self.direction = i;
                    }
                }
            });
            ui.horizontal(|ui| {
                ui.add(egui::DragValue::new(&mut self.speed).range(0.01..=300.0).suffix(" m/s").speed(0.1));
                if chip(ui, !self.water, "Air").clicked() {
                    self.water = false;
                }
                if chip(ui, self.water, "Water").clicked() {
                    self.water = true;
                }
            });
            ui.label(egui::RichText::new("Detail").small());
            ui.horizontal_wrapped(|ui| {
                for (n, name) in FLOW_DETAIL {
                    if chip(ui, self.cells == n, name).clicked() {
                        self.cells = n;
                    }
                }
            });
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                if ui.add_enabled(!running, egui::Button::new("Run").min_size(Vec2::new(0.0, 44.0))).clicked() {
                    start = true;
                }
                if running && ui.add(egui::Button::new("Stop").min_size(Vec2::new(0.0, 44.0))).clicked() {
                    self.cancel.store(true, std::sync::atomic::Ordering::Relaxed);
                }
            });
            if let Some(job) = &self.job
                && let Ok(j) = job.lock()
            {
                match &j.result {
                    None => {
                        let f = j.step as f32 / j.total.max(1) as f32;
                        ui.add(egui::ProgressBar::new(f).text(format!("Drag {:.4} N", j.drag)));
                        ctx.request_repaint_after(std::time::Duration::from_millis(250));
                    }
                    Some(Err(e)) => show_error(ui, e),
                    Some(Ok((_, r))) => {
                        if stale {
                            ui.colored_label(ui.visuals().warn_fg_color, OUTDATED);
                        }
                        ui.label(egui::RichText::new(format!("Drag  {:.4} N   (Cd {:.3})", r.drag_n, r.drag_coefficient)).strong());
                        ui.label(format!("Lift  {:.4} N   (Cl {:.3})", r.lift_n, r.lift_coefficient));
                        ui.label(
                            egui::RichText::new(format!(
                                "Re {:.3e}, {} cells, {} steps{}, {}",
                                r.reynolds,
                                r.lattice.cells,
                                r.steps,
                                if r.converged { ", settled" } else { "" },
                                duration(j.seconds)
                            ))
                            .small(),
                        );
                        if r.reynolds > 1e4 {
                            ui.label(
                                egui::RichText::new("At this Reynolds number the result compares designs; absolute drag is approximate.")
                                    .small()
                                    .weak(),
                            );
                        }
                        ui.checkbox(&mut self.show_result, "Show pressure on the part");
                    }
                }
            }
        });
        if start {
            self.start(ctx, &parts, now);
        }
        if !stale {
            self.overlay(ctx, app);
        }
    }

    fn start(&mut self, ctx: &egui::Context, parts: &Result<Vec<crate::analysis::Part>, String>, merged: Option<Arc<crate::analysis::Part>>) {
        let part = match (parts, merged) {
            (Ok(_), Some(m)) => m.as_ref().clone(),
            (Err(e), _) => {
                self.job = Some(Arc::new(Mutex::new(FlowJob { result: Some(Err(e.clone())), ..Default::default() })));
                return;
            }
            (Ok(_), None) => return,
        };
        let dir = DIRECTIONS.get(self.direction).map_or([0.0, 1.0, 0.0], |d| d.1);
        let fluid = if self.water { trigon_flow::Fluid::WATER_20C } else { trigon_flow::Fluid::AIR_20C };
        let mut case = trigon_flow::Case::new(fluid, dir.map(|c| c * self.speed));
        case.resolution = trigon_flow::Resolution::CellBudget(self.cells);
        let job = Arc::new(Mutex::new(FlowJob::default()));
        self.job = Some(job.clone());
        self.cancel = Arc::new(AtomicBool::new(false));
        let cancel = self.cancel.clone();
        let ctx = ctx.clone();
        let spawned = std::thread::Builder::new().name("wind tunnel".into()).spawn(move || {
            let began = std::time::Instant::now();
            let mut progress = |p: &trigon_flow::Progress| {
                if let Ok(mut j) = job.lock() {
                    (j.step, j.total, j.drag) = (p.step, p.total_steps, p.drag_n);
                }
                ctx.request_repaint();
            };
            let result = crate::analysis::flow(&part, &case, &cancel, &mut progress)
                .map_err(|e| if cancel.load(std::sync::atomic::Ordering::Relaxed) { STOPPED.to_string() } else { e });
            if let Ok(mut j) = job.lock() {
                j.seconds = began.elapsed().as_secs_f64();
                j.result = Some(result.map(|r| (part, r)));
            }
            ctx.request_repaint();
        });
        if let Err(e) = spawned {
            self.job = Some(Arc::new(Mutex::new(FlowJob { result: Some(Err(e.to_string())), ..Default::default() })));
        }
    }

    /// Pressure coefficient on the part: suction blue, stagnation red.
    fn overlay(&self, ctx: &egui::Context, app: &SolveApp) {
        if !self.show_result {
            return;
        }
        let Some(job) = &self.job else { return };
        let Ok(j) = job.lock() else { return };
        let Some(Ok((part, r))) = &j.result else { return };
        let values: Vec<Option<f64>> = r.vertex_cp.iter().map(|v| v.map(f64::from)).collect();
        paint_field(ctx, app, part, &values, (-1.0, 1.0), ("Pressure coefficient", "-1".into(), "+1".into()));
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
                        Some(Err(e)) => show_error(ui, e),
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

    /// A panel whose content shrinks (a result replaced by "Model a body to study it") shrinks
    /// with it, instead of keeping the tallest height it ever had.
    #[test]
    fn simulation_picks_faces_and_gives_the_filter_back() {
        let mine = vec!["dimensions".to_owned(), "faces".to_owned()];
        let mut pick_off = mine.clone();
        let mut saved = None;
        pick_faces_only(&mut pick_off, &mut saved, true);
        assert!(!pick_off.iter().any(|x| x == "faces"), "faces stay pickable");
        assert!(NOT_FACES.iter().all(|k| pick_off.iter().any(|x| x == k)), "everything else is off: {pick_off:?}");
        let narrowed = pick_off.clone();
        pick_faces_only(&mut pick_off, &mut saved, true);
        assert_eq!(pick_off, narrowed, "each frame leaves it as it is");
        pick_faces_only(&mut pick_off, &mut saved, false);
        assert_eq!(pick_off, mine, "leaving Simulation gives the user's filter back");
        pick_faces_only(&mut pick_off, &mut saved, false);
        assert_eq!(pick_off, mine);
    }

    /// A marked face behind another face is hidden where that face covers it: the green of a
    /// fixed base plate must not show through the speaker's cylinder standing on it.
    #[test]
    fn marks_hide_behind_nearer_faces() -> Result<(), String> {
        let rect = egui::Rect::from_min_size(Pos2::ZERO, Vec2::new(200.0, 200.0));
        // Face 1: a big square far away (depth 0.9). Face 2: a small square in front (0.1),
        // covering the middle. Both wound to face the viewer (y down).
        let p = |x: f32, y: f32, z: f32| Some((Pos2::new(x, y), z));
        let screen = vec![
            p(20.0, 20.0, 0.9),
            p(20.0, 180.0, 0.9),
            p(180.0, 180.0, 0.9),
            p(180.0, 20.0, 0.9),
            p(80.0, 80.0, 0.1),
            p(80.0, 120.0, 0.1),
            p(120.0, 120.0, 0.1),
            p(120.0, 80.0, 0.1),
        ];
        let triangles = [[0, 1, 2], [0, 2, 3], [4, 5, 6], [4, 6, 7]];
        let tri_face = [1, 1, 2, 2];
        let mesh = marks_mesh(&screen, &triangles, &tri_face, &[(&[1], Color32::GREEN)], rect);
        let covers = |q: Pos2| {
            mesh.indices.chunks(3).any(|t| {
                let v = |i: u32| mesh.vertices.get(i as usize).map_or(Pos2::ZERO, |v| v.pos);
                let (a, b, c) = (v(t[0]), v(t[1]), v(t[2]));
                let s = |p: Pos2, q: Pos2, r: Pos2| (q - p).x * (r - p).y - (q - p).y * (r - p).x;
                let (d1, d2, d3) = (s(a, b, q), s(b, c, q), s(c, a, q));
                !((d1 < 0.0 || d2 < 0.0 || d3 < 0.0) && (d1 > 0.0 || d2 > 0.0 || d3 > 0.0))
            })
        };
        if !covers(Pos2::new(40.0, 40.0)) {
            return Err("the visible part of the far face is not marked".into());
        }
        if covers(Pos2::new(100.0, 100.0)) {
            return Err("the mark shows through the nearer face".into());
        }
        Ok(())
    }

    #[test]
    fn durations_read_at_a_glance() {
        assert_eq!(duration(0.843), "0.84 s");
        assert_eq!(duration(12.34), "12.3 s");
        assert_eq!(duration(125.4), "2 min 05 s");
        assert_eq!(duration(59.97), "60.0 s");
    }

    #[test]
    fn a_side_panel_shrinks_with_its_content() -> Result<(), String> {
        use egui::{Rect, pos2, vec2};
        let ctx = egui::Context::default();
        let height = |rows: usize, t: f64| -> Result<f32, String> {
            let raw =
                egui::RawInput { screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(1376.0, 1032.0))), time: Some(t), ..Default::default() };
            let mut h = None;
            let mut out = ctx.run_ui(raw, |ui| {
                h = side_panel(ui.ctx(), "Panel", "test_panel", |ui| {
                    for i in 0..rows {
                        ui.label(format!("row {i}"));
                    }
                })
                .map(|r| r.response.rect.height());
            });
            out.textures_delta.clear();
            h.ok_or_else(|| "the panel was not shown".to_owned())
        };
        let mut t = 0.0;
        let mut tall = 0.0;
        for _ in 0..4 {
            t += 1.0 / 60.0;
            tall = height(30, t)?;
        }
        let mut short = 0.0;
        for _ in 0..4 {
            t += 1.0 / 60.0;
            short = height(2, t)?;
        }
        if short >= tall / 3.0 {
            return Err(format!("tall {tall}, then short {short}"));
        }
        let mut huge = 0.0;
        for _ in 0..4 {
            t += 1.0 / 60.0;
            huge = height(300, t)?;
        }
        // It stops above the bottom bar and scrolls instead.
        if huge < 1032.0 - 270.0 { Ok(()) } else { Err(format!("300 rows made it {huge} tall")) }
    }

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

    /// Faces kept from before an edit that the part no longer has are refused by name, not
    /// handed to the solver.
    #[test]
    fn faces_the_part_lost_are_refused() -> Result<(), String> {
        let mut s = solidcraft_engine::Session::default();
        s.execute("solid.box", &json!({"length": 40, "width": 10, "height": 10, "body_name": "Beam"})).got()?;
        let part = crate::analysis::part_named(&s, "Beam")?;
        let faces = crate::analysis::faces(&part);
        let end = faces.first().ok_or("a face")?.face;
        let gone = faces.iter().map(|f| f.face).max().ok_or("faces")? + 100;
        let loads = vec![LoadSpec { faces: vec![gone], kind: LoadKind::Pressure(0.1) }];
        let e = build_study(&part, &[end], &loads, "steel", 2000).err().ok_or("a lost load face must be refused")?;
        assert!(e.contains(&format!("Face {gone}")), "{e}");
        let ok = vec![LoadSpec { faces: vec![end], kind: LoadKind::Pressure(0.1) }];
        let e = build_study(&part, &[gone], &ok, "steel", 2000).err().ok_or("a lost fixed face must be refused")?;
        assert!(e.contains(&format!("Face {gone}")), "{e}");
        Ok(())
    }

    /// Parts are extracted once per design revision; an edit both re-extracts them and makes
    /// a result solved on the old shape out of date, while an unchanged design keeps it fresh.
    #[test]
    fn an_edit_makes_a_result_out_of_date() -> Result<(), String> {
        let mut s = solidcraft_engine::Session::default();
        s.execute("solid.box", &json!({"length": 40, "width": 10, "height": 10, "body_name": "Beam"})).got()?;
        let mut cache = PartsCache::default();
        let first = cache.get(&s);
        assert!(Arc::ptr_eq(&first, &cache.get(&s)), "no change, no new extraction");
        let solved = first.as_ref().as_ref().got()?.first().cloned().ok_or("a part")?;
        let merged = cache.merged(&s).ok_or("merged")?;
        assert!(Arc::ptr_eq(&merged, &cache.merged(&s).ok_or("merged")?), "merged once per revision");
        assert!(!outdated(&solved, first.as_ref().as_ref().got()?.iter().find(|p| p.name == "Beam")));
        assert!(!outdated(&merged, cache.merged(&s).as_deref()));

        s.execute("solid.box", &json!({"length": 5, "width": 5, "height": 5, "body_name": "Cube"})).got()?;
        let after = cache.get(&s);
        assert!(!Arc::ptr_eq(&first, &after), "an edit re-extracts");
        // The beam itself is unchanged, so its stress result still holds; the wind tunnel's
        // merged body gained a cube, so its result does not.
        assert!(!outdated(&solved, after.as_ref().as_ref().got()?.iter().find(|p| p.name == "Beam")));
        assert!(outdated(&merged, cache.merged(&s).as_deref()));
        assert!(outdated(&solved, None), "a part that is gone");
        Ok(())
    }

    /// Counts read as words; a triangle turning counter-clockwise as seen faces the viewer,
    /// one turning clockwise (seen from behind) does not.
    #[test]
    fn faces_read_and_face_the_viewer() {
        assert_eq!(faces_text(1), "1 face");
        assert_eq!(faces_text(0), "0 faces");
        assert_eq!(faces_text(3), "3 faces");
        assert_eq!(face_list(&[3]), "face 3");
        assert_eq!(face_list(&[3, 4]), "faces 3, 4");
        // Screen y grows down: right, then down-left turns clockwise as seen.
        let (a, b, c) = (Pos2::new(0.0, 0.0), Pos2::new(10.0, 0.0), Pos2::new(0.0, 10.0));
        assert!(!faces_viewer(a, b, c));
        assert!(faces_viewer(a, c, b));
    }

    /// Trigon's workspaces are in the switcher.
    #[test]
    fn the_workspaces_are_registered() {
        let mut app = SolveApp::new(Default::default(), Default::default());
        register(&mut app);
        let names: Vec<&str> = app.services.host_workspaces.iter().map(|w| w.name.as_str()).collect();
        assert_eq!(names, ["Simulation", "Drawing", "Wind Tunnel"]);
        // Each has a drawing of its own (not SolidCraft's placeholder), once Trigon's icons are
        // installed as the app installs them.
        assert!(solidcraft_ui_egui::icon_svg::install_host_icons(crate::setup::ICONS).is_ok());
        for w in &app.services.host_workspaces {
            assert!(!solidcraft_ui_egui::icon_svg::resolve(&w.icon).placeholder, "{} has no icon", w.name);
        }
        assert!(drawings_dir().ends_with("Documents/Trigon Drawings"));
    }
}
