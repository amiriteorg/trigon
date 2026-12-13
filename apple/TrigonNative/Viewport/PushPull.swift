import simd

/// A face held for pushing or pulling: its normal, its outline, and how a finger's drag turns
/// into millimetres along that normal.
struct PushPull: Equatable {
    /// Where the face was picked, and its outward normal there.
    let point: SIMD3<Double>
    let normal: SIMD3<Double>
    /// The face's outline: its triangles' edges that only one of its triangles has.
    let outline: [(SIMD3<Double>, SIMD3<Double>)]
    /// How far the face has moved along its normal, millimetres (out is positive).
    var distance = 0.0

    static func == (a: PushPull, b: PushPull) -> Bool { a.point == b.point && a.normal == b.normal && a.distance == b.distance }

    /// The face `face` of `body` (from the scene's mesh), held at `point`. Nil for a face with
    /// no triangles, or a curved one (no single normal to push along).
    init?(body: SceneBody, face: Int, point: SIMD3<Double>) {
        var normal = SIMD3<Double>()
        var count: [Edge: Int] = [:]
        var corners: [Edge: (SIMD3<Double>, SIMD3<Double>)] = [:]
        func p(_ i: UInt32) -> SIMD3<Double> {
            let k = Int(i) * 3
            return SIMD3(Double(body.positions[k]), Double(body.positions[k + 1]), Double(body.positions[k + 2]))
        }
        var normals: [SIMD3<Double>] = []
        for t in 0..<body.triFace.count where Int(body.triFace[t]) == face {
            let ids = (body.indices[t * 3], body.indices[t * 3 + 1], body.indices[t * 3 + 2])
            let (a, b, c) = (p(ids.0), p(ids.1), p(ids.2))
            let n = simd_cross(b - a, c - a)
            if simd_length(n) > 1e-12 { normals.append(simd_normalize(n)) }
            normal += n
            for (u, v) in [(ids.0, ids.1), (ids.1, ids.2), (ids.2, ids.0)] {
                let e = Edge(u, v, body: body)
                count[e, default: 0] += 1
                corners[e] = (p(u), p(v))
            }
        }
        guard simd_length(normal) > 1e-12 else { return nil }
        let n = simd_normalize(normal)
        // Flat only: every triangle within a degree of the face's normal.
        guard normals.allSatisfy({ simd_dot($0, n) > cos(.pi / 180) }) else { return nil }
        self.point = point
        self.normal = n
        self.outline = count.filter { $0.value == 1 }.compactMap { corners[$0.key] }
    }

    /// An edge by its corners' positions (vertices repeat across triangles), either way round.
    private struct Edge: Hashable {
        let a: SIMD3<Int64>, b: SIMD3<Int64>
        init(_ u: UInt32, _ v: UInt32, body: SceneBody) {
            func q(_ i: UInt32) -> SIMD3<Int64> {
                let k = Int(i) * 3
                return SIMD3(Int64((Double(body.positions[k]) * 1e5).rounded()), Int64((Double(body.positions[k + 1]) * 1e5).rounded()),
                             Int64((Double(body.positions[k + 2]) * 1e5).rounded()))
            }
            let (x, y) = (q(u), q(v))
            let swap = (x.x, x.y, x.z) > (y.x, y.y, y.z)
            a = swap ? y : x
            b = swap ? x : y
        }
    }

    /// The distance a drag of `drag` points means, given where the normal goes on screen: the
    /// drag measured along the normal's screen direction, divided by the screen length of one
    /// millimetre of normal. Nil when the normal points at the viewer (no direction to drag).
    static func distance(drag: SIMD2<Double>, from point: SIMD3<Double>, normal: SIMD3<Double>,
                         project: (SIMD3<Double>) -> SIMD2<Double>?) -> Double? {
        guard let a = project(point), let b = project(point + normal) else { return nil }
        let axis = b - a
        let perMM = simd_length(axis)
        guard perMM > 1e-3 else { return nil }
        return simd_dot(drag, axis / perMM) / perMM
    }

    /// The preview: the outline moved by `distance`, and the arrow from the picked point.
    var preview: [[SIMD3<Double>]] {
        let d = normal * distance
        return outline.map { [$0.0 + d, $0.1 + d] } + [[point, point + d]]
    }
}

/// An edge held for rounding: a drag away from it sets the fillet's radius.
struct EdgeRound: Equatable {
    let body: String
    let index: Int
    /// The edge's segments, world millimetres.
    let segments: [(SIMD3<Double>, SIMD3<Double>)]
    var radius = 0.0

    static func == (a: EdgeRound, b: EdgeRound) -> Bool { a.body == b.body && a.index == b.index && a.radius == b.radius }

    init?(body: SceneBody, edge: Int) {
        var segs: [(SIMD3<Double>, SIMD3<Double>)] = []
        for (k, id) in body.edgeIDs.enumerated() where Int(id) == edge {
            let p = body.edgePoints[(k * 6)..<(k * 6 + 6)].map(Double.init)
            segs.append((SIMD3(p[0], p[1], p[2]), SIMD3(p[3], p[4], p[5])))
        }
        guard !segs.isEmpty else { return nil }
        self.body = body.name
        self.index = edge
        self.segments = segs
    }

    /// The radius a drag of `drag` points from `start` means: how far across the edge (on
    /// screen, square to it near the start) the finger went, at `mmPerPoint` there.
    func radius(drag: SIMD2<Double>, start: SIMD2<Double>, mmPerPoint: Double, project: (SIMD3<Double>) -> SIMD2<Double>?) -> Double {
        // The segment nearest the start gives the edge's direction on screen there.
        var best: (Double, SIMD2<Double>)?
        for (a, b) in segments {
            guard let sa = project(a), let sb = project(b) else { continue }
            let ab = sb - sa
            let t = simd_length_squared(ab) > 1e-9 ? max(0, min(1, simd_dot(start - sa, ab) / simd_length_squared(ab))) : 0
            let d = simd_distance(start, sa + ab * t)
            if best.map({ d < $0.0 }) ?? true { best = (d, ab) }
        }
        guard let dir = best?.1, simd_length(dir) > 1e-6 else { return simd_length(drag) * mmPerPoint }
        let along = simd_normalize(dir)
        let across = drag - along * simd_dot(drag, along)
        return simd_length(across) * mmPerPoint
    }

    /// The preview: the edge itself, bright.
    var preview: [[SIMD3<Double>]] { segments.map { [$0.0, $0.1] } }
}
