import XCTest

/// Steady heat: faces held at a temperature, faces heated with a power; the answer reads as
/// the coolest and hottest temperatures.
final class ThermalStudyTests: XCTestCase {
    func testAHeatStudySendsItsTemperaturesAndHeat() throws {
        var s = StressStudy()
        s.kind = .heat
        XCTAssertNil(s.heatJSON(bodies: [0: "Fin"]), "nothing held yet")
        s.picking = .fixed
        s.toggle(Pick(kind: .face, body: 0, index: 1, point: .zero))
        s.heldCelsius = 25
        let held = try XCTUnwrap(s.heatJSON(bodies: [0: "Fin"]), "held only: it runs (all at one temperature)")
        XCTAssertEqual((held["temperatures"] as? [[String: Any]])?.first?["celsius"] as? Double, 25)
        XCTAssertEqual((held["heat"] as? [[String: Any]])?.count, 0)
        s.picking = .load
        s.toggle(Pick(kind: .face, body: 0, index: 4, point: .zero))
        s.watts = 12
        let json = try XCTUnwrap(s.heatJSON(bodies: [0: "Fin"]))
        let heat = try XCTUnwrap((json["heat"] as? [[String: Any]])?.first)
        XCTAssertEqual(heat["faces"] as? [Int], [4])
        XCTAssertEqual(heat["watts"] as? Double, 12)
        XCTAssertEqual(json["material"] as? String, "steel")
        s.material = StressStudy.custom
        XCTAssertEqual((try XCTUnwrap(s.heatJSON(bodies: [0: "Fin"]))["material"] as? [String: Double])?["conductivity"], 50)
    }

    /// Cooled by the air, a study needs no held face; the air's coefficient and temperature go.
    func testAirCoolingNeedsNoHeldFace() throws {
        var s = StressStudy()
        s.kind = .heat
        s.picking = .load
        s.toggle(Pick(kind: .face, body: 0, index: 4, point: .zero))
        XCTAssertNil(s.heatJSON(bodies: [0: "Fin"]), "nothing held and no air: no steady state")
        s.airCooled = true
        s.filmCoefficient = 15
        s.airCelsius = 22
        let json = try XCTUnwrap(s.heatJSON(bodies: [0: "Fin"]))
        XCTAssertEqual((json["temperatures"] as? [[String: Any]])?.count, 0)
        let air = try XCTUnwrap(json["convection"] as? [String: Double])
        XCTAssertEqual(air["coefficient"], 15)
        XCTAssertEqual(air["air_celsius"], 22)
    }

    func testTheAnswerReadsAsTemperatures() {
        let r = ThermalResult(json: ["min_temperature": 20.0, "max_temperature": 80.04, "heat_in": 5.0, "elements": 3000], seconds: 0.2)
        XCTAssertEqual(r.coolest, 20)
        XCTAssertEqual(r.hottest, 80.04, accuracy: 1e-9)
        XCTAssertEqual(ThermalResult.celsius(80.04), "80.0 °C")
        XCTAssertEqual(r.elements, 3000)
    }
}
