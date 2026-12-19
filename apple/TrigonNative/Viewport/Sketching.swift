import Foundation
import simd

/// The sketch being edited, as the engine solved it: its plane and its curves in the world.
struct SketchInfo: Equatable, Sendable {
    struct Curve: Equatable, Sendable {
        var points: [SIMD3<Double>]
        var construction: Bool
        var reference: Bool
        var id = ""
        /// line, circle, arc, ellipse, spline.
        var kind = "line"
        /// Held entirely by constraints and dimensions (else it can still move).
        var determined = false
    }
    var name = ""
    var origin = SIMD3<Double>()
    var xAxis = SIMD3<Double>(1, 0, 0)
    var yAxis = SIMD3<Double>(0, 1, 0)
    var curves: [Curve] = []
    /// A 3D curve of the sketch (drawn in space, or taken from the model): its world polyline.
    struct Wire: Equatable, Sendable {
        var id: String
        var points: [SIMD3<Double>]
        var reference = false
    }
    var wires: [Wire] = []
    /// Its curves may leave its plane (3D Sketch).
    var threeD = false
    /// Its constraints and dimensions, to draw on it.
    var constraints: [ConstraintMark] = []
    /// The freedoms left (0: fully constrained); nil when the engine did not say.
    var dof: Int?

    /// How constrained it is, as the sketch panel says it.
    var constraintStatus: String? {
        guard let dof else { return nil }
        return dof == 0 ? "Fully constrained" : "\(dof) freedom\(dof == 1 ? "" : "s") left"
    }
    /// Each sketch point: where it is in the world, and in the sketch's own coordinates.
    var points: [(world: SIMD3<Double>, local: SIMD2<Double>)] = []
    /// Each point's id, in the order of `points` (empty when the engine gave none).
    var pointIDs: [String] = []
    /// Whether each point is fully constrained by constraints/dimensions.
    var pointDetermined: [Bool] = []
    var profiles = 0

    var normal: SIMD3<Double> { simd_normalize(simd_cross(xAxis, yAxis)) }

    static func == (a: SketchInfo, b: SketchInfo) -> Bool {
        // Constraints and freedoms too: removing one changes no curve, and the marks must follow.
        a.name == b.name && a.origin == b.origin && a.curves == b.curves && a.profiles == b.profiles && a.wires == b.wires && a.threeD == b.threeD
            && a.constraints == b.constraints && a.dof == b.dof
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
                  reference: c["reference"] as? Bool ?? false, id: c["id"] as? String ?? "", kind: c["kind"] as? String ?? "line",
                  determined: c["determined"] as? Bool ?? false)
        }
        let rawPoints = (json["points"] as? [[String: Any]] ?? []).compactMap { p -> (SIMD3<Double>, SIMD2<Double>, String, Bool)? in
            guard let w = v3(p["at"]), let l = p["local"] as? [NSNumber], l.count == 2 else { return nil }
            return (w, SIMD2(l[0].doubleValue, l[1].doubleValue), p["id"] as? String ?? "", p["determined"] as? Bool ?? false)
        }
        points = rawPoints.map { ($0.0, $0.1) }
        pointIDs = rawPoints.map(\.2)
        pointDetermined = rawPoints.map(\.3)
        profiles = json["profiles"] as? Int ?? 0
        wires = (json["wires"] as? [[String: Any]] ?? []).map { w in
            Wire(id: w["id"] as? String ?? "", points: (w["points"] as? [Any] ?? []).compactMap(v3), reference: w["reference"] as? Bool ?? false)
        }
        threeD = json["three_d"] as? Bool ?? false
        constraints = ConstraintMark.list(json["constraints"])
        dof = (json["dof"] as? NSNumber)?.intValue
    }

    init() {}

    /// A world point in the sketch's own coordinates.
    func local(_ p: SIMD3<Double>) -> SIMD2<Double> {
        SIMD2(simd_dot(p - origin, xAxis), simd_dot(p - origin, yAxis))
    }

    func world(_ q: SIMD2<Double>) -> SIMD3<Double> { origin + xAxis * q.x + yAxis * q.y }

    /// The end of a line or arc at sketch point `q` (within `tol` mm), as the engine names it:
    /// "<id>.start" or "<id>.end".
    func end(near q: SIMD2<Double>, within tol: Double) -> String? {
        for c in curves where (c.kind == "line" || c.kind == "arc") && !c.id.isEmpty && !c.reference {
            if let p = c.points.last, simd_distance(local(p), q) <= tol { return "\(c.id).end" }
            if let p = c.points.first, simd_distance(local(p), q) <= tol { return "\(c.id).start" }
        }
        return nil
    }
}

/// The sketch tools. A drag draws (press at one end, release at the other) and taps work too,
/// one point each; a line keeps going from where the last one ended.
enum SketchTool: String, CaseIterable, Identifiable {
    case line = "Line", rectangle = "Rectangle", centerRectangle = "Center Rectangle", threePointRectangle = "3-Point Rectangle"
    case circle = "Circle", threePointCircle = "3-Point Circle"
    case threePointArc = "3-Point Arc", centerArc = "Center Arc", tangentArc = "Tangent Arc"
    case polygon = "Polygon", edgePolygon = "Edge Polygon", slot = "Slot", ellipse = "Ellipse", spline = "Spline", conic = "Conic"
    case text = "Text", point = "Point"
    /// In a 3D sketch: through points in space (on the model, or on the sketch plane).
    case line3d = "3D Line", spline3d = "3D Spline"
    /// Picks curves to constrain, dimension or delete.
    case select = "Select"
    /// Change curves already drawn, by tapping them.
    case trim = "Trim", extend = "Extend", offset = "Offset", fillet = "Fillet", chamfer = "Chamfer"
    var id: String { rawValue }

    /// A 3D sketch's tool: its points are in space, not on the plane.
    var isThreeD: Bool { self == .line3d || self == .spline3d }

    /// The tools the ribbon offers: the 3D ones first in a 3D sketch, and only there.
    static func tools(threeD: Bool) -> [SketchTool] {
        threeD ? allCases.filter(\.isThreeD) + allCases.filter { !$0.isThreeD } : allCases.filter { !$0.isThreeD }
    }

    /// A modify tool: taps pick curves (see `SketchDrawing.modify`) rather than place points.
    var modifies: Bool { [.trim, .extend, .offset, .fillet, .chamfer].contains(self) }
    /// Placed with one tap.
    var isOneTap: Bool { self == .point || self == .text }

    /// SolidCraft's icon.
    var icon: String {
        switch self {
        case .line: "tg_line"
        case .rectangle: "tg_rect"
        case .centerRectangle: "tg_rect_center"
        case .threePointRectangle: "tg_rect3"
        case .edgePolygon: "tg_polygon_edge"
        case .conic: "tg_conic"
        case .circle: "tg_circle"
        case .threePointCircle: "tg_circle3"
        case .threePointArc: "tg_arc3"
        case .centerArc: "tg_arc_center"
        case .tangentArc: "tg_arc_tangent"
        case .polygon: "tg_polygon"
        case .slot: "tg_slot_overall"
        case .point: "tg_point"
        case .select: "tg_select"
        case .trim: "tg_trim"
        case .extend: "tg_extend"
        case .offset: "tg_offset"
        case .fillet: "tg_sketch_fillet"
        case .chamfer: "tg_sketch_chamfer"
        case .ellipse: "tg_ellipse"
        case .spline: "tg_spline"
        case .text: "tg_text"
        case .line3d: "tg_line3d"
        case .spline3d: "tg_spline3d"
        }
    }

    /// How many points the shape takes (a drag gives the first two).
    var clicks: Int {
        switch self {
        case .point, .text, .select, .trim, .extend, .offset, .fillet, .chamfer: 1
        case .threePointCircle, .threePointArc, .centerArc, .ellipse, .threePointRectangle, .conic: 3
        // As many as are tapped, until Done or a tap on the first.
        case .spline, .spline3d, .line3d: .max
        default: 2
        }
    }

    /// What to tap, point by point.
    var steps: [String] {
        switch self {
        case .line: ["start", "end"]
        case .rectangle: ["a corner", "the opposite corner"]
        case .centerRectangle: ["the centre", "a corner"]
        case .threePointRectangle: ["a corner", "the end of its first side", "how far across"]
        case .edgePolygon: ["one end of a side", "its other end (the polygon is built to its left)"]
        case .conic: ["the start", "the end", "the apex (where its end tangents meet)"]
        case .circle: ["the centre", "a point on the circle"]
        case .threePointCircle: ["a point", "a second point", "a third point"]
        case .threePointArc: ["the start", "the end", "a point the arc passes through"]
        case .centerArc: ["the centre", "the start", "the end (counter-clockwise)"]
        case .tangentArc: ["the end of a line or arc", "where the arc ends"]
        case .polygon: ["the centre", "a corner"]
        case .slot: ["one end", "the other end"]
        case .point: ["the point"]
        case .select: ["curves to constrain"]
        case .trim: ["the piece to cut away"]
        case .extend: ["a curve near the end to extend"]
        case .offset: ["the curve", "the side to offset to"]
        case .fillet: ["one curve", "the curve it meets"]
        case .chamfer: ["one line", "the line it meets"]
        case .ellipse: ["the centre", "the end of the long axis", "a point on the short side"]
        case .spline: ["the first point", "the points it passes through, then Done (or the first point again to close it)"]
        case .text: ["where the text starts"]
        case .line3d: ["a point on the model or the plane", "the next point, and on (the last point again ends it)"]
        case .spline3d: ["a point on the model or the plane", "the points it passes through, then Done"]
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
    /// Points tapped after the first, for shapes of three points.
    var through: [SIMD2<Double>] = []
    /// The curves picked with the Select tool, by id, in the order picked.
    var selected: [String] = []
    /// A slot's width (mm) and a polygon's sides.
    var width = 5.0
    var sides = 6
    /// The Text tool's words and capital height (mm).
    var text = "Text"
    var textHeight = 5.0
    /// An offset's distance, a fillet's radius or a chamfer's distance, mm.
    var amount = 2.0
    /// What the panels show of the drawing (not where the finger is): a change to it redraws them.
    struct Shown: Equatable {
        var tool: SketchTool
        var anchor: SIMD2<Double>?
        var through: [SIMD2<Double>]
        var selected: [String]
        var width: Double, sides: Int, text: String, textHeight: Double, amount: Double
        var points3: Int
    }
    var shown: Shown {
        Shown(tool: tool, anchor: anchor, through: through, selected: selected, width: width, sides: sides, text: text,
              textHeight: textHeight, amount: amount, points3: points3.count)
    }

    /// A 3D tool's points so far (a 3D line's last point, a 3D spline's all), and where the
    /// finger is in space.
    var points3: [SIMD3<Double>] = []
    var cursor3: SIMD3<Double>?
    var hasDraftPoint: Bool { anchor != nil || !points3.isEmpty || !through.isEmpty }

    /// A second finger can take over before the first one has placed its point.
    /// Keep earlier taps in a line chain, arc or spline, but discard this preview.
    mutating func cancelPreview(startedHere: Bool) {
        if startedHere { anchor = nil }
        cursor = nil
        cursor3 = nil
    }

    /// A 3D tool's tap at `p` in space: a 3D line's segment from its last point (the last point
    /// again ends the line); a 3D spline's next point (sent by `spline3D` at Done).
    mutating func add3D(_ p: SIMD3<Double>) -> (name: String, params: [String: Any])? {
        let q = { (v: SIMD3<Double>) in [v.x, v.y, v.z] }
        switch tool {
        case .line3d:
            guard let last = points3.last else { points3 = [p]; return nil }
            if simd_distance(last, p) < 1e-9 { points3 = []; return nil }
            points3 = [p]
            return ("sketch.line3d", ["points": [q(last), q(p)]])
        case .spline3d:
            points3.append(p)
            return nil
        default:
            return nil
        }
    }

    /// The engine refused `command`: a 3D line's chain goes back to the segment's start, where
    /// the line really ends, so the next tap goes on from there.
    mutating func refused(_ command: String, _ params: [String: Any]) {
        guard command == "sketch.line3d", tool == .line3d, let start = (params["points"] as? [[Double]])?.first, start.count == 3 else { return }
        points3 = [SIMD3(start[0], start[1], start[2])]
    }

    /// The 3D spline through the points tapped, or nil while there are fewer than two.
    func spline3D() -> (name: String, params: [String: Any])? {
        guard tool == .spline3d, points3.count >= 2 else { return nil }
        return ("sketch.spline3d", ["points": points3.map { [$0.x, $0.y, $0.z] }])
    }

    /// A modify tool's tap, on curve `curve` (nil: on nothing) at sketch point `q`: the command
    /// it completes, if any. Offset and Fillet keep their first curve in `selected`.
    mutating func modify(curve: String?, at q: SIMD2<Double>) -> (name: String, params: [String: Any])? {
        let at = [q.x, q.y]
        switch tool {
        case .trim, .extend:
            return curve.map { (tool == .trim ? "sketch.trim" : "sketch.extend", ["curve": $0, "at": at]) }
        case .offset:
            if let first = selected.first {
                selected = []
                return ("sketch.offset", ["curves": [first], "distance": amount, "side": at])
            }
            selected = curve.map { [$0] } ?? []
            return nil
        case .fillet, .chamfer:
            guard let curve else { selected = []; return nil }
            if let first = selected.first, first != curve {
                selected = []
                return tool == .fillet ? ("sketch.fillet", ["a": first, "b": curve, "radius": amount])
                    : ("sketch.chamfer.equal_distance", ["a": first, "b": curve, "distance": amount])
            }
            selected = [curve]
            return nil
        default:
            return nil
        }
    }

    /// The arc on from the curve end at the anchor, tangent to that curve, to `end`; nil when
    /// no line or arc ends there.
    func tangentArc(to end: SIMD2<Double>, on sketch: SketchInfo) -> (name: String, params: [String: Any])? {
        guard let a = anchor, simd_distance(a, end) > 1e-6,
              let start = sketch.end(near: a, within: max(step * 0.6, 0.5)) else { return nil }
        return ("sketch.arc.tangent", ["start": start, "end": [end.x, end.y]])
    }

    /// The spline through the points tapped (open, or `closed` round to the first), or nil while
    /// there are too few.
    func spline(closed: Bool) -> (name: String, params: [String: Any])? {
        guard let a = anchor else { return nil }
        let points = [a] + through
        guard points.count >= (closed ? 3 : 2) else { return nil }
        return ("sketch.spline.fit_point", ["points": points.map { [$0.x, $0.y] }, "periodic": closed])
    }

    /// Whether `end` is a middle point of a three-point shape rather than its last.
    func wantsMore(after end: SIMD2<Double>) -> Bool {
        anchor != nil && through.count + 2 < tool.clicks
    }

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
        guard let a = anchor else { return nil }
        let p = { (q: SIMD2<Double>) in [q.x, q.y] }
        if tool == .point { return ("sketch.point", ["point": p(a)]) }
        if tool == .text {
            let words = text.trimmingCharacters(in: .whitespaces)
            return words.isEmpty ? nil : ("sketch.text", ["text": words, "at": p(a), "height": textHeight])
        }
        if tool == .select || tool.modifies { return nil }
        guard simd_distance(a, end) > 1e-6, !wantsMore(after: end) else { return nil }
        let mid = through.first ?? end
        switch tool {
        case .point, .text, .select, .trim, .extend, .offset, .fillet, .chamfer, .spline, .tangentArc, .line3d, .spline3d:
            return nil
        case .ellipse:
            return ("sketch.ellipse", ["center": p(a), "major": p(mid), "minor": p(end)])
        case .centerRectangle:
            return ("sketch.rectangle.center", ["center": p(a), "corner": p(end)])
        case .threePointRectangle:
            return ("sketch.rectangle.three_point", ["p0": p(a), "p1": p(mid), "p2": p(end)])
        case .edgePolygon:
            return ("sketch.polygon.edge", ["p0": p(a), "p1": p(end), "sides": max(sides, 3)])
        case .conic:
            return ("sketch.conic", ["start": p(a), "end": p(mid), "apex": p(end), "rho": 0.5])
        case .threePointCircle:
            return ("sketch.circle.three_point", ["p0": p(a), "p1": p(mid), "p2": p(end)])
        case .threePointArc:
            return ("sketch.arc.three_point", ["start": p(a), "end": p(mid), "through": p(end)])
        case .centerArc:
            return ("sketch.arc.center_point", ["center": p(a), "start": p(mid), "end": p(end)])
        case .polygon:
            let d = end - a
            return ("sketch.polygon.inscribed", ["center": p(a), "radius": simd_length(d), "sides": max(sides, 3),
                                                 // Degrees as a plain number: the polygon takes no expression.
                                                 "angle": atan2(d.y, d.x) * 180 / .pi])
        case .slot:
            return ("sketch.slot.overall", ["p0": p(a), "p1": p(end), "width": width])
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
        if tool.isThreeD {
            // The points so far, on to where the finger is in space.
            let chain = points3 + (cursor3.map { [$0] } ?? [])
            return chain.count >= 2 ? [chain] : []
        }
        guard let a = anchor, let c = cursor else { return [] }
        let ring = { (center: SIMD2<Double>, r: Double, from: Double, sweep: Double) -> [SIMD3<Double>] in
            (0...64).map { i in sketch.world(center + SIMD2(cos(from + sweep * Double(i) / 64), sin(from + sweep * Double(i) / 64)) * r) }
        }
        switch tool {
        case .point, .text, .select, .trim, .extend, .offset, .fillet, .chamfer, .line3d, .spline3d:
            return []
        case .tangentArc:
            return [[sketch.world(a), sketch.world(c)]]
        case .spline:
            // Straight between the points so far, on to the finger.
            return [([a] + through + [c]).map(sketch.world)]
        case .ellipse:
            // The long axis to the major point; the short half-axis as far as the cursor is
            // from that axis.
            guard let m = through.first else { return [[sketch.world(a), sketch.world(c)]] }
            let u = m - a, major = simd_length(u)
            guard major > 1e-9 else { return [] }
            let dir = u / major, normal = SIMD2(-dir.y, dir.x), minor = max(abs(simd_dot(c - a, normal)), 1e-6)
            return [(0...64).map { i in
                let t = Double(i) / 64 * 2 * .pi
                return sketch.world(a + dir * (cos(t) * major) + normal * (sin(t) * minor))
            }]
        case .threePointRectangle:
            // The first side, then as far across as the cursor is from it.
            guard let m = through.first, simd_distance(a, m) > 1e-9 else { return [[sketch.world(a), sketch.world(c)]] }
            let dir = simd_normalize(m - a), across = SIMD2(-dir.y, dir.x) * simd_dot(c - a, SIMD2(-dir.y, dir.x))
            return [[a, m, m + across, a + across, a].map(sketch.world)]
        case .edgePolygon:
            // From the first corner along the edge, turning left by the exterior angle.
            let n = max(sides, 3), d = c - a
            var corners = [a], at = a
            for i in 0..<n {
                let t = atan2(d.y, d.x) + 2 * .pi * Double(i) / Double(n)
                at += SIMD2(cos(t), sin(t)) * simd_length(d)
                corners.append(at)
            }
            return [corners.map(sketch.world)]
        case .conic:
            // A parabola (rho ½): the quadratic Bézier with the apex as its control point.
            guard let m = through.first else { return [[sketch.world(a), sketch.world(c)]] }
            return [(0...48).map { i in
                let t = Double(i) / 48
                return sketch.world(a * ((1 - t) * (1 - t)) + c * (2 * t * (1 - t)) + m * (t * t))
            }]
        case .centerRectangle:
            let d = c - a
            let corners = [a - d, SIMD2(a.x + d.x, a.y - d.y), a + d, SIMD2(a.x - d.x, a.y + d.y), a - d]
            return [corners.map(sketch.world)]
        case .threePointCircle, .threePointArc:
            guard let m = through.first, let (center, r) = Self.circle(through: a, m, c) else {
                return [[sketch.world(a), sketch.world(through.first ?? c)]]
            }
            if tool == .threePointCircle { return [ring(center, r, 0, 2 * .pi)] }
            // From the start round through the third point to the end.
            let angle = { (q: SIMD2<Double>) in atan2(q.y - center.y, q.x - center.x) }
            let (s, e, t) = (angle(a), angle(m), angle(c))
            let ccw = { (x: Double) in (x - s).truncatingRemainder(dividingBy: 2 * .pi) + (x < s ? 2 * .pi : 0) }
            let sweep = ccw(t) < ccw(e) ? ccw(e) : ccw(e) - 2 * .pi
            return [ring(center, r, s, sweep)]
        case .centerArc:
            guard let m = through.first else { return [ring(a, simd_distance(a, c), 0, 2 * .pi)] }
            let s = atan2(m.y - a.y, m.x - a.x), e = atan2(c.y - a.y, c.x - a.x)
            var sweep = e - s
            if sweep <= 0 { sweep += 2 * .pi }
            return [ring(a, simd_distance(a, m), s, sweep)]
        case .polygon:
            let d = c - a, r = simd_length(d), start = atan2(d.y, d.x), n = max(sides, 3)
            return [(0...n).map { i in sketch.world(a + SIMD2(cos(start + 2 * .pi * Double(i) / Double(n)), sin(start + 2 * .pi * Double(i) / Double(n))) * r) }]
        case .slot:
            let d = c - a, len = simd_length(d)
            guard len > 1e-9 else { return [] }
            let along = atan2(d.y, d.x), h = width / 2
            return [ring(c, h, along - .pi / 2, .pi) + ring(a, h, along + .pi / 2, .pi) + [sketch.world(c + SIMD2(cos(along - .pi / 2), sin(along - .pi / 2)) * h)]]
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

extension SketchInfo {
    /// The curve nearest screen point `s` within `radius` points, by its id.
    /// The sketch point nearest screen point `s` within `radius` points, by id; nil when none is.
    func point(near s: SIMD2<Double>, radius: Double, project: (SIMD3<Double>) -> SIMD2<Double>?) -> String? {
        var best: (String, Double)?
        for (i, p) in points.enumerated() where i < pointIDs.count && !pointIDs[i].isEmpty {
            guard let q = project(p.world) else { continue }
            let d = simd_distance(q, s)
            if d <= radius, d < (best?.1 ?? .infinity) { best = (pointIDs[i], d) }
        }
        return best?.0
    }

    func curve(near s: SIMD2<Double>, radius: Double, project: (SIMD3<Double>) -> SIMD2<Double>?) -> String? {
        var best: (String, Double)?
        for c in curves where !c.id.isEmpty && !c.reference {
            let dist = distance(from: s, toPolyline: c.points.compactMap(project))
            if dist <= radius, dist < (best?.1 ?? .infinity) { best = (c.id, dist) }
        }
        return best?.0
    }

    /// Sketch-local coordinates of the point with id `id`, or nil when absent.
    func pointLocal(id: String) -> SIMD2<Double>? {
        guard let i = pointIDs.firstIndex(of: id), i < points.count else { return nil }
        return points[i].local
    }

    /// The id of another sketch point sitting at `local` (within `tol` mm), excluding `excluding`.
    func pointID(at local: SIMD2<Double>, excluding: String?, tolerance tol: Double = 1e-3) -> String? {
        for (i, p) in points.enumerated() where i < pointIDs.count && !pointIDs[i].isEmpty && pointIDs[i] != excluding {
            if simd_distance(p.local, local) <= tol { return pointIDs[i] }
        }
        return nil
    }

    /// The nearest 3D wire vertex within `radius` screen points, for dragging in a 3D sketch.
    func wirePoint(near s: SIMD2<Double>, radius: Double, project: (SIMD3<Double>) -> SIMD2<Double>?) -> (wire: String, index: Int, world: SIMD3<Double>)? {
        var best: ((String, Int, SIMD3<Double>), Double)?
        for w in wires where !w.id.isEmpty && !w.reference {
            for (idx, pt) in w.points.enumerated() {
                guard let q = project(pt) else { continue }
                let d = simd_distance(q, s)
                if d <= radius, d < (best?.1 ?? .infinity) { best = ((w.id, idx, pt), d) }
            }
        }
        return best?.0
    }
}

/// Interactive drag state while moving a sketch point or curve with the Select tool.
struct SketchDrag: Equatable {
    var entity: String
    var isPoint: Bool
    var startLocal: SIMD2<Double>
    var fromLocal: SIMD2<Double>
    /// Companion selected entities moving together as one translation.
    var with: [String] = []
    /// True once pointer/touch movement passed drag slop and entered live dragging.
    var moved = false
    /// Engine-reported progress (0..1) of the last drag frame.
    var reached = 1.0
    /// Another sketch point that a dragged point snapped directly onto (for auto-coincident on release).
    var snapPointID: String?

    /// Hit-tests points first (generous 18 pt radius), then curves, returning a drag target.
    static func begin(at local: SIMD2<Double>, screen: SIMD2<Double>, in sketch: SketchInfo, selected: [String],
                      hitRadius: Double = 18, project: (SIMD3<Double>) -> SIMD2<Double>?) -> SketchDrag? {
        if let pid = sketch.point(near: screen, radius: hitRadius, project: project) {
            let pLocal = sketch.pointLocal(id: pid) ?? local
            let companions = selected.contains(pid) ? selected.filter { $0 != pid } : []
            return SketchDrag(entity: pid, isPoint: true, startLocal: pLocal, fromLocal: pLocal, with: companions)
        }
        if let cid = sketch.curve(near: screen, radius: hitRadius, project: project) {
            let companions = selected.contains(cid) ? selected.filter { $0 != cid } : []
            return SketchDrag(entity: cid, isPoint: false, startLocal: local, fromLocal: local, with: companions)
        }
        return nil
    }

    /// Parameters for one live `trigon.sketch_drag` frame moving toward `to`.
    func params(to: SIMD2<Double>) -> [String: Any] {
        var out: [String: Any] = [
            "entity": entity,
            "from": [fromLocal.x, fromLocal.y],
            "to": [to.x, to.y],
        ]
        if !with.isEmpty { out["with"] = with }
        return out
    }

    /// Parameters for `trigon.sketch_drag_end`, adding a coincident snap when a point dropped onto another point.
    func endParams() -> [String: Any] {
        if isPoint, let target = snapPointID, target != entity {
            return ["constraint": ["command": "sketch.constraint.coincident", "params": ["a": entity, "b": target]]]
        }
        return [:]
    }

    /// Live readout shown by the finger while dragging: ΔX, ΔY in the design's unit, or "Fixed" when held.
    func liveLabel(to: SIMD2<Double>, unit: LengthUnit = .shown) -> String {
        let delta = to - startLocal
        if reached < 0.02 && simd_length(delta) > 0.5 {
            return "Fixed"
        }
        func fmt(_ v: Double) -> String {
            let r = (unit.shown(v) * 100).rounded() / 100
            let sign = r > 0 ? "+" : (r < 0 ? "−" : "")
            let mag = abs(r)
            let body = mag == mag.rounded() ? String(format: "%.0f", mag) : String(format: "%g", mag)
            return "\(sign)\(body)"
        }
        return "Δ \(fmt(delta.x)), \(fmt(delta.y)) \(unit.symbol)"
    }
}

/// The selected curves moved by `dx`, `dy` and turned `angle` degrees about `pivot` (or copied
/// there), or scaled by `factor` about it.
struct SketchTransform: Equatable {
    var dx = 10.0
    var dy = 0.0
    var angle = 0.0
    var factor = 2.0
    /// What a turn and a scale go about (sketch mm).
    var pivot = SIMD2<Double>.zero

    func move(_ ids: [String], copy: Bool) -> (String, [String: Any])? {
        guard !ids.isEmpty, dx != 0 || dy != 0 || angle != 0 else { return nil }
        return ("sketch.move", ["entities": ids, "translate": [dx, dy], "angle": angle, "center": [pivot.x, pivot.y], "copy": copy])
    }

    func scale(_ ids: [String]) -> (String, [String: Any])? {
        guard !ids.isEmpty, factor > 0, factor != 1 else { return nil }
        return ("sketch.scale", ["entities": ids, "base": [pivot.x, pivot.y], "factor": factor])
    }

    /// Moves a single sketch point to exact `[to.x, to.y]` millimetres.
    static func movePoint(_ id: String, to: SIMD2<Double>) -> (String, [String: Any]) {
        ("sketch.move_point", ["point": id, "to": [to.x, to.y]])
    }
}

/// The selected curves repeated: in a row along the sketch's X `spacing` apart, or evenly
/// round `center`; `count` includes the originals.
struct SketchPattern: Equatable {
    enum Kind: String, CaseIterable { case rectangular = "Row", circular = "Round" }
    var kind = Kind.rectangular
    var count = 4
    /// Millimetres between copies (a row).
    var spacing = 10.0
    /// What a round pattern goes round (sketch mm).
    var center = SIMD2<Double>.zero

    /// The engine command for the selected curves, or nil when it would make nothing.
    func command(_ ids: [String]) -> (String, [String: Any])? {
        guard !ids.isEmpty, count >= 2 else { return nil }
        switch kind {
        case .rectangular: return ("sketch.pattern.rectangular", ["entities": ids, "count": count, "spacing": spacing])
        case .circular: return ("sketch.pattern.circular", ["entities": ids, "center": [center.x, center.y], "count": count, "angle": 360.0])
        }
    }
}

/// A sketch constraint, offered when what is selected can take it.
enum SketchConstraint: String, CaseIterable, Identifiable {
    case horizontalVertical = "Horizontal / Vertical", parallel = "Parallel", perpendicular = "Perpendicular"
    case equal = "Equal", tangent = "Tangent", coincident = "Coincident"
    case concentric = "Concentric", symmetry = "Symmetry", fix = "Fix"
    case midpoint = "Midpoint", collinear = "Collinear"
    /// Not a constraint: the curves picked first mirrored about the line picked last.
    case mirror = "Mirror"
    var id: String { rawValue }

    var icon: String {
        switch self {
        case .horizontalVertical: "tg_c_hv"
        case .parallel: "tg_c_parallel"
        case .perpendicular: "tg_c_perpendicular"
        case .equal: "tg_c_equal"
        case .tangent: "tg_c_tangent"
        case .coincident: "tg_c_coincident"
        case .concentric: "tg_c_concentric"
        case .symmetry: "tg_c_symmetry"
        case .fix: "tg_c_fix"
        case .midpoint: "tg_c_midpoint"
        case .collinear: "tg_c_collinear"
        case .mirror: "tg_sketch_mirror"
        }
    }

    /// The engine command for the selected curves (ids and kinds, in order), or nil when they
    /// cannot take this constraint.
    func command(_ picked: [(id: String, kind: String)]) -> (String, [String: Any])? {
        let round = { (k: String) in k == "circle" || k == "arc" }
        switch (self, picked.count) {
        case (.horizontalVertical, 1) where picked[0].kind == "line":
            return ("sketch.constraint.horizontal_vertical", ["line": picked[0].id])
        case (.parallel, 2) where picked.allSatisfy({ $0.kind == "line" }):
            return ("sketch.constraint.parallel", ["a": picked[0].id, "b": picked[1].id])
        case (.perpendicular, 2) where picked.allSatisfy({ $0.kind == "line" }):
            return ("sketch.constraint.perpendicular", ["a": picked[0].id, "b": picked[1].id])
        case (.equal, 2) where picked.allSatisfy({ $0.kind == "line" }) || picked.allSatisfy({ round($0.kind) }):
            return ("sketch.constraint.equal", ["a": picked[0].id, "b": picked[1].id])
        case (.tangent, 2) where picked.contains(where: { round($0.kind) }):
            return ("sketch.constraint.tangent", ["a": picked[0].id, "b": picked[1].id])
        case (.coincident, 2) where picked.allSatisfy({ $0.kind == "line" }):
            return ("sketch.constraint.coincident", ["a": picked[0].id, "b": picked[1].id])
        case (.concentric, 2) where picked.allSatisfy({ round($0.kind) }):
            return ("sketch.constraint.concentric", ["a": picked[0].id, "b": picked[1].id])
        case (.symmetry, 3) where picked[2].kind == "line":
            return ("sketch.constraint.symmetry", ["a": picked[0].id, "b": picked[1].id, "line": picked[2].id])
        case (.midpoint, 2) where picked.allSatisfy({ $0.kind == "line" }):
            return ("sketch.constraint.midpoint", ["a": picked[0].id, "b": picked[1].id])
        case (.collinear, 2) where picked.allSatisfy({ $0.kind == "line" }):
            return ("sketch.constraint.collinear", ["a": picked[0].id, "b": picked[1].id])
        case (.fix, 1...):
            return ("sketch.constraint.fix", ["entities": picked.map(\.id)])
        case (.mirror, 2...) where picked.last?.kind == "line":
            return ("sketch.mirror", ["entities": picked.dropLast().map(\.id), "line": picked[picked.count - 1].id])
        default:
            return nil
        }
    }

    /// The dimension one curve takes (a line's length, a circle's diameter, an arc's radius),
    /// or two curves: parallel lines their distance, other lines their angle (degrees), a line
    /// and a circle or arc the gap, two circles or arcs the distance between their centres.
    static func dimension(_ picked: [(id: String, kind: String)], value: Double, parallel: Bool = false) -> (String, [String: Any])? {
        guard value > 0, let (_, unit) = dimensionLabel(picked, parallel: parallel) else { return nil }
        let text = "\(value) \(unit == "°" ? "deg" : "mm")"
        let round = { (k: String) in k == "circle" || k == "arc" }
        if picked.count == 1 {
            let type = switch picked[0].kind { case "line": "length"; case "circle": "diameter"; default: "radius" }
            return ("sketch.dimension", ["entities": [picked[0].id], "type": type, "value": text])
        }
        // Two points: their distance, aligned (`axis` may make it horizontal or vertical).
        if picked.allSatisfy({ $0.kind == "point" }) {
            return ("sketch.dimension", ["entities": picked.map(\.id), "type": "distance", "value": text])
        }
        if picked.allSatisfy({ round($0.kind) }) {
            return ("sketch.dimension", ["entities": picked.map { "\($0.id).center" }, "type": "distance", "value": text])
        }
        return ("sketch.dimension", ["entities": picked.map(\.id), "type": "auto", "value": text])
    }

    /// The same dimension from what was typed: a number gets the unit (a decimal comma read as
    /// a point), anything else (a parameter, a formula) passes through for the engine to work
    /// out, as the Parameters table's expressions do; nothing typed makes none.
    static func dimension(_ picked: [(id: String, kind: String)], expression: String, parallel: Bool = false,
                          axis: String = "distance", unit: LengthUnit = .shown) -> (String, [String: Any])? {
        let typed = expression.trimmingCharacters(in: .whitespaces)
        guard !typed.isEmpty, let (_, measures) = dimensionLabel(picked, parallel: parallel),
              let (command, params) = dimension(picked, value: 1, parallel: parallel) else { return nil }
        let number = typed.replacingOccurrences(of: ",", with: ".")
        var p = params
        p["value"] = Double(number) != nil ? "\(number) \(measures == "°" ? "deg" : unit.symbol)" : typed
        // Between two points: along the sketch's horizontal or vertical when asked.
        if picked.allSatisfy({ $0.kind == "point" }), ["horizontal", "vertical"].contains(axis) { p["type"] = axis }
        return (command, p)
    }

    /// What the dimension of these curves measures, and its unit, or nil when they take none.
    static func dimensionLabel(_ picked: [(id: String, kind: String)], parallel: Bool = false) -> (String, String)? {
        let round = { (k: String) in k == "circle" || k == "arc" }
        switch picked.map(\.kind) {
        case ["line"]: return ("Length", "mm")
        case ["circle"]: return ("Diameter", "mm")
        case ["arc"]: return ("Radius", "mm")
        case ["line", "line"]: return parallel ? ("Distance", "mm") : ("Angle", "°")
        case ["point", "point"]: return ("Distance", "mm")
        case let k where k.count == 2 && k.contains("point"): return ("Distance", "mm")
        case let k where k.count == 2 && k.allSatisfy(round): return ("Centres", "mm")
        case let k where k.count == 2 && k.contains("line") && k.contains(where: round): return ("Gap", "mm")
        default: return nil
        }
    }
}

extension SketchInfo {
    /// Whether two lines of the sketch run the same way (either direction).
    func parallel(_ a: String, _ b: String) -> Bool {
        func direction(_ id: String) -> SIMD3<Double>? {
            guard let c = curves.first(where: { $0.id == id }), let p = c.points.first, let q = c.points.last, p != q else { return nil }
            return simd_normalize(q - p)
        }
        guard let u = direction(a), let v = direction(b) else { return false }
        return simd_length(simd_cross(u, v)) < 1e-6
    }
}

extension SketchDrawing {
    /// The circle through three points (centre, radius), or nil when they are in a line.
    static func circle(through a: SIMD2<Double>, _ b: SIMD2<Double>, _ c: SIMD2<Double>) -> (SIMD2<Double>, Double)? {
        let d = 2 * (a.x * (b.y - c.y) + b.x * (c.y - a.y) + c.x * (a.y - b.y))
        guard abs(d) > 1e-12 else { return nil }
        let (a2, b2, c2) = (simd_length_squared(a), simd_length_squared(b), simd_length_squared(c))
        let center = SIMD2((a2 * (b.y - c.y) + b2 * (c.y - a.y) + c2 * (a.y - b.y)) / d,
                           (a2 * (c.x - b.x) + b2 * (a.x - c.x) + c2 * (b.x - a.x)) / d)
        return (center, simd_distance(center, a))
    }
}

/// One closed profile of a finished sketch: its outline and holes in the world, and a point
/// inside it in the sketch's coordinates (what Extrude is told to take).
struct SketchProfile: Equatable, Sendable {
    var outline: [SIMD3<Double>]
    var holes: [[SIMD3<Double>]]
    var point: SIMD2<Double>
    var area: Double
    /// The sketch's plane (origin, x, y) when the engine said it.
    var plane: (origin: SIMD3<Double>, x: SIMD3<Double>, y: SIMD3<Double>)?

    static func == (a: SketchProfile, b: SketchProfile) -> Bool {
        a.outline == b.outline && a.holes == b.holes && a.point == b.point && a.area == b.area
    }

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
        if let pl = json["plane"] as? [String: Any], let o = v3(pl["origin"]), let x = v3(pl["x"]), let y = v3(pl["y"]) {
            plane = (o, x, y)
        }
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
        default:
            return nil
        }
    }

    /// The command that fixes one size at `value` millimetres (or an expression).
    static func dimension(_ size: Size, to value: String, unit: LengthUnit = .shown) -> (String, [String: Any]) {
        let v = Double(value).map { "\($0) \(unit.symbol)" } ?? value
        return ("sketch.dimension", ["entities": [size.entity], "type": size.type, "value": v])
    }
}

/// What a sketch point can snap to, in the sketch's own coordinates.
struct SnapTargets {
    /// Sketch points: the ends of lines and arcs, corners, placed points.
    var points: [SIMD2<Double>] = []
    var centers: [SIMD2<Double>] = []
    var midpoints: [SIMD2<Double>] = []
    /// The curves as straight pieces, to land on.
    var segments: [(SIMD2<Double>, SIMD2<Double>)] = []

    init() {}

    /// The targets of the sketch being edited: its points, each line's middle, each circle's,
    /// arc's and ellipse's centre, and every curve's pieces. Optionally excludes `excludingPointID`
    /// so a point being dragged snaps to other geometry rather than its own previous position.
    init(_ sketch: SketchInfo, excludingPointID: String? = nil) {
        let excludedLocal = excludingPointID.flatMap { sketch.pointLocal(id: $0) }
        points = sketch.points.enumerated().compactMap { i, pt in
            if let ex = excludingPointID, i < sketch.pointIDs.count, sketch.pointIDs[i] == ex { return nil }
            if let exLocal = excludedLocal, simd_distance(pt.local, exLocal) < 1e-6 { return nil }
            return pt.local
        }
        for c in sketch.curves where !c.reference || c.kind != "line" {
            let p = c.points.map(sketch.local)
            guard p.count >= 2 else { continue }
            // When dragging an endpoint, skip segments incident on it so it does not snap to its own edge.
            if let exLocal = excludedLocal,
               (simd_distance(p[0], exLocal) < 1e-6 || simd_distance(p[p.count - 1], exLocal) < 1e-6) {
                continue
            }
            segments += zip(p, p.dropFirst()).map { ($0, $1) }
            switch c.kind {
            case "line" where p.count == 2:
                midpoints.append((p[0] + p[1]) / 2)
            case "circle", "ellipse":
                // A closed polyline repeats its first point: leave it out of the average.
                let ring = simd_distance(p[0], p[p.count - 1]) < 1e-9 ? Array(p.dropLast()) : p
                centers.append(ring.reduce(.zero, +) / Double(ring.count))
            case "arc":
                if let o = Self.circumcentre(p[0], p[p.count / 2], p[p.count - 1]) { centers.append(o) }
                midpoints.append(p[p.count / 2])
            default:
                break
            }
        }
    }

    /// The centre of the circle through three points, or nil when they are in line.
    static func circumcentre(_ a: SIMD2<Double>, _ b: SIMD2<Double>, _ c: SIMD2<Double>) -> SIMD2<Double>? {
        let d = 2 * (a.x * (b.y - c.y) + b.x * (c.y - a.y) + c.x * (a.y - b.y))
        guard abs(d) > 1e-12 else { return nil }
        let (a2, b2, c2) = (simd_length_squared(a), simd_length_squared(b), simd_length_squared(c))
        return SIMD2((a2 * (b.y - c.y) + b2 * (c.y - a.y) + c2 * (a.y - b.y)) / d,
                     (a2 * (c.x - b.x) + b2 * (a.x - c.x) + c2 * (b.x - a.x)) / d)
    }
}

/// Where a point being drawn lands, as Shapr3D and Fusion infer it, and what it found.
struct SketchSnap: Equatable {
    enum Kind: String { case point, center, midpoint, onCurve, aligned, squared, grid, free }
    /// A dashed guide from the point it lines up with to where it lands.
    struct Guide: Equatable {
        var from: SIMD2<Double>
        var to: SIMD2<Double>
    }
    var point: SIMD2<Double>
    var kind: Kind
    var guides: [Guide] = []

    /// `p` snapped, within `tolerance` (mm): to a sketch point, else a centre, else a midpoint,
    /// else a curve; else lined up across or along with a point (or both); else squared level
    /// or upright from `anchor` (the line's start); else on the grid of `step`.
    static func find(_ p: SIMD2<Double>, in t: SnapTargets, tolerance tol: Double, anchor: SIMD2<Double>?, step: Double) -> SketchSnap {
        func nearest(_ list: [SIMD2<Double>]) -> SIMD2<Double>? {
            list.map { ($0, simd_distance($0, p)) }.filter { $0.1 <= tol }.min { $0.1 < $1.1 }?.0
        }
        if let q = nearest(t.points) { return SketchSnap(point: q, kind: .point) }
        if let q = nearest(t.centers) { return SketchSnap(point: q, kind: .center) }
        if let q = nearest(t.midpoints) { return SketchSnap(point: q, kind: .midpoint) }
        let onCurve = t.segments.map { s -> (SIMD2<Double>, Double) in
            let d = s.1 - s.0, l2 = simd_length_squared(d)
            let f = l2 > 0 ? min(max(simd_dot(p - s.0, d) / l2, 0), 1) : 0
            let q = s.0 + d * f
            return (q, simd_distance(q, p))
        }.filter { $0.1 <= tol }.min { $0.1 < $1.1 }
        if let (q, _) = onCurve { return SketchSnap(point: q, kind: .onCurve) }
        // Lined up with a point: the one nearest across, the nearest along breaking ties (the
        // guide is drawn from it). The line's own start is squared to below, by angle.
        let marks = t.points + t.centers + t.midpoints
        func lined(_ axis: Int) -> SIMD2<Double>? {
            marks.filter { abs($0[axis] - p[axis]) <= tol && simd_distance($0, p) > tol }
                .min { (abs($0[axis] - p[axis]), abs($0[1 - axis] - p[1 - axis])) < (abs($1[axis] - p[axis]), abs($1[1 - axis] - p[1 - axis])) }
        }
        let (alongX, alongY) = (lined(0), lined(1))
        if alongX != nil || alongY != nil {
            var q = p
            var guides: [Guide] = []
            if let a = alongX { q.x = a.x }
            if let b = alongY { q.y = b.y }
            if let a = alongX { guides.append(Guide(from: a, to: q)) }
            if let b = alongY { guides.append(Guide(from: b, to: q)) }
            return SketchSnap(point: q, kind: .aligned, guides: guides)
        }
        if let a = anchor {
            let d = p - a
            if simd_length(d) > 1e-9 {
                let angle = atan2(abs(d.y), abs(d.x)) * 180 / .pi
                if angle <= SketchDrawing.axisSnapDegrees {
                    let q = SIMD2(p.x, a.y)
                    return SketchSnap(point: q, kind: .squared, guides: [Guide(from: a, to: q)])
                }
                if angle >= 90 - SketchDrawing.axisSnapDegrees {
                    let q = SIMD2(a.x, p.y)
                    return SketchSnap(point: q, kind: .squared, guides: [Guide(from: a, to: q)])
                }
            }
        }
        if step > 0 { return SketchSnap(point: SketchDrawing.onGrid(p, step: step), kind: .grid) }
        return SketchSnap(point: p, kind: .free)
    }
}

extension SketchDrawing {
    /// The size of the shape being drawn, as it shows by the finger at `end`: a line's length
    /// and angle, a rectangle's sides, a circle's diameter, a polygon's or arc's radius; nil
    /// before the first point or for tools without one.
    func live(to end: SIMD2<Double>) -> String? {
        guard let a = anchor else { return nil }
        let unit = LengthUnit.shown
        func mm(_ v: Double) -> String {
            let r = (unit.shown(v) * 100).rounded() / 100
            return r == r.rounded() ? String(format: "%.0f", r) : String(format: "%g", r)
        }
        let d = end - a
        switch tool {
        case .line, .slot, .edgePolygon:
            var angle = atan2(d.y, d.x) * 180 / .pi
            if angle < 0 { angle += 360 }
            return "\(mm(simd_length(d))) \(unit.symbol)  \(String(format: "%.1f", angle))°"
        case .rectangle:
            return "\(mm(abs(d.x))) × \(mm(abs(d.y))) \(unit.symbol)"
        case .centerRectangle:
            return "\(mm(2 * abs(d.x))) × \(mm(2 * abs(d.y))) \(unit.symbol)"
        case .circle:
            return "Ø \(mm(2 * simd_length(d))) \(unit.symbol)"
        case .polygon, .centerArc:
            return "R \(mm(simd_length(d))) \(unit.symbol)"
        default:
            return through.isEmpty ? "\(mm(simd_length(d))) \(unit.symbol)" : nil
        }
    }
}

/// A constraint or dimension of the sketch being edited, as it is drawn on the sketch: a mark
/// (or a dimension's value) at each place it holds, as Fusion shows them.
struct ConstraintMark: Equatable, Sendable {
    var id: String
    var kind: String
    /// Where to draw it: the middle of each curve it holds, or its point (world mm).
    var anchors: [SIMD3<Double>]
    /// A dimension's value: mm, or degrees for an angle.
    var value: Double?
    /// A driven (reference) dimension: it measures, it does not hold.
    var driven = false
    /// A dimension's parameter: changing it changes the dimension.
    var param: String?

    /// Its value as shown: a length in `unit`, an angle in degrees.
    func shownValue(in unit: LengthUnit = .shown) -> Double? {
        value.map { kind == "angle" ? $0 : unit.shown($0) }
    }

    /// What it is, as a menu names it.
    var title: String { kind == "distance" ? "Dimension" : kind.capitalized }

    /// A new value for a dimension (a number gets its unit; a parameter or formula passes
    /// through), through its parameter; nil for a relation or nothing typed.
    func edit(_ typed: String, unit: LengthUnit = .shown) -> (String, [String: Any])? {
        let t = typed.trimmingCharacters(in: .whitespaces)
        guard let param, isDimension, !t.isEmpty else { return nil }
        let number = t.replacingOccurrences(of: ",", with: ".")
        let expression = Double(number) != nil ? "\(number) \(kind == "angle" ? "deg" : unit.symbol)" : t
        return ("parameters.change", ["name": param, "expression": expression])
    }

    /// Takes it off the sketch.
    var remove: (String, [String: Any]) { ("sketch.delete", ["entities": [id]]) }

    static let kinds: [String: String] = [
        "horizontal": "H", "vertical": "V", "parallel": "∥", "perpendicular": "⊥", "collinear": "⫽", "tangent": "◠",
        "equal": "=", "concentric": "◎", "midpoint": "△", "symmetric": "⇋", "fix": "⚲",
        "distance": "", "radius": "R", "diameter": "⌀", "angle": "",
    ]

    var isDimension: Bool { value != nil }

    /// What is drawn: the relation's mark, or the dimension's value (bracketed when driven).
    var badge: String { badge(in: .shown) }

    /// The badge with a length in `unit` (an angle in degrees).
    func badge(in unit: LengthUnit) -> String {
        guard let value = shownValue(in: unit) else { return Self.kinds[kind] ?? "" }
        let number = value.formatted(.number.precision(.fractionLength(0...2)).grouping(.never))
        let text = (Self.kinds[kind] ?? "") + number + (kind == "angle" ? "°" : "")
        return driven ? "(\(text))" : text
    }

    /// The engine's list (`sketch()["constraints"]`), leaving out kinds it has no mark for and
    /// ones with nowhere to draw.
    static func list(_ json: Any?) -> [ConstraintMark] {
        (json as? [[String: Any]] ?? []).compactMap { c in
            guard let id = c["id"] as? String, let kind = c["kind"] as? String, kinds[kind] != nil else { return nil }
            let anchors = (c["anchors"] as? [[Any]] ?? []).compactMap { a -> SIMD3<Double>? in
                let v = a.compactMap { ($0 as? NSNumber)?.doubleValue }
                return v.count == 3 ? SIMD3(v[0], v[1], v[2]) : nil
            }
            guard !anchors.isEmpty else { return nil }
            return ConstraintMark(id: id, kind: kind, anchors: anchors, value: (c["value"] as? NSNumber)?.doubleValue,
                                  driven: c["driven"] as? Bool ?? false, param: c["param"] as? String)
        }
    }
}

/// Revolve's axis and its angle ring: about the sketch's X or Y (through the sketch's origin)
/// or a world axis (through the world's), the ring standing on the axis level with the
/// profiles' middle.
enum RevolveAxis {
    static func ring(axis: String, profiles: [SketchProfile]) -> (centre: SIMD3<Double>, axis: SIMD3<Double>)? {
        let points = profiles.flatMap(\.outline)
        guard !points.isEmpty else { return nil }
        let middle = points.reduce(.zero, +) / Double(points.count)
        let line: (SIMD3<Double>, SIMD3<Double>)
        switch axis {
        case "x", "y":
            guard let pl = profiles.first?.plane else { return nil }
            line = (pl.origin, simd_normalize(axis == "x" ? pl.x : pl.y))
        case "X": line = (.zero, SIMD3(1, 0, 0))
        case "Y": line = (.zero, SIMD3(0, 1, 0))
        case "Z": line = (.zero, SIMD3(0, 0, 1))
        default: return nil
        }
        let along = simd_dot(middle - line.0, line.1)
        return (line.0 + line.1 * along, line.1)
    }
}

/// A construction plane, axis or point as the 3D view draws it.
struct ConstructionItem: Equatable, Sendable {
    enum Shape: Equatable, Sendable {
        case plane(origin: SIMD3<Double>, x: SIMD3<Double>, y: SIMD3<Double>)
        case axis(origin: SIMD3<Double>, dir: SIMD3<Double>)
        case point(SIMD3<Double>)
    }

    var name: String
    var shape: Shape
    /// Shown, not hidden by its eye or its folder in the Browser.
    var visible = true

    /// The lines of the items shown, for a model about `size` across.
    static func drawn(_ items: [ConstructionItem], size: Double) -> [[SIMD3<Double>]] {
        items.filter(\.visible).flatMap { $0.lines(size: size) }
    }

    /// The engine's list (`trigon.construction`); kinds it does not know are left out.
    static func list(_ json: Any?) -> [ConstructionItem] {
        func v(_ any: Any?) -> SIMD3<Double>? {
            guard let a = any as? [Any], a.count == 3 else { return nil }
            let d = a.compactMap { ($0 as? NSNumber)?.doubleValue }
            return d.count == 3 ? SIMD3(d[0], d[1], d[2]) : nil
        }
        return (json as? [[String: Any]] ?? []).compactMap { c -> ConstructionItem? in
            let name = c["name"] as? String ?? ""
            var item: ConstructionItem? = switch c["kind"] as? String {
            case "plane":
                v(c["origin"]).flatMap { o in v(c["x"]).flatMap { x in v(c["y"]).map { y in
                    ConstructionItem(name: name, shape: .plane(origin: o, x: simd_normalize(x), y: simd_normalize(y)))
                } } }
            case "axis":
                v(c["origin"]).flatMap { o in v(c["dir"]).flatMap { d in
                    simd_length(d) > 0 ? ConstructionItem(name: name, shape: .axis(origin: o, dir: simd_normalize(d))) : nil
                } }
            case "point":
                v(c["at"]).map { ConstructionItem(name: name, shape: .point($0)) }
            default:
                nil
            }
            item?.visible = c["visible"] as? Bool ?? true
            return item
        }
    }

    /// Its lines for a model about `size` across: a plane's square outline (size across), an
    /// axis 1.2 × size each way from its origin, a point's cross (size / 25 each way).
    func lines(size: Double) -> [[SIMD3<Double>]] {
        switch shape {
        case let .plane(o, x, y):
            let h = size / 2
            let c = [o - x * h - y * h, o + x * h - y * h, o + x * h + y * h, o - x * h + y * h]
            return [c + [c[0]]]
        case let .axis(o, d):
            return [[o - d * size * 1.2, o + d * size * 1.2]]
        case let .point(p):
            let k = size / 25
            return [SIMD3(1, 0, 0), SIMD3(0, 1, 0), SIMD3(0, 0, 1)].map { [p - $0 * k, p + $0 * k] }
        }
    }
}
