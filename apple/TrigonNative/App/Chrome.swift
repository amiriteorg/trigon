import SwiftUI

/// Trigon's vector command icon at an optical size from `Theme.Icon`.
struct SCIcon: View {
    let name: String
    var size: CGFloat = Theme.Icon.ribbon
    var body: some View {
        Image(name).resizable().interpolation(.high).scaledToFit().frame(width: size, height: size)
    }
}

// MARK: Application bar

/// The bar across the top, as SolidCraft's and Fusion's: the app's mark and name at the far
/// left, Home, File, Undo and Redo, the document's name in the middle and Search on the right.
struct AppBar: View {
    let title: String
    /// Renames the document (nil: it has no file yet); throws why a name can't be used.
    var rename: ((String) async throws -> Void)?
    var onUndo: () -> Void
    var onRedo: () -> Void
    var canUndo: Bool
    var canRedo: Bool
    /// What each undo and redo step is, latest first; and going back or forward that many.
    var undoLabels: [String] = []
    var redoLabels: [String] = []
    var undoSteps: (Int) -> Void = { _ in }
    var redoSteps: (Int) -> Void = { _ in }
    var fileMenu: AnyView
    /// The file could not be opened: what is done here is not saved to it.
    var notSaved = false
    @Binding var search: String
    @Environment(\.dismiss) private var dismiss
    @State private var renaming = false
    @State private var draft = ""
    @State private var renameProblem: String?

    var body: some View {
        // Three columns: the left and right ones share what the name leaves, so the name sits in
        // the middle and never covers a button however narrow the window is.
        HStack(spacing: Theme.Space.md) {
            HStack(spacing: Theme.Space.xxs) {
                ViewThatFits(in: .horizontal) {
                    mark(named: true)
                    mark(named: false)
                }
                BarButton(icon: "tg_home", label: "Home") { dismiss() }
                fileMenu
                // Held, Undo and Redo list each step by name, to go back or forward several.
                BarButton(icon: "tg_undo", label: undoLabels.first.map { "Undo \($0)" } ?? "Undo", action: onUndo).disabled(!canUndo)
                    .contextMenu { ForEach(UndoMenu.items(undoLabels, verb: "Undo"), id: \.steps) { item in Button(item.title) { undoSteps(item.steps) } } }
                BarButton(icon: "tg_redo", label: redoLabels.first.map { "Redo \($0)" } ?? "Redo", action: onRedo).disabled(!canRedo)
                    .contextMenu { ForEach(UndoMenu.items(redoLabels, verb: "Redo"), id: \.steps) { item in Button(item.title) { redoSteps(item.steps) } } }
            }
            .frame(maxWidth: .infinity, alignment: .leading)
            // The document's name: tap it to rename the file.
            Button {
                draft = title
                renameProblem = nil
                renaming = true
            } label: {
                HStack(spacing: Theme.Space.sm) {
                    Text(title).font(Theme.font(.body, weight: .medium)).lineLimit(1).truncationMode(.middle)
                    if rename != nil { Image(systemName: "pencil").font(Theme.font(.footnote, weight: .semibold)).foregroundStyle(Theme.dim) }
                    if notSaved {
                        Text("Not saved").font(Theme.font(.caption, weight: .semibold)).foregroundStyle(Theme.danger).fixedSize()
                    }
                }
                .padding(.horizontal, Theme.Space.xxl).padding(.vertical, Theme.Space.sm)
                .background(Theme.field, in: Capsule())
                .overlay(Capsule().stroke(Theme.border))
                .contentShape(Capsule())
            }
            .disabled(rename == nil)
            .help("Rename")
            .accessibilityLabel(notSaved ? "Document name, \(title), not saved: the file could not be opened" : "Document name, \(title)")
            .accessibilityHint("Renames the file")
            .frame(maxWidth: 260)
            .fixedSize(horizontal: false, vertical: true)
            .layoutPriority(1)
            .alert("Rename", isPresented: $renaming) {
                TextField("Name", text: $draft)
                Button("Rename") {
                    let name = draft
                    Task {
                        do { try await rename?(name) } catch {
                            renameProblem = error.localizedDescription
                            // Ask again, with why.
                            try? await Task.sleep(for: .milliseconds(300))
                            renaming = true
                        }
                    }
                }
                .keyboardShortcut(.defaultAction)
                Button("Cancel", role: .cancel) {}
            } message: {
                Text(renameProblem ?? "The file is renamed where it is.")
            }
            HStack(spacing: Theme.Space.sm) {
                Image(systemName: "magnifyingglass").font(Theme.font(.caption)).foregroundStyle(Theme.dim)
                TextField("Search commands", text: $search).textFieldStyle(.plain).font(Theme.font(.body))
            }
            .padding(.horizontal, Theme.Space.lg).padding(.vertical, Theme.Space.sm)
            .frame(minWidth: 110, maxWidth: 190)
            .background(Theme.field, in: Capsule())
            .frame(maxWidth: .infinity, alignment: .trailing)
        }
        .buttonStyle(.plain)
        .foregroundStyle(Theme.text)
        .padding(.horizontal, Theme.Space.xl)
        .frame(height: 40)
    }

    /// The app's mark, with its name where there is room.
    private func mark(named: Bool) -> some View {
        HStack(spacing: Theme.Space.md) {
            Image("TrigonLogo").resizable().interpolation(.high).frame(width: 24, height: 24)
            if named { Text("Trigon").font(Theme.font(.heading, weight: .semibold)).tracking(0.2).fixedSize() }
        }
        .padding(.trailing, named ? Theme.Space.xl : Theme.Space.sm)
        .accessibilityElement(children: .combine)
        .accessibilityLabel("Trigon")
    }
}

/// A small button of the app bar: the icon drawn small, the target big enough for a finger.
struct BarButton: View {
    let icon: String
    let label: String
    var action: () -> Void
    @Environment(\.isEnabled) private var enabled
    var body: some View {
        Button(action: action) {
            SCIcon(name: icon, size: Theme.Icon.bar)
                .opacity(enabled ? 1 : 0.35)
                .frame(width: 40, height: 40)
                .contentShape(Rectangle())
        }
        .buttonStyle(RibbonButtonStyle())
        .help(label)
        .accessibilityLabel(label)
    }
}

/// Ribbon and bar buttons: a soft glass highlight when pressed or hovered.
struct RibbonButtonStyle: ButtonStyle {
    @Environment(\.accessibilityReduceMotion) private var reduceMotion

    func makeBody(configuration: Configuration) -> some View {
        configuration.label
            .background(Theme.text.opacity(configuration.isPressed ? 0.14 : 0), in: RoundedRectangle(cornerRadius: Theme.chipRadius))
            .scaleEffect(Theme.Motion.pressScale(pressed: configuration.isPressed, reduceMotion: reduceMotion))
            .trigonAnimation(Theme.Motion.press, value: configuration.isPressed)
            #if os(iOS)
            .hoverEffect(.highlight)
            #endif
    }
}

// MARK: Ribbon

/// The ribbon's tabs, as SolidCraft has them.
enum RibbonTab: String, CaseIterable, Identifiable {
    case solid = "Solid", surface = "Surface", mesh = "Mesh", sheetMetal = "Sheet Metal", plastic = "Plastic", utilities = "Utilities"
    var id: String { rawValue }
}

/// One button of a ribbon group: a command, or an action of a workspace.
struct RibbonItem: Identifiable {
    let id: String
    let icon: String
    let label: String
    var enabled = true
    /// A word on the icon where icons alike would be told apart only by it (a file format).
    var badge: String?
    var action: () -> Void
}

/// A group of the ribbon, as Fusion's: its items as icons, and its name below ("CREATE ▾")
/// opening a menu of all of them by name.
struct RibbonGroup: View {
    let title: String
    let items: [RibbonItem]
    /// How many of the items show as icons; the menu under the title has them all (as Fusion
    /// keeps the less common ones in the dropdown, so the ribbon fits).
    var shown = Int.max

    init(title: String, items: [RibbonItem], shown: Int = .max) {
        self.title = title
        self.items = items
        self.shown = shown
    }

    init(title: String, commands: [ModelCommand], shown: Int = .max, run: @escaping (ModelCommand) -> Void) {
        self.init(title: title, items: commands.map { c in
            RibbonItem(id: c.id, icon: c.icon, label: c.rawValue, enabled: c.available) { run(c) }
        }, shown: shown)
    }

    var body: some View {
        VStack(spacing: Theme.Space.xxs) {
            HStack(spacing: Theme.Space.xxs) {
                ForEach(items.prefix(shown)) { item in
                    Button(action: item.action) {
                        SCIcon(name: item.icon, size: Theme.Icon.ribbon)
                            .frame(width: Theme.Layout.ribbonButton.width, height: Theme.Layout.ribbonButton.height)
                            .overlay(alignment: .bottom) {
                                if let badge = item.badge {
                                    Text(badge).font(Theme.font(.micro, weight: .bold)).foregroundStyle(Theme.text)
                                        .padding(.horizontal, Theme.Space.xxs).background(Theme.graphite.opacity(0.85), in: Capsule())
                                }
                            }
                            .contentShape(Rectangle())
                    }
                    .buttonStyle(RibbonButtonStyle())
                    .disabled(!item.enabled)
                    .opacity(item.enabled ? 1 : 0.32)
                    .help(item.enabled ? item.label : "\(item.label): coming to the native app")
                    .accessibilityLabel(item.label)
                }
            }
            Menu {
                ForEach(items) { item in
                    Button(action: item.action) { Label { Text(item.label) } icon: { Image(item.icon) } }
                        .disabled(!item.enabled)
                }
            } label: {
                HStack(spacing: Theme.Space.xxs) {
                    Text(title.uppercased()).font(Theme.font(.footnote, weight: .medium)).tracking(0.6)
                    Image(systemName: "chevron.down").font(Theme.font(.micro, weight: .bold))
                }
                .foregroundStyle(Theme.dim)
                .padding(.horizontal, Theme.Space.sm).padding(.vertical, Theme.Space.xxs)
                .contentShape(Rectangle())
            }
            .menuIndicator(.hidden)
            .menuStyle(.button)
            .buttonStyle(.plain)
            .fixedSize()
        }
        .padding(.horizontal, Theme.Space.sm)
        .overlay(alignment: .trailing) { Rectangle().fill(Theme.border).frame(width: 1).padding(.vertical, Theme.Space.md) }
    }
}

/// The workspaces, as SolidCraft's and Fusion's: the same design, a different job.
enum Workspace: String, CaseIterable, Identifiable {
    case design = "Design", render = "Render", animation = "Animation", simulation = "Simulation", robotics = "Robotics", drawing = "Drawing"
    var id: String { rawValue }
    var icon: String {
        switch self {
        case .design: "tg_ws_design"
        case .render: "tg_ws_render"
        case .animation: "tg_ws_animate"
        case .simulation: "tg_compute"
        case .robotics: "tg_ws_robot"
        case .drawing: "tg_ws_drawing"
        }
    }
    /// Whether the native app has it yet.
    var available: Bool { true }
}

/// The ribbon's tabs, small capitals with the open one underlined (Sketch first while a
/// sketch is open).
struct RibbonTabs: View {
    @Binding var tab: RibbonTab
    let sketching: Bool
    var body: some View {
        HStack(spacing: Theme.Space.xxs) {
            if sketching { tabButton("Sketch", selected: true) {} }
            ForEach(RibbonTab.allCases) { t in tabButton(t.rawValue, selected: !sketching && tab == t) { tab = t } }
        }
        .trigonAnimation(value: tab)
        .foregroundStyle(Theme.text)
    }

    /// One tab, selected: a workspace with a single page.
    static func single(_ title: String) -> some View {
        RibbonTabs(tab: .constant(.solid), sketching: false).tabButton(title, selected: true) {}
    }

    fileprivate func tabButton(_ title: String, selected: Bool, action: @escaping () -> Void) -> some View {
        Button(action: action) {
            Text(title.uppercased())
                .font(Theme.font(.caption, weight: selected ? .semibold : .medium))
                .tracking(0.6)
                .lineLimit(1).fixedSize()
                .foregroundStyle(selected ? Theme.text : Theme.dim)
                .padding(.horizontal, Theme.Space.lg).frame(height: 26)
                .overlay(alignment: .bottom) {
                    Rectangle().fill(selected ? Theme.accent : .clear).frame(height: 2).padding(.horizontal, Theme.Space.md)
                }
                .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
    }
}

/// The ribbon: the workspace card on the left, the tabs, and the open tab's groups; while a
/// sketch is open, its tools.
struct Ribbon: View {
    @Binding var tab: RibbonTab
    @Binding var workspace: Workspace
    /// The Render workspace's groups (APPEARANCE, SCENE, RENDER).
    var renderGroups: [(String, [RibbonItem])] = []
    /// Each tab's groups of app actions, after its commands (Solid: INSPECT; Sheet Metal:
    /// EXPORT; Mesh; Utilities).
    var tabGroups: [RibbonTab: [(String, [RibbonItem])]] = [:]
    let sketching: Bool
    /// The sketch being edited is a 3D sketch: its 3D tools are offered.
    var threeD = false
    @Binding var tool: SketchTool
    var search: String
    var clearSearch: () -> Void = {}
    var run: (ModelCommand) -> Void
    var finishSketch: () -> Void
    var endShape: () -> Void
    var showTools: () -> Void

    var body: some View {
        HStack(alignment: .top, spacing: Theme.Space.none) {
            #if os(iOS)
            if sketching {
                // Both actions stay reachable when the long tool strip scrolls.
                HStack(spacing: Theme.Space.xs) {
                    quickToolsButton
                    finishButton
                }
                .frame(height: 78)
                .overlay(alignment: .trailing) { Rectangle().fill(Theme.border).frame(width: 1).padding(.vertical, Theme.Space.md) }
            } else {
                workspaceMenu
            }
            #else
            workspaceMenu
            #endif
            VStack(alignment: .leading, spacing: Theme.Space.none) {
                ScrollView(.horizontal, showsIndicators: false) {
                    if workspace == .design {
                        RibbonTabs(tab: $tab, sketching: sketching).padding(.leading, Theme.Space.xs)
                    } else {
                        RibbonTabs.single("Setup").padding(.leading, Theme.Space.xs)
                    }
                }
                ScrollView(.horizontal, showsIndicators: false) {
                    HStack(alignment: .top, spacing: Theme.Space.none) {
                        if workspace != .design {
                            ForEach(renderGroups, id: \.0) { title, items in RibbonGroup(title: title, items: items) }
                        } else if sketching { sketchGroups } else { groups }
                    }
                    .padding(.leading, Theme.Space.xxs)
                }
            }
        }
        .foregroundStyle(Theme.text)
    }

    #if os(iOS)
    private var quickToolsButton: some View {
        VStack(spacing: Theme.Space.xxs) {
            Button(action: showTools) {
                Image(systemName: "circle.grid.3x3")
                    .font(Theme.font(.display))
                    .frame(width: 44, height: 44).contentShape(Rectangle())
            }
            .accessibilityLabel("Quick sketch tools")
            .buttonStyle(RibbonButtonStyle())
            SectionCaption("TOOLS").padding(.vertical, Theme.Space.xxs)
        }
    }
    #endif

    private var workspaceMenu: some View {
        Menu {
            ForEach(Workspace.allCases) { w in
                Button { workspace = w } label: {
                    Label { Text(w.available ? w.rawValue : "\(w.rawValue) (coming)") } icon: { Image(w.icon) }
                }
                .disabled(!w.available || sketching)
            }
        } label: {
            VStack(spacing: Theme.Space.xxs) {
                SCIcon(name: workspace.icon, size: Theme.Icon.ribbon)
                HStack(spacing: Theme.Space.xxs) {
                    Text(workspace.rawValue.uppercased()).font(Theme.font(.caption, weight: .semibold)).tracking(0.6)
                    Image(systemName: "chevron.down").font(Theme.font(.micro, weight: .bold))
                }
                Text("workspace").font(Theme.font(.footnote)).foregroundStyle(Theme.dim)
            }
            .foregroundStyle(Theme.text)
            .frame(width: 96, height: 78)
            .contentShape(Rectangle())
        }
        .menuIndicator(.hidden)
        .buttonStyle(.plain)
        .overlay(alignment: .trailing) { Rectangle().fill(Theme.border).frame(width: 1).padding(.vertical, Theme.Space.md) }
    }

    private static let solidCreate: [ModelCommand] = [.sketch, .sketch3d, .extrude, .revolve, .sweep, .loft, .hole, .box, .cylinder, .sphere, .torus, .thread, .emboss, .rib, .web, .coil, .pattern, .mirror]
    private static let solidModify: [ModelCommand] = [.pressPull, .fillet, .chamfer, .shell, .move, .combine, .draft, .offsetFace, .scale, .splitBody, .parameters]
    private static let solidConstruct: [ModelCommand] = [.offsetPlane, .planeAngle, .midplane, .planeTwoEdges, .planeTangent,
                                                         .axisCylinder, .axisEdge, .axisTwoPlanes, .pointCenter, .pointTwoEdges]

    private func tabHasMatches(_ candidate: RibbonTab, query: String) -> Bool {
        guard !query.isEmpty else { return true }
        let hit = { (c: ModelCommand) in c.rawValue.lowercased().contains(query) }
        let actionHit = (tabGroups[candidate] ?? []).contains { _, items in items.contains { $0.label.lowercased().contains(query) } }
        if actionHit { return true }
        switch candidate {
        case .solid:
            return Self.solidCreate.contains(where: hit) || Self.solidModify.contains(where: hit)
                || Self.solidConstruct.contains(where: hit) || ModelCommand.assembleTools.contains(where: hit)
        case .surface:
            return ModelCommand.surfaceTools.contains(where: hit) || ModelCommand.surfaceEdits.contains(where: hit)
        case .plastic:
            return ModelCommand.plasticTools.contains(where: hit)
        case .sheetMetal:
            return ModelCommand.sheetCreate.contains(where: hit) || ModelCommand.sheetModify.contains(where: hit)
        case .mesh:
            return hit(.convertMesh)
        case .utilities:
            return false
        }
    }

    @ViewBuilder private var groups: some View {
        let search = self.search.trimmingCharacters(in: .whitespacesAndNewlines).lowercased()
        let match = { (c: ModelCommand) in search.isEmpty || c.rawValue.lowercased().contains(search) }
        if !search.isEmpty && !tabHasMatches(tab, query: search) {
            let others = RibbonTab.allCases.filter { $0 != tab && tabHasMatches($0, query: search) }
            HStack(spacing: Theme.Space.md) {
                Image(systemName: "magnifyingglass").font(Theme.font(.body)).foregroundStyle(Theme.dim)
                Text(EmptyState.noSearchResults(query: self.search, tab: tab.rawValue, otherTabs: others.map(\.rawValue)))
                    .font(Theme.font(.caption)).foregroundStyle(Theme.dim)
                ForEach(others) { other in
                    Button(other.rawValue) { tab = other }
                        .font(Theme.font(.caption, weight: .semibold)).buttonStyle(.plain)
                        .padding(.horizontal, Theme.Space.md).padding(.vertical, Theme.Space.xs)
                        .background(Theme.field, in: Capsule())
                }
                Button("Clear", action: clearSearch)
                    .font(Theme.font(.caption, weight: .semibold)).buttonStyle(.plain)
                    .padding(.horizontal, Theme.Space.md).padding(.vertical, Theme.Space.xs)
                    .background(Theme.field, in: Capsule())
            }
            .padding(.horizontal, Theme.Space.lg)
            .frame(height: 54)
        } else {
        switch tab {
        case .solid:
            // The most used as icons, the rest in the group's menu; a search shows every match.
            if !Self.solidCreate.filter(match).isEmpty { RibbonGroup(title: "Create", commands: Self.solidCreate.filter(match), shown: search.isEmpty ? 9 : .max, run: run) }
            if !Self.solidModify.filter(match).isEmpty { RibbonGroup(title: "Modify", commands: Self.solidModify.filter(match), shown: search.isEmpty ? 8 : .max, run: run) }
            if !Self.solidConstruct.filter(match).isEmpty { RibbonGroup(title: "Construct", commands: Self.solidConstruct.filter(match), shown: search.isEmpty ? 3 : .max, run: run) }
            if !ModelCommand.assembleTools.filter(match).isEmpty {
                RibbonGroup(title: "Assemble", commands: ModelCommand.assembleTools.filter(match), shown: search.isEmpty ? 4 : .max, run: run)
            }
            actionGroups(.solid, search)
        case .surface:
            let tools = ModelCommand.surfaceTools.filter(match), edits = ModelCommand.surfaceEdits.filter(match)
            if !tools.isEmpty { RibbonGroup(title: "Create", commands: tools, run: run) }
            if !edits.isEmpty { RibbonGroup(title: "Modify", commands: edits, run: run) }
        case .plastic:
            let tools = ModelCommand.plasticTools.filter(match)
            if !tools.isEmpty { RibbonGroup(title: "Plastic", commands: tools, run: run) }
        case .sheetMetal:
            if !ModelCommand.sheetCreate.filter(match).isEmpty { RibbonGroup(title: "Create", commands: ModelCommand.sheetCreate.filter(match), run: run) }
            if !ModelCommand.sheetModify.filter(match).isEmpty { RibbonGroup(title: "Modify", commands: ModelCommand.sheetModify.filter(match), run: run) }
            actionGroups(.sheetMetal, search)
        case .mesh:
            if match(.convertMesh) { RibbonGroup(title: "Modify", commands: [.convertMesh], run: run) }
            actionGroups(.mesh, search)
        case .utilities:
            actionGroups(.utilities, search)
        }
        }
    }

    /// A tab's groups of app actions, the items a search matches.
    @ViewBuilder private func actionGroups(_ tab: RibbonTab, _ search: String) -> some View {
        ForEach(tabGroups[tab] ?? [], id: \.0) { title, items in
            let shown = items.filter { search.isEmpty || $0.label.lowercased().contains(search) }
            if !shown.isEmpty { RibbonGroup(title: title, items: shown) }
        }
    }

    @ViewBuilder private var sketchGroups: some View {
        sketchGroup("CREATE", [SketchTool.select] + SketchTool.tools(threeD: threeD).filter { $0 != .select && !$0.modifies })
        sketchGroup("MODIFY", SketchTool.allCases.filter(\.modifies))
        #if os(macOS)
        finishButton
        #endif
    }

    private var finishButton: some View {
        VStack(spacing: Theme.Space.xxs) {
            Button(action: finishSketch) {
                SCIcon(name: "tg_finish", size: Theme.Icon.ribbon).frame(width: 44, height: Theme.Layout.ribbonButton.height).contentShape(Rectangle())
            }
            .buttonStyle(RibbonButtonStyle())
            .keyboardShortcut(.return, modifiers: .command)
            .help("Finish Sketch")
            .accessibilityLabel("Finish Sketch")
            SectionCaption("FINISH SKETCH").padding(.vertical, Theme.Space.xxs)
        }
        .padding(.horizontal, Theme.Space.sm)
    }

    private func sketchGroup(_ title: String, _ tools: [SketchTool]) -> some View {
        VStack(spacing: Theme.Space.xxs) {
            HStack(spacing: Theme.Space.xxs) {
                ForEach(tools) { t in
                    Button { tool = t; endShape() } label: {
                        SCIcon(name: t.icon, size: Theme.Icon.ribbon)
                            .frame(width: Theme.Layout.ribbonButton.width, height: Theme.Layout.ribbonButton.height)
                            .background(tool == t ? Theme.text.opacity(0.14) : .clear, in: RoundedRectangle(cornerRadius: Theme.Radius.field))
                            .contentShape(Rectangle())
                    }
                    .buttonStyle(RibbonButtonStyle())
                    .help(t.rawValue)
                    .accessibilityLabel(t.rawValue)
                }
            }
            SectionCaption(title).padding(.vertical, Theme.Space.xxs)
        }
        .padding(.horizontal, Theme.Space.sm)
        .overlay(alignment: .trailing) { Rectangle().fill(Theme.border).frame(width: 1).padding(.vertical, Theme.Space.md) }
    }
}

// MARK: Browser

/// The Browser: the document's tree, floating over the viewport's top left.
struct BrowserPanel: View {
    let name: String
    let bodies: [BodyState]
    let sketches: [Feature]
    let features: [Feature]
    /// The construction planes, axes and points, each with its eye.
    var construction: [ConstructionItem] = []
    var select: (Feature) -> Void
    /// Shows or hides: `browser.visibility`'s parameters.
    var setVisible: ([String: Any]) -> Void
    /// The whole history, in order (where a feature can move to).
    var timeline: [Feature] = []
    /// The placed components, and grounding one (or freeing it).
    var components: [Occurrence] = []
    var ground: (Occurrence) -> Void = { _ in }
    /// Runs a Browser command (Delete), one undo step.
    var run: ((String, [String: Any])) -> Void = { _ in }
    var act: (Feature, FeatureAction) -> Void = { _, _ in }
    var rename: (Feature) -> Void = { _ in }
    /// Opens a sketch to change it.
    var editSketch: (Feature) -> Void = { _ in }
    /// Bodies selected whole, and bodies with a face or an edge selected.
    var selectedBodies: Set<String> = []
    var touchedBodies: Set<String> = []
    /// Selects a body in the model: alone, or added to (taken out of) the selection.
    var selectBody: (String, Bool) -> Void = { _, _ in }
    /// The feature whose inspector is open.
    var selectedFeature: Feature.ID?
    @State private var open: Set<String> = ["Bodies"]

    var body: some View {
        VStack(alignment: .leading, spacing: Theme.Space.none) {
            HStack {
                SectionCaption("BROWSER")
                Spacer()
                Text("\(bodies.count) bod\(bodies.count == 1 ? "y" : "ies")").font(Theme.font(.caption)).foregroundStyle(Theme.dim)
            }
            .padding(.horizontal, Theme.Space.xl).frame(height: 30)
            Divider().overlay(Theme.border)
            ScrollView {
                VStack(alignment: .leading, spacing: Theme.Space.none) {
                    row(name, icon: "tg_component", depth: 0)
                    row("Origin", icon: "tg_origin", depth: 1)
                    folder("Bodies", count: bodies.count, visible: bodies.isEmpty ? nil : bodies.contains(where: \.visible),
                           toggle: { setVisible(["visible": $0, "folder": "bodies"]) }) {
                        ForEach(bodies) { b in
                            row(b.name, icon: "tg_body", depth: 2, dim: !b.visible,
                                eye: (b.visible, { setVisible(["visible": !b.visible, "items": [b.name]]) }),
                                lit: selectedBodies.contains(b.name) ? .selected : touchedBodies.contains(b.name) ? .touched : nil)
                                .onTapGesture { selectBody(b.name, Self.extending) }
                                .contextMenu {
                                    Button("Select", systemImage: "cube") { selectBody(b.name, false) }
                                    Button(selectedBodies.contains(b.name) ? "Remove from Selection" : "Add to Selection",
                                           systemImage: selectedBodies.contains(b.name) ? "minus.circle" : "plus.circle") { selectBody(b.name, true) }
                                    Button(b.visible ? "Hide" : "Show", systemImage: b.visible ? "eye.slash" : "eye") {
                                        setVisible(["visible": !b.visible, "items": [b.name]])
                                    }
                                    Divider()
                                    // The selected bodies when this one is among them, else this one.
                                    let doomed = selectedBodies.contains(b.name) ? bodies.map(\.name).filter(selectedBodies.contains) : [b.name]
                                    Button(doomed.count > 1 ? "Delete \(doomed.count) Bodies" : "Delete", systemImage: "trash", role: .destructive) {
                                        run(Occurrence.deleteBodies(doomed))
                                    }
                                }
                                .accessibilityAddTraits(selectedBodies.contains(b.name) ? [.isButton, .isSelected] : .isButton)
                        }
                    }
                    if !components.isEmpty {
                        folder("Components", count: components.count) {
                            ForEach(components) { o in
                                row(o.name, icon: "tg_component", depth: 2)
                                    .overlay(alignment: .trailing) {
                                        if o.grounded {
                                            Image(systemName: "pin.fill").font(Theme.font(.footnote)).foregroundStyle(Theme.dim).padding(.trailing, Theme.Space.xl)
                                                .accessibilityLabel("Grounded")
                                        }
                                    }
                                    .contextMenu {
                                        Button(o.grounded ? "Unground" : "Ground", systemImage: o.grounded ? "pin.slash" : "pin") { ground(o) }
                                        if let delete = o.deleteCommand {
                                            Divider()
                                            Button("Delete Component", systemImage: "trash", role: .destructive) { run(delete) }
                                        }
                                    }
                            }
                        }
                    }
                    if !sketches.isEmpty {
                        folder("Sketches", count: sketches.count, visible: sketches.contains(where: \.visible),
                               toggle: { setVisible(["visible": $0, "folder": "sketches"]) }) {
                            ForEach(sketches) { s in
                                row(s.name, icon: "tg_sketch", depth: 2, dim: !s.visible || s.rolledBack,
                                    eye: (s.visible, { setVisible(["visible": !s.visible, "items": [s.name]]) }),
                                    lit: selectedFeature == s.id ? .selected : nil)
                                    .onTapGesture { select(s) }
                                    .contextMenu { featureMenu(s) }
                            }
                        }
                    }
                    if !construction.isEmpty {
                        folder("Construction", count: construction.count, visible: construction.contains(where: \.visible),
                               toggle: { setVisible(["visible": $0, "folder": "construction"]) }) {
                            ForEach(construction, id: \.name) { c in
                                let f = timeline.first { $0.name == c.name }
                                row(c.name, icon: FeatureIcon.of(f?.kind ?? Self.kindName(c.shape)), depth: 2, dim: !c.visible,
                                    eye: (c.visible, { setVisible(["visible": !c.visible, "items": [c.name]]) }),
                                    lit: f.map { selectedFeature == $0.id } == true ? .selected : nil)
                                    .onTapGesture { if let f { select(f) } }
                                    .contextMenu {
                                        Button(c.visible ? "Hide" : "Show", systemImage: c.visible ? "eye.slash" : "eye") {
                                            setVisible(["visible": !c.visible, "items": [c.name]])
                                        }
                                        if let f { Divider(); featureMenu(f) }
                                    }
                            }
                        }
                    }
                    folder("Features", count: features.count) {
                        ForEach(features) { f in
                            row(f.name, icon: FeatureIcon.of(f.kind), depth: 2, dim: f.rolledBack || f.suppressed, strike: f.suppressed,
                                lit: selectedFeature == f.id ? .selected : nil)
                                .overlay(alignment: .trailing) { problemMark(f) }
                                .onTapGesture { select(f) }
                                .contextMenu { featureMenu(f) }
                        }
                    }
                }
                .padding(.vertical, Theme.Space.xs)
            }
            .frame(maxHeight: 420)
            .fixedSize(horizontal: false, vertical: true)
        }
        .frame(width: Theme.browserWidth)
        .foregroundStyle(Theme.text)
        .glassPane()
    }

    @ViewBuilder private func featureMenu(_ f: Feature) -> some View {
        FeatureMenu(feature: f, timeline: timeline, select: select, editSketch: editSketch, act: act, rename: rename)
    }

    /// A feature that fails to build (or warns) is marked; its menu says why.
    @ViewBuilder private func problemMark(_ f: Feature) -> some View {
        if f.error != nil || f.warning != nil {
            Image(systemName: f.error != nil ? "exclamationmark.triangle.fill" : "exclamationmark.circle")
                .font(Theme.font(.caption))
                .foregroundStyle(f.error != nil ? Theme.danger : Theme.dim)
                .padding(.trailing, Theme.Space.xl)
                .accessibilityLabel(f.error != nil ? "Fails to build" : "Warning")
        }
    }

    /// A construction item's kind, for its icon when its feature is not in the history.
    static func kindName(_ shape: ConstructionItem.Shape) -> String {
        switch shape {
        case .plane: "Plane"
        case .axis: "Axis"
        case .point: "Point"
        }
    }

    /// How a row shows the selection: its thing selected, or something on it (a face of a body).
    enum Lit { case selected, touched }

    /// ⇧ or ⌘ held with a click on the Mac: the row is added to the selection.
    static var extending: Bool {
        #if os(macOS)
        !NSEvent.modifierFlags.intersection([.shift, .command]).isEmpty
        #else
        false
        #endif
    }

    private func row(_ title: String, icon: String, depth: Int, dim: Bool = false, strike: Bool = false,
                     eye: (Bool, () -> Void)? = nil, lit: Lit? = nil) -> some View {
        HStack(spacing: Theme.Space.xs) {
            // The eye on the left, as SolidCraft and Fusion have it; rows without one line up.
            if let (shown, flip) = eye { eyeButton(shown, flip) } else { Color.clear.frame(width: 40, height: 34) }
            SCIcon(name: icon, size: Theme.Icon.tree).opacity(dim ? 0.5 : 1)
            Text(title).font(Theme.font(.body)).lineLimit(1).strikethrough(strike).opacity(dim ? 0.5 : 1)
            Spacer(minLength: 4)
        }
        .padding(.leading, CGFloat(depth) * Theme.Space.xl).padding(.trailing, Theme.Space.md)
        .frame(minHeight: 30)
        .background {
            if let lit {
                RoundedRectangle(cornerRadius: Theme.Radius.field)
                    .fill(Theme.text.opacity(lit == .selected ? 0.16 : 0.06))
                    .overlay(alignment: .leading) {
                        // A bar on the leading edge says "selected" without colour alone.
                        if lit == .selected { Capsule().fill(Theme.text).frame(width: 3).padding(.vertical, Theme.Space.sm) }
                    }
                    .padding(.horizontal, Theme.Space.xs)
            }
        }
        .trigonAnimation(value: lit)
        .contentShape(Rectangle())
    }

    /// The eye: drawn small, its target 40 points wide for a finger (rows are 34 high).
    private func eyeButton(_ shown: Bool, _ flip: @escaping () -> Void) -> some View {
        Button(action: flip) {
            Image(systemName: shown ? "eye" : "eye.slash")
                .font(Theme.font(.body))
                .foregroundStyle(shown ? Theme.text : Theme.dim)
                .frame(width: 40, height: 34)
                .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .accessibilityLabel(shown ? "Hide" : "Show")
    }

    private func folder<Content: View>(_ title: String, count: Int, visible: Bool? = nil, toggle: ((Bool) -> Void)? = nil,
                                       @ViewBuilder content: () -> Content) -> some View {
        VStack(alignment: .leading, spacing: Theme.Space.none) {
            HStack(spacing: Theme.Space.xs) {
                if let visible, let toggle { eyeButton(visible) { toggle(!visible) } } else { Color.clear.frame(width: 40, height: 34) }
                SCIcon(name: open.contains(title) ? "tg_disclosure_open" : "tg_disclosure_closed", size: Theme.Icon.disclosure)
                SCIcon(name: "tg_folder", size: Theme.Icon.tree)
                Text(title).font(Theme.font(.body))
                Text("\(count)").font(Theme.font(.caption)).foregroundStyle(Theme.dim)
                Spacer(minLength: 4)
            }
            .padding(.leading, Theme.Space.xl).padding(.trailing, Theme.Space.md)
            .frame(minHeight: 30)
            .contentShape(Rectangle())
            .onTapGesture { if open.contains(title) { open.remove(title) } else { open.insert(title) } }
            if open.contains(title) { content() }
        }
        .trigonAnimation(value: open)
    }
}

/// A history step's icon, by its type.
enum FeatureIcon {
    static func of(_ kind: String) -> String {
        switch kind {
        case "Sketch": "tg_sketch"
        case "Extrude": "tg_extrude"
        case "Revolve": "tg_revolve"
        case "Fillet": "tg_fillet"
        case "Chamfer": "tg_chamfer"
        case "Box": "tg_box"
        case "Combine": "tg_combine"
        case "Emboss": "tg_emboss"
        case "Remove": "tg_remove"
        case "Rib": "tg_rib"
        case "Web": "tg_web"
        case "Coil": "tg_coil"
        case "Loft": "tg_loft"
        // Construction: axes, points and planes by what they are.
        case let k where k.hasPrefix("Axis"): k.contains("Cylinder") ? "tg_axis_cylinder" : k.contains("Plane") ? "tg_axis_two_planes" : "tg_axis_edge"
        case let k where k.hasPrefix("Point"): k.contains("Center") || k.contains("Centre") ? "tg_point_center" : "tg_point_two_edges"
        case let k where k.contains("Plane"): k.contains("Tangent") ? "tg_plane_tangent" : k.contains("Edge") ? "tg_plane_two_edges"
            : k.contains("Angle") ? "tg_plane_angle" : k.contains("Mid") ? "tg_plane_midplane" : "tg_plane"
        case let k where k.contains("Boss"): "tg_boss"
        case let k where k.contains("Snap"): "tg_snap_fit"
        case let k where k.contains("Lip"): "tg_lip"
        case let k where k.contains("Rest"): "tg_rest"
        case let k where k.contains("Transfer") || k.contains("Component"): "tg_component"
        case let k where k.contains("Joint"): "tg_joint"
        case let k where k.contains("Flange"): "tg_flange"
        case let k where k.contains("Hem"): "tg_hem"
        case let k where k.contains("Unfold"): "tg_unfold"
        case let k where k.contains("Refold"): "tg_refold"
        case let k where k.contains("Fold"): "tg_fold"
        case let k where k.contains("Convert"): "tg_convert_sheet"
        case let k where k.contains("Untrim"): "tg_untrim"
        case let k where k.contains("Trim"): "tg_trim"
        case let k where k.contains("Unstitch"): "tg_unstitch"
        case let k where k.contains("Extend"): "tg_extend"
        case let k where k.contains("Blend"): "tg_blend_surface"
        case let k where k.contains("Ruled"): "tg_ruled"
        case let k where k.contains("Reverse"): "tg_reverse_normal"
        case let k where k.contains("Patch"): "tg_patch"
        case let k where k.contains("Thicken"): "tg_thicken"
        case let k where k.contains("Stitch"): "tg_stitch"
        case let k where k.contains("Surface"): "tg_surface"
        case let k where k.contains("Import") || k.contains("Mesh"): "tg_import"
        case "Sweep": "tg_sweep"
        case let k where k.contains("Draft"): "tg_draft"
        case let k where k.contains("Thread"): "tg_thread"
        case let k where k.contains("Scale"): "tg_scale"
        case let k where k.contains("Torus"): "tg_torus"
        case let k where k.contains("Split"): "tg_split_body"
        case let k where k.contains("Offset"): "tg_offset_face"
        case let k where k.contains("Plane"): "tg_plane"
        case "Cylinder": "tg_cylinder"
        case "Sphere": "tg_sphere"
        case "Hole": "tg_hole"
        case "Shell": "tg_shell"
        case "Mirror": "tg_mirror"
        case let k where k.contains("Pattern"): "tg_pattern_circ"
        default: "tg_edit"
        }
    }
}

// MARK: Navigation bar and history

/// The navigation bar at the bottom of the viewport.
struct NavBar: View {
    /// What one finger or a mouse drag does: turn, slide or zoom (two fingers always do all three).
    @Binding var mode: DragMode
    var fit: () -> Void
    var view: (String) -> Void
    var body: some View {
        HStack(spacing: Theme.Space.xxs) {
            BarTile(icon: "tg_orbit", label: "Orbit", on: mode == .orbit) { mode = .orbit }
                .help("Orbit: drag to turn the model")
            BarTile(icon: "tg_pan", label: "Pan", on: mode == .pan) { mode = .pan }
                .help("Pan: drag to slide the view (two fingers always can)")
            BarTile(icon: "tg_zoom", label: "Zoom", on: mode == .zoom) { mode = .zoom }
                .help("Zoom: drag up to zoom in, down to zoom out")
            BarDivider()
            BarTile(icon: "tg_fit", label: "Fit") { fit() }
                .help("Fit the design (two-finger double tap)")
            Menu {
                ForEach(["Front", "Back", "Left", "Right", "Top", "Bottom", "Isometric"], id: \.self) { v in Button(v) { view(v) } }
            } label: {
                BarTileLabel(icon: "tg_lookat", on: false)
            }
            .menuIndicator(.hidden)
            .help("Standard views")
            .accessibilityLabel("Views")
        }
        .buttonStyle(.plain)
        .padding(Theme.Space.xs)
        .glassPane()
    }
}

/// What a one-finger (or mouse) drag on the model does.
enum DragMode { case orbit, pan, zoom }

/// One button of the bars over the model: an icon on a finger-sized tile, lit when on.
struct BarTile: View {
    let icon: String
    let label: String
    var on = false
    var action: () -> Void
    var body: some View {
        Button(action: action) { BarTileLabel(icon: icon, on: on) }
            .buttonStyle(.plain)
            .accessibilityLabel(label)
            .accessibilityAddTraits(on ? .isSelected : [])
    }
}

struct BarTileLabel: View {
    let icon: String
    let on: Bool
    var body: some View {
        SCIcon(name: icon, size: Theme.Icon.tile)
            .frame(width: 42, height: 38)
            .background(on ? Theme.selected : .clear, in: RoundedRectangle(cornerRadius: Theme.Radius.control))
            .overlay(RoundedRectangle(cornerRadius: Theme.Radius.control).stroke(Theme.border.opacity(on ? 1 : 0), lineWidth: 1))
            .trigonAnimation(value: on)
            .contentShape(Rectangle())
    }
}

struct BarDivider: View {
    var body: some View { Rectangle().fill(Theme.border).frame(width: 1, height: 24).padding(.horizontal, Theme.Space.sm) }
}

/// The selection's bar beside the navigation bar: what a tap selects (Auto, Bodies, Faces,
/// Edges), Add for picking several with fingers alone, and how much is selected, with Clear.
struct SelectionBar: View {
    @Binding var filter: SelectionFilter
    @Binding var adding: Bool
    let count: Int
    var clear: () -> Void
    var selectAll: () -> Void
    /// Deletes what is selected (whole bodies), with the Delete key; nil when nothing can be.
    var deleteSelected: (() -> Void)?
    /// Esc clears the selection (not while a dialog has Esc for Cancel).
    var escapeClears = true

    var body: some View {
        HStack(spacing: Theme.Space.xxs) {
            ForEach(SelectionFilter.allCases) { f in
                BarTile(icon: f.icon, label: "Select \(f.rawValue)", on: filter == f) { filter = f }
                    .help("Select \(f.rawValue.lowercased())")
            }
            BarDivider()
            BarTile(icon: "tg_sel_add", label: adding ? "Adding to selection" : "Add to selection", on: adding) { adding.toggle() }
                .help("Add to the selection with each tap (⇧ or ⌘ for one)")
            // How much is selected, and Clear; the slot keeps its width so the bars never shift.
            HStack(spacing: Theme.Space.none) {
                Text(count > 0 ? "\(count)" : "")
                    .font(Theme.font(.body, weight: .semibold, monospacedDigits: true))
                    .foregroundStyle(Theme.text)
                    .frame(width: 22)
                    .accessibilityLabel("\(count) selected")
                Button(action: clear) {
                    Image(systemName: "xmark").font(Theme.font(.caption, weight: .semibold)).foregroundStyle(Theme.text)
                        .frame(width: 40, height: 40).contentShape(Rectangle())
                }
                .buttonStyle(.plain)
                .opacity(count > 0 ? 1 : 0)
                .disabled(count == 0)
                .help("Clear the selection (Esc)")
                .accessibilityLabel("Clear selection")
            }
            .trigonAnimation(value: count > 0)
        }
        .padding(Theme.Space.xs)
        .glassPane()
        .background {
            // Esc clears, ⌘A selects every body (hidden buttons, so the shortcuts work anywhere).
            if escapeClears { Button("", action: clear).keyboardShortcut(.escape, modifiers: []).hidden() }
            Button("", action: selectAll).keyboardShortcut("a", modifiers: .command).hidden()
            if let deleteSelected { Button("", action: deleteSelected).keyboardShortcut(.delete, modifiers: []).hidden() }
        }
    }
}

/// A feature's menu, alike in the Browser and the History bar: edit it (a sketch: open it),
/// suppress it, move it a step earlier or later, delete it.
struct FeatureMenu: View {
    let feature: Feature
    let timeline: [Feature]
    var select: (Feature) -> Void
    var editSketch: (Feature) -> Void
    var act: (Feature, FeatureAction) -> Void
    var rename: (Feature) -> Void = { _ in }

    var body: some View {
        let index = timeline.firstIndex { $0.id == feature.id } ?? 0
        // Why it fails (or warns), first.
        if let problem = feature.error ?? feature.warning {
            Section(feature.error != nil ? "Fails to build" : "Warning") { Text(EngineMessage.friendly(problem)) }
        }
        if feature.kind == "Sketch" { Button("Edit Sketch", systemImage: "pencil") { editSketch(feature) } }
        Button("Edit", systemImage: "slider.horizontal.3") { select(feature) }
        Button("Rename…", systemImage: "character.cursor.ibeam") { rename(feature) }
        ForEach(FeatureAction.allCases) { a in
            Button(a.title(suppressed: feature.suppressed), systemImage: a.icon(suppressed: feature.suppressed),
                   role: a == .delete ? .destructive : nil) { act(feature, a) }
                .disabled(a.command(name: feature.name, suppressed: feature.suppressed, index: index, count: timeline.count) == nil)
        }
    }
}

/// The History bar: the design's steps in order as icons, the marker after the active ones,
/// and the controls that move it.
struct HistoryBar: View {
    let features: [Feature]
    var select: (Feature) -> Void
    var roll: (Any) -> Void
    var act: (Feature, FeatureAction) -> Void = { _, _ in }
    var editSketch: (Feature) -> Void = { _ in }
    var rename: (Feature) -> Void = { _ in }
    /// A chip dragged onto another: the engine's command to move the feature there.
    var reorder: (String, [String: Any]) -> Void = { _, _ in }
    /// Where a drag of the marker has rolled history to while the engine catches up, and where
    /// the marker was when the drag began.
    @State private var scrubTo: Int?
    @State private var dragFrom: Int?
    /// A feature being moved by taps: chosen Move To…, then the chip where it goes is tapped.
    @State private var moving: Feature?
    @Environment(\.accessibilityReduceMotion) private var reduceMotion

    /// One feature's width in the strip (icon, padding and spacing): a drag this far is a step.
    private static let itemWidth: CGFloat = 32
    private static let gap: CGFloat = 6
    private static var stepWidth: CGFloat { itemWidth + gap }
    private static let inset: CGFloat = 8

    var body: some View {
        let active = features.filter { !$0.rolledBack }.count
        let shown = scrubTo ?? active
        HStack(spacing: Theme.Space.lg) {
            SectionCaption("HISTORY")
            HStack(spacing: Theme.Space.none) {
                step("tg_step_first", "To the start") { roll(0) }
                step("tg_step_prev", "Step back") { roll(max(0, active - 1)) }
                step("tg_step_next", "Step forward") { roll(min(features.count, active + 1)) }
                step("tg_step_last", "To the end") { roll("end") }
            }
            if features.isEmpty {
                Text(EmptyState.emptyHistory)
                    .font(Theme.font(.caption)).foregroundStyle(Theme.dim)
                    .lineLimit(1)
                    .frame(maxWidth: .infinity, alignment: .leading)
            } else {
            ScrollViewReader { reader in
                ScrollView(.horizontal, showsIndicators: false) {
                    HStack(spacing: Self.gap) {
                        ForEach(Array(features.enumerated()), id: \.element.id) { i, f in
                            Button {
                                // Moving a feature: this chip is where it goes.
                                if let m = moving, let from = features.firstIndex(of: m) {
                                    if let (c, p) = FeatureAction.reorder(dropped: FeatureAction.dragPayload(m.name), onto: i, from: from, count: features.count) {
                                        reorder(c, p)
                                    }
                                    moving = nil
                                } else {
                                    select(f)
                                }
                            } label: {
                                SCIcon(name: FeatureIcon.of(f.kind), size: Theme.Icon.tile)
                                    .padding(Theme.Space.sm)
                                    .background(f.error != nil ? Theme.danger.opacity(0.35) : Theme.field, in: RoundedRectangle(cornerRadius: Theme.chipRadius))
                                    .opacity(i >= shown || f.suppressed ? 0.35 : 1)
                                    .overlay(RoundedRectangle(cornerRadius: Theme.chipRadius)
                                        .stroke(Theme.text, lineWidth: moving?.id == f.id ? 2 : 0))
                                    .trigonAnimation(Theme.Motion.quick, value: shown)
                            }
                            .help(f.name)
                            // Held and dragged onto another chip, the feature moves there.
                            .draggable(FeatureAction.dragPayload(f.name)) {
                                SCIcon(name: FeatureIcon.of(f.kind), size: Theme.Icon.tile).padding(Theme.Space.sm)
                                    .background(Theme.field, in: RoundedRectangle(cornerRadius: Theme.chipRadius))
                            }
                            .dropDestination(for: String.self) { items, _ in
                                guard let item = items.first, let from = features.firstIndex(where: { FeatureAction.dragPayload($0.name) == item }),
                                      let (c, p) = FeatureAction.reorder(dropped: item, onto: i, from: from, count: features.count) else { return false }
                                reorder(c, p)
                                return true
                            }
                            .contextMenu {
                                FeatureMenu(feature: f, timeline: features, select: select, editSketch: editSketch, act: act, rename: rename)
                                Button("Roll History Here", systemImage: "arrow.uturn.backward") { roll(i + 1) }
                                Button("Move To…", systemImage: "arrow.left.arrow.right") { moving = f }
                            }
                            .id(i)
                        }
                    }
                    .padding(.horizontal, Self.inset)
                    .padding(.trailing, Theme.Space.xl) // room for the marker after the last feature
                    // The marker slides over the strip (one view throughout, so a drag never breaks),
                    // in the gap after the last feature in effect.
                    .overlay(alignment: .leading) {
                        marker(active: active)
                            .offset(x: Self.inset + CGFloat(shown) * Self.stepWidth - Self.gap / 2 - 13)
                            .trigonAnimation(dragFrom == nil ? Theme.Motion.spring : Theme.Motion.interactive, value: shown)
                    }
                    .coordinateSpace(.named("history"))
                }
                .onChange(of: shown) { withAnimation(Theme.Motion.resolve(Theme.Motion.quick, reduceMotion: reduceMotion)) { reader.scrollTo(max(0, shown - 1), anchor: .center) } }
            }
            }
        }
        .buttonStyle(.plain)
        .foregroundStyle(Theme.text)
        .padding(.horizontal, Theme.Space.xl).padding(.vertical, Theme.Space.xs)
        .glassPane()
        // Moving a feature: what to do, above the strip (the strip itself keeps its layout, so
        // the chips stay where the finger expects them).
        .overlay(alignment: .topLeading) {
            if let m = moving {
                HStack(spacing: Theme.Space.lg) {
                    Text("Tap where \(m.name) goes").font(Theme.font(.body, weight: .semibold))
                    Button("Cancel") { moving = nil }.font(Theme.font(.body)).foregroundStyle(Theme.dim)
                }
                .fixedSize()
                .padding(.horizontal, Theme.Space.xl).frame(height: 36)
                .glassPane(Theme.controlRadius)
                .offset(y: -44)
                .transition(.opacity)
            }
        }
        .trigonAnimation(value: moving?.id)
        // The engine has rolled to where the marker was dragged: the marker is history's again.
        .onChange(of: active) { if active == scrubTo, dragFrom == nil { scrubTo = nil } }
    }

    /// History's marker: a handle to drag through the timeline, one feature per step, with a
    /// tick at each; the model rolls as it goes.
    private func marker(active: Int) -> some View {
        VStack(spacing: Theme.Space.xxs) {
            Circle().fill(Theme.text).frame(width: 9, height: 9)
            Capsule().fill(Theme.text).frame(width: 3, height: 22)
        }
        .frame(width: 26, height: 40)
        .contentShape(Rectangle())
        .gesture(
            DragGesture(minimumDistance: 2, coordinateSpace: .named("history"))
                .onChanged { g in
                    let from = dragFrom ?? (scrubTo ?? active)
                    if dragFrom == nil { dragFrom = from }
                    let to = max(0, min(features.count, from + Int((g.translation.width / Self.stepWidth).rounded())))
                    guard to != (scrubTo ?? active) else { return }
                    scrubTo = to
                    Haptics.tick()
                    roll(to)
                }
                .onEnded { _ in
                    dragFrom = nil
                    if scrubTo == active { scrubTo = nil }
                }
        )
        .help("Drag to roll history back and forward")
        .accessibilityLabel("History marker")
        .accessibilityValue("After \(scrubTo ?? active) of \(features.count)")
        .accessibilityAdjustableAction { direction in
            let now = scrubTo ?? active
            let to = direction == .increment ? min(features.count, now + 1) : max(0, now - 1)
            if to != now { roll(to) }
        }
    }

    /// A history step button: drawn small, big enough for a finger.
    private func step(_ icon: String, _ label: String, _ action: @escaping () -> Void) -> some View {
        Button(action: action) {
            SCIcon(name: icon, size: Theme.Icon.tree)
                .opacity(features.isEmpty ? 0.35 : 1)
                .frame(width: 34, height: 34)
                .contentShape(Rectangle())
        }
        .accessibilityLabel(label)
        .disabled(features.isEmpty)
    }
}

/// A light tick under the finger (iPad) or on the trackpad (Mac) as something snaps.
enum Haptics {
    static func tick() {
        #if os(iOS)
        UISelectionFeedbackGenerator().selectionChanged()
        #else
        NSHapticFeedbackManager.defaultPerformer.perform(.alignment, performanceTime: .now)
        #endif
    }
}

// MARK: Command dialog

// MARK: Panel Anatomy

/// Compact in-panel empty state explaining why a section is empty and what to do next.
struct EmptyHint: View {
    let icon: String
    let title: String
    let detail: String

    var body: some View {
        HStack(alignment: .top, spacing: Theme.Space.md) {
            Image(systemName: icon)
                .font(Theme.font(.heading))
                .foregroundStyle(Theme.dim)
                .frame(width: 20, alignment: .center)
            VStack(alignment: .leading, spacing: Theme.Space.xxs) {
                Text(title).font(Theme.font(.body, weight: .semibold)).foregroundStyle(Theme.text)
                Text(detail).font(Theme.font(.caption)).foregroundStyle(Theme.dim).fixedSize(horizontal: false, vertical: true)
            }
        }
        .frame(maxWidth: .infinity, alignment: .leading)
        .padding(Theme.Space.lg)
        .background(Theme.field, in: RoundedRectangle(cornerRadius: Theme.Radius.field))
    }
}

/// Floating guidance card over a fresh empty design, offering one-tap starting commands.
struct EmptyDesignPrompt: View {
    var newSketch: () -> Void
    var addBox: () -> Void
    var addCylinder: () -> Void

    var body: some View {
        VStack(spacing: Theme.Space.lg) {
            VStack(spacing: Theme.Space.xs) {
                Text(EmptyState.emptyDesignTitle).font(Theme.font(.heading, weight: .semibold))
                Text(EmptyState.emptyDesignDetail)
                    .font(Theme.font(.caption)).foregroundStyle(Theme.dim)
                    .multilineTextAlignment(.center)
                    .fixedSize(horizontal: false, vertical: true)
            }
            HStack(spacing: Theme.Space.md) {
                action("tg_sketch", "New Sketch", action: newSketch)
                action("tg_box", "Box", action: addBox)
                action("tg_cylinder", "Cylinder", action: addCylinder)
            }
        }
        .padding(Theme.Space.panel)
        .frame(maxWidth: 340)
        .foregroundStyle(Theme.text)
        .glassPane()
    }

    private func action(_ icon: String, _ title: String, action: @escaping () -> Void) -> some View {
        Button(action: action) {
            HStack(spacing: Theme.Space.xs) {
                SCIcon(name: icon, size: Theme.Icon.tree)
                Text(title).font(Theme.font(.body, weight: .medium))
            }
            .padding(.horizontal, Theme.Space.lg).padding(.vertical, Theme.Space.sm)
            .background(Theme.field, in: Capsule())
            .contentShape(Capsule())
        }
        .buttonStyle(RibbonButtonStyle())
    }
}

/// A panel's title row: icon, title, optional trailing detail (e.g. sheet scale), and close target.
struct PanelHeader: View {
    let icon: String
    let title: String
    var detail: String? = nil
    var close: (() -> Void)? = nil

    var body: some View {
        HStack(spacing: Theme.Space.md) {
            SCIcon(name: icon, size: Theme.Icon.panel)
            Text(title).font(Theme.font(.heading, weight: .semibold)).lineLimit(1)
            Spacer(minLength: Theme.Space.sm)
            if let detail, !detail.isEmpty {
                Text(detail).font(Theme.font(.caption)).foregroundStyle(Theme.dim).lineLimit(1)
            }
            if let close {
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
}

/// One captioned section inside a panel: optional hairline above, small-caps caption, and fields.
struct PanelSection<Content: View>: View {
    let title: String
    var divider = false
    let content: Content

    init(_ title: String, divider: Bool = false, @ViewBuilder content: () -> Content) {
        self.title = title
        self.divider = divider
        self.content = content()
    }

    var body: some View {
        VStack(alignment: .leading, spacing: Theme.Space.md) {
            if divider {
                Rectangle().fill(Theme.border).frame(height: 1)
            }
            SectionCaption(title)
            content
        }
    }
}

/// One horizontal field row inside a panel: dim label on the left, control filling the right.
struct PanelField<Content: View>: View {
    let label: String
    var labelWidth: CGFloat = 80
    let content: Content

    init(_ label: String, labelWidth: CGFloat = 80, @ViewBuilder content: () -> Content) {
        self.label = label
        self.labelWidth = labelWidth
        self.content = content()
    }

    var body: some View {
        HStack(alignment: .center, spacing: Theme.Space.lg) {
            Text(label).font(Theme.font(.body)).foregroundStyle(Theme.dim)
                .frame(width: labelWidth, alignment: .leading)
            HStack(spacing: Theme.Space.md) { content }
                .frame(maxWidth: .infinity, alignment: .leading)
        }
    }
}

/// Actions pinned at the foot of a panel, separated from fields by a hairline rule.
struct PanelFooter<Content: View>: View {
    let content: Content

    init(@ViewBuilder content: () -> Content) {
        self.content = content()
    }

    var body: some View {
        VStack(alignment: .leading, spacing: Theme.Space.md) {
            Rectangle().fill(Theme.border).frame(height: 1)
            content
        }
    }
}

/// The unified anatomy for every right-hand panel and dialog:
/// header at the top, captioned sections of fields in the middle, and actions at the foot.
struct PanelPane<Content: View, Footer: View>: View {
    let icon: String
    let title: String
    var detail: String? = nil
    var close: (() -> Void)? = nil
    var scrollable = false
    var maxScrollHeight: CGFloat = 520
    var showFooter = true
    let content: Content
    let footer: Footer

    init(
        icon: String,
        title: String,
        detail: String? = nil,
        close: (() -> Void)? = nil,
        scrollable: Bool = false,
        maxScrollHeight: CGFloat = 520,
        showFooter: Bool = true,
        @ViewBuilder content: () -> Content,
        @ViewBuilder footer: () -> Footer
    ) {
        self.icon = icon
        self.title = title
        self.detail = detail
        self.close = close
        self.scrollable = scrollable
        self.maxScrollHeight = maxScrollHeight
        self.showFooter = showFooter
        self.content = content()
        self.footer = footer()
    }

    init(
        icon: String,
        title: String,
        detail: String? = nil,
        close: (() -> Void)? = nil,
        scrollable: Bool = false,
        maxScrollHeight: CGFloat = 520,
        @ViewBuilder content: () -> Content
    ) where Footer == EmptyView {
        self.icon = icon
        self.title = title
        self.detail = detail
        self.close = close
        self.scrollable = scrollable
        self.maxScrollHeight = maxScrollHeight
        self.showFooter = false
        self.content = content()
        self.footer = EmptyView()
    }

    var body: some View {
        VStack(alignment: .leading, spacing: Theme.Space.lg) {
            PanelHeader(icon: icon, title: title, detail: detail, close: close)
            if scrollable {
                ScrollView {
                    VStack(alignment: .leading, spacing: Theme.Space.lg) {
                        content
                    }
                    .frame(maxWidth: .infinity, alignment: .leading)
                }
                .frame(maxHeight: maxScrollHeight)
                .fixedSize(horizontal: false, vertical: true)
            } else {
                VStack(alignment: .leading, spacing: Theme.Space.lg) {
                    content
                }
                .frame(maxWidth: .infinity, alignment: .leading)
            }
            if showFooter {
                PanelFooter { footer }
            }
        }
        .padding(Theme.Space.panel)
        .frame(width: Theme.panelWidth, alignment: .leading)
        .foregroundStyle(Theme.text)
        .glassPane()
    }
}

/// A command's dialog on the right, as SolidCraft's: its selection field (filled by picks in
/// the viewport), its values, the operation, and Cancel / OK.
struct DialogPanel: View {
    @Binding var dialog: CommandDialog
    let profileCount: Int
    var ok: () -> Void
    var cancel: () -> Void
    var canOK: Bool
    /// Why these values cannot make the feature (its live preview failed), shown above OK.
    var problem: String? = nil

    private var hasPicks: Bool { !dialog.command.spec.picks.isEmpty }
    private var hasParameters: Bool { !dialog.command.values.isEmpty || !dialog.command.choices.isEmpty }

    var body: some View {
        PanelPane(icon: dialog.command.icon, title: dialog.command.rawValue, close: cancel) {
            if hasPicks {
                PanelSection("Selection") {
                    ForEach(dialog.command.spec.picks, id: \.key) { pick in
                        PanelField(pick.label) {
                            let n = pick.accepts == .profiles ? dialog.profiles.count : (dialog.fields[pick.key] ?? []).count
                            let active = pick.accepts == .profiles || dialog.active == pick.key
                            Button { if pick.accepts != .profiles { dialog.active = pick.key } } label: {
                                Text(n == 0 ? pick.empty : pick.accepts == .sketches
                                     ? (dialog.fields[pick.key] ?? []).compactMap(\.sketch).joined(separator: ", ") : "\(n) selected")
                                    .lineLimit(1)
                                    .font(Theme.font(.body))
                                    .foregroundStyle(n == 0 ? Theme.dim : Theme.text)
                                    .frame(maxWidth: .infinity, alignment: .leading)
                                    .padding(.horizontal, Theme.Space.md).padding(.vertical, Theme.Space.sm)
                                    .background(Theme.accent.opacity(active ? 0.22 : 0), in: RoundedRectangle(cornerRadius: Theme.Radius.field))
                                    .overlay(RoundedRectangle(cornerRadius: Theme.Radius.field).stroke(active ? Theme.accent : Theme.border))
                                    .trigonAnimation(value: active)
                                    .contentShape(Rectangle())
                            }
                            .buttonStyle(.plain)
                        }
                        if pick.accepts == .profiles {
                            Text(profileCount == 0 ? "Finish a sketch with a closed profile first." : "Tap the profiles to \(dialog.command.rawValue.lowercased()); none picked takes them all.")
                                .font(Theme.font(.caption)).foregroundStyle(Theme.dim)
                        }
                    }
                }
            }
            if hasParameters {
                PanelSection("Parameters", divider: hasPicks) {
                    ForEach(dialog.command.values, id: \.0) { name, _, unit in
                        PanelField(name) {
                            HStack(spacing: Theme.Space.xs) {
                                // A length in the units shown; kept (and sent) in mm.
                                TextField(name, value: Binding(get: { dialog.shown(name) }, set: { dialog.setShown(name, $0) }),
                                          format: .number.precision(.fractionLength(0...4)).grouping(.never))
                                    .textFieldStyle(.plain)
                                    .font(Theme.font(.body, monospacedDigits: true))
                                    #if os(iOS)
                                    // With a minus key: a taper, an offset or an angle can be negative.
                                    .keyboardType(.numbersAndPunctuation)
                                    #endif
                                Text(CommandDialog.unitLabel(unit)).font(Theme.font(.caption)).foregroundStyle(Theme.dim)
                            }
                            .padding(.horizontal, Theme.Space.md).padding(.vertical, Theme.Space.sm)
                            .background(Theme.field, in: RoundedRectangle(cornerRadius: Theme.Radius.field))
                        }
                    }
                    ForEach(dialog.command.choices, id: \.0) { key, label, _ in
                        PanelField(label) { choicePicker(key, label, dialog.options(for: key)) }
                    }
                }
            }
            if dialog.command.hasOperation {
                PanelSection("Operation", divider: hasPicks || hasParameters) {
                    Picker("Operation", selection: $dialog.operation) {
                        Text("New").tag("new")
                        Text("Join").tag("join")
                        Text("Cut").tag("cut")
                    }
                    .labelsHidden()
                    .pickerStyle(.segmented)
                }
            }
            if let problem {
                Label(problem, systemImage: "exclamationmark.triangle.fill")
                    .font(Theme.font(.caption)).foregroundStyle(Theme.danger)
                    .fixedSize(horizontal: false, vertical: true)
                    .transition(.opacity)
            }
        } footer: {
            HStack {
                Spacer()
                Button("Cancel", action: cancel)
                    .padding(.horizontal, Theme.Space.panel).padding(.vertical, Theme.Space.sm)
                    .background(Theme.field, in: RoundedRectangle(cornerRadius: Theme.Radius.field))
                    .keyboardShortcut(.cancelAction)
                Button("OK", action: ok)
                    .padding(.horizontal, Theme.Space.xxl).padding(.vertical, Theme.Space.sm)
                    .foregroundStyle(canOK ? Theme.graphite : Theme.dim)
                    .background(canOK ? Theme.accent : Theme.field, in: RoundedRectangle(cornerRadius: Theme.Radius.field))
                    .disabled(!canOK)
                    .keyboardShortcut(.return, modifiers: [])
            }
            .buttonStyle(.plain)
            .font(Theme.font(.body, weight: .semibold))
        }
    }

    /// A choice: segments for up to three options, else a menu.
    @ViewBuilder private func choicePicker(_ key: String, _ label: String, _ options: [(String, String)]) -> some View {
        let selection = Binding<String>(get: { dialog.choices[key] ?? options.first?.0 ?? "" }, set: { dialog.choices[key] = $0 })
        let picker = Picker(label, selection: selection) {
            ForEach(options, id: \.0) { option in Text(option.1).tag(option.0) }
        }
        .labelsHidden()
        if options.count <= 3 { picker.pickerStyle(.segmented) } else { ChoiceMenu(title: label, selection: selection, options: options) }
    }
}

/// A choice from a menu, drawn as Trigon's fields are (a menu picker's own label takes the
/// system's 17-point type, whatever font it is given).
struct ChoiceMenu<Value: Hashable>: View {
    let title: String
    @Binding var selection: Value
    let options: [(Value, String)]

    private var current: String { options.first { $0.0 == selection }?.1 ?? "" }

    var body: some View {
        Menu {
            Picker(title, selection: $selection) {
                ForEach(options.indices, id: \.self) { i in Text(options[i].1).tag(options[i].0) }
            }
        } label: {
            HStack(spacing: Theme.Space.sm) {
                Text(current).font(Theme.font(.title)).lineLimit(1)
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
        .fixedSize()
        .accessibilityLabel(title)
        .accessibilityValue(current)
    }
}

// MARK: Axis triad
