import SwiftUI
import simd

/// The orientation cube at the viewport's top right, as Fusion's: it turns with the model; a tap
/// on a face, edge or corner flies to that view; dragging it turns the model; the pointer lights
/// the part a click would pick. Home (the isometric view, fitted) sits at its corner. Graphite
/// and silver, as the rest of the chrome.
struct ViewCube: View {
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

    private let side: CGFloat = 112
    private var radius: Double { 25 }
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
                    .font(.system(size: 12, weight: .semibold))
                    .foregroundStyle(Theme.text)
                    .frame(width: 30, height: 30)
                    .contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            .help("Home view")
            .accessibilityLabel("Home view")
        }
        .frame(width: side, height: side)
        .glassPane(18)
        .help(hovered.map(CubeGeometry.name(of:)) ?? "")
    }

    private static let parts: [String: SIMD3<Int>] = [
        "Front": SIMD3(0, -1, 0), "Top": SIMD3(0, 0, 1), "Right": SIMD3(1, 0, 0),
        "Back": SIMD3(0, 1, 0), "Left": SIMD3(-1, 0, 0), "Bottom": SIMD3(0, 0, -1),
    ]

    private func point(_ p: CGPoint) -> SIMD2<Double> { SIMD2(Double(p.x), Double(p.y)) }

    private func path(_ pts: [SIMD2<Double>]) -> Path {
        Path { p in
            guard let first = pts.first else { return }
            p.move(to: CGPoint(x: first.x, y: first.y))
            for q in pts.dropFirst() { p.addLine(to: CGPoint(x: q.x, y: q.y)) }
            p.closeSubpath()
        }
    }

    private func draw(_ cells: [CubeGeometry.Cell], in ctx: inout GraphicsContext) {
        // Faces lit by how squarely they face the viewer, like the model under its key light.
        for (k, face) in CubeGeometry.faces.enumerated() {
            let facing = CubeGeometry.towardViewer(face.normal, axes: axes)
            guard facing > 1e-6 else { continue }
            let n = SIMD3<Double>(face.normal), u = SIMD3<Double>(face.u), v = SIMD3<Double>(face.v)
            let outline = [(-1.0, -1.0), (1, -1), (1, 1), (-1, 1)].map {
                CubeGeometry.screen(n + u * $0.0 + v * $0.1, axes: axes, centre: centre, radius: radius)
            }
            let shade = 0.30 + 0.32 * facing
            ctx.fill(path(outline), with: .color(Color(white: shade)))
            for cell in cells where cell.face == k && (cell.part == hovered || cell.part == pressed) {
                ctx.fill(path(cell.outline), with: .color(.white.opacity(cell.part == pressed ? 0.85 : 0.55)))
            }
            ctx.stroke(path(outline), with: .color(Color(white: 0.08)), lineWidth: 1.4)
            // The label, laid on the face (its right along u, its down along v).
            if facing > 0.25 {
                let o = CubeGeometry.screen(n, axes: axes, centre: centre, radius: radius)
                let su = CubeGeometry.screen(n + u, axes: axes, centre: centre, radius: radius) - o
                let sv = CubeGeometry.screen(n + v, axes: axes, centre: centre, radius: radius) - o
                var label = ctx
                let scale = 1.0 / 21
                label.concatenate(CGAffineTransform(a: su.x * scale, b: su.y * scale, c: sv.x * scale, d: sv.y * scale, tx: o.x, ty: o.y))
                label.opacity = min(1, (facing - 0.25) / 0.3)
                label.draw(Text(face.label).font(.system(size: 11, weight: .bold)).foregroundColor(Color(white: 0.08)), at: .zero)
            }
        }
        // The world axes along the cube's edges from its front-left-bottom corner.
        let origin = SIMD3<Double>(-1, -1, -1)
        let o = CubeGeometry.screen(origin, axes: axes, centre: centre, radius: radius)
        for (i, name) in ["X", "Y", "Z"].enumerated() {
            var d = SIMD3<Double>(0, 0, 0)
            d[i] = 2.5
            let tip = CubeGeometry.screen(origin + d, axes: axes, centre: centre, radius: radius)
            var line = Path()
            line.move(to: CGPoint(x: o.x, y: o.y))
            line.addLine(to: CGPoint(x: tip.x, y: tip.y))
            ctx.stroke(line, with: .color(Color(white: axes[i].1 >= 0 ? 0.92 : 0.6)), lineWidth: 1.6)
            ctx.draw(Text(name).font(.system(size: 9, weight: .bold)).foregroundColor(Color(white: 0.92)), at: CGPoint(x: tip.x, y: tip.y))
        }
    }
}
