import simd

/// The orientation cube's geometry, apart from drawing: a cube with chamfered edges and corners,
/// as Fusion's. Its 26 facets (6 square faces, 12 edge strips, 8 corner triangles) are each a
/// view to fly to; this gives the ones the camera sees, which one a point is on, and the view
/// each stands for. A facet is named by its direction from the centre, each component -1, 0 or
/// 1: (0, -1, 0) is Front, (0, -1, 1) the edge between Front and Top, (1, -1, 1) a corner.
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

    /// How much of each half-side the drawn chamfers take (the cube spans -1…1): wide enough to
    /// see and hit with a fingertip, narrow enough that the faces read as faces.
    static let chamfer = 0.24
    /// How far in from a face's border a tap still picks the edge or corner there, beyond the
    /// drawn chamfer: together about 20 points across at the cube's size.
    static let reach = 0.16

    /// One facet: the view it picks, its outline on screen, and its outward normal; `face` is
    /// the index into `faces` for a square face, else nil.
    struct Cell {
        let part: SIMD3<Int>
        let outline: [SIMD2<Double>]
        let normal: SIMD3<Double>
        let face: Int?
        /// A face's centre on screen and where its unit u and v directions go (for finding where
        /// on the face a tap is); zero for chamfers.
        var origin = SIMD2<Double>.zero
        var su = SIMD2<Double>.zero
        var sv = SIMD2<Double>.zero
    }

    /// The camera's view of the world axes (see `ViewportModel.triad`): each axis as a screen
    /// direction (y down) and how much it points toward the viewer.
    typealias Axes = [(SIMD2<Double>, Double)]

    static func screen(_ p: SIMD3<Double>, axes: Axes, centre: SIMD2<Double>, radius: Double) -> SIMD2<Double> {
        centre + (axes[0].0 * p.x + axes[1].0 * p.y + axes[2].0 * p.z) * radius
    }

    static func towardViewer(_ n: SIMD3<Double>, axes: Axes) -> Double {
        n.x * axes[0].1 + n.y * axes[1].1 + n.z * axes[2].1
    }

    static func towardViewer(_ n: SIMD3<Int>, axes: Axes) -> Double { towardViewer(SIMD3<Double>(n), axes: axes) }

    /// All 26 facets in model space (the chamfered cube closes: neighbours share their corners).
    static let facets: [(part: SIMD3<Int>, corners: [SIMD3<Double>], face: Int?)] = {
        let k = 1 - chamfer
        var out: [(part: SIMD3<Int>, corners: [SIMD3<Double>], face: Int?)] = []
        for (i, f) in faces.enumerated() {
            let n = SIMD3<Double>(f.normal), u = SIMD3<Double>(f.u), v = SIMD3<Double>(f.v)
            let square = [n - u * k - v * k, n + u * k - v * k, n + u * k + v * k, n - u * k + v * k]
            out.append((part: f.normal, corners: square, face: i))
        }
        // Edges: one per pair of faces at right angles, a strip from one face's border to the other's.
        let unit = [SIMD3<Int>(1, 0, 0), SIMD3<Int>(0, 1, 0), SIMD3<Int>(0, 0, 1)]
        for a in 0..<3 {
            for b in (a + 1)..<3 {
                let w = SIMD3<Double>(unit[3 - a - b])
                for sa in [-1, 1] {
                    for sb in [-1, 1] {
                        let pa: SIMD3<Int> = unit[a] &* sa
                        let pb: SIMD3<Int> = unit[b] &* sb
                        let n1 = SIMD3<Double>(pa), n2 = SIMD3<Double>(pb)
                        let strip = [n1 + n2 * k + w * k, n2 + n1 * k + w * k, n2 + n1 * k - w * k, n1 + n2 * k - w * k]
                        out.append((part: pa &+ pb, corners: strip, face: nil))
                    }
                }
            }
        }
        // Corners: a triangle touching the three faces that meet there.
        for sx in [-1.0, 1] {
            for sy in [-1.0, 1] {
                for sz in [-1.0, 1] {
                    let part = SIMD3<Int>(Int(sx), Int(sy), Int(sz))
                    let tri = [SIMD3(sx, sy * k, sz * k), SIMD3(sx * k, sy, sz * k), SIMD3(sx * k, sy * k, sz)]
                    out.append((part: part, corners: tri, face: nil))
                }
            }
        }
        return out
    }()

    /// The facets turned toward the viewer, on screen (a convex solid: they never overlap).
    static func cells(axes: Axes, centre: SIMD2<Double>, radius: Double) -> [Cell] {
        guard axes.count == 3 else { return [] }
        return facets.compactMap { f in
            let n = simd_normalize(SIMD3<Double>(f.part))
            guard towardViewer(n, axes: axes) > 1e-6 else { return nil }
            let outline = f.corners.map { screen($0, axes: axes, centre: centre, radius: radius) }
            var cell = Cell(part: f.part, outline: outline, normal: n, face: f.face)
            if let k = f.face {
                let face = faces[k]
                let c = SIMD3<Double>(face.normal)
                cell.origin = screen(c, axes: axes, centre: centre, radius: radius)
                cell.su = screen(c + SIMD3<Double>(face.u), axes: axes, centre: centre, radius: radius) - cell.origin
                cell.sv = screen(c + SIMD3<Double>(face.v), axes: axes, centre: centre, radius: radius) - cell.origin
            }
            return cell
        }
    }

    /// The facet under `p`, if any; on a face, within `reach` of its border, the edge or corner
    /// there.
    static func part(at p: SIMD2<Double>, in cells: [Cell]) -> SIMD3<Int>? {
        guard let cell = cells.first(where: { contains($0.outline, p) }) else { return nil }
        guard let k = cell.face else { return cell.part }
        // Where on the face: solve p - origin = x su + y sv.
        let d = p - cell.origin
        let det = cell.su.x * cell.sv.y - cell.su.y * cell.sv.x
        guard abs(det) > 1e-9 else { return cell.part }
        let x = (d.x * cell.sv.y - d.y * cell.sv.x) / det
        let y = (cell.su.x * d.y - cell.su.y * d.x) / det
        let edge = 1 - chamfer - reach
        let ix = x > edge ? 1 : x < -edge ? -1 : 0
        let iy = y > edge ? 1 : y < -edge ? -1 : 0
        let f = faces[k]
        let alongU: SIMD3<Int> = f.u &* ix
        let alongV: SIMD3<Int> = f.v &* iy
        return f.normal &+ alongU &+ alongV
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

    /// How bright a facet with outward `normal` looks: a key light from the upper left in front,
    /// over a soft fill, so the cube reads as a solid.
    static func light(_ normal: SIMD3<Double>, axes: Axes) -> Double {
        // The normal in view space: x right, y up, z toward the viewer.
        let s = axes[0].0 * normal.x + axes[1].0 * normal.y + axes[2].0 * normal.z
        let view = simd_normalize(SIMD3(s.x, -s.y, towardViewer(normal, axes: axes)))
        let key = simd_normalize(SIMD3<Double>(-0.45, 0.65, 0.62))
        return 0.30 + 0.62 * max(0, simd_dot(view, key)) + 0.08 * view.z
    }

    /// The view a facet stands for, as the camera's yaw and pitch (`Camera.looking`): looking at
    /// the centre from the facet's direction. Straight down or up keeps Front at the bottom.
    static func angles(for part: SIMD3<Int>) -> (yaw: Double, pitch: Double) {
        let d = simd_normalize(SIMD3<Double>(part))
        let pitch = max(-.pi / 2 + 1e-6, min(.pi / 2 - 1e-6, asin(d.z)))
        let yaw = abs(d.x) + abs(d.y) < 1e-9 ? 0 : atan2(d.x, -d.y)
        return (yaw, pitch)
    }

    /// A facet's name for people: "Front", "Top Front", "Top Front Right".
    static func name(of part: SIMD3<Int>) -> String {
        var words: [String] = []
        if part.z != 0 { words.append(part.z > 0 ? "Top" : "Bottom") }
        if part.y != 0 { words.append(part.y < 0 ? "Front" : "Back") }
        if part.x != 0 { words.append(part.x > 0 ? "Right" : "Left") }
        return words.joined(separator: " ")
    }
}
