import XCTest

/// Natural frequencies: the study needs a body's fixed faces and a material, no loads; its
/// answer is the modes, lowest first.
final class ModalStudyTests: XCTestCase {
    func testAModesStudyNeedsOnlyFixedFacesAndAMaterial() throws {
        var s = StressStudy()
        s.kind = .modes
        XCTAssertNil(s.modesJSON(bodies: [0: "Body1"]), "nothing held yet")
        s.picking = .fixed
        s.toggle(Pick(kind: .face, body: 0, index: 3, point: .zero))
        let json = try XCTUnwrap(s.modesJSON(bodies: [0: "Body1"]), "no load needed")
        XCTAssertEqual(json["body"] as? String, "Body1")
        XCTAssertEqual(json["fixed"] as? [Int], [3])
        XCTAssertEqual(json["material"] as? String, "steel")
        XCTAssertEqual(json["modes"] as? Int, 6)
        XCTAssertLessThanOrEqual(json["elements"] as? Int ?? .max, 4000, "a modal study solves many times: coarser")
        s.material = StressStudy.custom
        XCTAssertEqual((try XCTUnwrap(s.modesJSON(bodies: [0: "Body1"]))["material"] as? [String: Double])?["density"], 7850)
    }

    func testTheAnswerReadsAsModes() {
        let r = ModalResult(json: ["frequencies_hz": [834.0, 834.2, 5000.5], "elements": 640], seconds: 0.8)
        XCTAssertEqual(r.frequencies, [834.0, 834.2, 5000.5])
        XCTAssertEqual(r.elements, 640)
        XCTAssertEqual(ModalResult.hertz(834.04), "834 Hz")
        XCTAssertEqual(ModalResult.hertz(12_345), "12.3 kHz")
        XCTAssertEqual(ModalResult.hertz(4.567), "4.57 Hz")
    }
}
