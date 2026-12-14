import XCTest

/// The bundled examples, installed into the documents: new ones appear, a newer one replaces a
/// copy left as installed, and the user's changes and deletions stand.
final class ExamplesTests: XCTestCase {
    var root: URL!
    var source: URL { root.appendingPathComponent("bundle") }
    var folder: URL { root.appendingPathComponent("Documents/Examples") }

    override func setUpWithError() throws {
        root = FileManager.default.temporaryDirectory.appendingPathComponent("examples-\(UUID().uuidString)")
        try FileManager.default.createDirectory(at: source, withIntermediateDirectories: true)
    }

    override func tearDownWithError() throws { try? FileManager.default.removeItem(at: root) }

    func ship(_ name: String, _ text: String) throws { try Data(text.utf8).write(to: source.appendingPathComponent(name)) }
    func installed(_ name: String) -> String? { (try? Data(contentsOf: folder.appendingPathComponent(name))).map { String(decoding: $0, as: UTF8.self) } }

    func testExamplesAppearAndKeepTheUsersChanges() throws {
        try ship("Gearbox.trigon", "v1")
        try ship("README.md", "not a design")
        var record = Examples.install(from: source, to: folder, record: [:])
        XCTAssertEqual(installed("Gearbox.trigon"), "v1")
        XCTAssertNil(installed("README.md"), "designs only")

        // A newer version replaces a copy the user left alone.
        try ship("Gearbox.trigon", "v2")
        record = Examples.install(from: source, to: folder, record: record)
        XCTAssertEqual(installed("Gearbox.trigon"), "v2")

        // The user's edit stands, even when a newer version ships.
        try Data("mine".utf8).write(to: folder.appendingPathComponent("Gearbox.trigon"))
        try ship("Gearbox.trigon", "v3")
        record = Examples.install(from: source, to: folder, record: record)
        XCTAssertEqual(installed("Gearbox.trigon"), "mine")

        // Deleted stays deleted; a new example still appears.
        try FileManager.default.removeItem(at: folder.appendingPathComponent("Gearbox.trigon"))
        try ship("Speaker.trigon", "s1")
        record = Examples.install(from: source, to: folder, record: record)
        XCTAssertNil(installed("Gearbox.trigon"))
        XCTAssertEqual(installed("Speaker.trigon"), "s1")
        XCTAssertEqual(Set(record.keys), ["Gearbox.trigon", "Speaker.trigon"])
    }

    /// An example the user deleted stays deleted when a newer version of it ships.
    func testADeletedExampleStaysDeletedWhenANewerShips() throws {
        try ship("Gearbox.trigon", "v1")
        var record = Examples.install(from: source, to: folder, record: [:])
        try FileManager.default.removeItem(at: folder.appendingPathComponent("Gearbox.trigon"))
        try ship("Gearbox.trigon", "v2")
        record = Examples.install(from: source, to: folder, record: record)
        XCTAssertNil(installed("Gearbox.trigon"))
        XCTAssertEqual(record["Gearbox.trigon"], Examples.hash(Data("v2".utf8)))
    }
}
