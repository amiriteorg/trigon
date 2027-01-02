import SwiftUI
import UniformTypeIdentifiers
import simd

/// A design's window, laid out as SolidCraft's: the top bar and the ribbon, the viewport with
/// the Browser over its top left, the dialog or inspector on the right, the navigation bar
/// and the History bar below. Modelling is SolidCraft's: pick, choose a command from the
/// ribbon, fill its dialog, OK.
struct ContentView: View {
    @ObservedObject var document: TrigonDocument
    var title = "Untitled"
    /// The open file, for renaming it from its name in the app bar.
    var fileURL: URL?
    /// The file as renamed here (DocumentGroup's own URL catches up on its next pass).
    @State private var renamed: URL?
    @StateObject private var viewport = ViewportModel()
    @StateObject private var liveTracer = LiveRayTracer()
    @Environment(\.undoManager) private var undo
    @State private var tab = RibbonTab.solid
    @State private var search = ""
    @State private var dialog: CommandDialog?
    @State private var feature: Feature.ID?
    @State private var render: RenderResult?
    @State private var rendering = false
    @State private var workspace = Workspace.design
    @State private var renderPanel: RenderPanel? = .appearance
    @State private var quality = RenderQuality.final
    @State private var study = StressStudy()
    /// The result the viewport shows (the case solved last), and every case's by name.
    @State private var stressResult: StressResult?
    @State private var stressResults: [String: StressResult] = [:]
    @State private var modalResult: ModalResult?
    @State private var thermalResult: ThermalResult?
    @State private var bucklingResult: BucklingResult?
    @State private var shownMode = 0
    @State private var solving = false
    @State private var simField: String? = "stress"
    @State private var stressPanel = true
    /// The wind tunnel: its panel (in place of the stress study's), its run and result.
    @State private var windPanel = false
    @State private var wind = WindStudy()
    @State private var windResult: WindResult?
    @State private var windRunning = false
    @State private var sheetOptions = SheetOptions()
    @State private var sheetPDF: URL?
    @State private var sheetDXF: URL?
    @State private var sheetNote = ""
    @State private var sheetError: String?
    @State private var makingSheet = false
    @State private var shareSheet: URL?
    @State private var importing = false
    @State private var showingAssembly = false
    /// When set, the next picked file is a custom HDR environment (`.hdr`/`.exr`) for the Scene panel.
    @State private var pickingHDR = false
    /// The face a picture is going on, while the file picker is open for a decal (nil: Insert).
    @State private var decalFace: Pick?
    @State private var animPanel = true
    @State private var preview: Task<Void, Never>?
    /// The dialog's live preview, debounced while its values change.
    @State private var dialogPreview: Task<Void, Never>?
    /// A constraint mark tapped on the sketch, and the value typed for a dimension's.
    @State private var markTapped: ConstraintMark?
    @State private var markValue = ""
    /// The edge a fillet's or chamfer's handle stands on.
    @State private var edgeHandleOn: Pick?
    /// Move's gizmo centre: the picked bodies' middle at rest, for those picks.
    @State private var gizmoCentre: (picks: [Pick], centre: SIMD3<Double>)?
    @State private var previewStart: Camera?
    /// The Animation clip's kind, and its motion study.
    @State private var clipKind = ClipKind.turntable
    @State private var motion = MotionSetup()
    /// A turntable clip that explodes the design as it turns.
    @State private var explodeClip = false
    @State private var clipProgress: (done: Int, total: Int)?
    @State private var clipTask: Task<Void, Never>?
    @State private var movie: URL?
    @State private var clipError: String?
    @State private var measuring = false
    @State private var showingParameters = false
    @State private var showingConfigurations = false
    /// The Robotics workspace's panel is open (its ribbon's Robot button opens it again).
    @State private var robotPanel = true
    /// A feature being renamed, and the name typed.
    @State private var renamingFeature: Feature?
    @State private var featureName = ""
    /// A feature to delete that others depend on, and those others.
    @State private var deleting: (feature: Feature, affected: [String])?
    @State private var measurement = Measurement()
    @State private var measureRows: [(String, String)] = []
    @State private var sectioning = false
    /// Interference's findings while its panel is open (nil: closed); nil inside while checking.
    @State private var interference: InterferenceReport??
    @State private var interferenceRequest = UUID()
    /// Skip intra-component overlaps when inspecting multi-component assemblies.
    @State private var interferenceBetweenComponents = true
    /// Zebra or Draft, drawn on the model while its panel is open.
    @State private var analysis: SurfaceAnalysis?
    @State private var section = SectionCut()
    @State private var sketchPattern = SketchPattern()
    @State private var sketchTransform = SketchTransform()
    @State private var pointCoord = SIMD2<Double>.zero
    @State private var pointCoordID: String?
    @State private var sketchSelectionMode = SketchSelectionMode.constrain
    /// Dark (as Trigon has been), light, or as the system is: kept across launches.
    @AppStorage("trigon.appearance") private var appearanceRaw = TrigonAppearance.dark.rawValue
    private var appearance: TrigonAppearance { TrigonAppearance(rawValue: appearanceRaw) ?? .dark }
    /// How a dimension between two points measures: aligned, horizontal or vertical.
    @State private var pointAxis = "distance"
    /// What is typed for the Select tool's dimension: a number, a parameter or a formula.
    @State private var sketchDimension = "10"
    @State private var drawing: DrawingResult?

    private var editor: some View {
        ZStack(alignment: .top) {
            // The model runs full-bleed; everything else floats over it as glass.
            ViewportView(model: viewport)
                .ignoresSafeArea()
                // Progressive in-viewport path tracing composites directly over the Metal canvas;
                // touches pass straight through so orbiting immediately pauses it.
                .overlay {
                    if let frame = liveTracer.image {
                        Image(decorative: frame, scale: 1)
                            .resizable()
                            .interpolation(.high)
                            .frame(maxWidth: .infinity, maxHeight: .infinity)
                            .ignoresSafeArea()
                            .allowsHitTesting(false)
                    }
                }
                // The shape's size while it is drawn, by the finger (above and right of it, clear
                // of a fingertip).
                .overlay(alignment: .topLeading) { LiveSize(label: viewport.liveLabel) }
                // The sketch's constraints and dimensions, marked on it.
                .overlay(alignment: .topLeading) {
                    ConstraintLayer(marks: viewport.constraintMarks) { m in
                        markTapped = m
                        markValue = m.shownValue().map { $0.formatted(.number.precision(.fractionLength(0...3)).grouping(.never)) } ?? ""
                    }
                }
                // A dimension tapped: its value to change (a number, parameter or formula).
                .alert(markTapped.map { "\($0.title)" } ?? "", isPresented: Binding(get: { markTapped?.isDimension == true }, set: { if !$0 { markTapped = nil } })) {
                    TextField("Value or formula", text: $markValue)
                    Button("Change") {
                        if let m = markTapped, let (c, p) = m.edit(markValue) { run(c, p) }
                        markTapped = nil
                    }
                    if let m = markTapped { Button("Remove dimension", role: .destructive) { applyToSketch(m.remove.0, m.remove.1); markTapped = nil } }
                    Button("Cancel", role: .cancel) { markTapped = nil }
                }
                // A relation tapped: take it off the sketch.
                .confirmationDialog(markTapped.map { "\($0.title) constraint" } ?? "",
                                    isPresented: Binding(get: { markTapped.map { !$0.isDimension } ?? false }, set: { if !$0 { markTapped = nil } }),
                                    titleVisibility: .visible) {
                    if let m = markTapped { Button("Remove \(m.title)", role: .destructive) { applyToSketch(m.remove.0, m.remove.1); markTapped = nil } }
                    Button("Cancel", role: .cancel) { markTapped = nil }
                }
                // A material dragged from the library goes on the body it is dropped on; a
                // picture dragged in (Photos, Files) becomes a decal on the face under it.
                .onDrop(of: [.utf8PlainText, .image], isTargeted: nil) { providers, at in
                    drop(providers, at: SIMD2(Double(at.x), Double(at.y)))
                }
            // A finger held on the model: what is under it, front to back, over all the chrome.
            HoldMenuLayer(viewport: viewport, names: bodyNames)
                .ignoresSafeArea()
                .zIndex(10)
            // Held on empty space: the commands used most, round the finger.
            CommandRing(viewport: viewport, open: { open($0) })
                .ignoresSafeArea()
                .zIndex(10)
            VStack(spacing: Theme.Space.none) {
                // The application bar and the ribbon: one bar of graphite glass across the
                // whole top, flush with the screen's (or window's) edge, as SolidCraft's.
                VStack(spacing: Theme.Space.none) {
                    AppBar(title: renamed?.deletingPathExtension().lastPathComponent ?? title,
                           rename: (renamed ?? fileURL).map { url in { name in renamed = try await DocumentRename.renameInBackground(url, to: name) } },
                           onUndo: { undo?.undo() }, onRedo: { undo?.redo() },
                           canUndo: undo?.canUndo ?? false, canRedo: undo?.canRedo ?? false,
                           undoLabels: document.undoLabels, redoLabels: document.redoLabels,
                           undoSteps: { n in for _ in 0..<n where undo?.canUndo == true { undo?.undo() } },
                           redoSteps: { n in for _ in 0..<n where undo?.canRedo == true { undo?.redo() } },
                           fileMenu: AnyView(fileMenu), notSaved: !document.savesChanges, search: $search)
                        #if os(macOS)
                        .padding(.leading, Theme.Layout.macWindowControlsInset) // the window's close, minimise and zoom buttons
                        #endif
                    Rectangle().fill(Theme.border).frame(height: 1)
                    Ribbon(tab: $tab, workspace: $workspace, renderGroups: workspaceGroups,
                           tabGroups: ribbonActions,
                           sketching: viewport.isSketching, threeD: viewport.sketch?.threeD ?? false,
                           tool: $viewport.drawing.tool, search: search, clearSearch: { search = "" }, run: open,
                           finishSketch: { run("sketch.finish") }, endShape: { viewport.endShape() },
                           showTools: { viewport.toggleTools() })
                        .padding(.horizontal, Theme.Space.xs)
                }
                .background { TopBarGlass().ignoresSafeArea(edges: .top) }
                if workspace == .drawing {
                    // The Drawing workspace: the sheet fills the window beside its options.
                    HStack(alignment: .top, spacing: Theme.Space.lg) {
                        DrawingCanvas(pdf: sheetPDF, error: sheetError, making: makingSheet)
                        SheetPanel(options: $sheetOptions, note: sheetNote, pdf: sheetPDF, dxf: sheetDXF)
                    }
                    .padding(Theme.Space.lg)
                } else {
                VStack(spacing: Theme.Space.lg) {
                    HStack(alignment: .top) {
                        browser
                        Spacer()
                        VStack(alignment: .trailing, spacing: Theme.Space.lg) {
                            CubeHost(pose: viewport.cubePose,
                                     pick: { viewport.view(from: $0, scene: document.scene) },
                                     home: { viewport.setView("Isometric", scene: document.scene) },
                                     dragBegan: { viewport.cubeDragBegan() },
                                     dragged: { viewport.cubeDragged($0) },
                                     dragEnded: { viewport.cubeDragEnded() })
                            // Clear of the on-screen keyboard, never above the ribbon.
                            // The transition is on the keyboard's scroll view, not inside it: that
                            // view takes its content's height, which drops to 0 as a panel closes,
                            // and clipped the closing panel before it could slide out.
                            rightPanel
                                .clearOfKeyboard(ceiling: 160)
                                .id(panelID)
                                .transition(Theme.Motion.panelTransition(reduceMotion: reduceMotion))
                        }
                    }
                    Spacer()
                    if liveTracer.active {
                        RayTraceBar(tracer: liveTracer)
                    }
                    bottomBars
                }
                .padding(Theme.Space.lg)
                // A panel slides in from the side it lives on, and out again; only when which panel
                // is shown changes, not while one is used.
                .trigonAnimation(value: panelID)
                }
            }
            #if os(macOS)
            // Up into the hidden title bar: the window's buttons sit in the app bar's row.
            .ignoresSafeArea(.container, edges: .top)
            #endif
            if workspace == .design && !document.opening && document.scene.bodies.isEmpty && document.timeline.isEmpty
                && document.sketch == nil && dialog == nil && !showingParameters && !showingConfigurations
                && !measuring && interference == nil && analysis == nil && !sectioning {
                EmptyDesignPrompt(
                    newSketch: { open(.sketch) },
                    addBox: { open(.box) },
                    addCylinder: { open(.cylinder) }
                )
                .transition(.opacity)
                .frame(maxWidth: .infinity, maxHeight: .infinity)
            }
            if document.opening {
                // While the engine builds the model: a glass pill over the empty viewport, so
                // the wait reads as opening, not as an empty design.
                HStack(spacing: Theme.Space.lg) {
                    ProgressView().controlSize(.small).tint(Theme.text)
                    Text("Opening \(title)…").font(Theme.font(.title, weight: .medium)).foregroundStyle(Theme.text)
                }
                .padding(.horizontal, Theme.Space.xxl).padding(.vertical, Theme.Space.xl)
                .glassPane(Theme.Radius.pill)
                .frame(maxWidth: .infinity, maxHeight: .infinity)
                .allowsHitTesting(false)
                .accessibilityLabel("Opening \(title)")
            }
            if let message = document.message {
                // Worded for people; it goes after a few seconds, on a tap, or with the next
                // thing done.
                Button { document.dismissMessage() } label: {
                    HStack(alignment: .firstTextBaseline, spacing: Theme.Space.lg) {
                        Image(systemName: "exclamationmark.circle").font(Theme.font(.title))
                        Text(EngineMessage.friendly(message)).font(Theme.font(.title)).multilineTextAlignment(.leading)
                            .fixedSize(horizontal: false, vertical: true)
                        Image(systemName: "xmark").font(Theme.font(.caption, weight: .semibold)).foregroundStyle(Theme.dim)
                    }
                    .padding(.horizontal, Theme.Space.panel).padding(.vertical, Theme.Space.lg)
                    .frame(maxWidth: 620)
                    .glass()
                }
                .buttonStyle(.plain)
                .accessibilityHint("Dismisses the message")
                .transition(Theme.Motion.bannerTransition(reduceMotion: reduceMotion))
                .task(id: message) {
                    try? await Task.sleep(for: .seconds(EngineMessage.shownFor))
                    if !Task.isCancelled, document.message == message { withAnimation(Theme.Motion.resolve(Theme.Motion.quick, reduceMotion: reduceMotion)) { document.dismissMessage() } }
                }
                // Under the ribbon, where the on-screen keyboard never covers it.
                .frame(maxHeight: .infinity, alignment: .top)
                .padding(.top, Theme.Layout.toastTopOffset)
            }
        }
        .background(Theme.bar)
        // One switch style everywhere: on and off read at a glance.
        .toggleStyle(TrigonToggleStyle())
        .preferredColorScheme(appearance.scheme)
        // The Info.plist locks the app dark (so the document browser is dark before a design
        // opens); the setting reaches every window, the browser's too, past that.
        .onChange(of: appearanceRaw, initial: true) { appearance.applyToWindows() }
        .onChange(of: reduceMotion, initial: true) { viewport.reduceMotion = reduceMotion }
        .trigonAnimation(Theme.Motion.quick, value: document.message)
        // The 3D view follows: a pale ground and ink lines in the light appearance.
        .onChange(of: colorScheme, initial: true) { viewport.setLightView(colorScheme == .light) }
        #if os(iOS)
        // DocumentGroup's bar (Back and the title, whose tap renames the file) would sit above
        // the ribbon, which has Home and the document's controls; SwiftUI's toolbar modifiers
        // leave it there, so the navigation controller hides it.
        .background(SystemBarHider())
        // The whole screen for the design, as pro apps on iPad have it: the app bar at the top.
        .statusBarHidden()
        #endif
    }

    private var documentEditor: some View {
        editor
        .fileImporter(isPresented: $importing,
                      allowedContentTypes: pickingHDR
                          ? HDREnvironmentImport.contentTypes
                          : (decalFace == nil ? Interchange.allExtensions : Interchange.pictureExtensions)
                              .compactMap { UTType(filenameExtension: $0) },
                      onCompletion: { insert($0.map { [$0] }) })
        .alert("Rename Feature", isPresented: Binding(get: { renamingFeature != nil }, set: { if !$0 { renamingFeature = nil } })) {
            TextField("Name", text: $featureName)
            Button("Rename") {
                if let f = renamingFeature, let (c, p) = FeatureAction.rename(f.name, to: featureName) { run(c, p) }
                renamingFeature = nil
            }
            Button("Cancel", role: .cancel) { renamingFeature = nil }
        }
        .confirmationDialog(deleting.map { "Delete \($0.feature.name)?" } ?? "", isPresented: Binding(get: { deleting != nil }, set: { if !$0 { deleting = nil } }),
                            titleVisibility: .visible) {
            Button("Delete", role: .destructive) {
                if let d = deleting, let (c, p) = FeatureAction.delete.command(name: d.feature.name, suppressed: d.feature.suppressed, index: 0, count: 1) {
                    if feature == d.feature.id { feature = nil }
                    run(c, p)
                }
                deleting = nil
            }
            Button("Cancel", role: .cancel) { deleting = nil }
        } message: {
            Text(deleting.map { "Built on it: \($0.affected.joined(separator: ", ")). They will fail or go with it; Undo brings it back." } ?? "")
        }
        .sheet(item: $render) { r in RenderSheet(result: r) }
        .sheet(item: $drawing) { d in DrawingSheet(result: d) }
        .task {
            document.location = renamed ?? fileURL
            await document.load()
        }
        .onChange(of: renamed ?? fileURL) { _, url in document.location = url }
        .sheet(isPresented: $showingAssembly) {
            AssemblySheet(document: document, title: title, undo: undo) { between in
                interferenceBetweenComponents = between
                checkInterference()
            }
        }
    }

    private var liveEditor: some View {
        documentEditor
        .onAppear { wireLiveTracer() }
        .onChange(of: document.scene.revision) {
            viewport.show(document.scene)
            liveTracer.invalidate()
        }
        .onChange(of: document.looks) { liveTracer.invalidate() }
        .onChange(of: quality) { liveTracer.invalidate() }
        .onChange(of: document.construction, initial: true) { viewport.construction = document.construction }
        // In Render the viewport is the studio: the scene's lighting and background, live.
        .onChange(of: workspace, initial: true) {
            viewport.pencilCommandsEnabled = workspace == .design
            viewport.ring = nil
            syncStudio()
        }
        .onChange(of: document.looks.scene) { syncStudio() }
        .onChange(of: document.sketch) { viewport.show(sketch: document.sketch) }
        .onChange(of: document.shownSketches) { viewport.shownSketches = document.shownSketches }
        .onChange(of: dialog) { syncDialog(); previewDialog() }
        .onChange(of: document.previewing) { viewport.previewing = document.previewing }
        .onChange(of: viewport.pickedProfiles) { syncPullHandle() }
        .onChange(of: workspace) {
            dialog = nil; feature = nil
            if workspace == .render, renderPanel == nil { renderPanel = .appearance }
            if workspace != .render { liveTracer.stop() }
            if workspace == .drawing { makeSheet() }
            if workspace != .animation, preview != nil { togglePreview() }
            // Results colour the body in Simulation only.
            Task { await document.setSimField(workspace == .simulation && (stressResult != nil || windResult != nil || modalResult != nil || thermalResult != nil || bucklingResult != nil) ? simField : nil) }
            syncDialog()
        }
    }

    var body: some View {
        liveEditor
        .onChange(of: study) { syncDialog() }
        .onChange(of: wind) { syncDialog() }
        .onChange(of: windPanel) { syncDialog() }
        .onChange(of: measurement) { syncDialog() }
        .onChange(of: measuring) { syncDialog() }
        .onChange(of: sectioning) { applySection() }
        .onChange(of: analysis) { old, new in
            viewport.setAnalysis(new)
            let radius = SurfaceAnalysis.curvatureRadius(new)
            if radius != SurfaceAnalysis.curvatureRadius(old) { Task { await document.curvatureMap(radius) } }
        }
        .onChange(of: interference) { viewport.markers = (interference ?? nil)?.clashes.flatMap(\.edges) ?? [] }
        .onChange(of: document.scene.revision) { if interference != nil { checkInterference() } }
        .onChange(of: section) { applySection() }
        .onChange(of: sheetOptions) { makeSheet() }
        .onChange(of: document.scene.revision) {
            if workspace == .drawing { makeSheet() }
            applySection()
        }
        .sheet(item: Binding(get: { shareSheet.map(SharedFile.init) }, set: { shareSheet = $0?.url })) { f in
            ShareSheetView(url: f.url)
        }
        .onChange(of: simField) { Task { await document.setSimField(simField) } }
        .task(id: offeredSketch.map { "\($0)-\(document.scene.revision)" } ?? "none") {
            // A finished sketch at the end of the history offers its profiles (for Extrude).
            if let name = offeredSketch {
                viewport.show(profiles: await document.engine.profiles(of: name))
            } else {
                viewport.show(profiles: [])
            }
        }
        .onAppear {
            // A dialog's tap while its result is previewed: back to the design first, then the
            // tap picks what is really there (the preview comes back after the pick).
            viewport.restForPick = { p in
                Task { @MainActor in
                    await document.rest()
                    viewport.show(document.scene)
                    viewport.tap(p)
                }
            }
            viewport.onCommand = { command, params in
                let tool = viewport.drawing.tool
                Task {
                    let answer = await document.run(command, params, undo: undo)
                    if answer == nil { viewport.drawing.refused(command, params) }
                    viewport.drawn = answer.flatMap { DrawnShape(tool: tool, params: params, result: $0) }
                }
            }
            viewport.onSketchDrag = { params in
                await document.dragSketch(params)
            }
            viewport.onSketchDragEnd = { params in
                await document.endSketchDrag(params, undo: undo)
            }
            viewport.onSketchDragCancel = {
                await document.cancelSketchDrag()
            }
            viewport.show(document.scene)
            viewport.show(sketch: document.sketch)
        }
    }

    // MARK: Commands

    private func run(_ command: String, _ params: [String: Any] = [:]) {
        Task { await document.run(command, params, undo: undo) }
    }

    /// A feature's menu item: suppress, move or delete it (one undo step each).
    private func startRename(_ f: Feature) {
        featureName = f.name
        renamingFeature = f
    }

    private func act(_ f: Feature, _ action: FeatureAction) {
        let index = document.timeline.firstIndex { $0.id == f.id } ?? 0
        guard let (command, params) = action.command(name: f.name, suppressed: f.suppressed, index: index, count: document.timeline.count) else { return }
        if action == .delete {
            // Deleting what others are built on asks first, naming them.
            Task {
                let affected = (await document.query("timeline.dependents", ["feature": f.name]) as? [String: Any]).map(FeatureAction.affected) ?? []
                if affected.isEmpty {
                    if feature == f.id { feature = nil }
                    run(command, params)
                } else {
                    deleting = (f, affected)
                }
            }
            return
        }
        run(command, params)
    }

    /// With the Select tool: what is picked, the constraints it can take, its dimension, and
    /// Delete and Construction.
    /// Moving, copying or scaling what is selected (about the sketch's origin), and copying it
    /// to paste into another sketch. When a single point is picked, also lets you place it at
    /// exact sketch coordinates.
    @ViewBuilder private func sketchTransformControls(_ picked: [(id: String, kind: String)], sketch s: SketchInfo) -> some View {
        let ids = picked.map(\.id)
        let singlePoint = picked.count == 1 && picked[0].kind == "point" ? picked[0].id : nil
        VStack(alignment: .leading, spacing: Theme.Space.sm) {
            if let pid = singlePoint {
                HStack(spacing: Theme.Space.sm) {
                    Text("Point").font(Theme.font(.caption)).foregroundStyle(Theme.dim)
                    number("X", $pointCoord.x)
                    number("Y", $pointCoord.y)
                }
                sketchAction("Move Point", SketchTransform.movePoint(pid, to: pointCoord))
            }
            HStack(spacing: Theme.Space.sm) {
                number("ΔX", $sketchTransform.dx)
                number("ΔY", $sketchTransform.dy)
                number("°", $sketchTransform.angle)
            }
            HStack(spacing: Theme.Space.sm) {
                sketchAction("Move", sketchTransform.move(ids, copy: false))
                sketchAction("Copy here", sketchTransform.move(ids, copy: true))
            }
            HStack(spacing: Theme.Space.sm) {
                Text("About").font(Theme.font(.caption)).foregroundStyle(Theme.dim)
                number("X", $sketchTransform.pivot.x)
                number("Y", $sketchTransform.pivot.y)
            }
            HStack(spacing: Theme.Space.sm) {
                number("×", $sketchTransform.factor)
                sketchAction("Scale", sketchTransform.scale(ids))
                sketchAction("Copy", ("sketch.copy", ["entities": ids]))
            }
        }
        .onAppear { syncPointCoord(singlePoint, in: s) }
        .onChange(of: singlePoint) { _, next in syncPointCoord(next, in: s) }
    }

    private func syncPointCoord(_ id: String?, in s: SketchInfo) {
        guard let id else { pointCoordID = nil; return }
        guard let local = s.pointLocal(id: id) else { return }
        pointCoordID = id
        pointCoord = SIMD2((local.x * 1000).rounded() / 1000, (local.y * 1000).rounded() / 1000)
    }

    private func number(_ label: String, _ value: Binding<Double>) -> some View {
        HStack(spacing: Theme.Space.xxs) {
            Text(label).font(Theme.font(.caption)).foregroundStyle(Theme.dim)
            TextField(label, value: value, format: .number)
                .textFieldStyle(.plain).font(Theme.font(.body, monospacedDigits: true))
                #if os(iOS)
                .keyboardType(.numbersAndPunctuation)
                #endif
                .padding(.horizontal, Theme.Space.sm).padding(.vertical, Theme.Space.xs)
                .background(Theme.field, in: RoundedRectangle(cornerRadius: Theme.Radius.field))
        }
    }

    private func sketchAction(_ title: String, _ command: (String, [String: Any])?) -> some View {
        Button { if let (name, params) = command { applyToSketch(name, params) } } label: {
            Text(title).font(Theme.font(.body, weight: .semibold)).frame(maxWidth: .infinity).padding(.vertical, Theme.Space.sm)
                .background(Theme.field, in: RoundedRectangle(cornerRadius: Theme.Radius.field))
        }
        .buttonStyle(.plain)
        .disabled(command == nil)
        .opacity(command == nil ? 0.4 : 1)
    }

    /// Patterning what is selected: a row along X or round the origin, how many and how far.
    @ViewBuilder private func sketchPatternControls(_ ids: [String]) -> some View {
        VStack(alignment: .leading, spacing: Theme.Space.sm) {
            HStack(spacing: Theme.Space.sm) {
                Text("Pattern").font(Theme.font(.body)).foregroundStyle(Theme.dim)
                Picker("Pattern", selection: $sketchPattern.kind) {
                    ForEach(SketchPattern.Kind.allCases, id: \.self) { Text($0.rawValue).tag($0) }
                }
                .labelsHidden().pickerStyle(.segmented)
            }
            Stepper(value: $sketchPattern.count, in: 2...100) { Text("\(sketchPattern.count) in all").font(Theme.font(.body)) }
            if sketchPattern.kind == .circular {
                HStack(spacing: Theme.Space.sm) {
                    Text("Round").font(Theme.font(.caption)).foregroundStyle(Theme.dim)
                    number("X", $sketchPattern.center.x)
                    number("Y", $sketchPattern.center.y)
                }
            }
            if sketchPattern.kind == .rectangular {
                Stepper(value: $sketchPattern.spacing, in: 0.5...1000, step: 0.5) {
                    Text(String(format: "%.1f mm apart", sketchPattern.spacing)).font(Theme.font(.body))
                }
            }
            Button { if let (name, params) = sketchPattern.command(ids) { applyToSketch(name, params) } } label: {
                Text("Pattern").font(Theme.font(.body, weight: .semibold)).frame(maxWidth: .infinity).padding(.vertical, Theme.Space.sm)
                    .background(Theme.field, in: RoundedRectangle(cornerRadius: Theme.Radius.field))
            }
            .buttonStyle(.plain)
            .disabled(sketchPattern.command(ids) == nil)
        }
    }

    @ViewBuilder private func sketchSelectionControls(_ s: SketchInfo) -> some View {
        let picked: [(id: String, kind: String)] = viewport.drawing.selected.compactMap { id in
            s.curves.first { $0.id == id }.map { (id, $0.kind) } ?? (s.pointIDs.contains(id) ? (id, "point") : nil)
        }
        if picked.isEmpty {
            EmptyHint(icon: "hand.tap", title: "Drag or tap geometry", detail: "Drag any point or curve to move it live, or tap to add constraints, dimensions, patterns, or exact moves.")
        } else {
            Text("\(picked.count) selected").font(Theme.font(.body, weight: .semibold))
        }
        if !picked.isEmpty {
            // One thing at a time, so the panel stays clear of the model and the History.
            Picker("Do", selection: $sketchSelectionMode) {
                ForEach(SketchSelectionMode.allCases, id: \.self) { Text($0.rawValue).tag($0) }
            }
            .labelsHidden().pickerStyle(.segmented)
            switch sketchSelectionMode {
            case .constrain:
                LazyVGrid(columns: Array(repeating: GridItem(.flexible(), spacing: Theme.Space.sm), count: 3), spacing: Theme.Space.sm) {
                    ForEach(SketchConstraint.allCases) { c in
                        let command = c.command(picked)
                        Button { if let (name, params) = command { applyToSketch(name, params) } } label: {
                            VStack(spacing: Theme.Space.xxs) {
                                SCIcon(name: c.icon, size: Theme.Icon.tile)
                                Text(c.rawValue).font(Theme.font(.footnote)).lineLimit(1).minimumScaleFactor(0.7)
                            }
                            .frame(maxWidth: .infinity).padding(.vertical, Theme.Space.sm)
                            .background(Theme.field.opacity(command == nil ? 0 : 1), in: RoundedRectangle(cornerRadius: Theme.Radius.field))
                        }
                        .buttonStyle(.plain)
                        .disabled(command == nil)
                        .opacity(command == nil ? 0.3 : 1)
                    }
                }
                let parallel = picked.count == 2 && (viewport.sketch?.parallel(picked[0].id, picked[1].id) ?? false)
                if picked.count == 2, picked.allSatisfy({ $0.kind == "point" }) {
                    // Between two points: straight across, or along the sketch's X or Y.
                    Picker("Measured", selection: $pointAxis) {
                        Text("Aligned").tag("distance"); Text("Horizontal").tag("horizontal"); Text("Vertical").tag("vertical")
                    }
                    .labelsHidden().pickerStyle(.segmented)
                }
                if let (label, unit) = SketchConstraint.dimensionLabel(picked, parallel: parallel) {
                    HStack(spacing: Theme.Space.sm) {
                        Text(label).font(Theme.font(.body)).foregroundStyle(Theme.dim)
                        TextField("10 or width / 2", text: $sketchDimension)
                            .autocorrectionDisabled()
                            #if os(iOS)
                            .textInputAutocapitalization(.never)
                            #endif
                            .textFieldStyle(.plain).font(Theme.font(.body, monospacedDigits: true))
                            .padding(.horizontal, Theme.Space.md).padding(.vertical, Theme.Space.sm)
                            .background(Theme.field, in: RoundedRectangle(cornerRadius: Theme.Radius.field))
                            .onSubmit {
                                if let (name, params) = SketchConstraint.dimension(picked, expression: sketchDimension, parallel: parallel, axis: pointAxis) {
                                    applyToSketch(name, params)
                                }
                            }
                        Text(unit).font(Theme.font(.caption)).foregroundStyle(Theme.dim)
                    }
                }
            case .pattern:
                sketchPatternControls(picked.map(\.id))
            case .move:
                sketchTransformControls(picked, sketch: s)
            }
            HStack(spacing: Theme.Space.md) {
                Button("Construction") { applyToSketch("sketch.construction", ["curves": picked.map(\.id)]) }
                if picked.allSatisfy({ $0.kind == "line" }) {
                    Button("Centerline") { applyToSketch("sketch.centerline", ["curves": picked.map(\.id)]) }
                }
                Button("Delete", role: .destructive) { applyToSketch("sketch.delete", ["entities": picked.map(\.id)]) }
            }
            .font(Theme.font(.body, weight: .semibold)).buttonStyle(.plain)
        }
    }

    /// Runs a constraint, dimension or edit on the selected curves, then clears the selection.
    private func applyToSketch(_ command: String, _ params: [String: Any]) {
        viewport.drawing.selected = []
        run(command, params)
    }

    /// What to do next with the sketch tool: tap its next point.
    private var sketchPrompt: String {
        let d = viewport.drawing, steps = d.tool.steps
        if d.tool == .select { return "Drag a point or curve to move it, or tap to select for constraints and dimensions." }
        let next = d.tool.modifies ? d.selected.count : d.anchor == nil ? 0 : 1 + d.through.count
        let what = steps[min(next, steps.count - 1)]
        return next == 0 ? "\(d.tool.rawValue): tap \(what)\(d.tool.clicks == 2 ? ", or drag" : "")." : "Tap \(what)."
    }

    /// The finished sketch at the end of the history, when nothing is being sketched.
    private var offeredSketch: String? {
        guard document.sketch == nil, let last = document.timeline.last, last.kind == "Sketch", !last.rolledBack else { return nil }
        return last.name
    }

    /// A command chosen from the ribbon opens its dialog; what is already picked and fits its
    /// selection field goes in (pick, then command, as in SolidCraft).
    private func open(_ command: ModelCommand) {
        guard command.available else { return }
        measuring = false
        feature = nil
        showingParameters = command == .parameters
        showingConfigurations = false
        if command == .parameters { dialog = nil; return }
        // A 3D sketch needs no plane: it starts at once, its 3D tools out.
        if command == .sketch3d {
            dialog = nil
            viewport.drawing.tool = .line3d
            run("sketch.create3d", [:])
            return
        }
        var d = CommandDialog(command, sketch: offeredSketch ?? document.timeline.last(where: { $0.kind == "Sketch" })?.name)
        d.planes = document.timeline.filter { $0.kind.contains("Plane") && !$0.rolledBack && !$0.suppressed }.map(\.name)
        d.axes = document.construction.compactMap { if case .axis = $0.shape { $0.name } else { nil } }
        for key in command.spec.jointMenus { d.dynamicOptions[key] = document.joints }
        // A pattern may repeat a feature of the design (not a sketch, nor one rolled back).
        if command == .pattern {
            d.dynamicOptions["of"] = document.timeline.filter { $0.kind != "Sketch" && !$0.rolledBack && !$0.suppressed }.map(\.name)
        }
        // Everything selected that its fields take goes in, in the order it was picked.
        for pick in viewport.selections where d.takes(pick) { d.toggle(pick) }
        dialog = d
    }

    /// Routes viewport picks to the open dialog and shows what it holds.
    private func syncDialog() {
        if workspace == .simulation {
            if windPanel {
                // A tap on a body puts it in the tunnel.
                viewport.dialogTakes = { pick in wind.takes(pick) }
                viewport.onDialogPick = { pick in wind.toggle(pick) }
                viewport.dialogPicks = []
            } else {
                // Taps on faces go into the study: the fixed faces or the loaded ones.
                viewport.dialogTakes = { pick in study.takes(pick) }
                viewport.onDialogPick = { pick in study.toggle(pick) }
                viewport.dialogPicks = study.fixed + study.loaded
            }
        } else if measuring {
            viewport.dialogTakes = { pick in pick.kind == .face || pick.kind == .edge }
            viewport.onDialogPick = { pick in measurement.toggle(pick); remeasure() }
            viewport.dialogPicks = measurement.picks
        } else if let d = dialog {
            viewport.dialogTakes = { pick in d.takes(pick) }
            viewport.onDialogPick = { pick in dialog?.toggle(pick) }
            viewport.dialogPicks = d.picks
        } else {
            viewport.dialogTakes = nil
            viewport.onDialogPick = nil
            viewport.dialogPicks = []
        }
        syncPullHandle()
    }

    /// Extrude's pull handle: on the profiles while its dialog extrudes a distance, setting
    /// the dialog's distance as it is dragged.
    /// Move's gizmo: an arrow per axis from the picked bodies' middle (at rest), moved by the
    /// dialog's X, Y and Z; dragging one sets that value, which the live preview shows.
    private func syncGizmo() {
        // Revolve: a ring about its axis, round the profiles, dragged to set the angle.
        if workspace == .design, let d = dialog, d.command == .revolve, (d.choices["extent"] ?? "angle") == "angle" {
            viewport.gizmo = []
            viewport.onGizmo = nil
            let chosen = viewport.pickedProfiles.isEmpty ? viewport.profiles
                : viewport.pickedProfiles.sorted().filter { $0 < viewport.profiles.count }.map { viewport.profiles[$0] }
            if let ring = RevolveAxis.ring(axis: d.choices["axis"] ?? "x", profiles: chosen) {
                viewport.gizmoTurn = ViewportModel.GizmoTurn(centre: ring.centre, value: d.values["Angle"] ?? 360, axis: ring.axis)
                viewport.onGizmoTurn = { v in dialog?.values["Angle"] = min(max(v, 1), 360) }
            } else {
                viewport.gizmoTurn = nil
            }
            return
        }
        guard workspace == .design, let d = dialog, d.command == .move else {
            gizmoCentre = nil
            viewport.gizmo = []
            viewport.onGizmo = nil
            viewport.gizmoTurn = nil
            viewport.onGizmoTurn = nil
            return
        }
        let picked = d.picks.filter { $0.kind == .body }
        if gizmoCentre?.picks != picked {
            // The middle of their bounds, from the design at rest (a preview has them moved).
            let points = document.scene.bodies.filter { b in picked.contains { $0.body == b.id } }.flatMap { b in
                stride(from: 0, to: b.positions.count - 2, by: 3).map { SIMD3(Double(b.positions[$0]), Double(b.positions[$0 + 1]), Double(b.positions[$0 + 2])) }
            }
            gizmoCentre = points.isEmpty ? nil : (picked, (points.reduce(SIMD3(repeating: .infinity)) { simd_min($0, $1) }
                + points.reduce(SIMD3(repeating: -.infinity)) { simd_max($0, $1) }) / 2)
        }
        guard let centre = gizmoCentre?.centre else { viewport.gizmo = []; viewport.gizmoTurn = nil; return }
        let keys = ["X", "Y", "Z"]
        let shift = SIMD3(d.values["X"] ?? 0, d.values["Y"] ?? 0, d.values["Z"] ?? 0)
        let axes: [(SIMD3<Double>, SIMD4<Float>)] = [(SIMD3(1, 0, 0), SIMD4(0.93, 0.36, 0.36, 1)),
                                                      (SIMD3(0, 1, 0), SIMD4(0.47, 0.82, 0.42, 1)),
                                                      (SIMD3(0, 0, 1), SIMD4(0.45, 0.63, 0.98, 1))]
        viewport.gizmo = axes.enumerated().map { i, a in
            ViewportModel.GizmoArrow(base: centre + shift, axis: a.0, value: d.values[keys[i]] ?? 0, color: a.1)
        }
        viewport.onGizmo = { i, v in dialog?.values[keys[i]] = v }
        viewport.gizmoTurn = ViewportModel.GizmoTurn(centre: centre + shift, value: d.values["Turn"] ?? 0)
        viewport.onGizmoTurn = { v in dialog?.values["Turn"] = v }
    }

    private func syncPullHandle() {
        syncGizmo()
        // A handle on what the dialog picked: Fillet and Chamfer on the first edge, into the
        // corner; Shell on the first face, into the body (the wall's thickness); Press Pull and
        // Offset Face on the face, out of it (either way). Dragging it sets the value, which the
        // live preview shows.
        if workspace == .design, let d = dialog, let handle = Self.pickHandle(d) {
            let value = d.values[handle.key] ?? 2
            var h: PullHandle?
            // Made once per pick, from the design at rest; after that only its length follows
            // the value (the preview's mesh is not the picked geometry).
            if var existing = viewport.pullHandle, edgeHandleOn == handle.pick {
                existing.distance = value
                h = existing
            } else if let body = document.scene.bodies.first(where: { $0.id == handle.pick.body }) {
                h = handle.make(body, value)
            }
            edgeHandleOn = h == nil ? nil : handle.pick
            viewport.pullOutlinesProfiles = false
            viewport.pullHandle = h
            let (key, positive) = (handle.key, handle.positive)
            viewport.onPull = { v in dialog?.values[key] = positive ? max(v, 0.1) : v }
            return
        }
        edgeHandleOn = nil
        viewport.pullOutlinesProfiles = true
        guard workspace == .design, let d = dialog, d.command == .extrude, (d.choices["extent"] ?? "distance") == "distance",
              let h = PullHandle(profiles: viewport.profiles, picked: viewport.pickedProfiles, distance: d.values["Distance"] ?? 10,
                                 flipped: d.choices["direction"] == "negative") else {
            viewport.pullHandle = nil
            viewport.onPull = nil
            return
        }
        // Seen end-on (straight down at the sketch) the arrow can't be dragged: turn to the
        // isometric view as the handle first appears, as Fusion does.
        if viewport.pullHandle == nil, viewport.looksAlong(h.normal) {
            viewport.setView("Isometric", scene: document.scene)
        }
        viewport.pullHandle = h
        viewport.onPull = { v in dialog?.values["Distance"] = v }
    }

    /// The handle a dialog's pick gets: on which pick, the value it sets, whether that value
    /// must stay positive, and how it is made from the picked body.
    private static func pickHandle(_ d: CommandDialog) -> (pick: Pick, key: String, positive: Bool, make: (SceneBody, Double) -> PullHandle?)? {
        switch d.command {
        case .fillet, .chamfer:
            guard let e = d.picks.first(where: { $0.kind == .edge }) else { return nil }
            return (e, d.command == .fillet ? "Radius" : "Distance", true, { PullHandle(edge: e, in: $0, distance: $1) })
        case .shell, .pressPull, .offsetFace:
            guard let f = d.picks.first(where: { $0.kind == .face }) else { return nil }
            let shell = d.command == .shell
            return (f, shell ? "Thickness" : "Distance", shell, { PullHandle(face: f, in: $0, distance: $1, inward: shell) })
        default:
            return nil
        }
    }

    /// Selection and view bars above the history.
    private var bottomBars: some View {
        VStack(spacing: Theme.Space.md) {
            HStack(spacing: Theme.Space.lg) {
                SelectionBar(filter: $viewport.filter, adding: $viewport.adding, count: viewport.selections.count,
                             clear: { viewport.clearSelection() },
                             selectAll: { viewport.selectBodies(document.scene.bodies.map(\.id)) },
                             deleteSelected: deleteSelected,
                             escapeClears: dialog == nil && !viewport.isSketching)
                NavBar(mode: $viewport.dragMode, fit: { viewport.fit(document.scene) }, view: { viewport.setView($0, scene: document.scene) })
            }
            if workspace == .design { HStack {
                HistoryBar(features: document.timeline, select: { f in dialog = nil; feature = f.id },
                           roll: { position in run("timeline.rollback", ["position": position]) },
                           act: act, editSketch: { f in editSketch(f) }, rename: startRename,
                           reorder: { c, p in run(c, p) })
                Spacer(minLength: 0)
            } }
        }
    }

    /// The Delete key: deletes the bodies selected whole, outside dialogs and sketches.
    private var deleteSelected: (() -> Void)? {
        let names = deletableBodies
        guard !names.isEmpty, dialog == nil, !viewport.isSketching else { return nil }
        return {
            let (command, params) = Occurrence.deleteBodies(names)
            run(command, params)
            viewport.clearSelection()
        }
    }

    /// The bodies selected whole, by name, in the Browser's order: what Delete deletes.
    private var deletableBodies: [String] {
        let picked = Set(viewport.selections.filter { $0.kind == .body }.compactMap { bodyNames[$0.body] })
        return document.bodies.map(\.name).filter(picked.contains)
    }

    private var bodyNames: [Int: String] {
        Dictionary(uniqueKeysWithValues: document.scene.bodies.map { ($0.id, $0.name) })
    }

    private func pendingCommand(_ d: CommandDialog) -> (String, [String: Any])? {
        var d = d
        d.profiles = viewport.pickedProfiles
        // Each shown body's occurrence, by the scene's body index.
        let occurrence = Dictionary(document.bodies.compactMap { b in b.occurrence.map { (b.name, $0) } }, uniquingKeysWith: { a, _ in a })
        let occurrences = bodyNames.compactMapValues { occurrence[$0] }
        guard var (command, params) = d.engineCommand(bodies: bodyNames, profilePoints: viewport.profiles.map(\.point), occurrences: occurrences)
        else { return nil }
        // Move's turn goes round the bodies' middle (the gizmo's ring), not the world origin.
        if d.command == .move, params["angle"] != nil, let c = gizmoCentre?.centre {
            params["origin"] = [c.x, c.y, c.z]
        }
        return (command, params)
    }

    private func confirm() {
        guard let d = dialog, let (command, params) = pendingCommand(d) else { return }
        dialogPreview?.cancel()
        dialogPreview = nil
        dialog = nil
        // Done for real: the engine puts the preview away first, so this is one undo step.
        run(command, params)
    }

    /// The open dialog's result, shown live as its values change (a moment after the last
    /// change); nothing to show, or no dialog, puts the design back.
    private func previewDialog() {
        dialogPreview?.cancel()
        let pending = dialog.flatMap(pendingCommand)
        guard dialog != nil else {
            document.previewProblem = nil
            if document.previewing { Task { await document.rest() } }
            return
        }
        dialogPreview = Task { @MainActor in
            try? await Task.sleep(for: .milliseconds(150))
            guard !Task.isCancelled else { return }
            if let (command, params) = pending, CommandPreview.previews(command) {
                await document.preview(command, params)
            } else {
                document.previewProblem = nil
                if document.previewing { await document.rest() }
            }
        }
    }

    // MARK: Panels

    /// The Render workspace's ribbon: APPEARANCE, SCENE and RENDER.
    private var renderGroups: [(String, [RibbonItem])] {
        [
            ("Appearance", [RibbonItem(id: "appearance", icon: "tg_appearance", label: "Appearance") { renderPanel = .appearance }]),
            ("Scene", [RibbonItem(id: "scene", icon: "tg_environment_map", label: "Scene Settings") { renderPanel = .scene }]),
            ("Ray Trace", [RibbonItem(id: "raytrace", icon: liveTracer.active ? "tg_stop" : "tg_ws_render",
                                      label: liveTracer.active ? "Stop Ray Trace" : "Ray Trace",
                                      enabled: !rendering && !document.scene.isEmpty) { liveTracer.toggle() }]),
            ("Render", [RibbonItem(id: "render", icon: "tg_render_image", label: rendering ? "Rendering…" : "Render", enabled: !rendering) { renderView() }]),
        ]
    }

    /// The ribbon of the workspace open (Design has its own tabs).
    private var workspaceGroups: [(String, [RibbonItem])] {
        switch workspace {
        case .simulation: simulationGroups
        case .animation:
            [
                ("Clip", [RibbonItem(id: "turntable", icon: "tg_ws_animate", label: "Turntable") { animPanel = true }]),
                ("Play", [RibbonItem(id: "preview", icon: preview == nil ? "tg_play" : "tg_stop", label: preview == nil ? "Preview" : "Stop",
                                     enabled: clipProgress == nil) { togglePreview() }]),
                ("Render", [RibbonItem(id: "render-clip", icon: "tg_render_image", label: "Render Clip", enabled: clipProgress == nil) { renderClip() }]),
            ]
        case .drawing:
            [
                ("Sheet", [RibbonItem(id: "update-sheet", icon: "tg_update", label: "Update Drawing", enabled: !makingSheet) { makeSheet() }]),
                ("Export", [
                    RibbonItem(id: "pdf", icon: "tg_export", label: "Export PDF", enabled: sheetPDF != nil) { shareSheet = sheetPDF },
                    RibbonItem(id: "dxf", icon: "tg_dxf", label: "Export DXF", enabled: sheetDXF != nil) { shareSheet = sheetDXF },
                ]),
            ]
        // Robotics works in its panel: joints, the run, robot files.
        case .robotics:
            [("Robot", [RibbonItem(id: "robot", icon: "tg_ws_robot", label: "Robot") { robotPanel = true }])]
        default: renderGroups
        }
    }

    private var clip: Clip { document.looks.scene.clip ?? Clip() }

    /// Plays the turntable in the viewport, or stops it and puts the camera back.
    private func togglePreview() {
        if let p = preview {
            p.cancel()
            preview = nil
            if let s = previewStart { viewport.setCamera(s) }
            // A motion study's design comes back once its last pose is done.
            if clipKind == .motion { Task { await p.value; await document.rest() } }
            return
        }
        if clipKind == .motion {
            let c = clip, m = motion, steps = clip.motionSteps
            preview = Task { @MainActor in
                guard await document.saveMotion(m, steps: steps, undo: undo) else { preview = nil; return }
                var frame = 0
                while !Task.isCancelled {
                    await document.pose(frame)
                    frame = (frame + 1) % max(c.frames, 1)
                    try? await Task.sleep(nanoseconds: UInt64(1_000_000_000 / max(c.fps, 1)))
                }
            }
            return
        }
        guard let start = viewport.camera else { return }
        previewStart = start
        let c = clip
        let pivot = turntablePivot(start)
        preview = Task { @MainActor in
            var frame = 0
            while !Task.isCancelled {
                viewport.turn(from: start, by: c.angle(at: frame), about: pivot)
                frame = (frame + 1) % max(c.frames, 1)
                try? await Task.sleep(nanoseconds: UInt64(1_000_000_000 / max(c.fps, 1)))
            }
        }
    }

    /// What a turntable turns about: the centre of what is framed (bodies and shown sketches),
    /// at the height the camera looks at.
    /// Up to `limit` points of the shown bodies (every so many of their vertices), for framing.
    private func shownPoints(limit: Int) -> [SIMD3<Double>] {
        let bodies = document.scene.bodies.filter { b in document.bodies.first { $0.name == b.name }?.visible ?? true }
        let count = bodies.reduce(0) { $0 + $1.positions.count / 3 }
        let stride = max(1, count / max(limit, 1))
        var points: [SIMD3<Double>] = []
        for b in bodies {
            for i in Swift.stride(from: 0, to: b.positions.count / 3, by: stride) {
                points.append(SIMD3(Double(b.positions[3 * i]), Double(b.positions[3 * i + 1]), Double(b.positions[3 * i + 2])))
            }
        }
        return points
    }

    private func turntablePivot(_ cam: Camera) -> SIMD3<Double> {
        guard let (lo, hi) = viewport.framed(document.scene) else { return cam.focus }
        let c = (lo + hi) / 2
        return SIMD3(c.x, c.y, cam.focus.z)
    }

    /// Renders the clip frame by frame with the path tracer (draft quality, 1280 wide) and
    /// writes the movie.
    private func renderClip() {
        if preview != nil { togglePreview() }
        guard let viewCamera = viewport.camera else { return }
        let saved = document.looks.scene.camera
        var start = saved.map { Camera.looking(from: $0.eye, at: $0.target, up: $0.up, fov: $0.fov) } ?? viewCamera
        let c = clip, kind = clipKind, m = motion, explode = explodeClip && clipKind == .turntable
        let aspect = viewport.size.x / max(viewport.size.y, 1)
        // With the whole design in view (and no saved render camera), the clip frames it tightly,
        // as a render does: a turntable by everything the design sweeps through as it turns (its
        // points turned about the turntable's axis), a motion study with room for its parts to move.
        if saved == nil, let (lo, hi) = viewport.framed(document.scene), start.shows(min: lo, max: hi, size: viewport.size) {
            let axis = turntablePivot(start)
            var points = shownPoints(limit: 2_000)
            if kind == .turntable {
                points = (0..<16).flatMap { k in
                    let q = simd_quatd(angle: Double(k) * .pi / 8, axis: Camera.up)
                    return points.map { axis + q.act($0 - axis) }
                }
            }
            if !points.isEmpty { start = start.framing(points, aspect: aspect, fill: kind == .turntable ? 0.9 : 0.8) }
        }
        let pivot = turntablePivot(start)
        let width = 1280, height = Int((1280 / max(aspect, 0.1)).rounded()) & ~1
        movie = nil
        clipError = nil
        clipProgress = (0, c.frames)
        clipTask = Task {
            defer { clipProgress = nil; clipTask = nil }
            // A motion study is posed frame by frame before the camera, still; the design comes
            // back after.
            if kind == .motion {
                guard await document.saveMotion(m, steps: c.motionSteps, undo: undo) else { return }
            }
            defer { if kind == .motion { Task { await document.rest() } } }
            // An exploding turntable leaves the design assembled again.
            defer { if explode { Task { _ = try? await document.engine.execute("trigon.clip_pose", ["explode": 0.0]) } } }
            var frames: [URL] = []
            for f in 0..<c.frames {
                if Task.isCancelled { return }
                var cam = start
                if kind == .motion {
                    await document.pose(f)
                } else {
                    cam.rotate(by: simd_quatd(angle: c.angle(at: f), axis: Camera.up), about: pivot)
                    if explode { _ = try? await document.engine.execute("trigon.clip_pose", ["explode": c.explode(at: f)]) }
                }
                do {
                    frames.append(try await document.engine.render(camera: cam, width: width, height: max(height, 2), samples: RenderQuality.draft.rawValue).url)
                } catch {
                    clipError = error.localizedDescription
                    return
                }
                clipProgress = (f + 1, c.frames)
            }
            let out = FileManager.default.temporaryDirectory.appendingPathComponent("\(title) \(kind == .motion ? "motion" : "turntable").mov")
            do {
                try await MovieWriter.write(frames: frames, fps: c.fps, to: out)
                movie = out
            } catch {
                clipError = error.localizedDescription
            }
            for f in frames { try? FileManager.default.removeItem(at: f) }
        }
    }

    /// Draws the design on the sheet as set up (PDF to show, DXF to share).
    private func makeSheet() {
        makingSheet = true
        let options = sheetOptions.json
        Task {
            defer { makingSheet = false }
            do {
                let (pdf, note) = try await document.engine.drawing(ext: "pdf", name: title, options: options)
                sheetDXF = try? await document.engine.drawing(ext: "dxf", name: title, options: options).url
                sheetPDF = pdf
                sheetNote = note
                sheetError = nil
            } catch {
                sheetPDF = nil
                sheetError = error.localizedDescription
            }
        }
    }

    /// The Simulation workspace's ribbon: STUDY, SOLVE and RESULTS.
    private var simulationGroups: [(String, [RibbonItem])] {
        [
            ("Study", [RibbonItem(id: "stress", icon: "tg_compute", label: "Static Stress") { stressPanel = true; windPanel = false },
                       RibbonItem(id: "wind", icon: "tg_spin", label: "Wind Tunnel") { windPanel = true; stressPanel = false }]),
            ("Setup", [
                RibbonItem(id: "fixed", icon: "tg_c_fix", label: "Fixed") { stressPanel = true; study.picking = .fixed },
                RibbonItem(id: "load", icon: "tg_move", label: "Force") { stressPanel = true; study.picking = .load },
            ]),
            ("Solve", [RibbonItem(id: "solve", icon: "tg_play", label: solving ? "Solving…" : "Solve",
                                  enabled: !solving && study.json(bodies: bodyNames) != nil) { solve() }]),
            ("Results", [
                RibbonItem(id: "show-stress", icon: "tg_curvature_map", label: "Stress", enabled: stressResult?.error == nil && stressResult != nil) { simField = "stress" },
                RibbonItem(id: "show-displacement", icon: "tg_zebra", label: "Displacement", enabled: stressResult?.error == nil && stressResult != nil) { simField = "displacement" },
            ]),
        ]
    }

    /// Solves every load case, the one shown last so the viewport shows its field.
    private func solve() {
        if study.kind == .modes { return solveModes() }
        if study.kind == .heat { return solveHeat() }
        if study.kind == .buckling { return solveBuckling() }
        let all = study.allJSON(bodies: bodyNames)
        let shown = study.shown.name
        let ordered = all.filter { $0.name != shown } + all.filter { $0.name == shown }
        guard !ordered.isEmpty else { return }
        solving = true
        stressResults = [:]
        Task {
            defer { solving = false }
            await document.setSimField(simField ?? "stress")
            for (name, json) in ordered {
                let started = Date()
                do {
                    let r = try await document.simulate(json)
                    stressResults[name] = StressResult(json: r, seconds: Date().timeIntervalSince(started))
                } catch {
                    stressResults[name] = StressResult(error: error.localizedDescription)
                }
            }
            stressResult = stressResults[shown]
            if simField == nil, stressResult?.error == nil { simField = "stress" }
        }
    }

    /// Runs the buckling study on its body; the viewport shows the first buckled shape.
    private func solveBuckling() {
        guard let json = study.bucklingJSON(bodies: bodyNames) else { return }
        solving = true
        bucklingResult = nil
        let started = Date()
        Task {
            defer { solving = false }
            do {
                let r = try await document.buckling(json)
                bucklingResult = BucklingResult(json: r, seconds: Date().timeIntervalSince(started))
                shownMode = 0
                simField = "displacement"
            } catch {
                bucklingResult = BucklingResult(error: error.localizedDescription)
            }
        }
    }

    /// Runs the heat study on its body; the viewport shows the temperatures.
    private func solveHeat() {
        guard let json = study.heatJSON(bodies: bodyNames) else { return }
        solving = true
        thermalResult = nil
        let started = Date()
        Task {
            defer { solving = false }
            do {
                let r = try await document.heat(json)
                thermalResult = ThermalResult(json: r, seconds: Date().timeIntervalSince(started))
                simField = "temperature"
            } catch {
                thermalResult = ThermalResult(error: error.localizedDescription)
            }
        }
    }

    /// Finds the natural frequencies of the study's body; the viewport shows the first mode.
    private func solveModes() {
        guard let json = study.modesJSON(bodies: bodyNames) else { return }
        solving = true
        modalResult = nil
        let started = Date()
        Task {
            defer { solving = false }
            do {
                let r = try await document.modes(json)
                modalResult = ModalResult(json: r, seconds: Date().timeIntervalSince(started))
                shownMode = 0
                simField = "displacement"
            } catch {
                modalResult = ModalResult(error: error.localizedDescription)
            }
        }
    }

    /// Runs the wind tunnel on the picked body; the viewport shows its surface pressure.
    private func runWind() {
        guard let json = wind.json(bodies: bodyNames) else { return }
        windRunning = true
        let started = Date()
        Task {
            defer { windRunning = false }
            do {
                let r = try await document.windTunnel(json)
                windResult = WindResult(json: r, seconds: Date().timeIntervalSince(started))
                simField = "pressure"
            } catch {
                windResult = WindResult(error: error.localizedDescription)
            }
        }
    }

    /// Shows load case `index`: solved again so the viewport shows its field.
    private func showCase(_ index: Int) {
        study.current = index
        guard let json = study.json(bodies: bodyNames) else { return }
        let name = study.shown.name
        solving = true
        Task {
            defer { solving = false }
            let started = Date()
            do {
                let r = try await document.simulate(json)
                stressResults[name] = StressResult(json: r, seconds: Date().timeIntervalSince(started))
            } catch {
                stressResults[name] = StressResult(error: error.localizedDescription)
            }
            stressResult = stressResults[name]
        }
    }

    /// Cuts the view as the Section panel says, across what is framed; nothing when it is closed.
    private func applySection() {
        guard sectioning, let (lo, hi) = viewport.framed(document.scene) else { viewport.setSection(nil); return }
        viewport.setSection(section.plane(lo: lo, hi: hi))
    }

    /// Opens a finished sketch to change it (Finish Sketch closes it again).
    private func editSketch(_ f: Feature) {
        dialog = nil; feature = nil; measuring = false
        run("sketch.edit", ["sketch": f.name])
    }

    /// Checks every pair of bodies for overlap (not a step in the history); the panel lists
    /// what clashes and the viewport outlines each overlap.
    private func checkInterference() {
        dialog = nil; feature = nil; measuring = false; sectioning = false; analysis = nil
        let request = UUID()
        interferenceRequest = request
        interference = .some(nil)
        let skipWithin = document.occurrences.count > 1 && interferenceBetweenComponents
        let params: [String: Any] = skipWithin ? ["skip_within": "component"] : [:]
        Task {
            let report: InterferenceReport
            do {
                report = InterferenceReport(try await document.engine.execute("inspect.interference", params))
            } catch {
                report = InterferenceReport(failure: error.localizedDescription)
            }
            guard interference != nil, interferenceRequest == request else { return }
            interference = .some(report)
        }
    }

    /// Draws Zebra, Draft or the Curvature Map on the model (a view only: the design is unchanged).
    private func analyse(_ kind: SurfaceAnalysis.Kind) {
        dialog = nil; feature = nil; measuring = false; sectioning = false; interference = nil
        analysis = SurfaceAnalysis(kind: kind)
    }

    /// Opens Measure: with nothing picked it shows the design's volume, area and mass.
    private func startMeasuring() {
        dialog = nil; feature = nil; interference = nil; analysis = nil; sectioning = false
        measurement = Measurement()
        measuring = true
        remeasure()
    }

    /// Measures what is picked (the engine's `inspect.measure`; not a step in the history).
    private func remeasure() {
        let params = measurement.params(bodies: bodyNames)
        Task {
            let answer = (try? await document.engine.execute("inspect.measure", params)) as? [String: Any] ?? [:]
            measureRows = Measurement.rows(answer)
            // Nothing picked: the design's centre of mass marked, a cross a twentieth its size.
            let scene = document.scene
            let size = max(simd_reduce_max(scene.max - scene.min), 1) / 20
            viewport.pointMarkers = Measurement.centreOfMass(answer).map { Measurement.cross(at: $0, size: size) } ?? []
        }
    }

    /// The body selected in the viewport, by name.
    private var selectedBody: String? { viewport.selection.flatMap { bodyNames[$0.body] } }
    /// The face selected in the viewport, by its index in its body.
    private var selectedFace: Int? { viewport.selection.flatMap { $0.kind == .face ? $0.index : nil } }

    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    @Environment(\.colorScheme) private var colorScheme

    /// What was dropped on the model at `at` (view points): a library material onto the body
    /// there (selected too, so the Appearance panel shows it), or a picture as a decal on the
    /// face there. False when nothing under the drop can take it.
    private func drop(_ providers: [NSItemProvider], at: SIMD2<Double>) -> Bool {
        guard let provider = providers.first, let hit = viewport.pick(at, kinds: [.face]), let body = bodyNames[hit.body] else { return false }
        if provider.canLoadObject(ofClass: NSString.self) {
            _ = provider.loadObject(ofClass: NSString.self) { text, _ in
                guard let text = text as? String, let id = LookMaterial.dropped(text) else { return }
                Task { @MainActor in
                    viewport.select(hit.wholeBody)
                    setLook(["assign": ["body": body, "material": id]])
                }
            }
            return true
        }
        _ = provider.loadDataRepresentation(forTypeIdentifier: UTType.image.identifier) { data, _ in
            guard let data, let png = Self.png(data) else { return }
            let url = FileManager.default.temporaryDirectory.appendingPathComponent("decal-\(UUID().uuidString).png")
            guard (try? png.write(to: url)) != nil else { return }
            Task { @MainActor in
                guard let (command, params) = Interchange.decal(url, on: hit, bodies: bodyNames) else {
                    document.explain("That picture can't go on this face.")
                    return
                }
                run(command, params)
            }
        }
        return true
    }

    /// Any picture as PNG (a decal takes PNG or JPEG; Photos often gives HEIC).
    nonisolated private static func png(_ data: Data) -> Data? {
        #if os(iOS)
        UIImage(data: data)?.pngData()
        #else
        NSImage(data: data).flatMap { $0.tiffRepresentation }.flatMap { NSBitmapImageRep(data: $0)?.representation(using: .png, properties: [:]) }
        #endif
    }

    private func syncStudio() {
        viewport.setStudio(workspace == .render ? Studio(document.looks.scene) : nil)
    }

    /// Which right-hand panel is shown, as `rightPanel` chooses it: a new one animates in.
    private var panelID: String {
        switch workspace {
        case .animation: return animPanel ? "animation" : ""
        case .robotics: return robotPanel ? "robot" : ""
        case .simulation: return windPanel ? "wind" : stressPanel ? "stress" : ""
        case .render: return renderPanel.map { "render \($0)" } ?? ""
        default:
            if sectioning { return "section" }
            if interference != nil { return "interference" }
            if analysis != nil { return "analysis" }
            if measuring { return "measure" }
            if dialog != nil { return "dialog" }
            if showingParameters { return "parameters" }
            if showingConfigurations { return "configurations" }
            if let feature { return "feature \(feature)" }
            if document.sketch != nil { return "sketch" }
            return "rest"
        }
    }

    @ViewBuilder private var rightPanel: some View {
        if workspace == .animation {
            if animPanel {
                AnimationPanel(clip: clip, set: { c in setLook(["scene": ["animation": c.json]], name: "Animation") },
                               kind: $clipKind, motion: $motion, explode: $explodeClip, joints: document.joints,
                               playing: preview != nil, play: togglePreview,
                               progress: clipProgress, render: renderClip, cancel: { clipTask?.cancel() },
                               movie: movie, error: clipError, close: { animPanel = false })
                    .onAppear { if !document.joints.contains(motion.joint) { motion.joint = document.joints.first ?? "" } }
            }
        } else if workspace == .robotics {
            if robotPanel {
                RoboticsPanel(document: document, undo: undo, name: title, share: { shareSheet = $0 },
                              fit: { viewport.setView("Isometric", scene: document.scene) }, close: { robotPanel = false })
            }
        } else if workspace == .simulation {
            if windPanel {
                WindPanel(wind: $wind, bodyName: wind.bodies.isEmpty ? nil : wind.bodies.compactMap { bodyNames[$0] }.joined(separator: ", "), result: windResult, running: windRunning,
                          run: runWind, close: { windPanel = false })
            } else if stressPanel {
                StressPanel(study: $study, bodyName: study.body.flatMap { bodyNames[$0] }, results: stressResults, solving: solving,
                            showCase: showCase,
                            field: $simField, modal: modalResult, shownMode: shownMode,
                            showMode: { i in shownMode = i; Task { await document.showMode(i) } },
                            thermal: thermalResult, buckled: bucklingResult,
                            solve: solve, close: { stressPanel = false })
            }
        } else if workspace == .render {
            switch renderPanel {
            case .appearance:
                AppearancePanel(looks: document.looks, body_: selectedBody, face: selectedFace,
                                assign: { id, onFace, color in
                                    guard let b = selectedBody else { return }
                                    var a: [String: Any] = ["body": b, "material": id]
                                    if onFace, let f = selectedFace { a["face"] = f }
                                    if let c = color { a["color"] = [c.x, c.y, c.z] }
                                    setLook(["assign": a])
                                },
                                clear: { onFace in
                                    guard let b = selectedBody else { return }
                                    if onFace, let f = selectedFace { setLook(["unassign": ["body": b, "face": f]]) } else { setLook(["unassign": b]) }
                                },
                                close: { renderPanel = nil })
            case .scene:
                ScenePanel(looks: document.looks, quality: $quality, set: { setLook(["scene": $0], name: "Scene") },
                           live: { viewport.setStudio(Studio($0)) },
                           view: { viewport.renderer.map { r in RenderCamera(eye: r.camera.eye, target: r.camera.focus, up: r.camera.upward, fov: r.camera.fov) } },
                           goTo: { c in viewport.fly(to: Camera.looking(from: c.eye, at: c.target, up: c.up, fov: c.fov)) },
                           pickHDR: { decalFace = nil; pickingHDR = true; importing = true },
                           close: { renderPanel = nil })
            case nil:
                EmptyView()
            }
        } else if sectioning {
            SectionPanel(section: $section, close: { sectioning = false })
        } else if let found = interference {
            InterferencePanel(report: found, hasComponents: document.occurrences.count > 1,
                              betweenComponents: $interferenceBetweenComponents,
                              check: { checkInterference() }, close: { interference = nil })
        } else if analysis != nil {
            AnalysisPanel(analysis: Binding(get: { analysis ?? SurfaceAnalysis(kind: .zebra) }, set: { analysis = $0 }), close: { analysis = nil })
        } else if measuring {
            MeasurePanel(count: measurement.picks.count, rows: measureRows,
                         clear: { measurement = Measurement(); remeasure() }, close: { measuring = false; viewport.pointMarkers = [] })
        } else if let d = dialog {
            DialogPanel(dialog: Binding(get: { dialog ?? d }, set: { dialog = $0 }), profileCount: viewport.profiles.count,
                        ok: confirm, cancel: { dialog = nil }, canOK: pendingCommand(d) != nil, problem: document.previewProblem)
        } else if showingParameters {
            ParametersPanel(rows: document.parameters, run: run, close: { showingParameters = false })
        } else if showingConfigurations {
            ConfigurationsPanel(table: document.configurations, parameters: document.parameters.filter(\.isUser).map(\.name),
                                features: document.timeline.filter { $0.kind != "Sketch" }.map(\.name),
                                run: run, close: { showingConfigurations = false })
        } else if let id = feature, let f = document.timeline.first(where: { $0.id == id }) {
            // Not a Form: one scrolls itself, so in the keyboard's scroll view it measured
            // nothing tall and the inspector never showed.
            FeatureInspector(document: document, feature: f) { feature = nil }
                .fixedSize(horizontal: false, vertical: true)
        } else if let s = document.sketch {
            PanelPane(icon: "tg_sketch", title: s.name) {
                PanelSection("Sketch") {
                    Text(sketchPrompt)
                        .font(Theme.font(.caption)).foregroundStyle(Theme.dim)
                    // Fusion's 3D Sketch option: curves may leave the plane, drawn through
                    // points on the model or the plane.
                    Toggle(isOn: Binding(get: { s.threeD }, set: { on in
                        applyToSketch("sketch.options", ["sketch_3d": on])
                        viewport.drawing.tool = on ? .line3d : .line
                        viewport.endShape()
                    })) { Text("3D sketch").font(Theme.font(.body)) }
                    .tint(Theme.accent)
                    Text("Closed profiles: \(s.profiles)" + (s.constraintStatus.map { " · \($0)" } ?? ""))
                        .font(Theme.font(.caption)).foregroundStyle(Theme.dim)
                }
                if viewport.drawing.tool == .select {
                    PanelSection("Selection", divider: true) { sketchSelectionControls(s) }
                } else if viewport.drawing.tool == .slot {
                    PanelSection("Slot", divider: true) {
                        Stepper(value: $viewport.drawing.width, in: 0.5...500, step: 0.5) {
                            Text("Width " + LengthUnit.shown.format(viewport.drawing.width)).font(Theme.font(.body))
                        }
                    }
                } else if [.offset, .fillet, .chamfer].contains(viewport.drawing.tool) {
                    PanelSection(viewport.drawing.tool == .fillet ? "Fillet" : viewport.drawing.tool == .chamfer ? "Chamfer" : "Offset", divider: true) {
                        Stepper(value: $viewport.drawing.amount, in: 0.1...500, step: 0.5) {
                            Text((viewport.drawing.tool == .fillet ? "Radius " : "Distance ") + LengthUnit.shown.format(viewport.drawing.amount))
                                .font(Theme.font(.body))
                        }
                    }
                } else if viewport.drawing.tool == .spline || viewport.drawing.tool == .spline3d {
                    PanelSection("Spline", divider: true) {
                        Button { viewport.finishSpline() } label: {
                            Text("Done").font(Theme.font(.body, weight: .semibold)).frame(maxWidth: .infinity).padding(.vertical, Theme.Space.sm)
                                .background(Theme.field, in: RoundedRectangle(cornerRadius: Theme.Radius.field))
                        }
                        .buttonStyle(.plain)
                        .disabled(viewport.drawing.tool == .spline3d ? viewport.drawing.spline3D() == nil : viewport.drawing.spline(closed: false) == nil)
                    }
                } else if viewport.drawing.tool == .text {
                    PanelSection("Text", divider: true) {
                        TextField("Text", text: $viewport.drawing.text)
                            .textFieldStyle(.plain).font(Theme.font(.body))
                            .padding(.horizontal, Theme.Space.md).padding(.vertical, Theme.Space.sm)
                            .background(Theme.field, in: RoundedRectangle(cornerRadius: Theme.Radius.field))
                        Stepper(value: $viewport.drawing.textHeight, in: 0.5...200, step: 0.5) {
                            Text("Height " + LengthUnit.shown.format(viewport.drawing.textHeight)).font(Theme.font(.body))
                        }
                    }
                } else if viewport.drawing.tool == .polygon || viewport.drawing.tool == .edgePolygon {
                    PanelSection("Polygon", divider: true) {
                        Stepper(value: $viewport.drawing.sides, in: 3...64) {
                            Text("\(viewport.drawing.sides) sides").font(Theme.font(.body))
                        }
                    }
                }
                if let shape = viewport.drawn {
                    PanelSection("\(shape.tool.rawValue) Just Drawn", divider: true) {
                        ForEach(shape.sizes) { size in
                            SizeField(size: size) { text in
                                let (command, params) = DrawnShape.dimension(size, to: text)
                                run(command, params)
                            }
                        }
                    }
                }
            } footer: {
                HStack {
                    // What Copy took, from this sketch or another.
                    Button("Paste") { applyToSketch("sketch.paste", [:]) }
                        .font(Theme.font(.body, weight: .semibold)).buttonStyle(.plain).foregroundStyle(Theme.dim)
                    Spacer()
                    Button("Finish Sketch") { run("sketch.finish") }
                        .font(Theme.font(.body, weight: .semibold)).buttonStyle(.plain)
                        .padding(.horizontal, Theme.Space.xl).padding(.vertical, Theme.Space.sm)
                        .foregroundStyle(Theme.graphite)
                        .background(Theme.accent, in: RoundedRectangle(cornerRadius: Theme.Radius.field))
                }
            }
            .fixedSize(horizontal: false, vertical: true)
        }
    }

    private var fileMenu: some View {
        Menu {
            Button("Render", systemImage: "camera.aperture") { renderView() }.keyboardShortcut("r", modifiers: .command)
            Button("Drawing", systemImage: "doc.richtext") { makeDrawing() }.keyboardShortcut("d", modifiers: .command)
            Divider()
            Button("Insert…", systemImage: "square.and.arrow.down") { decalFace = nil; pickingHDR = false; importing = true }.keyboardShortcut("i", modifiers: [.command, .shift])
            Button("Assembly…", systemImage: "square.stack.3d.up") { showingAssembly = true }
            Menu("Export", systemImage: "square.and.arrow.up") {
                ForEach(Interchange.exports, id: \.0) { ext, label in Button(label) { export(ext) } }
            }
            Divider()
            // Lengths shown and typed in these; the design stays in millimetres.
            Menu("Units", systemImage: "ruler") {
                ForEach(LengthUnit.allCases) { u in
                    Button { Task { await document.setUnits(u, undo: undo) } } label: {
                        if u == document.units { Label(u.title, systemImage: "checkmark") } else { Text(u.title) }
                    }
                }
            }
            // A plain submenu (a menu-style picker nested in a menu drew its rows greyed out).
            Menu("Appearance", systemImage: "circle.lefthalf.filled") {
                ForEach(TrigonAppearance.allCases) { a in
                    Button { appearanceRaw = a.rawValue } label: {
                        if a == appearance { Label(a.title, systemImage: "checkmark") } else { Text(a.title) }
                    }
                }
            }
        } label: {
            HStack(spacing: Theme.Space.xxs) {
                Text("File").font(Theme.font(.title))
                Image(systemName: "chevron.down").font(Theme.font(.micro, weight: .semibold)).foregroundStyle(Theme.dim)
            }
            .padding(.horizontal, Theme.Space.lg).frame(height: 32)
            .contentShape(Rectangle())
        }
        .menuIndicator(.hidden)
        .buttonStyle(.plain)
        .fixedSize()
    }

    /// Brings a picked file in: copied into the app's own space first (a file from Files or
    /// iCloud is only lent while it is read), then inserted as one undo step.
    private func insert(_ result: Result<[URL], Error>) {
        if pickingHDR {
            pickingHDR = false
            guard case let .success(urls) = result, let picked = urls.first else { return }
            Task { await document.setCustomEnvironment(from: picked, undo: undo) }
            return
        }
        // A decal's face is for this pick only, whatever happens to it.
        let face = decalFace
        decalFace = nil
        guard case let .success(urls) = result, let picked = urls.first else { return }
        if face == nil, Interchange.designExtensions.contains(picked.pathExtension.lowercased()) {
            Task { await document.linkDesign(picked, placement: AssemblyPlacement(), undo: undo) }
            return
        }
        let lent = picked.startAccessingSecurityScopedResource()
        defer { if lent { picked.stopAccessingSecurityScopedResource() } }
        let folder = FileManager.default.temporaryDirectory.appendingPathComponent("insert-\(UUID().uuidString)")
        let copy = folder.appendingPathComponent(picked.lastPathComponent)
        guard (try? FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)) != nil,
              (try? FileManager.default.copyItem(at: picked, to: copy)) != nil else {
            document.explain("\(picked.lastPathComponent) couldn't be read.")
            return
        }
        // A decal is a decal or nothing: never the picture inserted as a file instead.
        let call = if let face { Interchange.decal(copy, on: face, bodies: bodyNames) } else { Interchange.insert(copy) }
        guard let (command, params) = call else {
            document.explain(face == nil
                ? "Trigon can't insert \(picked.lastPathComponent): pick a Trigon design, CAD file, mesh or drawing (SVG, DXF) file."
                : "The decal needs a picture (PNG, JPEG, HEIC) and the face it goes on: select the face again, then choose Decal.")
            return
        }
        run(command, params)
    }

    /// Decal: a picture on the selected face, centred where it was tapped. Asks for the
    /// picture once a face is selected.
    private func placeDecal() {
        guard let face = viewport.selections.last(where: { $0.kind == .face }) else {
            document.explain("Select a face for the decal, then choose Decal.")
            return
        }
        decalFace = face
        pickingHDR = false
        importing = true
    }

    /// The Browser: the document's tree, with its menus.
    private var browser: some View {
        BrowserPanel(name: title, bodies: document.bodies,
                     sketches: document.timeline.filter { $0.kind == "Sketch" },
                     features: document.timeline.filter { $0.kind != "Sketch" },
                     construction: document.construction,
                     select: { f in dialog = nil; feature = f.id },
                     // Showing and hiding is an undo step (Undo Hide), and saved with the design.
                     setVisible: { params in Task { await document.setVisibility(params, undo: undo) } },
                     timeline: document.timeline,
                     components: document.occurrences, ground: { o in run(o.groundCommand.0, o.groundCommand.1) },
                     run: { c in run(c.0, c.1) }, act: act, rename: startRename,
                     editSketch: { f in editSketch(f) },
                     selectedBodies: Set(viewport.selections.filter { $0.kind == .body }.compactMap { bodyNames[$0.body] }),
                     touchedBodies: Set(viewport.selections.filter { $0.kind != .body }.compactMap { bodyNames[$0.body] }),
                     selectBody: { name, extend in
                         guard let index = document.scene.bodies.first(where: { $0.name == name })?.id else { return }
                         // With a dialog open, the body goes to its field when the field takes bodies.
                         if let d = dialog {
                             let pick = Pick.body(index)
                             if d.takes(pick) { dialog?.toggle(pick) }
                             return
                         }
                         // A panel taking picks from the model (the wind tunnel's bodies) takes
                         // the body from here too.
                         if let takes = viewport.dialogTakes {
                             let pick = Pick.body(index)
                             if takes(pick) { viewport.onDialogPick?(pick) }
                             return
                         }
                         viewport.selectBody(index, extend: extend || viewport.adding)
                     },
                     selectedFeature: feature)
    }

    /// The ribbon's app actions, by tab: inspection, files in and out, the parameters.
    private var ribbonActions: [RibbonTab: [(String, [RibbonItem])]] {
        let inspect = [
            RibbonItem(id: "measure", icon: "tg_measure", label: "Measure") { startMeasuring() },
            RibbonItem(id: "section", icon: "tg_section", label: "Section Analysis") { sectioning = true },
            RibbonItem(id: "interference", icon: "tg_interference", label: "Interference") { checkInterference() },
            RibbonItem(id: "zebra", icon: "tg_zebra", label: "Zebra Analysis") { analyse(.zebra) },
            RibbonItem(id: "draft", icon: "tg_draft_analysis", label: "Draft Analysis") { analyse(.draft) },
            RibbonItem(id: "curvature", icon: "tg_curvature_map", label: "Curvature Map") { analyse(.curvature) },
        ]
        let exports = Interchange.exports.map { ext, label in
            RibbonItem(id: "export-\(ext)", icon: "tg_export", label: "Export \(label)", badge: label) { export(ext) }
        }
        let insert = RibbonItem(id: "insert", icon: "tg_import", label: "Insert") { decalFace = nil; pickingHDR = false; importing = true }
        let decal = RibbonItem(id: "decal", icon: "tg_decal", label: "Decal") { placeDecal() }
        return [
            .solid: [("Inspect", inspect)],
            .sheetMetal: [("Export", [RibbonItem(id: "flatdxf", icon: "tg_dxf", label: "Flat Pattern DXF") { exportFlatPattern() },
                                      RibbonItem(id: "bendtable", icon: "tg_bend_table", label: "Bend Table") { exportBendTable() }])],
            .mesh: [("Insert", [RibbonItem(id: "insert-mesh", icon: "tg_import", label: "Insert Mesh") { decalFace = nil; pickingHDR = false; importing = true }]),
                    ("Export", exports.filter { $0.id != "export-step" })],
            .utilities: [("Design", [RibbonItem(id: "params", icon: "tg_params", label: "Parameters") { open(.parameters) },
                                     RibbonItem(id: "configurations", icon: "tg_config", label: "Configurations") {
                                         dialog = nil; showingParameters = false; showingConfigurations = true
                                     }, insert, decal]),
                         ("Export", exports), ("Inspect", inspect)],
        ]
    }

    /// Writes the last sheet's flat pattern as DXF (for a laser or a press brake) and offers it.
    private func exportFlatPattern() {
        let folder = FileManager.default.temporaryDirectory.appendingPathComponent("export-\(UUID().uuidString)")
        try? FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        let path = folder.appendingPathComponent("\(title) flat.dxf").path
        Task { if let url = await document.export("sheet.export_dxf", ["path": path]) { shareSheet = url } }
    }

    /// Writes the sheet's bend table (each bend's angle, radius and place on the flat, for the
    /// press brake) as CSV and offers it.
    private func exportBendTable() {
        let folder = FileManager.default.temporaryDirectory.appendingPathComponent("export-\(UUID().uuidString)")
        try? FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        let path = folder.appendingPathComponent("\(title) bends.csv").path
        Task { if let url = await document.export("sheet.export_bend_table", ["format": "csv", "path": path]) { shareSheet = url } }
    }

    /// Exports the design as `ext` and offers the file to share or save.
    private func export(_ ext: String) {
        let folder = FileManager.default.temporaryDirectory.appendingPathComponent("export-\(UUID().uuidString)")
        try? FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        let (command, params) = Interchange.export(ext, name: title, in: folder)
        Task {
            if let url = await document.export(command, params) { shareSheet = url } else { try? FileManager.default.removeItem(at: folder) }
        }
    }

    /// Renders the view as it is with Trigon's path tracer, on this device's GPU.
    private func setLook(_ change: [String: Any], name: String = "Appearance") {
        Task { await document.setLook(change, undo: undo, name: name) }
    }

    private func wireLiveTracer() {
        viewport.onViewportChanged = { [weak liveTracer] in liveTracer?.invalidate() }
        liveTracer.isMoving = { [weak viewport] in viewport?.navigation.isAnimating ?? false }
        liveTracer.onImageShown = { [weak viewport] shown in viewport?.setBackdropOnly(shown) }
        liveTracer.startSession = { [weak viewport] in
            guard workspace == .render, !rendering, !document.scene.isEmpty,
                  let cam = viewport?.renderer?.camera,
                  let points = viewport?.size,
                  let sz = ProgressiveSchedule.viewportSize(points: points, scale: viewport?.renderer?.scale ?? 2),
                  let session = await document.engine.startLiveTrace(camera: cam, width: sz.width, height: sz.height)
            else { return nil }
            return (session, quality.rawValue)
        }
    }

    private func renderView() {
        liveTracer.stop()
        guard var camera = viewport.renderer?.camera else { return }
        let scale = viewport.renderer?.scale ?? 2
        let size = viewport.size * scale
        // The scene's saved render camera when it has one; otherwise the viewport (framed tightly
        // when the whole design is in view, since the viewport leaves room for its glass panels).
        if let saved = document.looks.scene.camera {
            camera = Camera.looking(from: saved.eye, at: saved.target, up: saved.up, fov: saved.fov)
        } else if let (lo, hi) = viewport.framed(document.scene), camera.shows(min: lo, max: hi, size: viewport.size) {
            // The shown bodies' own points, so round parts frame as tightly as square ones.
            let points = shownPoints(limit: 20_000)
            camera = points.isEmpty ? camera.framing(min: lo, max: hi, aspect: size.x / max(size.y, 1))
                : camera.framing(points, aspect: size.x / max(size.y, 1))
        }
        let k = min(1, 2048 / max(size.x, size.y))
        rendering = true
        Task {
            defer { rendering = false }
            do {
                let (url, ms) = try await document.engine.render(camera: camera, width: Int(size.x * k), height: Int(size.y * k), samples: quality.rawValue)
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
                let (pdf, note) = try await document.engine.drawing(ext: "pdf", name: title)
                let dxf = try? await document.engine.drawing(ext: "dxf", name: title).url
                drawing = DrawingResult(pdf: pdf, dxf: dxf, note: note)
            } catch {
                drawing = DrawingResult(pdf: nil, dxf: nil, note: "", error: error.localizedDescription)
            }
        }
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

    var body: some View {
        SheetFrame(title: "Render", detail: result.url == nil ? nil : String(format: "Path traced in %.1f s", result.ms / 1000)) {
            if let url = result.url { ShareLink(item: url) { Image(systemName: "square.and.arrow.up") } }
        } content: {
            if let url = result.url, let image = loadImage(url) {
                image.resizable().scaledToFit()
                    .clipShape(RoundedRectangle(cornerRadius: Theme.Radius.control))
                    .padding(Theme.Space.xxl)
            } else {
                ContentUnavailableView("No render", systemImage: "camera.aperture", description: Text(result.error ?? "The render did not finish."))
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
            HStack(spacing: Theme.Space.xs) {
                TextField(size.label, text: $text)
                    .multilineTextAlignment(.trailing)
                    .onSubmit { apply(text) }
                    #if os(iOS)
                    .keyboardType(.numbersAndPunctuation)
                    #endif
                Text(LengthUnit.shown.symbol).foregroundStyle(Theme.dim)
            }
        }
        .onAppear { text = String(format: "%.2f", LengthUnit.shown.shown(size.value)) }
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
        PanelPane(icon: FeatureIcon.of(feature.kind), title: feature.name, close: close) {
            PanelSection("Inputs") {
                if inputs.isEmpty {
                    EmptyHint(icon: "slider.horizontal.3", title: "No editable values", detail: "This feature has no numeric parameters to change here.")
                }
                ForEach($inputs) { $input in
                    PanelField(input.label) {
                        HStack(spacing: Theme.Space.sm) {
                            TextField(input.label, text: $input.expression)
                                .textFieldStyle(.plain).font(Theme.font(.body, monospacedDigits: true))
                                .multilineTextAlignment(.trailing)
                                .autocorrectionDisabled()
                                .onSubmit { apply(input) }
                                #if os(iOS)
                                .keyboardType(.numbersAndPunctuation)
                                .textInputAutocapitalization(.never)
                                #endif
                                .padding(.horizontal, Theme.Space.md).padding(.vertical, Theme.Space.sm)
                                .background(Theme.field, in: RoundedRectangle(cornerRadius: Theme.Radius.field))
                            Text(input.unit).font(Theme.font(.caption)).foregroundStyle(Theme.dim).frame(width: 28, alignment: .leading)
                        }
                    }
                }
                if let problem = feature.error ?? feature.warning ?? problem {
                    Label(problem, systemImage: "exclamationmark.triangle").foregroundStyle(Theme.danger).font(Theme.font(.body))
                }
            }
        }
        .task(id: "\(feature.id)-\(document.scene.revision)-\(document.units.symbol)") { await load() }
    }

    private func load() async {
        guard let info = try? await document.engine.execute("timeline.inspect", ["feature": feature.name]) as? [String: Any] else { inputs = []; return }
        inputs = (info["inputs"] as? [[String: Any]] ?? []).compactMap { i in
            guard let param = i["param"] as? String else { return nil }
            let shown = document.units.inspected(i["expression"] as? String ?? "", unit: i["unit"] as? String ?? "")
            return Input(id: param, label: i["label"] as? String ?? param, expression: shown.expression, unit: shown.unit)
        }
    }

    private func apply(_ input: Input) {
        let expression = input.unit == document.units.symbol ? document.units.typed(input.expression, unit: "mm") : input.expression
        Task { await document.run("parameters.change", ["name": input.id, "expression": expression], undo: undo) }
    }
}

extension View {
    /// Liquid Glass where the system has it, a material before.
    /// The banner's glass: the panes' graphite tint, so it reads as part of the same chrome.
    @ViewBuilder func glass() -> some View {
        self.glassPane(Theme.paneRadius)
    }
}


#if os(iOS)
import UIKit

/// Hides the navigation bar of the document's navigation controller while the document is open.
struct SystemBarHider: UIViewControllerRepresentable {
    final class Controller: UIViewController {
        override func viewWillAppear(_ animated: Bool) {
            super.viewWillAppear(animated)
            navigationController?.setNavigationBarHidden(true, animated: false)
        }
        override func viewDidAppear(_ animated: Bool) {
            super.viewDidAppear(animated)
            navigationController?.setNavigationBarHidden(true, animated: false)
        }
    }
    func makeUIViewController(context: Context) -> Controller { Controller() }
    func updateUIViewController(_ controller: Controller, context: Context) {
        controller.navigationController?.setNavigationBarHidden(true, animated: false)
    }
}
#endif

/// The top bar's glass: graphite Liquid Glass edge to edge, with a hairline below.
struct TopBarGlass: View {
    var body: some View {
        Group {
            if #available(iOS 26, macOS 26, *) {
                Rectangle().fill(.clear).glassEffect(.regular.tint(Theme.graphite.opacity(0.78)), in: Rectangle())
            } else {
                Rectangle().fill(.ultraThinMaterial).overlay(Theme.graphite.opacity(0.8))
            }
        }
        .overlay(alignment: .bottom) { Rectangle().fill(Theme.border).frame(height: 1) }
    }
}

/// A sheet as the app's panels are: graphite, a compact header with its title, what it
/// offers (Share) and Done, then its content.
struct SheetFrame<Actions: View, Content: View>: View {
    @AppStorage("trigon.appearance") private var appearanceRaw = TrigonAppearance.dark.rawValue
    let title: String
    var detail: String?
    @ViewBuilder var actions: () -> Actions
    @ViewBuilder var content: () -> Content
    @Environment(\.dismiss) private var dismiss

    var body: some View {
        VStack(spacing: Theme.Space.none) {
            HStack(spacing: Theme.Space.panel) {
                VStack(alignment: .leading, spacing: Theme.Space.xxs) {
                    Text(title).font(Theme.font(.heading, weight: .semibold))
                    if let detail { Text(detail).font(Theme.font(.caption)).foregroundStyle(Theme.dim) }
                }
                Spacer()
                actions().font(Theme.font(.heading))
                Button("Done") { dismiss() }
                    .font(Theme.font(.title, weight: .semibold))
                    .padding(.horizontal, Theme.Space.panel).padding(.vertical, Theme.Space.sm)
                    .background(Theme.field, in: Capsule())
                    .keyboardShortcut(.cancelAction)
            }
            .buttonStyle(.plain)
            .padding(.horizontal, Theme.Space.xxl).frame(height: 56)
            Rectangle().fill(Theme.border).frame(height: 1)
            content().frame(maxWidth: .infinity, maxHeight: .infinity)
        }
        .foregroundStyle(Theme.text)
        .background(Theme.graphite)
        .preferredColorScheme((TrigonAppearance(rawValue: appearanceRaw) ?? .dark).scheme)
    }
}

/// A file offered to share from the ribbon.
struct SharedFile: Identifiable {
    let url: URL
    var id: String { url.path }
}

/// Shares a file: the system's share sheet on iPad, a share button on the Mac.
struct ShareSheetView: View {
    let url: URL
    @Environment(\.dismiss) private var dismiss
    var body: some View {
        SheetFrame(title: "Export", detail: url.lastPathComponent) {
            ShareLink(item: url) { Image(systemName: "square.and.arrow.up") }
        } content: {
            VStack(spacing: Theme.Space.xl) {
                Image(systemName: url.pathExtension == "dxf" ? "doc.text" : "doc.richtext").font(Theme.font(.heroGlyph)).foregroundStyle(Theme.dim)
                ShareLink(item: url) { Text("Share \(url.lastPathComponent)").font(Theme.font(.title, weight: .semibold)) }
                    .buttonStyle(.plain)
                    .padding(.horizontal, Theme.Space.xxl).padding(.vertical, Theme.Space.md)
                    .background(Theme.field, in: Capsule())
            }
        }
        .frame(minWidth: 360, minHeight: 240)
    }
}

/// The Measure panel: what is picked, and what it measures.
struct MeasurePanel: View {
    let count: Int
    let rows: [(String, String)]
    var clear: () -> Void
    var close: () -> Void

    var body: some View {
        PanelPane(icon: "tg_measure", title: "Measure", close: close, showFooter: count > 0) {
            PanelSection("Measurements") {
                if count == 0 && rows.isEmpty {
                    EmptyHint(icon: "ruler", title: "Nothing to measure", detail: "Model a part in Design, or tap one or two faces or edges to measure them.")
                } else {
                    Text(count == 0 ? "Measuring the whole design. Tap one or two faces or edges to measure them." : "\(count) picked. A third tap replaces the first.")
                        .font(Theme.font(.caption)).foregroundStyle(Theme.dim)
                    ForEach(Array(rows.enumerated()), id: \.offset) { _, row in
                        HStack {
                            Text(row.0).font(Theme.font(.body)).foregroundStyle(Theme.dim)
                            Spacer()
                            Text(row.1).font(Theme.font(.title, monospacedDigits: true)).textSelection(.enabled)
                        }
                    }
                }
            }
        } footer: {
            Button("Clear", action: clear).font(Theme.font(.body, weight: .semibold)).buttonStyle(.plain)
                .padding(.horizontal, Theme.Space.xl).padding(.vertical, Theme.Space.sm).background(Theme.field, in: Capsule())
        }
    }
}

/// The Section Analysis panel: the plane across X, Y or Z, where along the design, which side.
/// Interference: the pairs of bodies that overlap, and how much (checked again after each change).
struct InterferencePanel: View {
    /// nil while checking.
    let report: InterferenceReport?
    var hasComponents = false
    @Binding var betweenComponents: Bool
    var check: () -> Void
    var close: () -> Void

    var body: some View {
        PanelPane(icon: "tg_interference", title: "Interference", close: close) {
            PanelSection("Overlaps") {
                if hasComponents {
                    Toggle("Between components", isOn: $betweenComponents)
                        .font(Theme.font(.body)).tint(Theme.accent)
                        .onChange(of: betweenComponents) { check() }
                }
                if let report {
                    if let warning = report.warning {
                        Label("Check incomplete", systemImage: "exclamationmark.triangle")
                            .font(Theme.font(.body, weight: .semibold))
                        Text(warning).font(Theme.font(.caption))
                        Button("Try Again", action: check)
                    } else if report.clashes.isEmpty {
                        EmptyHint(icon: "checkmark.circle", title: "No overlaps found",
                                  detail: hasComponents && betweenComponents
                                    ? "Pairs inside each top-level placement were skipped."
                                    : "No shared volume was found among the bodies checked.")
                    }
                    if !report.clashes.isEmpty {
                        ScrollView {
                            VStack(alignment: .leading, spacing: Theme.Space.md) {
                                ForEach(report.clashes) { c in
                                    VStack(alignment: .leading, spacing: Theme.Space.xxs) {
                                        Text(c.title).font(Theme.font(.body, weight: .semibold))
                                        Text(c.detail).font(Theme.font(.caption, monospacedDigits: true)).foregroundStyle(Theme.dim)
                                    }
                                    .frame(maxWidth: .infinity, alignment: .leading)
                                }
                            }
                        }
                        .frame(maxHeight: 380)
                        .fixedSize(horizontal: false, vertical: true)
                        Text("Each overlap is outlined in the viewport.").font(Theme.font(.caption)).foregroundStyle(Theme.dim)
                    }
                } else {
                    HStack(spacing: Theme.Space.md) { ProgressView().controlSize(.small); Text("Checking for overlaps…").font(Theme.font(.body)) }
                }
            }
        }
    }
}

/// Zebra's stripes, Draft's pull direction and angle, or the Curvature Map's radius.
struct AnalysisPanel: View {
    @Binding var analysis: SurfaceAnalysis
    var close: () -> Void

    private var icon: String {
        switch analysis.kind {
        case .zebra: "tg_zebra"
        case .curvature: "tg_curvature_map"
        case .draft: "tg_draft_analysis"
        }
    }

    private var title: String {
        switch analysis.kind {
        case .zebra: "Zebra Analysis"
        case .curvature: "Curvature Map"
        case .draft: "Draft Analysis"
        }
    }

    var body: some View {
        PanelPane(icon: icon, title: title, close: close) {
            PanelSection("Options") {
                if analysis.kind == .zebra {
                    Stepper(value: $analysis.stripes, in: 4...40, step: 2) {
                        Text("\(analysis.stripes) stripes").font(Theme.font(.body))
                    }
                    Text("Stripes that run on across an edge mean the faces join smoothly; a step or a kink means they do not.")
                        .font(Theme.font(.caption)).foregroundStyle(Theme.dim).fixedSize(horizontal: false, vertical: true)
                } else if analysis.kind == .curvature {
                    PanelField("Radius", labelWidth: 64) {
                        HStack(spacing: Theme.Space.md) {
                            TextField("Radius", value: $analysis.radius, format: .number)
                                .textFieldStyle(.plain).font(Theme.font(.body, monospacedDigits: true))
                                #if os(iOS)
                                .keyboardType(.decimalPad)
                                #endif
                            Text("mm").font(Theme.font(.caption)).foregroundStyle(Theme.dim)
                        }
                        .padding(.horizontal, Theme.Space.md).padding(.vertical, Theme.Space.sm)
                        .background(Theme.field, in: RoundedRectangle(cornerRadius: Theme.Radius.field))
                    }
                    Text("Blue is flat; the colour runs through green and yellow to red where a face bends as tightly as this radius or more.")
                        .font(Theme.font(.caption)).foregroundStyle(Theme.dim).fixedSize(horizontal: false, vertical: true)
                } else {
                    PanelField("Pull", labelWidth: 64) {
                        Picker("Pull", selection: $analysis.direction) {
                            ForEach(SurfaceAnalysis.directions, id: \.self) { Text($0).tag($0) }
                        }
                        .labelsHidden().pickerStyle(.segmented)
                    }
                    Stepper(value: $analysis.angle, in: 0...30, step: 0.5) {
                        Text(String(format: "Draft %.1f°", analysis.angle)).font(Theme.font(.body))
                    }
                    Text("Green and red faces release along the pull; yellow ones are steeper than the draft angle.")
                        .font(Theme.font(.caption)).foregroundStyle(Theme.dim).fixedSize(horizontal: false, vertical: true)
                }
            }
        }
    }
}

struct SectionPanel: View {
    @Binding var section: SectionCut
    var close: () -> Void

    var body: some View {
        PanelPane(icon: "tg_section", title: "Section Analysis", close: close) {
            PanelSection("Plane") {
                PanelField("Across", labelWidth: 64) {
                    Picker("Across", selection: $section.axis) {
                        Text("X").tag("X"); Text("Y").tag("Y"); Text("Z").tag("Z")
                    }
                    .labelsHidden().pickerStyle(.segmented)
                }
                PanelField("Where", labelWidth: 64) {
                    HStack(spacing: Theme.Space.md) {
                        Slider(value: $section.at, in: 0...1).tint(Theme.accent)
                        Text(String(format: "%.0f%%", section.at * 100)).font(Theme.font(.caption, monospacedDigits: true)).foregroundStyle(Theme.dim).frame(width: 38)
                    }
                }
                Toggle("Flip side", isOn: $section.flip).font(Theme.font(.body)).tint(Theme.accent)
                Text("A view of the inside: the design itself is unchanged.").font(Theme.font(.caption)).foregroundStyle(Theme.dim)
            }
        }
    }
}

/// What the sketch panel offers for the selected curves: constraints and a dimension, a
/// pattern, or moving, scaling and copying.
enum SketchSelectionMode: String, CaseIterable {
    case constrain = "Constrain", pattern = "Pattern", move = "Move"
}


/// The view cube, redrawn as the camera turns without redrawing the rest of the screen.
struct CubeHost: View {
    @ObservedObject var pose: CubePose
    var pick: (SIMD3<Int>) -> Void
    var home: () -> Void
    var dragBegan: () -> Void
    var dragged: (CGSize) -> Void
    var dragEnded: () -> Void
    var body: some View {
        ViewCube(axes: pose.axes, pick: pick, home: home, dragBegan: dragBegan, dragged: dragged, dragEnded: dragEnded)
    }
}

/// The shape's size while it is drawn, by the finger (above and right of it, clear of a
/// fingertip).
struct LiveSize: View {
    @ObservedObject var label: LiveLabel
    var body: some View {
        if let live = label.value {
            Text(live.text)
                .font(Theme.font(.body, weight: .semibold, monospacedDigits: true))
                .padding(.horizontal, Theme.Space.md).padding(.vertical, Theme.Space.xs)
                .glassPane(Theme.Radius.chip)
                .fixedSize()
                .position(x: live.at.x + 56, y: live.at.y - 34)
                .allowsHitTesting(false)
                .accessibilityLabel("Size \(live.text)")
        }
    }
}

/// The list a finger held on the model opens, by the finger: each body under it, nearest
/// first. A row's name picks the whole body; its Face button the face the finger was on.
/// Touching a row lights what it is about; anywhere else closes the list.
struct HoldMenuLayer: View {
    @ObservedObject var viewport: ViewportModel
    let names: [Int: String]
    @Environment(\.accessibilityReduceMotion) private var reduceMotion

    var body: some View {
        GeometryReader { geo in
            if let menu = viewport.holdMenu {
                ZStack(alignment: .topLeading) {
                    Color.black.opacity(0.001)
                        .contentShape(Rectangle())
                        .onTapGesture { viewport.holdMenu = nil; viewport.preview(nil) }
                    list(menu)
                        .frame(width: Self.width)
                        .position(Self.place(menu.at, rows: menu.picks.count, in: geo.size))
                }
                .transition(Theme.Motion.menuTransition(reduceMotion: reduceMotion))
            }
        }
        .trigonAnimation(value: viewport.holdMenu)
    }

    static let width: CGFloat = 240
    static let rowHeight: CGFloat = 44

    /// Beside the finger (right, else left), kept on screen.
    static func place(_ at: SIMD2<Double>, rows: Int, in size: CGSize) -> CGPoint {
        let h = CGFloat(min(rows, 6)) * rowHeight + 36
        let right = CGFloat(at.x) + 28 + width / 2
        let x = right + width / 2 < size.width - 8 ? right : CGFloat(at.x) - 28 - width / 2
        let y = min(max(CGFloat(at.y), h / 2 + 8), size.height - h / 2 - 8)
        return CGPoint(x: max(width / 2 + 8, x), y: y)
    }

    private func list(_ menu: ViewportModel.HoldMenu) -> some View {
        VStack(alignment: .leading, spacing: Theme.Space.none) {
            SectionCaption("Under your finger").padding(.horizontal, Theme.Space.xl).padding(.top, Theme.Space.lg).padding(.bottom, Theme.Space.xs)
            ScrollView {
                VStack(spacing: Theme.Space.none) {
                    ForEach(Array(menu.picks.enumerated()), id: \.offset) { i, pick in
                        row(pick, depth: i)
                    }
                }
            }
            .frame(maxHeight: CGFloat(min(menu.picks.count, 6)) * Self.rowHeight)
        }
        .padding(.bottom, Theme.Space.sm)
        .glassPane(Theme.paneRadius)
    }

    private func row(_ pick: Pick, depth: Int) -> some View {
        let name = names[pick.body] ?? "Body \(pick.body)"
        return HStack(spacing: Theme.Space.md) {
            Button {
                viewport.choose(pick.wholeBody)
            } label: {
                HStack(spacing: Theme.Space.md) {
                    Image("tg_body").resizable().frame(width: 16, height: 16).foregroundStyle(Theme.dim)
                    Text(name).font(Theme.font(.title)).lineLimit(1)
                    Spacer(minLength: 0)
                }
                .frame(height: Self.rowHeight)
                .contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            .accessibilityLabel(depth == 0 ? "\(name), in front" : "\(name), behind")
            Button("Face") { viewport.choose(pick) }
                .font(Theme.font(.body, weight: .medium))
                .padding(.horizontal, Theme.Space.lg).frame(height: 30)
                .background(Theme.field, in: RoundedRectangle(cornerRadius: Theme.chipRadius))
                .buttonStyle(.plain)
                .accessibilityLabel("The face of \(name)")
        }
        .padding(.horizontal, Theme.Space.xl)
        .onHover { inside in viewport.preview(inside ? pick : nil) }
        .simultaneousGesture(DragGesture(minimumDistance: 0).onChanged { _ in viewport.preview(pick) })
    }
}

/// The press-and-hold command ring: the commands used most, round the finger where it was
/// held on empty space; a tap opens one, a tap elsewhere closes the ring.
struct CommandRing: View {
    @ObservedObject var viewport: ViewportModel
    var open: (ModelCommand) -> Void
    @Environment(\.accessibilityReduceMotion) private var reduceMotion

    var body: some View {
        GeometryReader { geo in
            if let at = viewport.ring {
                let tools = MarkingMenu.sketchTools(threeD: viewport.sketch?.threeD == true)
                let commands = MarkingMenu.commands
                let sketching = viewport.isSketching
                let count = sketching ? tools.count : commands.count
                let slots = MarkingMenu.quickSlots(count: count, at: CGPoint(x: at.x, y: at.y), in: geo.size)
                ZStack(alignment: .topLeading) {
                    Color.black.opacity(0.18)
                        .contentShape(Rectangle())
                        .onTapGesture { viewport.ring = nil }
                    if sketching, viewport.drawing.hasDraftPoint {
                        let top = slots[0], bottom = slots[count / 2]
                        Button {
                            viewport.ring = nil
                            viewport.backOnePoint()
                        } label: {
                            VStack(spacing: Theme.Space.xxs) {
                                Image(systemName: "delete.left").font(Theme.font(.display))
                                Text("Back").font(Theme.font(.caption, weight: .medium))
                            }
                            .frame(width: MarkingMenu.tile.width, height: MarkingMenu.tile.height)
                            .glassPane(Theme.controlRadius)
                            .contentShape(Rectangle())
                        }
                        .buttonStyle(RibbonButtonStyle())
                        .accessibilityLabel("Remove last unfinished point")
                        .position(x: top.x, y: (top.y + bottom.y) / 2)
                    }
                    ForEach(0..<count, id: \.self) { i in
                        let tool = sketching ? tools[i] : nil
                        let name = tool?.rawValue ?? commands[i].rawValue
                        let selected = tool == viewport.drawing.tool
                        Button {
                            viewport.ring = nil
                            if let tool {
                                if !selected {
                                    viewport.drawing.tool = tool
                                    viewport.endShape()
                                }
                            } else {
                                open(commands[i])
                            }
                        } label: {
                            VStack(spacing: Theme.Space.xxs) {
                                SCIcon(name: tool?.icon ?? commands[i].spec.icon, size: Theme.Icon.tile)
                                Text(name).font(Theme.font(.caption, weight: .medium)).lineLimit(1).minimumScaleFactor(0.75)
                            }
                            .frame(width: MarkingMenu.tile.width, height: MarkingMenu.tile.height)
                            .background(selected ? Theme.text.opacity(0.14) : .clear, in: RoundedRectangle(cornerRadius: Theme.controlRadius))
                            .glassPane(Theme.controlRadius)
                            .contentShape(Rectangle())
                        }
                        .buttonStyle(RibbonButtonStyle())
                        .position(slots[i])
                        .accessibilityLabel(name)
                        .accessibilityAddTraits(selected ? .isSelected : [])
                    }
                }
                .transition(Theme.Motion.menuTransition(reduceMotion: reduceMotion))
            }
        }
        .trigonAnimation(value: viewport.ring)
        .foregroundStyle(Theme.text)
    }
}

/// A sketch's constraints marked on it (H, V, ∥, ⊥, =…) and its dimensions' values, as Fusion
/// draws them; they follow the view. Touches pass through to the sketch.
struct ConstraintLayer: View {
    @ObservedObject var marks: ConstraintMarks
    /// A mark tapped: a dimension to change, a relation to remove.
    var tapped: (ConstraintMark) -> Void = { _ in }
    var body: some View {
        ZStack(alignment: .topLeading) {
            ForEach(marks.placed) { m in
                Button { tapped(m.mark) } label: { badge(m) }
                    .buttonStyle(.plain)
                    .position(x: m.at.x, y: m.at.y)
                    .accessibilityLabel(m.dimension ? "\(m.mark.title) \(m.text)" : "\(m.mark.title) constraint")
            }
        }
    }

    private func badge(_ m: ConstraintMarks.Placed) -> some View {
                Text(m.text)
                    .font(m.dimension ? Theme.font(.body, weight: .semibold, monospacedDigits: true) : Theme.font(.footnote, weight: .bold))
                    .foregroundStyle(m.dimension ? Theme.text : Theme.graphite)
                    .padding(.horizontal, m.dimension ? Theme.Space.sm : Theme.Space.xs).frame(minWidth: 18, minHeight: 18)
                    .background(m.dimension ? AnyShapeStyle(Theme.field) : AnyShapeStyle(Theme.text.opacity(0.85)),
                                in: RoundedRectangle(cornerRadius: Theme.Radius.field))
                    .fixedSize()
                    // A finger-sized target round a small mark.
                    .padding(Theme.Space.md)
                    .contentShape(Rectangle())
    }
}

private struct AssemblyCSV: FileDocument {
    static let readableContentTypes: [UTType] = [.commaSeparatedText]
    let data: Data

    init(data: Data) { self.data = data }

    init(configuration: ReadConfiguration) throws {
        guard let bytes = configuration.file.regularFileContents else { throw CocoaError(.fileReadCorruptFile) }
        data = bytes
    }

    func fileWrapper(configuration: WriteConfiguration) throws -> FileWrapper {
        FileWrapper(regularFileWithContents: data)
    }
}

private struct MakeLocalButton: View {
    let source: AssemblySource
    let apply: () -> Void
    @State private var confirming = false

    var body: some View {
        Button("Make Local…") { confirming = true }
            .buttonStyle(.bordered)
            .disabled(source.needsUpdate)
            .confirmationDialog("Make all placements of \(source.name) local?",
                                isPresented: $confirming, titleVisibility: .visible) {
                Button("Make Local", role: .destructive, action: apply)
            } message: {
                Text("All placements will stop receiving updates. Movable placements lose their joints and return to the saved pose. Trigon copies history when possible and otherwise keeps the geometry. You can undo this change.")
            }
    }
}

private struct PlacementJoints: View {
    let placement: Occurrence
    let movable: Bool
    let enabled: Bool
    let change: () -> Void
    @State private var confirming = false

    var body: some View {
        LabeledContent(placement.name) {
            Button(movable ? "Make Rigid…" : "Make Movable…") { confirming = true }
                .buttonStyle(.bordered)
                .disabled(!enabled)
                .confirmationDialog(movable ? "Make \(placement.name) rigid?" : "Make \(placement.name) movable?",
                                    isPresented: $confirming, titleVisibility: .visible) {
                    Button(movable ? "Make Rigid" : "Make Movable", action: change)
                } message: {
                    Text(movable ? "This placement loses its local joints and returns to the saved pose. You can undo this change."
                                 : "Trigon will read the saved design and add its joints to this placement.")
                }
        }
    }
}

private struct PlacementOffsetSheet: View {
    let edit: PlacementEdit
    let references: [Occurrence]
    let units: LengthUnit
    let apply: (AssemblyPlacement) -> Void
    @Environment(\.dismiss) private var dismiss
    @State private var offset = AssemblyPlacement()
    #if os(iOS)
    @State private var stepIndex = 1

    private func stepButton(_ i: Int, label: String, forward: Bool) -> some View {
        let step = AssemblyPlacement.steps(units)[stepIndex]
        let next = offset.stepped(i, by: forward ? step : -step)
        return Button {
            axis = nil
            if let next { offset.offsets[i] = next }
        } label: {
            Image(systemName: forward ? "plus" : "minus")
                .frame(width: 44, height: 44).contentShape(Rectangle())
        }
        .buttonStyle(.borderless)
        .disabled(next == nil)
        .accessibilityLabel("\(forward ? "Increase" : "Decrease") \(label) by \(step.description) \(units.symbol)")
    }
    #endif
    @FocusState private var axis: Int?

    @ViewBuilder private var manualRotation: some View {
        Picker("Angle", selection: $offset.turnDegrees) {
            ForEach([0, -90, 90, 180], id: \.self) { Text("\($0)°").tag(Optional($0)) }
            Text("Custom").tag(Int?.none)
        }
        .pickerStyle(.segmented)
        if offset.turnDegrees == nil {
            LabeledContent("Degrees") {
                TextField("e.g. −22.5", text: $offset.customDegrees)
                    .focused($axis, equals: 4)
                    .multilineTextAlignment(.trailing)
                    .accessibilityLabel("Rotation in degrees")
                    #if os(iOS)
                    .keyboardType(.numbersAndPunctuation)
                    .frame(minHeight: 44)
                    #endif
            }
            if offset.rotationDegrees == nil {
                Text("Enter an angle greater than −360° and less than 360°.")
                    .foregroundStyle(Theme.dim)
            }
        }
        if offset.rotationDegrees != 0 {
            if !offset.absolute, !references.isEmpty {
                Menu {
                    Button("This placement") { offset.pivotReference = nil }
                    ForEach(references) { reference in
                        Button(reference.name) { offset.pivotReference = reference }
                    }
                } label: {
                    LabeledContent("Pivot", value: offset.pivotReference?.name ?? "This placement")
                }
                Text("Turn about the chosen placement’s origin, then apply the offset.")
                    .font(Theme.font(.caption)).foregroundStyle(Theme.dim)
            } else {
                Text("Turn about this placement’s origin.")
                    .font(Theme.font(.caption)).foregroundStyle(Theme.dim)
            }
            if edit.source.placementAxes != nil {
                Picker("Rotation axes", selection: $offset.turnInPlacementAxes) {
                    Text("Parent axes").tag(false)
                    Text("Placement axes").tag(true)
                }
                .pickerStyle(.segmented)
            }
            Picker("Rotation axis", selection: $offset.turnAxis) {
                Text("X").tag(0)
                Text("Y").tag(1)
                Text("Z").tag(2)
            }
            .pickerStyle(.segmented)
            Text(offset.turnInPlacementAxes
                 ? "Turn around the selected placement’s original axis through the pivot, then move."
                 : "Rotate first, then move. Set the angle to 0° to move until contact.")
                .font(Theme.font(.caption)).foregroundStyle(Theme.dim)
        }
    }

    var body: some View {
        NavigationStack {
            Form {
                Section {
                    Text(edit.source.name).font(Theme.font(.body, weight: .semibold))
                    if edit.source.origin != nil {
                        Picker("Coordinates", selection: Binding(
                            get: { offset.absolute },
                            set: { offset.setAbsolute($0, for: edit.source, units: units) }
                        )) {
                            Text("Offset").tag(false)
                            Text("Position").tag(true)
                        }
                        .pickerStyle(.segmented)
                    }
                    if !offset.absolute, edit.source.placementAxes != nil {
                        Picker("Offset axes", selection: $offset.usePlacementAxes) {
                            Text("Parent axes").tag(false)
                            Text("Placement axes").tag(true)
                        }
                        .pickerStyle(.segmented)
                    }
                    if offset.absolute {
                        Text("Enter the placement origin in its parent’s coordinates.")
                    } else if offset.usePlacementAxes {
                        Text("Offsets follow the placement’s axes as they were before this edit.")
                    } else {
                        Text("Enter an offset along the parent’s axes.")
                    }
                    Text(edit.action == .move ? "The source file stays unchanged." : "The copy shares the saved design.")
                        .foregroundStyle(Theme.dim)
                }
                if edit.action == .move {
                    Section {
                        Toggle("Move until contact", isOn: $offset.untilContact)
                            .disabled(offset.orientationReference != nil || offset.rotationDegrees != 0)
                        if offset.untilContact {
                            LabeledContent("Clearance (\(units.symbol))") {
                                TextField("0", text: $offset.clearance)
                                    .focused($axis, equals: 3)
                                    .accessibilityLabel("Clearance in \(units.symbol)")
                                    .multilineTextAlignment(.trailing)
                                    #if os(iOS)
                                    .keyboardType(.decimalPad)
                                    .frame(minHeight: 44)
                                    #endif
                            }
                            Text("The move stops at contact or at the requested destination. Existing overlaps and unchecked bodies won’t stop it.")
                                .font(Theme.font(.caption)).foregroundStyle(Theme.dim)
                            if offset.clearanceMM(units) == nil {
                                Text("Enter a clearance from zero to \(units.format(1_000_000)).")
                            }
                        }
                    }
                }
                if edit.action == .move, !offset.untilContact, edit.source.origin != nil {
                    Section("Rotate") {
                        let matches = references.filter { edit.turnToMatch($0) != nil }
                        if !matches.isEmpty || offset.orientationReference != nil {
                            Menu {
                                Button("Set angle") { offset.orientationReference = nil }
                                ForEach(matches) { other in
                                    Button(other.name) { offset.orientationReference = other }
                                }
                            } label: {
                                LabeledContent("Match orientation", value: offset.orientationReference?.name ?? "Set angle")
                            }
                        }
                        if offset.orientationReference != nil {
                            Text("Match the other placement’s axes about this origin, then move. No joint is added.")
                                .font(Theme.font(.caption)).foregroundStyle(Theme.dim)
                        } else {
                            manualRotation
                        }
                    }
                }
                let coordinates = offset.absolute ? "Position" : (offset.untilContact ? "Maximum offset" : "Offset")
                Section("\(coordinates) (\(units.symbol))") {
                    #if os(iOS)
                    Picker("Step size", selection: $stepIndex) {
                        ForEach(Array(AssemblyPlacement.steps(units).enumerated()), id: \.offset) { index, step in
                            Text("\(step.description) \(units.symbol)").tag(index)
                        }
                    }
                    .pickerStyle(.segmented)
                    #endif
                    ForEach(0..<3, id: \.self) { i in
                        let label = ["X", "Y", "Z"][i]
                        LabeledContent(label) {
                            TextField("0", text: $offset.offsets[i])
                                .focused($axis, equals: i)
                                .multilineTextAlignment(.trailing)
                                .accessibilityLabel("\(label) \(coordinates.lowercased()) in \(units.symbol)")
                                #if os(iOS)
                                .keyboardType(.numbersAndPunctuation)
                                .frame(minHeight: 44)
                                #endif
                            #if os(iOS)
                            HStack(spacing: Theme.Space.xxs) {
                                stepButton(i, label: label, forward: false)
                                stepButton(i, label: label, forward: true)
                            }
                            #endif
                        }
                    }
                    if !references.isEmpty, offset.absolute || (!offset.usePlacementAxes && (offset.orientationReference != nil || offset.pivotReference == nil || offset.rotationDegrees == 0)) {
                        Menu("Match, Align or Space", systemImage: "scope") {
                            ForEach(references) { reference in
                                if let origin = reference.origin {
                                    Menu(reference.name) {
                                        ForEach(0..<3, id: \.self) { i in
                                            Button("\(["X", "Y", "Z"][i])  \(units.format(origin[i]))") {
                                                axis = nil
                                                offset.match(i, of: reference, for: edit.source, units: units)
                                            }
                                        }
                                        Section("Space origins") {
                                            Button("Halfway to this placement") {
                                                axis = nil
                                                offset.space(.halfway, toward: reference, from: edit.source, units: units)
                                            }
                                            Button("One equal step beyond") {
                                                axis = nil
                                                offset.space(.beyond, toward: reference, from: edit.source, units: units)
                                            }
                                        }
                                        Section("Align origins along") {
                                            ForEach(0..<3, id: \.self) { i in
                                                Button("Parent \(["X", "Y", "Z"][i]) axis") {
                                                    axis = nil
                                                    offset.align(along: i, with: reference, for: edit.source, units: units)
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                        }
                        Text("Match one coordinate, align two or set all three from the spacing between origins. No joint is added.")
                            .font(Theme.font(.caption)).foregroundStyle(Theme.dim)
                    }
                    let delta = offset.parentTranslation(units, for: edit.source)
                    if delta == nil {
                        Text("Enter a number for each axis.").foregroundStyle(Theme.dim)
                    } else if offset.orientationReference == nil, offset.rotationDegrees == 0, delta?.allSatisfy({ $0 == 0 }) == true {
                        Text(edit.action == .move ? "Choose a different position to move this placement."
                             : "Choose a different position to avoid placing the copy directly on the original.")
                            .foregroundStyle(Theme.dim)
                    }
                }
            }
            .formStyle(.grouped)
            .navigationTitle(edit.action == .move ? "Move Placement" : "Duplicate Placement")
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button("Cancel") { dismiss() }.keyboardShortcut(.cancelAction)
                }
                ToolbarItem(placement: .confirmationAction) {
                    Button(edit.action == .move ? "Move" : "Duplicate") {
                        dismiss()
                        apply(offset)
                    }
                    .keyboardShortcut(.defaultAction)
                    .disabled(edit.command(offset, units: units) == nil)
                }
            }
        }
        #if os(macOS)
        .frame(minWidth: 380, minHeight: edit.action == .move ? 500 : 360)
        .onAppear { axis = 0 }
        #endif
    }
}

/// Inspect the assembly on demand. Opening a document alone never refreshes its sources.
private struct AssemblySheet: View {
    @ObservedObject var document: TrigonDocument
    let title: String
    let undo: UndoManager?
    let inspect: (Bool) -> Void
    @Environment(\.dismiss) private var dismiss
    #if os(macOS)
    @Environment(\.openDocument) private var openDocument
    #endif
    @State private var placement = AssemblyPlacement()
    @State private var picking = false
    @State private var placementEdit: PlacementEdit?
    @State private var replacing: (component: Int, occurrence: Int?)?
    @State private var working = false
    @State private var links: [AssemblySource] = []
    @State private var skipped: Set<Int> = []
    @State private var parts: [AssemblyPart] = []
    @State private var bomOptions = AssemblyBOMOptions()
    @State private var bomError: String?
    @State private var bomWarning: String?
    @State private var csv: AssemblyCSV?
    @State private var exporting = false
    @State private var feedback: String?

    var body: some View {
        NavigationStack {
            Form {
                Section("Place a linked design") {
                    HStack {
                        ForEach(0..<3, id: \.self) { i in
                            Text(["X", "Y", "Z"][i])
                            TextField("0", text: $placement.offsets[i])
                                .textFieldStyle(.roundedBorder)
                                .accessibilityLabel(["X offset", "Y offset", "Z offset"][i])
                        }
                        Text(document.units.symbol)
                    }
                    Toggle("Keep joints movable", isOn: $placement.flexible)
                    Button("Choose Design…", systemImage: "plus.square.on.square") {
                        replacing = nil
                        picking = true
                    }
                    .disabled(placement.translation(document.units) == nil)
                }
                Section("Linked designs") {
                    if working {
                        ProgressView("Reading assembly…")
                    } else {
                        let changed = AssemblySource.updateIDs(links, excluding: skipped)
                        HStack {
                            Button("Check for Changes") { Task { await checkSources() } }
                            Button(skipped.isEmpty ? "Update Changed (\(changed.count))" : "Update Selected (\(changed.count))") {
                                Task { await update(["components": changed]) }
                            }
                            .disabled(changed.isEmpty)
                        }.buttonStyle(.bordered)
                    }
                    if let feedback { Text(feedback).font(Theme.font(.body)) }
                    if !working && links.isEmpty && feedback == nil { Text("No linked designs").foregroundStyle(Theme.dim) }
                    ForEach(links) { link in
                        VStack(alignment: .leading, spacing: Theme.Space.sm) {
                            Text(link.name).font(Theme.font(.body, weight: .semibold))
                            Text(link.path).font(Theme.font(.caption)).foregroundStyle(Theme.dim)
                            if link.needsUpdate {
                                Toggle("Include in update", isOn: Binding(
                                    get: { !skipped.contains(link.id) },
                                    set: { include in
                                        if include { skipped.remove(link.id) }
                                        else { skipped.insert(link.id) }
                                    }
                                ))
                                .accessibilityLabel("Include \(link.name) in update")
                            }
                            Text(link.status).font(Theme.font(.body))
                            HStack {
                                #if os(macOS)
                                if let url = link.sourceURL {
                                    Button("Open Source") { Task { await openSource(url) } }
                                        .help(url.path)
                                }
                                #endif
                                Button("Update") { Task { await update(["component": link.id]) } }
                                Button("Relink…") { replacing = (link.id, nil); picking = true }
                            }.buttonStyle(.bordered)
                            MakeLocalButton(source: link) {
                                Task { await makeLocal(link) }
                            }
                            if let movable = link.movableIDs {
                                let copies = document.occurrences.filter { $0.component == link.id }
                                if !copies.isEmpty {
                                    DisclosureGroup("Placements (\(movable.count) of \(copies.count) movable)") {
                                        if copies.count > 1 {
                                            Text("Replacing one placement keeps its position and starts the new design rigid. Other copies stay linked to this design.")
                                                .font(Theme.font(.caption)).foregroundStyle(Theme.dim)
                                        }
                                        ForEach(copies) { copy in
                                            let moving = movable.contains(copy.id)
                                            PlacementJoints(placement: copy, movable: moving,
                                                            enabled: link.jointMode(copy, movable: !moving) != nil) {
                                                Task { await changeJoints(link, copy, movable: !moving) }
                                            }
                                            ViewThatFits(in: .horizontal) {
                                                HStack { placementActions(copy, link, copies.count) }
                                                VStack(alignment: .leading) { placementActions(copy, link, copies.count) }
                                            }
                                            .buttonStyle(.bordered)
                                            #if os(iOS)
                                            .controlSize(.large)
                                            #endif
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
                if !document.occurrences.isEmpty {
                    Section("Interference") {
                        if document.occurrences.count > 1 {
                            Button("Check Between Components") { dismiss(); inspect(true) }
                        }
                        Button("Check All Bodies") { dismiss(); inspect(false) }
                    }
                    Section("Bill of materials") {
                        Picker("View", selection: Binding(get: { bomOptions.levels }, set: { levels in
                            var next = bomOptions
                            next.levels = levels
                            Task { await changeView(next) }
                        })) {
                            Text("Flat").tag("flat")
                            Text("Top level").tag("top")
                            Text("All levels").tag("all")
                        }
                        Toggle("Include suppressed parts", isOn: Binding(get: { bomOptions.includeSuppressed }, set: { include in
                            var next = bomOptions
                            next.includeSuppressed = include
                            Task { await changeView(next) }
                        }))
                        if bomOptions.includeSuppressed {
                            Text("The list and CSV count suppressed parts. The assembly stays unchanged.")
                                .font(Theme.font(.caption)).foregroundStyle(Theme.dim)
                        }
                        if let bomWarning {
                            Label(bomWarning, systemImage: "exclamationmark.triangle")
                                .font(Theme.font(.body))
                                .fixedSize(horizontal: false, vertical: true)
                            Text("Choose Update beside the named design, even if it says Up to date.")
                                .foregroundStyle(Theme.dim)
                        }
                        if let bomError { Text(bomError).font(Theme.font(.body)) }
                        else if !working && parts.isEmpty {
                            Text("No parts to list").foregroundStyle(Theme.dim)
                        }
                        ForEach(parts.indices, id: \.self) { i in
                            let part = parts[i]
                            LabeledContent {
                                Text(part.quantityText).monospacedDigit().layoutPriority(1)
                            } label: {
                                HStack {
                                    Text(part.item).monospacedDigit().foregroundStyle(Theme.dim)
                                    Text(part.name)
                                }
                            }
                        }
                        Button("Export CSV…", systemImage: "square.and.arrow.up") {
                            Task { await exportParts() }
                        }
                        .disabled(parts.isEmpty)
                    }
                }
            }
            .formStyle(.grouped)
            .disabled(working)
            .navigationTitle("Assembly")
            .toolbar {
                ToolbarItem(placement: .confirmationAction) {
                    Button("Done") { dismiss() }.disabled(working)
                }
            }
        }
        #if os(macOS)
        .frame(minWidth: 450, minHeight: 480)
        #endif
        .sheet(item: $placementEdit) { edit in
            PlacementOffsetSheet(edit: edit, references: document.occurrences.filter(edit.source.canMatch), units: document.units) { offset in
                Task { await applyOffset(edit, offset) }
            }
        }
        .task { await checkSources() }
        .fileExporter(isPresented: $exporting, document: csv, contentType: .commaSeparatedText,
                      defaultFilename: "\(title) BOM") { result in
            csv = nil
            if case .failure(let error) = result { bomError = error.localizedDescription }
        }
        .fileImporter(isPresented: $picking, allowedContentTypes: Interchange.designExtensions.compactMap { UTType(filenameExtension: $0) }) { result in
            guard case .success(let url) = result else { return }
            let target = replacing
            Task {
                working = true
                defer { working = false }
                await document.linkDesign(url, placement: placement, replacing: target?.component,
                                          occurrence: target?.occurrence, undo: undo)
                feedback = document.message
                await reload()
            }
        }
    }

    #if os(macOS)
    private func openSource(_ url: URL) async {
        guard !working else { return }
        working = true
        defer { working = false }
        do {
            try await openDocument(at: url)
            dismiss()
        } catch {
            feedback = "Couldn’t open \(url.lastPathComponent). \(error.localizedDescription)"
        }
    }
    #endif

    @ViewBuilder
    private func placementActions(_ copy: Occurrence, _ link: AssemblySource, _ count: Int) -> some View {
        Button(copy.grounded ? "Unground" : "Ground", systemImage: copy.grounded ? "pin.slash" : "pin") {
            Task { await toggleGround(copy) }
        }
        .accessibilityLabel(copy.grounded ? "Unground \(copy.name)" : "Ground \(copy.name)")
        if !copy.grounded {
            Button("Move…", systemImage: "move.3d") { placementEdit = PlacementEdit(source: copy, action: .move) }
                .accessibilityLabel("Move \(copy.name)")
        }
        Button("Duplicate…", systemImage: "plus.square.on.square") { placementEdit = PlacementEdit(source: copy, action: .duplicate) }
            .accessibilityLabel("Duplicate \(copy.name)")
        if count > 1 {
            Button("Replace This Placement…") {
                replacing = (link.id, copy.id)
                picking = true
            }
            .accessibilityLabel("Replace \(copy.name)")
        }
    }

    private func toggleGround(_ copy: Occurrence) async {
        guard !working, document.occurrences.contains(copy) else { return }
        working = true
        defer { working = false }
        let (command, params) = copy.placementGroundCommand
        let result = await document.run(command, params, undo: undo)
        feedback = document.message ?? AssemblySource.linkWarnings(result)
        await reload()
    }

    private func applyOffset(_ edit: PlacementEdit, _ offset: AssemblyPlacement) async {
        guard !working else { return }
        guard document.occurrences.contains(edit.source),
              offset.orientationReference.map({ document.occurrences.contains($0) }) ?? true,
              let (command, params) = edit.command(offset, units: document.units) else {
            feedback = "Check the placement and offset before applying the change."
            return
        }
        working = true
        defer { working = false }
        let result = await document.run(command, params, undo: undo)
        feedback = document.message ?? edit.feedback(result, units: document.units, untilContact: offset.untilContact)
        await reload()
    }

    private func checkSources() async {
        guard !working else { return }
        working = true
        defer { working = false }
        feedback = nil
        await reload()
    }

    private func changeView(_ view: AssemblyBOMOptions) async {
        guard !working, view != bomOptions else { return }
        working = true
        bomError = nil
        defer { working = false }
        guard let bom = await document.query("assembly.bom", view.parameters()) else {
            bomError = "Couldn’t load the bill of materials."
            return
        }
        bomOptions = view
        bomWarning = AssemblySource.linkWarnings(bom)
        parts = AssemblyPart.list(bom)
    }

    private func exportParts() async {
        guard !working, !parts.isEmpty else { return }
        working = true
        bomError = nil
        defer { working = false }
        let file = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString + ".csv")
        defer { try? FileManager.default.removeItem(at: file) }
        guard let url = await document.export("assembly.bom", bomOptions.parameters(csv: file)) else {
            bomError = document.message ?? "Couldn’t export the bill of materials."
            return
        }
        do {
            csv = try AssemblyCSV(data: Data(contentsOf: url))
            exporting = true
        } catch {
            bomError = error.localizedDescription
        }
    }

    private func reload() async {
        let sources = await document.query("component.links")
        let bom = await document.query("assembly.bom", bomOptions.parameters())
        bomWarning = AssemblySource.linkWarnings(bom)
        bomError = bom == nil ? "Couldn’t load the bill of materials." : nil
        links = AssemblySource.list(sources)
        skipped.formIntersection(links.filter(\.needsUpdate).map(\.id))
        parts = document.occurrences.isEmpty ? [] : AssemblyPart.list(bom)
        if sources == nil || bom == nil {
            feedback = [feedback, "Couldn’t read the complete assembly."].compactMap { $0 }.joined(separator: "\n")
        }
    }

    private func makeLocal(_ link: AssemblySource) async {
        guard !working else { return }
        working = true
        defer { working = false }
        // Break Link may read source history. Check again after the confirmation dialog.
        let sources = AssemblySource.list(await document.query("component.links"))
        guard let source = sources.first(where: { $0.id == link.id && $0.path == link.path }),
              !source.needsUpdate else {
            feedback = "Check the linked design and resolve pending updates before making it local."
            await reload()
            return
        }
        let result = await document.run("component.break_link", ["component": source.id], undo: undo)
        feedback = document.message ?? AssemblySource.localFeedback(result)
        await reload()
    }

    private func changeJoints(_ link: AssemblySource, _ copy: Occurrence, movable: Bool) async {
        guard !working else { return }
        working = true
        defer { working = false }
        // The source may have changed while the sheet was open. Never implicitly accept a pending edit.
        let sources = movable ? AssemblySource.list(await document.query("component.links")) : links
        guard let source = sources.first(where: { $0.id == link.id && $0.path == link.path }),
              let params = source.jointMode(copy, movable: movable) else {
            feedback = "Check the linked design and resolve any pending updates before changing its joints."
            await reload()
            return
        }
        let result = await document.run("component.link_mode", params, undo: undo)
        feedback = document.message ?? AssemblySource.linkWarnings(result)
        await reload()
    }

    private func update(_ params: [String: Any]) async {
        guard !working else { return }
        working = true
        defer { working = false }
        feedback = nil
        let answer = await document.run("component.update_links", params, undo: undo)
        feedback = document.message ?? AssemblySource.updateFeedback(answer)
        await reload()
    }
}
