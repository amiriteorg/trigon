import XCTest

/// Error messages as the banner shows them: no command names or code quotes, numbers rounded.
final class MessageTests: XCTestCase {
    func testEngineMessagesReadAsSentences() {
        XCTAssertEqual(EngineMessage.friendly("invalid parameters for `canvas.decal`: no face of a body is at [16.847735377397, 12.740334205192141, 20.01341153752464]; pick a point on a flat face, or a plane"),
                       "No face of a body is at [16.85, 12.74, 20.01]; pick a point on a flat face, or a plane.")
        XCTAssertEqual(EngineMessage.friendly("solid.fillet failed: the radius is too large for edge 3"), "The radius is too large for edge 3.")
        XCTAssertEqual(EngineMessage.friendly("`sketch.dimension`: over-constrained"), "Over-constrained.")
        XCTAssertEqual(EngineMessage.friendly("Select a face for the decal, then choose Decal."), "Select a face for the decal, then choose Decal.")
        XCTAssertEqual(EngineMessage.friendly("   "), "Something went wrong.")
    }
}
