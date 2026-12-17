import PDFKit
import SwiftUI

/// The Drawing workspace's sheet: size, orientation, projection and what it notes, the parts
/// list (bill of materials) among them.
struct SheetOptions: Equatable {
    var sheet = "A3"
    var landscape = true
    var thirdAngle = false
    var dimensions = true
    var holes = true
    var partsList = false
    /// The top view's holes tagged and listed in a table.
    var holeTable = false
    /// The top view's smallest hole (or its middle) drawn twice as large.
    var detail = false
    /// The view drawn cut through the part's middle (SECTION A-A); empty for none.
    var section = ""
    /// Full (one plane through the middle), half (only the view's right half cut) or offset
    /// (the plane stepping between depths along the view, through features not in line).
    var sectionKind = "full"
    /// The plane's distance from the part's middle, toward the viewer (mm): for an offset
    /// section, where it starts, left of the first step.
    var sectionDepth = 0.0
    /// An offset section's steps, left to right: from `at` (mm from the part's middle, along
    /// the view) on, the plane is `depth` from the middle.
    var sectionSteps: [SectionStep] = [SectionStep(at: 0, depth: 10)]

    static let sheets = ["A4", "A3", "A2", "A1", "A0"]
    /// The views a section can cut: the principal views on the sheet.
    static let sections = ["Front", "Top", "Right"]

    /// As `tc_drawing_with` takes them.
    var json: [String: Any] {
        var j: [String: Any] = ["sheet": sheet, "orientation": landscape ? "Landscape" : "Portrait",
                                "projection": thirdAngle ? "ThirdAngle" : "FirstAngle",
                                "dimensions": dimensions, "hole_diameters": holes, "parts_list": partsList]
        if !section.isEmpty {
            let offset = sectionKind == "half" ? 0.0 : sectionDepth
            var cut: [String: Any] = ["view": section, "offset": offset, "half": sectionKind == "half"]
            if sectionKind == "offset" {
                cut["steps"] = sectionSteps.sorted { $0.at < $1.at }.map { ["at": $0.at, "offset": $0.depth] }
            }
            j["section"] = cut
        }
        if holeTable { j["hole_table"] = "Top" }
        if detail { j["detail"] = ["view": "Top", "factor": 2.0] }
        return j
    }
}

/// A step of an offset section.
struct SectionStep: Equatable, Identifiable {
    var id = UUID()
    var at: Double
    var depth: Double
}

/// The drawing on its sheet, filling the workspace: pinch and scroll to read it.
struct DrawingCanvas: View {
    let pdf: URL?
    let error: String?
    let making: Bool

    var body: some View {
        ZStack {
            if let pdf, let doc = PDFDocument(url: pdf) {
                PDFPreview(document: doc).id(pdf.path + "\(doc.pageCount)")
            } else if let error {
                ContentUnavailableView("No drawing", systemImage: "doc.richtext", description: Text(error))
            }
            if making {
                ProgressView("Drawing…").padding(Theme.Space.xxl).glassPane()
            }
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity)
        .background(Theme.graphite.opacity(0.92), in: RoundedRectangle(cornerRadius: Theme.Radius.pane))
        .clipShape(RoundedRectangle(cornerRadius: Theme.Radius.pane))
        .overlay(RoundedRectangle(cornerRadius: Theme.Radius.pane).stroke(Theme.border))
    }
}

/// The Sheet panel: change the sheet, and the drawing follows.
struct SheetPanel: View {
    @Binding var options: SheetOptions
    let note: String
    let pdf: URL?
    let dxf: URL?

    var body: some View {
        VStack(alignment: .leading, spacing: Theme.Space.xl) {
            HStack(spacing: Theme.Space.md) {
                SCIcon(name: "tg_ws_drawing", size: 20)
                Text("Sheet").font(Theme.font(.title, weight: .semibold))
                Spacer()
                if !note.isEmpty { Text(note).font(Theme.font(.caption)).foregroundStyle(Theme.dim) }
            }
            row("Size") {
                Picker("Size", selection: $options.sheet) { ForEach(SheetOptions.sheets, id: \.self) { Text($0).tag($0) } }
                    .labelsHidden().pickerStyle(.segmented)
            }
            row("Orientation") {
                Picker("Orientation", selection: $options.landscape) { Text("Landscape").tag(true); Text("Portrait").tag(false) }
                    .labelsHidden().pickerStyle(.segmented)
            }
            row("Projection") {
                Picker("Projection", selection: $options.thirdAngle) { Text("First angle").tag(false); Text("Third angle").tag(true) }
                    .labelsHidden().pickerStyle(.segmented)
            }
            row("Section") {
                Picker("Section", selection: $options.section) {
                    Text("None").tag("")
                    ForEach(SheetOptions.sections, id: \.self) { Text($0).tag($0) }
                }
                .labelsHidden().pickerStyle(.segmented)
            }
            if !options.section.isEmpty {
                Picker("Cut", selection: $options.sectionKind) {
                    Text("Full").tag("full"); Text("Half").tag("half"); Text("Offset").tag("offset")
                }
                .labelsHidden().pickerStyle(.segmented)
                if options.sectionKind != "half" {
                    number(options.sectionKind == "offset" ? "Plane starts at" : "Plane at", $options.sectionDepth, "mm toward you")
                }
                if options.sectionKind == "offset" {
                    ForEach($options.sectionSteps) { $step in
                        HStack(spacing: Theme.Space.sm) {
                            number("Step at", $step.at, "mm")
                            number("to", $step.depth, "mm")
                            Button { options.sectionSteps.removeAll { $0.id == step.id } } label: {
                                Image(systemName: "minus.circle").font(Theme.font(.body)).frame(width: 24, height: 24)
                            }
                            .buttonStyle(.plain).foregroundStyle(Theme.dim)
                            .disabled(options.sectionSteps.count < 2)
                            .accessibilityLabel("Remove step")
                        }
                    }
                    Button {
                        let last = options.sectionSteps.map(\.at).max() ?? 0
                        options.sectionSteps.append(SectionStep(at: last + 10, depth: 0))
                    } label: { Label("Add step", systemImage: "plus").font(Theme.font(.body, weight: .medium)) }
                    .buttonStyle(.plain)
                }
            }
            Toggle("Overall dimensions", isOn: $options.dimensions).font(Theme.font(.body)).tint(Theme.accent)
            Toggle("Hole diameters", isOn: $options.holes).font(Theme.font(.body)).tint(Theme.accent)
            Toggle("Parts list", isOn: $options.partsList).font(Theme.font(.body)).tint(Theme.accent)
            Toggle("Hole table", isOn: $options.holeTable).font(Theme.font(.body)).tint(Theme.accent)
            Toggle("Detail view", isOn: $options.detail).font(Theme.font(.body)).tint(Theme.accent)
            Rectangle().fill(Theme.border).frame(height: 1)
            HStack(spacing: Theme.Space.lg) {
                if let pdf { ShareLink(item: pdf) { Label("PDF", systemImage: "square.and.arrow.up") } }
                if let dxf { ShareLink(item: dxf) { Label("DXF", systemImage: "square.and.arrow.up") } }
            }
            .font(Theme.font(.body, weight: .semibold))
            .buttonStyle(.plain)
        }
        .padding(Theme.Space.panel)
        .frame(width: Theme.panelWidth)
        .foregroundStyle(Theme.text)
        .glassPane()
    }

    /// A number in mm with its label.
    private func number(_ label: String, _ value: Binding<Double>, _ unit: String) -> some View {
        HStack(spacing: Theme.Space.xs) {
            Text(label).font(Theme.font(.caption)).foregroundStyle(Theme.dim)
            TextField(label, value: value, format: .number)
                .textFieldStyle(.plain).font(Theme.font(.body, monospacedDigits: true))
                #if os(iOS)
                .keyboardType(.numbersAndPunctuation)
                #endif
                .frame(minWidth: 36)
            Text(unit).font(Theme.font(.caption)).foregroundStyle(Theme.dim)
        }
        .padding(.horizontal, Theme.Space.md).padding(.vertical, Theme.Space.xs)
        .background(Theme.field, in: RoundedRectangle(cornerRadius: Theme.Radius.field))
    }

    private func row<C: View>(_ label: String, @ViewBuilder _ content: () -> C) -> some View {
        VStack(alignment: .leading, spacing: Theme.Space.sm) {
            Text(label).font(Theme.font(.caption)).foregroundStyle(Theme.dim)
            content()
        }
    }
}
