import XCTest
import simd

/// SolidCraft-style commands: what their dialogs take and what OK sends the engine.
final class CommandTests: XCTestCase {
    func edge(_ i: Int) -> Pick { Pick(kind: .edge, body: 0, index: i, point: SIMD3(Double(i), 0, 0)) }
    func face(_ i: Int) -> Pick { Pick(kind: .face, body: 0, index: i, point: SIMD3(0, 0, Double(i))) }
    let bodies = [0: "Body1"]

    /// Fillet takes edges (not faces), a tap on one already in takes it out, and OK sends them
    /// all with the radius; with none picked there is nothing to send.
    func testFilletCollectsEdges() throws {
        var d = CommandDialog(.fillet)
        XCTAssertNil(d.engineCommand(bodies: bodies, profilePoints: []), "no edges yet")
        d.toggle(face(1))
        XCTAssertTrue(d.picks.isEmpty, "a face is not an edge")
        d.toggle(edge(3)); d.toggle(edge(5)); d.toggle(edge(3))
        XCTAssertEqual(d.picks.map(\.index), [5])
        d.toggle(edge(7))
        d.values["Radius"] = 1.5
        let (command, params) = try XCTUnwrap(d.engineCommand(bodies: bodies, profilePoints: []))
        XCTAssertEqual(command, "solid.fillet")
        XCTAssertEqual((params["edges"] as? [[String: Any]])?.compactMap { $0["index"] as? Int }, [5, 7])
        XCTAssertEqual(params["radius"] as? Double, 1.5)
    }

    /// Press Pull holds one face: a second pick replaces the first.
    func testPressPullHoldsOneFace() throws {
        var d = CommandDialog(.pressPull)
        d.toggle(face(1)); d.toggle(face(2))
        XCTAssertEqual(d.picks.map(\.index), [2])
        let (command, params) = try XCTUnwrap(d.engineCommand(bodies: bodies, profilePoints: []))
        XCTAssertEqual(command, "solid.press_pull")
        XCTAssertEqual(params["face"] as? [Double], [0, 0, 2])
        XCTAssertEqual(params["distance"] as? Double, 5)
    }

    /// New Sketch goes on the face picked, else on the ground plane.
    func testNewSketchOnAFaceOrTheGround() throws {
        var d = CommandDialog(.sketch)
        XCTAssertEqual(try XCTUnwrap(d.engineCommand(bodies: bodies, profilePoints: [])).1["plane"] as? String, "XY")
        d.toggle(face(4))
        let plane = try XCTUnwrap(d.engineCommand(bodies: bodies, profilePoints: [])).1["plane"] as? [String: Any]
        XCTAssertEqual(plane?["face"] as? [Double], [0, 0, 4])
    }

    /// Extrude needs a sketch; the profiles picked go as their inside points, none picked sends
    /// none (the engine takes them all); the operation is the dialog's.
    func testExtrudeTakesTheSketchsProfiles() throws {
        XCTAssertNil(CommandDialog(.extrude).engineCommand(bodies: bodies, profilePoints: []), "no sketch")
        var d = CommandDialog(.extrude, sketch: "Sketch2")
        d.operation = "cut"
        d.profiles = [1]
        let (command, params) = try XCTUnwrap(d.engineCommand(bodies: bodies, profilePoints: [SIMD2(0, 0), SIMD2(3, 4)]))
        XCTAssertEqual(command, "solid.extrude")
        XCTAssertEqual(params["sketch"] as? String, "Sketch2")
        XCTAssertEqual(params["operation"] as? String, "cut")
        XCTAssertEqual((params["profiles"] as? [[String: Any]])?.first?["point"] as? [Double], [3, 4])
        d.profiles = []
        XCTAssertNil(try XCTUnwrap(d.engineCommand(bodies: bodies, profilePoints: [SIMD2(0, 0)])).1["profiles"])
    }

    /// Commands the native app does not run yet are offered dimmed, not hidden.
    func testUnportedCommandsAreMarked() {
        XCTAssertFalse(ModelCommand.mirror.available)
        XCTAssertTrue(ModelCommand.fillet.available)
        XCTAssertNil(CommandDialog(.mirror).engineCommand(bodies: bodies, profilePoints: []))
    }
}
