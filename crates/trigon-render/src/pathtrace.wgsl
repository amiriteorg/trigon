// SolidCraft progressive path tracer (original work; methods and sources are named in
// src/lib.rs, the module docs and ATTRIBUTION.md). Compute shaders and storage buffers only.
//
// trace_main: one sample for every pixel of a band of rows, added to `accum`
//   (rgb = radiance on covered samples, w = coverage).
// tonemap_main: averages `accum`, applies exposure and the filmic curve, composites over the
//   background or keeps coverage as alpha, and packs straight-alpha sRGB8 RGBA.
//
// `scene` packs three tables of vec4<u32> (floats are stored as their bits):
//   nodes      2 per node:   (min.xyz, first or right child), (max.xyz, leaf triangle count)
//   triangles  6 each:       (v0.xyz, material), (e1.xyz, 0), (e2.xyz, 0), (n0, 0), (n1, 0), (n2, 0)
//   materials  5 each:       (base.rgb, opacity), (metallic, roughness, ior, lambertian),
//                            (transmission, clearcoat, clearcoat roughness, texture kind),
//                            (emission.rgb, 0), (texture parameters)
//   texture kinds: 0 none; 1 brushed (axis.xyz, strength); 2 noise (scale, colour, roughness, 0)
//   decals     6 each (from frame2.z, frame2.w of them): (corner.xyz, opacity),
//                            (along.xyz, 1/|along|²), (up.xyz, 1/|up|²), (normal.xyz, plane tolerance),
//                            (texels at, width, height, cover at), (cover triangles, 0, 0, 0);
//              then each one's texels, four RGBA8 (sRGB) to an entry, rows from the top, and its
//              cover triangles in picture coordinates, two entries each (s0 t0 s1 t1), (s2 t2 0 0)
// `env` holds W*H texels (rgb, conditional CDF) then H rows (marginal CDF, row weight, 0, 0).

struct Params {
    eye: vec4<f32>,      // xyz: perspective eye or orthographic centre; w: 1 = orthographic
    fwd: vec4<f32>,      // xyz: view direction scaled by the focal distance; w: lens radius (0: pinhole)
    right: vec4<f32>,    // xyz: right * half the view width; w: focus distance along the view
    up: vec4<f32>,       // xyz: up * half the view height; w: 1 = ground shadow catcher on
    env_x: vec4<f32>,    // rows of the world -> environment rotation; w: ground plane height along env_z
    env_y: vec4<f32>,    // w: unoccluded upper-hemisphere sky irradiance (unscaled)
    env_z: vec4<f32>,
    size: vec4<u32>,     // width, height, first row of this dispatch, rows in it
    counts: vec4<u32>,   // triangle table offset, material table offset, triangles, nodes
    frame: vec4<u32>,    // sample index, seed, max bounces, environment width
    frame2: vec4<u32>,   // environment height, next-event estimation on, decal table offset, decals
    scalars: vec4<f32>,  // environment total weight, intensity, ray offset, sample clamp (0 = off)
};

struct Tone {
    size: vec4<u32>,     // width, height, samples, transparent
    look: vec4<f32>,     // linear background rgb, exposure scale
};

@group(0) @binding(0) var<uniform> P: Params;
@group(0) @binding(1) var<storage, read> scene: array<vec4<u32>>;
@group(0) @binding(2) var<storage, read> env: array<vec4<f32>>;
@group(0) @binding(3) var<storage, read_write> accum: array<vec4<f32>>;
// The denoiser's guides, summed like `accum`: per pixel, the first surface's albedo (xyz) and
// whether one was hit (w), then its shading normal (xyz).
@group(0) @binding(7) var<storage, read_write> guide: array<vec4<f32>>;

@group(0) @binding(4) var<uniform> T: Tone;
@group(0) @binding(5) var<storage, read> src: array<vec4<f32>>;
@group(0) @binding(6) var<storage, read_write> dst: array<u32>;

const PI: f32 = 3.14159265358979;
const INF: f32 = 3.0e38;
const NONE: u32 = 0xffffffffu;
const STACK_SIZE: u32 = 64u;

fn f3(v: vec4<u32>) -> vec3<f32> {
    return bitcast<vec3<f32>>(v.xyz);
}

// Non-finite test on the bits, immune to fast-math folding of x != x.
fn bad(v: vec3<f32>) -> bool {
    let e = bitcast<vec3<u32>>(v) & vec3<u32>(0x7f800000u);
    return any(e == vec3<u32>(0x7f800000u));
}

// ---- random numbers (PCG hash, Jarzynski & Olano 2020; PCG RXS-M-XS, O'Neill 2014) ----

fn pcg_hash(v: u32) -> u32 {
    let state = v * 747796405u + 2891336453u;
    let word = ((state >> ((state >> 28u) + 4u)) ^ state) * 277803737u;
    return (word >> 22u) ^ word;
}

fn rng_next(s: ptr<function, u32>) -> f32 {
    *s = *s * 747796405u + 2891336453u;
    let x = *s;
    let word = ((x >> ((x >> 28u) + 4u)) ^ x) * 277803737u;
    return f32(((word >> 22u) ^ word) >> 8u) * (1.0 / 16777216.0);
}

// ---- traversal ----

struct Hit {
    t: f32,
    tri: u32,
    u: f32,
    v: f32,
};

fn safe_inv(d: vec3<f32>) -> vec3<f32> {
    let tiny = vec3<f32>(1e-30);
    let signed = select(-tiny, tiny, d >= vec3<f32>(0.0));
    return 1.0 / select(d, signed, abs(d) < tiny);
}

fn box_entry(n: u32, o: vec3<f32>, inv: vec3<f32>, tmax: f32) -> f32 {
    let lo = (f3(scene[2u * n]) - o) * inv;
    let hi = (f3(scene[2u * n + 1u]) - o) * inv;
    let near = min(lo, hi);
    let far = max(lo, hi);
    let tn = max(max(near.x, near.y), max(near.z, 0.0));
    let tf = min(min(far.x, far.y), far.z) * 1.0000004;
    return select(INF, tn, tn <= min(tf, tmax));
}

fn intersect(o: vec3<f32>, d: vec3<f32>, tmax: f32) -> Hit {
    var hit = Hit(tmax, NONE, 0.0, 0.0);
    if (P.counts.z == 0u) {
        return hit;
    }
    let inv = safe_inv(d);
    if (box_entry(0u, o, inv, hit.t) >= INF) {
        return hit;
    }
    var stack: array<u32, 64>;
    var sp = 0u;
    var node = 0u;
    // Each node is entered at most once per ray; the guard only bounds a corrupt table.
    for (var guard = 0u; guard < 2u * P.counts.w + 2u; guard++) {
        let a = scene[2u * node];
        let b = scene[2u * node + 1u];
        if (b.w > 0u) {
            for (var k = 0u; k < b.w; k++) {
                let ti = a.w + k;
                let base = P.counts.x + 6u * ti;
                let v0 = f3(scene[base]);
                let e1 = f3(scene[base + 1u]);
                let e2 = f3(scene[base + 2u]);
                // Moller-Trumbore 1997.
                let p = cross(d, e2);
                let det = dot(e1, p);
                if (abs(det) < 1e-30) {
                    continue;
                }
                let id = 1.0 / det;
                let s = o - v0;
                let u = dot(s, p) * id;
                if (u < 0.0 || u > 1.0) {
                    continue;
                }
                let q = cross(s, e1);
                let v = dot(d, q) * id;
                if (v < 0.0 || u + v > 1.0) {
                    continue;
                }
                let t = dot(e2, q) * id;
                if (t > 0.0 && t < hit.t) {
                    hit = Hit(t, ti, u, v);
                }
            }
        } else {
            let l = node + 1u;
            let r = a.w;
            let tl = box_entry(l, o, inv, hit.t);
            let tr = box_entry(r, o, inv, hit.t);
            if (tl < INF && tr < INF) {
                var near = l;
                var far = r;
                if (tr < tl) {
                    near = r;
                    far = l;
                }
                if (sp < STACK_SIZE) {
                    stack[sp] = far;
                    sp += 1u;
                }
                node = near;
                continue;
            } else if (tl < INF) {
                node = l;
                continue;
            } else if (tr < INF) {
                node = r;
                continue;
            }
        }
        if (sp == 0u) {
            break;
        }
        sp -= 1u;
        node = stack[sp];
    }
    return hit;
}

// ---- materials and the BSDF (local frame, normal = +Z; mirrors src/bsdf.rs) ----

struct Mat {
    base: vec3<f32>,
    opacity: f32,
    metallic: f32,
    alpha: f32,
    f0: vec3<f32>,
    lambert: bool,
    ior: f32,
    transmission: f32,
    coat: f32,
    coat_alpha: f32,
    emission: vec3<f32>,
    tex_kind: u32,
    tex: vec4<f32>,
};

fn dielectric_f0(ior: f32) -> f32 {
    let r = (ior - 1.0) / (ior + 1.0);
    return r * r;
}

fn material(id: u32) -> Mat {
    let at = P.counts.y + 5u * id;
    let m0 = bitcast<vec4<f32>>(scene[at]);
    let m1 = scene[at + 1u];
    let m2 = bitcast<vec4<f32>>(scene[at + 2u]);
    let m3 = bitcast<vec4<f32>>(scene[at + 3u]);
    let m4 = bitcast<vec4<f32>>(scene[at + 4u]);
    let metallic = bitcast<f32>(m1.x);
    let rough = bitcast<f32>(m1.y);
    let ior = bitcast<f32>(m1.z);
    let f0 = mix(vec3<f32>(dielectric_f0(ior)), m0.xyz, metallic);
    let coat_rough = max(m2.z, 0.03);
    return Mat(m0.xyz, m0.w, metallic, rough * rough, f0, m1.w != 0u, ior, m2.x, m2.y, coat_rough * coat_rough, m3.xyz,
        bitcast<u32>(m2.w), m4);
}

// ---- procedural textures: computed from the hit point, so CAD parts need no UVs ----

fn hash3(c: vec3<i32>) -> f32 {
    let u = bitcast<vec3<u32>>(c);
    return f32(pcg_hash(u.x ^ pcg_hash(u.y ^ pcg_hash(u.z)))) * (1.0 / 4294967296.0);
}

// Value noise in [0, 1], smoothly interpolated between lattice points.
fn value_noise(q: vec3<f32>) -> f32 {
    let i = floor(q);
    let f = q - i;
    let s = f * f * (3.0 - 2.0 * f);
    let c = vec3<i32>(i);
    let x00 = mix(hash3(c), hash3(c + vec3<i32>(1, 0, 0)), s.x);
    let x10 = mix(hash3(c + vec3<i32>(0, 1, 0)), hash3(c + vec3<i32>(1, 1, 0)), s.x);
    let x01 = mix(hash3(c + vec3<i32>(0, 0, 1)), hash3(c + vec3<i32>(1, 0, 1)), s.x);
    let x11 = mix(hash3(c + vec3<i32>(0, 1, 1)), hash3(c + vec3<i32>(1, 1, 1)), s.x);
    return mix(mix(x00, x10, s.y), mix(x01, x11, s.y), s.z);
}

// Four octaves of value noise, centred: mean about 0, within [-1, 1].
fn fbm(q: vec3<f32>) -> f32 {
    var sum = 0.0;
    var amp = 0.5;
    var x = q;
    for (var i = 0u; i < 4u; i++) {
        sum += amp * (value_noise(x) * 2.0 - 1.0);
        x = x * 2.03 + vec3<f32>(17.1, 5.3, 11.7);
        amp *= 0.5;
    }
    return sum / 0.9375;
}

struct Cell3 {
    f1: f32,
    f2: f32,
    id: f32,
    dir: vec3<f32>,
};

fn hash3_vec(c: vec3<i32>) -> vec3<f32> {
    let u = bitcast<vec3<u32>>(c);
    let h0 = pcg_hash(u.x ^ pcg_hash(u.y ^ pcg_hash(u.z)));
    let h1 = pcg_hash(h0 ^ 0x9e3779b9u);
    let h2 = pcg_hash(h1 ^ 0x85ebca6bu);
    let inv = 1.0 / 4294967296.0;
    return vec3<f32>(f32(h0) * inv, f32(h1) * inv, f32(h2) * inv);
}

// 3D Voronoi / Worley cellular distance (F1, F2), cell hash id, and vector from nearest site.
fn voronoi3(q: vec3<f32>) -> Cell3 {
    let base = vec3<i32>(floor(q));
    let frac = fract(q);
    var d1 = 8.0;
    var d2 = 8.0;
    var best_id = 0.0;
    var best_diff = vec3<f32>(0.0);
    for (var dz = -1; dz <= 1; dz++) {
        for (var dy = -1; dy <= 1; dy++) {
            for (var dx = -1; dx <= 1; dx++) {
                let off = vec3<i32>(dx, dy, dz);
                let jitter = hash3_vec(base + off);
                let diff = vec3<f32>(f32(dx), f32(dy), f32(dz)) + jitter - frac;
                let dist2 = dot(diff, diff);
                if (dist2 < d1) {
                    d2 = d1;
                    d1 = dist2;
                    best_id = jitter.x;
                    best_diff = -diff;
                } else if (dist2 < d2) {
                    d2 = dist2;
                }
            }
        }
    }
    return Cell3(sqrt(d1), sqrt(d2), best_id, best_diff);
}

// Growth ring + fine fiber value for 3D procedural wood. Returns (ring in 0..1, fibers in -1..1).
fn wood_eval(p: vec3<f32>, scale: f32, warp_amt: f32) -> vec2<f32> {
    // Slightly tilted, off-centre trunk axis so flat and curved CAD faces both show cathedral rings.
    let g = vec3<f32>(p.x + 17.3 + p.z * 0.07, p.y + 11.9 - p.z * 0.05, p.z);
    let w = fbm(vec3<f32>(g.x, g.y, g.z * 0.14) / max(scale * 3.2, 0.1));
    let r = length(g.xy) / max(scale, 0.01) + w * warp_amt * 2.4;
    let ph = fract(r);
    // Asymmetric earlywood (wide light band) and latewood (sharper dark grain band).
    let ring = smoothstep(0.0, 0.22, ph) * (1.0 - smoothstep(0.74, 1.0, ph));
    let fibers = fbm(vec3<f32>(g.x * 1.5, g.y * 1.5, g.z * 0.12) / max(scale * 0.28, 0.15));
    return vec2<f32>(ring, fibers);
}

// 2D woven yarn sample on one plane: returns (height in 0..1, tint in -1..1, dH/du, dH/dv).
fn weave_2d(uv: vec2<f32>, twill: bool) -> vec4<f32> {
    let iu = i32(floor(uv.x));
    let iv = i32(floor(uv.y));
    let fu = fract(uv.x);
    let fv = fract(uv.y);
    var warp_top = false;
    if (twill) {
        let m = ((iu + iv) % 3 + 3) % 3;
        warp_top = m != 0;
    } else {
        warp_top = ((iu + iv) & 1) == 0;
    }
    let su = sin(fu * PI);
    let sv = sin(fv * PI);
    let cu = cos(fu * PI);
    let cv = cos(fv * PI);
    if (warp_top) {
        let h = su * (0.42 + 0.58 * sv);
        return vec4<f32>(h, 1.0, cu * (0.42 + 0.58 * sv), su * 0.58 * cv);
    } else {
        let h = sv * (0.42 + 0.58 * su);
        return vec4<f32>(h, -1.0, sv * 0.58 * cu, cv * (0.42 + 0.58 * su));
    }
}

// Changes the material and shading normal at `p` by the material's texture. `n` faces the ray.
fn apply_texture(m: ptr<function, Mat>, n: ptr<function, vec3<f32>>, p: vec3<f32>) {
    let t = (*m).tex;
    var rough = sqrt((*m).alpha);
    let kind = (*m).tex_kind;
    if (kind == 1u) {
        // Brushed: strokes are lines along the axis, so a stroke is named by the point with its
        // axis component removed. Fine strokes (~10 µm, below a pixel) tilt the normal across
        // the brushing; averaged over a pixel's samples they stretch the highlight across it.
        let a = t.xyz;
        let q = p - a * dot(p, a);
        let across = cross(a, *n);
        let len = length(across);
        if (len > 1e-3) {
            let tilt = t.w * 0.35 * (hash3(vec3<i32>(floor(q * 100.0))) * 2.0 - 1.0);
            *n = normalize(*n + (across / len) * tan(tilt));
        }
        // Faint visible streaks (~0.3 mm), much longer along the axis than across it.
        let streak = fbm(q * 3.0 + a * (dot(p, a) * 0.05));
        rough = clamp(rough * (1.0 + 0.3 * t.w * streak), 0.045, 1.0);
        (*m).base = clamp((*m).base * (1.0 + 0.04 * t.w * streak), vec3<f32>(0.0), vec3<f32>(1.0));
    } else if (kind == 2u) {
        let v = fbm(p / t.x);
        let w = fbm(p / t.x + vec3<f32>(31.4, 47.2, 12.9));
        (*m).base = clamp((*m).base * (1.0 + t.y * v), vec3<f32>(0.0), vec3<f32>(1.0));
        rough = clamp(rough + 0.5 * t.z * w, 0.045, 1.0);
    } else if (kind == 3u) {
        // Wood: 3D concentric cathedral rings + elongated fiber pores + subtle tangent bump.
        let scale = max(t.x, 0.05);
        let contrast = t.y;
        let warp = t.z;
        let bump = t.w;
        let wf = wood_eval(p, scale, warp);
        let tone = mix(1.0 - 0.65 * contrast, 1.0 + 0.18 * contrast, wf.x) * (1.0 + 0.10 * contrast * wf.y);
        // Latewood is slightly warmer and deeper than earlywood.
        let warm = mix(vec3<f32>(0.96, 0.86, 0.78), vec3<f32>(1.02, 1.0, 0.98), wf.x);
        (*m).base = clamp((*m).base * tone * warm, vec3<f32>(0.0), vec3<f32>(1.0));
        rough = clamp(rough + 0.16 * (0.5 - wf.x) - 0.07 * wf.y, 0.045, 1.0);
        if (bump > 0.01) {
            let fr = onb(*n);
            let eps = max(scale * 0.05, 0.06);
            let hu = wood_eval(p + fr[0] * eps, scale, warp);
            let hv = wood_eval(p + fr[1] * eps, scale, warp);
            let h0 = wf.x * 0.55 + wf.y * 0.45;
            let du = (hu.x * 0.55 + hu.y * 0.45 - h0) / eps;
            let dv = (hv.x * 0.55 + hv.y * 0.45 - h0) / eps;
            *n = normalize(*n - (fr[0] * du + fr[1] * dv) * (bump * scale * 0.18));
        }
    } else if (kind == 4u) {
        // Stone: veined marble (veins > 0.35) or speckled granite/concrete/terrazzo.
        let scale = max(t.x, 0.05);
        let contrast = t.y;
        let veins = t.z;
        let bump = t.w;
        let q = p / scale;
        if (veins > 0.35) {
            let turb = fbm(q) + 0.45 * fbm(q * 2.15 + vec3<f32>(7.3, 13.1, 5.7));
            let s1 = abs(sin((q.x + q.y * 0.65 + q.z * 0.45) * PI + turb * 4.4));
            let s2 = abs(sin((q.y - q.x * 0.55 + q.z * 0.75) * PI * 1.6 + turb * 5.2));
            let v1 = pow(max(1.0 - s1, 0.0), 6.0);
            let v2 = pow(max(1.0 - s2, 0.0), 9.0) * 0.55;
            let v_sum = clamp(v1 + v2, 0.0, 1.0);
            let cloud = fbm(q * 0.75 + vec3<f32>(19.2, 4.1, 23.7));
            if (luminance((*m).base) > 0.25) {
                // Bright marble (e.g. Carrara): cool grey-charcoal mineral veins.
                let vein_col = (*m).base * vec3<f32>(0.24, 0.25, 0.27);
                (*m).base = clamp(mix((*m).base * (1.0 + 0.08 * contrast * cloud), vein_col, v_sum * contrast * 0.85), vec3<f32>(0.0), vec3<f32>(1.0));
            } else {
                // Dark marble (e.g. Nero Marquina): pale warm-gold calcite veins.
                let vein_col = vec3<f32>(0.76, 0.69, 0.56);
                (*m).base = clamp(mix((*m).base * (1.0 + 0.14 * contrast * cloud), vein_col, v_sum * contrast * 0.85), vec3<f32>(0.0), vec3<f32>(1.0));
            }
            rough = clamp(rough + 0.12 * v_sum, 0.045, 1.0);
            if (bump > 0.01) {
                let fr = onb(*n);
                let eps = max(scale * 0.04, 0.08);
                let tu = fbm((p + fr[0] * eps) / scale);
                let tv = fbm((p + fr[1] * eps) / scale);
                let t0 = fbm(q);
                *n = normalize(*n - (fr[0] * (tu - t0) + fr[1] * (tv - t0)) * (bump * 0.5));
            }
        } else {
            let cell = voronoi3(q);
            let agg = fbm(q * 0.45 + vec3<f32>(5.2, 11.8, 3.4));
            let fleck = (cell.id - 0.5) * 1.4;
            let speck = smoothstep(0.62, 0.88, cell.id);
            let dark_fleck = smoothstep(0.28, 0.06, cell.id);
            var col = (*m).base * (1.0 + contrast * (0.28 * agg + 0.35 * fleck));
            col = mix(col, col * 0.22, dark_fleck * contrast * 0.75);
            col = mix(col, clamp(col * 1.45 + vec3<f32>(0.06), vec3<f32>(0.0), vec3<f32>(1.0)), speck * contrast * 0.45);
            (*m).base = clamp(col, vec3<f32>(0.0), vec3<f32>(1.0));
            rough = clamp(rough + 0.20 * (0.5 - cell.id) + 0.12 * agg, 0.045, 1.0);
            if (bump > 0.01) {
                let g = cell.dir - *n * dot(cell.dir, *n);
                let edge = 1.0 - smoothstep(0.0, 0.25, cell.f2 - cell.f1);
                *n = normalize(*n + g * (bump * 0.42 * (0.4 + 0.6 * edge)));
            }
        }
    } else if (kind == 5u) {
        // Fabric: UV-free triplanar woven warp/weft yarns (plain or diagonal twill).
        let scale = max(t.x, 0.05);
        let contrast = t.y;
        let twill = t.z >= 0.5;
        let bump = t.w;
        let an = abs(*n);
        let w4 = an * an * an * an;
        let wt = w4 / max(w4.x + w4.y + w4.z, 1e-5);
        let sx = weave_2d(p.yz / scale, twill);
        let sy = weave_2d(p.xz / scale, twill);
        let sz = weave_2d(p.xy / scale, twill);
        let h = sx.x * wt.x + sy.x * wt.y + sz.x * wt.z;
        let yarn_side = sx.y * wt.x + sy.y * wt.y + sz.y * wt.z;
        let fuzz = fbm(p / max(scale * 0.45, 0.05));
        // Dark crevices between yarns, raised bright yarn crowns, and subtle warp/weft two-tone.
        let shade = mix(1.0 - 0.58 * contrast, 1.0 + 0.20 * contrast, h);
        let twotone = 1.0 + 0.12 * contrast * yarn_side + 0.06 * contrast * fuzz;
        (*m).base = clamp((*m).base * shade * twotone, vec3<f32>(0.0), vec3<f32>(1.0));
        rough = clamp(rough + 0.14 * (1.0 - h) + 0.06 * fuzz, 0.15, 1.0);
        if (bump > 0.01) {
            let grad = vec3<f32>(
                sy.z * wt.y + sz.z * wt.z,
                sx.z * wt.x + sz.w * wt.z,
                sx.w * wt.x + sy.w * wt.y
            );
            let tg = grad - *n * dot(grad, *n);
            *n = normalize(*n - tg * (bump * 0.36));
        }
    } else if (kind == 6u) {
        // Leather: 3D Voronoi cellular pebble domes with matte darker creases and hide variation.
        let scale = max(t.x, 0.05);
        let contrast = t.y;
        let pebble = t.z;
        let bump = t.w;
        let cell = voronoi3(p / scale);
        let edge = smoothstep(0.0, 0.06 + 0.24 * pebble, cell.f2 - cell.f1);
        let hide = fbm(p / max(scale * 7.0, 0.2));
        let micro = fbm(p / max(scale * 0.6, 0.05));
        let shade = mix(1.0 - 0.46 * contrast, 1.0 + 0.08 * contrast, edge) * (1.0 + 0.12 * contrast * hide + 0.04 * micro);
        (*m).base = clamp((*m).base * shade, vec3<f32>(0.0), vec3<f32>(1.0));
        // Burnished smoother pebble crowns vs rougher matte creases.
        rough = clamp(rough + 0.28 * pebble * (1.0 - edge) - 0.08 * pebble * edge + 0.05 * hide, 0.045, 1.0);
        if (bump > 0.01) {
            let tg = cell.dir - *n * dot(cell.dir, *n);
            let dome = smoothstep(0.0, 0.35, cell.f2 - cell.f1);
            *n = normalize(*n + tg * (bump * 0.55 * (0.35 + 0.65 * (1.0 - dome))));
        }
    } else {
        return;
    }
    if ((*m).transmission > 0.0 && (*m).alpha < 1e-8) {
        rough = 0.0;
    }
    (*m).alpha = rough * rough;
    (*m).f0 = mix(vec3<f32>(dielectric_f0((*m).ior)), (*m).base, (*m).metallic);
}

// ---- decals: pictures on faces ----

fn srgb_to_linear(c: vec3<f32>) -> vec3<f32> {
    return select(pow((c + 0.055) / 1.055, vec3<f32>(2.4)), c / 12.92, c <= vec3<f32>(0.04045));
}

fn decal_texel(at: u32, i: u32) -> vec4<f32> {
    return unpack4x8unorm(scene[at + i / 4u][i % 4u]);
}

fn edge_side(p: vec2<f32>, a: vec2<f32>, b: vec2<f32>) -> f32 {
    return (b.x - a.x) * (p.y - a.y) - (b.y - a.y) * (p.x - a.x);
}

fn in_triangle(p: vec2<f32>, a: vec2<f32>, b: vec2<f32>, c: vec2<f32>) -> bool {
    let d0 = edge_side(p, a, b);
    let d1 = edge_side(p, b, c);
    let d2 = edge_side(p, c, a);
    let has_neg = d0 < -1e-6 || d1 < -1e-6 || d2 < -1e-6;
    let has_pos = d0 > 1e-6 || d1 > 1e-6 || d2 > 1e-6;
    return !(has_neg && has_pos);
}

// A hit on a decal (on its plane, inside its rectangle and the part its face covers) takes the
// picture's colour over its own by the picture's alpha and the decal's opacity, as paint: a
// dielectric there, however metallic the body.
fn apply_decals(m: ptr<function, Mat>, p: vec3<f32>) {
    var changed = false;
    for (var k = 0u; k < P.frame2.w; k++) {
        let at = P.frame2.z + 6u * k;
        let o = bitcast<vec4<f32>>(scene[at]);
        let along = bitcast<vec4<f32>>(scene[at + 1u]);
        let up = bitcast<vec4<f32>>(scene[at + 2u]);
        let nrm = bitcast<vec4<f32>>(scene[at + 3u]);
        let info = scene[at + 4u];
        let covers = scene[at + 5u].x;
        let r = p - o.xyz;
        if (o.w <= 0.0 || abs(dot(r, nrm.xyz)) > nrm.w) {
            continue;
        }
        let st = vec2<f32>(dot(r, along.xyz) * along.w, dot(r, up.xyz) * up.w);
        if (any(st < vec2<f32>(0.0)) || any(st > vec2<f32>(1.0))) {
            continue;
        }
        if (covers > 0u) {
            var inside = false;
            for (var i = 0u; i < covers; i++) {
                let c0 = bitcast<vec4<f32>>(scene[info.w + 2u * i]);
                let c1 = bitcast<vec4<f32>>(scene[info.w + 2u * i + 1u]);
                if (in_triangle(st, c0.xy, c0.zw, c1.xy)) {
                    inside = true;
                    break;
                }
            }
            if (!inside) {
                continue;
            }
        }
        let w = info.y;
        let h = info.z;
        let x = min(u32(st.x * f32(w)), w - 1u);
        let y = min(u32((1.0 - st.y) * f32(h)), h - 1u);
        let c = decal_texel(info.x, y * w + x);
        let a = clamp(c.w * o.w, 0.0, 1.0);
        (*m).base = mix((*m).base, srgb_to_linear(c.xyz), a);
        (*m).metallic = mix((*m).metallic, 0.0, a);
        changed = true;
    }
    if (changed) {
        (*m).f0 = mix(vec3<f32>(dielectric_f0((*m).ior)), (*m).base, (*m).metallic);
    }
}

// ---- clearcoat: a clear dielectric layer (index 1.5) over the base ----

// The coat alone: a smooth-to-rough dielectric reflection with no diffuse part.
fn coat_mat(m: Mat) -> Mat {
    return Mat(vec3<f32>(0.0), 1.0, 0.0, m.coat_alpha, vec3<f32>(0.04), false, 1.5, 0.0, 0.0, 0.0, vec3<f32>(0.0), 0u, vec4<f32>(0.0));
}

// How much of the light the coat takes at this angle: what is left reaches the base.
fn coat_reflectance(m: Mat, nv: f32) -> f32 {
    return m.coat * fresnel(vec3<f32>(0.04), nv).x;
}

// The chance of sampling the coat's lobe.
fn coat_prob(m: Mat, nv: f32) -> f32 {
    if (m.coat <= 0.0) {
        return 0.0;
    }
    return clamp(0.5 * m.coat * (coat_reflectance(m, nv) / m.coat + 0.25), 0.02, 0.9);
}

fn layered_eval(m: Mat, wo: vec3<f32>, wi: vec3<f32>) -> vec3<f32> {
    let f = bsdf_eval(m, wo, wi);
    if (m.coat <= 0.0) {
        return f;
    }
    return f * (1.0 - coat_reflectance(m, wo.z)) + bsdf_eval(coat_mat(m), wo, wi) * m.coat;
}

fn layered_pdf(m: Mat, wo: vec3<f32>, wi: vec3<f32>) -> f32 {
    let pc = coat_prob(m, wo.z);
    if (pc <= 0.0) {
        return bsdf_pdf(m, wo, wi);
    }
    return pc * bsdf_pdf(coat_mat(m), wo, wi) + (1.0 - pc) * bsdf_pdf(m, wo, wi);
}

fn layered_sample(m: Mat, wo: vec3<f32>, u0: f32, u1: f32, u2: f32) -> BsdfSample {
    let pc = coat_prob(m, wo.z);
    if (pc <= 0.0) {
        return bsdf_sample(m, wo, u0, u1, u2);
    }
    // Pick a lobe, sample it, then weigh by the whole layered response and mixture pdf.
    var s: BsdfSample;
    if (u0 < pc) {
        s = bsdf_sample(coat_mat(m), wo, u0 / pc, u1, u2);
    } else {
        s = bsdf_sample(m, wo, (u0 - pc) / (1.0 - pc), u1, u2);
    }
    if (!s.ok) {
        return s;
    }
    let pdf = layered_pdf(m, wo, s.wi);
    if (!(pdf > 0.0) || pdf > 1e30) {
        s.ok = false;
        return s;
    }
    s.pdf = pdf;
    s.weight = layered_eval(m, wo, s.wi) * (s.wi.z / pdf);
    if (bad(s.weight)) {
        s.ok = false;
    }
    return s;
}

// ---- glass: a dielectric interface (Walter et al. 2007 microfacet refraction) ----

// Unpolarised Fresnel reflectance of a dielectric, `cosi` on the incident side, `eta` = n_i / n_t.
fn fresnel_dielectric(cosi: f32, eta: f32) -> f32 {
    let sin2t = eta * eta * max(0.0, 1.0 - cosi * cosi);
    if (sin2t >= 1.0) {
        return 1.0;
    }
    let cost = sqrt(1.0 - sin2t);
    let rs = (eta * cosi - cost) / (eta * cosi + cost);
    let rp = (cosi - eta * cost) / (cosi + eta * cost);
    return 0.5 * (rs * rs + rp * rp);
}

fn avg3(v: vec3<f32>) -> f32 {
    return (v.x + v.y + v.z) * (1.0 / 3.0);
}

fn fresnel(f0: vec3<f32>, c: f32) -> vec3<f32> {
    let k = pow(1.0 - clamp(c, 0.0, 1.0), 5.0);
    return f0 + (vec3<f32>(1.0) - f0) * k;
}

// A material's Fresnel: toward 1 at grazing, except with no interface (index 1), where only the
// metal reflects (SolidCraft's opaque surface; the CPU mirror is bsdf.rs).
fn fresnel_m(m: Mat, c: f32) -> vec3<f32> {
    let grazing = select(1.0, m.metallic, m.ior == 1.0);
    let k = pow(1.0 - clamp(c, 0.0, 1.0), 5.0);
    return m.f0 + (vec3<f32>(grazing) - m.f0) * k;
}

fn ggx_d(a: f32, nh: f32) -> f32 {
    let a2 = a * a;
    let denom = (1.0 - nh * nh) + nh * nh * a2;
    return a2 / (PI * denom * denom);
}

fn smith_g1(a: f32, c: f32) -> f32 {
    let a2 = a * a;
    return 2.0 * c / (c + sqrt(a2 + (1.0 - a2) * c * c));
}

fn spec_prob(m: Mat, nv: f32) -> f32 {
    if (m.lambert) {
        return 0.0;
    }
    let f = fresnel_m(m, nv);
    let spec = avg3(f);
    let diff = avg3((vec3<f32>(1.0) - f) * m.base) * (1.0 - m.metallic);
    if (diff <= 0.0) {
        return 1.0;
    }
    if (spec + diff <= 0.0) {
        return 0.5;
    }
    return clamp(spec / (spec + diff), 0.1, 0.9);
}

fn bsdf_eval(m: Mat, wo: vec3<f32>, wi: vec3<f32>) -> vec3<f32> {
    let nv = wo.z;
    let nl = wi.z;
    if (nv <= 0.0 || nl <= 0.0) {
        return vec3<f32>(0.0);
    }
    if (m.lambert) {
        return m.base / PI;
    }
    let hs = wo + wi;
    let hl = dot(hs, hs);
    if (hl <= 0.0) {
        return vec3<f32>(0.0);
    }
    let h = hs * inverseSqrt(hl);
    let nh = clamp(h.z, 0.0, 1.0);
    let vh = clamp(dot(wo, h), 0.0, 1.0);
    let spec = ggx_d(m.alpha, nh) * smith_g1(m.alpha, nv) * smith_g1(m.alpha, nl) / (4.0 * nv * nl);
    let f = fresnel_m(m, vh);
    let fv = fresnel_m(m, nv);
    let fl = fresnel_m(m, nl);
    let diffuse = m.base * ((1.0 - m.metallic) / PI);
    return f * spec + (vec3<f32>(1.0) - fv) * (vec3<f32>(1.0) - fl) * diffuse;
}

fn bsdf_pdf(m: Mat, wo: vec3<f32>, wi: vec3<f32>) -> f32 {
    let nv = wo.z;
    let nl = wi.z;
    if (nv <= 0.0 || nl <= 0.0) {
        return 0.0;
    }
    let ps = spec_prob(m, nv);
    if (ps <= 0.0) {
        return nl / PI;
    }
    let hs = wo + wi;
    let hl = dot(hs, hs);
    if (hl <= 0.0) {
        return 0.0;
    }
    let h = hs * inverseSqrt(hl);
    let spec = ggx_d(m.alpha, clamp(h.z, 0.0, 1.0)) * smith_g1(m.alpha, nv) / (4.0 * nv);
    return ps * spec + (1.0 - ps) * nl / PI;
}

// Heitz 2018, "Sampling the GGX Distribution of Visible Normals", listing 1 (isotropic).
fn sample_vndf(v: vec3<f32>, a: f32, u1: f32, u2: f32) -> vec3<f32> {
    let vh = normalize(vec3<f32>(a * v.x, a * v.y, v.z));
    let lensq = vh.x * vh.x + vh.y * vh.y;
    var t1 = vec3<f32>(1.0, 0.0, 0.0);
    if (lensq > 0.0) {
        t1 = vec3<f32>(-vh.y, vh.x, 0.0) * inverseSqrt(lensq);
    }
    let t2 = cross(vh, t1);
    let r = sqrt(u1);
    let phi = 2.0 * PI * u2;
    let p1 = r * cos(phi);
    let s = 0.5 * (1.0 + vh.z);
    let p2 = (1.0 - s) * sqrt(max(1.0 - p1 * p1, 0.0)) + s * r * sin(phi);
    let nh = t1 * p1 + t2 * p2 + vh * sqrt(max(1.0 - p1 * p1 - p2 * p2, 0.0));
    return normalize(vec3<f32>(a * nh.x, a * nh.y, max(nh.z, 0.0)));
}

struct BsdfSample {
    wi: vec3<f32>,
    weight: vec3<f32>,
    pdf: f32,
    ok: bool,
};

fn bsdf_sample(m: Mat, wo: vec3<f32>, u0: f32, u1: f32, u2: f32) -> BsdfSample {
    var out = BsdfSample(vec3<f32>(0.0, 0.0, 1.0), vec3<f32>(0.0), 0.0, false);
    if (wo.z <= 0.0) {
        return out;
    }
    let ps = spec_prob(m, wo.z);
    var wi: vec3<f32>;
    if (u0 < ps) {
        let h = sample_vndf(wo, m.alpha, u1, u2);
        wi = h * (2.0 * dot(wo, h)) - wo;
    } else {
        // Malley: a uniform disk point lifted to the hemisphere.
        let r = sqrt(u1);
        let phi = 2.0 * PI * u2;
        wi = vec3<f32>(r * cos(phi), r * sin(phi), sqrt(max(1.0 - u1, 0.0)));
    }
    if (wi.z <= 0.0) {
        return out;
    }
    let pdf = bsdf_pdf(m, wo, wi);
    if (!(pdf > 0.0) || pdf > 1e30) {
        return out;
    }
    let weight = bsdf_eval(m, wo, wi) * (wi.z / pdf);
    if (bad(weight)) {
        return out;
    }
    out.wi = wi;
    out.weight = weight;
    out.pdf = pdf;
    out.ok = true;
    return out;
}

// Orthonormal basis around n (Duff et al., "Building an Orthonormal Basis, Revisited",
// JCGT 6(1), 2017). Columns: tangent, bitangent, normal.
fn onb(n: vec3<f32>) -> mat3x3<f32> {
    let s = select(-1.0, 1.0, n.z >= 0.0);
    let a = -1.0 / (s + n.z);
    let b = n.x * n.y * a;
    let t = vec3<f32>(1.0 + s * n.x * n.x * a, s * b, -s * n.x);
    let bt = vec3<f32>(b, s + n.y * n.y * a, -n.y);
    return mat3x3<f32>(t, bt, n);
}

fn to_local(f: mat3x3<f32>, w: vec3<f32>) -> vec3<f32> {
    return vec3<f32>(dot(f[0], w), dot(f[1], w), dot(f[2], w));
}

// ---- environment (mirrors src/env.rs) ----

fn env_local(d: vec3<f32>) -> vec3<f32> {
    return vec3<f32>(dot(P.env_x.xyz, d), dot(P.env_y.xyz, d), dot(P.env_z.xyz, d));
}

fn env_world(d: vec3<f32>) -> vec3<f32> {
    return P.env_x.xyz * d.x + P.env_y.xyz * d.y + P.env_z.xyz * d.z;
}

// (x, y) of the texel a direction falls in.
fn env_texel(d: vec3<f32>) -> vec2<u32> {
    let w = P.frame.w;
    let h = P.frame2.x;
    let theta = acos(clamp(d.z, -1.0, 1.0));
    var u = atan2(d.y, d.x) / (2.0 * PI);
    if (u < 0.0) {
        u += 1.0;
    }
    let x = min(u32(max(u * f32(w), 0.0)), w - 1u);
    let y = min(u32(max(theta / PI * f32(h), 0.0)), h - 1u);
    return vec2<u32>(x, y);
}

fn env_radiance(d: vec3<f32>) -> vec3<f32> {
    let t = env_texel(d);
    return env[t.y * P.frame.w + t.x].xyz * P.scalars.y;
}

fn luminance(c: vec3<f32>) -> f32 {
    return dot(c, vec3<f32>(0.2126, 0.7152, 0.0722));
}

fn env_pdf(d: vec3<f32>) -> f32 {
    let total = P.scalars.x;
    if (!(total > 0.0)) {
        return 0.0;
    }
    let st = sqrt(max(1.0 - d.z * d.z, 0.0));
    if (st < 1e-6) {
        return 0.0;
    }
    let t = env_texel(d);
    let w = f32(P.frame.w);
    let h = f32(P.frame2.x);
    let row_sin = sin(PI * (f32(t.y) + 0.5) / h);
    let f = luminance(env[t.y * P.frame.w + t.x].xyz) * row_sin;
    return f / total * w * h / (2.0 * PI * PI * st);
}

// A direction (environment frame) and its solid-angle pdf in w; pdf 0 when nothing sampled.
fn env_sample(u1: f32, u2: f32) -> vec4<f32> {
    let w = P.frame.w;
    let h = P.frame2.x;
    let rows = w * h;
    var lo = 0u;
    var hi = h - 1u;
    while (lo < hi) {
        let mid = (lo + hi) / 2u;
        if (env[rows + mid].x > u1) {
            hi = mid;
        } else {
            lo = mid + 1u;
        }
    }
    let y = lo;
    var c0 = 0.0;
    if (y > 0u) {
        c0 = env[rows + y - 1u].x;
    }
    let c1 = env[rows + y].x;
    var fy = 0.5;
    if (c1 > c0) {
        fy = clamp((u1 - c0) / (c1 - c0), 0.0, 1.0);
    }
    lo = 0u;
    hi = w - 1u;
    let row = y * w;
    while (lo < hi) {
        let mid = (lo + hi) / 2u;
        if (env[row + mid].w > u2) {
            hi = mid;
        } else {
            lo = mid + 1u;
        }
    }
    let x = lo;
    var d0 = 0.0;
    if (x > 0u) {
        d0 = env[row + x - 1u].w;
    }
    let d1 = env[row + x].w;
    var fx = 0.5;
    if (d1 > d0) {
        fx = clamp((u2 - d0) / (d1 - d0), 0.0, 1.0);
    }
    let theta = (f32(y) + fy) / f32(h) * PI;
    let phi = (f32(x) + fx) / f32(w) * 2.0 * PI;
    let d = vec3<f32>(sin(theta) * cos(phi), sin(theta) * sin(phi), cos(theta));
    return vec4<f32>(d, env_pdf(d));
}

// Power heuristic, beta = 2 (Veach and Guibas 1995).
fn power(a: f32, b: f32) -> f32 {
    let a2 = a * a;
    let s = a2 + b * b;
    return select(0.0, a2 / s, s > 0.0);
}

// Shadow ray to the environment through stochastic coverage.
// How much of the environment's light along `d` reaches `o_in`: zero behind an opaque
// surface, the tint of the glass it passes through (straight, an approximation: no caustics).
fn transmittance(o_in: vec3<f32>, d: vec3<f32>, rng: ptr<function, u32>) -> vec3<f32> {
    var o = o_in;
    var tint = vec3<f32>(1.0);
    for (var i = 0u; i < 8u; i++) {
        let hit = intersect(o, d, INF);
        if (hit.tri == NONE) {
            return tint;
        }
        let base = P.counts.x + 6u * hit.tri;
        let m = material(scene[base].w);
        let through_glass = m.transmission > 0.0 && rng_next(rng) < m.transmission;
        if (through_glass) {
            tint *= m.base;
        } else if (m.opacity >= 1.0 || rng_next(rng) < m.opacity) {
            return vec3<f32>(0.0);
        }
        var ng = normalize(cross(f3(scene[base + 1u]), f3(scene[base + 2u])));
        if (dot(ng, d) > 0.0) {
            ng = -ng;
        }
        o = o + d * hit.t - ng * P.scalars.z;
    }
    return vec3<f32>(0.0);
}

// ---- the path ----

@compute @workgroup_size(8, 8, 1)
fn trace_main(@builtin(global_invocation_id) gid: vec3<u32>) {
    let w = P.size.x;
    let h = P.size.y;
    if (gid.x >= w || gid.y >= P.size.w) {
        return;
    }
    let x = gid.x;
    let y = P.size.z + gid.y;
    if (y >= h) {
        return;
    }
    let pixel = y * w + x;
    var rng = pcg_hash(pixel ^ pcg_hash(P.frame.x ^ pcg_hash(P.frame.y)));
    let jx = rng_next(&rng);
    let jy = rng_next(&rng);
    let nx = ((f32(x) + jx) / f32(w)) * 2.0 - 1.0;
    let ny = 1.0 - ((f32(y) + jy) / f32(h)) * 2.0;
    var o: vec3<f32>;
    var d: vec3<f32>;
    if (P.eye.w > 0.5) {
        o = P.eye.xyz + P.right.xyz * nx + P.up.xyz * ny;
        d = normalize(P.fwd.xyz);
    } else {
        o = P.eye.xyz;
        d = normalize(P.fwd.xyz + P.right.xyz * nx + P.up.xyz * ny);
        // A thin lens: the ray starts at a point on the lens and passes through where the
        // pinhole ray meets the plane of focus, so only that plane is sharp.
        if (P.fwd.w > 0.0) {
            let axis = normalize(P.fwd.xyz);
            let sharp = o + d * (P.right.w / dot(d, axis));
            let r = P.fwd.w * sqrt(rng_next(&rng));
            let a = 6.28318530718 * rng_next(&rng);
            o = o + normalize(P.right.xyz) * (r * cos(a)) + normalize(P.up.xyz) * (r * sin(a));
            d = normalize(sharp - o);
        }
    }
    let eps = P.scalars.z;
    let nee = P.frame2.y != 0u;
    var radiance = vec3<f32>(0.0);
    var throughput = vec3<f32>(1.0);
    var coverage = 0.0;
    var prev_pdf = 0.0;
    var first_albedo = vec4<f32>(0.0);
    var first_normal = vec3<f32>(0.0);
    var bounce = 0u;
    var passes = 0u;
    // At most max bounces + 1 surface vertices plus 16 coverage pass-throughs.
    for (var vertex = 0u; vertex < P.frame.z + 18u; vertex++) {
        let hit = intersect(o, d, INF);
        if (hit.tri == NONE) {
            if (bounce > 0u) {
                let de = env_local(d);
                var wgt = 1.0;
                if (nee && prev_pdf > 0.0) {
                    wgt = power(prev_pdf, env_pdf(de));
                }
                radiance += throughput * env_radiance(de) * wgt;
            } else if (P.up.w > 0.5 && P.scalars.x > 0.0 && P.env_y.w > 0.0) {
                // Ground shadow catcher: a floor resting under the model darkens the background
                // (or adds alpha on a transparent render) by the fraction of upper-hemisphere
                // environment irradiance the model blocks.
                let gn = P.env_z.xyz;
                let h0 = dot(o, gn);
                let dz = dot(d, gn);
                if (h0 > P.env_x.w && dz < -1e-5) {
                    let tg = (P.env_x.w - h0) / dz;
                    let pg = o + d * tg + gn * eps;
                    var blocked = 0.0;
                    for (var sy = 0u; sy < 2u; sy++) {
                        for (var sx = 0u; sx < 2u; sx++) {
                            let u1 = (f32(sy) + rng_next(&rng)) * 0.5;
                            let u2 = (f32(sx) + rng_next(&rng)) * 0.5;
                            let s = env_sample(u1, u2);
                            if (s.z > 0.0 && s.w > 0.0) {
                                let wi_w = env_world(s.xyz);
                                let seen = transmittance(pg, wi_w, &rng);
                                let occ = 1.0 - clamp(luminance(seen), 0.0, 1.0);
                                if (occ > 0.0) {
                                    let t = env_texel(s.xyz);
                                    let lum = luminance(env[t.y * P.frame.w + t.x].xyz);
                                    blocked += lum * s.z * occ / s.w;
                                }
                            }
                        }
                    }
                    let shadow = blocked / (4.0 * P.env_y.w);
                    if (shadow > 0.0 && shadow < 1e6) {
                        coverage = shadow;
                    }
                }
            }
            break;
        }
        let base = P.counts.x + 6u * hit.tri;
        var m = material(scene[base].w);
        let p = o + d * hit.t;
        var ng = normalize(cross(f3(scene[base + 1u]), f3(scene[base + 2u])));
        if (dot(ng, d) > 0.0) {
            ng = -ng;
        }
        if (m.opacity < 1.0 && rng_next(&rng) >= m.opacity) {
            passes += 1u;
            if (passes > 16u) {
                break;
            }
            o = p - ng * eps;
            continue;
        }
        if (bounce == 0u) {
            coverage = 1.0;
        }
        // Light the surface gives off, seen along this path.
        radiance += throughput * m.emission;
        let n0 = f3(scene[base + 3u]);
        let n1 = f3(scene[base + 4u]);
        let n2 = f3(scene[base + 5u]);
        var ns = n0 * (1.0 - hit.u - hit.v) + n1 * hit.u + n2 * hit.v;
        let len2 = dot(ns, ns);
        if (len2 > 1e-12) {
            ns = ns * inverseSqrt(len2);
        } else {
            ns = ng;
        }
        // The interpolated normal as authored (outward), before it is turned to face the ray:
        // which side of a glass surface the ray is on.
        let outward = ns;
        if (dot(ns, ng) < 0.0) {
            ns = -ns;
        }
        if (m.tex_kind != 0u) {
            apply_texture(&m, &ns, p);
        }
        if (P.frame2.w != 0u) {
            apply_decals(&m, p);
        }
        if (m.transmission > 0.0 && rng_next(&rng) < m.transmission) {
            if (bounce == 0u) {
                first_albedo = vec4<f32>(m.base, 1.0);
                first_normal = ns;
            }
            if (bounce >= P.frame.z) {
                break;
            }
            // A dielectric interface: reflect or refract about a microfacet normal (a smooth
            // surface's own normal when the glass is polished), by the exact Fresnel term.
            let entering = dot(outward, d) < 0.0;
            let eta = select(m.ior, 1.0 / m.ior, entering);
            let wo_w = -d;
            let fr = onb(ns);
            var h = ns;
            if (m.alpha > 1e-4) {
                let lo = to_local(fr, wo_w);
                if (lo.z > 0.0) {
                    h = fr * sample_vndf(lo, m.alpha, rng_next(&rng), rng_next(&rng));
                }
            }
            let cosi = dot(wo_w, h);
            if (cosi <= 0.0) {
                break;
            }
            let f = fresnel_dielectric(cosi, eta);
            var next: vec3<f32>;
            if (rng_next(&rng) < f) {
                next = reflect(d, h);
                o = p + ng * eps;
                if (dot(next, ng) <= 0.0) {
                    break;
                }
            } else {
                next = refract(d, h, eta);
                if (dot(next, next) < 0.5) {
                    break;
                }
                o = p - ng * eps;
                // What passes is tinted by the glass's colour.
                throughput *= m.base;
                if (dot(next, ng) >= 0.0) {
                    break;
                }
            }
            d = normalize(next);
            // A delta-like choice: the environment seen next is counted whole (no MIS).
            prev_pdf = 0.0;
            bounce += 1u;
            continue;
        }
        let wo_w = -d;
        if (dot(ns, wo_w) <= 1e-4) {
            ns = ng;
        }
        if (bounce == 0u) {
            first_albedo = vec4<f32>(m.base, 1.0);
            first_normal = ns;
        }
        let frame = onb(ns);
        let wo = to_local(frame, wo_w);
        let origin = p + ng * eps;
        if (nee) {
            let s = env_sample(rng_next(&rng), rng_next(&rng));
            if (s.w > 0.0) {
                let wi_w = env_world(s.xyz);
                let wi = to_local(frame, wi_w);
                if (dot(wi_w, ng) > 0.0 && wi.z > 0.0) {
                    let f = layered_eval(m, wo, wi);
                    if (any(f > vec3<f32>(0.0))) {
                        let seen = transmittance(origin, wi_w, &rng);
                        if (any(seen > vec3<f32>(0.0))) {
                            // At the last vertex no BSDF ray follows to find the environment,
                            // so this light sample carries it whole (MIS needs both strategies).
                            var wgt = 1.0;
                            if (bounce < P.frame.z) {
                                wgt = power(s.w, layered_pdf(m, wo, wi));
                            }
                            radiance += throughput * f * seen * (wi.z * wgt / s.w) * env_radiance(s.xyz);
                        }
                    }
                }
            }
        }
        if (bounce >= P.frame.z) {
            break;
        }
        let u0 = rng_next(&rng);
        let u1 = rng_next(&rng);
        let u2 = rng_next(&rng);
        let bs = layered_sample(m, wo, u0, u1, u2);
        if (!bs.ok) {
            break;
        }
        let wi_w = frame * bs.wi;
        if (dot(wi_w, ng) <= 0.0) {
            break;
        }
        throughput *= bs.weight;
        prev_pdf = bs.pdf;
        if (bounce >= 3u) {
            // Russian roulette (Arvo and Kirk 1990).
            let q = clamp(max(throughput.x, max(throughput.y, throughput.z)), 0.05, 0.95);
            if (rng_next(&rng) >= q) {
                break;
            }
            throughput /= q;
        }
        o = origin;
        d = normalize(wi_w);
        bounce += 1u;
    }
    if (bad(radiance) || any(radiance < vec3<f32>(0.0))) {
        radiance = vec3<f32>(0.0);
    }
    let limit = P.scalars.w;
    if (limit > 0.0) {
        let l = luminance(radiance);
        if (l > limit) {
            radiance *= limit / l;
        }
    }
    let value = vec4<f32>(radiance, coverage);
    let g = vec4<f32>(first_normal, 0.0);
    if (P.frame.x == 0u) {
        accum[pixel] = value;
        guide[2u * pixel] = first_albedo;
        guide[2u * pixel + 1u] = g;
    } else {
        accum[pixel] = accum[pixel] + value;
        guide[2u * pixel] = guide[2u * pixel] + first_albedo;
        guide[2u * pixel + 1u] = guide[2u * pixel + 1u] + g;
    }
}

// ---- display ----

fn aces(x: vec3<f32>) -> vec3<f32> {
    // Narkowicz 2016, "ACES Filmic Tone Mapping Curve".
    // Saturated well before 1e4; the bound keeps v * v finite.
    let v = clamp(x, vec3<f32>(0.0), vec3<f32>(1e4));
    return clamp((v * (2.51 * v + 0.03)) / (v * (2.43 * v + 0.59) + 0.14), vec3<f32>(0.0), vec3<f32>(1.0));
}

fn encode_srgb(c: f32) -> f32 {
    let v = clamp(c, 0.0, 1.0);
    return select(1.055 * pow(v, 1.0 / 2.4) - 0.055, v * 12.92, v <= 0.0031308);
}

fn byte(c: f32) -> u32 {
    return u32(clamp(floor(encode_srgb(c) * 255.0 + 0.5), 0.0, 255.0));
}

@compute @workgroup_size(8, 8, 1)
fn tonemap_main(@builtin(global_invocation_id) gid: vec3<u32>) {
    if (gid.x >= T.size.x || gid.y >= T.size.y) {
        return;
    }
    let i = gid.y * T.size.x + gid.x;
    let n = f32(max(T.size.z, 1u));
    let c = src[i];
    let cov = clamp(c.w / n, 0.0, 1.0);
    var mapped = vec3<f32>(0.0);
    if (cov > 0.0) {
        mapped = aces(c.xyz / n / cov * T.look.w);
    }
    if (bad(mapped)) {
        mapped = vec3<f32>(0.0);
    }
    var rgb = mapped;
    var a = 255u;
    if (T.size.w != 0u) {
        a = u32(clamp(floor(cov * 255.0 + 0.5), 0.0, 255.0));
    } else {
        rgb = mapped * cov + T.look.xyz * (1.0 - cov);
    }
    dst[i] = byte(rgb.x) | (byte(rgb.y) << 8u) | (byte(rgb.z) << 16u) | (a << 24u);
}
