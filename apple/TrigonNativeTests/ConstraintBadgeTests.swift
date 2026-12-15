import XCTest

/// A sketch's constraints, drawn on it: read from the engine's reply, each kind its mark and
/// each dimension its value, as Fusion shows them.
final class ConstraintBadgeTests: XCTestCase {
    func testConstraintsAreReadAndMarked() {
        let json: [[String: Any]] = [
            ["id": "c1", "kind": "horizontal", "anchors": [[12.5, 0, 0]]],
            ["id": "c2", "kind": "parallel", "anchors": [[0, 1, 0], [0, 2, 0]]],
            ["id": "c3", "kind": "distance", "anchors": [[12.5, 0, 0]], "value": 25.0],
            ["id": "c4", "kind": "radius", "anchors": [[5, 0, 0]], "value": 2.5],
            ["id": "c5", "kind": "angle", "anchors": [[1, 1, 0]], "value": 30.0, "driven": true],
            ["id": "c6", "kind": "nonsense", "anchors": [[0, 0, 0]]],
            ["id": "c7", "kind": "equal", "anchors": []],
        ]
        let list = ConstraintMark.list(json)
        XCTAssertEqual(list.map(\.id), ["c1", "c2", "c3", "c4", "c5"], "unknown kinds and nothing to mark are left out")
        XCTAssertEqual(list[1].anchors.count, 2)
        // Numbers as the device writes them (2.5 or 2,5), as the dialogs' fields do.
        let half = 2.5.formatted(.number.precision(.fractionLength(0...2)).grouping(.never))
        XCTAssertEqual(list.map(\.badge), ["H", "∥", "25", "R" + half, "(30°)"], "a driven dimension in brackets")
        XCTAssertFalse(list[0].isDimension)
        XCTAssertTrue(list[2].isDimension)
    }

    /// How constrained the sketch is, read from the engine: each curve held or free, and the
    /// freedoms left, said as the panel says it.
    func testTheSketchSaysHowConstrainedItIs() throws {
        let json: [String: Any] = ["active": true, "dof": 2, "plane": ["origin": [0, 0, 0], "x": [1, 0, 0], "y": [0, 1, 0]],
                                   "curves": [["id": "l1", "points": [[0, 0, 0], [1, 0, 0]], "determined": true],
                                              ["id": "l2", "points": [[0, 0, 0], [0, 1, 0]]]]]
        let s = try XCTUnwrap(SketchInfo(json: json))
        XCTAssertEqual(s.curves.map(\.determined), [true, false])
        XCTAssertEqual(s.constraintStatus, "2 freedoms left")
        var full = s
        full.dof = 0
        XCTAssertEqual(full.constraintStatus, "Fully constrained")
        full.dof = 1
        XCTAssertEqual(full.constraintStatus, "1 freedom left")
        full.dof = nil
        XCTAssertNil(full.constraintStatus)
    }
}
