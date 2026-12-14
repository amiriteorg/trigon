import Foundation

/// Renaming the open document from its name in the app bar: the new name checked, then the file
/// moved where it is with a coordinated move, so the open document (a file presenter) follows it
/// and saves under the new name.
enum DocumentRename {
    enum Problem: Error, Equatable, LocalizedError {
        case empty, badCharacter, hidden, tooLong, exists(String)
        var errorDescription: String? {
            switch self {
            case .empty: "A name can't be empty."
            case .badCharacter: "A name can't contain / or :."
            case .hidden: "A name can't start with a dot."
            case .tooLong: "That name is too long."
            case let .exists(name): "There is already a file named \u{201C}\(name)\u{201D} here."
            }
        }
    }

    /// The name to use for `typed`, trimmed, or why it can't be one.
    static func cleaned(_ typed: String) -> Result<String, Problem> {
        let name = typed.trimmingCharacters(in: .whitespacesAndNewlines)
        if name.isEmpty { return .failure(.empty) }
        if name.contains("/") || name.contains(":") { return .failure(.badCharacter) }
        if name.hasPrefix(".") { return .failure(.hidden) }
        if name.utf8.count > 200 { return .failure(.tooLong) }
        return .success(name)
    }

    /// Where `url` goes when named `name`: the same folder and extension.
    static func destination(of url: URL, named name: String) -> URL {
        url.deletingLastPathComponent().appendingPathComponent(name).appendingPathExtension(url.pathExtension)
    }

    /// Moves the file at `url` to `name` in its folder, off the main thread: the open document
    /// is a file presenter that answers the coordinated move on the main thread, so moving from
    /// there would wait on itself. The new URL.
    static func renameInBackground(_ url: URL, to typed: String) async throws -> URL {
        try await Task.detached(priority: .userInitiated) { try rename(url, to: typed) }.value
    }

    /// Moves the file at `url` to `name` in its folder; the new URL. Nothing happens when the
    /// name is the same. Never call it on the main thread while the file is open there.
    static func rename(_ url: URL, to typed: String) throws -> URL {
        let name = try cleaned(typed).get()
        let target = destination(of: url, named: name)
        if target.standardizedFileURL == url.standardizedFileURL { return url }
        // A different file with that name (a case change of the same file is a rename).
        if FileManager.default.fileExists(atPath: target.path), target.path.lowercased() != url.path.lowercased() {
            throw Problem.exists(target.lastPathComponent)
        }
        let coordinator = NSFileCoordinator(filePresenter: nil)
        var coordination: NSError?
        var failure: Error?
        coordinator.coordinate(writingItemAt: url, options: .forMoving, writingItemAt: target, options: .forReplacing,
                               error: &coordination) { from, to in
            do {
                coordinator.item(at: from, willMoveTo: to)
                try FileManager.default.moveItem(at: from, to: to)
                coordinator.item(at: from, didMoveTo: to)
            } catch {
                failure = error
            }
        }
        if let error = coordination ?? failure { throw error }
        return target
    }
}
