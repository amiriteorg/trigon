//! Shared test helpers: a `Result` adapter (the workspace denies unwrap/expect) and meshes.

#![allow(dead_code)]

use std::collections::HashMap;

use trigon_flow::Mesh;

pub trait Got<T> {
    fn got(self) -> Result<T, String>;
}

impl<T, E: std::fmt::Display> Got<T> for Result<T, E> {
    fn got(self) -> Result<T, String> {
        self.map_err(|e| e.to_string())
    }
}

impl<T> Got<T> for Option<T> {
    fn got(self) -> Result<T, String> {
        self.ok_or_else(|| "missing value".to_string())
    }
}

/// An icosphere of `radius` mm centred at `centre`, subdivided `levels` times (20 * 4^levels
/// triangles), outward winding.
pub fn sphere(centre: [f64; 3], radius: f64, levels: u32) -> Mesh {
    let t = (1.0 + 5f64.sqrt()) / 2.0;
    let mut v: Vec<[f64; 3]> = vec![
        [-1.0, t, 0.0],
        [1.0, t, 0.0],
        [-1.0, -t, 0.0],
        [1.0, -t, 0.0],
        [0.0, -1.0, t],
        [0.0, 1.0, t],
        [0.0, -1.0, -t],
        [0.0, 1.0, -t],
        [t, 0.0, -1.0],
        [t, 0.0, 1.0],
        [-t, 0.0, -1.0],
        [-t, 0.0, 1.0],
    ];
    let mut f: Vec<[u32; 3]> = vec![
        [0, 11, 5],
        [0, 5, 1],
        [0, 1, 7],
        [0, 7, 10],
        [0, 10, 11],
        [1, 5, 9],
        [5, 11, 4],
        [11, 10, 2],
        [10, 7, 6],
        [7, 1, 8],
        [3, 9, 4],
        [3, 4, 2],
        [3, 2, 6],
        [3, 6, 8],
        [3, 8, 9],
        [4, 9, 5],
        [2, 4, 11],
        [6, 2, 10],
        [8, 6, 7],
        [9, 8, 1],
    ];
    let normalize = |p: [f64; 3]| {
        let n = (p[0] * p[0] + p[1] * p[1] + p[2] * p[2]).sqrt();
        [p[0] / n, p[1] / n, p[2] / n]
    };
    for p in &mut v {
        *p = normalize(*p);
    }
    for _ in 0..levels {
        let mut mid: HashMap<(u32, u32), u32> = HashMap::new();
        let mut next = Vec::with_capacity(f.len() * 4);
        for tri in &f {
            let mut m = [0u32; 3];
            for e in 0..3 {
                let (a, b) = (tri[e], tri[(e + 1) % 3]);
                let key = (a.min(b), a.max(b));
                let id = *mid.entry(key).or_insert_with(|| {
                    let pa = v[a as usize];
                    let pb = v[b as usize];
                    v.push(normalize([(pa[0] + pb[0]) / 2.0, (pa[1] + pb[1]) / 2.0, (pa[2] + pb[2]) / 2.0]));
                    (v.len() - 1) as u32
                });
                m[e] = id;
            }
            next.push([tri[0], m[0], m[2]]);
            next.push([tri[1], m[1], m[0]]);
            next.push([tri[2], m[2], m[1]]);
            next.push([m[0], m[1], m[2]]);
        }
        f = next;
    }
    let positions = v.iter().map(|p| [centre[0] + radius * p[0], centre[1] + radius * p[1], centre[2] + radius * p[2]]).collect();
    Mesh { positions, triangles: f }
}

/// An axis-aligned box from `lo` to `hi`, mm.
pub fn cuboid(lo: [f64; 3], hi: [f64; 3]) -> Mesh {
    let positions = vec![
        [lo[0], lo[1], lo[2]],
        [hi[0], lo[1], lo[2]],
        [hi[0], hi[1], lo[2]],
        [lo[0], hi[1], lo[2]],
        [lo[0], lo[1], hi[2]],
        [hi[0], lo[1], hi[2]],
        [hi[0], hi[1], hi[2]],
        [lo[0], hi[1], hi[2]],
    ];
    let triangles =
        vec![[0, 2, 1], [0, 3, 2], [4, 5, 6], [4, 6, 7], [0, 1, 5], [0, 5, 4], [1, 2, 6], [1, 6, 5], [2, 3, 7], [2, 7, 6], [3, 0, 4], [3, 4, 7]];
    Mesh { positions, triangles }
}

/// Schiller-Naumann sphere drag correlation.
pub fn schiller_naumann(re: f64) -> f64 {
    24.0 / re * (1.0 + 0.15 * re.powf(0.687))
}
