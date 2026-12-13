//! Rendering an animation ([`trigon_studio::Animation`]): each frame is the design posed for
//! that moment — the camera turned about the model, the parts part of the way to an exploded
//! view — rendered by the same host and path tracer as a still, with the document's looks. The
//! frames are numbered PNGs; [`write_apng`] joins them into one animated PNG that plays anywhere
//! a PNG shows.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use serde_json::json;
use solidcraft_engine::Session;
use solidcraft_engine::doc::render_settings::RenderSetup;
use solidcraft_engine::geom::{Aabb3, Mesh, Vec3};
use solidcraft_engine::render::job::{ImageRequest, JobId, Phase};
use solidcraft_engine::render::{Camera, ProductScene, RenderMode};
use trigon_studio::Animation;

/// How each frame is rendered.
#[derive(Clone, Debug)]
pub struct Options {
    pub width: u32,
    pub height: u32,
    /// Path-traced samples a pixel (`None`: the tracer's default).
    pub samples: Option<u32>,
    /// Preview frames with the CPU renderer instead (fast, for checking motion).
    pub preview: bool,
    /// The longest one frame may take.
    pub timeout: Duration,
}

impl Default for Options {
    fn default() -> Self {
        Options { width: 960, height: 720, samples: Some(64), preview: false, timeout: Duration::from_secs(600) }
    }
}

/// How far each part moves to reach the exploded view: the shift of its bounds' centre, by
/// part name (a part missing from either scene stays put).
pub fn explode_offsets(assembled: &ProductScene, exploded: &ProductScene) -> Vec<Vec3> {
    assembled
        .meshes
        .iter()
        .map(|a| exploded.meshes.iter().find(|e| e.name == a.name).map_or(Vec3::ZERO, |e| e.mesh.bounds().center() - a.mesh.bounds().center()))
        .collect()
}

fn moved(mesh: &Mesh, by: Vec3) -> Mesh {
    let mut m = mesh.clone();
    for p in &mut m.positions {
        *p += by;
    }
    for edge in &mut m.edges {
        for p in edge {
            *p += by;
        }
    }
    m
}

/// The assembled scene with each part moved `explode` (0..=1) of the way to the exploded view.
pub fn posed(assembled: &ProductScene, offsets: &[Vec3], explode: f64) -> ProductScene {
    let mut scene = assembled.clone();
    if explode == 0.0 {
        return scene;
    }
    let mut bounds = Aabb3::EMPTY;
    for (mesh, offset) in scene.meshes.iter_mut().zip(offsets) {
        if *offset != Vec3::ZERO {
            mesh.mesh = Arc::new(moved(&mesh.mesh, *offset * explode));
        }
        bounds = bounds.union(&mesh.mesh.bounds());
    }
    scene.bounds = bounds;
    scene
}

/// The camera of `frame`: the start camera turned `turn` radians about the model.
pub fn turned(start: Camera, turn: f64) -> Camera {
    Camera { yaw: start.yaw + turn, ..start }
}

/// Render `animation` of the design in `session` into `out_dir` as `frame_0001.png`…, with the
/// document's looks (`studio`). The exploded view, if the clip names one, is looked up in the
/// design. Returns the frame files in order. `progress(done, total)` after each frame.
pub fn render(
    session: &mut Session,
    studio: Option<trigon_studio::Studio>,
    animation: &Animation,
    options: &Options,
    out_dir: &Path,
    mut progress: impl FnMut(u32, u32),
) -> Result<Vec<PathBuf>, String> {
    animation.check().map_err(|e| e.to_string())?;
    session.execute("render.scene", &json!({})).map_err(|e| e.to_string())?;
    let assembled = solidcraft_engine::product_scene::extract(session).map_err(|e| e.to_string())?;
    if assembled.meshes.is_empty() {
        return Err("the design has no visible bodies to animate".into());
    }
    let offsets = match &animation.explode {
        Some(view) => {
            session.execute("explode.show", &json!({ "view": view })).map_err(|e| format!("exploded view `{view}`: {e}"))?;
            let exploded = solidcraft_engine::product_scene::extract(session).map_err(|e| e.to_string());
            // Back to the assembled placement whatever happened.
            let _ = session.execute("explode.show", &json!({}));
            explode_offsets(&assembled, &exploded?)
        }
        None => vec![Vec3::ZERO; assembled.meshes.len()],
    };
    // One camera for the whole clip, framing the parts at their furthest out.
    let start = match crate::batch::saved_camera(session, studio.as_ref()) {
        Some(c) => c,
        None => {
            let mut c = RenderSetup::default().camera;
            c.fit(&posed(&assembled, &offsets, 1.0).bounds.union(&assembled.bounds));
            c
        }
    };
    let looks: trigon_render::executor::Looks = Arc::new(std::sync::RwLock::new(studio));
    let host = crate::setup::render_host_with(looks)?;
    std::fs::create_dir_all(out_dir).map_err(|e| format!("{}: {e}", out_dir.display()))?;
    let mut files = Vec::with_capacity(animation.frames as usize);
    for frame in 0..animation.frames {
        let pose = animation.pose(frame);
        let request = ImageRequest {
            camera: turned(start, pose.turn),
            width: options.width,
            height: options.height,
            mode: if options.preview { RenderMode::Preview } else { RenderMode::Final },
            samples: if options.preview { None } else { options.samples },
            ..Default::default()
        };
        let id = JobId { session: 7, serial: u64::from(frame) + 1, generation: 1 };
        let job = host.submit(id, 1, posed(&assembled, &offsets, pose.explode), request).map_err(|e| e.to_string())?;
        let status = job.wait_timeout(options.timeout).map_err(|e| e.to_string())?;
        if status.progress.phase != Phase::Completed {
            return Err(status.error.map_or_else(|| format!("frame {} was cancelled", frame + 1), |e| format!("frame {}: {e}", frame + 1)));
        }
        let png = job.frame().map_err(|e| e.to_string())?.ok_or_else(|| format!("frame {} has no image", frame + 1))?;
        let path = out_dir.join(format!("frame_{:04}.png", frame + 1));
        std::fs::write(&path, png.png()).map_err(|e| format!("{}: {e}", path.display()))?;
        files.push(path);
        progress(frame + 1, animation.frames);
    }
    Ok(files)
}

/// Join PNG frames (all the same size) into one animated PNG playing at `fps`, looping.
pub fn write_apng(frames: &[PathBuf], fps: u32, out: &Path) -> Result<(), String> {
    let first = frames.first().ok_or("no frames to join")?;
    let decode = |p: &PathBuf| -> Result<image::RgbaImage, String> {
        let bytes = std::fs::read(p).map_err(|e| format!("{}: {e}", p.display()))?;
        Ok(image::load_from_memory(&bytes).map_err(|e| format!("{}: {e}", p.display()))?.to_rgba8())
    };
    let size = decode(first)?.dimensions();
    let count = u32::try_from(frames.len()).map_err(|_| "too many frames")?;
    let file = std::fs::File::create(out).map_err(|e| format!("{}: {e}", out.display()))?;
    let mut encoder = png::Encoder::new(std::io::BufWriter::new(file), size.0, size.1);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    encoder.set_animated(count, 0).map_err(|e| e.to_string())?;
    let delay = u16::try_from(fps.clamp(1, 120)).map_err(|e| e.to_string())?;
    encoder.set_frame_delay(1, delay).map_err(|e| e.to_string())?;
    let mut writer = encoder.write_header().map_err(|e| e.to_string())?;
    for path in frames {
        let img = decode(path)?;
        if img.dimensions() != size {
            return Err(format!("{} is not the size of the first frame", path.display()));
        }
        writer.write_image_data(img.as_raw()).map_err(|e| e.to_string())?;
    }
    writer.finish().map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use solidcraft_engine::render::ProductMesh;

    trait Got<T> {
        fn got(self) -> Result<T, String>;
    }
    impl<T, E: std::fmt::Display> Got<T> for Result<T, E> {
        fn got(self) -> Result<T, String> {
            self.map_err(|e| e.to_string())
        }
    }

    fn cube(at: Vec3) -> Mesh {
        let mut m = Mesh::default();
        for z in [0.0, 1.0] {
            for y in [0.0, 1.0] {
                for x in [0.0, 1.0] {
                    m.positions.push(at + Vec3::new(x, y, z));
                    m.normals.push(Vec3::Z);
                }
            }
        }
        m.triangles = vec![[0, 1, 3], [0, 3, 2], [4, 6, 7], [4, 7, 5]];
        m.tri_face = vec![0, 0, 1, 1];
        m.edges = vec![vec![at, at + Vec3::X]];
        m
    }

    fn scene(parts: &[(&str, Vec3)]) -> ProductScene {
        let meshes: Vec<ProductMesh> = parts
            .iter()
            .map(|(name, at)| ProductMesh {
                name: (*name).into(),
                mesh: Arc::new(cube(*at)),
                color: [200; 3],
                opacity: 1.0,
                surface: None,
                faces: Vec::new(),
            })
            .collect();
        let bounds = meshes.iter().fold(Aabb3::EMPTY, |b, m| b.union(&m.mesh.bounds()));
        ProductScene { meshes, bounds }
    }

    /// Parts move along the line to their exploded places, by name, edges with them; a part
    /// the exploded view doesn't have stays put.
    #[test]
    fn parts_move_part_of_the_way_to_the_exploded_view() {
        let assembled = scene(&[("Lid", Vec3::new(0.0, 0.0, 1.0)), ("Base", Vec3::ZERO), ("Pin", Vec3::X)]);
        let exploded = scene(&[("Base", Vec3::ZERO), ("Lid", Vec3::new(0.0, 0.0, 11.0))]);
        let offsets = explode_offsets(&assembled, &exploded);
        assert_eq!(offsets, vec![Vec3::new(0.0, 0.0, 10.0), Vec3::ZERO, Vec3::ZERO]);
        let half = posed(&assembled, &offsets, 0.5);
        let lid = &half.meshes[0].mesh;
        assert!((lid.bounds().center().z - 6.5).abs() < 1e-12, "half way up");
        assert!((lid.edges[0][0].z - 6.0).abs() < 1e-12, "edges move with the faces");
        assert_eq!(half.meshes[1].mesh.positions, assembled.meshes[1].mesh.positions);
        assert!((half.bounds.max.z - 7.0).abs() < 1e-12, "the scene's bounds follow");
        assert!(Arc::ptr_eq(&posed(&assembled, &offsets, 0.0).meshes[0].mesh, &assembled.meshes[0].mesh), "assembled: nothing copied");
    }

    #[test]
    fn the_camera_turns_about_the_model() {
        let start = Camera { yaw: 0.3, distance: 50.0, ..Default::default() };
        let c = turned(start, std::f64::consts::FRAC_PI_2);
        assert!((c.yaw - (0.3 + std::f64::consts::FRAC_PI_2)).abs() < 1e-12);
        assert_eq!((c.target, c.distance, c.pitch), (start.target, start.distance, start.pitch));
    }

    /// Frames join into an animated PNG with one frame each, looping at the clip's rate.
    #[test]
    fn frames_join_into_an_animated_png() -> Result<(), String> {
        let dir = std::env::temp_dir().join(format!("trigon-apng-{}", std::process::id()));
        std::fs::create_dir_all(&dir).got()?;
        let mut frames = Vec::new();
        for i in 0..3u8 {
            let path = dir.join(format!("f{i}.png"));
            image::RgbaImage::from_pixel(4, 2, image::Rgba([i * 80, 0, 0, 255])).save(&path).got()?;
            frames.push(path);
        }
        let out = dir.join("clip.png");
        write_apng(&frames, 24, &out)?;
        let decoder = png::Decoder::new(std::io::BufReader::new(std::fs::File::open(&out).got()?));
        let reader = decoder.read_info().got()?;
        let control = reader.info().animation_control.ok_or("not animated")?;
        assert_eq!((control.num_frames, control.num_plays), (3, 0), "three frames, looping");
        let odd = dir.join("odd.png");
        image::RgbaImage::new(2, 2).save(&odd).got()?;
        assert!(write_apng(&[frames[0].clone(), odd], 24, &dir.join("bad.png")).is_err(), "frames must match in size");
        assert!(write_apng(&[], 24, &dir.join("none.png")).is_err());
        let _ = std::fs::remove_dir_all(&dir);
        Ok(())
    }
}
