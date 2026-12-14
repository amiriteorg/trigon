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
    /// Only the view's right half cut (a half section).
    var halfSection = false

    static let sheets = ["A4", "A3", "A2", "A1", "A0"]
    /// The views a section can cut: the principal views on the sheet.
    static let sections = ["Front", "Top", "Right"]

    /// As `tc_drawing_with` takes them.
    var json: [String: Any] {
        var j: [String: Any] = ["sheet": sheet, "orientation": landscape ? "Landscape" : "Portrait",
                                "projection": thirdAngle ? "ThirdAngle" : "FirstAngle",
                                "dimensions": dimensions, "hole_diameters": holes, "parts_list": partsList]
        if !section.isEmpty { j["section"] = ["view": section, "offset": 0.0, "half": halfSection] }
        if holeTable { j["hole_table"] = "Top" }
        if detail { j["detail"] = ["view": "Top", "factor": 2.0] }
        return j
    }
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
                ProgressView("Drawing…").padding(16).glassPane()
            }
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity)
        .background(Theme.graphite.opacity(0.92), in: RoundedRectangle(cornerRadius: 14))
        .clipShape(RoundedRectangle(cornerRadius: 14))
        .overlay(RoundedRectangle(cornerRadius: 14).stroke(Theme.border))
    }
}

/// The Sheet panel: change the sheet, and the drawing follows.
struct SheetPanel: View {
    @Binding var options: SheetOptions
    let note: String
    let pdf: URL?
    let dxf: URL?

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            HStack(spacing: 8) {
                SCIcon(name: "tg_ws_drawing", size: 20)
                Text("Sheet").font(.system(size: 13, weight: .semibold))
                Spacer()
                if !note.isEmpty { Text(note).font(.system(size: 11)).foregroundStyle(Theme.dim) }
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
                Toggle("Half section", isOn: $options.halfSection).font(.system(size: 12)).tint(Theme.accent)
            }
            Toggle("Overall dimensions", isOn: $options.dimensions).font(.system(size: 12)).tint(Theme.accent)
            Toggle("Hole diameters", isOn: $options.holes).font(.system(size: 12)).tint(Theme.accent)
            Toggle("Parts list", isOn: $options.partsList).font(.system(size: 12)).tint(Theme.accent)
            Toggle("Hole table", isOn: $options.holeTable).font(.system(size: 12)).tint(Theme.accent)
            Toggle("Detail view", isOn: $options.detail).font(.system(size: 12)).tint(Theme.accent)
            Rectangle().fill(Theme.border).frame(height: 1)
            HStack(spacing: 10) {
                if let pdf { ShareLink(item: pdf) { Label("PDF", systemImage: "square.and.arrow.up") } }
                if let dxf { ShareLink(item: dxf) { Label("DXF", systemImage: "square.and.arrow.up") } }
            }
            .font(.system(size: 12, weight: .semibold))
            .buttonStyle(.plain)
        }
        .padding(14)
        .frame(width: 300)
        .foregroundStyle(Theme.text)
        .glassPane()
    }

    private func row<C: View>(_ label: String, @ViewBuilder _ content: () -> C) -> some View {
        VStack(alignment: .leading, spacing: 5) {
            Text(label).font(.system(size: 11)).foregroundStyle(Theme.dim)
            content()
        }
    }
}
