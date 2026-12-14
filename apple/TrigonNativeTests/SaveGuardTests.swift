import XCTest

/// A file that could not be opened is never overwritten by the empty design the engine holds
/// instead: saves write the file's own bytes back until a design is opened.
final class SaveGuardTests: XCTestCase {
    func testAFailedOpenKeepsTheFilesBytes() {
        var save = SaveGuard()
        let original = Data("the user's design".utf8)
        save.openFailed(original)
        save.engineSaved(Data("an empty design".utf8))
        XCTAssertEqual(save.bytes, original)
        XCTAssertFalse(save.savesChanges)
    }

    func testAnOpenedDesignSavesWhatTheEngineWrites() {
        var save = SaveGuard()
        let first = Data("first".utf8), second = Data("second".utf8)
        save.engineSaved(first)
        XCTAssertEqual(save.bytes, first)
        save.engineSaved(second)
        XCTAssertEqual(save.bytes, second)
        XCTAssertTrue(save.savesChanges)
    }
}
