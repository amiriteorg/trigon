import XCTest
import simd

/// 3D sketching, as Fusion's 3D sketch and Shapr3D's lines in space: the sketch says it is 3D
/// and gives its 3D curves; a 3D line goes on point to point (each tap a segment from the last,
/// a tap on the last point ending it); a 3D spline takes points until Done. What they send,
/// trigon-core's `a_3d_sketch_reads_back_its_curves` runs.
final class Sketch3DTests: XCTestCase {
    func testA3DSketchReadsItsCurves() throws {
        let json: [String: Any] = [
            "active": true, "name": "Sketch1", "three_d": true,
            "plane": ["origin": [0, 0, 0], "x": [1, 0, 0], "y": [0, 1, 0]],
            "wires": [["id": "w1", "points": [[0, 0, 0], [10, 0, 5]]], ["id": "w2", "reference": true, "points": [[10, 0, 5], [10, 10, 20]]]],
        ]
        let s = try XCTUnwrap(SketchInfo(json: json))
        XCTAssertTrue(s.threeD)
        XCTAssertEqual(s.wires.map(\.id), ["w1", "w2"])
        XCTAssertEqual(s.wires[1].points.last, SIMD3(10, 10, 20))
        XCTAssertTrue(s.wires[1].reference)
        XCTAssertFalse(try XCTUnwrap(SketchInfo(json: ["active": true, "plane": ["origin": [0, 0, 0], "x": [1, 0, 0], "y": [0, 1, 0]]])).threeD)
    }

    func testThe3DToolsShowOnlyIn3D() {
        XCTAssertEqual(SketchTool.allCases.filter(\.isThreeD), [.line3d, .spline3d])
        XCTAssertEqual(SketchTool.tools(threeD: false).filter(\.isThreeD), [])
        XCTAssertEqual(SketchTool.tools(threeD: true).prefix(2), [.line3d, .spline3d], "first, where they are found")
    }

    func testA3DLineGoesOnPointToPoint() throws {
        var d = SketchDrawing()
        d.tool = .line3d
        XCTAssertNil(d.add3D(SIMD3(0, 0, 0)), "the first point starts it")
        var (name, p) = try XCTUnwrap(d.add3D(SIMD3(10, 0, 5)))
        XCTAssertEqual(name, "sketch.line3d")
        XCTAssertEqual(p["points"] as? [[Double]], [[0, 0, 0], [10, 0, 5]])
        (name, p) = try XCTUnwrap(d.add3D(SIMD3(10, 10, 20)))
        XCTAssertEqual(p["points"] as? [[Double]], [[10, 0, 5], [10, 10, 20]], "on from the last point")
        XCTAssertNil(d.add3D(SIMD3(10, 10, 20)), "the last point again ends it")
        XCTAssertTrue(d.points3.isEmpty)
    }

    func testA3DSplineTakesPointsUntilDone() throws {
        var d = SketchDrawing()
        d.tool = .spline3d
        XCTAssertNil(d.add3D(SIMD3(0, 0, 0)))
        XCTAssertNil(d.spline3D(), "one point is no curve")
        XCTAssertNil(d.add3D(SIMD3(0, 20, 30)))
        XCTAssertNil(d.add3D(SIMD3(-10, 10, 40)))
        let (name, p) = try XCTUnwrap(d.spline3D())
        XCTAssertEqual(name, "sketch.spline3d")
        XCTAssertEqual((p["points"] as? [[Double]])?.count, 3)
    }

    /// A segment the engine refused leaves the chain where the line really ends: the next tap
    /// goes on from the refused segment's start, not from its end.
    func testARefusedSegmentKeepsTheChainsStart() throws {
        var d = SketchDrawing()
        d.tool = .line3d
        _ = d.add3D(SIMD3(0, 0, 0))
        let sent = try XCTUnwrap(d.add3D(SIMD3(10, 0, 0)))
        d.refused(sent.name, sent.params)
        XCTAssertEqual(d.points3, [SIMD3(0, 0, 0)])
        let next = try XCTUnwrap(d.add3D(SIMD3(0, 10, 0)))
        XCTAssertEqual((next.params["points"] as? [[Double]])?.first, [0, 0, 0])
    }
}
