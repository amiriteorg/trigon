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

    /// Fillet's and chamfer's handle stands on the picked edge, pointing into the material
    /// between its two faces (against the bisector of their normals), as long as the radius.
    func testAnEdgesHandlePointsIntoTheCorner() throws {
        // Two faces meeting along the X axis: face 1 on top (z = 0, y from -1 to 0, facing +Z),
        // face 2 in front (y = 0, z from -1 to 0, facing +Y); the edge between them is edge 7.
        let positions: [Float] = [0, -1, 0, 1, -1, 0, 1, 0, 0, 0, 0, 0,   // top
                                  0, 0, 0, 1, 0, 0, 1, 0, -1, 0, 0, -1]  // front
        let body = SceneBody(id: 0, name: "Block", positions: positions, normals: [Float](repeating: 0, count: positions.count),
                             indices: [0, 1, 2, 0, 2, 3, 4, 5, 6, 4, 6, 7], triFace: [1, 1, 2, 2],
                             edgePoints: [0, 0, 0, 1, 0, 0], edgeIDs: [7], color: SIMD3(1, 1, 1), metallic: 0, roughness: 0.5)
        let pick = Pick(kind: .edge, body: 0, index: 7, point: SIMD3(0.4, 0, 0))
        let h = try XCTUnwrap(PullHandle(edge: pick, in: body, distance: 2))
        XCTAssertEqual(h.base.x, 0.4, accuracy: 1e-9)
        XCTAssertEqual(h.normal.x, 0, accuracy: 1e-9)
        XCTAssertEqual(h.normal.y, -0.5.squareRoot(), accuracy: 1e-9)
        XCTAssertEqual(h.normal.z, -0.5.squareRoot(), accuracy: 1e-9)
        XCTAssertEqual(h.distance, 2)
        XCTAssertNil(PullHandle(edge: Pick(kind: .face, body: 0, index: 1, point: .zero), in: body, distance: 2), "a face is no edge")
        XCTAssertNil(PullHandle(edge: Pick(kind: .edge, body: 0, index: 99, point: .zero), in: body, distance: 2), "no such edge")
    }

    /// Shell's, Press Pull's and Offset Face's handle stands where the face was tapped, along
    /// the face's normal there (into the body for Shell's wall, out of it for a push or pull).
    func testAFacesHandleFollowsItsNormal() throws {
        // A square on top (face 3, facing +Z) and one in front (face 4, facing +Y).
        let positions: [Float] = [0, -1, 0, 1, -1, 0, 1, 0, 0, 0, 0, 0,
                                  0, 0, 0, 1, 0, 0, 1, 0, -1, 0, 0, -1]
        let body = SceneBody(id: 0, name: "Block", positions: positions, normals: [Float](repeating: 0, count: positions.count),
                             indices: [0, 1, 2, 0, 2, 3, 4, 5, 6, 4, 6, 7], triFace: [3, 3, 4, 4],
                             edgePoints: [], edgeIDs: [], color: SIMD3(1, 1, 1), metallic: 0, roughness: 0.5)
        let top = Pick(kind: .face, body: 0, index: 3, point: SIMD3(0.5, -0.5, 0))
        let out = try XCTUnwrap(PullHandle(face: top, in: body, distance: 4, inward: false))
        XCTAssertEqual(out.normal, SIMD3(0, 0, 1))
        XCTAssertEqual(out.base, SIMD3(0.5, -0.5, 0))
        let wall = try XCTUnwrap(PullHandle(face: Pick(kind: .face, body: 0, index: 4, point: SIMD3(0.5, 0, -0.5)), in: body, distance: 2, inward: true))
        XCTAssertEqual(wall.normal, SIMD3(0, -1, 0), "into the body")
        XCTAssertNil(PullHandle(face: Pick(kind: .face, body: 0, index: 9, point: .zero), in: body, distance: 1, inward: false))
    }

    /// Revolve's angle ring turns about the revolve axis (the sketch's X or Y, or a world axis),
    /// standing on the axis level with the profiles' middle.
    func testTheRevolveRingStandsOnTheAxis() throws {
        let json: [String: Any] = ["outline": [[5, 0, 0], [15, 0, 0], [15, 0, 10], [5, 0, 10]], "holes": [], "point": [10, 5], "area": 100,
                                   "plane": ["origin": [0, 0, 0], "x": [1, 0, 0], "y": [0, 0, 1]]]
        let profile = try XCTUnwrap(SketchProfile(json: json))
        let sketchY = try XCTUnwrap(RevolveAxis.ring(axis: "y", profiles: [profile]))
        XCTAssertEqual(sketchY.axis, SIMD3(0, 0, 1))
        XCTAssertEqual(sketchY.centre, SIMD3(0, 0, 5), "on the axis, level with the middle")
        let worldX = try XCTUnwrap(RevolveAxis.ring(axis: "X", profiles: [profile]))
        XCTAssertEqual(worldX.axis, SIMD3(1, 0, 0))
        XCTAssertEqual(worldX.centre, SIMD3(10, 0, 0))
        XCTAssertNil(RevolveAxis.ring(axis: "y", profiles: []))
    }
}
