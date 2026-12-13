import Foundation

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

    /// The answer as label and value rows, the most useful first.
    static func rows(_ answer: [String: Any]) -> [(String, String)] {
        func d(_ any: Any?) -> Double? { (any as? NSNumber)?.doubleValue }
        func mm(_ v: Double) -> String { String(format: "%.3f mm", v) }
        var rows: [(String, String)] = []
        if answer["items"] == nil, let bodies = answer["bodies"] as? [[String: Any]] {
            // The whole design: each body's volume, area and mass.
            for b in bodies {
                let name = b["name"] as? String ?? "Body"
                if let v = d(b["volume_mm3"]) { rows.append(("\(name) volume", String(format: "%.1f mm³", v))) }
                if let a = d(b["area_mm2"]) { rows.append(("\(name) area", String(format: "%.1f mm²", a))) }
                if let m = d(b["mass_g"]) { rows.append(("\(name) mass", String(format: "%.1f g", m))) }
            }
            return rows
        }
        if let v = d(answer["distance_mm"]) { rows.append(("Distance", mm(v))) }
        if let v = d(answer["center_distance"]) { rows.append(("Centre to centre", mm(v))) }
        if let v = d(answer["angle_deg"]) { rows.append(("Angle", String(format: "%.2f°", v))) }
        if let v = d(answer["max"]) { rows.append(("Largest distance", mm(v))) }
        for (i, item) in (answer["items"] as? [[String: Any]] ?? []).enumerated() {
            let n = (answer["items"] as? [Any])?.count ?? 1 > 1 ? " \(i + 1)" : ""
            if let v = d(item["area_mm2"]) { rows.append(("Area\(n)", String(format: "%.2f mm²", v))) }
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
