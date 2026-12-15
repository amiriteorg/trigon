import XCTest
import simd

/// Construction geometry drawn in the 3D view: a plane as a square outline on it, an axis as a
/// long line through its origin, a point as a small cross; sized to the model.
final class ConstructionDrawTests: XCTestCase {
    func testEachKindIsDrawnWhereItIs() throws {
        let json: [[String: Any]] = [
            ["name": "Plane1", "kind": "plane", "origin": [0, 0, 7], "x": [1, 0, 0], "y": [0, 1, 0]],
            ["name": "Axis1", "kind": "axis", "origin": [0, 0, 0], "dir": [0, 0, 1]],
            ["name": "Point1", "kind": "point", "at": [0, 0, 10]],
            ["name": "Odd", "kind": "torus"],
        ]
        let items = ConstructionItem.list(json)
        XCTAssertEqual(items.map(\.name), ["Plane1", "Axis1", "Point1"])
        let plane = items[0].lines(size: 20)
        XCTAssertEqual(plane.count, 1)
        XCTAssertEqual(plane[0].count, 5, "a closed square")
        XCTAssertTrue(plane[0].allSatisfy { abs($0.z - 7) < 1e-9 }, "on the plane")
        let axis = items[1].lines(size: 20)
        XCTAssertEqual(axis.first?.first?.z ?? 0, -24, accuracy: 1e-9)
        XCTAssertEqual(axis.first?.last?.z ?? 0, 24, accuracy: 1e-9)
        XCTAssertEqual(items[2].lines(size: 20).count, 3, "a cross along each axis")
    }

    /// An item hidden in the Browser (`visible: false`) is listed but not drawn; one the engine
    /// says nothing about is shown.
    func testHiddenItemsAreListedButNotDrawn() {
        let items = ConstructionItem.list([
            ["name": "Plane1", "kind": "plane", "origin": [0, 0, 7], "x": [1, 0, 0], "y": [0, 1, 0], "visible": false],
            ["name": "Axis1", "kind": "axis", "origin": [0, 0, 0], "dir": [0, 0, 1]],
        ])
        XCTAssertEqual(items.map(\.visible), [false, true])
        XCTAssertEqual(ConstructionItem.drawn(items, size: 20).count, 1, "only the axis's line")
    }
}
