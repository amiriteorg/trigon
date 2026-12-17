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

/// Renders and caches studio path-traced swatches lazily by visible category, backed by an
/// on-disk PNG cache so repeat launches and tab switches appear immediately.
@MainActor
final class SwatchStore: ObservableObject {
    static let shared = SwatchStore()

    @Published private(set) var images: [String: CGImage] = [:]
    private var queue: [String] = []
    private var worker: Task<Void, Never>?

    func prioritize(_ materials: [LookMaterial]) {
        let missing = materials.map(\.id).filter { images[$0] == nil }
        guard !missing.isEmpty else { return }
        let front = Set(missing)
        queue = missing + queue.filter { !front.contains($0) }
        guard worker == nil else { return }
        worker = Task { [weak self] in
            await self?.drain()
        }
    }

    private func drain() async {
        defer { worker = nil }
        while !queue.isEmpty {
            let id = queue.removeFirst()
            if images[id] != nil { continue }
            let rendered: CGImage? = await Task.detached(priority: .userInitiated) {
                if let cached = SwatchImageCache.load(id: id) {
                    return cached
                }
                guard let img = Engine.renderSwatch(id: id) else { return nil }
                SwatchImageCache.save(id: id, image: img)
                return img
            }.value
            if let rendered {
                images[id] = rendered
            }
        }
    }
}

/// A material's swatch: a 30 mm sphere path-traced in Trigon's studio (with a quick gradient
/// placeholder while the first studio render completes), so metals, glass, lights and procedural
/// wood, stone, fabric and leather read at a glance.
struct MaterialSwatch: View {
    let material: LookMaterial
    var selected = false
    var size: CGFloat = 46
    @ObservedObject private var swatches = SwatchStore.shared

    var body: some View {
        // Linear material colour → display (for the emissive aura and initial fallback).
        let glow = material.emission.max() > 0
        let shown = glow ? material.emission / material.emission.max() : material.color
        let c = SIMD3(pow(max(shown.x, 0), 1 / 2.2), pow(max(shown.y, 0), 1 / 2.2), pow(max(shown.z, 0), 1 / 2.2))
        let base = Color(red: c.x, green: c.y, blue: c.z)
        let shine = material.metallic > 0.5 ? 0.85 : 0.45 * (1 - material.roughness)
        ZStack {
            if let img = swatches.images[material.id] {
                Image(decorative: img, scale: 2)
                    .resizable()
                    .interpolation(.high)
                    .frame(width: size, height: size)
            } else {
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
        }
        .frame(width: size, height: size)
        .shadow(color: glow ? base.opacity(0.8) : .clear, radius: glow ? size * 0.2 : 0)
        .overlay(Circle().stroke(selected ? Theme.text : Theme.border, lineWidth: selected ? 2.5 : 1).padding(-Theme.Space.xxs))
    }
}

/// The Appearance panel: Trigon's material library by category. A tap puts a material on the
/// selected body or face; a swatch can also be dragged onto the model; the colour well puts the
/// current material on in any colour.
struct AppearancePanel: View {
    let looks: Looks
    let body_: String?
    /// The tapped face of the body, when a face was tapped.
    var face: Int? = nil
    /// A material's id, whether it goes on the face alone, and a colour of its own (nil: the
    /// material's).
    var assign: (String, Bool, SIMD3<Double>?) -> Void
    /// Back to the design's own colour: the face alone, or the body.
    var clear: (Bool) -> Void
    var close: () -> Void
    @State private var faceOnly = true
    @State private var category = "plastic"

    /// Whether a change goes on the tapped face rather than the whole body.
    private var onFace: Bool { face != nil && faceOnly }

    private var current: String? {
        guard let b = body_ else { return nil }
        if onFace, let f = face { return looks.faceMaterials[b]?[f] }
        return looks.assignments[b]
    }

    /// The library material the current one is (a coloured one's id starts with it).
    private var currentLibrary: LookMaterial? {
        guard let c = current else { return nil }
        return looks.materials.filter { c == $0.id || c.hasPrefix($0.id + "-") }.max { $0.id.count < $1.id.count }
    }

    var body: some View {
        VStack(alignment: .leading, spacing: Theme.Space.lg) {
            PanelHeader(icon: "tg_appearance", title: "Appearance", close: close)
            Text(body_.map { "On \($0)" } ?? "Tap a body or a face, then a material, or drag a material onto the model.")
                .font(Theme.font(.caption)).foregroundStyle(Theme.dim)
            if face != nil {
                Picker("Apply to", selection: $faceOnly) { Text("This face").tag(true); Text("Whole body").tag(false) }
                    .labelsHidden().pickerStyle(.segmented)
            }
            ScrollView(.horizontal, showsIndicators: false) {
                HStack(spacing: Theme.Space.sm) {
                    ForEach(looks.categories, id: \.self) { c in
                        Button { withAnimation(Theme.spring) { category = c } } label: {
                            Text(LookMaterial.categoryName(c)).font(Theme.font(.body, weight: category == c ? .semibold : .regular))
                                .padding(.horizontal, Theme.Space.xl).frame(height: 32)
                                .background(category == c ? Theme.field : .clear, in: Capsule())
                                .overlay(Capsule().stroke(Theme.border, lineWidth: category == c ? 0 : 1))
                                .contentShape(Capsule())
                        }
                        .buttonStyle(.plain)
                        .accessibilityAddTraits(category == c ? .isSelected : [])
                    }
                }
            }
            ScrollView {
                LazyVGrid(columns: Array(repeating: GridItem(.flexible(), spacing: Theme.Space.md), count: 4), spacing: Theme.Space.lg) {
                    ForEach(looks.materials(in: category)) { m in
                        Button { assign(m.id, onFace, nil) } label: {
                            VStack(spacing: Theme.Space.xs) {
                                MaterialSwatch(material: m, selected: currentLibrary?.id == m.id)
                                Text(m.name).font(Theme.font(.caption)).lineLimit(2).minimumScaleFactor(0.8).multilineTextAlignment(.center)
                                    .foregroundStyle(Theme.dim).frame(height: 28, alignment: .top)
                            }
                            .contentShape(Rectangle())
                        }
                        .buttonStyle(.plain)
                        // Not disabled with nothing selected: it can still be dragged onto the
                        // model (a tap then does nothing).
                        // Dragged onto the model, it goes on the body it is dropped on.
                        .draggable(LookMaterial.dragPayload(m.id)) { MaterialSwatch(material: m, size: 56) }
                        .accessibilityLabel(m.name)
                        .accessibilityHint("Puts it on the selected body, or drag it onto the model")
                    }
                }
            }
            .frame(maxHeight: 330)
            if let m = currentLibrary, body_ != nil {
                HStack(spacing: Theme.Space.lg) {
                    Text("Colour").font(Theme.font(.body)).foregroundStyle(Theme.dim)
                    ColorPicker("Colour of \(m.name)", selection: Binding(get: { Self.display(m.color) }, set: { c in
                        assign(m.id, onFace, Self.linear(c))
                    }), supportsOpacity: false)
                    .labelsHidden()
                    Spacer()
                }
            }
            if current != nil {
                Button(onFace ? "Use the body's material on this face" : "Use the design's own colour") { clear(onFace) }
                    .font(Theme.font(.caption)).buttonStyle(.plain).foregroundStyle(Theme.dim)
            }
        }
        .padding(Theme.Space.panel)
        .frame(width: Theme.panelWidth)
        .foregroundStyle(Theme.text)
        .glassPane()
        .onAppear {
            if let c = currentLibrary?.category { category = c } else if let first = looks.categories.first { category = first }
            SwatchStore.shared.prioritize(looks.materials(in: category))
        }
        .onChange(of: category) { _, next in
            SwatchStore.shared.prioritize(looks.materials(in: next))
        }
    }

    /// A linear colour as the colour well shows it (sRGB), and back.
    static func display(_ c: SIMD3<Double>) -> Color {
        Color(.sRGB, red: pow(max(c.x, 0), 1 / 2.2), green: pow(max(c.y, 0), 1 / 2.2), blue: pow(max(c.z, 0), 1 / 2.2))
    }

    static func linear(_ color: Color) -> SIMD3<Double> {
        let r = color.resolve(in: EnvironmentValues())
        return SIMD3(pow(Double(max(r.red, 0)), 2.2), pow(Double(max(r.green, 0)), 2.2), pow(Double(max(r.blue, 0)), 2.2))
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
    /// The viewport's view, to keep as the render camera, and a way to go back to it.
    var view: () -> RenderCamera? = { nil }
    var goTo: (RenderCamera) -> Void = { _ in }
    /// Opens Files to pick a custom `.hdr` or `.exr` environment.
    var pickHDR: () -> Void = {}
    var close: () -> Void
    @State private var intensity = 1.0
    @State private var rotation = 0.0
    @State private var exposure = 0.0
    @State private var focal = 50.0
    @State private var fStop = 2.8
    @State private var focus = 0.0

    var body: some View {
        VStack(alignment: .leading, spacing: Theme.Space.xl) {
            PanelHeader(icon: "tg_environment_map", title: "Scene", close: close)
            row("Lighting") {
                HStack(spacing: Theme.Space.sm) {
                    lightingMenu
                    pill("HDR…") { pickHDR() }
                        .accessibilityLabel("Choose HDR from Files")
                }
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
            row("Shadow") {
                // The row says what it is; the switch alone, at the left like the colour well.
                Toggle("", isOn: Binding(get: { looks.scene.groundShadow }, set: { set(["ground_shadow": $0]) }))
                    .labelsHidden().fixedSize().tint(Theme.accent)
                    .accessibilityLabel("Ground shadow")
                Spacer(minLength: 0)
            }
            row("Quality") {
                Picker("Quality", selection: $quality) {
                    ForEach(RenderQuality.allCases) { Text($0.label).tag($0) }
                }
                .labelsHidden().pickerStyle(.segmented)
            }
            Rectangle().fill(Theme.border).frame(height: 1)
            camera
        }
        .padding(Theme.Space.panel)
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
        if let c = looks.scene.camera, c.fov > 0 { focal = min(max(RenderCamera.focalLength(fov: c.fov), 14), 200) }
        fStop = min(max(looks.scene.fStop ?? 2.8, 1.4), 22)
        focus = looks.scene.focus
    }

    /// The render camera: a view kept with the scene (or the view as it is), its lens, and
    /// what is in focus.
    @ViewBuilder private var camera: some View {
        row("Camera") {
            HStack(spacing: Theme.Space.sm) {
                if let saved = looks.scene.camera {
                    pill("Go To") { goTo(saved) }
                    pill("Update") { keepView(fov: saved.fov) }
                    pill("Clear") { set(["camera": NSNull()]) }
                } else {
                    pill("Keep This View") { keepView(fov: nil) }
                }
            }
        }
        if let saved = looks.scene.camera {
            valueSlider("Lens", value: $focal, range: 14...200, text: { String(format: "%.0f mm", $0) }) { f in
                var c = saved
                c.fov = RenderCamera.fov(focalLength: f)
                set(["camera": c.json])
            }
        } else {
            Text("Renders the view as it is. Keep a view to render from it every time, with its own lens.")
                .font(Theme.font(.caption)).foregroundStyle(Theme.dim).fixedSize(horizontal: false, vertical: true)
        }
        row("Focus") {
            Toggle("", isOn: Binding(get: { looks.scene.fStop != nil }, set: { on in
                set(["depth_of_field": on ? ["f_stop": fStop, "focus_mm": focus] as [String: Any] : NSNull()])
            }))
            .labelsHidden().fixedSize().tint(Theme.accent)
            .accessibilityLabel("Depth of field")
            Text(looks.scene.fStop == nil ? "Everything sharp" : "Depth of field").font(Theme.font(.caption)).foregroundStyle(Theme.dim)
            Spacer(minLength: 0)
        }
        if looks.scene.fStop != nil {
            valueSlider("Aperture", value: $fStop, range: 1.4...22, text: { String(format: "f/%.1f", $0) }) { v in
                set(["depth_of_field": ["f_stop": v, "focus_mm": focus]])
            }
            // As far as three times the camera's distance; the far end of the slider's first
            // step is the target itself.
            let far = max(10, looks.scene.focus, (looks.scene.camera?.distance ?? view()?.distance ?? 500) * 3)
            valueSlider("Distance", value: $focus, range: 0...far, text: { $0 < 0.5 ? "Target" : LengthUnit.shown.format($0) }) { v in
                set(["depth_of_field": ["f_stop": fStop, "focus_mm": v < 0.5 ? 0 : v]])
            }
        }
    }

    /// Lighting dropdown: shows the active preset or custom HDR name (truncated cleanly for long
    /// filenames), with built-in presets plus a shortcut to pick an HDR from Files.
    private var lightingMenu: some View {
        let currentLabel = looks.scene.customEnvironment?.name ?? looks.scene.preset.capitalized
        return Menu {
            if let custom = looks.scene.customEnvironment {
                Button { } label: { Label(custom.name, systemImage: "checkmark") }
                Divider()
            }
            ForEach(looks.presets, id: \.self) { p in
                Button { set(["preset": p]) } label: {
                    if looks.scene.customEnvironment == nil && looks.scene.preset == p {
                        Label(p.capitalized, systemImage: "checkmark")
                    } else {
                        Text(p.capitalized)
                    }
                }
            }
            Divider()
            Button { pickHDR() } label: { Label("Choose HDR from Files…", systemImage: "folder") }
        } label: {
            HStack(spacing: Theme.Space.sm) {
                Text(currentLabel).font(Theme.font(.title)).lineLimit(1).truncationMode(.tail)
                Image(systemName: "chevron.up.chevron.down").font(Theme.font(.footnote, weight: .semibold)).foregroundStyle(Theme.dim)
            }
            .foregroundStyle(Theme.text)
            .padding(.horizontal, Theme.Space.lg)
            .frame(minHeight: 32)
            .background(Theme.field, in: RoundedRectangle(cornerRadius: Theme.controlRadius))
            .contentShape(Rectangle())
        }
        .menuStyle(.button)
        .buttonStyle(.plain)
        .accessibilityLabel("Lighting")
        .accessibilityValue(currentLabel)
    }

    /// Keeps the viewport's view as the render camera, with `fov` when the lens is kept.
    private func keepView(fov: Double?) {
        guard var v = view() else { return }
        if let fov { v.fov = fov }
        set(["camera": v.json])
    }

    private func pill(_ title: String, action: @escaping () -> Void) -> some View {
        Button(action: action) {
            Text(title).font(Theme.font(.body, weight: .medium))
                .padding(.horizontal, Theme.Space.lg).padding(.vertical, Theme.Space.sm)
                .background(Theme.field, in: Capsule())
        }
        .buttonStyle(.plain)
    }

    /// A slider that commits once, when the drag ends, showing its value as `text` gives it.
    private func valueSlider(_ label: String, value: Binding<Double>, range: ClosedRange<Double>, text: @escaping (Double) -> String,
                             commit: @escaping (Double) -> Void) -> some View {
        row(label) {
            HStack(spacing: Theme.Space.md) {
                Slider(value: value, in: range) { editing in if !editing { commit(value.wrappedValue) } }
                    .tint(Theme.accent)
                Text(text(value.wrappedValue)).font(Theme.font(.caption, monospacedDigits: true))
                    .foregroundStyle(Theme.dim).frame(width: 56, alignment: .trailing)
            }
        }
    }

    private func row<C: View>(_ label: String, @ViewBuilder _ content: () -> C) -> some View {
        HStack(spacing: Theme.Space.lg) {
            Text(label).font(Theme.font(.body)).foregroundStyle(Theme.dim).frame(width: 76, alignment: .leading)
            content().frame(maxWidth: .infinity, alignment: .leading)
        }
    }

    /// A slider that changes the scene once, when the drag ends (one undo step per change).
    private func slider(_ label: String, value: Binding<Double>, range: ClosedRange<Double>, key: String, format: String) -> some View {
        row(label) {
            HStack(spacing: Theme.Space.md) {
                Slider(value: value, in: range) { editing in if !editing { set([key: value.wrappedValue]) } }
                    .tint(Theme.accent)
                    .onChange(of: value.wrappedValue) { _, v in live(looks.scene.with(key, v)) }
                Text(String(format: format, value.wrappedValue)).font(Theme.font(.caption, monospacedDigits: true))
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
        HStack(spacing: Theme.Space.md) {
            SCIcon(name: icon, size: 20)
            Text(title).font(Theme.font(.heading, weight: .semibold))
            Spacer()
            // A fingertip's target, the glyph small.
            Button(action: close) {
                Image(systemName: "xmark").font(Theme.font(.body, weight: .semibold)).foregroundStyle(Theme.dim)
                    .frame(width: 36, height: 36).contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            .accessibilityLabel("Close")
        }
    }
}

/// Manages progressive in-viewport path tracing: clears immediately when the camera or scene
/// changes (so navigation stays 120 FPS in Metal), waits until still, then refines sample
/// batches off the main thread until reaching the target quality or being stopped.
@MainActor
final class LiveRayTracer: ObservableObject {
    @Published private(set) var active = false
    @Published private(set) var image: CGImage?
    @Published private(set) var samples = 0
    @Published private(set) var target = RenderQuality.final.rawValue
    @Published private(set) var refining = false

    /// Supplies a detached `LiveTraceSession` and target sample count for the current viewport.
    var startSession: (() async -> (LiveTraceSession, Int)?)?
    /// True while a gesture flick or camera flight is still animating.
    var isMoving: () -> Bool = { false }
    /// Fired synchronously when the ray-traced overlay appears or clears, so Metal can switch to
    /// backdrop-only (preventing double shadows or raster ghosting on Environment/Clear).
    var onImageShown: ((Bool) -> Void)?

    private var task: Task<Void, Never>?
    private var generation: UInt64 = 0

    private func setImage(_ next: CGImage?) {
        let was = image != nil
        let now = next != nil
        image = next
        if was != now { onImageShown?(now) }
    }

    func toggle() {
        if active {
            stop()
        } else {
            active = true
            generation &+= 1
            schedule(delayMs: 50)
        }
    }

    func stop() {
        guard active || task != nil || image != nil else { return }
        active = false
        generation &+= 1
        task?.cancel()
        task = nil
        setImage(nil)
        samples = 0
        refining = false
    }

    /// Called on any camera move, studio slider drag, material edit, or geometry change.
    func invalidate() {
        guard active else { return }
        generation &+= 1
        task?.cancel()
        task = nil
        if image != nil { setImage(nil) }
        if samples != 0 { samples = 0 }
        if refining { refining = false }
        schedule(delayMs: 320)
    }

    private func schedule(delayMs: UInt64) {
        let gen = generation
        task = Task { @MainActor [weak self] in
            try? await Task.sleep(for: .milliseconds(delayMs))
            while let self, !Task.isCancelled, self.active, self.generation == gen, self.isMoving() {
                try? await Task.sleep(for: .milliseconds(100))
            }
            guard let self, !Task.isCancelled, self.active, self.generation == gen else { return }
            guard let (session, goal) = await self.startSession?() else { return }
            guard !Task.isCancelled, self.active, self.generation == gen else {
                session.close()
                return
            }
            self.target = goal
            self.refining = true
            let worker = Task.detached(priority: .userInitiated) {
                defer { session.close() }
                for batch in ProgressiveSchedule.steps(target: goal) {
                    if Task.isCancelled { return }
                    guard let (done, frame) = session.step(samples: batch.samples, denoise: batch.denoise) else { return }
                    if Task.isCancelled { return }
                    let keep = await MainActor.run { [weak self] () -> Bool in
                        guard let self, self.active, self.generation == gen else { return false }
                        self.setImage(frame)
                        self.samples = done
                        return true
                    }
                    if !keep { return }
                }
                await MainActor.run { [weak self] in
                    guard let self, self.generation == gen else { return }
                    self.refining = false
                }
            }
            await withTaskCancellationHandler {
                await worker.value
            } onCancel: {
                worker.cancel()
            }
        }
    }
}

/// Compact floating pill shown while progressive viewport ray tracing is active, with a Stop button.
struct RayTraceBar: View {
    @ObservedObject var tracer: LiveRayTracer

    var body: some View {
        HStack(spacing: Theme.Space.lg) {
            if tracer.refining {
                ProgressView().controlSize(.small).tint(Theme.text)
            } else if tracer.samples >= tracer.target, tracer.samples > 0 {
                Image(systemName: "checkmark.circle.fill").font(Theme.font(.title)).foregroundStyle(Theme.accent)
            } else {
                Image(systemName: "pause.circle").font(Theme.font(.title)).foregroundStyle(Theme.dim)
            }
            Text(statusText)
                .font(Theme.font(.body, weight: .medium, monospacedDigits: true))
                .foregroundStyle(Theme.text)
            Button { tracer.stop() } label: {
                Text("Stop")
                    .font(Theme.font(.body, weight: .semibold))
                    .foregroundStyle(Theme.text)
                    .padding(.horizontal, Theme.Space.lg).padding(.vertical, Theme.Space.xs)
                    .background(Theme.field, in: Capsule())
            }
            .buttonStyle(.plain)
            .accessibilityLabel("Stop ray tracing")
        }
        .padding(.horizontal, Theme.Space.panel).padding(.vertical, Theme.Space.md)
        .glassPane(Theme.Radius.pill)
    }

    private var statusText: String {
        if tracer.samples == 0 { return tracer.refining ? "Ray tracing…" : "Ray trace paused" }
        if tracer.refining { return "Ray tracing · \(tracer.samples)/\(tracer.target) spp" }
        return "Ray traced · \(tracer.samples) spp"
    }
}
