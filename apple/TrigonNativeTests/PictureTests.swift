import XCTest
import simd

/// Canvases and decals as the viewport draws them.
final class PictureTests: XCTestCase {
    /// A 60 × 30 picture lying on z = 10.
    func picture(cover: [SIMD2<Float>] = []) -> SceneImage {
        SceneImage(corners: [SIMD3(0, 0, 10), SIMD3(60, 0, 10), SIMD3(60, 30, 10), SIMD3(0, 30, 10)],
                   opacity: 1, width: 2, height: 1, rgba: [UInt8](repeating: 255, count: 8), cover: cover, decal: cover.isEmpty == false)
    }

    /// With no cover the whole picture is two triangles over its corners; the bottom-left
    /// corner takes the texture's bottom-left (rows run from the top, so v is 1 there).
    func testAWholePictureIsItsRectangle() {
        let t = picture().triangles
        XCTAssertEqual(t.count, 6)
        XCTAssertEqual(t[0].position, SIMD3(0, 0, 10)); XCTAssertEqual(t[0].uv, SIMD2(0, 1))
        XCTAssertEqual(t[2].position, SIMD3(60, 30, 10)); XCTAssertEqual(t[2].uv, SIMD2(1, 0))
        XCTAssertEqual(Set(t.map { "\($0.position)" }).count, 4, "four corners")
    }

    /// A decal's cover places each of its triangles on the part of the picture it covers: the
    /// middle two thirds of a 60 mm picture run from x = 10 to x = 50.
    func testADecalCoversWhatItsFaceShows() {
        let t = picture(cover: [SIMD2(1.0 / 6, 0), SIMD2(5.0 / 6, 0), SIMD2(5.0 / 6, 1)]).triangles
        XCTAssertEqual(t.count, 3)
        XCTAssertEqual(t[0].position.x, 10, accuracy: 1e-4); XCTAssertEqual(t[1].position.x, 50, accuracy: 1e-4)
        XCTAssertEqual(t[2].position, SIMD3(50, 30, 10))
        XCTAssertEqual(t[2].uv.x, 5.0 / 6, accuracy: 1e-6); XCTAssertEqual(t[2].uv.y, 0)
    }

    /// Decal puts a PNG, JPEG or SVG on the face tapped (its body and index, and the point
    /// tapped, which trigon-core puts on the face); anything else, no face, or a body with no
    /// name sends nothing.
    func testDecalGoesOnThePickedFace() throws {
        let face = Pick(kind: .face, body: 0, index: 3, point: SIMD3(20, 20, 10))
        let bodies = [0: "Body1"]
        let (name, p) = try XCTUnwrap(Interchange.decal(URL(fileURLWithPath: "/tmp/x/Logo.PNG"), on: face, bodies: bodies))
        XCTAssertEqual(name, "trigon.decal")
        XCTAssertEqual(p["path"] as? String, "/tmp/x/Logo.PNG")
        XCTAssertEqual(p["face"] as? [Double], [20, 20, 10])
        XCTAssertEqual(p["body"] as? String, "Body1"); XCTAssertEqual(p["index"] as? Int, 3)
        XCTAssertNotNil(Interchange.decal(URL(fileURLWithPath: "/a.jpeg"), on: face, bodies: bodies))
        XCTAssertNotNil(Interchange.decal(URL(fileURLWithPath: "/a.svg"), on: face, bodies: bodies))
        XCTAssertNil(Interchange.decal(URL(fileURLWithPath: "/a.stl"), on: face, bodies: bodies))
        XCTAssertNil(Interchange.decal(URL(fileURLWithPath: "/a.png"), on: face, bodies: [:]))
        XCTAssertNil(Interchange.decal(URL(fileURLWithPath: "/a.png"), on: Pick(kind: .edge, body: 0, index: 1, point: .zero), bodies: bodies))
    }
}
