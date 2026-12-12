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
}

/// The design as drawn now. `revision` changes whenever the design does.
struct SceneSnapshot: Sendable {
    var revision: UInt64 = 0
    var bodies: [SceneBody] = []
    var min = SIMD3<Double>(repeating: 0)
    var max = SIMD3<Double>(repeating: 0)
    var isEmpty: Bool { bodies.isEmpty }
}

/// One step of the design's history.
struct Feature: Identifiable, Sendable, Equatable {
    let id: UInt64
    let name: String
    let kind: String
    let suppressed: Bool
    let rolledBack: Bool
    let error: String?
    let warning: String?
}

enum EngineError: LocalizedError {
    case failed(String)
    var errorDescription: String? { if case let .failed(why) = self { why } else { nil } }
}

/// Trigon's engine (Rust, crates/trigon-core). An actor: commands run one at a time, off the
/// main thread, so modelling never stalls a frame of the viewport.
actor Engine {
    private let core: OpaquePointer

    init() {
        core = tc_new()
    }

    deinit {
        tc_free(core)
    }

    /// The JSON a call returned: its "ok" value, or its "error" thrown.
    private func result(_ s: UnsafeMutablePointer<CChar>?) throws -> Any {
        guard let s else { throw EngineError.failed("the engine returned nothing") }
        defer { tc_string_free(s) }
        let data = Data(bytes: s, count: strlen(s))
        let object = try JSONSerialization.jsonObject(with: data, options: [.fragmentsAllowed]) as? [String: Any] ?? [:]
        if let error = object["error"] as? String { throw EngineError.failed(error) }
        return object["ok"] ?? NSNull()
    }

    @discardableResult
    func open(_ url: URL) throws -> Any { try result(tc_open(core, url.path)) }

    @discardableResult
    func save(_ url: URL) throws -> Any { try result(tc_save(core, url.path)) }

    /// Runs an engine command (`solid.box`, `solid.fillet`, `edit.undo`…) with its parameters.
    @discardableResult
    func execute(_ command: String, _ params: [String: Any] = [:]) throws -> Any {
        let json = try JSONSerialization.data(withJSONObject: params)
        let text = String(decoding: json, as: UTF8.self)
        return try result(tc_execute(core, command, text))
    }

    var revision: UInt64 { tc_revision(core) }

    /// The sketch being edited, or nil.
    func sketch() -> SketchInfo? {
        guard let value = try? result(tc_sketch(core)) as? [String: Any] else { return nil }
        return SketchInfo(json: value)
    }

    /// A sketch's closed profiles.
    func profiles(of sketch: String) -> [SketchProfile] {
        guard let list = try? result(tc_profiles(core, sketch)) as? [[String: Any]] else { return [] }
        return list.compactMap(SketchProfile.init(json:))
    }

    /// Renders what `camera` sees with Trigon's path tracer into a PNG in the temporary folder,
    /// and how long it took (milliseconds).
    func render(camera: Camera, width: Int, height: Int, samples: Int) throws -> (url: URL, ms: Double) {
        let url = FileManager.default.temporaryDirectory.appendingPathComponent("Trigon render \(UUID().uuidString.prefix(6)).png")
        var eye = [camera.eye.x, camera.eye.y, camera.eye.z]
        var target = [camera.focus.x, camera.focus.y, camera.focus.z]
        var up = [camera.upward.x, camera.upward.y, camera.upward.z]
        let answer = try result(tc_render(core, url.path, UInt32(width), UInt32(height), UInt32(samples), &eye, &target, &up, camera.fov)) as? [String: Any]
        return (url, (answer?["render_ms"] as? NSNumber)?.doubleValue ?? 0)
    }

    /// The history, in order.
    func timeline() -> [Feature] {
        guard let value = try? result(tc_timeline(core)) as? [String: Any], let list = value["features"] as? [[String: Any]] else { return [] }
        return list.compactMap { f in
            guard let id = (f["id"] as? NSNumber)?.uint64Value, let name = f["name"] as? String else { return nil }
            return Feature(id: id, name: name, kind: f["kind"] as? String ?? "", suppressed: f["suppressed"] as? Bool ?? false,
                           rolledBack: f["rolled_back"] as? Bool ?? false, error: f["error"] as? String, warning: f["warning"] as? String)
        }
    }

    /// The visible bodies, copied into Swift arrays.
    func scene() -> SceneSnapshot {
        guard let scene = tc_scene(core) else { return SceneSnapshot() }
        defer { tc_scene_free(scene) }
        var snapshot = SceneSnapshot(revision: tc_scene_revision(scene))
        var lo = [Float](repeating: 0, count: 3), hi = [Float](repeating: 0, count: 3)
        if tc_scene_bounds(scene, &lo, &hi) {
            snapshot.min = SIMD3(Double(lo[0]), Double(lo[1]), Double(lo[2]))
            snapshot.max = SIMD3(Double(hi[0]), Double(hi[1]), Double(hi[2]))
        }
        for i in 0..<tc_scene_body_count(scene) {
            var b = TcBody()
            guard tc_scene_body(scene, i, &b) else { continue }
            func copy<T>(_ p: UnsafePointer<T>?, _ n: Int) -> [T] { p.map { Array(UnsafeBufferPointer(start: $0, count: n)) } ?? [] }
            let v = Int(b.vertex_count), n = Int(b.index_count), s = Int(b.segment_count)
            snapshot.bodies.append(SceneBody(
                id: Int(i),
                name: b.name.map { String(cString: $0) } ?? "Body",
                positions: copy(b.positions, v * 3),
                normals: copy(b.normals, v * 3),
                indices: copy(b.indices, n),
                triFace: copy(b.tri_face, n / 3),
                edgePoints: copy(b.edge_points, s * 6),
                edgeIDs: copy(b.edge_ids, s),
                color: SIMD3(b.color.0, b.color.1, b.color.2),
                metallic: b.metallic,
                roughness: b.roughness))
        }
        return snapshot
    }
}
