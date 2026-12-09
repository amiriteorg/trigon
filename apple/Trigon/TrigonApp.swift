import SwiftUI

@main
struct TrigonApp: App {
    var body: some Scene {
        // One SolidCraft per window: Stage Manager and Split View can show several designs.
        WindowGroup {
            Canvas()
                .ignoresSafeArea()
                .persistentSystemOverlays(.hidden)
                .statusBarHidden(true)
        }
    }
}

/// SolidCraft's canvas in SwiftUI. The safe area still reaches SolidCraft (it keeps its toolbars
/// clear of the status bar and home indicator) while the model draws edge to edge.
struct Canvas: UIViewRepresentable {
    func makeUIView(context: Context) -> CanvasView { CanvasView(frame: .zero) }
    func updateUIView(_ view: CanvasView, context: Context) {}
}
