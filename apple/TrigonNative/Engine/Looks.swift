import Foundation
import simd

/// A material of Trigon's library, as the Render workspace shows it.
struct LookMaterial: Identifiable, Equatable, Sendable {
    let id: String
    let name: String
    /// Linear RGB.
    let color: SIMD3<Double>
    let metallic: Double
    let roughness: Double
    let transmission: Double
}

/// How the design is lit and shown when rendered.
struct LookScene: Equatable, Sendable {
    var preset = "studio"
    var intensity = 1.0
    var rotation = 0.0
    var exposure = 0.0
    /// `environment`, `color` or `transparent`.
    var background = "color"
    /// Linear RGB, for a `color` background.
    var backgroundColor = SIMD3<Double>(0.84, 0.87, 0.91)
    /// The scene's clip, if it has one.
    var clip: Clip?
}

/// A turntable clip: the camera turns about the model over its frames.
struct Clip: Equatable, Sendable {
    var frames = 72
    var fps = 24
    var turn = 360.0

    var seconds: Double { Double(frames) / Double(max(fps, 1)) }
    var json: [String: Any] { ["frames": frames, "fps": fps, "turn_degrees": turn] }

    /// A motion study's steps: its last frame is its last step, so the clip ends at the end.
    var motionSteps: Int { max(frames - 1, 1) }

    /// The camera's turn at `frame`, radians; frames are spaced so the clip loops.
    func angle(at frame: Int) -> Double { turn * .pi / 180 * Double(min(frame, frames - 1)) / Double(max(frames, 1)) }
}

/// The Render workspace's state (`tc_looks`): the library, each body's material, the scene.
struct Looks: Equatable, Sendable {
    var materials: [LookMaterial] = []
    /// Body name → material id.
    var assignments: [String: String] = [:]
    /// Body name → face → material id, for faces with their own.
    var faceMaterials: [String: [Int: String]] = [:]
    var scene = LookScene()
    var presets: [String] = []

    init() {}

    init(json: [String: Any]) {
        func d(_ any: Any?) -> Double? { (any as? NSNumber)?.doubleValue }
        func rgb(_ any: Any?) -> SIMD3<Double>? {
            guard let a = any as? [Any], a.count == 3, let r = d(a[0]), let g = d(a[1]), let b = d(a[2]) else { return nil }
            return SIMD3(r, g, b)
        }
        materials = (json["materials"] as? [[String: Any]] ?? []).compactMap { m in
            guard let id = m["id"] as? String, let name = m["name"] as? String, let c = rgb(m["color"]) else { return nil }
            return LookMaterial(id: id, name: name, color: c, metallic: d(m["metallic"]) ?? 0,
                                roughness: d(m["roughness"]) ?? 0.5, transmission: d(m["transmission"]) ?? 0)
        }
        assignments = json["assignments"] as? [String: String] ?? [:]
        for f in json["face_assignments"] as? [[String: Any]] ?? [] {
            guard let body = f["body"] as? String, let face = (f["face"] as? NSNumber)?.intValue, let m = f["material"] as? String else { continue }
            faceMaterials[body, default: [:]][face] = m
        }
        presets = json["presets"] as? [String] ?? []
        if let s = json["scene"] as? [String: Any] {
            scene.preset = s["preset"] as? String ?? scene.preset
            scene.intensity = d(s["intensity"]) ?? scene.intensity
            scene.rotation = d(s["rotation_deg"]) ?? scene.rotation
            scene.exposure = d(s["exposure_ev"]) ?? scene.exposure
            if let a = s["animation"] as? [String: Any] {
                scene.clip = Clip(frames: (a["frames"] as? NSNumber)?.intValue ?? 72, fps: (a["fps"] as? NSNumber)?.intValue ?? 24,
                                  turn: d(a["turn_degrees"]) ?? 360)
            }
            if let b = s["background"] as? [String: Any], let kind = b["kind"] as? String {
                scene.background = kind
                if let c = rgb(b["color"]) { scene.backgroundColor = c }
            }
        }
    }

    /// A body's faces that have their own material, resolved for the viewport.
    func faceLooks(for body: String) -> [FaceLook] {
        (faceMaterials[body] ?? [:]).sorted { $0.key < $1.key }.compactMap { face, id in
            materials.first { $0.id == id }.map {
                FaceLook(face: UInt32(face), color: SIMD3<Float>($0.color), metallic: Float($0.metallic), roughness: Float($0.roughness))
            }
        }
    }

    /// The change that undoes `change` from these looks.
    func inverse(of change: [String: Any]) -> [String: Any]? {
        // One face: back to its own material, or cleared.
        let faceOf = { (d: [String: Any]) -> (String, Int)? in
            guard let body = d["body"] as? String, let face = (d["face"] as? NSNumber)?.intValue else { return nil }
            return (body, face)
        }
        if let a = change["assign"] as? [String: Any], let (body, face) = faceOf(a) {
            return faceMaterials[body]?[face].map { ["assign": ["body": body, "face": face, "material": $0]] }
                ?? ["unassign": ["body": body, "face": face]]
        }
        if let u = change["unassign"] as? [String: Any], let (body, face) = faceOf(u) {
            return faceMaterials[body]?[face].map { ["assign": ["body": body, "face": face, "material": $0]] }
        }
        if let a = change["assign"] as? [String: Any], let body = a["body"] as? String {
            return assignments[body].map { ["assign": ["body": body, "material": $0]] } ?? ["unassign": body]
        }
        if let body = change["unassign"] as? String {
            return assignments[body].map { ["assign": ["body": body, "material": $0]] }
        }
        if let s = change["scene"] as? [String: Any] {
            var back: [String: Any] = [:]
            for key in s.keys {
                switch key {
                case "preset": back[key] = scene.preset
                case "intensity": back[key] = scene.intensity
                case "rotation_deg": back[key] = scene.rotation
                case "exposure_ev": back[key] = scene.exposure
                case "background": back[key] = LookScene.backgroundJSON(scene.background, scene.backgroundColor)
                case "animation": back[key] = scene.clip?.json ?? NSNull()
                default: break
                }
            }
            return ["scene": back]
        }
        return nil
    }
}

extension LookScene {
    /// A background as `tc_set_look` takes it.
    /// The scene with one value changed, by the key the engine takes (`intensity`,
    /// `rotation_deg`, `exposure_ev`): what a slider shows while it is dragged.
    func with(_ key: String, _ value: Double) -> LookScene {
        var s = self
        switch key {
        case "intensity": s.intensity = value
        case "rotation_deg": s.rotation = value
        case "exposure_ev": s.exposure = value
        default: break
        }
        return s
    }

    static func backgroundJSON(_ kind: String, _ color: SIMD3<Double>) -> [String: Any] {
        kind == "color" ? ["kind": "color", "color": [color.x, color.y, color.z]] : ["kind": kind]
    }
}

/// The Render workspace's live studio: the scene's lighting environment, turned, scaled and
/// exposed as the path tracer does it, and its background, for the viewport.
struct Studio: Equatable {
    enum Background: Equatable {
        /// The environment itself, behind the model.
        case environment
        /// A plain colour (linear RGB).
        case color(SIMD3<Double>)
        /// Transparent: drawn as a checkerboard.
        case checker
    }

    var preset: String
    var intensity: Double
    /// Radians about the world's Z axis.
    var rotation: Double
    /// 2 to the exposure in stops.
    var exposureScale: Double
    var background: Background

    init(_ scene: LookScene) {
        preset = scene.preset
        intensity = scene.intensity
        rotation = scene.rotation * .pi / 180
        exposureScale = pow(2, scene.exposure)
        switch scene.background {
        case "environment": background = .environment
        case "transparent": background = .checker
        default: background = .color(scene.backgroundColor)
        }
    }

    /// Where world direction `d` reads the map (u across from +X towards +Y, v down from +Z),
    /// after the path tracer's turn Rz(-rotation): `Environment::pixel_of`'s mapping.
    static func mapUV(_ d: SIMD3<Double>, rotation: Double) -> SIMD2<Double> {
        let (s, c) = (sin(-rotation), cos(-rotation))
        let e = simd_normalize(SIMD3(c * d.x - s * d.y, s * d.x + c * d.y, d.z))
        var u = atan2(e.y, e.x) / (2 * .pi)
        if u < 0 { u += 1 }
        return SIMD2(u, acos(max(-1, min(1, e.z))) / .pi)
    }
}
