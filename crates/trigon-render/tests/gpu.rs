//! GPU smoke tests: the furnace, BRDF agreement with the CPU mirror, determinism, and the
//! executor through the render job host. They skip (with a note) on a machine without a GPU
//! adapter; `SOLIDCRAFT_REQUIRE_GPU=1` makes a missing adapter a failure.

use std::f64::consts::PI;
use std::sync::{Arc, OnceLock};

use cad_values::Vec3;
#[allow(unused_imports)]
use solidcraft_geom::prelude::*;
use solidcraft_geom::{Aabb3, Mesh};
use solidcraft_render::job::{CpuHost, ImageRequest, JobHandle, JobId, JobOptions, Phase};
use solidcraft_render::{ProductMesh, ProductScene};
use solidcraft_viewport::surface::OpaqueSurface;
use solidcraft_viewport::{Camera, StandardView};
use trigon_render::bsdf::Bsdf;
use trigon_render::env::Environment;
use trigon_render::executor::PathTraceExecutor;
use trigon_render::gpu::{Gpu, Settings, Tracer};
use trigon_render::scene::{FlatScene, Material, Texture, Triangle};
use trigon_render::{bvh, scene};

/// The GPU, or none (the test skips); with TRIGON_REQUIRE_GPU set, no GPU fails the test.
fn gpu() -> Result<Option<Arc<Gpu>>, String> {
    static GPU: OnceLock<Result<Arc<Gpu>, String>> = OnceLock::new();
    match GPU.get_or_init(|| Gpu::headless().map(Arc::new).map_err(|e| e.to_string())) {
        Ok(g) => {
            eprintln!("GPU: {}", g.adapter_name());
            Ok(Some(g.clone()))
        }
        Err(e) if std::env::var_os("TRIGON_REQUIRE_GPU").is_some() => Err(format!("a GPU is required here: {e}")),
        Err(e) => {
            eprintln!("skipping: {e}");
            Ok(None)
        }
    }
}

/// A UV sphere of radius `r` about `c`, with exact normals.
fn sphere(c: Vec3, r: f64, stacks: u32, slices: u32) -> Mesh {
    let mut m = Mesh::default();
    for i in 0..=stacks {
        let theta = PI * f64::from(i) / f64::from(stacks);
        for j in 0..=slices {
            let phi = 2.0 * PI * f64::from(j) / f64::from(slices);
            let n = Vec3::new(theta.sin() * phi.cos(), theta.sin() * phi.sin(), theta.cos());
            m.positions.push(c + n * r);
            m.normals.push(n);
        }
    }
    let row = slices + 1;
    for i in 0..stacks {
        for j in 0..slices {
            let (a, b, cc, d) = (i * row + j, i * row + j + 1, (i + 1) * row + j, (i + 1) * row + j + 1);
            m.triangles.push([a, cc, b]);
            m.triangles.push([b, cc, d]);
            m.tri_face.extend([0, 0]);
        }
    }
    m
}

/// A box with flat faces.
fn cuboid(lo: Vec3, hi: Vec3) -> Mesh {
    let mut m = Mesh::default();
    let faces = [
        (Vec3::X, [Vec3::new(hi.x, lo.y, lo.z), Vec3::new(hi.x, hi.y, lo.z), Vec3::new(hi.x, hi.y, hi.z), Vec3::new(hi.x, lo.y, hi.z)]),
        (-Vec3::X, [Vec3::new(lo.x, lo.y, lo.z), Vec3::new(lo.x, lo.y, hi.z), Vec3::new(lo.x, hi.y, hi.z), Vec3::new(lo.x, hi.y, lo.z)]),
        (Vec3::Y, [Vec3::new(lo.x, hi.y, lo.z), Vec3::new(lo.x, hi.y, hi.z), Vec3::new(hi.x, hi.y, hi.z), Vec3::new(hi.x, hi.y, lo.z)]),
        (-Vec3::Y, [Vec3::new(lo.x, lo.y, lo.z), Vec3::new(hi.x, lo.y, lo.z), Vec3::new(hi.x, lo.y, hi.z), Vec3::new(lo.x, lo.y, hi.z)]),
        (Vec3::Z, [Vec3::new(lo.x, lo.y, hi.z), Vec3::new(hi.x, lo.y, hi.z), Vec3::new(hi.x, hi.y, hi.z), Vec3::new(lo.x, hi.y, hi.z)]),
        (-Vec3::Z, [Vec3::new(lo.x, lo.y, lo.z), Vec3::new(lo.x, hi.y, lo.z), Vec3::new(hi.x, hi.y, lo.z), Vec3::new(hi.x, lo.y, lo.z)]),
    ];
    for (f, (n, q)) in faces.iter().enumerate() {
        let base = m.positions.len() as u32;
        m.positions.extend_from_slice(q);
        m.normals.extend([*n; 4]);
        m.triangles.push([base, base + 1, base + 2]);
        m.triangles.push([base, base + 2, base + 3]);
        m.tri_face.extend([f as u32, f as u32]);
    }
    m
}

/// Flat scene of `meshes`, all with material `m` (bypassing product looks).
fn flat(meshes: &[Mesh], m: Material) -> FlatScene {
    let mut s = FlatScene { materials: vec![m], ..Default::default() };
    let mut lo = Vec3::new(f64::MAX, f64::MAX, f64::MAX);
    let mut hi = -lo;
    for mesh in meshes {
        for p in &mesh.positions {
            lo = Vec3::new(lo.x.min(p.x), lo.y.min(p.y), lo.z.min(p.z));
            hi = Vec3::new(hi.x.max(p.x), hi.y.max(p.y), hi.z.max(p.z));
        }
        for t in &mesh.triangles {
            let v = t.map(|i| mesh.positions[i as usize]).map(|p| [p.x as f32, p.y as f32, p.z as f32]);
            let n = t.map(|i| mesh.normals[i as usize]).map(|p| [p.x as f32, p.y as f32, p.z as f32]);
            s.triangles.push(Triangle { v, n, material: 0 });
        }
    }
    s.extent = (hi.x - lo.x).max(hi.y - lo.y).max(hi.z - lo.z);
    s
}

fn ortho(view: StandardView, distance: f64) -> Camera {
    let mut c = Camera { fov: 0.0, distance, ..Default::default() };
    c.set_view(view);
    c
}

fn render(gpu: &Arc<Gpu>, scene: &FlatScene, env: &Environment, settings: Settings, samples: u32) -> Result<Vec<[f32; 4]>, String> {
    let bvh = bvh::build(&scene.triangles, &|| false).got()?;
    let mut t = Tracer::new(gpu.clone(), scene, &bvh, env, settings).got()?;
    t.sample(samples).got()?;
    assert_eq!(t.samples(), samples);
    t.radiance().got()
}

fn covered_mean(px: &[[f32; 4]]) -> (f64, usize) {
    let full: Vec<_> = px.iter().filter(|p| p[3] >= 1.0).collect();
    let mean = full.iter().map(|p| f64::from(p[0] + p[1] + p[2]) / 3.0).sum::<f64>() / full.len().max(1) as f64;
    (mean, full.len())
}

/// Images are read back from several threads at once (the live ray trace beside a render): any
/// thread's wait on the device can be the one that finishes another's read.
#[test]
fn images_are_read_back_from_several_threads_at_once() -> Result<(), String> {
    let Some(gpu) = gpu()? else { return Ok(()) };
    let scene = flat(&[cuboid(Vec3::new(-5.0, -5.0, -5.0), Vec3::new(5.0, 5.0, 5.0))], Material::lambertian([0.5; 3]));
    let env = Environment::constant([1.0; 3]).got()?;
    let settings = Settings { camera: ortho(StandardView::Iso, 30.0), width: 16, height: 16, max_bounces: 1, ..Default::default() };
    let bvh = bvh::build(&scene.triangles, &|| false).got()?;
    let read = || -> Result<(), String> {
        let mut t = Tracer::new(gpu.clone(), &scene, &bvh, &env, settings.clone()).got()?;
        t.sample(1).got()?;
        (0..200).try_for_each(|_| t.radiance().got().map(drop))
    };
    std::thread::scope(|s| {
        let all: Vec<_> = (0..8).map(|_| s.spawn(read)).collect();
        all.into_iter().try_for_each(|t| t.join().map_err(|_| "a thread panicked".to_owned())?)
    })
}

/// White Lambertian geometry under a uniform white environment reflects exactly the incident
/// radiance, after any number of bounces: every covered pixel converges to 1. A sphere resting
/// in a box corner (concave, so light bounces between them) tests transport, traversal,
/// next-event estimation with MIS, and Russian roulette together; BSDF-only sampling must
/// agree.
#[test]
fn white_furnace_converges_to_the_environment_radiance() -> Result<(), String> {
    let Some(gpu) = gpu()? else { return Ok(()) };
    let scene = flat(
        &[
            sphere(Vec3::new(0.0, 0.0, 6.0), 6.0, 32, 64),
            cuboid(Vec3::new(-12.0, -12.0, -2.0), Vec3::new(12.0, 12.0, 0.0)),
            cuboid(Vec3::new(-12.0, 4.0, 0.0), Vec3::new(12.0, 6.0, 14.0)),
        ],
        Material::lambertian([1.0; 3]),
    );
    let env = Environment::constant([1.0; 3]).got()?;
    for next_event in [true, false] {
        let settings = Settings { camera: ortho(StandardView::Iso, 60.0), width: 48, height: 48, max_bounces: 64, next_event, ..Default::default() };
        let t0 = std::time::Instant::now();
        let px = render(&gpu, &scene, &env, settings, 256)?;
        let (mean, n) = covered_mean(&px);
        eprintln!("furnace (NEE {next_event}): mean {mean:.4} over {n} covered pixels, {:?}", t0.elapsed());
        assert!(n > 400, "the scene covers the image ({n})");
        assert!((mean - 1.0).abs() < 0.02, "furnace mean {mean}");
        let worst = px.iter().filter(|p| p[3] >= 1.0).map(|p| (f64::from(p[0]) - 1.0).abs()).fold(0.0, f64::max);
        assert!(worst < 0.35, "per-pixel noise at 256 spp ({worst})");
        assert!(px.iter().all(|p| p.iter().all(|c| c.is_finite() && *c >= 0.0)));
    }
    Ok(())
}

/// The shader's BRDF, sampling and environment estimator agree with the CPU mirror: a convex
/// sphere under a uniform environment shows, at its centre (seen head-on by an orthographic
/// camera), exactly the directional albedo of its look at normal incidence.
#[test]
fn centre_of_a_sphere_shows_the_cpu_directional_albedo() -> Result<(), String> {
    let Some(gpu) = gpu()? else { return Ok(()) };
    let env = Environment::constant([1.0; 3]).got()?;
    for (base, metallic, roughness) in [(0.8f32, 0.0f32, 0.5f32), (0.9, 1.0, 0.3), (0.6, 0.5, 0.8)] {
        let m = Material { base_color: [base; 3], opacity: 1.0, metallic, roughness, ior: 1.5, lambertian: false, ..Default::default() };
        let scene = flat(&[sphere(Vec3::ZERO, 10.0, 64, 128)], m);
        let settings = Settings { camera: ortho(StandardView::Front, 30.0), width: 33, height: 33, max_bounces: 4, ..Default::default() };
        let px = render(&gpu, &scene, &env, settings, 2048)?;
        let mut centre = 0.0;
        for y in 15..18 {
            for x in 15..18 {
                centre += f64::from(px[y * 33 + x][0]);
            }
        }
        centre /= 9.0;
        // Quadrature of f cos over the hemisphere at normal incidence.
        let bsdf = Bsdf::new(&m);
        let (nt, np) = (1024, 256);
        let mut albedo = 0.0;
        for i in 0..nt {
            let mu = (i as f64 + 0.5) / nt as f64;
            for j in 0..np {
                let phi = 2.0 * PI * (j as f64 + 0.5) / np as f64;
                let s = (1.0 - mu * mu).sqrt();
                albedo += bsdf.eval(Vec3::Z, Vec3::new(s * phi.cos(), s * phi.sin(), mu)).x * mu;
            }
        }
        albedo *= 2.0 * PI / (nt * np) as f64;
        eprintln!("m={metallic} r={roughness}: GPU centre {centre:.4}, CPU albedo {albedo:.4}");
        assert!((centre - albedo).abs() < 0.02 * albedo.max(0.1), "GPU {centre} vs CPU {albedo}");
    }
    Ok(())
}

#[test]
fn the_same_seed_renders_the_same_image() -> Result<(), String> {
    let Some(gpu) = gpu()? else { return Ok(()) };
    let scene = flat(&[sphere(Vec3::ZERO, 10.0, 16, 32)], Material::from_surface(OpaqueSurface::new(Vec3::new(0.7, 0.4, 0.2), 0.3, 0.4, 1.5).got()?));
    let env = Environment::studio();
    let settings = Settings { camera: ortho(StandardView::Iso, 30.0), width: 40, height: 30, ..Default::default() };
    let a = render(&gpu, &scene, &env, settings.clone(), 8)?;
    let b = render(&gpu, &scene, &env, settings.clone(), 8)?;
    assert_eq!(a, b);
    let c = render(&gpu, &scene, &env, Settings { seed: 1, ..settings }, 8)?;
    assert_ne!(a, c);
    Ok(())
}

fn product() -> Result<ProductScene, String> {
    let gold = OpaqueSurface::new(Vec3::new(0.9, 0.6, 0.2), 1.0, 0.3, 1.5).got()?;
    let meshes = vec![
        ProductMesh {
            name: "Ball".into(),
            mesh: Arc::new(sphere(Vec3::new(0.0, 0.0, 10.0), 10.0, 24, 48)),
            color: [200, 150, 60],
            opacity: 1.0,
            surface: Some(gold),
            transmission: None,
            faces: Vec::new(),
        },
        ProductMesh {
            name: "Base".into(),
            mesh: Arc::new(cuboid(Vec3::new(-30.0, -30.0, -4.0), Vec3::new(30.0, 30.0, 0.0))),
            color: [180, 185, 190],
            opacity: 1.0,
            surface: None,
            transmission: None,
            faces: Vec::new(),
        },
    ];
    let bounds = meshes.iter().fold(Aabb3::EMPTY, |b, m| b.union(&m.mesh.as_ref().bounds()));
    Ok(ProductScene { meshes, bounds })
}

fn request() -> ImageRequest {
    let mut camera = Camera { fov: 0.6, ..Default::default() };
    camera.set_view(StandardView::Iso);
    camera.fit(&solidcraft_render::view_bounds(&product().map_or(Aabb3::EMPTY, |p| p.bounds)));
    ImageRequest {
        studio_weights: None,
        environment: None,
        textures: None,
        integrator: Default::default(),
        raytrace: None,
        camera,
        width: 96,
        height: 64,
        background: [0, 0, 0],
        transparent_background: false,
    }
}

fn options(samples: u32) -> JobOptions {
    JobOptions { samples, ..Default::default() }
}

/// Wait for `job` to end, at most a minute; its phase then.
fn wait(job: &JobHandle) -> Result<Phase, String> {
    let started = std::time::Instant::now();
    loop {
        // A wait that runs out says so as an error; the status is read either way.
        let _ = job.wait_timeout(std::time::Duration::from_millis(50));
        let status = job.status().got()?;
        if status.progress.phase.terminal() || started.elapsed() > std::time::Duration::from_secs(60) {
            return Ok(status.progress.phase);
        }
    }
}

/// The executor runs through the render job host and its job protocol: a host of its own
/// (`ImageHost::with_executor`, as `Session::register_render_job_host` takes it) renders a PNG
/// with `gpu-pathtrace`, and publishes the image so far at its scheduled passes while it clears.
#[test]
fn executor_renders_a_png_through_the_job_host() -> Result<(), String> {
    let Some(gpu) = gpu()? else { return Ok(()) };
    let host = CpuHost::with_executor(Arc::new(PathTraceExecutor::new(gpu))).got()?;
    assert_eq!(host.descriptor().got()?.id.as_str(), "gpu-pathtrace");
    let job = host.submit_with_options(JobId { session: 1, serial: 1, generation: 1 }, 1, product()?, request(), options(16)).got()?;
    assert_eq!(job.status().got()?.resolved.executor.as_str(), "gpu-pathtrace");
    let mut seen = Vec::new();
    // As a fraction: the host counts pixel-samples when it publishes the image so far, the
    // executor samples per pixel otherwise.
    let mut last = 0.0;
    let started = std::time::Instant::now();
    loop {
        let _ = job.wait_timeout(std::time::Duration::from_millis(5));
        let status = job.status().got()?;
        let p = status.progress;
        let fraction = p.done as f64 / p.total.max(1) as f64;
        assert!(fraction >= last || p.phase != Phase::Running, "progress does not go back: {last} then {p:?}");
        if p.phase == Phase::Running {
            last = fraction;
        }
        if let Some(preview) = job.preview().got()? {
            assert_eq!((preview.info.frame.width, preview.info.frame.height), (96, 64), "a whole image so far");
            if !seen.contains(&preview.info.samples_per_pixel) {
                seen.push(preview.info.samples_per_pixel);
            }
        }
        if p.phase.terminal() || started.elapsed() > std::time::Duration::from_secs(60) {
            break;
        }
    }
    let status = job.status().got()?;
    assert_eq!(status.progress.phase, Phase::Completed, "{:?}", status.error);
    // The image so far is published at a quarter and half of the samples (the host may have
    // been asked too late to see the first: never a pass off the schedule).
    assert!(seen.iter().all(|spp| [4, 8].contains(spp)), "{seen:?}");
    let frame = job.frame().got()?.got()?;
    assert_eq!(frame.info.executor.as_str(), "gpu-pathtrace");
    let img = image::load_from_memory(frame.png()).got()?.to_rgba8();
    assert_eq!(img.dimensions(), (96, 64));
    // The gold ball is lit: its centre is neither background nor black.
    let c = img.get_pixel(48, 26).0;
    assert!(c[0] > 40 && c[0] > c[2], "{c:?}");
    Ok(())
}

#[test]
fn limits_and_cancellation_are_errors_not_crashes() -> Result<(), String> {
    let Some(gpu) = gpu()? else { return Ok(()) };
    let host = CpuHost::with_executor(Arc::new(PathTraceExecutor::new(gpu.clone()))).got()?;
    let mut big = request();
    big.width = 4096;
    big.height = 4096;
    assert!(host.admit(&product()?, &big, options(16)).is_err(), "over the pixel limit");
    assert!(host.admit(&product()?, &request(), options(70_000)).is_err());
    assert!(host.admit(&product()?, &request(), JobOptions { exposure_ev: f64::NAN, ..options(4) }).is_err());
    // Cancel mid-render: the job ends cancelled, publishes nothing, and the host keeps working.
    let job = host.submit_with_options(JobId { session: 2, serial: 1, generation: 1 }, 1, product()?, request(), options(4000)).got()?;
    job.cancel().got()?;
    assert_eq!(wait(&job)?, Phase::Cancelled);
    assert!(job.frame().got()?.is_none());
    // An executor without a device is listed as unavailable and never selected.
    let none = CpuHost::with_executor(Arc::new(PathTraceExecutor::unavailable("no adapter in this test"))).got()?;
    assert!(none.submit_with_options(JobId { session: 3, serial: 1, generation: 1 }, 1, product()?, request(), options(4)).is_err());
    let _ = scene::MAX_TRIANGLES;
    Ok(())
}

/// A few-sample render, denoised, is much closer to the converged image than the same samples
/// undenoised, and as bright: a sphere in a box corner under the studio (shadows, creases and
/// bounced light to keep).
#[test]
fn a_denoised_few_sample_render_is_closer_to_the_converged_one() -> Result<(), String> {
    let Some(gpu) = gpu()? else { return Ok(()) };
    let m = Material::from_surface(OpaqueSurface::new(Vec3::new(0.7, 0.6, 0.5), 0.0, 0.6, 1.5).got()?);
    let scene = flat(
        &[
            sphere(Vec3::new(0.0, 0.0, 8.0), 8.0, 48, 96),
            cuboid(Vec3::new(-30.0, -30.0, -2.0), Vec3::new(30.0, 30.0, 0.0)),
            cuboid(Vec3::new(-30.0, 12.0, 0.0), Vec3::new(30.0, 14.0, 30.0)),
        ],
        m,
    );
    let env = Environment::studio();
    let settings = Settings { camera: ortho(StandardView::Iso, 80.0), width: 96, height: 72, ..Default::default() };
    let bvh = bvh::build(&scene.triangles, &|| false).got()?;
    let take = |samples: u32, seed: u32, denoise: bool| -> Result<Vec<[f32; 4]>, String> {
        let mut t = Tracer::new(gpu.clone(), &scene, &bvh, &env, Settings { seed, denoise, ..settings.clone() }).got()?;
        t.sample(samples).got()?;
        if denoise {
            t.denoise().got()?;
        }
        t.radiance().got()
    };
    let truth = take(1024, 7, false)?;
    let noisy = take(4, 1, false)?;
    let clean = take(4, 1, true)?;
    let compare = |img: &[[f32; 4]]| {
        let (mut se, mut sum, mut sum_truth, mut n) = (0.0f64, 0.0f64, 0.0f64, 0usize);
        for (a, b) in img.iter().zip(&truth) {
            if a[3] >= 1.0 && b[3] >= 1.0 {
                for k in 0..3 {
                    let (x, y) = (f64::from(a[k].min(4.0)), f64::from(b[k].min(4.0)));
                    se += (x - y).powi(2);
                    sum += x;
                    sum_truth += y;
                }
                n += 3;
            }
        }
        ((se / n.max(1) as f64).sqrt(), sum / n.max(1) as f64, sum_truth / n.max(1) as f64)
    };
    let (noisy_err, noisy_mean, _) = compare(&noisy);
    eprintln!("4 spp mean {noisy_mean:.4}");
    let (clean_err, mean, mean_truth) = compare(&clean);
    eprintln!("4 spp error {noisy_err:.4}, denoised {clean_err:.4}; mean {mean:.4} vs converged {mean_truth:.4}");
    assert!(clean_err < noisy_err * 0.5, "denoising halves the error at least: {noisy_err} → {clean_err}");
    assert!((mean - mean_truth).abs() < 0.02 * mean_truth, "and keeps the brightness: {mean} vs {mean_truth}");
    Ok(())
}

/// A test's way to take a value or fail with why (Trigon's lints forbid unwrap()).
trait Got<T> {
    fn got(self) -> Result<T, String>;
}
impl<T, E: std::fmt::Debug> Got<T> for Result<T, E> {
    fn got(self) -> Result<T, String> {
        self.map_err(|e| format!("{e:?}"))
    }
}
impl<T> Got<T> for Option<T> {
    fn got(self) -> Result<T, String> {
        self.ok_or_else(|| "nothing there".to_string())
    }
}

/// Clear glass in a uniform white environment neither absorbs nor emits: every ray that
/// reflects or refracts still sees the same white, so the sphere vanishes into the furnace
/// (all covered pixels 1). Polished glass is exact; rough glass's microfacet refraction is held
/// to a looser bound.
#[test]
fn clear_glass_vanishes_in_a_white_furnace() -> Result<(), String> {
    let Some(gpu) = gpu()? else { return Ok(()) };
    let env = Environment::constant([1.0; 3]).got()?;
    for (roughness, tolerance) in [(0.0f32, 0.02), (0.3, 0.05)] {
        let glass = Material { base_color: [1.0; 3], roughness, ior: 1.52, transmission: 1.0, ..Default::default() };
        let scene = flat(&[sphere(Vec3::ZERO, 10.0, 48, 96)], glass);
        let settings = Settings { camera: ortho(StandardView::Front, 30.0), width: 32, height: 32, max_bounces: 32, ..Default::default() };
        let px = render(&gpu, &scene, &env, settings, 512)?;
        let (mean, n) = covered_mean(&px);
        eprintln!("glass r={roughness}: mean {mean:.4} over {n} pixels");
        assert!(n > 100, "the sphere covers pixels");
        assert!((mean - 1.0).abs() < tolerance, "roughness {roughness}: {mean}");
    }
    Ok(())
}

/// A clearcoat adds reflection without making light: a white base coated is no brighter than
/// the furnace (1) and no darker than uncoated.
#[test]
fn clearcoat_keeps_energy_in_a_white_furnace() -> Result<(), String> {
    let Some(gpu) = gpu()? else { return Ok(()) };
    let env = Environment::constant([1.0; 3]).got()?;
    let base = Material { base_color: [0.9; 3], roughness: 0.6, ..Default::default() };
    let settings = Settings { camera: ortho(StandardView::Front, 30.0), width: 32, height: 32, max_bounces: 0, ..Default::default() };
    let plain = covered_mean(&render(&gpu, &flat(&[sphere(Vec3::ZERO, 10.0, 48, 96)], base), &env, settings.clone(), 512)?).0;
    let coated_m = Material { clearcoat: 1.0, clearcoat_roughness: 0.05, ..base };
    let coated = covered_mean(&render(&gpu, &flat(&[sphere(Vec3::ZERO, 10.0, 48, 96)], coated_m), &env, settings, 512)?).0;
    eprintln!("furnace: plain {plain:.4}, coated {coated:.4}");
    assert!(coated <= 1.01, "no light made: {coated}");
    assert!(coated >= plain - 0.01, "the coat adds its reflection: {plain} → {coated}");
    Ok(())
}

/// A glowing surface shows its emission where nothing lights it.
#[test]
fn an_emissive_surface_shows_its_light_in_the_dark() -> Result<(), String> {
    let Some(gpu) = gpu()? else { return Ok(()) };
    let env = Environment::constant([0.0; 3]).got()?;
    let lamp = Material { base_color: [0.5; 3], emission: [2.0, 1.0, 0.5], ..Default::default() };
    let settings = Settings { camera: ortho(StandardView::Front, 30.0), width: 16, height: 16, max_bounces: 2, ..Default::default() };
    let px = render(&gpu, &flat(&[sphere(Vec3::ZERO, 10.0, 32, 64)], lamp), &env, settings, 4)?;
    let centre = px[8 * 16 + 8];
    assert!((centre[0] - 2.0).abs() < 1e-3 && (centre[1] - 1.0).abs() < 1e-3 && (centre[2] - 0.5).abs() < 1e-3, "{centre:?}");
    Ok(())
}

/// Direct lighting alone (no bounce after the first hit) is the whole direct lighting: a convex
/// white Lambertian sphere in a white furnace sees nothing but the environment, so it is 1 with
/// any bounce limit, 0 included. (The last vertex's light used to be split by MIS with a BSDF
/// ray that was never traced.)
#[test]
fn direct_light_at_the_last_bounce_is_whole() -> Result<(), String> {
    let Some(gpu) = gpu()? else { return Ok(()) };
    let env = Environment::constant([1.0; 3]).got()?;
    for max_bounces in [0u32, 1, 3] {
        let settings = Settings { camera: ortho(StandardView::Front, 30.0), width: 32, height: 32, max_bounces, ..Default::default() };
        let px = render(&gpu, &flat(&[sphere(Vec3::ZERO, 10.0, 48, 96)], Material::lambertian([1.0; 3])), &env, settings, 256)?;
        let (mean, _) = covered_mean(&px);
        eprintln!("convex furnace, {max_bounces} bounces: {mean:.4}");
        assert!((mean - 1.0).abs() < 0.02, "{max_bounces} bounces: {mean}");
    }
    Ok(())
}

/// Runs a job to completion and returns its image.
fn finish(job: &JobHandle) -> Result<image::RgbaImage, String> {
    let phase = wait(job)?;
    assert_eq!(phase, Phase::Completed, "{:?}", job.status().got()?.error);
    let frame = job.frame().got()?.got()?;
    Ok(image::load_from_memory(frame.png()).got()?.to_rgba8())
}

/// A job renders the design with Trigon's materials over SolidCraft's: the gold ball becomes
/// black plastic when Trigon says so. Looks are taken when the job starts: changing them later
/// doesn't change the job.
#[test]
fn a_render_uses_trigons_materials_as_they_were_when_it_started() -> Result<(), String> {
    let Some(gpu) = gpu()? else { return Ok(()) };
    let looks = trigon_render::executor::Looks::default();
    let host = CpuHost::with_executor(Arc::new(PathTraceExecutor::new(gpu).with_looks(looks.clone()))).got()?;
    let id = |serial| JobId { session: 9, serial, generation: serial };
    let gold = host.submit_with_options(id(1), 1, product()?, request(), options(8)).got()?;
    let gold_px = finish(&gold)?.get_pixel(48, 26).0;
    assert!(gold_px[0] > 40 && gold_px[0] > gold_px[2], "SolidCraft's gold: {gold_px:?}");

    let lib = trigon_studio::material::library();
    let black = lib.iter().find(|m| m.id == "plastic-black-matte").cloned().got()?;
    let mut studio = trigon_studio::Studio { materials: vec![black], ..Default::default() };
    studio.assign(trigon_studio::Target::Body { body: "Ball".into() }, "plastic-black-matte");
    *looks.write().map_err(|e| e.to_string())? = Some(studio);
    let black_job = host.submit_with_options(id(2), 1, product()?, request(), options(8)).got()?;
    // The host's worker starts the job; once it has, changing the looks doesn't change it.
    let started = std::time::Instant::now();
    while black_job.status().got()?.progress.phase == Phase::Queued && started.elapsed() < std::time::Duration::from_secs(30) {
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
    *looks.write().map_err(|e| e.to_string())? = None;
    let black_px = finish(&black_job)?.get_pixel(48, 26).0;
    // Black plastic still reflects the bright studio a little (a dielectric's ~4 %): a neutral
    // grey, far darker than the gold.
    let neutral = black_px[0].abs_diff(black_px[2]) < 10 && black_px[0].abs_diff(black_px[1]) < 10;
    assert!(neutral && u32::from(black_px[0]) * 2 < u32::from(gold_px[0]), "Trigon's black plastic: {black_px:?} vs gold {gold_px:?}");
    Ok(())
}

/// A Trigon scene lights the render with its preset and shows its background: the same ball is
/// far brighter under overcast daylight than on the dark stage, and the corner is the scene's
/// background colour.
#[test]
fn a_render_is_lit_and_backed_by_its_trigon_scene() -> Result<(), String> {
    let Some(gpu) = gpu()? else { return Ok(()) };
    let looks = trigon_render::executor::Looks::default();
    let host = CpuHost::with_executor(Arc::new(PathTraceExecutor::new(gpu).with_looks(looks.clone()))).got()?;
    let mut brightness = Vec::new();
    for (serial, preset) in [(1u64, "dark"), (2, "overcast")] {
        let scene = trigon_studio::Scene {
            name: preset.into(),
            lighting: trigon_studio::Lighting { preset: preset.into(), intensity: 1.0, rotation_deg: 0.0, custom: None },
            background: trigon_studio::Background::Color { color: [0.2, 0.4, 0.6] },
            ..Default::default()
        };
        *looks.write().map_err(|e| e.to_string())? = Some(trigon_studio::Studio { scenes: vec![scene], ..Default::default() });
        let job = host.submit_with_options(JobId { session: 7, serial, generation: serial }, 1, product()?, request(), options(8)).got()?;
        let img = finish(&job)?;
        let ball = img.get_pixel(48, 26).0;
        brightness.push(u32::from(ball[0]) + u32::from(ball[1]) + u32::from(ball[2]));
        let corner = img.get_pixel(1, 1).0;
        assert!(corner[0].abs_diff(124) <= 2 && corner[1].abs_diff(170) <= 2 && corner[2].abs_diff(203) <= 2, "{preset} background: {corner:?}");
    }
    eprintln!("ball brightness: dark {} vs overcast {}", brightness[0], brightness[1]);
    assert!(brightness[1] > 3 * brightness[0].max(1), "overcast lights the ball far more than the dark stage: {brightness:?}");
    Ok(())
}

/// The mean of the pixels in the centre `half`-pixel square of a `w`-wide render, and their
/// spread (standard deviation), by the red channel.
fn centre_stats(px: &[[f32; 4]], w: usize, half: usize) -> (f64, f64) {
    let c = w / 2;
    let vals: Vec<f64> =
        (c - half..c + half).flat_map(|y| (c - half..c + half).map(move |x| (y, x))).map(|(y, x)| f64::from(px[y * w + x][0])).collect();
    let mean = vals.iter().sum::<f64>() / vals.len() as f64;
    let var = vals.iter().map(|v| (v - mean) * (v - mean)).sum::<f64>() / vals.len() as f64;
    (mean, var.sqrt())
}

/// Noise varies a plate's colour from place to place about the material's own colour: under a
/// uniform environment a white-furnace Lambertian plate shows its albedo, so the picture is the
/// texture itself.
#[test]
fn noise_varies_the_colour_about_its_mean() -> Result<(), String> {
    let Some(gpu) = gpu()? else { return Ok(()) };
    let env = Environment::constant([1.0; 3]).got()?;
    let plate = cuboid(Vec3::new(-20.0, 0.0, -20.0), Vec3::new(20.0, 1.0, 20.0));
    let settings = Settings { camera: ortho(StandardView::Front, 30.0), width: 64, height: 64, max_bounces: 2, ..Default::default() };
    let plain = Material::lambertian([0.5; 3]);
    let noisy = Material { texture: Texture::Noise { scale: 1.0, color: 0.8, roughness: 0.0 }, ..plain };
    let (pm, ps) = centre_stats(&render(&gpu, &flat(std::slice::from_ref(&plate), plain), &env, settings.clone(), 64)?, 64, 20);
    let (nm, ns) = centre_stats(&render(&gpu, &flat(&[plate], noisy), &env, settings, 64)?, 64, 20);
    eprintln!("plain {pm:.4} ± {ps:.4}, noise {nm:.4} ± {ns:.4}");
    // The plain plate's spread is the sampling noise alone.
    assert!((pm - 0.5).abs() < 0.01 && ps < 0.03, "the plain plate is its albedo");
    assert!(ns > 0.04 && ns > 4.0 * ps, "noise varies the colour ({ns}) well beyond the sampling noise ({ps})");
    assert!((nm - 0.5).abs() < 0.05, "about the material's own colour ({nm})");
    Ok(())
}

/// Brushing spreads a mirror's reflection across the strokes only. A mirror plate faces the
/// camera, reflecting the horizon; the sky is lit only above 6° of elevation. Plain, the plate
/// shows the dark horizon. Brushed along X (horizontal strokes), its reflection spreads up and
/// down and catches the sky. Brushed along Z, it spreads sideways and stays dark.
#[test]
fn brushing_spreads_the_reflection_across_the_strokes() -> Result<(), String> {
    let Some(gpu) = gpu()? else { return Ok(()) };
    let (w, h) = (64u32, 32u32);
    let sky: Vec<[f32; 3]> = (0..h)
        .flat_map(|y| {
            let theta = PI * (f64::from(y) + 0.5) / f64::from(h);
            let lit = if theta.cos() > 0.1 { 1.0 } else { 0.0 };
            (0..w).map(move |_| [lit; 3])
        })
        .collect();
    let env = Environment::from_pixels(w, h, sky).got()?;
    let plate = cuboid(Vec3::new(-20.0, 0.0, -20.0), Vec3::new(20.0, 1.0, 20.0));
    let settings = Settings { camera: ortho(StandardView::Front, 30.0), width: 48, height: 48, max_bounces: 2, ..Default::default() };
    let mirror = Material { base_color: [0.9; 3], metallic: 1.0, roughness: 0.045, ..Default::default() };
    let mut seen = Vec::new();
    for texture in
        [Texture::None, Texture::Brushed { axis: [1.0, 0.0, 0.0], strength: 1.0 }, Texture::Brushed { axis: [0.0, 0.0, 1.0], strength: 1.0 }]
    {
        let px = render(&gpu, &flat(std::slice::from_ref(&plate), Material { texture, ..mirror }), &env, settings.clone(), 128)?;
        seen.push(centre_stats(&px, 48, 12).0);
    }
    eprintln!("plain {:.4}, strokes along X {:.4}, along Z {:.4}", seen[0], seen[1], seen[2]);
    assert!(seen[0] < 0.05, "the plain mirror shows the dark horizon ({})", seen[0]);
    assert!(seen[1] > 0.15, "horizontal strokes spread the reflection up into the sky ({})", seen[1]);
    assert!(seen[2] < 0.05, "vertical strokes spread it sideways, along the dark horizon ({})", seen[2]);
    Ok(())
}

/// A decal paints the surface it lies on: a red picture over half of a white slab's top, under
/// a uniform white sky, turns that half red and leaves the rest white; one only a cover
/// triangle shows paints half as much again; one held off the surface paints nothing.
#[test]
fn a_decal_paints_the_face_it_lies_on() -> Result<(), String> {
    let Some(gpu) = gpu()? else { return Ok(()) };
    let env = Environment::constant([1.0; 3]).got()?;
    let red = |z: f64, cover: Vec<[[f32; 2]; 3]>| scene::Decal {
        corners: [[-10.0, -10.0, z], [0.0, -10.0, z], [0.0, 10.0, z], [-10.0, 10.0, z]],
        size: [2, 2],
        rgba: Arc::new([255u8, 0, 0, 255].repeat(4)),
        opacity: 1.0,
        cover,
    };
    let mut share = Vec::new();
    for decal in [None, Some(red(0.0, Vec::new())), Some(red(0.0, vec![[[0.0, 0.0], [1.0, 0.0], [1.0, 1.0]]])), Some(red(5.0, Vec::new()))] {
        let mut s = flat(&[cuboid(Vec3::new(-10.0, -10.0, -2.0), Vec3::new(10.0, 10.0, 0.0))], Material::lambertian([1.0; 3]));
        s.decals = decal.into_iter().collect();
        let settings = Settings { camera: ortho(StandardView::Top, 30.0), width: 40, height: 40, max_bounces: 4, ..Default::default() };
        let px = render(&gpu, &s, &env, settings, 64)?;
        let covered: Vec<_> = px.iter().filter(|p| p[3] >= 1.0).collect();
        let painted = covered.iter().filter(|p| p[0] > 0.8 && p[1] < 0.2 && p[2] < 0.2).count();
        let white = covered.iter().filter(|p| p.iter().take(3).all(|c| *c > 0.8)).count();
        assert!(painted + white + 8 * 40 >= covered.len(), "red or white but for edges: {painted} + {white} of {}", covered.len());
        share.push(painted as f64 / covered.len().max(1) as f64);
    }
    eprintln!("painted shares: {share:?}");
    assert!(share[0] < 0.01, "no decal, nothing red: {}", share[0]);
    assert!((share[1] - 0.5).abs() < 0.08, "half the top red: {}", share[1]);
    assert!((share[2] - 0.25).abs() < 0.08, "a quarter, through the cover: {}", share[2]);
    assert!(share[3] < 0.01, "off the surface, nothing: {}", share[3]);
    Ok(())
}

/// Depth of field: a thin lens keeps what lies at the focus distance sharp and blurs what does
/// not. A plate 100 mm away has about one pixel of partly covered edge through a pinhole and
/// in focus; focused 400 mm away through a wide lens, its edge spreads over many pixels.
#[test]
fn a_lens_blurs_what_is_out_of_focus() -> Result<(), String> {
    let Some(gpu) = gpu()? else { return Ok(()) };
    let scene = flat(&[cuboid(Vec3::new(-20.0, -20.0, -1.0), Vec3::new(20.0, 20.0, 0.0))], Material { base_color: [0.8; 3], ..Default::default() });
    let env = Environment::constant([1.0; 3]).got()?;
    let mut camera = Camera { fov: 0.6, distance: 100.0, ..Default::default() };
    camera.set_view(StandardView::Top);
    let base = Settings { camera, width: 64, height: 64, ..Default::default() };
    let edge = |px: &[[f32; 4]]| px.iter().filter(|p| p[3] > 0.05 && p[3] < 0.95).count();
    let pinhole = edge(&render(&gpu, &scene, &env, base.clone(), 64)?);
    let focused = edge(&render(&gpu, &scene, &env, Settings { aperture: 8.0, focus_distance: 100.0, ..base.clone() }, 64)?);
    let blurred = edge(&render(&gpu, &scene, &env, Settings { aperture: 8.0, focus_distance: 400.0, ..base }, 64)?);
    eprintln!("edge pixels: pinhole {pinhole}, focused {focused}, blurred {blurred}");
    if focused > pinhole * 2 {
        return Err(format!("in focus the edge spread: {focused} pixels against {pinhole}"));
    }
    if blurred < pinhole * 3 {
        return Err(format!("out of focus the edge stayed sharp: {blurred} pixels against {pinhole}"));
    }
    Ok(())
}

/// Ground shadow catcher: a box on z = 0 casts a directional shadow on the floor away from the
/// environment's brightest light, turning with the environment, and disappears when switched off.
#[test]
fn the_ground_catches_a_directional_shadow_that_turns_with_the_environment() -> Result<(), String> {
    let Some(gpu) = gpu()? else { return Ok(()) };
    // A tall pillar centered at x = 0, y = 0, sitting on z = 0..40, viewed straight down from +Z.
    let scene = flat(&[cuboid(Vec3::new(-10.0, -10.0, 0.0), Vec3::new(10.0, 10.0, 40.0))], Material { base_color: [0.8; 3], ..Default::default() });
    // `dark` has its key light at (+1, -1, +0.8), so the shadow falls towards (-X, +Y).
    let env = Environment::preset("dark").got()?;
    let mut camera = Camera { fov: 0.6, distance: 260.0, ..Default::default() };
    camera.set_view(StandardView::Top);
    let base = Settings { camera, width: 64, height: 64, ground_shadow: true, ..Default::default() };
    let mean_cov = |px: &[[f32; 4]], xs: std::ops::Range<usize>, ys: std::ops::Range<usize>| -> f32 {
        let mut s = 0.0f32;
        let mut n = 0u32;
        for y in ys {
            for x in xs.clone() {
                s += px[y * 64 + x][3];
                n += 1;
            }
        }
        s / n.max(1) as f32
    };
    // In StandardView::Top: +X is screen right (larger x), +Y is screen up (smaller y).
    // Shadow from key (+X, -Y) falls toward (-X, +Y) = top-left quadrant outside the pillar.
    let zero = render(&gpu, &scene, &env, base.clone(), 32)?;
    let shadow_tl = mean_cov(&zero, 16..24, 16..24);
    let lit_br = mean_cov(&zero, 40..48, 40..48);
    // Turning the environment 180 degrees flips the shadow to the opposite quadrant (+X, -Y = bottom-right).
    let flipped = render(&gpu, &scene, &env, Settings { environment_rotation: std::f64::consts::PI, ..base.clone() }, 32)?;
    let flipped_tl = mean_cov(&flipped, 16..24, 16..24);
    let flipped_br = mean_cov(&flipped, 40..48, 40..48);
    // With ground_shadow off, the floor has zero shadow on both sides.
    let off = render(&gpu, &scene, &env, Settings { ground_shadow: false, ..base }, 16)?;
    let off_tl = mean_cov(&off, 16..24, 16..24);
    eprintln!("ground shadow: 0deg (tl {shadow_tl:.3}, br {lit_br:.3}), 180deg (tl {flipped_tl:.3}, br {flipped_br:.3}), off {off_tl:.3}");
    if !(shadow_tl > 0.25 && shadow_tl > lit_br * 2.0) {
        return Err(format!("expected directional shadow in top-left: tl {shadow_tl:.3} vs br {lit_br:.3}"));
    }
    if !(flipped_br > 0.25 && flipped_br > flipped_tl * 2.0) {
        return Err(format!("180deg turn should flip shadow to bottom-right: tl {flipped_tl:.3} vs br {flipped_br:.3}"));
    }
    if off_tl > 0.001 {
        return Err(format!("ground_shadow=false still left coverage {off_tl:.4}"));
    }
    Ok(())
}

/// Progressive viewport readout: `rgba8_denoised` produces a valid denoised image without mutating
/// the GPU accumulation buffer, so subsequent `sample` calls keep accumulating cleanly.
#[test]
fn rgba8_denoised_keeps_accumulation_untouched_for_progressive_refinement() -> Result<(), String> {
    let Some(gpu) = gpu()? else { return Ok(()) };
    let scene = flat(&[cuboid(Vec3::new(-20.0, -20.0, -20.0), Vec3::new(20.0, 20.0, 20.0))], Material { base_color: [0.8; 3], ..Default::default() });
    let bvh = bvh::build(&scene.triangles, &|| false).got()?;
    let env = Environment::preset("studio").got()?;
    let mut camera = Camera { fov: 0.6, distance: 120.0, ..Default::default() };
    camera.set_view(StandardView::Top);
    let settings = Settings { camera, width: 32, height: 32, ..Default::default() };
    let mut tracer = Tracer::new(gpu, &scene, &bvh, &env, settings).got()?;
    tracer.sample(4).got()?;
    let before = tracer.radiance().got()?;
    let img = tracer.rgba8_denoised().got()?;
    let after = tracer.radiance().got()?;
    if img.len() != 32 * 32 * 4 {
        return Err(format!("unexpected rgba8_denoised len {}", img.len()));
    }
    if before != after {
        return Err("rgba8_denoised mutated the accumulation buffer".into());
    }
    tracer.sample(4).got()?;
    if tracer.samples() != 8 {
        return Err(format!("expected 8 samples after second batch, got {}", tracer.samples()));
    }
    Ok(())
}

/// Procedural wood, stone (veined marble and speckled granite), fabric, and pebbled leather all
/// compile and produce visible spatial variation across a flat plate without NaNs.
#[test]
fn procedural_wood_stone_fabric_and_leather_vary_across_a_surface() -> Result<(), String> {
    let Some(gpu) = gpu()? else { return Ok(()) };
    let env = Environment::constant([1.0; 3]).got()?;
    let mut camera = Camera { fov: 0.6, distance: 80.0, ..Default::default() };
    camera.set_view(StandardView::Top);
    let base = Settings { camera, width: 48, height: 48, ..Default::default() };
    let lib = trigon_studio::material::library();
    for id in ["wood-oak", "stone-marble-white", "stone-marble-black", "stone-granite", "fabric-denim", "leather-saddle"] {
        let studio_mat = lib.iter().find(|m| m.id == id).ok_or_else(|| format!("missing library material `{id}`"))?;
        let mat = Material::from(studio_mat);
        let scene = flat(&[cuboid(Vec3::new(-30.0, -30.0, -2.0), Vec3::new(30.0, 30.0, 0.0))], mat);
        let px = render(&gpu, &scene, &env, base.clone(), 16)?;
        // Measure luminance spread across the interior of the plate.
        let mut lums = Vec::new();
        for y in 12..36 {
            for x in 12..36 {
                let c = px[y * 48 + x];
                if !c.iter().all(|v| v.is_finite()) {
                    return Err(format!("{id} produced non-finite radiance {c:?}"));
                }
                lums.push(0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2]);
            }
        }
        let min = lums.iter().copied().fold(f32::INFINITY, f32::min);
        let max = lums.iter().copied().fold(0.0f32, f32::max);
        eprintln!("{id}: luma min={min:.4}, max={max:.4}, span={:.4}", max - min);
        if max - min < 0.03 {
            return Err(format!("{id} showed almost no procedural texture variation (span {:.4})", max - min));
        }
    }
    Ok(())
}

/// The reusable studio swatch renderer renders distinct material classes (metal, glass, emissive,
/// wood, stone, fabric, leather) on a single uploaded sphere without reallocating buffers.
#[test]
fn studio_swatches_render_distinct_material_classes() -> Result<(), String> {
    let Some(gpu) = gpu()? else { return Ok(()) };
    let size = 64u32;
    let mut studio = trigon_render::swatch::SwatchStudio::new(gpu, size).got()?;
    let lib = trigon_studio::material::library();
    let mut images: Vec<(&str, Vec<u8>)> = Vec::new();
    for id in ["chrome", "glass-clear", "wood-oak", "stone-marble-white", "fabric-denim", "leather-saddle", "light-warm"] {
        let m = lib.iter().find(|m| m.id == id).ok_or_else(|| format!("missing material `{id}`"))?;
        let rgba = studio.render(m, 16).got()?;
        if rgba.len() != (size * size * 4) as usize {
            return Err(format!("{id}: unexpected byte count {}", rgba.len()));
        }
        // Corners outside the sphere silhouette must be transparent; center pixel must be opaque.
        if rgba[3] != 0 {
            return Err(format!("{id}: top-left corner alpha should be 0, got {}", rgba[3]));
        }
        let mid = ((size / 2) * size + (size / 2)) as usize * 4;
        if rgba[mid + 3] != 255 {
            return Err(format!("{id}: center alpha should be 255, got {}", rgba[mid + 3]));
        }
        // Emissive warm light should render brightly near the center.
        if id == "light-warm" {
            let bright = rgba[mid].max(rgba[mid + 1]).max(rgba[mid + 2]);
            if bright < 200 {
                return Err(format!("light-warm center expected bright (>=200), got {bright}"));
            }
        }
        images.push((id, rgba));
    }
    // Every pair of distinct materials must produce noticeably different studio swatches.
    for i in 0..images.len() {
        for j in (i + 1)..images.len() {
            let (id_a, a) = &images[i];
            let (id_b, b) = &images[j];
            let mut diff_sum = 0u64;
            let mut opaque = 0u64;
            for (pa, pb) in a.as_chunks::<4>().0.iter().zip(b.as_chunks::<4>().0.iter()) {
                if pa[3] > 200 && pb[3] > 200 {
                    opaque += 1;
                    diff_sum += u64::from(pa[0].abs_diff(pb[0])) + u64::from(pa[1].abs_diff(pb[1])) + u64::from(pa[2].abs_diff(pb[2]));
                }
            }
            let mean = (diff_sum as f64) / ((opaque.max(1) * 3) as f64);
            if mean < 8.0 {
                return Err(format!("swatches `{id_a}` and `{id_b}` look too similar (mean channel diff {mean:.2})"));
            }
        }
    }
    Ok(())
}
