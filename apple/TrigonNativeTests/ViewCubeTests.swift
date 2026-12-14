import XCTest
import simd

/// The orientation cube: it shows the faces the camera sees, a tap finds the face, edge or
/// corner under it, and each part's view looks from that side.
final class ViewCubeTests: XCTestCase {
    /// The world axes as `ViewportModel.triad` gives them for `cam`.
    func axes(_ cam: Camera) -> CubeGeometry.Axes {
        [SIMD3<Double>(1, 0, 0), SIMD3(0, 1, 0), SIMD3(0, 0, 1)].map { a in
            (SIMD2(simd_dot(a, cam.right), -simd_dot(a, cam.upward)), simd_dot(a, cam.back))
        }
    }

    let centre = SIMD2<Double>(56, 60)

    /// From the isometric view the chamfered cube shows three faces, the three edges between
    /// them and four corners; the middle of the front face is Front, the corner where the three
    /// meet is that corner, the Front–Top strip is that edge, and a point off the cube is nothing.
    func testATapFindsTheFaceEdgeOrCornerUnderIt() throws {
        let (yaw, pitch) = CubeGeometry.angles(for: SIMD3(1, -1, 1))
        let cam = Camera.looking(at: .zero, distance: 10, yaw: yaw, pitch: pitch)
        let a = axes(cam)
        let cells = CubeGeometry.cells(axes: a, centre: centre, radius: 30)
        XCTAssertEqual(cells.count, 10)
        XCTAssertEqual(Set(cells.compactMap(\.face)), [0, 1, 4], "Front, Right and Top")
        XCTAssertEqual(cells.filter { $0.face == nil && abs($0.part.x) + abs($0.part.y) + abs($0.part.z) == 2 }.count, 3, "three edges")
        let front = CubeGeometry.screen(SIMD3(0, -1, 0), axes: a, centre: centre, radius: 30)
        XCTAssertEqual(CubeGeometry.part(at: front, in: cells), SIMD3(0, -1, 0))
        let corner = CubeGeometry.screen(SIMD3(0.97, -0.97, 0.97), axes: a, centre: centre, radius: 30)
        XCTAssertEqual(CubeGeometry.part(at: corner, in: cells), SIMD3(1, -1, 1))
        let edge = CubeGeometry.screen(SIMD3(0, -0.97, 0.97), axes: a, centre: centre, radius: 30)
        XCTAssertEqual(CubeGeometry.part(at: edge, in: cells), SIMD3(0, -1, 1), "the Front–Top edge")
        XCTAssertNil(CubeGeometry.part(at: SIMD2(2, 2), in: cells))
        // Near a face's border a finger gets the edge or corner there, though the chamfer drawn
        // is thin.
        let nearTop = CubeGeometry.screen(SIMD3(0, -1, 0.7), axes: a, centre: centre, radius: 30)
        XCTAssertEqual(CubeGeometry.part(at: nearTop, in: cells), SIMD3(0, -1, 1))
        let nearCorner = CubeGeometry.screen(SIMD3(0.7, -1, 0.7), axes: a, centre: centre, radius: 30)
        XCTAssertEqual(CubeGeometry.part(at: nearCorner, in: cells), SIMD3(1, -1, 1))
        let inside = CubeGeometry.screen(SIMD3(0.3, -1, 0.3), axes: a, centre: centre, radius: 30)
        XCTAssertEqual(CubeGeometry.part(at: inside, in: cells), SIMD3(0, -1, 0))
    }

    /// Each part's view looks at the centre from that part's direction; Top keeps Front at the
    /// bottom of the screen.
    func testEachPartLooksFromItsSide() {
        for part in [SIMD3<Int>(0, -1, 0), SIMD3(1, 0, 0), SIMD3(0, 0, 1), SIMD3(1, -1, 1), SIMD3(-1, 1, 0), SIMD3(0, 1, -1)] {
            let (yaw, pitch) = CubeGeometry.angles(for: part)
            let cam = Camera.looking(at: .zero, distance: 10, yaw: yaw, pitch: pitch)
            let want = simd_normalize(SIMD3<Double>(part))
            XCTAssertEqual(simd_dot(cam.back, want), 1, accuracy: 1e-6, "\(CubeGeometry.name(of: part))")
        }
        let (yaw, pitch) = CubeGeometry.angles(for: SIMD3(0, 0, 1))
        let top = Camera.looking(at: .zero, distance: 10, yaw: yaw, pitch: pitch)
        XCTAssertGreaterThan(simd_dot(top.upward, SIMD3(0, 1, 0)), 0.99, "the back is up, so the front is at the bottom")
        XCTAssertEqual(CubeGeometry.name(of: SIMD3(1, -1, 1)), "Top Front Right")
    }
}
