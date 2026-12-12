import SwiftUI

@main
struct TrigonApp: App {
    var body: some Scene {
        // One SolidCraft per window: Stage Manager and Split View can show several designs.
        WindowGroup {
            if let job = RenderJob.fromArguments() {
                RenderJobView(job: job)
            } else {
                Canvas()
                    .ignoresSafeArea()
                    .persistentSystemOverlays(.hidden)
                    .statusBarHidden(true)
            }
        }
    }
}

/// SolidCraft's canvas in SwiftUI. The safe area still reaches SolidCraft (it keeps its toolbars
/// clear of the status bar and home indicator) while the model draws edge to edge.
struct Canvas: UIViewRepresentable {
    func makeUIView(context: Context) -> CanvasView { CanvasView(frame: .zero) }
    func updateUIView(_ view: CanvasView, context: Context) {}
}

/// A render asked for at launch, to time Trigon's path tracer on this device:
/// `--render IN --out OUT [--width W] [--height H] [--samples N]`, the files named inside the
/// app's Documents (copied in and out with `xcrun devicectl device copy`).
struct RenderJob {
    let input: URL
    let output: URL
    let width: UInt32
    let height: UInt32
    let samples: UInt32

    static func fromArguments(_ args: [String] = CommandLine.arguments) -> RenderJob? {
        func value(_ name: String) -> String? {
            guard let i = args.firstIndex(of: name), i + 1 < args.count else { return nil }
            return args[i + 1]
        }
        guard let input = value("--render"), let output = value("--out") else { return nil }
        let documents = FileManager.default.urls(for: .documentDirectory, in: .userDomainMask)[0]
        let number = { (name: String) in UInt32(value(name) ?? "") ?? 0 }
        return RenderJob(
            input: documents.appendingPathComponent(input),
            output: documents.appendingPathComponent(output),
            width: number("--width"), height: number("--height"), samples: number("--samples"))
    }
}

/// Runs the render off the main thread (a launch that blocks it is ended by the system), shows
/// what it is doing, and leaves the app when the image and its report are written.
struct RenderJobView: View {
    let job: RenderJob
    @State private var status = "Rendering…"

    var body: some View {
        Text(status)
            .font(.title3.monospaced())
            .padding()
            .task {
                let job = self.job
                let ok = await Task.detached(priority: .userInitiated) {
                    trigon_render_file(job.input.path, job.output.path, job.width, job.height, job.samples)
                }.value
                status = ok ? "Rendered \(job.output.lastPathComponent)" : "Render failed: see \(job.output.lastPathComponent).json"
                try? await Task.sleep(nanoseconds: 1_500_000_000)
                exit(ok ? 0 : 1)
            }
    }
}
