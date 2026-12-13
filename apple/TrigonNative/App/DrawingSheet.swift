import PDFKit
import SwiftUI

/// A drawing made, ready to show and share.
struct DrawingResult: Identifiable {
    let id = UUID()
    var pdf: URL?
    var dxf: URL?
    var note: String
    var error: String?
}

/// The drawing in Apple's PDF view (pinch to zoom on iPad), with the share sheet for the PDF and
/// for a DXF other CAD tools read.
struct DrawingSheet: View {
    let result: DrawingResult
    @Environment(\.dismiss) private var dismiss

    var body: some View {
        NavigationStack {
            Group {
                if let pdf = result.pdf, let doc = PDFDocument(url: pdf) {
                    PDFPreview(document: doc)
                } else {
                    ContentUnavailableView("No drawing", systemImage: "doc.richtext", description: Text(result.error ?? "The drawing was not made."))
                }
            }
            .navigationTitle(result.note.isEmpty ? "Drawing" : "Drawing, \(result.note)")
            .toolbar {
                ToolbarItem(placement: .cancellationAction) { Button("Done") { dismiss() } }
                if let pdf = result.pdf { ToolbarItem(placement: .primaryAction) { ShareLink("PDF", item: pdf) } }
                if let dxf = result.dxf { ToolbarItem(placement: .primaryAction) { ShareLink("DXF", item: dxf) } }
            }
        }
        .frame(minWidth: 640, minHeight: 480)
    }
}

#if os(iOS)
struct PDFPreview: UIViewRepresentable {
    let document: PDFDocument
    func makeUIView(context: Context) -> PDFView {
        let v = PDFView()
        v.autoScales = true
        v.document = document
        return v
    }
    func updateUIView(_ v: PDFView, context: Context) { v.document = document }
}
#else
struct PDFPreview: NSViewRepresentable {
    let document: PDFDocument
    func makeNSView(context: Context) -> PDFView {
        let v = PDFView()
        v.autoScales = true
        v.document = document
        return v
    }
    func updateNSView(_ v: PDFView, context: Context) { v.document = document }
}
#endif
