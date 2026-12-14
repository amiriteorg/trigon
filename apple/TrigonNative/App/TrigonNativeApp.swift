import SwiftUI

/// Trigon as a native document app on iPad and Mac: Files and Finder open `.trigon` designs,
/// with autosave, versions and the system's undo.
@main
struct TrigonNativeApp: App {
    init() {
        // The example designs, in the documents' Examples folder.
        Examples.installBundled()
    }

    var body: some Scene {
        DocumentGroup(newDocument: { TrigonDocument() }) { file in
            // The on-screen keyboard covers the bottom; the bars, panels and model stay put
            // (the reader takes the whole screen, so nothing re-centres when it appears).
            GeometryReader { _ in
                ContentView(document: file.document, title: file.fileURL?.deletingPathExtension().lastPathComponent ?? "Untitled", fileURL: file.fileURL)
            }
            .ignoresSafeArea(.keyboard)
        }
        #if os(macOS)
        // The app bar carries the document's name and controls, as on iPad: no title bar above it.
        .windowStyle(.hiddenTitleBar)
        #endif
    }
}
