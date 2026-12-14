import SwiftUI

/// What the Render workspace's panel on the right shows.
enum RenderPanel: String {
    case appearance, scene
}

/// Render quality: samples per pixel of the path tracer.
enum RenderQuality: Int, CaseIterable, Identifiable {
    case draft = 32, final = 128, best = 512
    var id: Int { rawValue }
    var label: String {
        switch self {
        case .draft: "Draft"
        case .final: "Final"
        case .best: "Best"
        }
    }
}

/// A material's swatch: a ball lit as the viewport lights the model, so metals, gloss and
/// glass read at a glance.
struct MaterialSwatch: View {
    let material: LookMaterial
    var selected = false
    var size: CGFloat = 46

    var body: some View {
        // Linear material colour → display.
        let c = SIMD3(pow(max(material.color.x, 0), 1 / 2.2), pow(max(material.color.y, 0), 1 / 2.2), pow(max(material.color.z, 0), 1 / 2.2))
        let base = Color(red: c.x, green: c.y, blue: c.z)
        let shine = material.metallic > 0.5 ? 0.85 : 0.45 * (1 - material.roughness)
        ZStack {
            Circle().fill(base)
            Circle().fill(RadialGradient(colors: [.white.opacity(shine), .clear], center: UnitPoint(x: 0.32, y: 0.28),
                                         startRadius: 0, endRadius: size * 0.55))
            Circle().fill(LinearGradient(colors: [.clear, .black.opacity(material.metallic > 0.5 ? 0.45 : 0.3)],
                                         startPoint: .top, endPoint: .bottom))
            if material.transmission > 0.5 {
                Circle().stroke(.white.opacity(0.6), lineWidth: 1)
                Circle().fill(.white.opacity(0.08))
            }
        }
        .frame(width: size, height: size)
        .overlay(Circle().stroke(selected ? Theme.text : Theme.border, lineWidth: selected ? 2.5 : 1).padding(-3))
    }
}

/// The Appearance panel: Trigon's material library; a tap puts the material on the selected body.
struct AppearancePanel: View {
    let looks: Looks
    let body_: String?
    /// The tapped face of the body, when a face was tapped.
    var face: Int? = nil
    /// A material's id, and whether it goes on the face alone.
    var assign: (String, Bool) -> Void
    /// Back to the design's own colour: the face alone, or the body.
    var clear: (Bool) -> Void
    var close: () -> Void
    @State private var faceOnly = true

    /// Whether a change goes on the tapped face rather than the whole body.
    private var onFace: Bool { face != nil && faceOnly }

    private var current: String? {
        guard let b = body_ else { return nil }
        if onFace, let f = face { return looks.faceMaterials[b]?[f] }
        return looks.assignments[b]
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            PanelHeader(icon: "tg_appearance", title: "Appearance", close: close)
            Text(body_.map { "On \($0)" } ?? "Tap a body or a face, then a material.")
                .font(.system(size: 11)).foregroundStyle(Theme.dim)
            if face != nil {
                Picker("Apply to", selection: $faceOnly) { Text("This face").tag(true); Text("Whole body").tag(false) }
                    .labelsHidden().pickerStyle(.segmented)
            }
            LazyVGrid(columns: Array(repeating: GridItem(.flexible(), spacing: 8), count: 4), spacing: 10) {
                ForEach(looks.materials) { m in
                    Button { assign(m.id, onFace) } label: {
                        VStack(spacing: 4) {
                            MaterialSwatch(material: m, selected: current == m.id)
                            Text(m.name).font(.system(size: 11)).lineLimit(2).minimumScaleFactor(0.8).multilineTextAlignment(.center)
                                .foregroundStyle(Theme.dim).frame(height: 24, alignment: .top)
                        }
                        .contentShape(Rectangle())
                    }
                    .buttonStyle(.plain)
                    .disabled(body_ == nil)
                    .accessibilityLabel(m.name)
                }
            }
            if current != nil {
                Button(onFace ? "Use the body's material on this face" : "Use the design's own colour") { clear(onFace) }
                    .font(.system(size: 11)).buttonStyle(.plain).foregroundStyle(Theme.dim)
            }
        }
        .padding(14)
        .frame(width: Theme.panelWidth)
        .foregroundStyle(Theme.text)
        .glassPane()
    }
}

/// The Scene panel: lighting, exposure, background and render quality.
struct ScenePanel: View {
    let looks: Looks
    @Binding var quality: RenderQuality
    var set: ([String: Any]) -> Void
    /// The scene shown while a slider is dragged (the viewport's studio follows the finger;
    /// the change is kept, one undo step, when the drag ends).
    var live: (LookScene) -> Void = { _ in }
    var close: () -> Void
    @State private var intensity = 1.0
    @State private var rotation = 0.0
    @State private var exposure = 0.0

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            PanelHeader(icon: "tg_environment_map", title: "Scene", close: close)
            row("Lighting") {
                ChoiceMenu(title: "Lighting", selection: Binding(get: { looks.scene.preset }, set: { set(["preset": $0]) }),
                           options: looks.presets.map { ($0, $0.capitalized) })
            }
            slider("Intensity", value: $intensity, range: 0.2...3, key: "intensity", format: "%.1f×")
            slider("Turn", value: $rotation, range: 0...360, key: "rotation_deg", format: "%.0f°")
            slider("Exposure", value: $exposure, range: -3...3, key: "exposure_ev", format: "%+.1f EV")
            row("Background") {
                Picker("Background", selection: Binding(get: { looks.scene.background }, set: { kind in
                    set(["background": LookScene.backgroundJSON(kind, looks.scene.backgroundColor)])
                })) {
                    Text("Studio").tag("environment")
                    Text("Colour").tag("color")
                    Text("Clear").tag("transparent")
                }
                .labelsHidden().pickerStyle(.segmented)
            }
            if looks.scene.background == "color" {
                row("Colour") {
                    ColorPicker("Background colour", selection: Binding(get: { Self.display(looks.scene.backgroundColor) }, set: { c in
                        set(["background": LookScene.backgroundJSON("color", Self.linear(c))])
                    }), supportsOpacity: false)
                    .labelsHidden()
                }
            }
            row("Quality") {
                Picker("Quality", selection: $quality) {
                    ForEach(RenderQuality.allCases) { Text($0.label).tag($0) }
                }
                .labelsHidden().pickerStyle(.segmented)
            }
        }
        .padding(14)
        .frame(width: Theme.panelWidth)
        .foregroundStyle(Theme.text)
        .glassPane()
        .onAppear { sync() }
        .onChange(of: looks.scene) { sync() }
    }

    /// A linear colour as the colour well shows it (sRGB), and back.
    private static func display(_ c: SIMD3<Double>) -> Color {
        Color(.sRGB, red: pow(c.x, 1 / 2.2), green: pow(c.y, 1 / 2.2), blue: pow(c.z, 1 / 2.2))
    }

    private static func linear(_ color: Color) -> SIMD3<Double> {
        let r = color.resolve(in: EnvironmentValues())
        return SIMD3(pow(Double(r.red), 2.2), pow(Double(r.green), 2.2), pow(Double(r.blue), 2.2))
    }

    private func sync() {
        intensity = looks.scene.intensity
        rotation = looks.scene.rotation
        exposure = looks.scene.exposure
    }

    private func row<C: View>(_ label: String, @ViewBuilder _ content: () -> C) -> some View {
        HStack(spacing: 10) {
            Text(label).font(.system(size: 12)).foregroundStyle(Theme.dim).frame(width: 76, alignment: .leading)
            content().frame(maxWidth: .infinity, alignment: .leading)
        }
    }

    /// A slider that changes the scene once, when the drag ends (one undo step per change).
    private func slider(_ label: String, value: Binding<Double>, range: ClosedRange<Double>, key: String, format: String) -> some View {
        row(label) {
            HStack(spacing: 8) {
                Slider(value: value, in: range) { editing in if !editing { set([key: value.wrappedValue]) } }
                    .tint(Theme.accent)
                    .onChange(of: value.wrappedValue) { _, v in live(looks.scene.with(key, v)) }
                Text(String(format: format, value.wrappedValue)).font(.system(size: 11).monospacedDigit())
                    .foregroundStyle(Theme.dim).frame(width: 56, alignment: .trailing)
            }
        }
    }
}

/// A panel's title row: its icon and name, and a close button.
struct PanelHeader: View {
    let icon: String
    let title: String
    var close: () -> Void
    var body: some View {
        HStack(spacing: 8) {
            SCIcon(name: icon, size: 20)
            Text(title).font(.system(size: 15, weight: .semibold))
            Spacer()
            // A fingertip's target, the glyph small.
            Button(action: close) {
                Image(systemName: "xmark").font(.system(size: 12, weight: .semibold)).foregroundStyle(Theme.dim)
                    .frame(width: 36, height: 36).contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            .accessibilityLabel("Close")
        }
    }
}
