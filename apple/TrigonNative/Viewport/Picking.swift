import simd

/// What a pick found: a whole body, a face or an edge of one, or a sketch curve, and the world
/// point under the finger.
struct Pick: Equatable {
    /// A face or edge of a body (from the GPU's pick pass), a whole body (the Body filter, a
    /// double tap or the Browser), or a curve of a shown sketch.
    enum Kind: UInt32 { case body = 0, face = 1, edge = 2, curve = 3 }
    var kind: Kind
    var body: Int
    var index: Int
    var point: SIMD3<Double>
    /// A curve's sketch, by name, and its id.
    var sketch: String?
    var curve: String?

    /// A body pick's index: the pick id's index bits all set, so no face or edge has it.
    static let wholeBody = 0xFFFFF

    /// Body `body` itself, picked at `point`.
    static func body(_ body: Int, at point: SIMD3<Double> = .zero) -> Pick {
        Pick(kind: .body, body: body, index: wholeBody, point: point)
    }

    /// The body this pick is on, as a pick of its own.
    var wholeBody: Pick { Pick.body(body, at: point) }

    /// The same thing picked, wherever on it (a selection holds each thing once).
    func same(as other: Pick) -> Bool {
        kind == other.kind && body == other.body && index == other.index && sketch == other.sketch && curve == other.curve
    }
}

/// The selection's rules, apart from the viewport: a plain pick replaces the selection, an
/// extending one adds it or takes it out when it is in already; nothing picked clears the
/// selection unless extending. Each thing is in it once, in the order it was picked.
enum Selection {
    static func picking(_ pick: Pick?, in selection: [Pick], extend: Bool) -> [Pick] {
        guard let pick else { return extend ? selection : [] }
        guard extend else { return [pick] }
        var next = selection
        if let i = next.firstIndex(where: { $0.same(as: pick) }) { next.remove(at: i) } else { next.append(pick) }
        return next
    }
}

/// What a tap on the model selects: whatever it lands on (an edge it is right on, else the face),
/// or only bodies, faces or edges, as Fusion's and SolidCraft's selection filters.
enum SelectionFilter: String, CaseIterable, Identifiable {
    case auto = "Auto", body = "Bodies", face = "Faces", edge = "Edges"
    var id: String { rawValue }
    /// The pick kinds a tap looks for under this filter.
    var kinds: Set<Pick.Kind> {
        switch self {
        case .auto, .body: [.face, .edge]
        case .face: [.face]
        case .edge: [.edge]
        }
    }
    var symbol: String {
        switch self {
        case .auto: "cursorarrow.rays"
        case .body: "cube"
        case .face: "square.on.square.dashed"
        case .edge: "line.diagonal"
        }
    }
}

/// How far screen point `s` is from a polyline, in points.
func distance(from s: SIMD2<Double>, toPolyline pts: [SIMD2<Double>]) -> Double {
    zip(pts, pts.dropFirst()).reduce(Double.infinity) { best, seg in
        let (a, b) = seg, d = b - a, len2 = simd_length_squared(d)
        let t = len2 > 1e-12 ? min(max(simd_dot(s - a, d) / len2, 0), 1) : 0
        return min(best, simd_distance(s, a + d * t))
    }
}

/// The pick pass around a finger, and the choice of what the finger meant.
struct PickWindow {
    let width: Int
    let height: Int
    let centre: (Int, Int)
    let ids: [UInt32]
    let depths: [Float]

    struct Hit { var kind: Pick.Kind; var body: Int; var index: Int; var x: Int; var y: Int; var depth: Float }

    private func decode(_ id: UInt32, x: Int, y: Int) -> Hit? {
        guard id != 0, let kind = Pick.Kind(rawValue: id >> 30) else { return nil }
        return Hit(kind: kind, body: Int((id >> 20) & 0x3FF), index: Int(id & 0xFFFFF), x: x, y: y, depth: depths[y * width + x])
    }

    /// What the finger meant: an edge it is right on (within `edgeTight` pixels) first; else the
    /// face under its centre; else an edge it came near (within `edgeRadius`); else the nearest
    /// face within `radius`. Small edges are taken by coming close and small faces by landing
    /// inside them, and a tap near an edge but inside a face still gets the face.
    func best(edgeTight: Double, edgeRadius: Double, radius: Double, kinds: Set<Pick.Kind> = [.face, .edge]) -> Hit? {
        var nearestEdge: (Double, Hit)?
        var nearestFace: (Double, Hit)?
        var centreFace: Hit?
        for y in 0..<height {
            for x in 0..<width {
                guard let hit = decode(ids[y * width + x], x: x, y: y), kinds.contains(hit.kind) else { continue }
                let d = hypot(Double(x - centre.0), Double(y - centre.1))
                if hit.kind == .edge, d <= edgeRadius, d < (nearestEdge?.0 ?? .infinity) { nearestEdge = (d, hit) }
                if hit.kind == .face, d <= radius, d < (nearestFace?.0 ?? .infinity) { nearestFace = (d, hit) }
                if hit.kind == .face, x == centre.0, y == centre.1 { centreFace = hit }
            }
        }
        if let e = nearestEdge, e.0 <= edgeTight { return e.1 }
        if let f = centreFace { return f }
        return nearestEdge?.1 ?? nearestFace?.1
    }
}

/// Everything under a finger, front to back, for picking what is hidden behind (hold a finger
/// on the model). The GPU's pick pass sees only the nearest surface; this follows the finger's
/// ray through every body's triangles.
enum PickStack {
    /// Each body the ray from `origin` along `direction` meets, nearest first, as the face it
    /// meets first on that body (a body is listed once), numbered by its scene id as
    /// selections number bodies.
    static func under(_ bodies: [SceneBody], origin: SIMD3<Double>, direction: SIMD3<Double>) -> [Pick] {
        let d = simd_normalize(direction)
        var hits: [(t: Double, pick: Pick)] = []
        for body in bodies {
            var nearest: (t: Double, face: UInt32)?
            let p = body.positions, ix = body.indices
            let vertex = { (i: UInt32) -> SIMD3<Double> in
                let k = Int(i) * 3
                return SIMD3(Double(p[k]), Double(p[k + 1]), Double(p[k + 2]))
            }
            var tri = 0
            while tri * 3 + 2 < ix.count {
                defer { tri += 1 }
                let (i0, i1, i2) = (ix[tri * 3], ix[tri * 3 + 1], ix[tri * 3 + 2])
                guard Int(max(i0, i1, i2)) * 3 + 2 < p.count,
                      let t = hit(origin, d, vertex(i0), vertex(i1), vertex(i2)) else { continue }
                if nearest.map({ t < $0.t }) ?? true { nearest = (t, tri < body.triFace.count ? body.triFace[tri] : 0) }
            }
            if let n = nearest {
                hits.append((n.t, Pick(kind: .face, body: body.id, index: Int(n.face), point: origin + d * n.t)))
            }
        }
        return hits.sorted { $0.t < $1.t }.map(\.pick)
    }

    /// Where the ray meets triangle a b c (Möller–Trumbore), either side; nil when it misses or
    /// the triangle is behind the eye.
    private static func hit(_ o: SIMD3<Double>, _ d: SIMD3<Double>, _ a: SIMD3<Double>, _ b: SIMD3<Double>, _ c: SIMD3<Double>) -> Double? {
        let e1 = b - a, e2 = c - a
        let h = simd_cross(d, e2)
        let det = simd_dot(e1, h)
        guard abs(det) > 1e-12 else { return nil }
        let f = 1 / det, s = o - a
        let u = f * simd_dot(s, h)
        guard u >= 0, u <= 1 else { return nil }
        let q = simd_cross(s, e1)
        let v = f * simd_dot(d, q)
        guard v >= 0, u + v <= 1 else { return nil }
        let t = f * simd_dot(e2, q)
        return t > 1e-9 ? t : nil
    }
}
