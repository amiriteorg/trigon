import Foundation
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
    /// Faces with a material of their own, drawn over the body's.
    var faceLooks: [FaceLook] = []

    /// The vertex indices of face `face`'s triangles.
    func indices(ofFace face: UInt32) -> [UInt32] {
        var out: [UInt32] = []
        for (t, f) in triFace.enumerated() where f == face && t * 3 + 2 < indices.count {
            out += indices[t * 3...t * 3 + 2]
        }
        return out
    }
}

/// A face's own material, as the viewport draws it.
struct FaceLook: Equatable, Sendable {
    let face: UInt32
    let color: SIMD3<Float>
    let metallic: Float
    let roughness: Float
}

/// The design as drawn now. `revision` changes whenever the design does.
struct SceneSnapshot: Sendable {
    var revision: UInt64 = 0
    var bodies: [SceneBody] = []
    var min = SIMD3<Double>(repeating: 0)
    var max = SIMD3<Double>(repeating: 0)
    var isEmpty: Bool { bodies.isEmpty }

    /// The scene with each body's face materials laid on it (by the body's name).
    func dressed(_ faces: (String) -> [FaceLook]) -> SceneSnapshot {
        var s = self
        for i in s.bodies.indices { s.bodies[i].faceLooks = faces(s.bodies[i].name) }
        return s
    }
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

/// A placed component (`component.list`'s occurrences), as the Browser lists it.
struct Occurrence: Identifiable, Equatable, Sendable {
    let id: Int
    let name: String
    let grounded: Bool

    /// Grounds it, or frees it again.
    var groundCommand: (String, [String: Any]) { ("occurrence.ground", ["occurrence": name, "grounded": !grounded]) }

    /// Every occurrence in `component.list`'s answer, nested ones too, in order, each once.
    static func all(_ json: [String: Any]) -> [Occurrence] {
        var seen = Set<Int>()
        return (json["components"] as? [[String: Any]] ?? []).flatMap { ($0["children"] as? [[String: Any]]) ?? [] }.compactMap { o in
            guard let id = (o["id"] as? NSNumber)?.intValue, let name = o["name"] as? String, seen.insert(id).inserted else { return nil }
            return Occurrence(id: id, name: name, grounded: o["grounded"] as? Bool ?? false)
        }
    }
}
