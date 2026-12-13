import SwiftUI

/// Trigon as a native document app on iPad and Mac: Files and Finder open `.trigon` designs,
/// with autosave, versions and the system's undo.
@main
struct TrigonNativeApp: App {
    var body: some Scene {
        DocumentGroup(newDocument: { TrigonDocument() }) { file in
            ContentView(document: file.document, title: file.fileURL?.deletingPathExtension().lastPathComponent ?? "Untitled")
        }
        #if os(macOS)
        // The app bar carries the document's name and controls, as on iPad: no title bar above it.
        .windowStyle(.hiddenTitleBar)
        #endif
    }
}
