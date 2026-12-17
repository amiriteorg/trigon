import Foundation
import CoreGraphics
import simd

/// One step of the design's history.
struct Feature: Identifiable, Sendable, Equatable {
    let id: UInt64
    let name: String
    let kind: String
    let suppressed: Bool
    let rolledBack: Bool
    let error: String?
    let warning: String?
    /// Whether it is drawn (a sketch can be hidden; other features always are).
    var visible = true
}

/// A body as the Browser lists it: shown or hidden.
struct BodyState: Identifiable, Sendable, Equatable {
    let name: String
    let visible: Bool
    /// The component instance it is in, if any (joints tie occurrences).
    var occurrence: String?
    var id: String { name }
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
    func open(_ url: URL, location: URL?) throws -> Any { try result(tc_open_at(core, url.path, location?.path)) }

    @discardableResult
    func save(_ url: URL, location: URL?) throws -> Any { try result(tc_save_at(core, url.path, location?.path)) }

    /// Runs an engine command (`solid.box`, `solid.fillet`, `edit.undo`…) with its parameters.
    @discardableResult
    func execute(_ command: String, _ params: [String: Any] = [:]) throws -> Any {
        let json = try JSONSerialization.data(withJSONObject: params)
        let text = String(decoding: json, as: UTF8.self)
        return try result(tc_execute(core, command, text))
    }

    /// Runs a command and says whether it recorded an undo step. Counted within this one call
    /// (no suspension), so another command running meanwhile is never taken for this one's step.
    func executeRecording(_ command: String, _ params: [String: Any] = [:]) throws -> (answer: Any, recorded: Bool) {
        let before = steps
        let answer = try execute(command, params)
        return (answer, steps != before)
    }

    /// How many undo steps the engine's commands have recorded.
    private var steps: Int { ((try? execute("trigon.history")) as? [String: Any])?["steps"] as? Int ?? 0 }

    var revision: UInt64 { tc_revision(core) }

    /// Runs a stress study (see `Core::simulate`); blocks this actor while it solves.
    func simulate(_ study: [String: Any]) throws -> [String: Any] {
        let text = String(decoding: try JSONSerialization.data(withJSONObject: study), as: UTF8.self)
        return try result(tc_simulate(core, text)) as? [String: Any] ?? [:]
    }

    /// What the viewport shows of the last study: `stress`, `displacement`, or nil.
    func setSimField(_ field: String?) {
        _ = try? result(tc_set_sim_field(core, field))
    }

    /// The Render workspace's looks: library, assignments, scene.
    func looks() -> Looks {
        (try? result(tc_looks(core)) as? [String: Any]).map { Looks(json: $0) } ?? Looks()
    }

    /// Changes the looks (see `Core::set_look`), and answers them after the change.
    func setLook(_ change: [String: Any]) throws -> Looks {
        let text = String(decoding: try JSONSerialization.data(withJSONObject: change), as: UTF8.self)
        guard let json = try result(tc_set_look(core, text)) as? [String: Any] else { throw EngineError.failed("no looks") }
        return Looks(json: json)
    }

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

    /// Starts a detached progressive path-tracing session for the viewport at `width` × `height`.
    func startLiveTrace(camera: Camera, width: Int, height: Int) -> LiveTraceSession? {
        var eye = [camera.eye.x, camera.eye.y, camera.eye.z]
        var target = [camera.focus.x, camera.focus.y, camera.focus.z]
        var up = [camera.upward.x, camera.upward.y, camera.upward.z]
        guard let raw = tc_live_trace_start(core, UInt32(width), UInt32(height), &eye, &target, &up, camera.fov) else { return nil }
        return LiveTraceSession(raw: raw, width: width, height: height)
    }

    /// An engineering drawing of the design (PDF, SVG or DXF by `ext`) in the temporary
    /// folder, and the sheet and scale it was drawn at.
    func drawing(ext: String, name: String, options: [String: Any] = [:]) throws -> (url: URL, note: String) {
        let url = FileManager.default.temporaryDirectory.appendingPathComponent("\(name).\(ext)")
        let text = String(decoding: try JSONSerialization.data(withJSONObject: options), as: UTF8.self)
        let answer = try result(tc_drawing_with(core, url.path, text)) as? [String: Any]
        let note = [answer?["sheet"] as? String, answer?["scale"] as? String].compactMap { $0 }.joined(separator: ", ")
        return (url, note)
    }

    /// The history, in order.
    func timeline() -> [Feature] {
        guard let value = try? result(tc_timeline(core)) as? [String: Any], let list = value["features"] as? [[String: Any]] else { return [] }
        return list.compactMap { f in
            guard let id = (f["id"] as? NSNumber)?.uint64Value, let name = f["name"] as? String else { return nil }
            return Feature(id: id, name: name, kind: f["kind"] as? String ?? "", suppressed: f["suppressed"] as? Bool ?? false,
                           rolledBack: f["rolled_back"] as? Bool ?? false, error: f["error"] as? String, warning: f["warning"] as? String,
                           visible: f["visible"] as? Bool ?? true)
        }
    }

    /// The finished sketches that are shown: each curve's id and world polyline.
    func shownSketches() -> [ShownSketch] {
        guard let value = try? result(tc_shown_sketches(core)) as? [String: Any], let list = value["sketches"] as? [[String: Any]] else { return [] }
        return list.map { s in
            let lines = (s["polylines"] as? [[[Double]]] ?? []).map { line in line.compactMap { p in p.count == 3 ? SIMD3(p[0], p[1], p[2]) : nil } }
            let ids = s["ids"] as? [String] ?? []
            return ShownSketch(name: s["name"] as? String ?? "", curves: lines.enumerated().map { i, line in
                ShownCurve(id: i < ids.count ? ids[i] : "", points: line)
            })
        }
    }

    /// The Parameters table: user parameters, then every feature's and dimension's input.
    func parameters() -> [Parameter] {
        (try? execute("parameters.list") as? [String: Any]).map(Parameter.rows) ?? []
    }

    /// The design's configurations.
    func configurations() -> ConfigTable {
        (try? execute("config.table") as? [String: Any]).map(ConfigTable.init) ?? ConfigTable()
    }

    /// The design's placed components, nested ones too.
    func occurrences() -> [Occurrence] {
        (try? execute("component.list") as? [String: Any]).map(Occurrence.all) ?? []
    }

    /// The design's joints, by name.
    func joints() -> [String] {
        let list = (try? execute("joint.list") as? [String: Any])?["joints"] as? [[String: Any]] ?? []
        return list.compactMap { $0["name"] as? String }
    }

    /// Every body, shown or hidden.
    func bodies() -> [BodyState] {
        guard let value = try? result(tc_bodies(core)) as? [String: Any], let list = value["bodies"] as? [[String: Any]] else { return [] }
        return list.compactMap { b in
            (b["name"] as? String).map { BodyState(name: $0, visible: b["visible"] as? Bool ?? true, occurrence: b["occurrence"] as? String) }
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
                roughness: b.roughness,
                ior: b.ior,
                transmission: b.transmission,
                clearcoat: b.clearcoat,
                clearcoatRoughness: b.clearcoat_roughness,
                emission: SIMD3(b.emission.0, b.emission.1, b.emission.2),
                texKind: b.tex_kind,
                tex: SIMD4(b.tex.0, b.tex.1, b.tex.2, b.tex.3),
                values: b.values == nil ? [] : copy(b.values, v),
                motion: b.motion == nil ? [] : copy(b.motion, v * 3)))
        }
        for i in 0..<tc_scene_image_count(scene) {
            var m = TcImage()
            guard tc_scene_image(scene, i, &m), m.width > 0, m.height > 0, let rgba = m.rgba else { continue }
            let c = withUnsafeBytes(of: m.corners) { Array($0.bindMemory(to: Float.self)) }
            let cover = m.cover.map { Array(UnsafeBufferPointer(start: $0, count: Int(m.cover_count) * 6)) } ?? []
            snapshot.images.append(SceneImage(
                corners: (0..<4).map { SIMD3(c[$0 * 3], c[$0 * 3 + 1], c[$0 * 3 + 2]) },
                opacity: m.opacity, width: Int(m.width), height: Int(m.height),
                rgba: Array(UnsafeBufferPointer(start: rgba, count: Int(m.width) * Int(m.height) * 4)),
                cover: stride(from: 0, to: cover.count, by: 2).map { SIMD2(cover[$0], cover[$0 + 1]) },
                decal: m.decal))
        }
        return snapshot
    }
}

/// One progressive viewport path-tracing session detached from `Engine` so stepping off the
/// main thread never blocks edits, slider drags, or instant cancellation.
final class LiveTraceSession: @unchecked Sendable {
    private var raw: OpaquePointer?
    let width: Int
    let height: Int
    private var buffer: [UInt8]

    init(raw: OpaquePointer, width: Int, height: Int) {
        self.raw = raw
        self.width = width
        self.height = height
        self.buffer = [UInt8](repeating: 0, count: width * height * 4)
    }

    deinit { close() }

    func close() {
        if let p = raw {
            raw = nil
            tc_live_trace_free(p)
        }
    }

    /// Accumulates `samples` more samples and returns the total sample count and sRGB CGImage.
    func step(samples: Int, denoise: Bool) -> (samples: Int, image: CGImage)? {
        guard let p = raw else { return nil }
        let done = buffer.withUnsafeMutableBytes { ptr -> UInt32 in
            guard let base = ptr.baseAddress?.assumingMemoryBound(to: UInt8.self) else { return 0 }
            return tc_live_trace_step(p, UInt32(max(samples, 1)), denoise, base, UInt32(ptr.count))
        }
        guard done > 0 else { return nil }
        let data = Data(buffer)
        guard let provider = CGDataProvider(data: data as CFData),
              let space = CGColorSpace(name: CGColorSpace.sRGB),
              let img = CGImage(
                width: width, height: height, bitsPerComponent: 8, bitsPerPixel: 32,
                bytesPerRow: width * 4, space: space,
                bitmapInfo: CGBitmapInfo(rawValue: CGImageAlphaInfo.last.rawValue),
                provider: provider, decode: nil, shouldInterpolate: true, intent: .defaultIntent)
        else { return nil }
        return (Int(done), img)
    }
}

extension Engine {
    /// Renders a built-in material swatch onto Trigon's studio sphere using the shared GPU path
    /// tracer. Thread-safe and detached from any document's `Core`; call off the main thread.
    nonisolated static func renderSwatch(
        id: String,
        size: Int = SwatchImageCache.defaultSize,
        samples: Int = SwatchImageCache.defaultSamples
    ) -> CGImage? {
        let clamped = max(16, min(size, 512))
        var buffer = [UInt8](repeating: 0, count: clamped * clamped * 4)
        let ok = buffer.withUnsafeMutableBytes { ptr -> Bool in
            guard let base = ptr.baseAddress?.assumingMemoryBound(to: UInt8.self) else { return false }
            return tc_render_swatch(id, UInt32(clamped), UInt32(max(1, samples)), base, UInt32(ptr.count))
        }
        guard ok else { return nil }
        return SwatchImageCache.cgImage(rgba: Data(buffer), size: clamped)
    }
}
