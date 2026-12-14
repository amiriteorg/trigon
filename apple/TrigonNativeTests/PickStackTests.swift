import XCTest
import simd

/// Holding a finger on the model lists everything under it, front to back: each body once, at
/// the face the finger's ray meets first on it, so what is hidden behind can be picked.
final class PickStackTests: XCTestCase {
    /// A square (two triangles) at height `z`, its face `face`, as a body named `name`.
    private func square(_ id: Int, _ name: String, z: Float, face: UInt32, half: Float = 10) -> SceneBody {
        SceneBody(id: id, name: name,
                  positions: [-half, -half, z, half, -half, z, half, half, z, -half, half, z],
                  normals: [0, 0, 1, 0, 0, 1, 0, 0, 1, 0, 0, 1],
                  indices: [0, 1, 2, 0, 2, 3], triFace: [face, face],
                  edgePoints: [], edgeIDs: [], color: SIMD3(1, 1, 1), metallic: 0, roughness: 0.5)
    }

    func testEverythingUnderTheFingerFrontToBack() {
        // Seen from above: the lid at z = 20 hides the base at z = 0; a plate off to the side
        // is not under the finger.
        let base = square(0, "Base", z: 0, face: 4)
        let lid = square(1, "Lid", z: 20, face: 9)
        var plate = square(2, "Plate", z: 30, face: 1, half: 2)
        plate = SceneBody(id: 2, name: "Plate", positions: plate.positions.enumerated().map { $0.offset % 3 == 0 ? $0.element + 50 : $0.element },
                          normals: plate.normals, indices: plate.indices, triFace: plate.triFace, edgePoints: [], edgeIDs: [],
                          color: plate.color, metallic: 0, roughness: 0.5)
        let stack = PickStack.under([base, lid, plate], origin: SIMD3(1, 2, 100), direction: SIMD3(0, 0, -1))
        XCTAssertEqual(stack.map(\.body), [1, 0], "the lid first, then the base behind it; not the plate")
        XCTAssertEqual(stack.map(\.index), [9, 4])
        XCTAssertEqual(stack.first?.kind, .face)
        XCTAssertEqual(stack.first?.point.z ?? 0, 20, accuracy: 1e-6)
        XCTAssertEqual(stack.last?.point.x ?? 0, 1, accuracy: 1e-6)
    }

    func testABodyMetTwiceIsListedOnceAtItsNearestFace() {
        // A box's top and bottom both under the finger: one entry, its top.
        let top = square(0, "Box", z: 10, face: 1)
        let bottom = square(0, "Box", z: 0, face: 2)
        let box = SceneBody(id: 0, name: "Box", positions: top.positions + bottom.positions, normals: top.normals + bottom.normals,
                            indices: [0, 1, 2, 0, 2, 3, 4, 5, 6, 4, 6, 7], triFace: [1, 1, 2, 2], edgePoints: [], edgeIDs: [],
                            color: SIMD3(1, 1, 1), metallic: 0, roughness: 0.5)
        let stack = PickStack.under([box], origin: SIMD3(0.5, 0.5, 50), direction: SIMD3(0, 0, -1))
        XCTAssertEqual(stack.map(\.index), [1])
    }

    func testNothingUnderTheFingerIsEmpty() {
        XCTAssertTrue(PickStack.under([square(0, "Base", z: 0, face: 1)], origin: SIMD3(100, 100, 10), direction: SIMD3(0, 0, -1)).isEmpty)
    }
}
