//! The Looks panel in the Render workspace: Trigon's materials as swatches (one tap puts one on
//! the selection, or on every body when nothing is selected) and the lighting presets. Edits go
//! to the open document's looks, which the renderer and a `.trigon` save share; the picture
//! renders again.

use egui::{Color32, Pos2, Rect, Sense, Vec2};
use solidcraft_engine::Sel;
use solidcraft_ui_egui::SolveApp;
use trigon_render::executor::Looks;
use trigon_studio::material::{self, Material};
use trigon_studio::{Studio, Target};

/// Swatch diameter and the cell around it, points: big enough for a fingertip.
const SWATCH: f32 = 50.0;
const CELL: Vec2 = Vec2::new(66.0, 84.0);
const COLUMNS: usize = 4;

/// What a swatch tap changes: the selected bodies and faces, or every body when nothing is.
pub fn targets(app: &SolveApp) -> Vec<Target> {
    let mut out: Vec<Target> = Vec::new();
    for s in &app.session.selection {
        let t = match s {
            Sel::Body { name } => Target::Body { body: name.clone() },
            Sel::Face { body, index, .. } => match u32::try_from(*index) {
                Ok(face) => Target::Face { body: body.clone(), face },
                Err(_) => continue,
            },
            _ => continue,
        };
        if !out.contains(&t) {
            out.push(t);
        }
    }
    if out.is_empty() {
        out = app.session.world_state().bodies.iter().map(|b| Target::Body { body: b.name.clone() }).collect();
    }
    out
}

/// Put `material` (or, with `None`, the design's own look) on `targets`.
pub fn apply(studio: &mut Studio, targets: &[Target], material: Option<&Material>) {
    match material {
        Some(m) => {
            let id = studio.adopt(m);
            for t in targets {
                studio.assign(t.clone(), &id);
            }
        }
        None => {
            for t in targets {
                studio.unassign(t);
            }
        }
    }
    // Materials no part uses any more aren't kept.
    let used: Vec<String> = studio.assignments.iter().map(|a| a.material.clone()).collect();
    studio.materials.retain(|m| used.contains(&m.id));
}

fn name_of(t: &Target) -> String {
    match t {
        Target::Body { body } => body.clone(),
        Target::Face { body, face } => format!("{body} face {face}"),
    }
}

/// The preview's stand-in for a Trigon material: SolidCraft's preview draws opaque PBR (base
/// colour, metal, roughness, index) and blended colours, so glass is a see-through colour;
/// clearcoat, emission and textures wait for the path tracer.
pub fn preview_look(m: &Material) -> Option<(Option<solidcraft_engine::render::surface::OpaqueSurface>, [u8; 3], f64)> {
    use solidcraft_engine::render::surface::{MIN_ROUGHNESS, OpaqueSurface};
    let [r, g, b] = m.base_color.map(|c| f64::from(c).clamp(0.0, 1.0));
    let surface = OpaqueSurface::new(
        solidcraft_engine::geom::Vec3::new(r, g, b),
        // The preview lights with a few direct lights and no environment, where a pure metal
        // (no diffuse part, a tight highlight) shows nearly black: a metal is drawn as a satin of
        // its colour, so its hue reads. The path tracer keeps the material as it is.
        f64::from(m.metallic).clamp(0.0, 1.0) * 0.15,
        f64::from(m.roughness).clamp(MIN_ROUGHNESS, 1.0).max(0.35 * f64::from(m.metallic)),
        f64::from(m.ior).clamp(1.0, 3.0),
    )
    .ok()?;
    let srgb = |c: f64| (if c <= 0.003_130_8 { c * 12.92 } else { 1.055 * c.powf(1.0 / 2.4) - 0.055 } * 255.0).round().clamp(0.0, 255.0) as u8;
    let opacity = 1.0 - 0.75 * f64::from(m.transmission).clamp(0.0, 1.0);
    // The preview's PBR is opaque only: glass is a see-through colour.
    let surface = (opacity >= 1.0).then_some(surface);
    Some((surface, [srgb(r), srgb(g), srgb(b)], opacity))
}

/// Put the document's looks over the design's in the preview's scene: a body's material on the
/// body, a face's own on the face.
pub fn preview(studio: &Studio, scene: &mut solidcraft_engine::render::ProductScene) {
    for mesh in &mut scene.meshes {
        let body = mesh.name.clone();
        if let Some((surface, color, opacity)) = studio.material_for(&body, u32::MAX).and_then(preview_look) {
            mesh.surface = surface;
            mesh.color = color;
            mesh.opacity = opacity;
            // The body's material covers faces that had the design's own looks.
            mesh.faces.clear();
        }
        for a in &studio.assignments {
            let Target::Face { body: b, face } = &a.target else { continue };
            let Some((surface, color, opacity)) = studio.materials.iter().find(|m| m.id == a.material).filter(|_| *b == body).and_then(preview_look)
            else {
                continue;
            };
            mesh.faces.retain(|f| f.face != *face);
            mesh.faces.push(solidcraft_engine::render::FaceAppearance { face: *face, color, opacity, surface });
        }
    }
}

/// Show the open document's looks in the Render workspace's preview.
pub fn install_preview(app: &mut SolveApp, looks: &Looks) {
    let looks = looks.clone();
    app.services.product_looks = Some(Box::new(move |scene| {
        if let Ok(l) = looks.read()
            && let Some(studio) = l.as_ref()
        {
            preview(studio, scene);
        }
    }));
}

/// The looks changed: the design has unsaved changes and the picture renders again.
fn changed(ctx: &egui::Context, app: &mut SolveApp, status: String) {
    app.session.mark_unsaved();
    ctx.request_repaint();
    solidcraft_ui_egui::render_workspace::invalidate_scene(app);
    app.set_status(status, false);
}

/// Draw the panel when the Render workspace is showing.
pub fn show(ctx: &egui::Context, app: &mut SolveApp, looks: &Looks) {
    if !solidcraft_ui_egui::render_workspace::active(app) {
        return;
    }
    let targets = targets(app);
    let current: Option<String> = looks.read().ok().and_then(|l| {
        let studio = l.as_ref()?;
        let first = targets.first()?;
        let (body, face) = match first {
            Target::Body { body } => (body.as_str(), u32::MAX),
            Target::Face { body, face } => (body.as_str(), *face),
        };
        studio.material_for(body, face).map(|m| m.id.clone())
    });
    let lighting =
        looks.read().ok().and_then(|l| l.as_ref().and_then(|s| s.scene().map(|s| s.lighting.preset.clone()))).unwrap_or_else(|| "studio".into());
    let library = material::library();
    let mut picked: Option<Option<Material>> = None;
    let mut light: Option<&'static str> = None;

    egui::Window::new("Looks")
        .id(egui::Id::new("trigon_looks"))
        .anchor(egui::Align2::LEFT_BOTTOM, egui::vec2(16.0, -84.0))
        .resizable(false)
        .collapsible(true)
        .default_width(CELL.x * COLUMNS as f32)
        // Between the ribbon and the bottom bar; it scrolls when it is taller.
        .max_height((ctx.content_rect().height() - 300.0).max(200.0))
        .vscroll(true)
        .show(ctx, |ui| {
            let on = match targets.len() {
                0 => "No bodies yet".to_string(),
                1 => format!("On {}", name_of(&targets[0])),
                n if app.session.selection.is_empty() => format!("On every body ({n})"),
                n => format!("On {n} selected"),
            };
            ui.label(egui::RichText::new(on).small());
            ui.add_space(4.0);
            let cells = std::iter::once(None).chain(library.iter().map(Some));
            let mut col = 0;
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = Vec2::ZERO;
                ui.set_max_width(CELL.x * COLUMNS as f32);
                for m in cells {
                    let selected = match m {
                        Some(m) => current.as_deref() == Some(m.id.as_str()),
                        None => current.is_none(),
                    };
                    if swatch_cell(ui, m, selected).clicked() {
                        picked = Some(m.cloned());
                    }
                    col += 1;
                    if col % COLUMNS == 0 {
                        ui.end_row();
                    }
                }
            });
            ui.add_space(8.0);
            ui.label(egui::RichText::new("Lighting").small());
            ui.horizontal_wrapped(|ui| {
                for preset in trigon_render::env::Environment::PRESETS {
                    let label = egui::RichText::new(title(preset));
                    let chip = egui::Button::selectable(lighting == preset, label).min_size(Vec2::new(0.0, 36.0));
                    if ui.add(chip).clicked() {
                        light = Some(preset);
                    }
                }
            });
            ui.add_space(8.0);
            clip_section(ui, app, looks);
        });

    if let Some(m) = picked
        && !targets.is_empty()
        && crate::document::edit(looks, |s| apply(s, &targets, m.as_ref())).is_some()
    {
        let what = m.as_ref().map_or("The design's own look".to_string(), |m| m.name.clone());
        let on = if targets.len() == 1 { name_of(&targets[0]) } else { format!("{} parts", targets.len()) };
        changed(ctx, app, format!("{what} on {on}"));
    }
    if let Some(preset) = light
        && crate::document::edit(looks, |s| s.scene_mut().lighting.preset = preset.to_string()).is_some()
    {
        changed(ctx, app, format!("{} lighting", title(preset)));
    }
}

/// A clip being rendered in the background: frames done of all, then where it went or why not.
#[derive(Default)]
struct ClipJob {
    done: u32,
    total: u32,
    finished: Option<Result<std::path::PathBuf, String>>,
}

type ClipSlot = std::sync::Arc<std::sync::Mutex<ClipJob>>;

/// Where finished clips go: the app's Documents (Files › On My iPad › Trigon) in a Clips folder.
fn clips_dir() -> std::path::PathBuf {
    let home = std::env::var_os("HOME").map(std::path::PathBuf::from).unwrap_or_else(std::env::temp_dir);
    home.join("Documents").join("Trigon Clips")
}

/// A file name from the design's name: letters, digits, spaces, dashes and underscores.
fn file_stem(name: &str) -> String {
    let s: String = name.chars().map(|c| if c.is_alphanumeric() || matches!(c, ' ' | '-' | '_') { c } else { '_' }).collect();
    let s = s.trim().to_string();
    if s.is_empty() { "Design".into() } else { s }
}

/// The Clip section: a turntable, or parts moving out to an exploded view and back, rendered
/// with the path tracer in the background and saved as an animated PNG.
fn clip_section(ui: &mut egui::Ui, app: &mut SolveApp, looks: &Looks) {
    let id = egui::Id::new("trigon_clip");
    let views: Vec<String> = app.session.doc.assembly.exploded.iter().map(|v| v.name.clone()).collect();
    let mut explode: Option<String> = ui.data(|d| d.get_temp(id.with("explode"))).unwrap_or(None);
    if explode.as_ref().is_some_and(|v| !views.contains(v)) {
        explode = None;
    }
    let slot: Option<ClipSlot> = ui.data(|d| d.get_temp(id.with("job")));
    ui.label(egui::RichText::new("Clip").small());
    ui.horizontal_wrapped(|ui| {
        if ui.add(egui::Button::selectable(explode.is_none(), "Turntable").min_size(Vec2::new(0.0, 36.0))).clicked() {
            explode = None;
        }
        for v in &views {
            if ui.add(egui::Button::selectable(explode.as_ref() == Some(v), format!("Explode: {v}")).min_size(Vec2::new(0.0, 36.0))).clicked() {
                explode = Some(v.clone());
            }
        }
    });
    ui.data_mut(|d| d.insert_temp(id.with("explode"), explode.clone()));
    let running = slot.as_ref().and_then(|s| s.lock().ok().map(|j| j.finished.is_none())).unwrap_or(false);
    if let Some(slot) = &slot
        && let Ok(job) = slot.lock()
    {
        match &job.finished {
            None => {
                ui.add(egui::ProgressBar::new(job.done as f32 / job.total.max(1) as f32).text(format!("Frame {} of {}", job.done, job.total)));
                ui.ctx().request_repaint_after(std::time::Duration::from_millis(250));
            }
            Some(Ok(path)) => {
                ui.label(egui::RichText::new(format!("Saved {}", path.file_name().map(|n| n.to_string_lossy()).unwrap_or_default())).small());
            }
            Some(Err(e)) => {
                ui.colored_label(ui.visuals().error_fg_color, egui::RichText::new(e).small());
            }
        }
    }
    let start = ui.add_enabled(!running, egui::Button::new("Render clip").min_size(Vec2::new(0.0, 40.0)));
    if start.clicked() {
        let animation = trigon_studio::Animation {
            explode: explode.clone(),
            turn_degrees: if explode.is_some() { 60.0 } else { 360.0 },
            ..trigon_studio::Animation::turntable()
        };
        let mut session = app.session.scratch();
        session.camera = Some(app.cam);
        let studio = looks.read().ok().and_then(|l| l.clone());
        let job: ClipSlot = std::sync::Arc::new(std::sync::Mutex::new(ClipJob { total: animation.frames, ..Default::default() }));
        ui.data_mut(|d| d.insert_temp(id.with("job"), job.clone()));
        let name = format!("{} {}", file_stem(&app.session.doc.name), if explode.is_some() { "exploded" } else { "turntable" });
        let ctx = ui.ctx().clone();
        let spawned = std::thread::Builder::new().name("clip".into()).spawn(move || {
            let dir = clips_dir();
            let frames_dir = dir.join(format!(".{name} frames"));
            let progress = |done, _total| {
                if let Ok(mut j) = job.lock() {
                    j.done = done;
                }
                ctx.request_repaint();
            };
            let result = crate::animate::render(&mut session, studio, &animation, &crate::animate::Options::default(), &frames_dir, progress)
                .and_then(|frames| {
                    let out = dir.join(format!("{name}.png"));
                    crate::animate::write_apng(&frames, animation.fps, &out)?;
                    let _ = std::fs::remove_dir_all(&frames_dir);
                    Ok(out)
                });
            if let Ok(mut j) = job.lock() {
                j.finished = Some(result);
            }
            ctx.request_repaint();
        });
        if let Err(e) = spawned {
            app.set_status(format!("Clip: {e}"), true);
        }
    }
}

fn title(preset: &str) -> String {
    let mut c = preset.chars();
    c.next().map(|f| f.to_uppercase().chain(c).collect()).unwrap_or_default()
}

/// One swatch with its name under it; `None` is the design's own look.
fn swatch_cell(ui: &mut egui::Ui, m: Option<&Material>, selected: bool) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(CELL, Sense::click());
    let centre = Pos2::new(rect.center().x, rect.top() + 6.0 + SWATCH / 2.0);
    let painter = ui.painter_at(rect);
    let visuals = ui.visuals();
    if selected {
        painter.circle_stroke(centre, SWATCH / 2.0 + 4.0, egui::Stroke::new(2.5, visuals.selection.bg_fill));
    } else if resp.hovered() {
        painter.circle_stroke(centre, SWATCH / 2.0 + 3.0, egui::Stroke::new(1.0, visuals.widgets.hovered.bg_stroke.color));
    }
    match m {
        Some(m) => painter.add(egui::Shape::mesh(sphere(centre, SWATCH / 2.0, m))),
        None => {
            painter.circle_stroke(centre, SWATCH / 2.0 - 1.0, egui::Stroke::new(1.5, visuals.weak_text_color()));
            painter
                .line_segment([centre + Vec2::new(-12.0, 12.0), centre + Vec2::new(12.0, -12.0)], egui::Stroke::new(1.5, visuals.weak_text_color()))
        }
    };
    let name = m.map_or("Design", |m| m.name.as_str());
    let text_rect = Rect::from_min_max(Pos2::new(rect.left() + 2.0, centre.y + SWATCH / 2.0 + 4.0), rect.max);
    let galley = ui.painter().layout(name.replace(", ", "\n"), egui::FontId::proportional(10.0), visuals.text_color(), text_rect.width());
    painter.galley(Pos2::new(rect.center().x - galley.size().x / 2.0, text_rect.top()), galley, visuals.text_color());
    resp.on_hover_text(name)
}

/// A small lit sphere of the material: a diffuse and a glossy highlight from a key light, the
/// sky in metals and at grazing angles, glass mostly see-through.
fn sphere(centre: Pos2, r: f32, m: &Material) -> egui::Mesh {
    const RINGS: usize = 8;
    const SEGMENTS: usize = 36;
    let light = normalize([-0.45, -0.6, 0.66]);
    let half = normalize([light[0], light[1], light[2] + 1.0]);
    let alpha = (m.roughness.max(0.04)).powi(2);
    let shininess = (2.0 / (alpha * alpha) - 2.0).clamp(2.0, 4000.0);
    let f0 = {
        let d = ((m.ior - 1.0) / (m.ior + 1.0)).powi(2);
        [0, 1, 2].map(|i| d + (m.base_color[i] - d) * m.metallic)
    };
    let shade = |x: f32, y: f32| -> Color32 {
        let z = (1.0 - x * x - y * y).max(0.0).sqrt();
        let n = [x, y, z];
        let nl = dot(n, light).max(0.0);
        let nh = dot(n, half).max(0.0);
        let fres = (1.0 - z).powi(5);
        let spec = nh.powf(shininess) * (shininess + 8.0) / 64.0;
        let coat = m.clearcoat * (nh.powf(1500.0) * 4.0 + 0.04 + 0.5 * fres);
        let sky = 0.55 + 0.35 * (-y);
        let c = [0, 1, 2].map(|i| {
            let f = f0[i] + (1.0 - f0[i]) * fres;
            let diffuse = m.base_color[i] * (1.0 - m.metallic) * (1.0 - m.transmission) * (0.18 + 0.82 * nl);
            let glass = m.transmission * (0.55 * m.base_color[i] + 0.25 * sky);
            let reflect = f * (sky * if m.metallic > 0.5 { 0.9 } else { 0.25 } + spec * nl.max(0.05));
            (diffuse + glass + reflect + coat + m.emission[i]).clamp(0.0, 1.0)
        });
        Color32::from(egui::Rgba::from_rgb(c[0], c[1], c[2]))
    };
    let mut mesh = egui::Mesh::default();
    mesh.colored_vertex(centre, shade(0.0, 0.0));
    for ring in 1..=RINGS {
        let t = ring as f32 / RINGS as f32;
        for s in 0..SEGMENTS {
            let a = s as f32 / SEGMENTS as f32 * std::f32::consts::TAU;
            let (x, y) = (t * a.cos(), t * a.sin());
            mesh.colored_vertex(centre + Vec2::new(x, y) * r, shade(x, y));
        }
    }
    let at = |ring: usize, s: usize| -> u32 { if ring == 0 { 0 } else { (1 + (ring - 1) * SEGMENTS + s % SEGMENTS) as u32 } };
    for s in 0..SEGMENTS {
        mesh.add_triangle(0, at(1, s), at(1, s + 1));
    }
    for ring in 1..RINGS {
        for s in 0..SEGMENTS {
            mesh.add_triangle(at(ring, s), at(ring + 1, s), at(ring + 1, s + 1));
            mesh.add_triangle(at(ring, s), at(ring + 1, s + 1), at(ring, s + 1));
        }
    }
    mesh
}

fn dot(a: [f32; 3], b: [f32; 3]) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn normalize(v: [f32; 3]) -> [f32; 3] {
    let l = dot(v, v).sqrt().max(1e-6);
    v.map(|c| c / l)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A swatch tap on parts puts the library material on each, once in the document; the
    /// design's own look takes them back and drops materials nothing uses.
    #[test]
    fn applying_and_clearing_materials() {
        let lib = material::library();
        let gold = lib.iter().find(|m| m.id == "gold");
        let a = Target::Body { body: "A".into() };
        let f = Target::Face { body: "B".into(), face: 2 };
        let mut s = Studio::default();
        apply(&mut s, &[a.clone(), f.clone()], gold);
        assert_eq!(s.materials.len(), 1);
        assert_eq!(s.material_for("A", 0).map(|m| m.id.as_str()), Some("gold"));
        assert_eq!(s.material_for("B", 2).map(|m| m.id.as_str()), Some("gold"));
        assert_eq!(s.material_for("B", 1), None);
        apply(&mut s, &[a], None);
        assert_eq!(s.material_for("A", 0), None);
        assert_eq!(s.materials.len(), 1, "the face still uses gold");
        apply(&mut s, &[f], None);
        assert!(s.materials.is_empty() && s.assignments.is_empty());
        assert_eq!(s.check(), Ok(()));
    }

    /// The preview shows a body's material and a face's own over it; other bodies keep the
    /// design's look; glass is see-through.
    #[test]
    fn the_preview_shows_the_looks() {
        use solidcraft_engine::render::{ProductMesh, ProductScene};
        let lib = material::library();
        let get = |id: &str| lib.iter().find(|m| m.id == id);
        let mut s = Studio::default();
        apply(&mut s, &[Target::Body { body: "A".into() }], get("gold"));
        apply(&mut s, &[Target::Face { body: "A".into(), face: 1 }], get("glass-clear"));
        let mesh = |name: &str| ProductMesh {
            name: name.into(),
            mesh: Default::default(),
            color: [9, 9, 9],
            opacity: 1.0,
            surface: None,
            faces: Vec::new(),
        };
        let mut scene = ProductScene { meshes: vec![mesh("A"), mesh("B")], bounds: solidcraft_engine::geom::Aabb3::EMPTY };
        preview(&s, &mut scene);
        let a = &scene.meshes[0];
        assert_eq!(a.surface.map(|x| x.metallic()), Some(0.15), "a metal is a satin of its colour in the preview");
        assert!(a.color[0] > a.color[2], "gold is warm: {:?}", a.color);
        assert_eq!(a.faces.len(), 1);
        assert_eq!(a.faces[0].face, 1);
        assert!(a.faces[0].opacity < 0.5 && a.faces[0].surface.is_none(), "glass is see-through, not opaque PBR");
        let b = &scene.meshes[1];
        assert!(b.surface.is_none() && b.color == [9, 9, 9], "B keeps the design's look");
    }

    /// Clip files are named from the design, safely.
    #[test]
    fn clip_names_are_safe_file_names() {
        assert_eq!(file_stem("Speaker v2"), "Speaker v2");
        assert_eq!(file_stem("a/b:c"), "a_b_c");
        assert_eq!(file_stem("  "), "Design");
        assert!(clips_dir().ends_with("Documents/Trigon Clips"));
    }

    /// Every library material draws a sphere with finite, lit colours (nothing all black).
    #[test]
    fn swatches_are_lit_spheres() {
        for m in material::library() {
            let mesh = sphere(Pos2::new(50.0, 50.0), 25.0, &m);
            assert!(mesh.is_valid(), "{}", m.id);
            let brightest = mesh.vertices.iter().map(|v| v.color.r().max(v.color.g()).max(v.color.b())).max().unwrap_or(0);
            assert!(brightest > 60, "{} is lit ({brightest})", m.id);
        }
    }
}
