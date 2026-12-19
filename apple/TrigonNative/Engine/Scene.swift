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
    var ior: Float = 1.5
    var transmission: Float = 0
    var clearcoat: Float = 0
    var clearcoatRoughness: Float = 0.03
    var emission: SIMD3<Float> = .zero
    var texKind: UInt32 = 0
    var tex: SIMD4<Float> = .zero
    /// A study's result per vertex, 0 to 1 of its largest; empty when none is shown.
    var values: [Float] = []
    /// A shown natural mode's movement per vertex (x, y, z, the largest 1): the body swings in
    /// it. Empty when it does not.
    var motion: [Float] = []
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

/// How far a body swings in its mode at a moment: a sixteenth of the model's size each way,
/// once every 1.6 seconds, so a mode reads clearly at any scale.
enum ModeSwing {
    static let period = 1.6

    static func amplitude(time: Double, modelSize: Double) -> Float {
        Float(modelSize / 16 * sin(2 * .pi * time / period))
    }
}

/// A face's own material, as the viewport draws it.
struct FaceLook: Equatable, Sendable {
    let face: UInt32
    let color: SIMD3<Float>
    let metallic: Float
    let roughness: Float
    var ior: Float = 1.5
    var transmission: Float = 0
    var clearcoat: Float = 0
    var clearcoatRoughness: Float = 0.03
    var emission: SIMD3<Float> = .zero
    var texKind: UInt32 = 0
    var tex: SIMD4<Float> = .zero
}

/// A picture placed in the design (a canvas, or a decal on a face), copied out of the engine.
struct SceneImage: Sendable {
    /// Bottom-left, bottom-right, top-right and top-left, in the world (mm).
    let corners: [SIMD3<Float>]
    let opacity: Float
    let width: Int
    let height: Int
    /// RGBA, rows from the top.
    let rgba: [UInt8]
    /// Triangles of image coordinates (s, t from the bottom-left) it shows through; empty: all.
    let cover: [SIMD2<Float>]
    let decal: Bool

    /// The picture as triangles to draw: position and texture coordinate (u right, v down) per
    /// corner, three per triangle. Image coordinates map onto the picture's corners, so a
    /// decal's cover lands on the part of its face it covers.
    var triangles: [(position: SIMD3<Float>, uv: SIMD2<Float>)] {
        guard corners.count == 4 else { return [] }
        let st: [SIMD2<Float>] = cover.isEmpty ? [SIMD2(0, 0), SIMD2(1, 0), SIMD2(1, 1), SIMD2(0, 0), SIMD2(1, 1), SIMD2(0, 1)] : cover
        let (o, along, up) = (corners[0], corners[1] - corners[0], corners[3] - corners[0])
        return st.map { p in (o + along * p.x + up * p.y, SIMD2(p.x, 1 - p.y)) }
    }
}

/// The design as drawn now. `revision` changes whenever the design does.
struct SceneSnapshot: Sendable {
    var revision: UInt64 = 0
    var bodies: [SceneBody] = []
    /// Canvases and decals.
    var images: [SceneImage] = []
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
    /// The component it places.
    var component: Int?
    /// The placement origin in its parent's frame, in engine millimetres.
    var origin: SIMD3<Double>?
    /// The component whose coordinate frame contains this placement.
    var parent: Int?
    /// Unit axes of this placement in its parent frame, before any draft turn.
    var placementAxes: simd_double3x3?

    func canMatch(_ other: Occurrence) -> Bool {
        parent != nil && parent == other.parent && id != other.id && origin != nil && other.origin != nil
    }

    /// Grounds it, or frees it again.
    var groundCommand: (String, [String: Any]) { ("occurrence.ground", ["occurrence": name, "grounded": !grounded]) }

    /// Linked copies share a source. Address just the selected placement by ID.
    var placementGroundCommand: (String, [String: Any]) {
        ("occurrence.ground", ["occurrence": id, "grounded": !grounded])
    }

    /// Deletes its component and the bodies in it, as one undo step; nil without a component.
    var deleteCommand: (String, [String: Any])? { component.map { ("trigon.delete_component", ["component": $0]) } }

    /// Deletes bodies (gone from here on in the history).
    static func deleteBodies(_ names: [String]) -> (String, [String: Any]) { ("solid.remove", ["bodies": names]) }

    /// Every occurrence in `component.list`'s answer, nested ones too, in order, each once.
    static func all(_ json: [String: Any]) -> [Occurrence] {
        var seen = Set<Int>()
        let components = json["components"] as? [[String: Any]] ?? []
        return components.flatMap { component in
            (component["children"] as? [[String: Any]] ?? []).map { (component["id"] as? Int, $0) }
        }.compactMap { parent, o in
            guard let id = (o["id"] as? NSNumber)?.intValue, let name = o["name"] as? String, seen.insert(id).inserted else { return nil }
            var copy = Occurrence(id: id, name: name, grounded: o["grounded"] as? Bool ?? false, component: (o["component"] as? NSNumber)?.intValue)
            copy.parent = parent
            if let transform = o["transform"] as? [[Double]], transform.count == 4,
               transform.allSatisfy({ $0.count == 4 && $0.allSatisfy(\.isFinite) }), transform[3][3] == 1 {
                let t = transform[3]
                copy.origin = SIMD3(t[0], t[1], t[2])
                let axes = transform.prefix(3).map { SIMD3($0[0], $0[1], $0[2]) }
                let basis = simd_double3x3(columns: (axes[0], axes[1], axes[2]))
                // A scaled or sheared transform would change the distance the user entered.
                let error = basis.transpose * basis - matrix_identity_double3x3
                if transform.prefix(3).allSatisfy({ $0[3] == 0 }),
                   (0..<3).allSatisfy({ simd_length(error[$0]) < 1e-8 }) {
                    copy.placementAxes = basis
                }
            }
            return copy
        }
    }
}
