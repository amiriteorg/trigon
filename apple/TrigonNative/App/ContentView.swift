import SwiftUI

/// A design's window: the Browser, the viewport, and the inspector for what is picked.
struct ContentView: View {
    @ObservedObject var document: TrigonDocument
    @StateObject private var viewport = ViewportModel()
    @Environment(\.undoManager) private var undo
    @State private var showInspector = true
    @State private var radius = 2.0
    @State private var distance = 5.0

    var body: some View {
        NavigationSplitView {
            List {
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
        } detail: {
            ZStack(alignment: .bottom) {
                ViewportView(model: viewport)
                    .ignoresSafeArea()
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
        .task { await document.load() }
        .onChange(of: document.scene.revision) { viewport.show(document.scene) }
        .onAppear { viewport.show(document.scene) }
    }

    private func run(_ command: String, _ params: [String: Any] = [:]) {
        Task { await document.run(command, params, undo: undo) }
    }

    @ToolbarContentBuilder private var tools: some ToolbarContent {
        ToolbarItemGroup(placement: .primaryAction) {
            Button { run("solid.box", ["length": 40, "width": 30, "height": 20]) } label: { Label("Box", systemImage: "cube") }
            Button { run("solid.cylinder", ["radius": 15, "height": 30]) } label: { Label("Cylinder", systemImage: "cylinder") }
            Button { run("solid.sphere", ["radius": 15]) } label: { Label("Sphere", systemImage: "circle.circle") }
            Button { viewport.fit(document.scene) } label: { Label("Fit", systemImage: "arrow.up.left.and.down.right.magnifyingglass") }
                .keyboardShortcut("f", modifiers: [])
            Button { showInspector.toggle() } label: { Label("Inspector", systemImage: "sidebar.trailing") }
        }
        ToolbarItemGroup(placement: .secondaryAction) {
            Button { run("edit.undo") } label: { Label("Undo", systemImage: "arrow.uturn.backward") }
                .keyboardShortcut("z", modifiers: .command)
            Button { run("edit.redo") } label: { Label("Redo", systemImage: "arrow.uturn.forward") }
                .keyboardShortcut("z", modifiers: [.command, .shift])
        }
    }

    @ViewBuilder private var inspector: some View {
        Form {
            if let pick = viewport.selection, let body = document.scene.bodies.first(where: { $0.id == pick.body }) {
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
            } else {
                Section { Text("Tap a face or an edge.").foregroundStyle(.secondary) }
            }
        }
        .inspectorColumnWidth(min: 240, ideal: 280, max: 360)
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
