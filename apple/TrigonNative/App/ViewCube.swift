import SwiftUI
import simd

/// The orientation cube at the viewport's top right, as Fusion's: it turns with the model; a tap
/// on a face, edge or corner flies to that view; dragging it turns the model; the pointer lights
/// the part a click would pick. Home (the isometric view, fitted) sits at its corner. Graphite
/// and silver, as the rest of the chrome.
struct ViewCube: View {
    /// The light appearance draws the cube in ink on a pale glass; the dark one in white.
    @Environment(\.colorScheme) private var scheme
    /// What the cube's shine, edges and names are drawn in.
    private var rim: Color { scheme == .dark ? .white : .black }

    /// The world axes as the camera sees them (`ViewportModel.triad`).
    let axes: CubeGeometry.Axes
    var pick: (SIMD3<Int>) -> Void
    var home: () -> Void
    var dragBegan: () -> Void
    var dragged: (CGSize) -> Void
    var dragEnded: () -> Void

    @State private var hovered: SIMD3<Int>?
    @State private var pressed: SIMD3<Int>?
    @State private var dragging = false

    private let side: CGFloat = 126
    private var radius: Double { 30 }
    private var centre: SIMD2<Double> { SIMD2(Double(side) / 2 + 2, Double(side) / 2 + 2) }

    var body: some View {
        let cells = CubeGeometry.cells(axes: axes, centre: centre, radius: radius)
        ZStack(alignment: .topLeading) {
            Canvas { ctx, _ in
                draw(cells, in: &ctx)
            }
            .frame(width: side, height: side)
            .contentShape(Rectangle())
            .gesture(
                DragGesture(minimumDistance: 0)
                    .onChanged { g in
                        let moved = hypot(g.translation.width, g.translation.height) > 4
                        if moved, !dragging { dragging = true; pressed = nil; dragBegan() }
                        if dragging { dragged(g.translation) } else { pressed = CubeGeometry.part(at: point(g.startLocation), in: cells) }
                    }
                    .onEnded { g in
                        if dragging {
                            dragging = false
                            dragEnded()
                        } else if let part = CubeGeometry.part(at: point(g.location), in: cells) {
                            pick(part)
                        }
                        pressed = nil
                    }
            )
            .onContinuousHover { phase in
                if case let .active(p) = phase { hovered = CubeGeometry.part(at: point(p), in: cells) } else { hovered = nil }
            }
            .accessibilityElement(children: .ignore)
            .accessibilityLabel("View cube")
            .accessibilityHint("Tap a face, edge or corner to look from there; drag to turn the model")
            .accessibilityActions {
                ForEach(["Front", "Top", "Right", "Back", "Left", "Bottom"], id: \.self) { name in
                    Button(name) { pick(Self.parts[name] ?? SIMD3(0, -1, 0)) }
                }
            }
            Button(action: home) {
                Image(systemName: "house")
                    .font(Theme.font(.body, weight: .semibold))
                    .foregroundStyle(Theme.text)
                    .frame(width: 40, height: 40)
                    .contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            .help("Home view")
            .accessibilityLabel("Home view")
        }
        .frame(width: side, height: side)
        .glassPane(Theme.Radius.pill)
        .help(hovered.map(CubeGeometry.name(of:)) ?? "")
    }

    private static let parts: [String: SIMD3<Int>] = [
        "Front": SIMD3(0, -1, 0), "Top": SIMD3(0, 0, 1), "Right": SIMD3(1, 0, 0),
        "Back": SIMD3(0, 1, 0), "Left": SIMD3(-1, 0, 0), "Bottom": SIMD3(0, 0, -1),
    ]

    private func point(_ p: CGPoint) -> SIMD2<Double> { SIMD2(Double(p.x), Double(p.y)) }

    /// The outline of all the drawn facets (their convex hull: the cube is convex).
    private func silhouette(_ cells: [CubeGeometry.Cell]) -> [SIMD2<Double>]? {
        let pts = cells.flatMap(\.outline).sorted { $0.x == $1.x ? $0.y < $1.y : $0.x < $1.x }
        guard pts.count > 2 else { return nil }
        func cross(_ o: SIMD2<Double>, _ a: SIMD2<Double>, _ b: SIMD2<Double>) -> Double { (a.x - o.x) * (b.y - o.y) - (a.y - o.y) * (b.x - o.x) }
        var lower: [SIMD2<Double>] = [], upper: [SIMD2<Double>] = []
        for p in pts {
            while lower.count >= 2, cross(lower[lower.count - 2], lower[lower.count - 1], p) <= 0 { lower.removeLast() }
            lower.append(p)
        }
        for p in pts.reversed() {
            while upper.count >= 2, cross(upper[upper.count - 2], upper[upper.count - 1], p) <= 0 { upper.removeLast() }
            upper.append(p)
        }
        return Array(lower.dropLast() + upper.dropLast())
    }

    private func path(_ pts: [SIMD2<Double>]) -> Path {
        Path { p in
            guard let first = pts.first else { return }
            p.move(to: CGPoint(x: first.x, y: first.y))
            for q in pts.dropFirst() { p.addLine(to: CGPoint(x: q.x, y: q.y)) }
            p.closeSubpath()
        }
    }

    private func draw(_ cells: [CubeGeometry.Cell], in ctx: inout GraphicsContext) {
        // A glass cube, as the chrome: smoked graphite faces lit a little by how they face the
        // light, bright rims on the chamfers (glass edges catch the light), white names, and the
        // part under the pointer glowing white. A facet seen almost edge-on (the far edges at the
        // outline) is only filled: outlining a sliver draws stray double lines.
        for cell in cells {
            let shade = CubeGeometry.light(cell.normal, axes: axes)
            let facing = CubeGeometry.towardViewer(cell.normal, axes: axes)
            let outline = path(cell.outline)
            let lit = cell.part == pressed || cell.part == hovered
            let isFace = cell.face != nil
            ctx.fill(outline, with: .color(Theme.graphite.opacity(0.92)))
            // Shine fades as a facet turns edge-on, so the far edges at the outline stay dark.
            let sheen = (isFace ? 0.07 + 0.20 * shade : 0.22 + 0.42 * shade) * min(1, max(0, facing) / 0.35)
            ctx.fill(outline, with: .color(rim.opacity(lit ? (cell.part == pressed ? 0.78 : 0.55) : sheen)))
            if facing > 0.22 {
                ctx.stroke(outline, with: .color(rim.opacity(isFace ? 0.22 : 0.38)), lineWidth: 0.7)
            }
            guard let k = cell.face else { continue }
            // The face's name, upright on it and sized to fit it.
            let face = CubeGeometry.faces[k]
            guard facing > 0.3 else { continue }
            let ink = lit ? (scheme == .dark ? Color(white: 0.08) : .white) : rim.opacity(0.9)
            let label = ctx.resolve(Text(face.label).font(Theme.font(.display, weight: .semibold)).foregroundColor(ink))
            let size = label.measure(in: CGSize(width: 400, height: 100))
            let width = 2 * (1 - CubeGeometry.chamfer) * 0.84
            let k2 = min(width / max(size.width, 1), 0.42 / max(size.height, 1))
            // Fixed to its face, turning with the cube as a printed label would (it never jumps).
            let (right, down) = (cell.su, cell.sv)
            var on = ctx
            on.concatenate(CGAffineTransform(a: right.x * k2, b: right.y * k2, c: down.x * k2, d: down.y * k2,
                                             tx: cell.origin.x, ty: cell.origin.y))
            on.opacity = min(1, (facing - 0.3) / 0.25)
            on.draw(label, at: .zero)
        }
        guard let hull = silhouette(cells) else { return }
        // A soft specular sweep across the upper left, clipped to the cube, and a fine rim.
        var shine = ctx
        shine.clip(to: path(hull))
        let r = radius * 1.8
        shine.fill(Path(ellipseIn: CGRect(x: centre.x - r * 1.05, y: centre.y - r * 1.15, width: r * 1.3, height: r * 1.0)),
                   with: .radialGradient(Gradient(colors: [rim.opacity(0.16), rim.opacity(0)]),
                                         center: CGPoint(x: centre.x - r * 0.45, y: centre.y - r * 0.7), startRadius: 0, endRadius: r * 0.75))
        ctx.stroke(path(hull), with: .color(rim.opacity(0.35)), lineWidth: 0.9)
    }
}
