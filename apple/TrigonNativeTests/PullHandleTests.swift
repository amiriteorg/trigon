import XCTest
import simd

/// Extrude's pull handle, as Fusion's and Shapr3D's arrows: it stands on the profiles' middle
/// along their normal; dragging it sets the distance to where the finger's ray passes nearest
/// its line, rounded to a step; the result shows as a wireframe.
final class PullHandleTests: XCTestCase {
    /// A 20 × 10 rectangle on z = 0 (counter-clockwise: normal +Z).
    let square = SketchProfile(json: ["outline": [[0, 0, 0], [20, 0, 0], [20, 10, 0], [0, 10, 0]], "point": [10, 5], "area": 200])!

    func testItStandsOnTheProfilesMiddle() throws {
        let h = try XCTUnwrap(PullHandle(profiles: [square], picked: [], distance: 12))
        XCTAssertEqual(h.base, SIMD3(10, 5, 0)); XCTAssertEqual(h.normal, SIMD3(0, 0, 1))
        XCTAssertEqual(h.tip, SIMD3(10, 5, 12))
        XCTAssertEqual(try XCTUnwrap(PullHandle(profiles: [square], picked: [], distance: 12, flipped: true)).tip, SIMD3(10, 5, -12))
        XCTAssertNil(PullHandle(profiles: [], picked: [], distance: 5))
    }

    func testDraggingSetsTheDistance() throws {
        let h = try XCTUnwrap(PullHandle(profiles: [square], picked: [], distance: 10))
        // A ray across the handle's line at height 23.4, from the side.
        let t = try XCTUnwrap(h.along(rayOrigin: SIMD3(-100, 5, 23.4), direction: SIMD3(1, 0, 0)))
        XCTAssertEqual(t, 23.4, accuracy: 1e-9)
        XCTAssertNil(h.along(rayOrigin: SIMD3(10, 5, 100), direction: SIMD3(0, 0, -1)), "looking straight down the handle: no distance")
        XCTAssertEqual(PullHandle.snapped(23.4, step: 1), 23)
        XCTAssertEqual(PullHandle.snapped(23.4, step: 5), 25)
        XCTAssertEqual(PullHandle.snapped(0.2, step: 1), 0.0)
    }

    func testThePreviewIsTheProfileMovedAndItsSides() throws {
        let h = try XCTUnwrap(PullHandle(profiles: [square], picked: [], distance: 8))
        let lines = h.preview([square])
        XCTAssertEqual(lines.first?.first, SIMD3(0, 0, 8), "the far face's outline")
        XCTAssertTrue(lines.contains([SIMD3(20, 10, 0), SIMD3(20, 10, 8)]), "a side edge up from a corner")
    }

    /// A drag never asks for 0 (the engine refuses it): near the profile it stays one step out
    /// on the side the finger is; dragged through, it goes the other way.
    func testADragNeverLandsOnZero() {
        XCTAssertEqual(PullHandle.dragged(0.4, step: 5), 5)
        XCTAssertEqual(PullHandle.dragged(-0.4, step: 5), -5)
        XCTAssertEqual(PullHandle.dragged(0, step: 5), 5)
        XCTAssertEqual(PullHandle.dragged(-12, step: 5), -10)
        XCTAssertEqual(PullHandle.dragged(13, step: 5), 15)
    }
}
