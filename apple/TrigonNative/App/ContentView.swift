import SwiftUI

/// A design's window: the Browser, the viewport, and the inspector for what is picked.
struct ContentView: View {
    @ObservedObject var document: TrigonDocument
    @StateObject private var viewport = ViewportModel()
    @Environment(\.undoManager) private var undo
    @State private var showInspector = true
    @State private var radius = 2.0
    @State private var distance = 5.0
    @State private var feature: Feature.ID?
    @State private var render: RenderResult?
    @State private var rendering = false
    @State private var drawing: DrawingResult?

    var body: some View {
        NavigationSplitView {
            List {
                Section("History") {
                    if document.timeline.isEmpty {
                        Text("Nothing modelled yet.").foregroundStyle(.secondary)
                    }
                    ForEach(document.timeline) { f in
                        FeatureRow(feature: f)
                            .contentShape(Rectangle())
                            .onTapGesture { feature = f.id; showInspector = true }
                            .listRowBackground(feature == f.id ? Color.accentColor.opacity(0.18) : nil)
                            .contextMenu {
                                Button(f.suppressed ? "Unsuppress" : "Suppress", systemImage: "eye.slash") { run("timeline.suppress", ["feature": f.name]) }
                                Button("Roll Back to Here", systemImage: "backward.end") { run("timeline.roll_to", ["feature": f.name]) }
                                Button("Roll to End", systemImage: "forward.end") { run("timeline.rollback", ["position": "end"]) }
                                Divider()
                                Button("Delete", systemImage: "trash", role: .destructive) { run("timeline.delete", ["feature": f.name]) }
                            }
                            .swipeActions {
                                Button("Delete", systemImage: "trash", role: .destructive) { run("timeline.delete", ["feature": f.name]) }
                                Button(f.suppressed ? "Unsuppress" : "Suppress", systemImage: "eye.slash") { run("timeline.suppress", ["feature": f.name]) }
                            }
                    }
                }
                Section("Bodies") {
                    if document.scene.bodies.isEmpty {
                        Text("Add a box, cylinder or sphere to start.").foregroundStyle(.secondary)
                    }
                    ForEach(document.scene.bodies) { body in
                        Label(body.name, systemImage: "cube")
                    }
                }
            }
            .navigationTitle("Browser")
            .navigationSplitViewColumnWidth(min: 220, ideal: 260, max: 340)
        } detail: {
            ZStack(alignment: .bottom) {
                ViewportView(model: viewport)
                    .ignoresSafeArea()
                if let readout = viewport.readout {
                    Text(readout)
                        .font(.title3.monospacedDigit().weight(.semibold))
                        .padding(.horizontal, 16)
                        .padding(.vertical, 8)
                        .glass()
                        .frame(maxHeight: .infinity, alignment: .top)
                        .padding(.top, 16)
                }
                if let message = document.message {
                    Text(message)
                        .font(.callout)
                        .padding(.horizontal, 14)
                        .padding(.vertical, 8)
                        .glass()
                        .padding(.bottom, 20)
                }
            }
            .toolbar { tools }
            .inspector(isPresented: $showInspector) { inspector }
        }
        .sheet(item: $render) { r in RenderSheet(result: r) }
        .sheet(item: $drawing) { d in DrawingSheet(result: d) }
        .task { await document.load() }
        .onChange(of: document.scene.revision) { viewport.show(document.scene) }
        .onChange(of: document.sketch) { viewport.show(sketch: document.sketch) }
        .task(id: offeredSketch.map { "\($0)-\(document.scene.revision)" } ?? "none") {
            // A finished sketch at the end of the history offers its profiles for Extrude.
            if let name = offeredSketch {
                viewport.show(profiles: await document.engine.profiles(of: name))
            } else {
                viewport.show(profiles: [])
            }
        }
        .onAppear {
            viewport.onCommand = { command, params in
                let tool = viewport.drawing.tool
                Task {
                    let answer = await document.run(command, params, undo: undo)
                    viewport.drawn = answer.flatMap { DrawnShape(tool: tool, params: params, result: $0) }
                }
            }
            viewport.show(document.scene)
            viewport.show(sketch: document.sketch)
        }
    }

    private func run(_ command: String, _ params: [String: Any] = [:]) {
        Task { await document.run(command, params, undo: undo) }
    }

    /// Renders the view as it is with Trigon's path tracer, on this device's GPU.
    private func renderView() {
        guard let camera = viewport.renderer?.camera else { return }
        let scale = viewport.renderer?.scale ?? 2
        let size = viewport.size * scale
        let k = min(1, 2048 / max(size.x, size.y))
        rendering = true
        Task {
            defer { rendering = false }
            do {
                let (url, ms) = try await document.engine.render(camera: camera, width: Int(size.x * k), height: Int(size.y * k), samples: 128)
                render = RenderResult(url: url, ms: ms)
            } catch {
                render = RenderResult(url: nil, ms: 0, error: error.localizedDescription)
            }
        }
    }

    /// An engineering drawing of the design, as PDF to show and DXF to share.
    private func makeDrawing() {
        Task {
            do {
                let name = "Drawing"
                let (pdf, note) = try await document.engine.drawing(ext: "pdf", name: name)
                let dxf = try? await document.engine.drawing(ext: "dxf", name: name).url
                drawing = DrawingResult(pdf: pdf, dxf: dxf, note: note)
            } catch {
                drawing = DrawingResult(pdf: nil, dxf: nil, note: "", error: error.localizedDescription)
            }
        }
    }

    /// The finished sketch at the end of the history, when nothing is being sketched.
    private var offeredSketch: String? {
        guard document.sketch == nil, let last = document.timeline.last, last.kind == "Sketch", !last.rolledBack else { return nil }
        return last.name
    }

    /// Starts a sketch on the face picked, else on the ground plane.
    private func startSketch() {
        if let pick = viewport.selection, pick.kind == .face {
            run("sketch.create", ["plane": ["face": [pick.point.x, pick.point.y, pick.point.z]]])
        } else {
            run("sketch.create", ["plane": "XY"])
        }
    }

    @ToolbarContentBuilder private var tools: some ToolbarContent {
        if viewport.isSketching {
            ToolbarItemGroup(placement: .primaryAction) {
                Picker("Tool", selection: $viewport.drawing.tool) {
                    ForEach(SketchTool.allCases) { t in Label(t.rawValue, systemImage: t.symbol).tag(t) }
                }
                .pickerStyle(.segmented)
                .onChange(of: viewport.drawing.tool) { viewport.endShape() }
                Button { viewport.endShape() } label: { Label("End Line", systemImage: "stop.circle") }
                Button { run("sketch.finish") } label: { Label("Finish Sketch", systemImage: "checkmark.circle.fill") }
                    .keyboardShortcut(.return, modifiers: .command)
            }
        } else {
            ToolbarItemGroup(placement: .primaryAction) {
                Button { startSketch() } label: { Label("Sketch", systemImage: "pencil.and.outline") }
                    .keyboardShortcut("s", modifiers: [])
            }
        }
        ToolbarItemGroup(placement: .primaryAction) {
            Button { run("solid.box", ["length": 40, "width": 30, "height": 20]) } label: { Label("Box", systemImage: "cube") }
            Button { run("solid.cylinder", ["radius": 15, "height": 30]) } label: { Label("Cylinder", systemImage: "cylinder") }
            Button { run("solid.sphere", ["radius": 15]) } label: { Label("Sphere", systemImage: "circle.circle") }
            Button { renderView() } label: { Label("Render", systemImage: rendering ? "hourglass" : "camera.aperture") }
                .disabled(rendering || document.scene.isEmpty)
                .keyboardShortcut("r", modifiers: .command)
            Button { makeDrawing() } label: { Label("Drawing", systemImage: "doc.richtext") }
                .disabled(document.scene.isEmpty)
                .keyboardShortcut("d", modifiers: .command)
            Button { viewport.fit(document.scene) } label: { Label("Fit", systemImage: "arrow.up.left.and.down.right.magnifyingglass") }
                .keyboardShortcut("f", modifiers: [])
            Button { showInspector.toggle() } label: { Label("Inspector", systemImage: "sidebar.trailing") }
        }
        ToolbarItemGroup(placement: .secondaryAction) {
            // The system's undo stack: the same steps as ⌘Z, the Edit menu and three-finger undo.
            Button { undo?.undo() } label: { Label("Undo", systemImage: "arrow.uturn.backward") }
                .disabled(!(undo?.canUndo ?? false))
            Button { undo?.redo() } label: { Label("Redo", systemImage: "arrow.uturn.forward") }
                .disabled(!(undo?.canRedo ?? false))
        }
    }

    @ViewBuilder private var inspector: some View {
        Form {
            if let id = feature, let f = document.timeline.first(where: { $0.id == id }) {
                FeatureInspector(document: document, feature: f) { feature = nil }
            } else if let pick = viewport.selection, let body = document.scene.bodies.first(where: { $0.id == pick.body }) {
                switch pick.kind {
                case .edge:
                    Section("Edge \(pick.index) of \(body.name)") {
                        Stepper(value: $radius, in: 0.1...500, step: 0.5) { Text("Radius \(radius, specifier: "%.1f") mm") }
                        Button("Fillet") { run("solid.fillet", ["edges": [["body": body.name, "index": pick.index]], "radius": radius]) }
                        Button("Chamfer") { run("solid.chamfer", ["edges": [["body": body.name, "index": pick.index]], "distance": radius]) }
                    }
                case .face:
                    Section("Face \(pick.index) of \(body.name)") {
                        Stepper(value: $distance, in: -500...500, step: 1) { Text("Distance \(distance, specifier: "%.0f") mm") }
                        Button("Push/Pull") { run("solid.press_pull", ["face": [pick.point.x, pick.point.y, pick.point.z], "distance": distance]) }
                    }
                }
            } else if let s = document.sketch {
                Section(s.name) {
                    Text(viewport.drawing.anchor == nil ? "Drag to draw a \(viewport.drawing.tool.rawValue.lowercased()), or tap its points." : "Tap or release where it ends.")
                        .foregroundStyle(.secondary)
                    LabeledContent("Closed profiles", value: "\(s.profiles)")
                }
                if let shape = viewport.drawn {
                    Section("\(shape.tool.rawValue) just drawn") {
                        ForEach(shape.sizes) { size in SizeField(size: size) { text in
                            let (command, params) = DrawnShape.dimension(size, to: text)
                            run(command, params)
                        } }
                    }
                }
            } else if let last = document.timeline.last, last.kind == "Sketch", !last.rolledBack {
                Section("Extrude \(last.name)") {
                    let picked = viewport.pickedProfiles.sorted().compactMap { viewport.profiles.indices.contains($0) ? viewport.profiles[$0] : nil }
                    Text(viewport.profiles.count > 1 && picked.isEmpty ? "Tap the profiles to extrude, or extrude them all."
                         : "\(picked.isEmpty ? viewport.profiles.count : picked.count) of \(viewport.profiles.count) profiles")
                        .foregroundStyle(.secondary)
                    Stepper(value: $distance, in: -500...500, step: 1) { Text("Distance \(distance, specifier: "%.0f") mm") }
                    Button("Extrude") {
                        var params: [String: Any] = ["sketch": last.name, "distance": distance]
                        if !picked.isEmpty { params["profiles"] = picked.map { ["point": [$0.point.x, $0.point.y]] } }
                        run("solid.extrude", params)
                    }
                }
            } else {
                Section { Text("Tap a face or an edge.").foregroundStyle(.secondary) }
            }
        }
        .inspectorColumnWidth(min: 240, ideal: 280, max: 360)
    }
}

/// A finished render.
struct RenderResult: Identifiable {
    let id = UUID()
    var url: URL?
    var ms: Double
    var error: String?
}

/// The render, how long it took, and the system's share sheet to save or send it.
struct RenderSheet: View {
    let result: RenderResult
    @Environment(\.dismiss) private var dismiss

    var body: some View {
        NavigationStack {
            Group {
                if let url = result.url, let image = loadImage(url) {
                    image.resizable().scaledToFit().padding()
                } else {
                    ContentUnavailableView("No render", systemImage: "camera.aperture", description: Text(result.error ?? "The render did not finish."))
                }
            }
            .navigationTitle(result.url == nil ? "Render" : String(format: "Rendered in %.1f s", result.ms / 1000))
            .toolbar {
                ToolbarItem(placement: .cancellationAction) { Button("Done") { dismiss() } }
                if let url = result.url {
                    ToolbarItem(placement: .primaryAction) { ShareLink(item: url) }
                }
            }
        }
        .frame(minWidth: 480, minHeight: 360)
    }

    private func loadImage(_ url: URL) -> Image? {
        #if os(iOS)
        UIImage(contentsOfFile: url.path).map(Image.init(uiImage:))
        #else
        NSImage(contentsOf: url).map(Image.init(nsImage:))
        #endif
    }
}

/// One size of the shape just drawn: type the exact value and Return fixes it as a dimension.
struct SizeField: View {
    let size: DrawnShape.Size
    var apply: (String) -> Void
    @State private var text = ""

    var body: some View {
        LabeledContent(size.label) {
            HStack(spacing: 4) {
                TextField(size.label, text: $text)
                    .multilineTextAlignment(.trailing)
                    .onSubmit { apply(text) }
                    #if os(iOS)
                    .keyboardType(.numbersAndPunctuation)
                    #endif
                Text("mm").foregroundStyle(.secondary)
            }
        }
        .onAppear { text = String(format: "%.2f", size.value) }
    }
}

/// A history step's inputs (its dimensions, counts, angles) as fields: Return applies a new
/// value or expression and the design rebuilds from that step.
struct FeatureInspector: View {
    @ObservedObject var document: TrigonDocument
    let feature: Feature
    var close: () -> Void
    @Environment(\.undoManager) private var undo

    struct Input: Identifiable { let id: String; let label: String; var expression: String; let unit: String }
    @State private var inputs: [Input] = []
    @State private var problem: String?

    var body: some View {
        Section {
            if inputs.isEmpty {
                Text("No values to change.").foregroundStyle(.secondary)
            }
            ForEach($inputs) { $input in
                LabeledContent(input.label) {
                    HStack(spacing: 4) {
                        TextField(input.label, text: $input.expression)
                            .multilineTextAlignment(.trailing)
                            .onSubmit { apply(input) }
                            #if os(iOS)
                            .keyboardType(.numbersAndPunctuation)
                            #endif
                        Text(input.unit).foregroundStyle(.secondary)
                    }
                }
            }
            if let problem = feature.error ?? feature.warning ?? problem {
                Label(problem, systemImage: "exclamationmark.triangle").foregroundStyle(.orange).font(.callout)
            }
        } header: {
            HStack {
                Text(feature.name)
                Spacer()
                Button("Done", action: close).font(.callout)
            }
        }
        .task(id: "\(feature.id)-\(document.scene.revision)") { await load() }
    }

    private func load() async {
        guard let info = try? await document.engine.execute("timeline.inspect", ["feature": feature.name]) as? [String: Any] else { inputs = []; return }
        inputs = (info["inputs"] as? [[String: Any]] ?? []).compactMap { i in
            guard let param = i["param"] as? String else { return nil }
            return Input(id: param, label: i["label"] as? String ?? param, expression: i["expression"] as? String ?? "", unit: i["unit"] as? String ?? "")
        }
    }

    private func apply(_ input: Input) {
        Task { await document.run("parameters.change", ["name": input.id, "expression": input.expression], undo: undo) }
    }
}

/// One step of the history: its type's symbol and name, struck through when suppressed, dimmed
/// when rolled back, flagged when it failed.
struct FeatureRow: View {
    let feature: Feature

    private var symbol: String {
        switch feature.kind {
        case "Sketch": "pencil.and.outline"
        case "Extrude": "square.stack.3d.up"
        case "Revolve": "arrow.triangle.2.circlepath"
        case "Fillet", "Chamfer": "square.on.circle"
        case "Box": "cube"
        case "Cylinder": "cylinder"
        case "Sphere": "circle.circle"
        case "Hole": "smallcircle.filled.circle"
        case "Shell": "square.dashed"
        case let k where k.contains("Pattern"): "circle.grid.3x3"
        case "Mirror": "arrow.left.and.right.righttriangle.left.righttriangle.right"
        default: "gearshape"
        }
    }

    var body: some View {
        HStack {
            Label(feature.name, systemImage: symbol)
                .strikethrough(feature.suppressed)
                .opacity(feature.rolledBack ? 0.4 : 1)
            Spacer()
            if let error = feature.error {
                Image(systemName: "exclamationmark.triangle.fill").foregroundStyle(.red).help(error)
            } else if let warning = feature.warning {
                Image(systemName: "exclamationmark.circle").foregroundStyle(.yellow).help(warning)
            }
        }
    }
}

extension View {
    /// Liquid Glass where the system has it, a material before.
    @ViewBuilder func glass() -> some View {
        if #available(iOS 26, macOS 26, *) {
            self.glassEffect(.regular, in: .capsule)
        } else {
            self.background(.regularMaterial, in: .capsule)
        }
    }
}
