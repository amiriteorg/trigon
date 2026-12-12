import SwiftUI
import UniformTypeIdentifiers
import os

extension UTType {
    /// Trigon's document: the design with its materials and scenes.
    static let trigon = UTType(exportedAs: "ai.wckd.trigon.document")
    /// A SolidCraft design.
    static let solidcraft = UTType(importedAs: "io.solidcraft.design", conformingTo: .data)
}

/// One open design. The engine (an actor) holds it; the document keeps the latest saved bytes
/// ready, because SwiftUI asks for them synchronously when it saves.
@MainActor
final class TrigonDocument: ReferenceFileDocument {
    static var readableContentTypes: [UTType] { [.trigon, .solidcraft] }
    static var writableContentTypes: [UTType] { [.trigon] }

    let engine = Engine()
    @Published private(set) var scene = SceneSnapshot()
    @Published private(set) var timeline: [Feature] = []
    @Published private(set) var sketch: SketchInfo?
    @Published private(set) var message: String?
    /// What the file held, until the window opens it; and the bytes the next save writes.
    /// SwiftUI reads and saves documents off the main thread, so these two live behind a lock.
    private struct Files { var pending: (data: Data, ext: String)?; var saved = Data() }
    private nonisolated let files = OSAllocatedUnfairLock(initialState: Files())

    nonisolated init() {}

    nonisolated init(configuration: ReadConfiguration) throws {
        guard let data = configuration.file.regularFileContents else { throw CocoaError(.fileReadCorruptFile) }
        let ext = configuration.contentType.conforms(to: .trigon) ? "trigon" : "solidcraft"
        files.withLock { $0.pending = (data, ext) }
    }

    nonisolated func snapshot(contentType: UTType) throws -> Data {
        files.withLock { $0.saved }
    }

    nonisolated func fileWrapper(snapshot: Data, configuration: WriteConfiguration) throws -> FileWrapper {
        FileWrapper(regularFileWithContents: snapshot)
    }

    private static func temporary(_ ext: String) -> URL {
        FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString).appendingPathExtension(ext)
    }

    /// Opens what the file held (once, when the window appears).
    func load() async {
        if let (data, ext) = files.withLock({ f in defer { f.pending = nil }; return f.pending }) {
            let url = Self.temporary(ext)
            do {
                try data.write(to: url)
                try await engine.open(url)
            } catch {
                message = error.localizedDescription
            }
            try? FileManager.default.removeItem(at: url)
        }
        await refresh()
    }

    /// Runs a command, then shows the result and keeps the bytes for the next save. Returns
    /// what the engine said (the ids a sketch shape created), nil when it failed.
    @discardableResult
    func run(_ command: String, _ params: [String: Any] = [:], undo: UndoManager? = nil) async -> Any? {
        var answer: Any?
        do {
            answer = try await engine.execute(command, params)
            message = nil
            undo?.registerUndo(withTarget: self) { doc in
                Task { await doc.run("edit.undo", undo: nil) }
            }
        } catch {
            message = error.localizedDescription
        }
        await refresh()
        return answer
    }

    private func refresh() async {
        scene = await engine.scene()
        timeline = await engine.timeline()
        sketch = await engine.sketch()
        let url = Self.temporary("trigon")
        if (try? await engine.save(url)) != nil, let data = try? Data(contentsOf: url) { files.withLock { $0.saved = data } }
        try? FileManager.default.removeItem(at: url)
    }
}
