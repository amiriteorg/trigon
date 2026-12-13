import SwiftUI

/// SolidCraft's icon at a size (SVG, vector).
struct SCIcon: View {
    let name: String
    var size: CGFloat = 26
    var body: some View {
        Image(name).resizable().interpolation(.high).scaledToFit().frame(width: size, height: size)
    }
}

// MARK: App controls

/// The app's controls at the start of the ribbon's tab row: the mark, Home, File, Undo and
/// Redo. (The document's name is the window's or the system bar's title.)
struct AppControls: View {
    var onUndo: () -> Void
    var onRedo: () -> Void
    var canUndo: Bool
    var canRedo: Bool
    var fileMenu: AnyView
    @Environment(\.dismiss) private var dismiss

    var body: some View {
        HStack(spacing: 12) {
            Image("TrigonLogo").resizable().interpolation(.high).frame(width: 22, height: 22)
                .accessibilityLabel("Trigon")
            Button { dismiss() } label: { SCIcon(name: "sc_home", size: 17) }.help("Home")
            fileMenu
            Button(action: onUndo) { SCIcon(name: "sc_undo", size: 17) }.disabled(!canUndo).help("Undo")
            Button(action: onRedo) { SCIcon(name: "sc_redo", size: 17) }.disabled(!canRedo).help("Redo")
            Rectangle().fill(Theme.border).frame(width: 1, height: 18)
        }
        .buttonStyle(.plain)
        .foregroundStyle(Theme.text)
        .padding(.leading, 4).padding(.trailing, 6)
    }
}

// MARK: Ribbon

/// The ribbon's tabs, as SolidCraft has them.
enum RibbonTab: String, CaseIterable, Identifiable {
    case model = "Model", surface = "Surface", assemble = "Assemble", insert = "Insert", inspect = "Inspect"
    case manage = "Manage", view = "View", sheetMetal = "Sheet Metal"
    var id: String { rawValue }
}

/// A labelled group of ribbon buttons ("Create ▾").
struct RibbonGroup: View {
    let title: String
    let commands: [ModelCommand]
    var run: (ModelCommand) -> Void
    var body: some View {
        VStack(spacing: 2) {
            HStack(spacing: 2) {
                ForEach(commands) { c in
                    Button { run(c) } label: {
                        VStack(spacing: 3) {
                            SCIcon(name: c.icon, size: 26)
                            Text(c.rawValue).font(.system(size: 10)).lineLimit(1)
                        }
                        .frame(minWidth: 48)
                        .padding(.vertical, 3)
                        .contentShape(Rectangle())
                    }
                    .buttonStyle(.plain)
                    .disabled(!c.available)
                    .opacity(c.available ? 1 : 0.38)
                    .help(c.available ? c.rawValue : "\(c.rawValue): not in the native app yet")
                }
            }
            Text("\(title) ▾").font(.system(size: 10)).foregroundStyle(Theme.dim)
        }
        .padding(.horizontal, 6)
        .overlay(alignment: .trailing) { Rectangle().fill(Theme.border).frame(width: 1).padding(.vertical, 6) }
    }
}

/// The ribbon's tabs (Sketch first while a sketch is open).
struct RibbonTabs: View {
    @Binding var tab: RibbonTab
    let sketching: Bool
    var body: some View {
        HStack(spacing: 2) {
            if sketching { tabButton("Sketch", selected: true) {} }
            ForEach(RibbonTab.allCases) { t in tabButton(t.rawValue, selected: !sketching && tab == t) { tab = t } }
        }
        .foregroundStyle(Theme.text)
    }

    private func tabButton(_ title: String, selected: Bool, action: @escaping () -> Void) -> some View {
        Button(action: action) {
            Text(title)
                .font(.system(size: 12, weight: selected ? .semibold : .regular))
                .lineLimit(1).fixedSize()
                .padding(.horizontal, 10).padding(.vertical, 4)
                .background(selected ? Theme.field : .clear, in: RoundedRectangle(cornerRadius: 6))
        }
        .buttonStyle(.plain)
    }
}

/// The ribbon: the workspace switcher on the left, the tabs, and the open tab's groups; while
/// a sketch is open, its tools.
struct Ribbon: View {
    @Binding var tab: RibbonTab
    let sketching: Bool
    @Binding var tool: SketchTool
    var run: (ModelCommand) -> Void
    var finishSketch: () -> Void
    var endShape: () -> Void
    var controls: AnyView = AnyView(EmptyView())
    /// Whether the tab row shows here; on iPad the tabs are in the system's document bar.
    var showsTabs = true
    @State private var search = ""

    var body: some View {
        HStack(alignment: .top, spacing: 0) {
            // The workspace switcher card.
            VStack(spacing: 3) {
                SCIcon(name: "sc_ws_design", size: 28)
                Text("Design").font(.system(size: 12, weight: .semibold))
                Text("Workspace ▾").font(.system(size: 10)).foregroundStyle(Theme.dim)
            }
            .frame(width: 92)
            .padding(.vertical, 8)
            .overlay(alignment: .top) { Rectangle().fill(Theme.accent).frame(height: 2) }
            .overlay(alignment: .trailing) { Rectangle().fill(Theme.border).frame(width: 1) }
            VStack(alignment: .leading, spacing: 0) {
                if showsTabs {
                    HStack(spacing: 2) {
                        controls
                        // A narrow window scrolls the tabs rather than squeezing them.
                        ScrollView(.horizontal, showsIndicators: false) { RibbonTabs(tab: $tab, sketching: sketching) }
                        Spacer(minLength: 8)
                        searchField.padding(.trailing, 8)
                    }
                    .padding(.top, 4)
                }
                HStack(alignment: .center, spacing: 0) {
                    ScrollView(.horizontal, showsIndicators: false) {
                        HStack(alignment: .top, spacing: 0) {
                            if sketching { sketchGroups } else { groups }
                        }
                        .padding(.vertical, 4)
                    }
                    if !showsTabs && !sketching { searchField.padding(.horizontal, 8) }
                }
            }
        }
        .foregroundStyle(Theme.text)

    }

    private var searchField: some View {
        HStack(spacing: 4) {
            Image(systemName: "magnifyingglass").font(.system(size: 11))
            TextField("Search", text: $search).textFieldStyle(.plain).font(.system(size: 11)).frame(width: 96)
        }
        .padding(.horizontal, 8).padding(.vertical, 3)
        .background(Theme.field, in: RoundedRectangle(cornerRadius: 6))
    }

    @ViewBuilder private var groups: some View {
        let search = self.search.lowercased()
        let match = { (c: ModelCommand) in search.isEmpty || c.rawValue.lowercased().contains(search) }
        switch tab {
        case .model:
            RibbonGroup(title: "Sketch", commands: [.sketch].filter(match), run: run)
            RibbonGroup(title: "Create", commands: [.extrude, .revolve, .hole, .box, .cylinder, .sphere].filter(match), run: run)
            RibbonGroup(title: "Modify", commands: [.fillet, .chamfer, .shell, .pressPull].filter(match), run: run)
            RibbonGroup(title: "Arrange", commands: [.move, .mirror, .pattern].filter(match), run: run)
            RibbonGroup(title: "Configure", commands: [.parameters].filter(match), run: run)
            RibbonGroup(title: "Construct", commands: [.offsetPlane].filter(match), run: run)
        default:
            Text("\(tab.rawValue) tools come to the native app next; the Model tab has what it does now.")
                .font(.system(size: 11)).foregroundStyle(Theme.dim).padding(16)
        }
    }

    @ViewBuilder private var sketchGroups: some View {
        VStack(spacing: 2) {
            HStack(spacing: 2) {
                ForEach(SketchTool.allCases) { t in
                    Button { tool = t; endShape() } label: {
                        VStack(spacing: 3) {
                            SCIcon(name: t == .line ? "sc_line" : t == .rectangle ? "sc_rect" : "sc_circle", size: 26)
                            Text(t.rawValue).font(.system(size: 10))
                        }
                        .frame(minWidth: 52).padding(.vertical, 3)
                        .background(tool == t ? Theme.field : .clear, in: RoundedRectangle(cornerRadius: 6))
                    }
                    .buttonStyle(.plain)
                }
            }
            Text("Create ▾").font(.system(size: 10)).foregroundStyle(Theme.dim)
        }
        .padding(.horizontal, 6)
        VStack(spacing: 2) {
            Button(action: finishSketch) {
                VStack(spacing: 3) {
                    SCIcon(name: "sc_finish", size: 26)
                    Text("Finish Sketch").font(.system(size: 10))
                }
                .frame(minWidth: 70).padding(.vertical, 3)
            }
            .buttonStyle(.plain)
            .keyboardShortcut(.return, modifiers: .command)
            Text("Finish").font(.system(size: 10)).foregroundStyle(Theme.dim)
        }
        .padding(.horizontal, 6)
    }
}

// MARK: Browser

/// The Browser: the document's tree, floating over the viewport's top left.
struct BrowserPanel: View {
    let name: String
    let bodies: [SceneBody]
    let sketches: [Feature]
    let features: [Feature]
    var select: (Feature) -> Void
    @State private var open: Set<String> = ["Bodies"]

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            HStack {
                Text("Browser").font(.system(size: 12, weight: .semibold))
                Spacer()
                Text("\(bodies.count) bod\(bodies.count == 1 ? "y" : "ies") ▾").font(.system(size: 11)).foregroundStyle(Theme.dim)
            }
            .padding(.horizontal, 10).padding(.vertical, 7)
            Divider().overlay(Theme.border)
            ScrollView {
                VStack(alignment: .leading, spacing: 1) {
                    row(name, icon: "sc_component", depth: 0)
                    row("Document Settings", icon: "sc_settings", depth: 1)
                    row("Named Views", icon: "sc_folder", depth: 1)
                    row("Origin", icon: "sc_origin", depth: 1)
                    folder("Bodies") { ForEach(bodies) { b in row(b.name, icon: "sc_body", depth: 2) } }
                    if !sketches.isEmpty {
                        folder("Sketches") { ForEach(sketches) { s in row(s.name, icon: "sc_sketch", depth: 2).onTapGesture { select(s) } } }
                    }
                    folder("Features") {
                        ForEach(features) { f in
                            row(f.name, icon: FeatureIcon.of(f.kind), depth: 2, dim: f.rolledBack || f.suppressed)
                                .onTapGesture { select(f) }
                        }
                    }
                }
                .padding(.vertical, 4)
            }
            .frame(maxHeight: 360)
        }
        .frame(width: 240)
        .foregroundStyle(Theme.text)
        .glassPane()
    }

    private func row(_ title: String, icon: String, depth: Int, dim: Bool = false) -> some View {
        HStack(spacing: 6) {
            SCIcon(name: icon, size: 15)
            Text(title).font(.system(size: 12)).lineLimit(1)
            Spacer()
        }
        .opacity(dim ? 0.45 : 1)
        .padding(.leading, CGFloat(10 + depth * 14)).padding(.vertical, 3)
        .contentShape(Rectangle())
    }

    private func folder<Content: View>(_ title: String, @ViewBuilder content: () -> Content) -> some View {
        VStack(alignment: .leading, spacing: 1) {
            HStack(spacing: 6) {
                SCIcon(name: open.contains(title) ? "sc_disclosure_open" : "sc_disclosure_closed", size: 10)
                SCIcon(name: "sc_folder", size: 15)
                Text(title).font(.system(size: 12))
                Spacer()
            }
            .padding(.leading, 18).padding(.vertical, 3)
            .contentShape(Rectangle())
            .onTapGesture { if open.contains(title) { open.remove(title) } else { open.insert(title) } }
            if open.contains(title) { content() }
        }
    }
}

/// A history step's icon, by its type.
enum FeatureIcon {
    static func of(_ kind: String) -> String {
        switch kind {
        case "Sketch": "sc_sketch"
        case "Extrude": "sc_extrude"
        case "Revolve": "sc_revolve"
        case "Fillet": "sc_fillet"
        case "Chamfer": "sc_chamfer"
        case "Box": "sc_box"
        case "Cylinder": "sc_cylinder"
        case "Sphere": "sc_sphere"
        case "Hole": "sc_hole"
        case "Shell": "sc_shell"
        case "Mirror": "sc_mirror"
        case let k where k.contains("Pattern"): "sc_pattern_circ"
        default: "sc_edit"
        }
    }
}

// MARK: Navigation bar and history

/// The navigation bar at the bottom of the viewport.
struct NavBar: View {
    var fit: () -> Void
    var home: () -> Void
    var view: (String) -> Void
    var body: some View {
        HStack(spacing: 14) {
            SCIcon(name: "sc_orbit", size: 20).help("Orbit: one finger, or drag")
            SCIcon(name: "sc_pan", size: 20).help("Pan: two fingers")
            SCIcon(name: "sc_zoom", size: 20).help("Zoom: pinch")
            Button(action: fit) { SCIcon(name: "sc_fit", size: 20) }.help("Fit")
            Button(action: home) { SCIcon(name: "sc_home", size: 20) }.help("Home view")
            Menu {
                ForEach(["Front", "Back", "Left", "Right", "Top", "Bottom", "Isometric"], id: \.self) { v in Button(v) { view(v) } }
            } label: { SCIcon(name: "sc_lookat", size: 20) }
            .menuIndicator(.hidden)
            .help("Views")
        }
        .buttonStyle(.plain)
        .padding(.horizontal, 16).padding(.vertical, 8)
        .glassPane()
    }
}

/// The History bar: the design's steps in order as icons, the marker after the active ones,
/// and the controls that move it.
struct HistoryBar: View {
    let features: [Feature]
    var select: (Feature) -> Void
    var roll: (Any) -> Void
    var body: some View {
        let active = features.filter { !$0.rolledBack }.count
        HStack(spacing: 10) {
            Text("History").font(.system(size: 12, weight: .semibold))
            HStack(spacing: 8) {
                Button { roll(0) } label: { Image(systemName: "backward.end.fill") }
                Button { roll(max(0, active - 1)) } label: { Image(systemName: "backward.fill") }
                Button { roll(min(features.count, active + 1)) } label: { Image(systemName: "forward.fill") }
                Button { roll("end") } label: { Image(systemName: "forward.end.fill") }
            }
            .font(.system(size: 10))
            ScrollView(.horizontal, showsIndicators: false) {
                HStack(spacing: 4) {
                    ForEach(Array(features.enumerated()), id: \.element.id) { i, f in
                        Button { select(f) } label: {
                            SCIcon(name: FeatureIcon.of(f.kind), size: 20)
                                .padding(3)
                                .background(f.error != nil ? Color.red.opacity(0.35) : Theme.field, in: RoundedRectangle(cornerRadius: 4))
                                .opacity(f.rolledBack || f.suppressed ? 0.35 : 1)
                        }
                        .help(f.name)
                        if i + 1 == active { Rectangle().fill(Theme.text).frame(width: 2, height: 24) }
                    }
                }
            }
        }
        .buttonStyle(.plain)
        .foregroundStyle(Theme.text)
        .padding(.horizontal, 12).padding(.vertical, 6)
        .glassPane()
    }
}

// MARK: Command dialog

/// A command's dialog on the right, as SolidCraft's: its selection field (filled by picks in
/// the viewport), its values, the operation, and Cancel / OK.
struct DialogPanel: View {
    @Binding var dialog: CommandDialog
    let profileCount: Int
    var ok: () -> Void
    var cancel: () -> Void
    var canOK: Bool

    var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            HStack(spacing: 8) {
                SCIcon(name: dialog.command.icon, size: 20)
                Text(dialog.command.rawValue).font(.system(size: 13, weight: .semibold))
                Spacer()
                Button(action: cancel) { Image(systemName: "xmark").font(.system(size: 11, weight: .semibold)) }.buttonStyle(.plain)
            }
            if dialog.command.accepts != nil {
                field(dialog.command.selectionLabel) {
                    let n = dialog.command.accepts == .profiles ? dialog.profiles.count : dialog.picks.count
                    Text(n == 0 ? (dialog.command == .sketch ? "XY plane" : dialog.command == .offsetPlane ? "Base plane" : "Select") : "\(n) selected")
                        .font(.system(size: 12))
                        .foregroundStyle(n == 0 ? Theme.dim : Theme.text)
                        .frame(maxWidth: .infinity, alignment: .leading)
                        .padding(.horizontal, 8).padding(.vertical, 5)
                        .background(Theme.accent.opacity(n == 0 ? 0.0 : 0.25), in: RoundedRectangle(cornerRadius: 5))
                        .overlay(RoundedRectangle(cornerRadius: 5).stroke(Theme.accent.opacity(0.7)))
                }
                if dialog.command.accepts == .profiles {
                    Text(profileCount == 0 ? "Finish a sketch with a closed profile first." : "Tap the profiles to \(dialog.command.rawValue.lowercased()); none picked takes them all.")
                        .font(.system(size: 11)).foregroundStyle(Theme.dim)
                }
            }
            ForEach(dialog.command.values, id: \.0) { name, _, unit in
                field(name) {
                    HStack(spacing: 4) {
                        TextField(name, value: Binding(get: { dialog.values[name] ?? 0 }, set: { dialog.values[name] = $0 }), format: .number)
                            .textFieldStyle(.plain)
                            .font(.system(size: 12).monospacedDigit())
                            #if os(iOS)
                            .keyboardType(.decimalPad)
                            #endif
                        Text(unit).font(.system(size: 11)).foregroundStyle(Theme.dim)
                    }
                    .padding(.horizontal, 8).padding(.vertical, 5)
                    .background(Theme.field, in: RoundedRectangle(cornerRadius: 5))
                }
            }
            ForEach(dialog.command.choices, id: \.0) { key, label, options in
                field(label) { choicePicker(key, label, options) }
            }
            if dialog.command.hasOperation {
                field("Operation") {
                    Picker("Operation", selection: $dialog.operation) {
                        Text("New Body").tag("new")
                        Text("Join").tag("join")
                        Text("Cut").tag("cut")
                    }
                    .labelsHidden()
                    .pickerStyle(.segmented)
                }
            }
            HStack {
                Spacer()
                Button("Cancel", action: cancel)
                    .padding(.horizontal, 14).padding(.vertical, 6)
                    .background(Theme.field, in: RoundedRectangle(cornerRadius: 6))
                Button("OK", action: ok)
                    .padding(.horizontal, 18).padding(.vertical, 6)
                    .foregroundStyle(canOK ? Theme.graphite : Theme.dim)
                    .background(canOK ? Theme.accent : Theme.field, in: RoundedRectangle(cornerRadius: 6))
                    .disabled(!canOK)
                    .keyboardShortcut(.return, modifiers: [])
            }
            .buttonStyle(.plain)
            .font(.system(size: 12, weight: .semibold))
        }
        .padding(14)
        .frame(width: 280)
        .foregroundStyle(Theme.text)
        .glassPane()
    }

    /// A choice: segments for up to three options, else a menu.
    @ViewBuilder private func choicePicker(_ key: String, _ label: String, _ options: [(String, String)]) -> some View {
        let selection = Binding<String>(get: { dialog.choices[key] ?? options.first?.0 ?? "" }, set: { dialog.choices[key] = $0 })
        let picker = Picker(label, selection: selection) {
            ForEach(options, id: \.0) { option in Text(option.1).tag(option.0) }
        }
        .labelsHidden()
        if options.count <= 3 { picker.pickerStyle(.segmented) } else { picker.pickerStyle(.menu) }
    }

    private func field<Content: View>(_ label: String, @ViewBuilder content: () -> Content) -> some View {
        HStack(alignment: .center, spacing: 10) {
            Text(label).font(.system(size: 12)).foregroundStyle(Theme.dim).frame(width: 84, alignment: .leading)
            content()
        }
    }
}

// MARK: Axis triad

/// The world's axes as the view shows them (X red, Y green, Z blue), over the viewport's top
/// right; tapping an axis looks along it.
struct AxisTriad: View {
    let axes: [(SIMD2<Double>, Double)]
    var look: (Int) -> Void
    private let colors: [Color] = [Color(red: 0.92, green: 0.32, blue: 0.30), Color(red: 0.36, green: 0.78, blue: 0.36), Color(red: 0.30, green: 0.55, blue: 0.95)]
    private let names = ["X", "Y", "Z"]

    var body: some View {
        let r: Double = 30
        ZStack {
            Color.clear.glassPane(40)
            // Far axes first, so the near ones draw over them.
            ForEach(axes.indices.sorted { axes[$0].1 < axes[$1].1 }, id: \.self) { i in
                let tip = axes[i].0 * r
                Path { p in p.move(to: .zero); p.addLine(to: CGPoint(x: tip.x, y: tip.y)) }
                    .stroke(colors[i], lineWidth: 2.5)
                    .offset(x: 40, y: 40)
                Button { look(i) } label: {
                    Text(names[i])
                        .font(.system(size: 11, weight: .bold))
                        .foregroundStyle(.white)
                        .frame(width: 20, height: 20)
                        .background(colors[i].opacity(axes[i].1 >= 0 ? 1 : 0.55), in: Circle())
                }
                .buttonStyle(.plain)
                .offset(x: tip.x, y: tip.y)
            }
        }
        .frame(width: 80, height: 80)
    }
}
