//! Small vector helpers and an axis-aligned rectangle.

use serde::{Deserialize, Serialize};
use std::collections::HashMap;

pub(crate) type V3 = [f64; 3];
pub(crate) type V2 = [f64; 2];

pub(crate) fn sub3(a: V3, b: V3) -> V3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
pub(crate) fn dot3(a: V3, b: V3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
pub(crate) fn cross3(a: V3, b: V3) -> V3 {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}
pub(crate) fn len3(a: V3) -> f64 {
    dot3(a, a).sqrt()
}
pub(crate) fn scale3(a: V3, s: f64) -> V3 {
    [a[0] * s, a[1] * s, a[2] * s]
}

pub(crate) fn sub2(a: V2, b: V2) -> V2 {
    [a[0] - b[0], a[1] - b[1]]
}
pub(crate) fn add2(a: V2, b: V2) -> V2 {
    [a[0] + b[0], a[1] + b[1]]
}
pub(crate) fn scale2(a: V2, s: f64) -> V2 {
    [a[0] * s, a[1] * s]
}
pub(crate) fn dot2(a: V2, b: V2) -> f64 {
    a[0] * b[0] + a[1] * b[1]
}
pub(crate) fn cross2(a: V2, b: V2) -> f64 {
    a[0] * b[1] - a[1] * b[0]
}
pub(crate) fn len2(a: V2) -> f64 {
    dot2(a, a).sqrt()
}
/// `a` rotated counter-clockwise by `deg` degrees.
pub(crate) fn rot2(a: V2, deg: f64) -> V2 {
    let (s, c) = deg.to_radians().sin_cos();
    [a[0] * c - a[1] * s, a[0] * s + a[1] * c]
}

/// An axis-aligned rectangle (in model units or sheet millimetres, as the field says).
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Rect {
    /// Lower-left corner.
    pub min: [f64; 2],
    /// Upper-right corner.
    pub max: [f64; 2],
}

impl Rect {
    /// A rectangle from its corners.
    pub fn new(min: [f64; 2], max: [f64; 2]) -> Rect {
        Rect { min, max }
    }
    /// Nothing: grows from here with [`Rect::include`].
    pub fn empty() -> Rect {
        Rect { min: [f64::INFINITY; 2], max: [f64::NEG_INFINITY; 2] }
    }
    /// True when nothing was included.
    pub fn is_empty(&self) -> bool {
        !(self.min[0] <= self.max[0] && self.min[1] <= self.max[1])
    }
    /// Grows to hold `p`.
    pub fn include(&mut self, p: [f64; 2]) {
        self.min = [self.min[0].min(p[0]), self.min[1].min(p[1])];
        self.max = [self.max[0].max(p[0]), self.max[1].max(p[1])];
    }
    /// Grows to hold `other`.
    pub fn union(&mut self, other: &Rect) {
        if !other.is_empty() {
            self.include(other.min);
            self.include(other.max);
        }
    }
    /// Width (0 when empty).
    pub fn width(&self) -> f64 {
        if self.is_empty() { 0.0 } else { self.max[0] - self.min[0] }
    }
    /// Height (0 when empty).
    pub fn height(&self) -> f64 {
        if self.is_empty() { 0.0 } else { self.max[1] - self.min[1] }
    }
    /// Moved by `d`.
    pub fn translated(&self, d: [f64; 2]) -> Rect {
        Rect { min: add2(self.min, d), max: add2(self.max, d) }
    }
    /// True when the two overlap with positive area.
    pub fn overlaps(&self, other: &Rect) -> bool {
        self.min[0] < other.max[0] && other.min[0] < self.max[0] && self.min[1] < other.max[1] && other.min[1] < self.max[1]
    }
    /// True when `other` lies inside this one (borders may touch).
    pub fn contains(&self, other: &Rect) -> bool {
        other.min[0] >= self.min[0] && other.min[1] >= self.min[1] && other.max[0] <= self.max[0] && other.max[1] <= self.max[1]
    }
}

/// Finds points that coincide within a tolerance (a hash grid with cells as large as the
/// tolerance, searching the neighbouring cells).
pub(crate) struct PointIndex<const N: usize> {
    tol: f64,
    cells: HashMap<[i64; N], Vec<u32>>,
    pub(crate) points: Vec<[f64; N]>,
}

impl<const N: usize> PointIndex<N> {
    pub(crate) fn new(tol: f64) -> Self {
        PointIndex { tol: tol.max(f64::MIN_POSITIVE), cells: HashMap::new(), points: Vec::new() }
    }

    fn key(&self, p: [f64; N]) -> [i64; N] {
        // `as` saturates on overflow and maps NaN to 0: never panics.
        p.map(|x| (x / self.tol).floor() as i64)
    }

    /// The id of the point within tolerance of `p`, adding `p` if there is none.
    pub(crate) fn insert(&mut self, p: [f64; N]) -> u32 {
        let key = self.key(p);
        let mut best: Option<(f64, u32)> = None;
        let neighbours = 3usize.pow(N as u32);
        for code in 0..neighbours {
            let mut k = key;
            let mut c = code;
            for slot in k.iter_mut() {
                *slot = slot.saturating_add((c % 3) as i64 - 1);
                c /= 3;
            }
            if let Some(ids) = self.cells.get(&k) {
                for &id in ids {
                    if let Some(q) = self.points.get(id as usize) {
                        let d2: f64 = (0..N).map(|i| (q[i] - p[i]) * (q[i] - p[i])).sum();
                        if d2 <= self.tol * self.tol && best.is_none_or(|(b, _)| d2 < b) {
                            best = Some((d2, id));
                        }
                    }
                }
            }
        }
        if let Some((_, id)) = best {
            return id;
        }
        let id = self.points.len() as u32;
        self.points.push(p);
        self.cells.entry(key).or_default().push(id);
        id
    }
}

/// Merges sorted-or-not intervals, joining those closer than `gap`.
pub(crate) fn union_intervals(mut v: Vec<(f64, f64)>, gap: f64) -> Vec<(f64, f64)> {
    v.retain(|(a, b)| b >= a);
    v.sort_by(|x, y| x.0.total_cmp(&y.0));
    let mut out: Vec<(f64, f64)> = Vec::with_capacity(v.len());
    for (a, b) in v {
        match out.last_mut() {
            Some(last) if a <= last.1 + gap => last.1 = last.1.max(b),
            _ => out.push((a, b)),
        }
    }
    out
}

/// `a` minus the union `cut` (both sorted, disjoint).
pub(crate) fn subtract_intervals(a: &[(f64, f64)], cut: &[(f64, f64)]) -> Vec<(f64, f64)> {
    let mut out = Vec::new();
    for &(s, e) in a {
        let mut start = s;
        for &(cs, ce) in cut {
            if ce <= start || cs >= e {
                continue;
            }
            if cs > start {
                out.push((start, cs));
            }
            start = start.max(ce);
            if start >= e {
                break;
            }
        }
        if start < e {
            out.push((start, e));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn intervals_merge_and_subtract() -> Result<(), String> {
        let u = union_intervals(vec![(0.0, 1.0), (0.5, 2.0), (3.0, 4.0), (4.0000001, 5.0)], 1e-6);
        if u != vec![(0.0, 2.0), (3.0, 5.0)] {
            return Err(format!("union: {u:?}"));
        }
        let s = subtract_intervals(&u, &[(1.0, 1.5), (2.5, 3.5)]);
        if s != vec![(0.0, 1.0), (1.5, 2.0), (3.5, 5.0)] {
            return Err(format!("subtract: {s:?}"));
        }
        Ok(())
    }

    #[test]
    fn point_index_welds_within_tolerance() -> Result<(), String> {
        let mut idx = PointIndex::<3>::new(1e-6);
        let a = idx.insert([1.0, 2.0, 3.0]);
        let b = idx.insert([1.0 + 5e-7, 2.0, 3.0 - 5e-7]);
        let c = idx.insert([1.0 + 5e-6, 2.0, 3.0]);
        if a != b || a == c {
            return Err(format!("ids {a} {b} {c}"));
        }
        // Hostile values do not panic.
        let _ = idx.insert([f64::NAN, f64::INFINITY, -1e300]);
        Ok(())
    }
}
