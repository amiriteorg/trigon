import XCTest

/// Steady heat: faces held at a temperature, faces heated with a power; the answer reads as
/// the coolest and hottest temperatures.
final class ThermalStudyTests: XCTestCase {
    func testAHeatStudySendsItsTemperaturesAndHeat() throws {
        var s = StressStudy()
        s.kind = .heat
        XCTAssertNil(s.heatJSON(bodies: [0: "Fin"]), "nothing held yet")
        s.picking = .held
        s.toggle(Pick(kind: .face, body: 0, index: 1, point: .zero))
        s.heldCelsius = 25
        let held = try XCTUnwrap(s.heatJSON(bodies: [0: "Fin"]), "held only: it runs (all at one temperature)")
        XCTAssertEqual((held["temperatures"] as? [[String: Any]])?.first?["celsius"] as? Double, 25)
        XCTAssertEqual((held["heat"] as? [[String: Any]])?.count, 0)
        s.picking = .heated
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
        s.picking = .heated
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
        XCTAssertEqual(air["emissivity"], 0, "radiating is off unless asked for")
        s.emissivity = 0.9
        XCTAssertEqual((try XCTUnwrap(s.heatJSON(bodies: [0: "Fin"]))["convection"] as? [String: Double])?["emissivity"], 0.9)
    }

    func testTheAnswerReadsAsTemperatures() {
        let r = ThermalResult(json: ["min_temperature": 20.0, "max_temperature": 80.04, "heat_in": 5.0, "elements": 3000], seconds: 0.2)
        XCTAssertEqual(r.coolest, 20)
        XCTAssertEqual(r.hottest, 80.04, accuracy: 1e-9)
        XCTAssertEqual(ThermalResult.celsius(80.04), "80.0 °C")
        XCTAssertEqual(r.elements, 3000)
    }

    /// A stress study may warm the body, to a temperature or by the heat study's set-up; warmed,
    /// it needs no loaded face.
    func testAStressStudyCanWarmTheBody() throws {
        var s = StressStudy()
        s.toggle(Pick(kind: .face, body: 0, index: 1, point: .zero))
        XCTAssertNil(s.json(bodies: [0: "Bar"]), "held, not loaded nor warmed")
        s.warmed = true
        s.warmCelsius = 120
        let warm = try XCTUnwrap(s.json(bodies: [0: "Bar"]))
        XCTAssertEqual((warm["thermal"] as? [String: Any])?["celsius"] as? Double, 120)
        XCTAssertEqual((warm["loads"] as? [Any])?.count, 0)
        s.warmByHeat = true
        XCTAssertNil(s.json(bodies: [0: "Bar"]), "the heat study has nothing held yet")
        s.heldFaces = [Pick(kind: .face, body: 0, index: 1, point: .zero)]
        s.heatedFaces = [Pick(kind: .face, body: 0, index: 4, point: .zero)]
        let heated = try XCTUnwrap(s.json(bodies: [0: "Bar"]))
        let heat = try XCTUnwrap((heated["thermal"] as? [String: Any])?["heat"] as? [String: Any])
        XCTAssertNotNil(heat["temperatures"])
        XCTAssertEqual(((heat["heat"] as? [[String: Any]])?.first)?["faces"] as? [Int], [4])
    }

    /// Taps go into the study shown: switched to Heat, into its held faces; back, into the fixed.
    func testTapsFollowTheStudyShown() {
        var s = StressStudy()
        XCTAssertEqual(s.picking, .fixed)
        s.kind = .heat
        XCTAssertEqual(s.picking, .held)
        s.picking = .heated
        s.kind = .stress
        XCTAssertEqual(s.picking, .fixed)
    }

    /// Over time, the study sends its duration and start, and its answer carries the hottest
    /// temperature at each step, which the chart scales to fit.
    func testOverTimeSendsItsDurationAndReadsItsHistory() throws {
        var s = StressStudy()
        s.kind = .heat
        s.toggle(Pick(kind: .face, body: 0, index: 1, point: .zero))
        s.overTime = true
        s.overSeconds = 600
        s.startCelsius = 25
        let tr = try XCTUnwrap(s.heatJSON(bodies: [0: "Fin"])?["transient"] as? [String: Double])
        XCTAssertEqual(tr["seconds"], 600)
        XCTAssertEqual(tr["initial_celsius"], 25)
        let r = ThermalResult(json: ["min_temperature": 25.0, "max_temperature": 60.0, "history": [[12.0, 30.0], [24.0, 41.0], [36.0, 47.5]]], seconds: 1)
        XCTAssertEqual(r.history.map(\.0), [12, 24, 36])
        XCTAssertEqual(r.history.last?.1, 47.5)
        let points = ThermalResult.chart(r.history, from: 25, size: CGSize(width: 100, height: 50))
        XCTAssertEqual(points.first?.x ?? -1, 100.0 / 3, accuracy: 1e-9, "time across from 0")
        XCTAssertEqual(points.last?.x ?? -1, 100, accuracy: 1e-9)
        XCTAssertEqual(points.last?.y ?? -1, 0, accuracy: 1e-9, "the hottest at the top")
    }
}
