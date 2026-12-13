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

