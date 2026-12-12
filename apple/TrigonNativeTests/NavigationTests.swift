import XCTest
import simd

/// The promises the viewport's navigation makes, checked on the math alone.
final class NavigationTests: XCTestCase {
    let size = SIMD2<Double>(1180, 820)

    func camera() -> Camera { Camera.looking(at: SIMD3(10, -5, 3), distance: 240) }

    /// Two fingers grab: whatever they do (slide, spread, twist, all at once), the point they
    /// landed on stays exactly under their centroid, through a whole gesture.
    func testTheGrabbedPointStaysUnderTheFingers() throws {
        let start = camera()
        let anchor = SIMD3<Double>(18, 2, 9)
        let a0 = SIMD2<Double>(500, 380), b0 = SIMD2<Double>(700, 460)
        let moves: [(SIMD2<Double>, SIMD2<Double>)] = [
            (a0 + SIMD2(40, -10), b0 + SIMD2(40, -10)),                         // slide
            (SIMD2(430, 350), SIMD2(770, 490)),                                  // spread
            (SIMD2(560, 300), SIMD2(640, 540)),                                  // twist
            (SIMD2(300, 200), SIMD2(900, 650)),                                  // all at once
            (SIMD2(610, 410), SIMD2(630, 420)),                                  // pinch right in
        ]
        for (a, b) in moves {
            let cam = Camera.grab(from: start, anchor: anchor, startTouches: (a0, b0), touches: (a, b), size: size)
            let at = try XCTUnwrap(cam.project(anchor, size: size))
            XCTAssertEqual(simd_distance(at, (a + b) / 2), 0, accuracy: 1e-6, "under the centroid for \(a), \(b)")
        }
    }

    /// Spreading the fingers to twice their distance brings the grabbed point twice as close;
    /// letting them come back restores the view exactly.
    func testSpreadingTwiceHalvesTheDistance() {
        let start = camera()
        let anchor = SIMD3<Double>(10, -5, 3)
        let a0 = SIMD2<Double>(540, 410), b0 = SIMD2<Double>(640, 410)
        let near = Camera.grab(from: start, anchor: anchor, startTouches: (a0, b0), touches: (SIMD2(490, 410), SIMD2(690, 410)), size: size)
        XCTAssertEqual(simd_distance(near.eye, anchor), simd_distance(start.eye, anchor) / 2, accuracy: 1e-9)
        let back = Camera.grab(from: start, anchor: anchor, startTouches: (a0, b0), touches: (a0, b0), size: size)
        XCTAssertEqual(simd_distance(back.eye, start.eye), 0, accuracy: 1e-9)
    }

    /// One finger turns the design about the point touched: that point does not move on screen,
    /// and the horizon stays level (no roll creeps in).
    func testOrbitKeepsThePivotStillAndTheHorizonLevel() throws {
        let start = camera()
        let pivot = SIMD3<Double>(25, 0, 12)
        let before = try XCTUnwrap(start.project(pivot, size: size))
        for drag in [SIMD2<Double>(120, 0), SIMD2(0, -90), SIMD2(-300, 140), SIMD2(800, 400)] {
            let cam = Camera.orbit(from: start, about: pivot, drag: drag, height: size.y)
            let after = try XCTUnwrap(cam.project(pivot, size: size))
            XCTAssertEqual(simd_distance(before, after), 0, accuracy: 1e-6, "pivot moved for \(drag)")
            XCTAssertEqual(simd_dot(cam.right, Camera.up), 0, accuracy: 1e-9, "the horizon tilted for \(drag)")
        }
    }

    /// A drag the height of the view turns the design half way round, and dragging up past the
    /// top stops short of the pole instead of flipping the world over.
    func testHalfATurnPerViewHeightAndNoFlipOverThePole() {
        let start = camera()
        let turned = Camera.orbit(from: start, about: start.focus, drag: SIMD2(size.y, 0), height: size.y)
        XCTAssertEqual(turned.back.x, -start.back.x, accuracy: 1e-9)
        XCTAssertEqual(turned.back.y, -start.back.y, accuracy: 1e-9)
        XCTAssertEqual(turned.back.z, start.back.z, accuracy: 1e-9)
        let over = Camera.orbit(from: start, about: start.focus, drag: SIMD2(0, size.y * 3), height: size.y)
        XCTAssertLessThan(abs(simd_dot(over.back, Camera.up)), 1)
        XCTAssertGreaterThan(simd_dot(over.upward, Camera.up), -1e-9, "upside down")
    }

    /// A finger right on an edge takes the edge; inside a face near an edge takes the face; off
    /// the design near an edge takes the edge; off it near a face takes the face.
    func testWhatAFingerMeans() {
        func window(_ cells: [(Int, Int, UInt32)]) -> PickWindow {
            var ids = [UInt32](repeating: 0, count: 41 * 41)
            for (x, y, id) in cells { ids[y * 41 + x] = id }
            return PickWindow(width: 41, height: 41, centre: (20, 20), ids: ids, depths: [Float](repeating: 100, count: 41 * 41))
        }
        let face: UInt32 = (1 << 30) | 7, otherFace: UInt32 = (1 << 30) | 8, edge: UInt32 = (2 << 30) | 3
        let nearEdge = window([(20, 20, face), (24, 20, edge)])
        XCTAssertEqual(nearEdge.best(edgeTight: 6, edgeRadius: 14, radius: 22)?.kind, .edge, "4 px from an edge")
        let insideFace = window([(20, 20, face), (30, 20, edge)])
        XCTAssertEqual(insideFace.best(edgeTight: 6, edgeRadius: 14, radius: 22)?.index, 7, "inside the face, 10 px from its edge")
        let offNearEdge = window([(32, 20, edge), (36, 20, otherFace)])
        XCTAssertEqual(offNearEdge.best(edgeTight: 6, edgeRadius: 14, radius: 22)?.kind, .edge, "off the design, 12 px from an edge")
        let offNearFace = window([(36, 20, otherFace)])
        XCTAssertEqual(offNearFace.best(edgeTight: 6, edgeRadius: 14, radius: 22)?.index, 8, "off the design, 16 px from a face")
        XCTAssertNil(window([]).best(edgeTight: 6, edgeRadius: 14, radius: 22))
    }
}
