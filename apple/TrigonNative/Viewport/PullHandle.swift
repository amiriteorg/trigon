import simd

/// Extrude's pull handle, as Fusion's and Shapr3D's arrows: an arrow standing on the middle of
/// the profiles being extruded, along their normal, as long as the distance. Dragging it sets
/// the distance without typing one.
struct PullHandle: Equatable {
    var base: SIMD3<Double>
    /// Unit, the way the extrusion goes.
    var normal: SIMD3<Double>
    var distance: Double

    var tip: SIMD3<Double> { base + normal * distance }

    /// On the picked profiles (all of them when none is picked): their outlines' middle, their
    /// plane's normal (from the outline's winding, Newell's method), turned over when `flipped`.
    init?(profiles: [SketchProfile], picked: Set<Int>, distance: Double, flipped: Bool = false) {
        let chosen = picked.isEmpty ? profiles : picked.sorted().filter { $0 < profiles.count }.map { profiles[$0] }
        let points = chosen.flatMap(\.outline)
        guard !points.isEmpty else { return nil }
        var n = SIMD3<Double>.zero
        for p in chosen {
            for (a, b) in zip(p.outline, p.outline.dropFirst() + p.outline.prefix(1)) {
                n += SIMD3((a.y - b.y) * (a.z + b.z), (a.z - b.z) * (a.x + b.x), (a.x - b.x) * (a.y + b.y))
            }
        }
        guard simd_length(n) > 1e-12 else { return nil }
        base = points.reduce(.zero, +) / Double(points.count)
        normal = simd_normalize(n) * (flipped ? -1 : 1)
        self.distance = distance
    }

    /// The distance along the handle's line where a ray (a finger's, from the eye) passes
    /// nearest it; nil when the ray runs along the line (nothing to read a length from).
    func along(rayOrigin o: SIMD3<Double>, direction d: SIMD3<Double>) -> Double? {
        let w = base - o
        let b = simd_dot(normal, d), c = simd_dot(d, d), dn = simd_dot(normal, w), e = simd_dot(d, w)
        let denom = c - b * b
        guard denom > 1e-9 * c else { return nil }
        return (b * e - c * dn) / denom
    }

    /// `value` on steps of `step` (the zoom's grid), so a drag lands on round sizes.
    static func snapped(_ value: Double, step: Double) -> Double {
        guard step > 0 else { return value }
        let v = (value / step).rounded() * step
        return v == 0 ? 0 : v
    }

    /// A drag's distance: `value` on the grid, but never 0, which the engine refuses: near the
    /// profile it stays one step out on the finger's side. Negative goes the other way.
    static func dragged(_ value: Double, step: Double) -> Double {
        let v = snapped(value, step: step)
        guard v == 0, step > 0 else { return v }
        return value < 0 ? -step : step
    }

    /// The extrusion as it would be, as lines: each profile's outline moved along the handle,
    /// and an edge up from each corner of it.
    func preview(_ profiles: [SketchProfile]) -> [[SIMD3<Double>]] {
        let shift = normal * distance
        var lines: [[SIMD3<Double>]] = []
        for p in profiles {
            lines.append((p.outline + p.outline.prefix(1)).map { $0 + shift })
            // Corners only: where the outline turns (a circle's many points give no edges).
            let n = p.outline.count
            for (i, q) in p.outline.enumerated() where n <= 12 || i % max(n / 8, 1) == 0 {
                lines.append([q, q + shift])
            }
        }
        return lines
    }
}
