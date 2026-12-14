import CryptoKit
import Foundation

/// The example designs the app carries, put where the user finds them: an Examples folder in the
/// app's documents on iPad, in Trigon's Application Support on the Mac. An example is written when it is new, or when a newer one
/// ships and the copy there is still as it was installed; one the user changed is left as they
/// have it, and one they deleted stays deleted.
enum Examples {
    /// What was installed, by file name: the SHA-256 of the version written.
    typealias Record = [String: String]

    static let folderName = "Examples"
    /// The folder in the app bundle: the repository's `examples`, exactly so named (a device's
    /// file system tells case apart).
    static let bundleFolder = "examples"
    private static let recordKey = "examples.installed"

    /// Where the examples go. On iPad, the app's own documents, which its browser shows; on the
    /// Mac (where the app is not sandboxed and Documents is the user's) Trigon's Application
    /// Support folder, opened from File > Open Example.
    static var installedFolder: URL? {
        #if os(macOS)
        FileManager.default.urls(for: .applicationSupportDirectory, in: .userDomainMask).first?
            .appendingPathComponent("Trigon", isDirectory: true).appendingPathComponent(folderName, isDirectory: true)
        #else
        FileManager.default.urls(for: .documentDirectory, in: .userDomainMask).first?.appendingPathComponent(folderName, isDirectory: true)
        #endif
    }

    /// The installed examples, by name.
    static var installed: [URL] {
        guard let folder = installedFolder,
              let files = try? FileManager.default.contentsOfDirectory(at: folder, includingPropertiesForKeys: nil) else { return [] }
        return files.filter { $0.pathExtension == "trigon" }.sorted { $0.lastPathComponent < $1.lastPathComponent }
    }

    /// Installs the app's bundled examples (`*.trigon` in its `examples` resource folder).
    static func installBundled() {
        // A folder of resources (not one file), which `url(forResource:withExtension:)` misses.
        guard let source = Bundle.main.resourceURL?.appendingPathComponent(bundleFolder, isDirectory: true),
              let folder = installedFolder else { return }
        let defaults = UserDefaults.standard
        let record = defaults.dictionary(forKey: recordKey) as? Record ?? [:]
        let updated = install(from: source, to: folder, record: record)
        if updated != record { defaults.set(updated, forKey: recordKey) }
    }

    /// Copies the `.trigon` files in `source` into `folder` as the rules above say, and returns
    /// the record to keep.
    static func install(from source: URL, to folder: URL, record: Record) -> Record {
        let fm = FileManager.default
        guard let files = try? fm.contentsOfDirectory(at: source, includingPropertiesForKeys: nil) else { return record }
        var record = record
        for file in files where file.pathExtension == "trigon" {
            guard let data = try? Data(contentsOf: file) else { continue }
            let name = file.lastPathComponent, shipped = hash(data)
            // This version was installed before: whatever happened to it since is the user's.
            if record[name] == shipped { continue }
            let target = folder.appendingPathComponent(name)
            if record[name] != nil, !fm.fileExists(atPath: target.path) {
                // Installed once and gone since: the user deleted it, and it stays deleted.
                record[name] = shipped
                continue
            }
            if let existing = try? Data(contentsOf: target), hash(existing) != record[name] {
                // Changed since it was installed (or not ours): keep theirs.
                record[name] = shipped
                continue
            }
            do {
                try fm.createDirectory(at: folder, withIntermediateDirectories: true)
                try data.write(to: target, options: .atomic)
                record[name] = shipped
            } catch {
                continue
            }
        }
        return record
    }

    static func hash(_ data: Data) -> String {
        SHA256.hash(data: data).map { String(format: "%02x", $0) }.joined()
    }
}
