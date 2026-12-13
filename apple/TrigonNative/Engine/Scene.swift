import simd

/// One body of the design, copied out of the engine for the GPU.
struct SceneBody: Identifiable, Sendable {
    let id: Int
    let name: String
    let positions: [Float]
    let normals: [Float]
    let indices: [UInt32]
    let triFace: [UInt32]
    let edgePoints: [Float]
    let edgeIDs: [UInt32]
    let color: SIMD3<Float>
    let metallic: Float
    let roughness: Float
    /// A study's result per vertex, 0 to 1 of its largest; empty when none is shown.
    var values: [Float] = []
}

/// The design as drawn now. `revision` changes whenever the design does.
struct SceneSnapshot: Sendable {
    var revision: UInt64 = 0
    var bodies: [SceneBody] = []
    var min = SIMD3<Double>(repeating: 0)
    var max = SIMD3<Double>(repeating: 0)
    var isEmpty: Bool { bodies.isEmpty }
}


/// A curve of a finished sketch that is shown: its id and its world polyline.
struct ShownCurve: Equatable, Sendable {
    let id: String
    let points: [SIMD3<Double>]
}

/// A finished sketch drawn in the viewport, whose curves a tap can pick (Loft's sections,
/// Sweep's profile and path).
struct ShownSketch: Equatable, Sendable {
    let name: String
    let curves: [ShownCurve]

    /// The curve of `sketches` nearest screen point `s` within `radius` points, as a pick.
    static func curve(in sketches: [ShownSketch], near s: SIMD2<Double>, radius: Double,
                      project: (SIMD3<Double>) -> SIMD2<Double>?) -> Pick? {
        var best: (Pick, Double)?
        for sketch in sketches {
            for c in sketch.curves {
                let dist = distance(from: s, toPolyline: c.points.compactMap(project))
                if dist <= radius, dist < (best?.1 ?? .infinity) {
                    best = (Pick(kind: .curve, body: -1, index: -1, point: c.points.first ?? .zero, sketch: sketch.name, curve: c.id), dist)
                }
            }
        }
        return best?.0
    }
}
