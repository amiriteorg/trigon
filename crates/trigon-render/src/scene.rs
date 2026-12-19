//! Product scene → flat triangle and material lists for the tracer.
//!
//! Meshes are already in world space (the product scene's contract); positions are re-centred
//! on the scene's bounds so f32 keeps its precision far from the origin. Looks follow the
//! document policy the CPU image executor uses: a body's look, replaced on a face by the last
//! face appearance assigned to it. Opaque PBR looks keep their exact optical parameters; a
//! legacy scalar look becomes a rough dielectric of its colour ([`Material::scalar`]), with its
//! opacity traced as stochastic coverage (not refraction).

use std::collections::{BTreeMap, HashMap};

use cad_values::Vec3;
use solidcraft_geom::prelude::*;
use solidcraft_render::ProductScene;
use solidcraft_viewport::surface::OpaqueSurface;

/// An sRGB-encoded 8-bit channel as linear light (IEC 61966-2-1).
pub fn srgb8_to_linear(channel: u8) -> f64 {
    let c = f64::from(channel) / 255.0;
    if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) }
}

use crate::{Error, Result, reserve};

/// Most triangles the tracer admits (all bodies together). A backstop: the job's memory estimate
/// (`executor::MAX_JOB_BYTES`, about 480 bytes a triangle) and the device's largest binding are
/// what bound a real scene, and refuse one well short of this on a large image or a small GPU.
pub const MAX_TRIANGLES: usize = 1 << 20;
/// Most product bodies (the product extraction's own cap).
pub const MAX_BODIES: usize = 16_384;
/// Most distinct materials.
pub const MAX_MATERIALS: usize = 65_536;

/// Perceptual roughness a legacy scalar look is traced with.
pub const SCALAR_ROUGHNESS: f32 = 0.5;
/// Dielectric IOR a legacy scalar look is traced with.
pub const SCALAR_IOR: f32 = 1.5;

/// A traced surface response: linear-sRGB base colour, coverage and metallic/roughness/IOR,
/// with the same meaning and bounds as [`OpaqueSurface`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Material {
    pub base_color: [f32; 3],
    pub opacity: f32,
    pub metallic: f32,
    /// Perceptual roughness in [0.045, 1].
    pub roughness: f32,
    pub ior: f32,
    /// A pure Lambertian reflector of `base_color` (no Fresnel or specular lobe). Product looks
    /// never set it; it serves the white-furnace test and a future clay override.
    pub lambertian: bool,
    /// Light passing through and refracting (glass): the chance a ray takes the dielectric
    /// interface instead of the opaque response, 0..=1. `base_color` tints what passes.
    pub transmission: f32,
    /// A clear lacquer layer over the base (index 1.5), 0..=1, and its roughness.
    pub clearcoat: f32,
    pub clearcoat_roughness: f32,
    /// Radiance the surface emits, linear RGB.
    pub emission: [f32; 3],
    /// A procedural texture varying the surface by position (no UVs).
    pub texture: Texture,
}

/// A procedural texture as traced, evaluated at the hit point (scene space, mm).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Texture {
    #[default]
    None,
    /// Fine strokes along a unit `axis`: the shading normal tilts across them by up to
    /// `strength` × 0.35 rad, spreading the highlight across the brushing, with faint streaks.
    Brushed { axis: [f32; 3], strength: f32 },
    /// Fractal noise of grain `scale` mm varying the colour by up to ±`color` and the
    /// perceptual roughness by up to ±`roughness` × 0.5, about the material's own values.
    Noise { scale: f32, color: f32, roughness: f32 },
    /// Concentric 3D wood grain rings (`scale` mm), tonal contrast, ring warp, and normal bump.
    Wood { scale: f32, contrast: f32, ring_warp: f32, bump: f32 },
    /// Veined marble or speckled mineral stone (`scale` mm).
    Stone { scale: f32, contrast: f32, veins: f32, bump: f32 },
    /// UV-free triplanar woven fabric (`scale` mm pitch, plain or diagonal twill).
    Fabric { scale: f32, contrast: f32, weave: f32, bump: f32 },
    /// 3D Voronoi cellular pebbled leather (`scale` mm pebble diameter).
    Leather { scale: f32, contrast: f32, pebble: f32, bump: f32 },
}

impl Texture {
    /// The shader's kind code and parameters.
    pub fn gpu(&self) -> (u32, [f32; 4]) {
        match *self {
            Texture::None => (0, [0.0; 4]),
            Texture::Brushed { axis, strength } => (1, [axis[0], axis[1], axis[2], strength]),
            Texture::Noise { scale, color, roughness } => (2, [scale, color, roughness, 0.0]),
            Texture::Wood { scale, contrast, ring_warp, bump } => (3, [scale, contrast, ring_warp, bump]),
            Texture::Stone { scale, contrast, veins, bump } => (4, [scale, contrast, veins, bump]),
            Texture::Fabric { scale, contrast, weave, bump } => (5, [scale, contrast, weave, bump]),
            Texture::Leather { scale, contrast, pebble, bump } => (6, [scale, contrast, pebble, bump]),
        }
    }
}

impl From<&trigon_studio::Procedural> for Texture {
    /// A Trigon texture as traced; a brushing direction is made unit length (a zero or
    /// non-finite one leaves the surface untextured).
    fn from(p: &trigon_studio::Procedural) -> Self {
        match *p {
            trigon_studio::Procedural::Brushed { axis, strength } => {
                let len = axis.iter().map(|a| a * a).sum::<f32>().sqrt();
                if len.is_finite() && len > 1e-6 {
                    Texture::Brushed { axis: axis.map(|a| a / len), strength: strength.clamp(0.0, 1.0) }
                } else {
                    Texture::None
                }
            }
            trigon_studio::Procedural::Noise { scale, color, roughness } => {
                Texture::Noise { scale: scale.clamp(1e-3, 1e4), color: color.clamp(0.0, 1.0), roughness: roughness.clamp(0.0, 1.0) }
            }
            trigon_studio::Procedural::Wood { scale, contrast, ring_warp, bump } => Texture::Wood {
                scale: scale.clamp(1e-3, 1e4),
                contrast: contrast.clamp(0.0, 1.0),
                ring_warp: ring_warp.clamp(0.0, 1.0),
                bump: bump.clamp(0.0, 1.0),
            },
            trigon_studio::Procedural::Stone { scale, contrast, veins, bump } => Texture::Stone {
                scale: scale.clamp(1e-3, 1e4),
                contrast: contrast.clamp(0.0, 1.0),
                veins: veins.clamp(0.0, 1.0),
                bump: bump.clamp(0.0, 1.0),
            },
            trigon_studio::Procedural::Fabric { scale, contrast, weave, bump } => Texture::Fabric {
                scale: scale.clamp(1e-3, 1e4),
                contrast: contrast.clamp(0.0, 1.0),
                weave: weave.clamp(0.0, 1.0),
                bump: bump.clamp(0.0, 1.0),
            },
            trigon_studio::Procedural::Leather { scale, contrast, pebble, bump } => Texture::Leather {
                scale: scale.clamp(1e-3, 1e4),
                contrast: contrast.clamp(0.0, 1.0),
                pebble: pebble.clamp(0.0, 1.0),
                bump: bump.clamp(0.0, 1.0),
            },
        }
    }
}

impl From<&trigon_studio::Material> for Material {
    /// A Trigon material as traced. Opaque roughness is kept at the BRDF's floor (perceptual
    /// 0.045); glass may be perfectly smooth.
    fn from(m: &trigon_studio::Material) -> Self {
        let roughness = if m.transmission > 0.0 { m.roughness.clamp(0.0, 1.0) } else { m.roughness.clamp(0.045, 1.0) };
        Material {
            base_color: m.base_color,
            opacity: 1.0,
            metallic: m.metallic,
            roughness,
            ior: m.ior,
            lambertian: false,
            transmission: m.transmission,
            clearcoat: m.clearcoat,
            clearcoat_roughness: m.clearcoat_roughness,
            emission: m.emission,
            texture: m.texture.as_ref().map(Texture::from).unwrap_or_default(),
        }
    }
}

impl Default for Material {
    /// A mid-grey opaque dielectric, nothing else.
    fn default() -> Self {
        Material {
            base_color: [0.5; 3],
            opacity: 1.0,
            metallic: 0.0,
            roughness: 0.5,
            ior: SCALAR_IOR,
            lambertian: false,
            transmission: 0.0,
            clearcoat: 0.0,
            clearcoat_roughness: 0.03,
            emission: [0.0; 3],
            texture: Texture::None,
        }
    }
}

impl Material {
    /// A pure Lambertian reflector with linear albedo `albedo`.
    pub fn lambertian(albedo: [f32; 3]) -> Self {
        Material { base_color: albedo, opacity: 1.0, metallic: 0.0, roughness: 1.0, ior: 1.0, lambertian: true, ..Default::default() }
    }

    pub fn from_surface(s: OpaqueSurface) -> Self {
        let c = s.base_color();
        Material {
            base_color: [c.x as f32, c.y as f32, c.z as f32],
            opacity: 1.0,
            metallic: s.metallic() as f32,
            roughness: s.roughness() as f32,
            ior: s.dielectric_ior() as f32,
            lambertian: false,
            ..Default::default()
        }
    }

    /// A legacy colour/opacity look: a dielectric of that colour.
    pub fn scalar(color: [u8; 3], opacity: f64) -> Result<Self> {
        if !opacity.is_finite() || !(0.0..=1.0).contains(&opacity) {
            return Err(Error::InvalidScene("opacity must be finite and in [0, 1]".into()));
        }
        Ok(Material {
            base_color: color.map(|c| srgb8_to_linear(c) as f32),
            opacity: opacity as f32,
            metallic: 0.0,
            roughness: SCALAR_ROUGHNESS,
            ior: SCALAR_IOR,
            lambertian: false,
            ..Default::default()
        })
    }

    fn key(&self) -> [u32; 19] {
        let [r, g, b] = self.base_color;
        let [er, eg, eb] = self.emission;
        let (kind, [t0, t1, t2, t3]) = self.texture.gpu();
        let f = [
            r,
            g,
            b,
            self.opacity,
            self.metallic,
            self.roughness,
            self.ior,
            self.transmission,
            self.clearcoat,
            self.clearcoat_roughness,
            er,
            eg,
            eb,
            t0,
            t1,
            t2,
            t3,
        ]
        .map(f32::to_bits);
        [
            f[0],
            f[1],
            f[2],
            f[3],
            f[4],
            f[5],
            f[6],
            f[7],
            f[8],
            f[9],
            f[10],
            f[11],
            f[12],
            f[13],
            f[14],
            f[15],
            f[16],
            u32::from(self.lambertian),
            kind,
        ]
    }
}

/// One triangle, relative to [`FlatScene::origin`], with per-corner shading normals.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Triangle {
    pub v: [[f32; 3]; 3],
    pub n: [[f32; 3]; 3],
    pub material: u32,
}

impl Triangle {
    pub fn min(&self) -> [f32; 3] {
        let [a, b, c] = self.v;
        [0, 1, 2].map(|i| a[i].min(b[i]).min(c[i]))
    }
    pub fn max(&self) -> [f32; 3] {
        let [a, b, c] = self.v;
        [0, 1, 2].map(|i| a[i].max(b[i]).max(c[i]))
    }
    pub fn centroid(&self) -> [f32; 3] {
        let [a, b, c] = self.v;
        [0, 1, 2].map(|i| (a[i] + b[i] + c[i]) * (1.0 / 3.0))
    }
}

/// The traced scene: triangles, materials, and the world point they are relative to.
#[derive(Clone, Debug, Default)]
pub struct FlatScene {
    pub triangles: Vec<Triangle>,
    pub materials: Vec<Material>,
    /// Pictures on faces, in world space (the tracer moves them with the geometry).
    pub decals: Vec<Decal>,
    /// World position of the local origin (the centre of the geometry's bounds), mm.
    pub origin: Vec3,
    /// Largest dimension of the geometry's bounds, mm (0 for an empty scene).
    pub extent: f64,
}

/// Most decals a render takes, and most picture texels all of them hold together.
pub const MAX_DECALS: usize = 64;
pub const MAX_DECAL_TEXELS: usize = 8 * 1024 * 1024;

/// A picture on a face: a rectangle in the world with an RGBA picture on it, and the part of
/// it the face covers. A hit on the rectangle's plane, inside it and inside the cover, takes
/// the picture's colour over its own, by the picture's alpha and the decal's opacity.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Decal {
    /// Bottom-left, bottom-right, top-right and top-left corners, world mm.
    pub corners: [[f64; 3]; 4],
    /// The picture: `size` pixels, RGBA (sRGB, straight alpha), rows from the top.
    pub size: [u32; 2],
    pub rgba: std::sync::Arc<Vec<u8>>,
    pub opacity: f32,
    /// Triangles of picture coordinates (s, t from the bottom-left) the face covers; empty:
    /// the whole rectangle.
    pub cover: Vec<[[f32; 2]; 3]>,
}

/// Counts a scene before flattening it: triangles, and whether any body is too large.
pub fn count_triangles(scene: &ProductScene) -> Result<usize> {
    if scene.meshes.len() > MAX_BODIES {
        return Err(Error::Limit(format!("more than {MAX_BODIES} product bodies")));
    }
    let mut n = 0usize;
    for body in &scene.meshes {
        n = n.checked_add(body.mesh.triangles.len()).ok_or_else(|| Error::Limit("triangle count overflow".into()))?;
    }
    if n > MAX_TRIANGLES {
        return Err(Error::Limit(format!("the scene has {n} triangles, over the path tracer's {MAX_TRIANGLES}")));
    }
    Ok(n)
}

fn finite(v: Vec3) -> bool {
    v.x.is_finite() && v.y.is_finite() && v.z.is_finite()
}

fn f32x3(v: Vec3) -> [f32; 3] {
    [v.x as f32, v.y as f32, v.z as f32]
}

/// Flattens `scene`. `cancelled` is polled once per body. Degenerate (zero-area) triangles are
/// dropped; non-finite positions, bad indices and invalid looks are errors, never panics.
pub fn flatten(scene: &ProductScene, cancelled: &dyn Fn() -> bool) -> Result<FlatScene> {
    flatten_with(scene, None, cancelled)
}

/// [`flatten`], with Trigon's materials over SolidCraft's looks: a face's Trigon material, else
/// its body's, else SolidCraft's face look, else SolidCraft's body look.
pub fn flatten_with(scene: &ProductScene, studio: Option<&trigon_studio::Studio>, cancelled: &dyn Fn() -> bool) -> Result<FlatScene> {
    let count = count_triangles(scene)?;
    // Bounds of the referenced geometry (the scene's own bounds may be empty in a fixture).
    let (mut lo, mut hi) =
        (Vec3::new(f64::INFINITY, f64::INFINITY, f64::INFINITY), Vec3::new(f64::NEG_INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY));
    for body in &scene.meshes {
        for p in &body.mesh.positions {
            if !finite(*p) {
                return Err(Error::InvalidScene(format!("body {:?} has a non-finite vertex", body.name)));
            }
            lo = Vec3::new(lo.x.min(p.x), lo.y.min(p.y), lo.z.min(p.z));
            hi = Vec3::new(hi.x.max(p.x), hi.y.max(p.y), hi.z.max(p.z));
        }
    }
    let mut flat = FlatScene { triangles: reserve(count)?, materials: Vec::new(), decals: Vec::new(), origin: Vec3::ZERO, extent: 0.0 };
    if count == 0 || lo.x.is_nan() || hi.x.is_nan() || lo.x > hi.x {
        return Ok(flat);
    }
    let origin = (lo + hi) * 0.5;
    let extent = (hi.x - lo.x).max(hi.y - lo.y).max(hi.z - lo.z);
    if !origin.is_finite() || !extent.is_finite() || extent > 1e12 {
        return Err(Error::InvalidScene("the scene's bounds are not finite".into()));
    }
    flat.origin = origin;
    flat.extent = extent;
    let mut ids: HashMap<[u32; 19], u32> = HashMap::new();
    let mut material = |m: Material, materials: &mut Vec<Material>| -> Result<u32> {
        if let Some(id) = ids.get(&m.key()) {
            return Ok(*id);
        }
        if materials.len() >= MAX_MATERIALS {
            return Err(Error::Limit(format!("more than {MAX_MATERIALS} distinct looks")));
        }
        let id = materials.len() as u32;
        materials.push(m);
        ids.insert(m.key(), id);
        Ok(id)
    };
    for body in &scene.meshes {
        if cancelled() {
            return Err(Error::Cancelled);
        }
        let look = match body.surface {
            Some(s) => {
                if body.opacity != 1.0 {
                    return Err(Error::InvalidScene("opaque PBR requires opacity 1".into()));
                }
                Material::from_surface(s)
            }
            None => Material::scalar(body.color, body.opacity)?,
        };
        let body_id = material(look, &mut flat.materials)?;
        // The last appearance assigned to a face wins (the document's policy).
        let mut faces: BTreeMap<u32, u32> = BTreeMap::new();
        for face in &body.faces {
            let m = match face.surface {
                Some(s) => {
                    if face.opacity != 1.0 {
                        return Err(Error::InvalidScene("opaque PBR requires opacity 1".into()));
                    }
                    Material::from_surface(s)
                }
                None => Material::scalar(face.color, face.opacity)?,
            };
            faces.insert(face.face, material(m, &mut flat.materials)?);
        }
        let mesh = &body.mesh;
        let smooth = mesh.normals.len() == mesh.positions.len();
        for (i, tri) in mesh.triangles.iter().enumerate() {
            let corner = |k: usize| -> Result<Vec3> {
                let idx = tri.get(k).copied().unwrap_or(u32::MAX) as usize;
                mesh.positions
                    .get(idx)
                    .map(|p| *p - origin)
                    .ok_or_else(|| Error::InvalidScene(format!("body {:?} has a triangle index out of range", body.name)))
            };
            let (a, b, c) = (corner(0)?, corner(1)?, corner(2)?);
            let Some(geometric) = (b - a).cross(c - a).normalized() else { continue };
            let normal = |k: usize| -> Vec3 {
                if !smooth {
                    return geometric;
                }
                let idx = tri.get(k).copied().unwrap_or(u32::MAX) as usize;
                mesh.normals.get(idx).filter(|n| finite(**n)).and_then(|n| n.normalized()).unwrap_or(geometric)
            };
            let face = mesh.tri_face.get(i).copied();
            let trigon = studio.and_then(|s| s.material_for(&body.name, face.unwrap_or(u32::MAX)));
            let id = match trigon {
                Some(m) => material(Material::from(m), &mut flat.materials)?,
                None => face.and_then(|f| faces.get(&f)).copied().unwrap_or(body_id),
            };
            flat.triangles.push(Triangle {
                v: [f32x3(a), f32x3(b), f32x3(c)],
                n: [f32x3(normal(0)), f32x3(normal(1)), f32x3(normal(2))],
                material: id,
            });
        }
    }
    Ok(flat)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A test's way to take a value or fail with why (Trigon's lints forbid unwrap()).
    trait Got<T> {
        fn got(self) -> std::result::Result<T, String>;
    }
    impl<T, E: std::fmt::Debug> Got<T> for std::result::Result<T, E> {
        fn got(self) -> std::result::Result<T, String> {
            self.map_err(|e| format!("{e:?}"))
        }
    }
    impl<T> Got<T> for Option<T> {
        fn got(self) -> std::result::Result<T, String> {
            self.ok_or_else(|| "nothing there".to_string())
        }
    }
    use solidcraft_geom::{Aabb3, Mesh};
    use solidcraft_render::{FaceAppearance, ProductMesh};
    use std::sync::Arc;

    fn quad(offset: Vec3) -> Mesh {
        Mesh {
            positions: vec![
                Vec3::new(0.0, 0.0, 0.0) + offset,
                Vec3::new(1.0, 0.0, 0.0) + offset,
                Vec3::new(1.0, 1.0, 0.0) + offset,
                Vec3::new(0.0, 1.0, 0.0) + offset,
            ],
            normals: vec![Vec3::Z; 4],
            triangles: vec![[0, 1, 2], [0, 2, 3]],
            tri_face: vec![0, 1],
            ..Default::default()
        }
    }

    fn body(mesh: Mesh, faces: Vec<FaceAppearance>) -> ProductMesh {
        ProductMesh { name: "b".into(), mesh: Arc::new(mesh), color: [255, 0, 0], opacity: 1.0, surface: None, transmission: None, faces }
    }

    /// A scene over the limit says how many triangles it has, so its author knows how far over.
    #[test]
    fn an_oversized_scene_says_how_many_triangles_it_has() -> std::result::Result<(), String> {
        let mut big = quad(Vec3::ZERO);
        big.triangles = vec![[0, 1, 2]; MAX_TRIANGLES];
        big.tri_face = vec![0; MAX_TRIANGLES];
        let scene = ProductScene { meshes: vec![body(big, Vec::new()), body(quad(Vec3::ZERO), Vec::new())], bounds: Aabb3::EMPTY };
        let e = count_triangles(&scene).err().got()?.to_string();
        assert!(e.contains(&format!("{} triangles", MAX_TRIANGLES + 2)), "{e}");
        let scene = ProductScene { meshes: vec![body(quad(Vec3::ZERO), Vec::new())], bounds: Aabb3::EMPTY };
        assert_eq!(count_triangles(&scene).got()?, 2);
        Ok(())
    }

    #[test]
    fn looks_follow_face_precedence_and_are_shared() -> std::result::Result<(), String> {
        let pbr = OpaqueSurface::new(Vec3::new(0.5, 0.5, 0.5), 1.0, 0.3, 1.5).got()?;
        let faces = vec![
            FaceAppearance { face: 1, color: [0, 255, 0], opacity: 1.0, surface: None, transmission: None },
            FaceAppearance { face: 1, color: [0, 0, 0], opacity: 1.0, surface: Some(pbr), transmission: None },
        ];
        let scene =
            ProductScene { meshes: vec![body(quad(Vec3::ZERO), faces), body(quad(Vec3::new(5.0, 0.0, 0.0)), Vec::new())], bounds: Aabb3::EMPTY };
        let flat = flatten(&scene, &|| false).got()?;
        assert_eq!(flat.triangles.len(), 4);
        // Red (shared by both bodies), the replaced green face look and the PBR face look.
        assert_eq!(flat.materials.len(), 3, "the red look is shared by both bodies");
        let m = flat.materials[flat.triangles[1].material as usize];
        assert_eq!((m.metallic, m.roughness), (1.0, 0.3), "the last face assignment wins");
        assert_eq!(flat.triangles[0].material, flat.triangles[2].material);
        assert!((flat.origin - Vec3::new(3.0, 0.5, 0.0)).len() < 1e-12);
        assert_eq!(flat.extent, 6.0);
        assert_eq!(flat.triangles[0].v[0], [-3.0, -0.5, 0.0]);
        Ok(())
    }

    #[test]
    fn hostile_geometry_is_an_error_or_dropped_never_a_panic() -> std::result::Result<(), String> {
        let mut bad = quad(Vec3::ZERO);
        bad.positions[1] = Vec3::new(f64::NAN, 0.0, 0.0);
        let scene = ProductScene { meshes: vec![body(bad, Vec::new())], bounds: Aabb3::EMPTY };
        assert!(matches!(flatten(&scene, &|| false), Err(Error::InvalidScene(_))));
        let mut oob = quad(Vec3::ZERO);
        oob.triangles.push([0, 1, 99]);
        let scene = ProductScene { meshes: vec![body(oob, Vec::new())], bounds: Aabb3::EMPTY };
        assert!(matches!(flatten(&scene, &|| false), Err(Error::InvalidScene(_))));
        let mut degenerate = quad(Vec3::ZERO);
        degenerate.triangles.push([0, 0, 1]);
        degenerate.normals.clear();
        let scene = ProductScene { meshes: vec![body(degenerate, Vec::new())], bounds: Aabb3::EMPTY };
        let flat = flatten(&scene, &|| false).got()?;
        assert_eq!(flat.triangles.len(), 2);
        assert_eq!(flat.triangles[0].n[0], [0.0, 0.0, 1.0], "missing normals fall back to the face normal");
        let mut opacity = body(quad(Vec3::ZERO), Vec::new());
        opacity.opacity = f64::NAN;
        assert!(flatten(&ProductScene { meshes: vec![opacity], bounds: Aabb3::EMPTY }, &|| false).is_err());
        let scene = ProductScene { meshes: vec![body(quad(Vec3::ZERO), Vec::new())], bounds: Aabb3::EMPTY };
        assert_eq!(flatten(&scene, &|| true).err(), Some(Error::Cancelled));
        Ok(())
    }

    /// Trigon's textures arrive as traced: a brushing direction is made unit length, a
    /// direction of nothing leaves the surface plain, and materials that differ only in their
    /// texture stay apart.
    #[test]
    fn textures_are_traced_as_described() -> std::result::Result<(), String> {
        let lib = trigon_studio::material::library();
        let brushed = lib.iter().find(|m| m.id == "aluminium-brushed").got()?;
        let t = Material::from(brushed).texture;
        assert_eq!(t, Texture::Brushed { axis: [1.0, 0.0, 0.0], strength: 0.6 });
        let long = trigon_studio::Procedural::Brushed { axis: [0.0, 3.0, 4.0], strength: 2.0 };
        assert_eq!(Texture::from(&long), Texture::Brushed { axis: [0.0, 0.6, 0.8], strength: 1.0 });
        let none = trigon_studio::Procedural::Brushed { axis: [0.0; 3], strength: 0.5 };
        assert_eq!(Texture::from(&none), Texture::None);
        let noise = trigon_studio::Procedural::Noise { scale: 0.2, color: 0.1, roughness: 0.3 };
        assert_eq!(Texture::from(&noise).gpu(), (2, [0.2, 0.1, 0.3, 0.0]));
        let plain = Material::default();
        assert_ne!(plain.key(), Material { texture: Texture::from(&noise), ..plain }.key());
        Ok(())
    }

    /// Trigon's library arrives as traced: its glass is glass, its car paint is coated, its
    /// metals are metal, and no value leaves the traced material's range.
    #[test]
    fn trigons_materials_are_traced_as_they_are_described() -> std::result::Result<(), String> {
        let lib = trigon_studio::material::library();
        let get = |id: &str| lib.iter().find(|m| m.id == id).map(Material::from).ok_or(format!("{id} is in the library"));
        let glass = get("glass-clear")?;
        assert_eq!((glass.transmission, glass.ior, glass.roughness), (1.0, 1.52, 0.0));
        let paint = get("paint-red-car")?;
        assert!(paint.clearcoat == 1.0 && paint.transmission == 0.0);
        assert_eq!(get("chrome")?.metallic, 1.0);
        for m in &lib {
            let t = Material::from(m);
            assert!(t.roughness >= if m.transmission > 0.0 { 0.0 } else { 0.045 } && t.roughness <= 1.0, "{}", m.id);
        }
        Ok(())
    }

    /// A part's material reaches its placed copies, which the scene names `NAME (Occ:2)`.
    #[test]
    fn a_parts_material_reaches_its_copies() -> std::result::Result<(), String> {
        use trigon_studio::{Studio, Target};
        let lib = trigon_studio::material::library();
        let chrome = lib.iter().find(|m| m.id == "chrome").cloned().ok_or("chrome is in the library")?;
        let mut studio = Studio { materials: vec![chrome], ..Default::default() };
        studio.assign(Target::Body { body: "b".into() }, "chrome");
        let mut copy = body(quad(Vec3::new(5.0, 0.0, 0.0)), Vec::new());
        copy.name = "b (Leg:2)".into();
        let scene = ProductScene { meshes: vec![body(quad(Vec3::ZERO), Vec::new()), copy], bounds: Aabb3::EMPTY };
        let flat = flatten_with(&scene, Some(&studio), &|| false).got()?;
        let metallic: Vec<f32> = flat.triangles.iter().map(|t| flat.materials[t.material as usize].metallic).collect();
        assert_eq!(metallic, vec![1.0; 4], "the part and its copy are both chrome");
        Ok(())
    }

    /// Trigon's materials override SolidCraft's looks: a body's Trigon material covers all its
    /// faces (SolidCraft's face colours included) except the faces Trigon gives their own;
    /// a body Trigon says nothing about keeps SolidCraft's looks.
    #[test]
    fn trigons_materials_override_solidcrafts_looks() -> std::result::Result<(), String> {
        use trigon_studio::{Studio, Target};
        let lib = trigon_studio::material::library();
        let pick = |id: &str| lib.iter().find(|m| m.id == id).cloned().ok_or(format!("{id} is in the library"));
        let mut studio = Studio { materials: vec![pick("chrome")?, pick("glass-clear")?], ..Default::default() };
        studio.assign(Target::Body { body: "b".into() }, "chrome");
        studio.assign(Target::Face { body: "b".into(), face: 1 }, "glass-clear");
        let green = vec![FaceAppearance { face: 0, color: [0, 255, 0], opacity: 1.0, surface: None, transmission: None }];
        let mut other = body(quad(Vec3::new(5.0, 0.0, 0.0)), Vec::new());
        other.name = "c".into();
        let scene = ProductScene { meshes: vec![body(quad(Vec3::ZERO), green), other], bounds: Aabb3::EMPTY };
        let flat = flatten_with(&scene, Some(&studio), &|| false).got()?;
        let m = |t: usize| flat.materials[flat.triangles[t].material as usize];
        assert_eq!(m(0).metallic, 1.0, "the body's chrome covers SolidCraft's green face");
        assert_eq!(m(1).transmission, 1.0, "Trigon's face glass wins over the body's chrome");
        assert_eq!((m(2).metallic, m(2).transmission), (0.0, 0.0), "an unassigned body keeps SolidCraft's look");
        assert_eq!(m(2).base_color, Material::scalar([255, 0, 0], 1.0).got()?.base_color);
        assert_eq!(flatten_with(&scene, None, &|| false).got()?.triangles, flatten(&scene, &|| false).got()?.triangles, "no studio: as before");
        Ok(())
    }
}
