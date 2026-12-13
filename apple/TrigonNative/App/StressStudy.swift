import Foundation
import simd

/// A static stress study being set up: the body (from the first face picked), the faces held
/// fixed and the faces loaded, the force and its direction, the material.
struct StressStudy: Equatable {
    enum Field: String { case fixed, load }

    var material = "steel"
    var fixed: [Pick] = []
    var loaded: [Pick] = []
    /// Which list a tap on a face goes into.
    var picking: Field = .fixed
    var force = 1000.0
    var direction = "-Z"
    /// `force` (newtons, in `direction`) or `pressure` (MPa, pushing into the faces).
    var loadKind = "force"
    var pressure = 1.0
    var elements = 20000

    static let materials = ["steel", "stainless", "aluminium", "titanium", "abs", "pla", "nylon"]
    static let directions = ["+X", "-X", "+Y", "-Y", "+Z", "-Z"]

    /// The body the study is on: the first face picked's.
    var body: Int? { (fixed + loaded).first?.body }

    /// Whether a tap goes into the study: a face, of the study's body once there is one.
    func takes(_ pick: Pick) -> Bool { pick.kind == .face && (body == nil || body == pick.body) }

    /// A tap adds the face to the list being picked, or takes it out when it is in already.
    mutating func toggle(_ pick: Pick) {
        guard takes(pick) else { return }
        let same = { (p: Pick) in p.body == pick.body && p.index == pick.index }
        switch picking {
        case .fixed:
            if let i = fixed.firstIndex(where: same) { fixed.remove(at: i) } else { fixed.append(pick); loaded.removeAll(where: same) }
        case .load:
            if let i = loaded.firstIndex(where: same) { loaded.remove(at: i) } else { loaded.append(pick); fixed.removeAll(where: same) }
        }
    }

    var vector: [Double] {
        let sign: Double = direction.hasPrefix("-") ? -1 : 1
        switch direction.last {
        case "X": return [sign * force, 0, 0]
        case "Y": return [0, sign * force, 0]
        default: return [0, 0, sign * force]
        }
    }

    /// The study as `tc_simulate` takes it, or nil while something is missing.
    func json(bodies: [Int: String]) -> [String: Any]? {
        guard let b = body, let name = bodies[b], !fixed.isEmpty, !loaded.isEmpty else { return nil }
        let load: [String: Any]
        if loadKind == "pressure" {
            guard pressure != 0 else { return nil }
            load = ["faces": loaded.map(\.index), "pressure": pressure]
        } else {
            guard force > 0 else { return nil }
            load = ["faces": loaded.map(\.index), "force": vector]
        }
        return ["body": name, "material": material, "fixed": fixed.map(\.index), "loads": [load], "elements": elements]
    }
}

/// A finished study's numbers.
struct StressResult: Equatable {
    var maxStress = 0.0
    var maxDisplacement = 0.0
    var safetyFactor: Double?
    var yield: Double?
    var elements = 0
    var seconds = 0.0
    var error: String?

    init(error: String) { self.error = error }

    init(json: [String: Any], seconds: Double) {
        func d(_ k: String) -> Double? { (json[k] as? NSNumber)?.doubleValue }
        maxStress = d("max_von_mises") ?? 0
        maxDisplacement = d("max_displacement") ?? 0
        safetyFactor = d("safety_factor")
        yield = d("yield_strength")
        elements = (json["elements"] as? NSNumber)?.intValue ?? 0
        self.seconds = seconds
    }
}
