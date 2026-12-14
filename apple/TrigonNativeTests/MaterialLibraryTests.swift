import XCTest

/// The Appearance panel's library: grouped as the engine says, and a material dragged out of
/// it is known again where it is dropped, and nothing else is taken for one.
final class MaterialLibraryTests: XCTestCase {
    private let json: [String: Any] = ["materials": [
        ["id": "plastic-red-gloss", "name": "Red plastic, gloss", "color": [0.5, 0, 0], "category": "plastic"],
        ["id": "chrome", "name": "Chrome", "color": [0.5, 0.5, 0.5], "metallic": 1, "category": "metal"],
        ["id": "light-warm", "name": "Light, warm", "color": [1, 1, 1], "emission": [5, 3.6, 2], "category": "light"],
        ["id": "plastic-blue-matte", "name": "Blue plastic, matte", "color": [0, 0, 0.5], "category": "plastic"],
    ]]

    func testTheLibraryIsGroupedByCategoryInOrder() {
        let looks = Looks(json: json)
        XCTAssertEqual(looks.categories, ["plastic", "metal", "light"])
        let shuffled = Looks(json: ["materials": [["id": "rubber-a", "name": "a", "color": [0, 0, 0], "category": "rubber"],
                                                  ["id": "chrome", "name": "c", "color": [0, 0, 0], "category": "metal"]]])
        XCTAssertEqual(shuffled.categories, ["metal", "rubber"], "metals before rubber, whatever the engine's order")
        XCTAssertEqual(looks.materials(in: "plastic").map(\.id), ["plastic-red-gloss", "plastic-blue-matte"])
        XCTAssertEqual(looks.materials.first { $0.id == "light-warm" }?.emission, SIMD3(5, 3.6, 2))
        XCTAssertEqual(LookMaterial.categoryName("metal"), "Metals")
    }

    func testADraggedMaterialIsKnownWhereItIsDropped() {
        XCTAssertEqual(LookMaterial.dropped(LookMaterial.dragPayload("chrome")), "chrome")
        XCTAssertNil(LookMaterial.dropped("chrome"), "plain text is not a material")
        XCTAssertNil(LookMaterial.dropped("trigon-material:"), "nor an empty one")
    }
}
