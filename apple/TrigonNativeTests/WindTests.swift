import XCTest

final class WindTests: XCTestCase {
    /// A run sends what trigon-core's wind-tunnel test runs: the tapped body, the fluid, the
    /// velocity's direction and speed, Quick or Fine; its answer reads back.
    func testAWindRunSendsItsCase() throws {
        var w = WindStudy()
        XCTAssertNil(w.json(bodies: [0: "Car"]), "no body yet")
        w.toggle(Pick(kind: .face, body: 0, index: 3, point: .zero))
        w.direction = "-Y"; w.speed = 25; w.fluid = "water"
        var j = try XCTUnwrap(w.json(bodies: [0: "Car"]))
        XCTAssertEqual(j["body"] as? String, "Car"); XCTAssertEqual(j["fluid"] as? String, "water")
        XCTAssertEqual(j["speed"] as? Double, 25); XCTAssertEqual(j["direction"] as? [Double], [0, -1, 0])
        XCTAssertEqual(j["cells"] as? Int, 150_000)
        w.fine = true
        j = try XCTUnwrap(w.json(bodies: [0: "Car"]))
        XCTAssertEqual(j["cells"] as? Int, 1_000_000); XCTAssertEqual(j["flow_times"] as? Double, 20)
        w.toggle(Pick(kind: .edge, body: 0, index: 1, point: .zero))
        XCTAssertNil(w.body, "a second tap on the body lets it go")
        let r = WindResult(json: ["drag_n": 0.12, "drag_coefficient": 1.05, "reynolds": 13_200.0, "converged": true], seconds: 4)
        XCTAssertEqual(r.drag, 0.12); XCTAssertEqual(r.dragCoefficient, 1.05); XCTAssertEqual(r.reynolds, 13_200); XCTAssertTrue(r.converged)
    }
}
