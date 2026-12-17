//! Studio-rendered material swatches: a smooth 30 mm sphere lit in Trigon's studio path tracer
//! and reused across materials without rebuilding the BVH or environment tables.

use std::f64::consts::PI;
use std::sync::Arc;

use cad_values::Vec3;
use solidcraft_viewport::Camera;

use crate::bvh;
use crate::env::Environment;
use crate::gpu::{Gpu, Settings, Tracer};
use crate::scene::{FlatScene, Material, Triangle};
use crate::{Error, Result};

/// Default square resolution (pixels) of a rendered swatch: crisp at 2×/3× for 46–56 pt UI circles.
pub const DEFAULT_SIZE: u32 = 128;
/// Default path-traced samples per pixel before à-trous denoising.
pub const DEFAULT_SAMPLES: u32 = 48;
/// Swatch sphere radius in mm (30 mm diameter, matching product-scale procedural textures).
const SPHERE_RADIUS: f64 = 15.0;
const LON_SEGMENTS: usize = 48;
const LAT_SEGMENTS: usize = 24;

/// Builds a smooth outward-facing UV sphere of radius [`SPHERE_RADIUS`] mm centred at the origin,
/// with one placeholder material slot (`0`).
pub(crate) fn swatch_scene() -> FlatScene {
    let point = |lat: usize, lon: usize| -> ([f32; 3], [f32; 3]) {
        let theta = PI * (lat as f64) / (LAT_SEGMENTS as f64);
        let phi = 2.0 * PI * (lon as f64) / (LON_SEGMENTS as f64);
        let nx = theta.sin() * phi.cos();
        let ny = theta.sin() * phi.sin();
        let nz = theta.cos();
        let n = [nx as f32, ny as f32, nz as f32];
        let v = [(nx * SPHERE_RADIUS) as f32, (ny * SPHERE_RADIUS) as f32, (nz * SPHERE_RADIUS) as f32];
        (v, n)
    };
    let mut triangles = Vec::with_capacity(LON_SEGMENTS * (LAT_SEGMENTS - 1) * 2);
    for lat in 0..LAT_SEGMENTS {
        for lon in 0..LON_SEGMENTS {
            let next_lon = (lon + 1) % LON_SEGMENTS;
            let (va, na) = point(lat, lon);
            let (vb, nb) = point(lat + 1, lon);
            let (vc, nc) = point(lat + 1, next_lon);
            let (vd, nd) = point(lat, next_lon);
            // Southward (+theta) × eastward (+phi) points outward.
            if lat + 1 < LAT_SEGMENTS {
                triangles.push(Triangle { v: [va, vb, vc], n: [na, nb, nc], material: 0 });
            }
            if lat > 0 {
                triangles.push(Triangle { v: [va, vc, vd], n: [na, nc, nd], material: 0 });
            }
        }
    }
    FlatScene { origin: Vec3::ZERO, extent: SPHERE_RADIUS * 2.0, triangles, materials: vec![Material::default()], decals: Vec::new() }
}

/// Telephoto studio camera framing the sphere to fill 97% of the square canvas so the silhouette
/// gets crisp sub-pixel anti-aliasing against transparent alpha with no clipping.
fn swatch_camera() -> Camera {
    let fov = 22.0f64.to_radians();
    let fill = 0.97;
    let t = fill * (fov * 0.5).tan();
    let distance = SPHERE_RADIUS * (1.0 + t * t).sqrt() / t;
    Camera {
        target: Vec3::ZERO,
        // Gentle downward angle so studio softboxes highlight the upper-left crown and the studio
        // horizon sweeps across chrome and glass spheres cleanly.
        yaw: -0.55,
        pitch: 0.30,
        roll: 0.0,
        distance,
        fov,
        ..Camera::default()
    }
}

/// Reusable GPU studio for rendering material swatches at a fixed square resolution.
pub struct SwatchStudio {
    tracer: Tracer,
    size: u32,
}

impl SwatchStudio {
    /// Uploads the swatch sphere, BVH and studio environment once onto `gpu`.
    pub fn new(gpu: Arc<Gpu>, size: u32) -> Result<Self> {
        let size = size.clamp(16, 512);
        let scene = swatch_scene();
        let bvh = bvh::build(&scene.triangles, &|| false)?;
        let env = Environment::studio();
        let settings = Settings {
            camera: swatch_camera(),
            width: size,
            height: size,
            max_bounces: 8,
            seed: 17,
            exposure_ev: 0.0,
            // Orient the studio's dominant key softbox toward the upper-left front of the sphere.
            environment_rotation: 0.55,
            environment_intensity: 1.0,
            background: [236, 240, 245],
            transparent_background: true,
            sample_clamp: 12.0,
            next_event: true,
            denoise: false,
            aperture: 0.0,
            focus_distance: 0.0,
            ground_shadow: false,
        };
        let tracer = Tracer::new(gpu, &scene, &bvh, &env, settings)?;
        Ok(SwatchStudio { tracer, size })
    }

    pub fn size(&self) -> u32 {
        self.size
    }

    pub fn is_lost(&self) -> bool {
        self.tracer.is_lost()
    }

    /// Traces `material` on the studio sphere and returns straight-alpha sRGB8 RGBA bytes
    /// (`size * size * 4`, row-major, top row first), denoised for clean low-sample appearance.
    pub fn render(&mut self, material: &trigon_studio::Material, samples: u32) -> Result<Vec<u8>> {
        let samples = samples.clamp(1, 256);
        let mat = Material::from(material);
        self.tracer.reset_material(0, &mat)?;
        self.tracer.sample(samples)?;
        let rgba = self.tracer.rgba8_denoised()?;
        let expected = self.size as usize * self.size as usize * 4;
        if rgba.len() != expected {
            return Err(Error::Gpu(format!("swatch image length {} did not match {expected}", rgba.len())));
        }
        Ok(rgba)
    }
}

#[cfg(test)]
mod tests {
    use solidcraft_geom::prelude::*;

    use super::*;

    #[test]
    fn swatch_sphere_is_closed_and_outward_facing() -> std::result::Result<(), String> {
        let scene = swatch_scene();
        let expected = LON_SEGMENTS * (LAT_SEGMENTS - 1) * 2;
        if scene.triangles.len() != expected {
            return Err(format!("expected {expected} triangles, got {}", scene.triangles.len()));
        }
        for (idx, t) in scene.triangles.iter().enumerate() {
            let v = |p: [f32; 3]| Vec3::new(f64::from(p[0]), f64::from(p[1]), f64::from(p[2]));
            let a = v(t.v[0]);
            let b = v(t.v[1]);
            let c = v(t.v[2]);
            let geo_n = (b - a).cross(c - a);
            let centroid = (a + b + c) * (1.0 / 3.0);
            if geo_n.dot(centroid) <= 0.0 {
                return Err(format!("triangle {idx} is wound inward"));
            }
            for (vi, &p) in t.v.iter().enumerate() {
                let r = v(p).len();
                if (r - SPHERE_RADIUS).abs() > 1e-3 {
                    return Err(format!("triangle {idx} vertex {vi} radius {r} != {SPHERE_RADIUS}"));
                }
            }
        }
        Ok(())
    }
}
