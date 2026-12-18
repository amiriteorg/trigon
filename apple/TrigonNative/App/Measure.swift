import Foundation
import simd

/// The Measure tool: up to two picks (faces or edges), and what the engine measured of them
/// (or of the whole design, with none) as readable rows.
struct Measurement: Equatable {
    var picks: [Pick] = []

    /// A tap adds a face or edge (a third replaces the first); tapping one again takes it out.
    mutating func toggle(_ pick: Pick) {
        guard pick.kind == .face || pick.kind == .edge else { return }
        if let i = picks.firstIndex(where: { $0.kind == pick.kind && $0.body == pick.body && $0.index == pick.index }) {
            picks.remove(at: i)
        } else {
            picks.append(pick)
            if picks.count > 2 { picks.removeFirst() }
        }
    }

    /// `inspect.measure`'s parameters: the picks as the engine's selections.
    func params(bodies: [Int: String]) -> [String: Any] {
        let items: [[String: Any]] = picks.compactMap { p in
            bodies[p.body].map { ["type": p.kind == .face ? "face" : "edge", "body": $0, "index": p.index, "point": [p.point.x, p.point.y, p.point.z]] }
        }
        return items.isEmpty ? [:] : ["items": items]
    }

    /// The design's centre of mass (the whole-design answer: each body's centre weighted by its
    /// mass), or nil.
    static func centreOfMass(_ answer: [String: Any]) -> SIMD3<Double>? {
        guard answer["items"] == nil, let bodies = answer["bodies"] as? [[String: Any]] else { return nil }
        var moment = SIMD3<Double>(), mass = 0.0
        for b in bodies {
            guard let g = (b["mass_g"] as? NSNumber)?.doubleValue, let c = (b["center_of_mass"] as? [NSNumber])?.map(\.doubleValue), c.count == 3 else { continue }
            moment += SIMD3(c[0], c[1], c[2]) * g
            mass += g
        }
        return mass > 0 ? moment / mass : nil
    }

    /// A cross marking a point in the viewport: three lines `size` each way along the axes.
    static func cross(at c: SIMD3<Double>, size: Double) -> [[SIMD3<Double>]] {
        [SIMD3<Double>(1, 0, 0), SIMD3(0, 1, 0), SIMD3(0, 0, 1)].map { [c - $0 * size, c + $0 * size] }
    }

    /// The answer as label and value rows, the most useful first.
    static func rows(_ answer: [String: Any], unit: LengthUnit = .shown) -> [(String, String)] {
        func d(_ any: Any?) -> Double? { (any as? NSNumber)?.doubleValue }
        func mm(_ v: Double) -> String { String(format: "%.3f %@", unit.shown(v), unit.symbol) }
        let each = unit.millimetresEach
        func area(_ v: Double, _ f: String) -> String { String(format: "\(f) %@²", v / (each * each), unit.symbol) }
        func volume(_ v: Double) -> String { String(format: "%.1f %@³", v / (each * each * each), unit.symbol) }
        var rows: [(String, String)] = []
        if answer["items"] == nil, let bodies = answer["bodies"] as? [[String: Any]] {
            // The whole design: each body's volume, area and mass.
            for b in bodies {
                let name = b["name"] as? String ?? "Body"
                if let v = d(b["volume_mm3"]) { rows.append(("\(name) volume", volume(v))) }
                if let a = d(b["area_mm2"]) { rows.append(("\(name) area", area(a, "%.1f"))) }
                if let m = d(b["mass_g"]) { rows.append(("\(name) mass", String(format: "%.1f g", m))) }
            }
            if let c = centreOfMass(answer) {
                // A hair either side of zero reads 0.000, not -0.000.
                let at = [c.x, c.y, c.z].map { abs($0) < 5e-4 ? 0 : $0 }
                rows.append(("Centre of mass", String(format: "%.3f, %.3f, %.3f %@", unit.shown(at[0]), unit.shown(at[1]), unit.shown(at[2]), unit.symbol)))
            }
            return rows
        }
        if let v = d(answer["distance_mm"]) { rows.append(("Distance", mm(v))) }
        if let v = d(answer["center_distance"]) { rows.append(("Centre to centre", mm(v))) }
        if let v = d(answer["angle_deg"]) { rows.append(("Angle", String(format: "%.2f°", v))) }
        if let v = d(answer["max"]) { rows.append(("Largest distance", mm(v))) }
        for (i, item) in (answer["items"] as? [[String: Any]] ?? []).enumerated() {
            let n = (answer["items"] as? [Any])?.count ?? 1 > 1 ? " \(i + 1)" : ""
            if let v = d(item["area_mm2"]) { rows.append(("Area\(n)", area(v, "%.2f"))) }
            if let v = d(item["length_mm"]) { rows.append(("Length\(n)", mm(v))) }
            if let v = d(item["diameter"]) { rows.append(("Diameter\(n)", mm(v))) }
            if let v = d(item["radius"]) { rows.append(("Radius\(n)", mm(v))) }
            if let v = d(item["arc_length"]) { rows.append(("Arc length\(n)", mm(v))) }
        }
        return rows
    }
}

/// A section analysis: a plane across X, Y or Z, at a fraction of the design's extent along it,
/// keeping one side or the other.
struct SectionCut: Equatable {
    var axis = "X"
    /// 0: at the design's low end, 1: at its high end.
    var at = 0.5
    var flip = false

    /// The plane as the renderer takes it (normal, offset), for a design spanning `lo`…`hi`.
    func plane(lo: SIMD3<Double>, hi: SIMD3<Double>) -> SIMD4<Float> {
        let k = axis == "Y" ? 1 : axis == "Z" ? 2 : 0
        var n = SIMD3<Double>(0, 0, 0)
        n[k] = flip ? -1 : 1
        let x = lo[k] + (hi[k] - lo[k]) * min(max(at, 0), 1)
        return SIMD4<Float>(Float(n.x), Float(n.y), Float(n.z), Float(n[k] * x))
    }
}

/// Two bodies that overlap (`inspect.interference`): who, how much, and where.
struct Clash: Equatable, Identifiable {
    let a: String
    let b: String
    let volume: Double
    let min: SIMD3<Double>
    let max: SIMD3<Double>

    var id: String { "\(a)|\(b)" }
    var title: String { "\(a) and \(b)" }
    var detail: String { String(format: "%.1f mm³ overlap", volume) }

    /// The overlap's box as 12 edges, for the viewport.
    var edges: [[SIMD3<Double>]] {
        let c = (0..<8).map { i in SIMD3(i & 1 == 0 ? min.x : max.x, i & 2 == 0 ? min.y : max.y, i & 4 == 0 ? min.z : max.z) }
        return [(0, 1), (2, 3), (4, 5), (6, 7), (0, 2), (1, 3), (4, 6), (5, 7), (0, 4), (1, 5), (2, 6), (3, 7)].map { [c[$0.0], c[$0.1]] }
    }

    /// The clashes in `inspect.interference`'s answer.
    static func all(_ json: [String: Any]) -> [Clash] {
        func v3(_ any: Any?) -> SIMD3<Double>? {
            guard let a = any as? [NSNumber], a.count == 3, a.allSatisfy({ $0.isMeasurement }) else { return nil }
            return SIMD3(a[0].doubleValue, a[1].doubleValue, a[2].doubleValue)
        }
        return (json["interferences"] as? [Any] ?? []).compactMap { row in
            guard let c = row as? [String: Any] else { return nil }
            guard let a = c["a"] as? String, let b = c["b"] as? String, let box = c["bbox"] as? [String: Any],
                  !a.isEmpty, !b.isEmpty, let volume = c["volume_mm3"] as? NSNumber, volume.isMeasurement, volume.doubleValue > 0,
                  let lo = v3(box["min"]), let hi = v3(box["max"]),
                  lo.x <= hi.x, lo.y <= hi.y, lo.z <= hi.z else { return nil }
            return Clash(a: a, b: b, volume: volume.doubleValue, min: lo, max: hi)
        }
    }
}

private extension NSNumber {
    var isMeasurement: Bool { CFGetTypeID(self) != CFBooleanGetTypeID() && doubleValue.isFinite }
}

/// Keep usable markers even if another pair failed. Only a complete reply can establish clearance.
struct InterferenceReport: Equatable {
    let clashes: [Clash]
    let warning: String?

    init(failure: String) {
        clashes = []
        warning = failure
    }

    init(_ answer: Any?) {
        guard let json = answer as? [String: Any] else {
            clashes = []
            warning = "Interference check failed. Try again."
            return
        }
        clashes = Clash.all(json)
        func count(_ key: String) -> Int? {
            guard let number = json[key] as? NSNumber, number.isMeasurement,
                  let value = json[key] as? Int, value >= 0 else { return nil }
            return value
        }
        func flag(_ key: String) -> Bool? {
            guard let number = json[key] as? NSNumber, CFGetTypeID(number) == CFBooleanGetTypeID() else { return nil }
            return number.boolValue
        }
        guard let rows = json["interferences"] as? [Any], count("count") == rows.count, rows.count == clashes.count,
              let unchecked = json["unchecked"] as? [[String: Any]], let skipped = count("skipped_pairs"),
              let pending = count("pairs_not_checked"), let timedOut = flag("budget_exceeded"),
              let truncated = flag("truncated") else {
            warning = "The engine returned an incomplete interference report."
            return
        }
        var issues = [String]()
        if timedOut || pending > 0 { issues.append("Time limit reached.") }
        if truncated || skipped > 0 { issues.append("Pair limit reached. Skipped pairs: \(skipped).") }
        if let first = unchecked.first {
            let names = [first["a"], first["b"]].compactMap { $0 as? String }.joined(separator: " and ")
            let reason = first["reason"] as? String ?? "Could not check geometry."
            issues.append("Unchecked: \(unchecked.count). \(names) — \(reason)")
        }
        warning = issues.isEmpty ? nil : issues.joined(separator: " ")
    }
}

/// A surface analysis drawn on the model by the viewport's shader: zebra stripes (a mirrored
/// stripe light: smooth where the stripes flow on across an edge) or draft (green and red where
/// a face releases along the pull, yellow where it is steeper than the draft angle), or the
/// curvature map (the engine's: blue flat to red at the radius or tighter).
struct SurfaceAnalysis: Equatable {
    enum Kind { case zebra, draft, curvature }
    var kind: Kind
    var stripes = 12
    var direction = "+Z"
    /// Degrees.
    var angle = 1.0
    /// The curvature map's tightest radius, mm.
    var radius = 10.0

    static let directions = ["+X", "-X", "+Y", "-Y", "+Z", "-Z"]

    /// The shader's mode: 1 zebra, 2 draft; the curvature map comes as the scene's values.
    var mode: UInt32 {
        switch kind {
        case .zebra: 1
        case .draft: 2
        case .curvature: 0
        }
    }

    /// The radius `trigon.curvature_map` shows the map at, or nil to hide it.
    static func curvatureRadius(_ analysis: SurfaceAnalysis?) -> Double? {
        analysis?.kind == .curvature ? analysis?.radius : nil
    }
    var stripeCount: Float { Float(stripes) }

    /// The pull direction, and the sine of the draft angle in w.
    var pull: SIMD4<Float> {
        let s: Float = direction.hasPrefix("-") ? -1 : 1
        let axis: SIMD3<Float> = switch direction.last {
        case "X": SIMD3(s, 0, 0)
        case "Y": SIMD3(0, s, 0)
        default: SIMD3(0, 0, s)
        }
        return SIMD4(axis, Float(sin(angle * .pi / 180)))
    }
}
