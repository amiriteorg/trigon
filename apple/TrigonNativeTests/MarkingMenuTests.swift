import XCTest

/// The press-and-hold command ring: its commands evenly round the finger, the first straight
/// up, and the whole ring kept on screen near an edge.
final class MarkingMenuTests: XCTestCase {
    func testTheRingSitsRoundTheFinger() {
        let slots = MarkingMenu.slots(count: 4, at: CGPoint(x: 500, y: 400), radius: 100, in: CGSize(width: 1000, height: 800))
        XCTAssertEqual(slots.count, 4)
        XCTAssertEqual(slots[0].x, 500, accuracy: 1e-9)
        XCTAssertEqual(slots[0].y, 300, accuracy: 1e-9, "the first straight up")
        XCTAssertEqual(slots[1].x, 600, accuracy: 1e-9, "then clockwise")
        XCTAssertEqual(slots[2].y, 500, accuracy: 1e-9)
    }

    func testTheRingStaysOnScreen() {
        let size = CGSize(width: 1000, height: 800)
        let slots = MarkingMenu.slots(count: 8, at: CGPoint(x: 20, y: 790), radius: 100, in: size, margin: 30)
        for s in slots {
            XCTAssertGreaterThanOrEqual(s.x, 30 - 1e-9)
            XCTAssertLessThanOrEqual(s.y, 770 + 1e-9)
        }
    }
}
