import UIKit
import UniformTypeIdentifiers

/// SolidCraft's Open and Save, through the iPadOS document picker (crates/trigon/src/pickers.rs).
///
/// - Open picks one file where it is (not a copy), so it can be saved back.
/// - Save picks a folder and writes SolidCraft's suggested name into it, numbered if a file of
///   that name exists. A folder, not a file: SolidCraft saves atomically (a temporary file beside
///   the target, then a rename), and that needs the folder.
///
/// Access to what the user picked lasts for the session. Pickers start in Trigon's own folder
/// (Files › On My iPad › Trigon).
final class DocumentPickers: NSObject, UIDocumentPickerDelegate, UIAdaptivePresentationControllerDelegate {
    private struct Request: Decodable {
        let id: UInt64
        let kind: String
        let name: String
        let extensions: [String]
    }

    private var current: Request?
    private var core: OpaquePointer?
    private var scoped: [URL] = []

    deinit {
        for url in scoped { url.stopAccessingSecurityScopedResource() }
    }

    /// Present the next request SolidCraft queued, if no picker is showing.
    func present(_ core: OpaquePointer, from view: UIView) {
        guard current == nil, let request = take(core), let host = Self.top(view) else { return }
        self.core = core
        current = request
        let picker: UIDocumentPickerViewController
        if request.kind == "save" {
            picker = UIDocumentPickerViewController(forOpeningContentTypes: [.folder])
        } else {
            let types = request.extensions.map { UTType(filenameExtension: $0) ?? .data }
            picker = UIDocumentPickerViewController(forOpeningContentTypes: types.isEmpty ? [.item] : types, asCopy: false)
        }
        picker.delegate = self
        picker.allowsMultipleSelection = false
        picker.directoryURL = Self.documents
        host.present(picker, animated: true)
        picker.presentationController?.delegate = self
    }

    private func take(_ core: OpaquePointer) -> Request? {
        var buf = [CChar](repeating: 0, count: 1024)
        var n = trigon_take_picker(core, &buf, buf.count)
        if n >= buf.count {
            buf = [CChar](repeating: 0, count: n + 1)
            n = trigon_take_picker(core, &buf, buf.count)
        }
        guard n > 0, n < buf.count else { return nil }
        return try? JSONDecoder().decode(Request.self, from: Data(String(cString: buf).utf8))
    }

    // MARK: UIDocumentPickerDelegate

    func documentPicker(_ controller: UIDocumentPickerViewController, didPickDocumentsAt urls: [URL]) {
        guard let request = current, let url = urls.first else { return finish(nil) }
        if url.startAccessingSecurityScopedResource() { scoped.append(url) }
        if request.kind == "save" {
            finish(Self.free(request.name.isEmpty ? "Untitled" : request.name, in: url).path(percentEncoded: false))
        } else {
            finish(url.path(percentEncoded: false))
        }
    }

    func documentPickerWasCancelled(_ controller: UIDocumentPickerViewController) { finish(nil) }

    /// Swiped away instead of cancelled.
    func presentationControllerDidDismiss(_ presentationController: UIPresentationController) { finish(nil) }

    private func finish(_ path: String?) {
        guard let request = current else { return }
        current = nil
        guard let core else { return }
        if let path {
            path.withCString { trigon_picker_done(core, request.id, $0) }
        } else {
            trigon_picker_done(core, request.id, nil)
        }
    }

    // MARK: Helpers

    /// Trigon's Documents folder, shown in Files as On My iPad › Trigon.
    private static var documents: URL? {
        let url = FileManager.default.urls(for: .documentDirectory, in: .userDomainMask).first
        if let url { try? FileManager.default.createDirectory(at: url, withIntermediateDirectories: true) }
        return url
    }

    /// `name` in `folder`, or "name 2", "name 3"… if taken: there is no "Replace?" question.
    private static func free(_ name: String, in folder: URL) -> URL {
        let first = folder.appendingPathComponent(name)
        guard FileManager.default.fileExists(atPath: first.path(percentEncoded: false)) else { return first }
        let stem = first.deletingPathExtension().lastPathComponent
        let ext = first.pathExtension
        for n in 2...9999 {
            let candidate = folder.appendingPathComponent(ext.isEmpty ? "\(stem) \(n)" : "\(stem) \(n).\(ext)")
            if !FileManager.default.fileExists(atPath: candidate.path(percentEncoded: false)) { return candidate }
        }
        return folder.appendingPathComponent("\(stem) \(UUID().uuidString).\(ext)")
    }

    private static func top(_ view: UIView) -> UIViewController? {
        var vc = view.window?.rootViewController
        while let next = vc?.presentedViewController { vc = next }
        return vc
    }
}
