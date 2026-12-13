import XCTest
import simd

/// Pushing and pulling a face: what is held and how a drag reads.
final class PushPullTests: XCTestCase {
    /// A unit square at height 1, as two triangles of face 3 (and a triangle of another face).
    func square() -> SceneBody {
        let positions: [Float] = [0, 0, 1, 1, 0, 1, 1, 1, 1, 0, 1, 1, 0, 0, 0, 1, 0, 0]
        return SceneBody(id: 0, name: "Body1", positions: positions, normals: [], indices: [0, 1, 2, 0, 2, 3, 0, 4, 5],
                         triFace: [3, 3, 9], edgePoints: [], edgeIDs: [], color: .one, metallic: 0, roughness: 0.5)
    }

    func testAFlatFaceIsHeldByItsNormalAndOutline() throws {
        let held = try XCTUnwrap(PushPull(body: square(), face: 3, point: SIMD3(0.5, 0.5, 1)))
        XCTAssertEqual(held.normal, SIMD3(0, 0, 1))
        XCTAssertEqual(held.outline.count, 4, "the square's sides, not the diagonal its triangles share")
        XCTAssertNil(PushPull(body: square(), face: 7, point: .zero), "no such face")
    }

    /// Looking from the side with the normal pointing up the screen: a drag up the normal's own
    /// screen length is a millimetre out, down is in, sideways is nothing.
    func testADragReadsAlongTheNormalOnScreen() throws {
        let side = { (q: SIMD3<Double>) -> SIMD2<Double>? in SIMD2(q.x * 50, -q.z * 50) } // 50 pt per mm, y down
        let n = SIMD3<Double>(0, 0, 1), at = SIMD3<Double>(0.5, 0.5, 1)
        XCTAssertEqual(try XCTUnwrap(PushPull.distance(drag: SIMD2(0, -50), from: at, normal: n, project: side)), 1, accuracy: 1e-12)
        XCTAssertEqual(try XCTUnwrap(PushPull.distance(drag: SIMD2(0, 25), from: at, normal: n, project: side)), -0.5, accuracy: 1e-12)
        XCTAssertEqual(try XCTUnwrap(PushPull.distance(drag: SIMD2(80, 0), from: at, normal: n, project: side)), 0, accuracy: 1e-12)
        let topDown = { (q: SIMD3<Double>) -> SIMD2<Double>? in SIMD2(q.x * 50, q.y * 50) } // the normal points at the viewer
        XCTAssertNil(PushPull.distance(drag: SIMD2(0, -50), from: at, normal: n, project: topDown))
    }

    /// A curved face has no one normal to push along.
    func testACurvedFaceIsNotHeld() {
        let positions: [Float] = [0, 0, 0, 1, 0, 0, 1, 1, 0, 1, 0, 0, 2, 0, 1, 2, 1, 1]
        let bent = SceneBody(id: 0, name: "B", positions: positions, normals: [], indices: [0, 1, 2, 3, 4, 5], triFace: [1, 1],
                             edgePoints: [], edgeIDs: [], color: .one, metallic: 0, roughness: 0.5)
        XCTAssertNil(PushPull(body: bent, face: 1, point: .zero))
    }

    /// An edge held for rounding: the radius is how far the finger went across it, not along.
    func testARoundReadsAcrossTheEdge() throws {
        let body = SceneBody(id: 0, name: "Body1", positions: [], normals: [], indices: [], triFace: [],
                             edgePoints: [0, 0, 0, 10, 0, 0, 10, 0, 0, 10, 10, 0], edgeIDs: [4, 5], color: .one, metallic: 0, roughness: 0.5)
        let edge = try XCTUnwrap(EdgeRound(body: body, edge: 4))
        XCTAssertEqual(edge.segments.count, 1)
        let flat = { (q: SIMD3<Double>) -> SIMD2<Double>? in SIMD2(q.x * 10, q.y * 10) } // 10 pt per mm
        let start = SIMD2<Double>(50, 0)
        XCTAssertEqual(edge.radius(drag: SIMD2(0, 30), start: start, mmPerPoint: 0.1, project: flat), 3, accuracy: 1e-12, "across")
        XCTAssertEqual(edge.radius(drag: SIMD2(40, 0), start: start, mmPerPoint: 0.1, project: flat), 0, accuracy: 1e-12, "along")
        XCTAssertNil(EdgeRound(body: body, edge: 9), "no such edge")
    }
}
