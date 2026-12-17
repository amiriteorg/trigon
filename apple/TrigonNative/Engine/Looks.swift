import CoreGraphics
import Foundation
import ImageIO
import UniformTypeIdentifiers
import simd

/// A material of Trigon's library, as the Render workspace shows it.
struct LookMaterial: Identifiable, Equatable, Sendable {
    let id: String
    let name: String
    /// Linear RGB.
    let color: SIMD3<Double>
    let metallic: Double
    let roughness: Double
    var ior = 1.5
    let transmission: Double
    /// Light it gives off (linear RGB); zero for all but lights.
    var emission = SIMD3<Double>.zero
    var clearcoat = 0.0
    var clearcoatRoughness = 0.03
    /// Procedural texture kind (0 none, 1 brushed, 2 noise, 3 wood, 4 stone, 5 fabric, 6 leather)
    /// and its four shader parameters.
    var texKind: UInt32 = 0
    var tex = SIMD4<Float>.zero
    /// The library's group: plastic, metal, glass, wood, stone, fabric, leather, rubber, paint, ceramic, light.
    var category = "other"

    /// A category as the panel names it.
    static func categoryName(_ category: String) -> String {
        switch category {
        case "plastic": "Plastics"
        case "metal": "Metals"
        case "glass": "Glass"
        case "wood": "Wood"
        case "stone": "Stone"
        case "fabric": "Fabric"
        case "leather": "Leather"
        case "rubber": "Rubber"
        case "paint": "Paint"
        case "ceramic": "Ceramics"
        case "light": "Lights"
        default: category.capitalized
        }
    }

    private static let dragPrefix = "trigon-material:"

    /// What a swatch carries when dragged onto the model.
    static func dragPayload(_ id: String) -> String { dragPrefix + id }

    /// The material a dropped text is, or nil when it is not one dragged from the library.
    static func dropped(_ text: String) -> String? {
        guard text.hasPrefix(dragPrefix) else { return nil }
        let id = String(text.dropFirst(dragPrefix.count))
        return id.isEmpty ? nil : id
    }
}

/// Metadata for a custom HDR environment imported from Files and stored in `.trigon`.
struct CustomEnvironmentInfo: Equatable, Sendable {
    let name: String
    let id: String
}

/// How the design is lit and shown when rendered.
struct LookScene: Equatable, Sendable {
    var preset = "studio"
    /// An imported HDR environment; when set, lights the studio and path tracer instead of `preset`.
    var customEnvironment: CustomEnvironmentInfo?
    var intensity = 1.0
    var rotation = 0.0
    var exposure = 0.0
    /// `environment`, `color` or `transparent`.
    var background = "color"
    /// Linear RGB, for a `color` background.
    var backgroundColor = SIMD3<Double>(0.84, 0.87, 0.91)
    /// A soft shadow on the ground under the model.
    var groundShadow = true
    /// The scene's clip, if it has one.
    var clip: Clip?
    /// The camera the scene renders from; none renders the view as it is.
    var camera: RenderCamera?
    /// The lens's f-number when only what is in focus is sharp; none keeps everything sharp.
    var fStop: Double?
    /// How far in front of the camera things are sharp, mm; 0 is the camera's target.
    var focus = 0.0

    /// The key passed to `tc_environment_*` (`custom:<id>` when a custom HDR is active, else `preset`).
    var environmentKey: String { customEnvironment.map { "custom:\($0.id)" } ?? preset }
}

/// A scene's render camera, as the viewport has it.
struct RenderCamera: Equatable, Sendable {
    var eye: SIMD3<Double>
    var target: SIMD3<Double>
    var up: SIMD3<Double>
    /// Vertical field of view, radians.
    var fov: Double

    var json: [String: Any] {
        ["eye": [eye.x, eye.y, eye.z], "target": [target.x, target.y, target.z], "up": [up.x, up.y, up.z], "fov": fov]
    }

    /// How far it is from its target, mm.
    var distance: Double { simd_length(eye - target) }

    /// The full-frame (24 mm high) focal length that sees `fov` vertically, mm, and back.
    static func focalLength(fov: Double) -> Double { 12 / tan(fov / 2) }
    static func fov(focalLength: Double) -> Double { 2 * atan(12 / focalLength) }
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

    /// How far the parts are towards the exploded view at `frame` (0 to 1): out over the first
    /// half of the clip and back over the second, eased at each end, so the clip loops.
    func explode(at frame: Int) -> Double {
        guard frames > 1 else { return 0 }
        let t = Double(min(max(frame, 0), frames - 1)) / Double(frames - 1)
        let x = 1 - abs(2 * t - 1)
        return x * x * (3 - 2 * x)
    }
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
        func vec4(_ any: Any?) -> SIMD4<Float> {
            guard let a = any as? [Any], a.count == 4,
                  let x = d(a[0]), let y = d(a[1]), let z = d(a[2]), let w = d(a[3]) else { return .zero }
            return SIMD4(Float(x), Float(y), Float(z), Float(w))
        }
        materials = (json["materials"] as? [[String: Any]] ?? []).compactMap { m in
            guard let id = m["id"] as? String, let name = m["name"] as? String, let c = rgb(m["color"]) else { return nil }
            return LookMaterial(id: id, name: name, color: c, metallic: d(m["metallic"]) ?? 0,
                                roughness: d(m["roughness"]) ?? 0.5, ior: d(m["ior"]) ?? 1.5,
                                transmission: d(m["transmission"]) ?? 0,
                                emission: rgb(m["emission"]) ?? .zero, clearcoat: d(m["clearcoat"]) ?? 0,
                                clearcoatRoughness: d(m["clearcoat_roughness"]) ?? 0.03,
                                texKind: UInt32((m["tex_kind"] as? NSNumber)?.intValue ?? 0),
                                tex: vec4(m["tex"]),
                                category: m["category"] as? String ?? "other")
        }
        assignments = json["assignments"] as? [String: String] ?? [:]
        for f in json["face_assignments"] as? [[String: Any]] ?? [] {
            guard let body = f["body"] as? String, let face = (f["face"] as? NSNumber)?.intValue, let m = f["material"] as? String else { continue }
            faceMaterials[body, default: [:]][face] = m
        }
        presets = json["presets"] as? [String] ?? []
        if let s = json["scene"] as? [String: Any] {
            scene.preset = s["preset"] as? String ?? scene.preset
            if let ce = s["custom_environment"] as? [String: Any],
               let name = ce["name"] as? String, let id = ce["id"] as? String {
                scene.customEnvironment = CustomEnvironmentInfo(name: name, id: id)
            }
            scene.intensity = d(s["intensity"]) ?? scene.intensity
            scene.rotation = d(s["rotation_deg"]) ?? scene.rotation
            scene.exposure = d(s["exposure_ev"]) ?? scene.exposure
            scene.groundShadow = s["ground_shadow"] as? Bool ?? true
            if let a = s["animation"] as? [String: Any] {
                scene.clip = Clip(frames: (a["frames"] as? NSNumber)?.intValue ?? 72, fps: (a["fps"] as? NSNumber)?.intValue ?? 24,
                                  turn: d(a["turn_degrees"]) ?? 360)
            }
            if let c = s["camera"] as? [String: Any], let eye = rgb(c["eye"]), let target = rgb(c["target"]), let up = rgb(c["up"]),
               let fov = d(c["fov"]) {
                scene.camera = RenderCamera(eye: eye, target: target, up: up, fov: fov)
            }
            if let dof = s["depth_of_field"] as? [String: Any] {
                scene.fStop = d(dof["f_stop"])
                scene.focus = d(dof["focus_mm"]) ?? 0
            }
            if let b = s["background"] as? [String: Any], let kind = b["kind"] as? String {
                scene.background = kind
                if let c = rgb(b["color"]) { scene.backgroundColor = c }
            }
        }
    }

    /// The order the panel shows categories in; others after, as the engine lists them.
    static let categoryOrder = ["plastic", "metal", "glass", "wood", "stone", "fabric", "leather", "rubber", "paint", "ceramic", "light"]

    /// The library's categories, in the panel's order.
    var categories: [String] {
        var seen: [String] = []
        for m in materials where !seen.contains(m.category) { seen.append(m.category) }
        let rank = { (c: String) in Self.categoryOrder.firstIndex(of: c) ?? Self.categoryOrder.count }
        return seen.enumerated().sorted { (rank($0.element), $0.offset) < (rank($1.element), $1.offset) }.map(\.element)
    }

    /// The library's materials in `category`, in order.
    func materials(in category: String) -> [LookMaterial] { materials.filter { $0.category == category } }

    /// A body's faces that have their own material, resolved for the viewport.
    func faceLooks(for body: String) -> [FaceLook] {
        (faceMaterials[body] ?? [:]).sorted { $0.key < $1.key }.compactMap { face, id in
            materials.first { $0.id == id }.map {
                FaceLook(face: UInt32(face), color: SIMD3<Float>($0.color), metallic: Float($0.metallic),
                         roughness: Float($0.roughness), ior: Float($0.ior), transmission: Float($0.transmission),
                         clearcoat: Float($0.clearcoat), clearcoatRoughness: Float($0.clearcoatRoughness),
                         emission: SIMD3<Float>($0.emission), texKind: $0.texKind, tex: $0.tex)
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
                case "preset":
                    back[key] = scene.preset
                    if let ce = scene.customEnvironment { back["custom_environment"] = ["id": ce.id] }
                case "custom_environment":
                    if let ce = scene.customEnvironment {
                        back[key] = ["id": ce.id]
                    } else {
                        back[key] = NSNull()
                        back["preset"] = scene.preset
                    }
                case "intensity": back[key] = scene.intensity
                case "rotation_deg": back[key] = scene.rotation
                case "exposure_ev": back[key] = scene.exposure
                case "background": back[key] = LookScene.backgroundJSON(scene.background, scene.backgroundColor)
                case "ground_shadow": back[key] = scene.groundShadow
                case "animation": back[key] = scene.clip?.json ?? NSNull()
                case "camera": back[key] = scene.camera?.json ?? NSNull()
                case "depth_of_field": back[key] = scene.depthOfFieldJSON
                default: break
                }
            }
            return ["scene": back]
        }
        return nil
    }
}

extension LookScene {
    /// The lens as `tc_set_look` takes it: null for everything sharp.
    var depthOfFieldJSON: Any { fStop.map { ["f_stop": $0, "focus_mm": focus] as [String: Any] } ?? NSNull() }
}

/// CPU mirror of `Shaders.metal`'s split-sum PBR energy weights (dielectric F0 from IOR and
/// Fdez-Agüera 2019 multiscattering compensation), used to test energy conservation without a GPU.
enum MaterialOptics {
    /// Normal-incidence Fresnel reflectance for a dielectric of refractive index `ior`.
    static func dielectricF0(ior: Double) -> Double {
        let k = (ior - 1.0) / max(ior + 1.0, 1.0)
        return min(max(k * k, 0.0), 1.0)
    }

    /// Multiscatter-compensated specular and diffuse weights `(spec, diff)` for a given `albedo`,
    /// `metallic`, `ior`, and GGX BRDF LUT `(scale, bias)` pair.
    static func splitSumWeights(albedo: SIMD3<Double>, metallic: Double, ior: Double, brdf: SIMD2<Double>)
        -> (specular: SIMD3<Double>, diffuse: SIMD3<Double>) {
        let f0d = dielectricF0(ior: ior)
        let f0 = SIMD3<Double>(repeating: f0d) * (1.0 - metallic) + albedo * metallic
        let fssEss = f0 * brdf.x + SIMD3<Double>(repeating: brdf.y)
        let ess = brdf.x + brdf.y
        let ems = max(1.0 - ess, 0.0)
        let favg = f0 + (SIMD3<Double>(repeating: 1.0) - f0) / 21.0
        let denom = simd_max(SIMD3<Double>(repeating: 1.0) - ems * favg, SIMD3<Double>(repeating: 1e-4))
        let fms = fssEss * favg / denom
        let spec = fssEss + fms * ems
        let kd = simd_max(SIMD3<Double>(repeating: 1.0) - spec, .zero) * (1.0 - metallic)
        return (spec, kd * albedo)
    }
}

/// Progressive viewport path-tracing schedule: starts with quick 2-sample passes for immediate
/// feedback, then widens up to 32-sample batches with non-destructive denoised checkpoints from
/// 16 spp onward, never exceeding `target`.
enum ProgressiveSchedule {
    struct Batch: Equatable {
        let samples: Int
        let total: Int
        let denoise: Bool
    }

    static func steps(target: Int) -> [Batch] {
        let goal = max(target, 1)
        var out: [Batch] = []
        var done = 0
        let plan = [2, 2, 4, 8, 16]
        var idx = 0
        while done < goal {
            let size = idx < plan.count ? plan[idx] : 32
            idx += 1
            let step = min(size, goal - done)
            done += step
            out.append(Batch(samples: step, total: done, denoise: done >= 16 || done >= goal))
        }
        return out
    }

    /// Pixel size preserving the viewport's exact aspect ratio, capped at `maxSide` px so
    /// progressive passes stay interactive while matching the Metal camera to the sub-pixel.
    static func viewportSize(points: SIMD2<Double>, scale: Double, maxSide: Double = 1024) -> (width: Int, height: Int)? {
        guard points.x >= 16, points.y >= 16 else { return nil }
        let k = min(max(scale, 1), maxSide / max(points.x, points.y))
        let w = max(16, Int((points.x * k).rounded()))
        let h = max(16, Int((points.y * k).rounded()))
        return (w, h)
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
    /// The soft shadow under the model.
    var groundShadow: Bool

    init(_ scene: LookScene) {
        groundShadow = scene.groundShadow
        preset = scene.environmentKey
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

/// Imports a user-picked HDR environment (`.hdr` or `.exr`) from Files into a bounded Radiance
/// `.hdr` file ready for the Rust engine and `.trigon` persistence.
enum HDREnvironmentImport {
    enum ImportError: LocalizedError {
        case unreadable(String)
        var errorDescription: String? {
            switch self {
            case .unreadable(let msg): msg
            }
        }
    }

    /// File types accepted by the Scene panel's Files picker: Radiance `.hdr` and OpenEXR `.exr`.
    static var contentTypes: [UTType] {
        var types = ["hdr", "exr"].compactMap { UTType(filenameExtension: $0) }
        if types.isEmpty { types = [.image] }
        return types
    }

    /// Clean display name derived from an imported file's stem (`studio_loft_2k.hdr` -> `studio loft 2k`).
    static func displayName(for url: URL) -> String {
        let raw = url.deletingPathExtension().lastPathComponent
            .replacingOccurrences(of: "_", with: " ")
            .replacingOccurrences(of: "-", with: " ")
            .trimmingCharacters(in: .whitespacesAndNewlines)
        return raw.isEmpty ? "Custom HDR" : raw
    }

    /// Copies a `.hdr` file directly or decodes an `.exr` / high-bit-depth HDR image via ImageIO
    /// into linear float RGB and writes a Radiance `.hdr` file inside `folder`.
    static func prepareHDR(from picked: URL, into folder: URL) throws -> (url: URL, name: String) {
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        let name = displayName(for: picked)
        let ext = picked.pathExtension.lowercased()
        if ext == "hdr" {
            let dest = folder.appendingPathComponent(picked.lastPathComponent)
            try FileManager.default.copyItem(at: picked, to: dest)
            return (dest, name)
        }
        guard let source = CGImageSourceCreateWithURL(picked as CFURL, nil),
              let cg = CGImageSourceCreateImageAtIndex(source, 0, [kCGImageSourceShouldCacheImmediately: true] as CFDictionary),
              cg.width > 0, cg.height > 0 else {
            throw ImportError.unreadable("\(picked.lastPathComponent) couldn't be read as an HDR environment (.hdr or .exr).")
        }
        let maxW = 1024, maxH = 512
        let scale = min(1.0, min(Double(maxW) / Double(cg.width), Double(maxH) / Double(cg.height)))
        let w = max(1, Int((Double(cg.width) * scale).rounded()))
        let h = max(1, Int((Double(cg.height) * scale).rounded()))
        guard let space = CGColorSpace(name: CGColorSpace.extendedLinearSRGB) else {
            throw ImportError.unreadable("Could not create linear HDR colour space.")
        }
        var rgba = [Float](repeating: 0, count: w * h * 4)
        let infoSkip = CGBitmapInfo.floatComponents.rawValue | CGBitmapInfo.byteOrder32Little.rawValue | CGImageAlphaInfo.noneSkipLast.rawValue
        let infoPremul = CGBitmapInfo.floatComponents.rawValue | CGBitmapInfo.byteOrder32Little.rawValue | CGImageAlphaInfo.premultipliedLast.rawValue
        var unpremultiply = false
        let drew: Bool = rgba.withUnsafeMutableBytes { buf in
            guard let base = buf.baseAddress else { return false }
            let ctx: CGContext?
            if let c = CGContext(data: base, width: w, height: h, bitsPerComponent: 32, bytesPerRow: w * 16, space: space, bitmapInfo: infoSkip) {
                ctx = c
            } else if let c = CGContext(data: base, width: w, height: h, bitsPerComponent: 32, bytesPerRow: w * 16, space: space, bitmapInfo: infoPremul) {
                unpremultiply = true
                ctx = c
            } else {
                return false
            }
            guard let c = ctx else { return false }
            c.interpolationQuality = .high
            c.draw(cg, in: CGRect(x: 0, y: 0, width: w, height: h))
            return true
        }
        guard drew else {
            throw ImportError.unreadable("Could not decode HDR pixels from \(picked.lastPathComponent).")
        }
        var rgb = [Float](repeating: 0, count: w * h * 3)
        for i in 0..<(w * h) {
            var r = rgba[i * 4], g = rgba[i * 4 + 1], b = rgba[i * 4 + 2]
            if unpremultiply {
                let a = rgba[i * 4 + 3]
                if a > 1e-6 && a < 1.0 { r /= a; g /= a; b /= a }
            }
            rgb[i * 3] = r.isFinite ? max(r, 0) : 0
            rgb[i * 3 + 1] = g.isFinite ? max(g, 0) : 0
            rgb[i * 3 + 2] = b.isFinite ? max(b, 0) : 0
        }
        let data = encodeRGBE(width: w, height: h, rgb: rgb)
        let dest = folder.appendingPathComponent("environment.hdr")
        try data.write(to: dest)
        return (dest, name)
    }

    /// Encodes linear RGB floats (top-to-bottom row-major) into a standard Radiance `.hdr` (RGBE) file.
    static func encodeRGBE(width: Int, height: Int, rgb: [Float]) -> Data {
        let header = "#?RADIANCE\nFORMAT=32-bit_rle_rgbe\n\n-Y \(height) +X \(width)\n"
        var out = Data(capacity: header.utf8.count + width * height * 4)
        out.append(contentsOf: header.utf8)
        var px = [UInt8](repeating: 0, count: 4)
        for i in 0..<(width * height) {
            let r = Double(max(rgb[i * 3].isFinite ? rgb[i * 3] : 0, 0))
            let g = Double(max(rgb[i * 3 + 1].isFinite ? rgb[i * 3 + 1] : 0, 0))
            let b = Double(max(rgb[i * 3 + 2].isFinite ? rgb[i * 3 + 2] : 0, 0))
            let v = max(r, max(g, b))
            if v < 1e-32 {
                px[0] = 0; px[1] = 0; px[2] = 0; px[3] = 0
            } else {
                var exp = Int(floor(log2(v))) + 1
                if v * pow(2.0, Double(-exp)) >= 1.0 { exp += 1 }
                else if v * pow(2.0, Double(-exp)) < 0.5 { exp -= 1 }
                if exp < -127 {
                    px[0] = 0; px[1] = 0; px[2] = 0; px[3] = 0
                } else {
                    let e = min(exp, 127)
                    let scale = 256.0 * pow(2.0, Double(-e))
                    px[0] = UInt8(min(max(Int(floor(r * scale)), 0), 255))
                    px[1] = UInt8(min(max(Int(floor(g * scale)), 0), 255))
                    px[2] = UInt8(min(max(Int(floor(b * scale)), 0), 255))
                    px[3] = UInt8(e + 128)
                }
            }
            out.append(contentsOf: px)
        }
        return out
    }
}

/// The 3D view's line colours in the light appearance: greys flip their lightness (white ink
/// dark, the dark grid a soft grey on the pale ground); colours and alpha are kept.
enum ViewInk {
    /// The pale ground the light view is drawn on.
    static let lightGround = SIMD3<Double>(0.90, 0.91, 0.93)

    static func line(_ c: SIMD4<Float>, light: Bool) -> SIMD4<Float> {
        guard light else { return c }
        let rgb = SIMD3(c.x, c.y, c.z)
        guard rgb.max() - rgb.min() < 0.08 else { return c }
        let v = min(max(1.05 - rgb, SIMD3(repeating: 0)), SIMD3(repeating: 1))
        return SIMD4(v.x, v.y, v.z, c.w)
    }
}

/// Converts and disk-caches studio-rendered material swatch images (`size × size` straight-alpha
/// sRGB8 RGBA from `tc_render_swatch`) as PNG files under `Caches/TrigonSwatches/<version>/`.
enum SwatchImageCache {
    static let version = "studio-v1"
    static let defaultSize = 128
    static let defaultSamples = 48

    static var defaultDirectory: URL? {
        FileManager.default.urls(for: .cachesDirectory, in: .userDomainMask).first?
            .appendingPathComponent("TrigonSwatches", isDirectory: true)
    }

    static func cgImage(rgba: Data, size: Int) -> CGImage? {
        guard size >= 16, size <= 512, rgba.count == size * size * 4,
              let provider = CGDataProvider(data: rgba as CFData),
              let space = CGColorSpace(name: CGColorSpace.sRGB)
        else { return nil }
        return CGImage(
            width: size, height: size, bitsPerComponent: 8, bitsPerPixel: 32,
            bytesPerRow: size * 4, space: space,
            bitmapInfo: CGBitmapInfo(rawValue: CGImageAlphaInfo.last.rawValue),
            provider: provider, decode: nil, shouldInterpolate: true, intent: .defaultIntent)
    }

    static func pngData(from image: CGImage) -> Data? {
        let data = NSMutableData()
        guard let dest = CGImageDestinationCreateWithData(data, UTType.png.identifier as CFString, 1, nil) else { return nil }
        CGImageDestinationAddImage(dest, image, nil)
        guard CGImageDestinationFinalize(dest) else { return nil }
        return data as Data
    }

    static func cgImage(pngData: Data) -> CGImage? {
        guard let source = CGImageSourceCreateWithData(pngData as CFData, nil) else { return nil }
        return CGImageSourceCreateImageAtIndex(source, 0, nil)
    }

    static func fileURL(for id: String, directory: URL? = defaultDirectory) -> URL? {
        guard let dir = directory, !id.isEmpty else { return nil }
        let safe = String(id.map { ($0.isASCII && ($0.isLetter || $0.isNumber || $0 == "-" || $0 == "_")) ? $0 : "_" })
        return dir.appendingPathComponent(version, isDirectory: true).appendingPathComponent("\(safe).png")
    }

    static func load(id: String, directory: URL? = defaultDirectory) -> CGImage? {
        guard let url = fileURL(for: id, directory: directory),
              let data = try? Data(contentsOf: url)
        else { return nil }
        return cgImage(pngData: data)
    }

    static func save(id: String, image: CGImage, directory: URL? = defaultDirectory) {
        guard let url = fileURL(for: id, directory: directory),
              let data = pngData(from: image)
        else { return }
        let folder = url.deletingLastPathComponent()
        try? FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        try? data.write(to: url, options: .atomic)
    }
}
