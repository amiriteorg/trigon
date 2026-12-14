import XCTest

/// Renaming the open document: names are checked, the file moves within its folder keeping its
/// extension, and an existing file is never overwritten.
final class RenameTests: XCTestCase {
    func testNamesAreCheckedAndTrimmed() {
        XCTAssertEqual(try DocumentRename.cleaned("  Speaker v2 ").get(), "Speaker v2")
        XCTAssertEqual(DocumentRename.cleaned("   "), .failure(.empty))
        XCTAssertEqual(DocumentRename.cleaned("a/b"), .failure(.badCharacter))
        XCTAssertEqual(DocumentRename.cleaned("a:b"), .failure(.badCharacter))
        XCTAssertEqual(DocumentRename.cleaned(".hidden"), .failure(.hidden))
        XCTAssertEqual(DocumentRename.cleaned(String(repeating: "x", count: 201)), .failure(.tooLong))
    }

    func testTheFileMovesWithinItsFolderAndNeverOverwrites() throws {
        let dir = FileManager.default.temporaryDirectory.appendingPathComponent("trigon-rename-\(UUID().uuidString)")
        try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: dir) }
        let file = dir.appendingPathComponent("Speaker.trigon")
        try Data("design".utf8).write(to: file)
        let moved = try DocumentRename.rename(file, to: "Speaker v2")
        XCTAssertEqual(moved.lastPathComponent, "Speaker v2.trigon")
        XCTAssertEqual(try Data(contentsOf: moved), Data("design".utf8))
        XCTAssertFalse(FileManager.default.fileExists(atPath: file.path))
        XCTAssertEqual(try DocumentRename.rename(moved, to: "Speaker v2"), moved, "the same name is no change")
        try Data("other".utf8).write(to: file)
        XCTAssertThrowsError(try DocumentRename.rename(moved, to: "Speaker")) { error in
            XCTAssertEqual(error as? DocumentRename.Problem, .exists("Speaker.trigon"))
        }
        XCTAssertEqual(try Data(contentsOf: file), Data("other".utf8), "the other file is untouched")
    }
}
