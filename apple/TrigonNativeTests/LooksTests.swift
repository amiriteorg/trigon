import XCTest

final class LooksTests: XCTestCase {
    private let json: [String: Any] = [
        "materials": [["id": "gold", "name": "Gold", "color": [1.0, 0.8, 0.3], "metallic": 1.0, "roughness": 0.2],
                      ["id": "glass-clear", "name": "Glass", "color": [0.9, 0.9, 0.9], "metallic": 0.0, "roughness": 0.05]],
        "assignments": ["Block": "gold"],
        "face_assignments": [["body": "Block", "face": 2, "material": "glass-clear"]],
    ]

    /// A face's own material is read, resolved for drawing, and each change to it undone.
    func testFaceMaterials() throws {
        let looks = Looks(json: json)
        XCTAssertEqual(looks.faceMaterials["Block"]?[2], "glass-clear")
        let drawn = looks.faceLooks(for: "Block")
        XCTAssertEqual(drawn.map(\.face), [2]); XCTAssertEqual(drawn.first?.roughness ?? 0, 0.05, accuracy: 1e-6)
        XCTAssertTrue(looks.faceLooks(for: "Other").isEmpty)

        // Over a face with its own: back to that; over a bare face: cleared.
        let back = try XCTUnwrap(looks.inverse(of: ["assign": ["body": "Block", "face": 2, "material": "gold"]]))
        XCTAssertEqual((back["assign"] as? [String: Any])?["material"] as? String, "glass-clear")
        XCTAssertEqual((back["assign"] as? [String: Any])?["face"] as? Int, 2)
        let clear = try XCTUnwrap(looks.inverse(of: ["assign": ["body": "Block", "face": 4, "material": "gold"]]))
        XCTAssertEqual((clear["unassign"] as? [String: Any])?["face"] as? Int, 4)
        let restore = try XCTUnwrap(looks.inverse(of: ["unassign": ["body": "Block", "face": 2]]))
        XCTAssertEqual((restore["assign"] as? [String: Any])?["material"] as? String, "glass-clear")
        // The body's own stays as it was.
        XCTAssertEqual((looks.inverse(of: ["assign": ["body": "Block", "material": "glass-clear"]])?["assign"] as? [String: Any])?["material"] as? String, "gold")
    }

    /// The scene drawn: a face's triangles found by their face, and its look laid on its body.
    func testFaceLooksDressTheScene() {
        let body = SceneBody(id: 0, name: "Block", positions: [], normals: [], indices: [0, 1, 2, 2, 3, 0, 4, 5, 6],
                             triFace: [1, 1, 2], edgePoints: [], edgeIDs: [], color: .one, metallic: 0, roughness: 0.5)
        XCTAssertEqual(body.indices(ofFace: 1), [0, 1, 2, 2, 3, 0])
        XCTAssertEqual(body.indices(ofFace: 2), [4, 5, 6])
        XCTAssertEqual(body.indices(ofFace: 9), [])
        let scene = SceneSnapshot(revision: 1, bodies: [body])
        let dressed = scene.dressed { name in name == "Block" ? [FaceLook(face: 2, color: SIMD3(1, 0, 0), metallic: 1, roughness: 0.1)] : [] }
        XCTAssertEqual(dressed.bodies.first?.faceLooks.map(\.face), [2])
    }
}
