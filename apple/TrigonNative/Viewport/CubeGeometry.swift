import simd

/// The orientation cube's geometry, apart from drawing: its 26 parts (6 faces, 12 edges, 8
/// corners) as cells on the faces the camera sees, which cell a point is in, and the view each
/// part stands for. A part is named by its direction from the centre, each component -1, 0 or 1:
/// (0, -1, 0) is Front, (0, -1, 1) the edge between Front and Top, (1, -1, 1) a corner.
enum CubeGeometry {
    /// One face: its outward axis and the in-face directions its label's right and down follow.
    struct Face {
        let normal: SIMD3<Int>
        let u: SIMD3<Int>
        let v: SIMD3<Int>
        let label: String
    }

    /// Front looks along +Y (the camera on the -Y side), as the app's standard views do; a side
    /// face's label is upright (down is -Z), the top's reads from the front.
    static let faces: [Face] = [
        Face(normal: SIMD3(0, -1, 0), u: SIMD3(1, 0, 0), v: SIMD3(0, 0, -1), label: "FRONT"),
        Face(normal: SIMD3(1, 0, 0), u: SIMD3(0, 1, 0), v: SIMD3(0, 0, -1), label: "RIGHT"),
        Face(normal: SIMD3(0, 1, 0), u: SIMD3(-1, 0, 0), v: SIMD3(0, 0, -1), label: "BACK"),
        Face(normal: SIMD3(-1, 0, 0), u: SIMD3(0, -1, 0), v: SIMD3(0, 0, -1), label: "LEFT"),
        Face(normal: SIMD3(0, 0, 1), u: SIMD3(1, 0, 0), v: SIMD3(0, -1, 0), label: "TOP"),
        Face(normal: SIMD3(0, 0, -1), u: SIMD3(1, 0, 0), v: SIMD3(0, 1, 0), label: "BOTTOM"),
    ]

    /// Where a face's centre cell ends and its edge band begins (the cube spans -1…1).
    static let inner = 0.52

    /// One drawn cell: the part it picks, its outline on screen, and the face it lies on.
    struct Cell {
        let part: SIMD3<Int>
        let outline: [SIMD2<Double>]
        let face: Int
    }

    /// The camera's view of the world axes (see `ViewportModel.triad`): each axis as a screen
    /// direction (y down) and how much it points toward the viewer.
    typealias Axes = [(SIMD2<Double>, Double)]

    static func screen(_ p: SIMD3<Double>, axes: Axes, centre: SIMD2<Double>, radius: Double) -> SIMD2<Double> {
        centre + (axes[0].0 * p.x + axes[1].0 * p.y + axes[2].0 * p.z) * radius
    }

    static func towardViewer(_ n: SIMD3<Int>, axes: Axes) -> Double {
        Double(n.x) * axes[0].1 + Double(n.y) * axes[1].1 + Double(n.z) * axes[2].1
    }

    /// The cells of the faces turned toward the viewer (a convex cube: they never overlap).
    static func cells(axes: Axes, centre: SIMD2<Double>, radius: Double) -> [Cell] {
        guard axes.count == 3 else { return [] }
        let t = [-1, -inner, inner, 1]
        var out: [Cell] = []
        for (k, f) in faces.enumerated() where towardViewer(f.normal, axes: axes) > 1e-6 {
            let n = SIMD3<Double>(f.normal), u = SIMD3<Double>(f.u), v = SIMD3<Double>(f.v)
            for i in 0..<3 {
                for j in 0..<3 {
                    let corners = [(t[i], t[j]), (t[i + 1], t[j]), (t[i + 1], t[j + 1]), (t[i], t[j + 1])]
                    let outline = corners.map { screen(n + u * $0.0 + v * $0.1, axes: axes, centre: centre, radius: radius) }
                    let alongU: SIMD3<Int> = f.u &* (i - 1)
                    let alongV: SIMD3<Int> = f.v &* (j - 1)
                    let part: SIMD3<Int> = f.normal &+ alongU &+ alongV
                    out.append(Cell(part: part, outline: outline, face: k))
                }
            }
        }
        return out
    }

    /// The part under `p`, if any.
    static func part(at p: SIMD2<Double>, in cells: [Cell]) -> SIMD3<Int>? {
        cells.first { contains($0.outline, p) }?.part
    }

    static func contains(_ poly: [SIMD2<Double>], _ p: SIMD2<Double>) -> Bool {
        var inside = false
        var j = poly.count - 1
        for i in poly.indices {
            let a = poly[i], b = poly[j]
            if (a.y > p.y) != (b.y > p.y), p.x < (b.x - a.x) * (p.y - a.y) / (b.y - a.y) + a.x { inside.toggle() }
            j = i
        }
        return inside
    }

    /// The view a part stands for, as the camera's yaw and pitch (`Camera.looking`): looking at
    /// the centre from the part's direction. Straight down or up keeps Front at the bottom.
    static func angles(for part: SIMD3<Int>) -> (yaw: Double, pitch: Double) {
        let d = simd_normalize(SIMD3<Double>(part))
        let pitch = max(-.pi / 2 + 1e-6, min(.pi / 2 - 1e-6, asin(d.z)))
        let yaw = abs(d.x) + abs(d.y) < 1e-9 ? 0 : atan2(d.x, -d.y)
        return (yaw, pitch)
    }

    /// A part's name for people: "Front", "Top Front", "Top Front Right".
    static func name(of part: SIMD3<Int>) -> String {
        var words: [String] = []
        if part.z != 0 { words.append(part.z > 0 ? "Top" : "Bottom") }
        if part.y != 0 { words.append(part.y < 0 ? "Front" : "Back") }
        if part.x != 0 { words.append(part.x > 0 ? "Right" : "Left") }
        return words.joined(separator: " ")
    }
}
