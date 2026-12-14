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

    init(base: SIMD3<Double>, normal: SIMD3<Double>, distance: Double) {
        self.base = base
        self.normal = normal
        self.distance = distance
    }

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

    /// Fillet's and chamfer's handle: on the picked edge where it was tapped, pointing into the
    /// material between the edge's two faces (against the bisector of their normals; into the
    /// one face when only one is found), as long as `distance`. Nil when `pick` is no edge of
    /// `body`.
    init?(edge pick: Pick, in body: SceneBody, distance: Double) {
        guard pick.kind == .edge else { return nil }
        let e = body.edgePoints.map(Double.init), p = body.positions.map(Double.init)
        let point = { (k: Int) in SIMD3(e[k], e[k + 1], e[k + 2]) }
        // The edge's segment nearest the tap, and the tap put on it.
        var best: (d: Double, a: SIMD3<Double>, b: SIMD3<Double>, on: SIMD3<Double>)?
        for (k, id) in body.edgeIDs.enumerated() where Int(id) == pick.index && k * 6 + 5 < e.count {
            let a = point(k * 6), b = point(k * 6 + 3), ab = b - a
            let t = simd_length_squared(ab) > 0 ? max(0, min(1, simd_dot(pick.point - a, ab) / simd_length_squared(ab))) : 0
            let on = a + ab * t
            let d = simd_distance(on, pick.point)
            if best.map({ d < $0.d }) ?? true { best = (d, a, b, on) }
        }
        guard let seg = best else { return nil }
        // The faces on either side: triangles with both of the segment's ends among their corners.
        let near = { (q: SIMD3<Double>, r: SIMD3<Double>) in simd_distance(q, r) < 1e-6 * max(1, simd_length(r)) }
        var normals: [UInt32: SIMD3<Double>] = [:]
        for t in 0..<min(body.indices.count / 3, body.triFace.count) {
            let v = (0..<3).map { j -> SIMD3<Double> in
                let i = Int(body.indices[t * 3 + j]) * 3
                return i + 2 < p.count ? SIMD3(p[i], p[i + 1], p[i + 2]) : .zero
            }
            guard v.contains(where: { near($0, seg.a) }), v.contains(where: { near($0, seg.b) }) else { continue }
            let n = simd_cross(v[1] - v[0], v[2] - v[0])
            if simd_length(n) > 0, normals[body.triFace[t]] == nil { normals[body.triFace[t]] = simd_normalize(n) }
        }
        let sum = normals.values.reduce(SIMD3<Double>.zero, +)
        guard simd_length(sum) > 1e-9 else { return nil }
        base = seg.on
        normal = -simd_normalize(sum)
        self.distance = distance
    }

    /// Shell's, Press Pull's and Offset Face's handle: where the face was tapped, along its
    /// normal there (from its triangle nearest the tap, so curved faces work), into the body
    /// when `inward`. Nil when `pick` is no face of `body`.
    init?(face pick: Pick, in body: SceneBody, distance: Double, inward: Bool) {
        guard pick.kind == .face else { return nil }
        let p = body.positions.map(Double.init)
        var best: (d: Double, n: SIMD3<Double>)?
        for t in 0..<min(body.indices.count / 3, body.triFace.count) where Int(body.triFace[t]) == pick.index {
            let v = (0..<3).map { j -> SIMD3<Double> in
                let i = Int(body.indices[t * 3 + j]) * 3
                return i + 2 < p.count ? SIMD3(p[i], p[i + 1], p[i + 2]) : .zero
            }
            let n = simd_cross(v[1] - v[0], v[2] - v[0])
            guard simd_length(n) > 0 else { continue }
            let d = simd_distance((v[0] + v[1] + v[2]) / 3, pick.point)
            if best.map({ d < $0.d }) ?? true { best = (d, simd_normalize(n)) }
        }
        guard let found = best else { return nil }
        base = pick.point
        normal = inward ? -found.n : found.n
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
