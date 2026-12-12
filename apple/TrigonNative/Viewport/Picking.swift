import simd

/// What a pick found: a face or an edge of a body, and the world point under the finger.
struct Pick: Equatable {
    enum Kind: UInt32 { case face = 1, edge = 2 }
    var kind: Kind
    var body: Int
    var index: Int
    var point: SIMD3<Double>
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
    func best(edgeTight: Double, edgeRadius: Double, radius: Double) -> Hit? {
        var nearestEdge: (Double, Hit)?
        var nearestFace: (Double, Hit)?
        var centreFace: Hit?
        for y in 0..<height {
            for x in 0..<width {
                guard let hit = decode(ids[y * width + x], x: x, y: y) else { continue }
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
