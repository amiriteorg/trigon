import Foundation
import simd

/// The sketch being edited, as the engine solved it: its plane and its curves in the world.
struct SketchInfo: Equatable, Sendable {
    struct Curve: Equatable, Sendable {
        var points: [SIMD3<Double>]
        var construction: Bool
        var reference: Bool
    }
    var name = ""
    var origin = SIMD3<Double>()
    var xAxis = SIMD3<Double>(1, 0, 0)
    var yAxis = SIMD3<Double>(0, 1, 0)
    var curves: [Curve] = []
    /// Each sketch point: where it is in the world, and in the sketch's own coordinates.
    var points: [(world: SIMD3<Double>, local: SIMD2<Double>)] = []
    var profiles = 0

    var normal: SIMD3<Double> { simd_normalize(simd_cross(xAxis, yAxis)) }

    static func == (a: SketchInfo, b: SketchInfo) -> Bool {
        a.name == b.name && a.origin == b.origin && a.curves == b.curves && a.profiles == b.profiles
            && a.points.map(\.local) == b.points.map(\.local)
    }

    /// From `tc_sketch`'s JSON; nil when no sketch is being edited.
    init?(json: [String: Any]) {
        guard json["active"] as? Bool == true, let plane = json["plane"] as? [String: Any] else { return nil }
        func v3(_ any: Any?) -> SIMD3<Double>? {
            guard let a = any as? [NSNumber], a.count == 3 else { return nil }
            return SIMD3(a[0].doubleValue, a[1].doubleValue, a[2].doubleValue)
        }
        name = json["name"] as? String ?? "Sketch"
        origin = v3(plane["origin"]) ?? .zero
        xAxis = v3(plane["x"]) ?? SIMD3(1, 0, 0)
        yAxis = v3(plane["y"]) ?? SIMD3(0, 1, 0)
        curves = (json["curves"] as? [[String: Any]] ?? []).map { c in
            Curve(points: (c["points"] as? [Any] ?? []).compactMap(v3), construction: c["construction"] as? Bool ?? false,
                  reference: c["reference"] as? Bool ?? false)
        }
        points = (json["points"] as? [[String: Any]] ?? []).compactMap { p in
            guard let w = v3(p["at"]), let l = p["local"] as? [NSNumber], l.count == 2 else { return nil }
            return (w, SIMD2(l[0].doubleValue, l[1].doubleValue))
        }
        profiles = json["profiles"] as? Int ?? 0
    }

    init() {}

    /// A world point in the sketch's own coordinates.
    func local(_ p: SIMD3<Double>) -> SIMD2<Double> {
        SIMD2(simd_dot(p - origin, xAxis), simd_dot(p - origin, yAxis))
    }

    func world(_ q: SIMD2<Double>) -> SIMD3<Double> { origin + xAxis * q.x + yAxis * q.y }
}

/// The sketch tools. A drag draws (press at one end, release at the other) and taps work too,
/// one point each; a line keeps going from where the last one ended.
enum SketchTool: String, CaseIterable, Identifiable {
    case line = "Line", rectangle = "Rectangle", circle = "Circle"
    var id: String { rawValue }
    var symbol: String {
        switch self {
        case .line: "line.diagonal"
        case .rectangle: "rectangle"
        case .circle: "circle"
        }
    }
}

/// Turns points on screen into sketch commands for the engine.
struct SketchDrawing {
    var tool: SketchTool = .line
    /// The first point of the shape being drawn, in sketch coordinates.
    var anchor: SIMD2<Double>?
    /// Where the finger or pointer is now (for the rubber band), in sketch coordinates.
    var cursor: SIMD2<Double>?
    /// The grid free points land on (millimetres; 0: none), set from the zoom.
    var step = 0.0

    /// The grid for a zoom: the 1-2-5 step (mm) at least eight screen points across.
    static func gridStep(mmPerPoint: Double) -> Double {
        let raw = max(mmPerPoint * 8, 1e-6)
        let base = pow(10, floor(log10(raw)))
        for m in [1.0, 2, 5, 10] where m * base >= raw * (1 - 1e-9) { return (m * base * 1e9).rounded() / 1e9 }
        return base * 10
    }

    /// `p` on the grid of `step`.
    static func onGrid(_ p: SIMD2<Double>, step: Double) -> SIMD2<Double> {
        guard step > 0 else { return p }
        return SIMD2((p.x / step).rounded() * step, (p.y / step).rounded() * step)
    }

    /// Snap radius on screen, points: a tap this close to a sketch point lands on it.
    static let snap = 12.0
    /// A line this close to level or upright (degrees) is made exactly so.
    static let axisSnapDegrees = 4.0

    /// Where a line from the anchor to `p` ends once squared up: within the snap angle of
    /// horizontal or vertical it is exactly that. Other tools and the first point: `p` as is.
    func squared(_ p: SIMD2<Double>) -> SIMD2<Double> {
        guard tool == .line, let a = anchor else { return p }
        let d = p - a
        guard simd_length(d) > 1e-9 else { return p }
        let angle = atan2(abs(d.y), abs(d.x)) * 180 / .pi
        if angle <= Self.axisSnapDegrees { return SIMD2(p.x, a.y) }
        if angle >= 90 - Self.axisSnapDegrees { return SIMD2(a.x, p.y) }
        return p
    }

    /// The command a second point completes, and whether the tool goes on from there (a line).
    func command(to end: SIMD2<Double>) -> (name: String, params: [String: Any])? {
        guard let a = anchor, simd_distance(a, end) > 1e-6 else { return nil }
        switch tool {
        case .line:
            // Inferred: a level or upright line keeps that as a constraint, not just a look.
            return ("sketch.line", ["points": [[a.x, a.y], [end.x, end.y]], "infer": true])
        case .rectangle:
            return ("sketch.rectangle.two_point", ["p0": [a.x, a.y], "p1": [end.x, end.y]])
        case .circle:
            let r = simd_distance(a, end)
            let radius = step > 0 ? max((r / step).rounded(), 1) * step : r
            return ("sketch.circle.center", ["center": [a.x, a.y], "radius": radius])
        }
    }

    /// The rubber band from the anchor to the cursor, as world-space polylines.
    func preview(on sketch: SketchInfo) -> [[SIMD3<Double>]] {
        guard let a = anchor, let c = cursor else { return [] }
        switch tool {
        case .line:
            return [[sketch.world(a), sketch.world(c)]]
        case .rectangle:
            let corners = [a, SIMD2(c.x, a.y), c, SIMD2(a.x, c.y), a]
            return [corners.map(sketch.world)]
        case .circle:
            let r = simd_distance(a, c)
            return [(0...64).map { i in
                let t = Double(i) / 64 * 2 * .pi
                return sketch.world(a + SIMD2(cos(t), sin(t)) * r)
            }]
        }
    }
}

/// One closed profile of a finished sketch: its outline and holes in the world, and a point
/// inside it in the sketch's coordinates (what Extrude is told to take).
struct SketchProfile: Equatable, Sendable {
    var outline: [SIMD3<Double>]
    var holes: [[SIMD3<Double>]]
    var point: SIMD2<Double>
    var area: Double

    init?(json: [String: Any]) {
        func v3(_ any: Any?) -> SIMD3<Double>? {
            guard let a = any as? [NSNumber], a.count == 3 else { return nil }
            return SIMD3(a[0].doubleValue, a[1].doubleValue, a[2].doubleValue)
        }
        guard let p = json["point"] as? [NSNumber], p.count == 2 else { return nil }
        outline = (json["outline"] as? [Any] ?? []).compactMap(v3)
        holes = (json["holes"] as? [[Any]] ?? []).map { $0.compactMap(v3) }
        point = SIMD2(p[0].doubleValue, p[1].doubleValue)
        area = (json["area"] as? NSNumber)?.doubleValue ?? 0
        guard outline.count >= 3 else { return nil }
    }

    /// Whether screen point `s` is inside the profile as `project` puts it on screen (inside
    /// the outline and in none of the holes, even-odd).
    func contains(_ s: SIMD2<Double>, project: (SIMD3<Double>) -> SIMD2<Double>?) -> Bool {
        func inside(_ ring: [SIMD3<Double>]) -> Bool {
            let pts = ring.compactMap(project)
            guard pts.count == ring.count, pts.count >= 3 else { return false }
            var odd = false
            var j = pts.count - 1
            for i in 0..<pts.count {
                let (a, b) = (pts[i], pts[j])
                if (a.y > s.y) != (b.y > s.y), s.x < (b.x - a.x) * (s.y - a.y) / (b.y - a.y) + a.x { odd.toggle() }
                j = i
            }
            return odd
        }
        return inside(outline) && !holes.contains(where: inside)
    }
}

/// The shape just drawn, with the sketch entities its sizes belong to: what the inspector
/// offers to dimension (a line's length, a rectangle's width and height, a circle's diameter).
struct DrawnShape: Equatable {
    struct Size: Equatable, Identifiable {
        var id: String { label }
        let label: String
        let entity: String
        let type: String
        var value: Double
    }
    let tool: SketchTool
    var sizes: [Size]

    /// From the command that drew it and what the engine said it created.
    init?(tool: SketchTool, params: [String: Any], result: Any) {
        guard let r = result as? [String: Any] else { return nil }
        let created = r["created"] as? [String: Any] ?? [:]
        let curves = created["curves"] as? [String] ?? []
        func pt(_ any: Any?) -> SIMD2<Double>? {
            guard let a = any as? [Double], a.count == 2 else { return nil }
            return SIMD2(a[0], a[1])
        }
        self.tool = tool
        switch tool {
        case .line:
            guard let id = curves.first, let ps = params["points"] as? [[Double]], ps.count == 2,
                  let a = pt(ps[0]), let b = pt(ps[1]) else { return nil }
            sizes = [Size(label: "Length", entity: id, type: "length", value: simd_distance(a, b))]
        case .rectangle:
            guard let sides = r["sides"] as? [String: String], let bottom = sides["bottom"], let left = sides["left"],
                  let a = pt(params["p0"]), let b = pt(params["p1"]) else { return nil }
            sizes = [Size(label: "Width", entity: bottom, type: "length", value: abs(b.x - a.x)),
                     Size(label: "Height", entity: left, type: "length", value: abs(b.y - a.y))]
        case .circle:
            guard let id = curves.first(where: { $0.hasPrefix("c") }) ?? curves.first, let radius = params["radius"] as? Double else { return nil }
            sizes = [Size(label: "Diameter", entity: id, type: "diameter", value: radius * 2)]
        }
    }

    /// The command that fixes one size at `value` millimetres (or an expression).
    static func dimension(_ size: Size, to value: String) -> (String, [String: Any]) {
        let v = Double(value).map { "\($0) mm" } ?? value
        return ("sketch.dimension", ["entities": [size.entity], "type": size.type, "value": v])
    }
}
