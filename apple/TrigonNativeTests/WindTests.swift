import XCTest

final class WindTests: XCTestCase {
    /// A run sends what trigon-core's wind-tunnel tests run: the tapped bodies, the fluid, the
    /// velocity's direction and speed, Quick or Fine; its answer reads back.
    func testAWindRunSendsItsCase() throws {
        var w = WindStudy()
        XCTAssertNil(w.json(bodies: [0: "Car"]), "no body yet")
        w.toggle(Pick(kind: .face, body: 0, index: 3, point: .zero))
        w.direction = "-Y"; w.speed = 25; w.fluid = "water"
        var j = try XCTUnwrap(w.json(bodies: [0: "Car"]))
        XCTAssertEqual(j["bodies"] as? [String], ["Car"]); XCTAssertEqual(j["fluid"] as? String, "water")
        XCTAssertEqual(j["speed"] as? Double, 25); XCTAssertEqual(j["direction"] as? [Double], [0, -1, 0])
        XCTAssertEqual(j["cells"] as? Int, 200_000); XCTAssertEqual(j["flow_times"] as? Double, 12)
        w.fine = true
        j = try XCTUnwrap(w.json(bodies: [0: "Car"]))
        XCTAssertEqual(j["cells"] as? Int, 1_000_000); XCTAssertEqual(j["flow_times"] as? Double, 20)
        // A second body goes in with it; a second tap on one lets it go.
        w.toggle(Pick(kind: .face, body: 1, index: 0, point: .zero))
        XCTAssertEqual(w.json(bodies: [0: "Car", 1: "Trailer"])?["bodies"] as? [String], ["Car", "Trailer"])
        w.toggle(Pick(kind: .edge, body: 0, index: 1, point: .zero))
        XCTAssertEqual(w.json(bodies: [0: "Car", 1: "Trailer"])?["bodies"] as? [String], ["Trailer"])
        w.toggle(Pick(kind: .face, body: 1, index: 2, point: .zero))
        XCTAssertNil(w.json(bodies: [0: "Car", 1: "Trailer"]), "nothing left in the tunnel")
        let r = WindResult(json: ["drag_n": 0.12, "drag_coefficient": 1.05, "reynolds": 13_200.0, "converged": true], seconds: 4)
        XCTAssertEqual(r.drag, 0.12); XCTAssertEqual(r.dragCoefficient, 1.05); XCTAssertEqual(r.reynolds, 13_200); XCTAssertTrue(r.converged)
    }

    /// The run's slice reads back as a picture: rows from the top down (the engine's rows go up),
    /// where the part is is graphite, the slowest air blue and the fastest red.
    func testTheSliceIsAPicture() throws {
        // 3 × 2 samples; the engine's first row is the bottom one.
        let j: [String: Any] = ["slice": ["samples": [3, 2], "width": 60.0, "height": 30.0,
                                          "speed": [0.0, 1.0, 2.0, 4.0, 0.0, 1.0],
                                          "fluid": [true, true, true, true, false, true]]]
        let r = WindResult(json: j, seconds: 1)
        let s = try XCTUnwrap(r.slice)
        XCTAssertEqual(s.columns, 3); XCTAssertEqual(s.rows, 2); XCTAssertEqual(s.top, 4)
        let px = s.pixels()
        XCTAssertEqual(px.count, 3 * 2 * 4)
        func at(_ x: Int, _ y: Int) -> [UInt8] { Array(px[(y * 3 + x) * 4 ..< (y * 3 + x) * 4 + 4]) }
        XCTAssertEqual(at(0, 0), [229, 38, 25, 255], "the fastest (top left: the engine's row 1) is red")
        XCTAssertEqual(at(1, 0), FlowSlice.solid, "the part")
        XCTAssertEqual(at(0, 1), [25, 63, 229, 255], "still air is blue")
        XCTAssertNil(WindResult(json: [:], seconds: 0).slice, "no slice, none shown")
    }
}
