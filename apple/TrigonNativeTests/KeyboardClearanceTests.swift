import XCTest

/// A dialog under the on-screen keyboard rises until its bottom clears it, but not above the
/// ribbon; one too tall for the room left is as tall as the room (and scrolls).
final class KeyboardClearanceTests: XCTestCase {
    func testThePanelClearsTheKeyboard() {
        // No keyboard: where it is, as tall as it is.
        var l = KeyboardClearance.layout(top: 300, content: 460, keyboardTop: nil, ceiling: 160)
        XCTAssertEqual(l.height, 460); XCTAssertEqual(l.lift, 0)
        // Bottom at 760, keyboard from 535: rises 235 (to 525), its top at 65 would pass the
        // ribbon at 160, so it is cut to the room (365) and rises to the ribbon.
        l = KeyboardClearance.layout(top: 300, content: 460, keyboardTop: 535, ceiling: 160)
        XCTAssertEqual(l.height, 365); XCTAssertEqual(l.lift, 140)
        XCTAssertEqual(300 - l.lift, 160, "top at the ribbon")
        XCTAssertEqual(300 - l.lift + l.height, 525, "bottom just above the keyboard")
        // A short panel rises only as far as it must.
        l = KeyboardClearance.layout(top: 300, content: 200, keyboardTop: 535, ceiling: 160)
        XCTAssertEqual(l.height, 200); XCTAssertEqual(l.lift, 0, "its bottom (500) is clear already")
        l = KeyboardClearance.layout(top: 400, content: 200, keyboardTop: 535, ceiling: 160)
        XCTAssertEqual(l.lift, 75)
    }
}
