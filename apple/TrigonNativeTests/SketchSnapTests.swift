import XCTest
import simd

/// Drawing a sketch as Shapr3D and Fusion infer it: the finger lands on a point, a centre, a
/// midpoint or a curve near it; otherwise it lines up with a point (a dashed guide shows
/// which), or squares up from the line's start; otherwise on the grid. Each snap says what
/// it found, so the viewport can mark it.
final class SketchSnapTests: XCTestCase {
    /// A sketch with a 20 × 10 rectangle from the origin (its lines) and a circle of radius 5
    /// about (40, 5).
    func targets() -> SnapTargets {
        var t = SnapTargets()
        t.points = [SIMD2(0, 0), SIMD2(20, 0), SIMD2(20, 10), SIMD2(0, 10)]
        t.segments = [(SIMD2(0, 0), SIMD2(20, 0)), (SIMD2(20, 0), SIMD2(20, 10)), (SIMD2(20, 10), SIMD2(0, 10)), (SIMD2(0, 10), SIMD2(0, 0))]
        t.midpoints = [SIMD2(10, 0), SIMD2(20, 5), SIMD2(10, 10), SIMD2(0, 5)]
        t.centers = [SIMD2(40, 5)]
        return t
    }

    func snap(_ p: SIMD2<Double>, anchor: SIMD2<Double>? = nil, step: Double = 0) -> SketchSnap {
        SketchSnap.find(p, in: targets(), tolerance: 1, anchor: anchor, step: step)
    }

    func testPointsCentresAndMidpointsComeFirst() {
        XCTAssertEqual(snap(SIMD2(20.6, 9.5)).kind, .point)
        XCTAssertEqual(snap(SIMD2(20.6, 9.5)).point, SIMD2(20, 10))
        XCTAssertEqual(snap(SIMD2(40.4, 5.3)).kind, .center)
        XCTAssertEqual(snap(SIMD2(10.3, 0.4)).point, SIMD2(10, 0))
        XCTAssertEqual(snap(SIMD2(10.3, 0.4)).kind, .midpoint)
    }

    func testOnACurveBetweenItsPoints() {
        let s = snap(SIMD2(14, 0.6))
        XCTAssertEqual(s.kind, .onCurve)
        XCTAssertEqual(s.point.y, 0, accuracy: 1e-9); XCTAssertEqual(s.point.x, 14, accuracy: 1e-9)
    }

    func testLiningUpWithAPointShowsAGuide() {
        // Above the rectangle's top right corner, far from any curve: x lines up with it.
        let s = snap(SIMD2(20.4, 30))
        XCTAssertEqual(s.kind, .aligned)
        XCTAssertEqual(s.point, SIMD2(20, 30))
        XCTAssertEqual(s.guides, [SketchSnap.Guide(from: SIMD2(20, 10), to: SIMD2(20, 30))], "from the nearest point it lines up with")
        // Lined up both ways: where the guides cross.
        let both = snap(SIMD2(39.6, 10.3))
        XCTAssertEqual(both.point, SIMD2(40, 10))
        XCTAssertEqual(both.guides.count, 2)
    }

    func testSquaringFromTheStartThenTheGrid() {
        let level = snap(SIMD2(60, 31), anchor: SIMD2(50, 30.5), step: 0)
        XCTAssertEqual(level.kind, .squared); XCTAssertEqual(level.point.y, 30.5, accuracy: 1e-9)
        let free = snap(SIMD2(63.3, 47.8), step: 1)
        XCTAssertEqual(free.kind, .grid); XCTAssertEqual(free.point, SIMD2(63, 48))
        XCTAssertEqual(snap(SIMD2(63.3, 47.8)).kind, .free)
    }

    func testTargetsFromASketch() throws {
        var s = SketchInfo()
        s.curves = [
            SketchInfo.Curve(points: [SIMD3(0, 0, 0), SIMD3(20, 0, 0)], construction: false, reference: false, id: "l1", kind: "line"),
            SketchInfo.Curve(points: (0...36).map { SIMD3(40 + 5 * cos(Double($0) * .pi / 18), 5 + 5 * sin(Double($0) * .pi / 18), 0) },
                             construction: false, reference: false, id: "c1", kind: "circle"),
        ]
        s.points = [(SIMD3(0, 0, 0), SIMD2(0, 0)), (SIMD3(20, 0, 0), SIMD2(20, 0))]
        let t = SnapTargets(s)
        XCTAssertEqual(t.points.count, 2)
        XCTAssertEqual(t.midpoints, [SIMD2(10, 0)])
        let c = try XCTUnwrap(t.centers.first)
        XCTAssertEqual(c.x, 40, accuracy: 1e-6); XCTAssertEqual(c.y, 5, accuracy: 1e-6)
        XCTAssertGreaterThan(t.segments.count, 30)
    }

    /// While drawing, the size shows by the finger: a line's length and angle, a rectangle's
    /// sides, a circle's diameter.
    func testLiveDimensions() {
        var d = SketchDrawing()
        d.tool = .line; d.anchor = SIMD2(0, 0)
        XCTAssertEqual(d.live(to: SIMD2(30, 40)), "50 mm  53.1°")
        d.tool = .rectangle
        XCTAssertEqual(d.live(to: SIMD2(-20, 12.5)), "20 × 12.5 mm")
        d.tool = .circle
        XCTAssertEqual(d.live(to: SIMD2(3, 4)), "Ø 10 mm")
        d.anchor = nil
        XCTAssertNil(d.live(to: SIMD2(3, 4)))
    }
}
