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

    func testSketchPaletteOffersOnlyToolsForTheCurrentSketch() {
        for threeD in [false, true] {
            let tools = MarkingMenu.sketchTools(threeD: threeD)
            XCTAssertEqual(Set(tools).count, tools.count)
            XCTAssertEqual(tools.first, .select)
            XCTAssertEqual(tools.contains(.line3d), threeD)
            XCTAssertEqual(tools.contains(.spline3d), threeD)
            XCTAssertTrue(tools.allSatisfy { SketchTool.tools(threeD: threeD).contains($0) })
        }
    }

    func testQuickToolTargetsStayInsideSplitViewAndDoNotOverlap() {
        for size in [CGSize(width: 320, height: 600), CGSize(width: 1024, height: 768), CGSize(width: 768, height: 1024)] {
            for at in [CGPoint.zero, CGPoint(x: size.width, y: size.height)] {
                for count in [MarkingMenu.commands.count, MarkingMenu.sketchTools(threeD: true).count, MarkingMenu.sketchTools(threeD: false).count] {
                    let slots = MarkingMenu.quickSlots(count: count, at: at, in: size)
                    let tile = MarkingMenu.tile
                    let frames = slots.map { CGRect(x: $0.x - tile.width / 2, y: $0.y - tile.height / 2, width: tile.width, height: tile.height) }
                    for (i, frame) in frames.enumerated() {
                        XCTAssertTrue(CGRect(origin: .zero, size: size).contains(frame))
                        XCTAssertFalse(frames.dropFirst(i + 1).contains { $0.intersects(frame) })
                    }
                }
            }
        }
    }
}
