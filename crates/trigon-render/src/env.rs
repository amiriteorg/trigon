//! Environment lighting: an equirectangular radiance map and its importance-sampling tables.
//!
//! Directions are in the environment's own Z-up frame (the camera's Z-up frame, rotated by
//! the setup's environment rotation): `v = theta / pi` from +Z at the top row, `u = phi / 2pi`
//! from +X towards +Y. Radiance is piecewise constant per pixel (nearest lookup), so the
//! sampling density below is exact for the map it samples.
//!
//! Sampling follows the standard 2D piecewise-constant scheme (PBRT 3rd edition, §13.6.7 and
//! §14.2.4): a marginal CDF over rows and a conditional CDF within each row of
//! `luminance * sin(theta)`, giving a solid-angle pdf of
//! `p(x, y) * W * H / (2 pi^2 sin(theta))`. [`Environment::sample`] and [`Environment::pdf`]
//! are the CPU twins of the shader's `env_sample` and `env_pdf`.

use std::f64::consts::PI;

use cad_values::Vec3;
use solidcraft_geom::prelude::*;

use crate::{Error, Result, reserve};

/// Largest admitted map: the Radiance input's own limit (2048 × 1024).
pub const MAX_WIDTH: u32 = 2048;
pub const MAX_HEIGHT: u32 = 1024;
/// Largest admitted radiance value (the Radiance decoder's corrected-channel bound).
pub const MAX_RADIANCE: f32 = 1e8;

#[derive(Clone, Debug, PartialEq)]
pub struct Environment {
    width: u32,
    height: u32,
    pixels: Vec<[f32; 3]>,
}

/// Packed tables as the shader reads them, plus the distribution's normaliser.
pub struct Tables {
    /// `width * height` texels (r, g, b, conditional CDF within the row), then `height` rows
    /// (marginal CDF, row weight, 0, 0).
    pub data: Vec<[f32; 4]>,
    /// Sum of `luminance * sin(theta)` over all pixels; zero means nothing to sample.
    pub total: f32,
}

/// The environment's dominant upper-hemisphere light, for casting a studio shadow.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct KeyLight {
    /// Unit direction towards the light in the environment frame (+Z up).
    pub direction: Vec3,
    /// How concentrated the light is in [0, 1] (0: even overcast sky; 1: a tight sun).
    pub concentration: f32,
    /// Angular radius of the light, radians (smaller = crisper shadow edges).
    pub spread: f32,
}

pub fn luminance(c: [f32; 3]) -> f32 {
    0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2]
}

impl Environment {
    /// A map from linear RGB pixels, row by row from the top (+Z). Values must be finite and
    /// within [0, [`MAX_RADIANCE`]].
    pub fn from_pixels(width: u32, height: u32, pixels: Vec<[f32; 3]>) -> Result<Self> {
        if width == 0 || height == 0 || width > MAX_WIDTH || height > MAX_HEIGHT {
            return Err(Error::InvalidRequest(format!("environment maps must be 1..={MAX_WIDTH} by 1..={MAX_HEIGHT} pixels")));
        }
        if pixels.len() != width as usize * height as usize {
            return Err(Error::InvalidRequest("environment pixel count does not match its size".into()));
        }
        if pixels.iter().flatten().any(|c| !c.is_finite() || *c < 0.0 || *c > MAX_RADIANCE) {
            return Err(Error::InvalidRequest("environment radiance must be finite and nonnegative".into()));
        }
        Ok(Environment { width, height, pixels })
    }

    /// Uniform radiance `rgb` from every direction (the white-furnace environment).
    pub fn constant(rgb: [f32; 3]) -> Result<Self> {
        Self::from_pixels(4, 2, vec![rgb; 8])
    }

    /// Decoded Radiance pixels ([`solidcraft_render::lighting::DecodedHdr`]). Values are used
    /// as linear RGB in their source colour space; no gamut conversion is applied.
    pub fn from_hdr(hdr: &solidcraft_render::lighting::DecodedHdr) -> Result<Self> {
        let info = hdr.info();
        Self::from_pixels(info.width, info.height, hdr.pixels().to_vec())
    }

    /// Decodes a Radiance `.hdr` file (RGBE or XYZE), downsampling if larger than the renderer's limits.
    pub fn from_hdr_bytes(bytes: &[u8]) -> Result<Self> {
        crate::hdr::decode_hdr_environment(bytes)
    }

    /// Resolves a scene's [`trigon_studio::Lighting`]: its embedded custom HDR if present and
    /// valid, else its built-in preset, else the default studio.
    pub fn from_lighting(lighting: &trigon_studio::Lighting) -> Self {
        if let Some(custom) = &lighting.custom
            && let Ok(bytes) = custom.decode_bytes()
            && let Ok(env) = Self::from_hdr_bytes(&bytes)
        {
            return env;
        }
        Self::preset(&lighting.preset).unwrap_or_else(Self::studio)
    }

    /// SolidCraft's original neutral studio: a soft grey dome over a darker floor, with three
    /// round soft boxes in the directions and relative strengths of the preview's fixed lights
    /// ([`solidcraft_render::studio::LIGHTS`]), so final renders read like the previews. Each
    /// box has radiance `strength / solid angle`, giving the preview light's irradiance.
    pub fn studio() -> Self {
        const W: u32 = 512;
        const H: u32 = 256;
        let radius = 14f64.to_radians();
        let soft = 2f64.to_radians();
        let solid_angle = 2.0 * PI * (1.0 - radius.cos());
        let lights: Vec<(Vec3, f64)> =
            solidcraft_render::studio::LIGHTS.iter().filter_map(|(d, s)| d.normalized().map(|d| (d, s / solid_angle))).collect();
        let mut pixels = Vec::with_capacity((W * H) as usize);
        for y in 0..H {
            let theta = PI * (f64::from(y) + 0.5) / f64::from(H);
            for x in 0..W {
                let phi = 2.0 * PI * (f64::from(x) + 0.5) / f64::from(W);
                let d = Vec3::new(theta.sin() * phi.cos(), theta.sin() * phi.sin(), theta.cos());
                // Dome: 0.25 at the horizon to 0.4 overhead; floor 0.08 with a soft horizon.
                let sky = 0.25 + 0.15 * d.z.max(0.0);
                let floor = 0.08;
                let t = ((d.z + 0.05) / 0.1).clamp(0.0, 1.0);
                let mut c = floor + (sky - floor) * t * t * (3.0 - 2.0 * t);
                for (l, radiance) in &lights {
                    let angle = d.dot(*l).clamp(-1.0, 1.0).acos();
                    let edge = ((radius + soft * 0.5 - angle) / soft).clamp(0.0, 1.0);
                    c += radiance * edge;
                }
                pixels.push([c as f32; 3]);
            }
        }
        Environment { width: W, height: H, pixels }
    }

    /// The names of Trigon's built-in lighting environments ([`Self::preset`]).
    pub const PRESETS: [&'static str; 5] = ["studio", "softbox", "sunset", "overcast", "dark"];

    /// A built-in lighting environment by name, or `None` for an unknown name.
    pub fn preset(name: &str) -> Option<Self> {
        let d = |x: f64, y: f64, z: f64| Vec3::new(x, y, z).normalized().unwrap_or(Vec3::Z);
        match name {
            "studio" => Some(Self::studio()),
            // Crisp reflections for metal: a dark room under a bright ceiling gradient, one big
            // overhead box, two side boxes and a rim light behind.
            "softbox" => Some(Self::procedural(
                |dir| {
                    // A dark floor, walls brightening to a light ceiling: chrome shows the gradient.
                    let c = if dir.z < -0.02 { 0.015 } else { 0.03 + 0.55 * dir.z.max(0.0).powi(3) } as f32;
                    [c, c, c]
                },
                &[
                    (d(0.0, -0.2, 1.0), 4.0, 32.0, [1.0, 1.0, 1.0]),
                    (d(1.0, -0.6, 0.35), 2.0, 14.0, [1.0, 1.0, 1.0]),
                    (d(-1.0, -0.6, 0.35), 1.2, 14.0, [1.0, 1.0, 1.0]),
                    (d(0.0, 1.0, 0.4), 1.5, 10.0, [1.0, 1.0, 1.0]),
                ],
            )),
            // A warm low sun in an evening sky over dusky ground.
            "sunset" => Some(Self::procedural(
                |dir| {
                    if dir.z < 0.0 {
                        return [0.06, 0.05, 0.045];
                    }
                    let up = dir.z.clamp(0.0, 1.0);
                    let horizon = [1.0, 0.55, 0.3];
                    let zenith = [0.18, 0.28, 0.55];
                    let t = up.powf(0.5);
                    [0, 1, 2].map(|k| (horizon[k] * (1.0 - t) + zenith[k] * t) as f32 * 0.6)
                },
                &[(d(1.0, -0.4, 0.12), 3.0, 2.0, [1.0, 0.72, 0.45])],
            )),
            // Soft, nearly even daylight.
            "overcast" => Some(Self::procedural(
                |dir| {
                    let c = if dir.z < 0.0 { 0.18 } else { 0.55 + 0.35 * dir.z };
                    [c as f32, c as f32, (c * 1.03) as f32]
                },
                &[],
            )),
            // A near-black stage: a key light and a rim light.
            "dark" => Some(Self::procedural(
                |_| [0.004, 0.004, 0.005],
                &[(d(1.0, -1.0, 0.8), 2.5, 12.0, [1.0, 0.97, 0.92]), (d(-0.6, 1.0, 0.3), 2.0, 6.0, [0.85, 0.9, 1.0])],
            )),
            _ => None,
        }
    }

    /// An environment of a background `dome(direction)` plus round soft lights, each given as
    /// (direction, irradiance it gives a surface facing it, angular radius in degrees, tint).
    fn procedural(dome: impl Fn(Vec3) -> [f32; 3], lights: &[(Vec3, f64, f64, [f32; 3])]) -> Self {
        const W: u32 = 512;
        const H: u32 = 256;
        let soft = 2f64.to_radians();
        let lights: Vec<(Vec3, f64, f64, [f32; 3])> = lights
            .iter()
            .map(|(dir, irradiance, radius, tint)| {
                let r = radius.to_radians().max(0.5f64.to_radians());
                let solid_angle = 2.0 * PI * (1.0 - r.cos());
                (*dir, irradiance / solid_angle, r, *tint)
            })
            .collect();
        let mut pixels = Vec::with_capacity((W * H) as usize);
        for y in 0..H {
            let theta = PI * (f64::from(y) + 0.5) / f64::from(H);
            for x in 0..W {
                let phi = 2.0 * PI * (f64::from(x) + 0.5) / f64::from(W);
                let dir = Vec3::new(theta.sin() * phi.cos(), theta.sin() * phi.sin(), theta.cos());
                let mut c = dome(dir);
                for (l, radiance, r, tint) in &lights {
                    let angle = dir.dot(*l).clamp(-1.0, 1.0).acos();
                    let edge = ((r + soft * 0.5 - angle) / soft).clamp(0.0, 1.0);
                    for k in 0..3 {
                        c[k] += (radiance * edge) as f32 * tint[k];
                    }
                }
                pixels.push(c);
            }
        }
        Environment { width: W, height: H, pixels }
    }

    pub fn width(&self) -> u32 {
        self.width
    }
    /// The map's linear RGB, row by row from the top (+Z).
    pub fn pixels(&self) -> &[[f32; 3]] {
        &self.pixels
    }
    pub fn height(&self) -> u32 {
        self.height
    }

    fn texel(&self, x: u32, y: u32) -> [f32; 3] {
        self.pixels.get((y.min(self.height - 1) * self.width + x.min(self.width - 1)) as usize).copied().unwrap_or_default()
    }

    fn row_sin(&self, y: u32) -> f32 {
        (PI * (f64::from(y) + 0.5) / f64::from(self.height)).sin() as f32
    }

    /// The pixel a direction falls in.
    fn pixel_of(&self, d: Vec3) -> (u32, u32, f64) {
        let z = d.z.clamp(-1.0, 1.0);
        let theta = z.acos();
        let mut u = d.y.atan2(d.x) / (2.0 * PI);
        if u < 0.0 {
            u += 1.0;
        }
        let x = ((u * f64::from(self.width)) as u32).min(self.width - 1);
        let y = ((theta / PI * f64::from(self.height)) as u32).min(self.height - 1);
        (x, y, theta.sin())
    }

    /// Radiance arriving from direction `d` (environment frame).
    pub fn radiance(&self, d: Vec3) -> [f32; 3] {
        let (x, y, _) = self.pixel_of(d);
        self.texel(x, y)
    }

    /// Unoccluded diffuse irradiance from the upper hemisphere (`+Z`) onto a horizontal ground
    /// plane, in luminance units (`∫_{z>0} L(ω) cos(θ) dω`). Exact for piecewise-constant texels.
    pub fn sky_irradiance(&self) -> f64 {
        let (w, h) = (f64::from(self.width), f64::from(self.height));
        let half = PI * 0.5;
        let mut total = 0.0;
        for y in 0..self.height {
            let t0 = PI * f64::from(y) / h;
            if t0 >= half {
                break;
            }
            let t1 = (PI * f64::from(y + 1) / h).min(half);
            // ∫_{t0}^{t1} cos(t) sin(t) dt = (sin²(t1) - sin²(t0)) / 2, times dphi = 2π / W.
            let ring = (PI / w) * (t1.sin().powi(2) - t0.sin().powi(2));
            let row: f64 = (0..self.width).map(|x| f64::from(luminance(self.texel(x, y)))).sum();
            total += ring * row;
        }
        total
    }

    /// The brightest light in the upper hemisphere (`+Z`), found by integrating floor irradiance
    /// (`luminance * cos(θ) dω`) over a 20° cone so a dominant softbox or sun wins over a narrow
    /// grazing rim. `None` when the upper hemisphere is black.
    pub fn key_light(&self) -> Option<KeyLight> {
        const NA: usize = 32;
        const NE: usize = 8;
        const N: usize = NA * NE;
        let (w, h) = (f64::from(self.width), f64::from(self.height));
        let half = PI * 0.5;
        let mut bin_w = [0.0f64; N];
        let mut bin_cos_omega = [0.0f64; N];
        let mut bin_dir = [Vec3::ZERO; N];
        let mut total_w = 0.0f64;
        for y in 0..self.height {
            let t0 = PI * f64::from(y) / h;
            if t0 >= half {
                break;
            }
            let t1 = (PI * f64::from(y + 1) / h).min(half);
            let ring = (PI / w) * (t1.sin().powi(2) - t0.sin().powi(2));
            let theta = 0.5 * (t0 + t1);
            let ie = ((theta / half * NE as f64) as usize).min(NE - 1);
            let (st, ct) = (theta.sin(), theta.cos());
            for x in 0..self.width {
                let phi = 2.0 * PI * (f64::from(x) + 0.5) / w;
                let ia = ((f64::from(x) / w * NA as f64) as usize).min(NA - 1);
                let b = ie * NA + ia;
                let d = Vec3::new(st * phi.cos(), st * phi.sin(), ct);
                let wt = f64::from(luminance(self.texel(x, y))) * ring;
                bin_w[b] += wt;
                bin_cos_omega[b] += ring;
                bin_dir[b] += d * wt;
                total_w += wt;
            }
        }
        if total_w <= 0.0 || !total_w.is_finite() {
            return None;
        }
        let mut centre = [Vec3::Z; N];
        for ie in 0..NE {
            let theta = half * (ie as f64 + 0.5) / NE as f64;
            for ia in 0..NA {
                let phi = 2.0 * PI * (ia as f64 + 0.5) / NA as f64;
                let b = ie * NA + ia;
                centre[b] = bin_dir[b].normalized().unwrap_or_else(|| Vec3::new(theta.sin() * phi.cos(), theta.sin() * phi.sin(), theta.cos()));
            }
        }
        let cos_cone = 20f64.to_radians().cos();
        let mean_density = total_w / PI;
        let mut best = 0usize;
        let mut best_excess = f64::NEG_INFINITY;
        let mut best_cone_w = 0.0;
        let mut best_cone_cos_omega = 0.0;
        for i in 0..N {
            let mut cw = 0.0;
            let mut co = 0.0;
            for j in 0..N {
                if centre[i].dot(centre[j]) >= cos_cone {
                    cw += bin_w[j];
                    co += bin_cos_omega[j];
                }
            }
            let excess = cw - mean_density * co;
            if excess > best_excess || (excess == best_excess && cw > best_cone_w) {
                best = i;
                best_excess = excess;
                best_cone_w = cw;
                best_cone_cos_omega = co;
            }
        }
        // Centroid direction and angular spread of the light above the sky mean inside the winning cone.
        let mut dir_excess = Vec3::ZERO;
        let mut dir_all = Vec3::ZERO;
        for j in 0..N {
            if centre[best].dot(centre[j]) >= cos_cone {
                dir_all += bin_dir[j];
                let ex = (bin_w[j] - mean_density * bin_cos_omega[j]).max(0.0);
                dir_excess += centre[j] * ex;
            }
        }
        let direction = dir_excess.normalized().or_else(|| dir_all.normalized()).unwrap_or(Vec3::Z);
        let gain = if best_cone_cos_omega > 0.0 { (best_cone_w / best_cone_cos_omega) / mean_density } else { 1.0 };
        let concentration = (((gain - 1.0) / (gain + 3.0)).clamp(0.0, 1.0)) as f32;
        let (mut ang_ex, mut w_ex, mut ang_all, mut w_all) = (0.0, 0.0, 0.0, 0.0);
        for j in 0..N {
            if centre[best].dot(centre[j]) >= cos_cone {
                let angle = direction.dot(centre[j]).clamp(-1.0, 1.0).acos();
                let ex = (bin_w[j] - mean_density * bin_cos_omega[j]).max(0.0);
                ang_ex += ex * angle;
                w_ex += ex;
                ang_all += bin_w[j] * angle;
                w_all += bin_w[j];
            }
        }
        let spread = if w_ex > 0.0 && concentration > 0.15 {
            ang_ex / w_ex
        } else if w_all > 0.0 {
            ang_all / w_all
        } else {
            0.3
        };
        Some(KeyLight { direction, concentration, spread: spread.clamp(0.03, 0.40) as f32 })
    }

    /// The packed sampling tables.
    pub fn tables(&self) -> Result<Tables> {
        let (w, h) = (self.width as usize, self.height as usize);
        let mut data = reserve(w * h + h)?;
        let mut rows = reserve(h)?;
        let mut total = 0.0f64;
        for y in 0..self.height {
            let s = self.row_sin(y);
            let mut acc = 0.0f64;
            let start = data.len();
            for x in 0..self.width {
                let c = self.texel(x, y);
                acc += f64::from(luminance(c) * s);
                data.push([c[0], c[1], c[2], acc as f32]);
            }
            for t in data.get_mut(start..).unwrap_or_default() {
                t[3] = if acc > 0.0 { (f64::from(t[3]) / acc) as f32 } else { 0.0 };
            }
            // Rounding must never leave the last entry short of one.
            if let Some(last) = data.last_mut() {
                last[3] = 1.0;
            }
            rows.push(acc);
            total += acc;
        }
        let mut acc = 0.0f64;
        for row in &rows {
            acc += row;
            data.push([if total > 0.0 { (acc / total) as f32 } else { 0.0 }, *row as f32, 0.0, 0.0]);
        }
        if let Some(last) = data.last_mut() {
            last[0] = 1.0;
        }
        Ok(Tables { data, total: total as f32 })
    }

    /// Solid-angle pdf of [`Environment::sample`] producing direction `d`.
    pub fn pdf(&self, tables: &Tables, d: Vec3) -> f64 {
        if tables.total.is_nan() || tables.total <= 0.0 {
            return 0.0;
        }
        let (x, y, sin) = self.pixel_of(d);
        if sin < 1e-6 {
            return 0.0;
        }
        let f = f64::from(luminance(self.texel(x, y)) * self.row_sin(y));
        f / f64::from(tables.total) * f64::from(self.width) * f64::from(self.height) / (2.0 * PI * PI * sin)
    }

    /// A direction drawn proportionally to `luminance * sin(theta)` per pixel (uniform within
    /// it), with its solid-angle pdf; `None` when the map is black.
    pub fn sample(&self, tables: &Tables, u1: f64, u2: f64) -> Option<(Vec3, f64)> {
        if tables.total.is_nan() || tables.total <= 0.0 {
            return None;
        }
        let (w, h) = (self.width as usize, self.height as usize);
        let marginal = tables.data.get(w * h..)?;
        let y = search(marginal.len(), u1 as f32, |i| marginal.get(i).map_or(1.0, |m| m[0]));
        let (lo, hi) = (if y > 0 { marginal.get(y - 1).map_or(0.0, |m| m[0]) } else { 0.0 }, marginal.get(y).map_or(1.0, |m| m[0]));
        let fy = if hi > lo { ((u1 as f32 - lo) / (hi - lo)).clamp(0.0, 1.0) } else { 0.5 };
        let row = tables.data.get(y * w..(y + 1) * w)?;
        let x = search(row.len(), u2 as f32, |i| row.get(i).map_or(1.0, |t| t[3]));
        let (lo, hi) = (if x > 0 { row.get(x - 1).map_or(0.0, |t| t[3]) } else { 0.0 }, row.get(x).map_or(1.0, |t| t[3]));
        let fx = if hi > lo { ((u2 as f32 - lo) / (hi - lo)).clamp(0.0, 1.0) } else { 0.5 };
        let u = (x as f64 + f64::from(fx)) / w as f64;
        let v = (y as f64 + f64::from(fy)) / h as f64;
        let (theta, phi) = (v * PI, u * 2.0 * PI);
        let d = Vec3::new(theta.sin() * phi.cos(), theta.sin() * phi.sin(), theta.cos());
        let pdf = self.pdf(tables, d);
        (pdf > 0.0).then_some((d, pdf))
    }
}

/// The first index whose CDF value exceeds `u` (the last index if none does).
fn search(len: usize, u: f32, cdf: impl Fn(usize) -> f32) -> usize {
    let (mut lo, mut hi) = (0usize, len.saturating_sub(1));
    while lo < hi {
        let mid = (lo + hi) / 2;
        if cdf(mid) > u { hi = mid } else { lo = mid + 1 }
    }
    lo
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
    use crate::rng::Rng;

    fn integrate(f: impl Fn(Vec3) -> f64) -> f64 {
        let (nt, np) = (1024, 2048);
        let mut s = 0.0;
        for i in 0..nt {
            let theta = PI * (i as f64 + 0.5) / nt as f64;
            for j in 0..np {
                let phi = 2.0 * PI * (j as f64 + 0.5) / np as f64;
                s += f(Vec3::new(theta.sin() * phi.cos(), theta.sin() * phi.sin(), theta.cos())) * theta.sin();
            }
        }
        s * (PI / nt as f64) * (2.0 * PI / np as f64)
    }

    #[test]
    fn pdf_integrates_to_one_and_matches_samples() -> std::result::Result<(), String> {
        for env in [Environment::studio(), Environment::constant([1.0; 3]).got()?, {
            let mut px = vec![[0.0f32; 3]; 64 * 32];
            px[5 * 64 + 7] = [50.0, 10.0, 1.0];
            px[20 * 64 + 40] = [0.5, 0.5, 0.5];
            Environment::from_pixels(64, 32, px).got()?
        }] {
            let t = env.tables().got()?;
            let total = integrate(|d| env.pdf(&t, d));
            assert!((total - 1.0).abs() < 0.01, "pdf integral {total}");
            let mut rng = Rng::new(5, 0, 0);
            for _ in 0..20_000 {
                let (d, pdf) = env.sample(&t, rng.next_f64(), rng.next_f64()).got()?;
                assert!((d.len() - 1.0).abs() < 1e-9);
                let again = env.pdf(&t, d);
                assert!((pdf - again).abs() <= 1e-9 * again, "{pdf} vs {again}");
                assert!(luminance(env.radiance(d)) > 0.0, "samples never land on black pixels");
            }
        }
        Ok(())
    }

    /// Importance sampling estimates the environment's irradiance on an upward plane without
    /// bias: compare with quadrature.
    #[test]
    fn importance_sampled_irradiance_is_unbiased() -> std::result::Result<(), String> {
        let env = Environment::studio();
        let t = env.tables().got()?;
        let reference = integrate(|d| f64::from(luminance(env.radiance(d))) * d.z.max(0.0));
        let mut rng = Rng::new(11, 0, 0);
        let n = 400_000;
        let mut est = 0.0;
        for _ in 0..n {
            if let Some((d, pdf)) = env.sample(&t, rng.next_f64(), rng.next_f64()) {
                est += f64::from(luminance(env.radiance(d))) * d.z.max(0.0) / pdf;
            }
        }
        est /= f64::from(n);
        assert!((est - reference).abs() < 0.01 * reference, "{est} vs {reference}");
        Ok(())
    }

    #[test]
    fn hostile_maps_are_refused_and_black_maps_do_not_sample() -> std::result::Result<(), String> {
        assert!(Environment::from_pixels(0, 1, vec![]).is_err());
        assert!(Environment::from_pixels(2, 1, vec![[1.0; 3]]).is_err());
        assert!(Environment::from_pixels(1, 1, vec![[f32::NAN, 0.0, 0.0]]).is_err());
        assert!(Environment::from_pixels(1, 1, vec![[-1.0, 0.0, 0.0]]).is_err());
        assert!(Environment::from_pixels(MAX_WIDTH + 1, 1, vec![[0.0; 3]; MAX_WIDTH as usize + 1]).is_err());
        let black = Environment::constant([0.0; 3]).got()?;
        let t = black.tables().got()?;
        assert_eq!(t.total, 0.0);
        assert!(black.sample(&t, 0.5, 0.5).is_none());
        assert_eq!(black.pdf(&t, Vec3::Z), 0.0);
        Ok(())
    }

    /// Every preset builds, is finite and non-negative, is importance-sampleable, and the
    /// presets differ as designed: the softbox's room is darker than the studio's and its
    /// contrast (peak over median) far higher; the dark stage is darkest; overcast is even.
    #[test]
    fn the_lighting_presets_are_valid_and_differ_as_designed() -> std::result::Result<(), String> {
        let stats = |e: &Environment| {
            let lum: Vec<f32> = e.pixels.iter().map(|p| 0.2126 * p[0] + 0.7152 * p[1] + 0.0722 * p[2]).collect();
            let mut sorted = lum.clone();
            sorted.sort_by(f32::total_cmp);
            (sorted[sorted.len() / 2], sorted[sorted.len() - 1])
        };
        let mut median = std::collections::BTreeMap::new();
        for name in Environment::PRESETS {
            let e = Environment::preset(name).got()?;
            assert!(e.pixels.iter().all(|p| p.iter().all(|c| c.is_finite() && *c >= 0.0)), "{name}");
            assert!(e.tables().is_ok(), "{name} can be importance sampled");
            median.insert(name, stats(&e));
        }
        assert!(Environment::preset("nope").is_none());
        let (studio, softbox, dark, overcast) = (median["studio"], median["softbox"], median["dark"], median["overcast"]);
        let contrast = |(median, peak): (f32, f32)| peak / median;
        assert!(
            softbox.0 < studio.0 && contrast(softbox) > 3.0 * contrast(studio),
            "softbox: a darker room, much more contrast ({softbox:?} vs {studio:?})"
        );
        assert!(dark.0 < softbox.0, "the dark stage is darkest");
        assert!(overcast.1 / overcast.0 < 3.0, "overcast is even: {overcast:?}");
        Ok(())
    }

    /// Sky irradiance is π for unit radiance; key_light finds the sunset sun and dark key light,
    /// while overcast reads nearly unconcentrated and overhead.
    #[test]
    fn sky_irradiance_and_key_light_describe_each_preset() -> std::result::Result<(), String> {
        let unit = Environment::constant([1.0; 3]).got()?;
        assert!((unit.sky_irradiance() - PI).abs() < 1e-9, "unit sky irradiance: {}", unit.sky_irradiance());
        let black = Environment::constant([0.0; 3]).got()?;
        assert_eq!(black.sky_irradiance(), 0.0);
        assert!(black.key_light().is_none());

        let sunset = Environment::preset("sunset").got()?.key_light().got()?;
        let sun_dir = Vec3::new(1.0, -0.4, 0.12).normalized().got()?;
        assert!(sunset.direction.dot(sun_dir) > 0.99, "sunset key {sunset:?} vs sun {sun_dir:?}");
        assert!(sunset.concentration > 0.5, "sunset should be concentrated: {sunset:?}");

        let dark = Environment::preset("dark").got()?.key_light().got()?;
        let dark_key = Vec3::new(1.0, -1.0, 0.8).normalized().got()?;
        assert!(dark.direction.dot(dark_key) > 0.96, "dark key {dark:?} vs key {dark_key:?}");
        assert!(dark.concentration > 0.4, "dark should be concentrated: {dark:?}");

        let overcast = Environment::preset("overcast").got()?.key_light().got()?;
        assert!(overcast.direction.z > 0.85, "overcast should be overhead: {overcast:?}");
        assert!(overcast.concentration < 0.15, "overcast should be nearly even: {overcast:?}");
        assert!(sunset.spread < overcast.spread, "sunset sharper than overcast: {sunset:?} vs {overcast:?}");

        let studio = Environment::preset("studio").got()?.key_light().got()?;
        assert!(studio.direction.z > 0.3 && studio.concentration > overcast.concentration, "studio {studio:?}");
        Ok(())
    }
}
