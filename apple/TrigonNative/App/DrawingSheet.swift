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

    var body: some View {
        SheetFrame(title: "Drawing", detail: result.note.isEmpty ? nil : result.note) {
            if let pdf = result.pdf { ShareLink("PDF", item: pdf) }
            if let dxf = result.dxf { ShareLink("DXF", item: dxf) }
        } content: {
            if let pdf = result.pdf, let doc = PDFDocument(url: pdf) {
                PDFPreview(document: doc)
            } else {
                ContentUnavailableView("No drawing", systemImage: "doc.richtext", description: Text(result.error ?? "The drawing was not made."))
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
