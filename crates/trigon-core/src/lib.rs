//! Trigon's engine for the native app (SwiftUI on iPadOS and macOS): one design open, commands
//! run on it, and the scene as flat arrays a Metal viewport copies into its buffers. The app
//! keeps its own UI, camera, navigation and picking; this crate is everything below them. The C
//! API is in [`ffi`]; the Swift side wraps it in an actor, off the main thread.

use serde_json::{Value, json};
use solidcraft_engine::Session;

pub mod ffi;

/// The open design and its looks.
#[derive(Default)]
pub struct Core {
    session: Session,
    studio: Option<trigon_studio::Studio>,
    path: Option<String>,
}

/// One body of the scene, in world millimetres: a triangle mesh with the B-rep face of each
/// triangle, and the B-rep edges as line segments with the edge of each segment.
#[derive(Clone, Debug, Default)]
pub struct SceneBody {
    pub name: String,
    /// x, y, z per vertex.
    pub positions: Vec<f32>,
    /// x, y, z per vertex (unit).
    pub normals: Vec<f32>,
    /// Three per triangle, counter-clockwise seen from outside.
    pub indices: Vec<u32>,
    /// The B-rep face index of each triangle.
    pub tri_face: Vec<u32>,
    /// Two points (six floats) per segment.
    pub edge_points: Vec<f32>,
    /// The B-rep edge index of each segment.
    pub edge_ids: Vec<u32>,
    /// Display colour, linear RGB.
    pub color: [f32; 3],
}

/// The design as it is drawn now.
#[derive(Clone, Debug, Default)]
pub struct Scene {
    /// Changes whenever the design does.
    pub revision: u64,
    pub bodies: Vec<SceneBody>,
    /// The scene's box; empty (min > max) with no bodies.
    pub min: [f32; 3],
    pub max: [f32; 3],
}

impl Core {
    /// Opens a design (`.solidcraft`), a Trigon document (`.trigon`) or anything the engine
    /// imports (STEP, meshes), with the model the file keeps when it is still the design's.
    pub fn open(&mut self, path: &str) -> Result<Value, String> {
        let bytes = solidcraft_engine::io::vfs::read(path, solidcraft_engine::io::MAX_DESIGN_BYTES).map_err(|e| format!("{path}: {e}"))?;
        let (session, studio) = if trigon_studio::Document::is_trigon(&bytes) {
            let doc = trigon_studio::Document::from_bytes(&bytes).map_err(|e| format!("{path}: {e}"))?;
            (opened(doc.design)?, Some(doc.studio))
        } else if solidcraft_engine::io::is_design_container(&bytes) {
            (opened(bytes)?, None)
        } else {
            let mut s = Session::default();
            s.execute("doc.open", &json!({ "path": path })).map_err(|e| format!("{path}: {e}"))?;
            (s, None)
        };
        self.session = session;
        self.session.path = Some(path.to_owned());
        self.studio = studio;
        self.path = Some(path.to_owned());
        Ok(json!({ "path": path, "features": self.session.doc.features.len(), "bodies": self.session.world_state().bodies.len() }))
    }

    /// Saves to `path`: a Trigon document (with its looks) for `.trigon`, else a design.
    pub fn save(&mut self, path: &str) -> Result<Value, String> {
        if path.ends_with(".trigon") {
            let design = solidcraft_engine::io::write_design(&self.session.doc);
            let doc = trigon_studio::Document { design, studio: self.studio.clone().unwrap_or_default() };
            let bytes = doc.to_bytes().map_err(|e| e.to_string())?;
            std::fs::write(path, bytes).map_err(|e| format!("{path}: {e}"))?;
        } else {
            self.session.execute("file.save_as", &json!({ "path": path })).map_err(|e| e.to_string())?;
        }
        self.path = Some(path.to_owned());
        Ok(json!({ "path": path }))
    }

    /// Runs one engine command with JSON parameters, as the toolbar, scripts and agents do.
    pub fn execute(&mut self, command: &str, params: &Value) -> Result<Value, String> {
        self.session.execute(command, params).map_err(|e| e.to_string())
    }

    /// Changes whenever the design does (render-only changes too).
    pub fn revision(&self) -> u64 {
        self.session.revision
    }

    /// The visible bodies as flat arrays for the GPU.
    pub fn scene(&self) -> Scene {
        let world = self.session.world_state();
        let mut scene = Scene { revision: self.revision(), bodies: Vec::new(), min: [f32::INFINITY; 3], max: [f32::NEG_INFINITY; 3] };
        for body in world.bodies.iter().filter(|b| self.session.body_visible(&b.name)) {
            let mesh = body.mesh();
            let mut out = SceneBody { name: body.name.clone(), color: [0.69, 0.73, 0.78], ..Default::default() };
            out.positions.reserve(mesh.positions.len() * 3);
            for p in &mesh.positions {
                let p = [p.x as f32, p.y as f32, p.z as f32];
                for ((lo, hi), v) in scene.min.iter_mut().zip(scene.max.iter_mut()).zip(p) {
                    *lo = lo.min(v);
                    *hi = hi.max(v);
                }
                out.positions.extend(p);
            }
            out.normals.extend(mesh.normals.iter().flat_map(|n| [n.x as f32, n.y as f32, n.z as f32]));
            out.indices.extend(mesh.triangles.iter().flatten());
            out.tri_face.extend(&mesh.tri_face);
            for (id, line) in mesh.edges.iter().enumerate() {
                // Seams join pieces of one smooth surface, and tangent joins (a fillet meeting
                // its faces) are no crease: neither is drawn, as a CAD view draws only creases.
                let sharp = mesh.sharp_edges.get(id).copied().unwrap_or(false);
                if mesh.seams.get(id).copied().unwrap_or(false) || (mesh.smooth_edges.get(id).copied().unwrap_or(false) && !sharp) {
                    continue;
                }
                for w in line.windows(2) {
                    if let [a, b] = w {
                        out.edge_points.extend([a.x as f32, a.y as f32, a.z as f32, b.x as f32, b.y as f32, b.z as f32]);
                        out.edge_ids.push(u32::try_from(id).unwrap_or(u32::MAX));
                    }
                }
            }
            if let Some(c) = self.session.doc.body_color(body) {
                out.color = c;
            }
            scene.bodies.push(out);
        }
        scene
    }
}

/// A design file's session, with the model the file keeps when it is still the design's.
fn opened(bytes: Vec<u8>) -> Result<Session, String> {
    let (doc, saved) =
        solidcraft_engine::io::read_design_bytes(bytes, None::<fn(solidcraft_engine::io::DesignPreview)>).map_err(|e| e.to_string())?;
    Ok(Session::opened(doc, saved.as_ref()))
}

#[cfg(test)]
mod tests {
    use super::*;

    trait Got<T> {
        fn got(self) -> Result<T, String>;
    }
    impl<T, E: std::fmt::Display> Got<T> for Result<T, E> {
        fn got(self) -> Result<T, String> {
            self.map_err(|e| e.to_string())
        }
    }

    /// A box is 8 corners' worth of mesh: 12 triangles on 6 faces, 12 edges, inside its box; a
    /// command changes the revision and the scene follows.
    #[test]
    fn a_box_is_a_scene_of_six_faces_and_twelve_edges() -> Result<(), String> {
        let mut core = Core::default();
        let empty = core.scene();
        if !empty.bodies.is_empty() {
            return Err("a new design is empty".into());
        }
        let before = core.revision();
        core.execute("solid.box", &json!({ "length": 20, "width": 10, "height": 5 }))?;
        if core.revision() == before {
            return Err("the revision did not change".into());
        }
        let scene = core.scene();
        let body = scene.bodies.first().ok_or("no body")?;
        let faces: std::collections::BTreeSet<u32> = body.tri_face.iter().copied().collect();
        let edges: std::collections::BTreeSet<u32> = body.edge_ids.iter().copied().collect();
        let checks = [
            (body.indices.len() == 36, format!("{} indices", body.indices.len())),
            (body.tri_face.len() * 3 == body.indices.len(), "a face per triangle".to_owned()),
            (faces.len() == 6, format!("{} faces", faces.len())),
            (edges.len() == 12, format!("{} edges", edges.len())),
            (body.edge_points.len() == body.edge_ids.len() * 6, "six floats per segment".to_owned()),
            (body.normals.len() == body.positions.len(), "a normal per vertex".to_owned()),
            (scene.max[0] - scene.min[0] == 20.0 && scene.max[2] - scene.min[2] == 5.0, format!("{:?} to {:?}", scene.min, scene.max)),
        ];
        match checks.into_iter().find(|(ok, _)| !ok) {
            Some((_, why)) => Err(why),
            None => Ok(()),
        }
    }

    /// Saved and opened again, a design is the same; a Trigon document too.
    #[test]
    fn a_design_saves_and_opens_again() -> Result<(), String> {
        let dir = std::env::temp_dir().join(format!("trigon-core-{}", std::process::id()));
        std::fs::create_dir_all(&dir).got()?;
        let mut core = Core::default();
        core.execute("solid.cylinder", &json!({ "radius": 10, "height": 30 }))?;
        for name in ["c.solidcraft", "c.trigon"] {
            let path = dir.join(name).display().to_string();
            core.save(&path)?;
            let mut again = Core::default();
            again.open(&path)?;
            let n = again.scene().bodies.len();
            if n != 1 {
                return Err(format!("{name}: {n} bodies"));
            }
        }
        let _ = std::fs::remove_dir_all(&dir);
        Ok(())
    }
}
