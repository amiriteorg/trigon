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
        XCTAssertNil(params["type"], "a plain round by default")
        // Varying: from Radius at the end nearest the first edge's tap to End radius at the other.
        d.choices["type"] = "variable"
        d.values["End radius"] = 4
        let varying = try XCTUnwrap(d.engineCommand(bodies: bodies, profilePoints: [])).1
        XCTAssertEqual(varying["type"] as? String, "variable")
        XCTAssertEqual(varying["radius2"] as? Double, 4)
        XCTAssertEqual(varying["start"] as? [Double], [5, 0, 0], "the first edge's tap")
        d.choices["type"] = "curvature"
        let smooth = try XCTUnwrap(d.engineCommand(bodies: bodies, profilePoints: [])).1
        XCTAssertEqual(smooth["type"] as? String, "curvature")
        XCTAssertNil(smooth["radius2"])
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
        // On a face, flat or curved: Trigon's command picks the face's plane or its tangent plane.
        let (command, params) = try XCTUnwrap(d.engineCommand(bodies: bodies, profilePoints: []))
        XCTAssertEqual(command, "trigon.sketch_on_face")
        XCTAssertEqual(params["face"] as? [Double], [0, 0, 4])
    }

    /// With no face, New Sketch goes on the plane chosen: an origin plane, or a construction
    /// plane of the design, which every plane menu offers.
    func testNewSketchOnAnOriginOrConstructionPlane() throws {
        var d = CommandDialog(.sketch)
        d.planes = ["Plane1"]
        XCTAssertEqual(d.options(for: "on").map(\.0), ["XY", "XZ", "YZ", "Plane1"])
        d.choices["on"] = "Plane1"
        XCTAssertEqual(try XCTUnwrap(d.engineCommand(bodies: bodies, profilePoints: [])).1["plane"] as? String, "Plane1")
        d.choices["on"] = "XZ"
        XCTAssertEqual(try XCTUnwrap(d.engineCommand(bodies: bodies, profilePoints: [])).1["plane"] as? String, "XZ")
        var offset = CommandDialog(.offsetPlane)
        offset.planes = ["Plane1"]
        XCTAssertEqual(offset.options(for: "base").last?.0, "Plane1", "a plane offsets from a construction plane too")
        XCTAssertEqual(CommandDialog(.revolve).options(for: "axis").count, 5, "other menus keep their options")
    }

    /// An axis menu that turns something (Revolve, Surface Revolve, a circular Pattern) also
    /// offers the design's construction axes, and sends the one chosen by name; a linear
    /// Pattern's direction keeps to the world axes.
    func testTurningMenusOfferConstructionAxes() throws {
        var revolve = CommandDialog(.revolve, sketch: "Sketch1")
        revolve.axes = ["Axis1"]
        XCTAssertEqual(revolve.options(for: "axis").map(\.0), ["x", "y", "X", "Y", "Z", "Axis1"])
        revolve.choices["axis"] = "Axis1"
        XCTAssertEqual(try XCTUnwrap(revolve.engineCommand(bodies: bodies, profilePoints: [])).1["axis"] as? String, "Axis1")
        var surface = CommandDialog(.surfaceRevolve, sketch: "Sketch1")
        surface.axes = ["Axis1"]
        XCTAssertEqual(surface.options(for: "axis").last?.0, "Axis1")
        var pattern = CommandDialog(.pattern)
        pattern.axes = ["Axis1"]
        XCTAssertEqual(pattern.options(for: "axis").map(\.0), ["X", "Y", "Z"], "a linear pattern runs along a world axis")
        pattern.choices["type"] = "circular"
        XCTAssertEqual(pattern.options(for: "axis").map(\.0), ["X", "Y", "Z", "Axis1"])
        XCTAssertEqual(CommandDialog(.sketch).options(for: "on").count, 3, "plane menus take no axes")
    }

    /// Emboss takes the sketch's profiles and, optionally, the face to wrap onto; it sends
    /// the depth and whether it raises or cuts.
    func testEmbossWrapsTheSketchOntoAFace() throws {
        XCTAssertNil(CommandDialog(.emboss).engineCommand(bodies: bodies, profilePoints: []), "no sketch")
        var d = CommandDialog(.emboss, sketch: "Sketch2")
        d.values["Depth"] = 0.5; d.choices["mode"] = "deboss"
        var (command, params) = try XCTUnwrap(d.engineCommand(bodies: bodies, profilePoints: []))
        XCTAssertEqual(command, "solid.emboss")
        XCTAssertEqual(params["sketch"] as? String, "Sketch2")
        XCTAssertEqual(params["mode"] as? String, "deboss")
        XCTAssertNil(params["face"], "the face is inferred when none is picked")
        d.toggle(face(7))
        (_, params) = try XCTUnwrap(d.engineCommand(bodies: bodies, profilePoints: []))
        XCTAssertEqual(params["face"] as? [Double], [0, 0, 7])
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

    /// Extrude's options, as trigon-core's `the_apps_extrude_options_run` runs them: a distance
    /// one way by default; To Object needs its face; Through All and To Next send no distance;
    /// Symmetric and Flipped are directions, Two Sides a second distance; a taper and a start
    /// offset go only when set.
    func testExtrudeOptionsSendWhatTheEngineRuns() throws {
        func send(_ set: (inout CommandDialog) -> Void) -> [String: Any]? {
            var d = CommandDialog(.extrude, sketch: "Sketch1")
            set(&d)
            return d.engineCommand(bodies: bodies, profilePoints: [])?.1
        }
        var p = try XCTUnwrap(send { _ in })
        XCTAssertEqual(p["distance"] as? Double, 10)
        for key in ["direction", "distance2", "taper", "start_offset", "to", "through_all", "to_next"] { XCTAssertNil(p[key], key) }

        XCTAssertNil(send { $0.choices["extent"] = "to" }, "To Object needs its face")
        p = try XCTUnwrap(send { $0.choices["extent"] = "to"; $0.toggle(face(30)) })
        XCTAssertEqual(p["to"] as? [Double], [0, 0, 30]); XCTAssertNil(p["distance"])
        p = try XCTUnwrap(send { $0.choices["extent"] = "through" })
        XCTAssertEqual(p["through_all"] as? Bool, true); XCTAssertNil(p["distance"])
        p = try XCTUnwrap(send { $0.choices["extent"] = "next" })
        XCTAssertEqual(p["to_next"] as? Bool, true); XCTAssertNil(p["distance"])

        p = try XCTUnwrap(send { $0.choices["direction"] = "symmetric" })
        XCTAssertEqual(p["direction"] as? String, "symmetric")
        p = try XCTUnwrap(send { $0.choices["direction"] = "negative" })
        XCTAssertEqual(p["direction"] as? String, "negative")
        p = try XCTUnwrap(send { $0.choices["direction"] = "two"; $0.values["Distance 2"] = 4 })
        XCTAssertEqual(p["distance2"] as? Double, 4); XCTAssertNil(p["direction"])

        p = try XCTUnwrap(send { $0.values["Taper"] = -10; $0.values["Start offset"] = 5 })
        XCTAssertEqual(p["taper"] as? String, "-10.0 deg"); XCTAssertEqual(p["start_offset"] as? Double, 5)
    }

    /// Revolve's options, as trigon-core's `the_apps_revolve_options_run` runs them: an angle
    /// one way by default; Flipped turns the other way, Symmetric splits it, Two Sides adds a
    /// second angle; To Object needs its face and sends no angle.
    func testRevolveOptionsSendWhatTheEngineRuns() throws {
        func send(_ set: (inout CommandDialog) -> Void) -> [String: Any]? {
            var d = CommandDialog(.revolve, sketch: "Sketch1")
            set(&d)
            return d.engineCommand(bodies: bodies, profilePoints: [])?.1
        }
        var p = try XCTUnwrap(send { _ in })
        XCTAssertEqual(p["angle"] as? String, "360.0 deg"); XCTAssertEqual(p["axis"] as? String, "x")
        for key in ["direction", "angle2", "to"] { XCTAssertNil(p[key], key) }
        p = try XCTUnwrap(send { $0.values["Angle"] = 90; $0.choices["direction"] = "negative" })
        XCTAssertEqual(p["angle"] as? String, "-90.0 deg")
        p = try XCTUnwrap(send { $0.values["Angle"] = 90; $0.choices["direction"] = "symmetric" })
        XCTAssertEqual(p["direction"] as? String, "symmetric"); XCTAssertEqual(p["angle"] as? String, "90.0 deg")
        p = try XCTUnwrap(send { $0.values["Angle"] = 60; $0.values["Angle 2"] = 30; $0.choices["direction"] = "two" })
        XCTAssertEqual(p["angle2"] as? String, "30.0 deg")
        XCTAssertNil(send { $0.choices["extent"] = "to" }, "To Object needs its face")
        p = try XCTUnwrap(send { $0.choices["extent"] = "to"; $0.toggle(face(5)) })
        XCTAssertEqual(p["to"] as? [Double], [0, 0, 5]); XCTAssertNil(p["angle"])
    }

    /// Every command in the ribbon runs now; Parameters opens its table (the panel sends the
    /// changes), so its dialog has no engine command of its own.
    func testEveryCommandIsAvailable() {
        XCTAssertEqual(ModelCommand.allCases.filter { !$0.available }, [])
        XCTAssertNil(CommandDialog(.parameters).engineCommand(bodies: bodies, profilePoints: []))
    }

    /// A pattern along a path (a sketch's curves), and a pattern of a feature (a hole) rather than
    /// of bodies: the features come from the design, after Bodies in the Of menu.
    func testAPatternRunsAlongAPathAndRepeatsAFeature() throws {
        var d = CommandDialog(.pattern)
        d.dynamicOptions["of"] = ["Hole1", "Extrude2"]
        XCTAssertEqual(d.options(for: "of").map(\.0), ["bodies", "Hole1", "Extrude2"])
        d.toggle(face(1))
        d.choices["type"] = "path"
        XCTAssertNil(d.engineCommand(bodies: bodies, profilePoints: []), "a path pattern needs its path")
        d.active = "path"
        d.toggle(curve("Rail", "a"))
        d.toggle(curve("Rail", "b"))
        var (command, params) = try XCTUnwrap(d.engineCommand(bodies: bodies, profilePoints: []))
        XCTAssertEqual(command, "solid.pattern.path")
        XCTAssertEqual(params["path_sketch"] as? String, "Rail")
        XCTAssertEqual(params["path"] as? [String], ["a", "b"])
        XCTAssertEqual(params["bodies"] as? [String], ["Body1"])
        XCTAssertEqual(params["count"] as? Int, 4)
        d.choices["of"] = "Hole1"
        d.choices["type"] = "rectangular"
        (command, params) = try XCTUnwrap(d.engineCommand(bodies: bodies, profilePoints: []))
        XCTAssertEqual(command, "solid.pattern.rectangular")
        XCTAssertEqual(params["features"] as? [String], ["Hole1"])
        XCTAssertNil(params["bodies"], "a feature's pattern repeats the feature, not the body")
        var bare = CommandDialog(.pattern)
        bare.dynamicOptions["of"] = ["Hole1"]
        bare.choices["of"] = "Hole1"
        XCTAssertNotNil(bare.engineCommand(bodies: [:], profilePoints: []), "a feature needs no body picked")
    }

    /// Path Flange: a sheet edge (one tap), then a sketch's lines drawn across it, in order; it
    /// sends what trigon-core's test runs.
    func testAPathFlangeTakesAnEdgeAndItsLines() throws {
        var d = CommandDialog(.pathFlange)
        XCTAssertTrue(ModelCommand.sheetCreate.contains(.pathFlange))
        XCTAssertNil(d.engineCommand(bodies: bodies, profilePoints: []))
        d.toggle(edge(4))
        XCTAssertEqual(d.active, "lines", "one edge, then on to the lines")
        d.toggle(curve("Contour", "l1"))
        d.toggle(curve("Contour", "l2"))
        let (command, params) = try XCTUnwrap(d.engineCommand(bodies: bodies, profilePoints: []))
        XCTAssertEqual(command, "sheet.path_flange")
        XCTAssertEqual(params["edge"] as? [Double], [4, 0, 0])
        XCTAssertEqual(params["sketch"] as? String, "Contour")
        XCTAssertEqual(params["curves"] as? [String], ["l1", "l2"])
    }

    /// Jog (a step along a line across the sheet), Bead (a rib along lines) and Perforate (a field of
    /// holes, drawn or cut): what they send is what trigon-core's test runs.
    func testJogBeadAndPerforateSendWhatTheEngineRuns() throws {
        var jog = CommandDialog(.jog)
        jog.toggle(curve("Lines", "l5"))
        jog.values["Offset"] = 12
        var (name, p) = try XCTUnwrap(jog.engineCommand(bodies: bodies, profilePoints: []))
        XCTAssertEqual(name, "sheet.jog")
        XCTAssertEqual(p["sketch"] as? String, "Lines"); XCTAssertEqual(p["curve"] as? String, "l5")
        XCTAssertEqual(p["offset"] as? Double, 12)
        var bead = CommandDialog(.bead)
        bead.toggle(curve("Rib", "l5")); bead.toggle(curve("Rib", "l6"))
        (name, p) = try XCTUnwrap(bead.engineCommand(bodies: bodies, profilePoints: []))
        XCTAssertEqual(name, "sheet.bead")
        XCTAssertEqual(p["curves"] as? [String], ["l5", "l6"])
        XCTAssertNotNil(p["depth"]); XCTAssertNotNil(p["width"])
        var holes = CommandDialog(.perforate)
        holes.choices["cut"] = "model"
        (name, p) = try XCTUnwrap(holes.engineCommand(bodies: bodies, profilePoints: []), "the whole sheet, no pick needed")
        XCTAssertEqual(name, "sheet.perforate")
        XCTAssertEqual(p["cut"] as? String, "model")
        XCTAssertEqual(p["pattern"] as? String, "staggered")
        XCTAssertTrue(ModelCommand.sheetModify.contains(.jog) && ModelCommand.sheetModify.contains(.bead) && ModelCommand.sheetModify.contains(.perforate))
        // A tab: the sketch's profiles drawn on (or level with) a sheet's face join its panel.
        XCTAssertNil(CommandDialog(.sheetTab).engineCommand(bodies: bodies, profilePoints: []), "no sketch yet")
        (name, p) = try XCTUnwrap(CommandDialog(.sheetTab, sketch: "Tab").engineCommand(bodies: bodies, profilePoints: []))
        XCTAssertEqual(name, "sheet.tab")
        XCTAssertEqual(p["sketch"] as? String, "Tab")
        XCTAssertTrue(ModelCommand.sheetCreate.contains(.sheetTab))
    }

    /// Mirror, Pattern and Move take bodies: any face or edge of one picks it, picking it again
    /// leaves it out, and OK names the bodies.
    func testBodyCommandsPickWholeBodies() throws {
        let two = [0: "Body1", 1: "Body2"]
        var d = CommandDialog(.pattern)
        d.toggle(face(1)); d.toggle(edge(2))
        XCTAssertTrue(d.picks.isEmpty, "the second pick of the same body leaves it out")
        d.toggle(face(1)); d.toggle(Pick(kind: .face, body: 1, index: 0, point: .zero))
        d.values["Spacing"] = 50
        d.choices["axis"] = "Y"
        var (command, params) = try XCTUnwrap(d.engineCommand(bodies: two, profilePoints: []))
        XCTAssertEqual(command, "solid.pattern.rectangular")
        XCTAssertEqual(params["bodies"] as? [String], ["Body1", "Body2"])
        XCTAssertEqual(params["dir1"] as? [Double], [0, 1, 0])
        XCTAssertEqual(params["count1"] as? Int, 4)
        XCTAssertEqual(params["spacing1"] as? Double, 50)
        d.choices["type"] = "circular"; d.choices["axis"] = "Z"
        (command, params) = try XCTUnwrap(d.engineCommand(bodies: two, profilePoints: []))
        XCTAssertEqual(command, "solid.pattern.circular")
        XCTAssertEqual(params["axis"] as? String, "Z")
        XCTAssertEqual(params["angle"] as? String, "360.0 deg")
        d.values["Count"] = 1
        XCTAssertNil(d.engineCommand(bodies: two, profilePoints: []), "a pattern of one is nothing")

        var m = CommandDialog(.mirror)
        XCTAssertNil(m.engineCommand(bodies: two, profilePoints: []))
        m.toggle(face(3)); m.choices["plane"] = "YZ"
        (command, params) = try XCTUnwrap(m.engineCommand(bodies: two, profilePoints: []))
        XCTAssertEqual(command, "solid.mirror")
        XCTAssertEqual(params["plane"] as? String, "YZ")

        var mv = CommandDialog(.move)
        mv.toggle(edge(1)); mv.choices["mode"] = "copy"; mv.values["Turn"] = 90
        (command, params) = try XCTUnwrap(mv.engineCommand(bodies: two, profilePoints: []))
        XCTAssertEqual(command, "solid.move")
        XCTAssertEqual(params["translate"] as? [Double], [0, 0, 10])
        XCTAssertEqual(params["copy"] as? Bool, true)
        XCTAssertEqual(params["axis"] as? [Double], [0, 0, 1])
        XCTAssertEqual(params["angle"] as? String, "90.0 deg")
    }

    /// Revolve turns the sketch's profiles about the axis chosen; Offset Plane offsets a face
    /// picked, else the base plane chosen.
    func testRevolveAndOffsetPlane() throws {
        var r = CommandDialog(.revolve, sketch: "Sketch1")
        r.choices["axis"] = "y"; r.values["Angle"] = 180
        var (command, params) = try XCTUnwrap(r.engineCommand(bodies: bodies, profilePoints: []))
        XCTAssertEqual(command, "solid.revolve")
        XCTAssertEqual(params["sketch"] as? String, "Sketch1")
        XCTAssertEqual(params["axis"] as? String, "y")
        XCTAssertEqual(params["angle"] as? String, "180.0 deg")
        XCTAssertNil(CommandDialog(.revolve).engineCommand(bodies: bodies, profilePoints: []), "no sketch")

        var o = CommandDialog(.offsetPlane)
        (command, params) = try XCTUnwrap(o.engineCommand(bodies: bodies, profilePoints: []))
        XCTAssertEqual(command, "construct.plane.offset")
        XCTAssertEqual(params["base"] as? String, "XY")
        o.toggle(face(4))
        (_, params) = try XCTUnwrap(o.engineCommand(bodies: bodies, profilePoints: []))
        XCTAssertEqual((params["base"] as? [String: Any])?["face"] as? [Double], [0, 0, 4])
        XCTAssertEqual(params["offset"] as? Double, 10)
    }

    /// Combine: the first body tapped is the target, and the dialog moves on to the tools;
    /// the target is never its own tool; OK sends the operation and whether tools are kept.
    func testCombineJoinsToolsIntoTheTarget() throws {
        let three = [0: "Body1", 1: "Body2", 2: "Body3"]
        func on(_ body: Int) -> Pick { Pick(kind: .face, body: body, index: 0, point: .zero) }
        var d = CommandDialog(.combine)
        XCTAssertEqual(d.active, "target")
        d.toggle(on(0))
        XCTAssertEqual(d.active, "tools", "a single field hands on to the next")
        d.toggle(on(1)); d.toggle(on(2)); d.toggle(on(0))
        var (command, params) = try XCTUnwrap(d.engineCommand(bodies: three, profilePoints: []))
        XCTAssertEqual(command, "solid.combine")
        XCTAssertEqual(params["target"] as? String, "Body1")
        XCTAssertEqual(params["tools"] as? [String], ["Body2", "Body3"], "the target is not its own tool")
        XCTAssertEqual(params["operation"] as? String, "join")
        XCTAssertEqual(params["keep_tools"] as? Bool, false)
        d.choices["operation"] = "cut"; d.choices["keep"] = "yes"
        (_, params) = try XCTUnwrap(d.engineCommand(bodies: three, profilePoints: []))
        XCTAssertEqual(params["operation"] as? String, "cut")
        XCTAssertEqual(params["keep_tools"] as? Bool, true)
        var none = CommandDialog(.combine)
        none.toggle(on(0))
        XCTAssertNil(none.engineCommand(bodies: three, profilePoints: []), "no tools yet")
    }

    /// A stress study: faces of one body only; a force goes in its direction, a pressure into
    /// the faces; nothing is sent until there are fixed and loaded faces.
    func testAStressStudySendsItsLoad() throws {
        let two = [0: "Beam", 1: "Other"]
        var s = StressStudy()
        XCTAssertNil(s.json(bodies: two))
        s.toggle(Pick(kind: .face, body: 0, index: 2, point: .zero))
        XCTAssertFalse(s.takes(Pick(kind: .face, body: 1, index: 0, point: .zero)), "one body per study")
        s.picking = .load
        s.toggle(Pick(kind: .face, body: 0, index: 5, point: .zero))
        s.force = 250; s.direction = "+Y"
        var json = try XCTUnwrap(s.json(bodies: two))
        XCTAssertEqual(json["body"] as? String, "Beam")
        XCTAssertEqual(json["fixed"] as? [Int], [2])
        var load = try XCTUnwrap((json["loads"] as? [[String: Any]])?.first)
        XCTAssertEqual(load["faces"] as? [Int], [5])
        XCTAssertEqual(load["force"] as? [Double], [0, 250, 0])
        s.loadKind = "pressure"; s.pressure = 2.5
        json = try XCTUnwrap(s.json(bodies: two))
        load = try XCTUnwrap((json["loads"] as? [[String: Any]])?.first)
        XCTAssertEqual(load["pressure"] as? Double, 2.5)
        XCTAssertNil(load["force"])
    }

    /// Load cases: each its own loads over the study's fixed faces and material; a new case
    /// starts as a copy of the one shown; every case is sent, named; one case always remains;
    /// the worst is the one with the smallest safety factor (or the largest stress).
    func testLoadCases() throws {
        let one = [0: "Beam"]
        var s = StressStudy()
        s.toggle(Pick(kind: .face, body: 0, index: 2, point: .zero))
        s.picking = .load
        s.toggle(Pick(kind: .face, body: 0, index: 5, point: .zero))
        s.force = 100
        XCTAssertEqual(s.cases.map(\.name), ["Case 1"])
        s.addCase()
        XCTAssertEqual(s.cases.map(\.name), ["Case 1", "Case 2"]); XCTAssertEqual(s.current, 1)
        XCTAssertEqual(s.force, 100, "a copy of the case shown")
        s.force = 400; s.direction = "+X"
        s.toggle(Pick(kind: .face, body: 0, index: 7, point: .zero))
        let all = s.allJSON(bodies: one)
        XCTAssertEqual(all.map(\.name), ["Case 1", "Case 2"])
        let force = { (j: [String: Any]) in ((j["loads"] as? [[String: Any]])?.first?["force"] as? [Double]) ?? [] }
        XCTAssertEqual(force(all[0].json), [0, 0, -100])
        XCTAssertEqual(force(all[1].json), [400, 0, 0])
        XCTAssertEqual((all[1].json["loads"] as? [[String: Any]])?.first?["faces"] as? [Int], [5, 7])
        XCTAssertEqual((all[0].json["loads"] as? [[String: Any]])?.first?["faces"] as? [Int], [5], "the first case keeps its faces")
        XCTAssertEqual(all[1].json["fixed"] as? [Int], [2], "the fixed faces are the study's")
        s.removeCase()
        XCTAssertEqual(s.cases.map(\.name), ["Case 1"]); XCTAssertEqual(s.current, 0)
        s.removeCase()
        XCTAssertEqual(s.cases.count, 1, "one case always remains")

        var weak = StressResult(json: ["max_von_mises": 300.0, "safety_factor": 0.8], seconds: 1)
        let strong = StressResult(json: ["max_von_mises": 100.0, "safety_factor": 2.5], seconds: 1)
        XCTAssertEqual(StressResult.worst(["Case 1": strong, "Case 2": weak]), "Case 2")
        weak.safetyFactor = nil; var plain = strong; plain.safetyFactor = nil
        XCTAssertEqual(StressResult.worst(["A": plain, "B": weak]), "B", "without safety factors: the largest stress")
    }

    /// The material menu: the solver's names, shown readably.
    func testMaterialTitles() {
        XCTAssertEqual(StressStudy.title("aluminium_7075"), "Aluminium 7075")
        XCTAssertEqual(StressStudy.title("cast_iron"), "Cast iron")
        XCTAssertEqual(StressStudy.title("petg"), "PETG")
        XCTAssertEqual(StressStudy.title("steel"), "Steel")
        XCTAssertEqual(StressStudy.title("acetal"), "Acetal (POM)")
        XCTAssertEqual(StressStudy.materials.count, 14)
    }

    /// A custom material: its numbers go to the solver (stiffness in MPa from the GPa typed);
    /// a library material goes by name.
    func testACustomMaterial() throws {
        var s = StressStudy()
        s.toggle(Pick(kind: .face, body: 0, index: 2, point: .zero))
        s.picking = .load
        s.toggle(Pick(kind: .face, body: 0, index: 5, point: .zero))
        XCTAssertEqual(try XCTUnwrap(s.json(bodies: [0: "Bar"]))["material"] as? String, "steel")
        s.material = StressStudy.custom
        s.customMaterial = CustomMaterial(stiffnessGPa: 70, poisson: 0.33, yieldMPa: 240, density: 2700)
        let m = try XCTUnwrap(s.json(bodies: [0: "Bar"])?["material"] as? [String: Double])
        XCTAssertEqual(m["youngs_modulus"], 70_000); XCTAssertEqual(m["poisson_ratio"], 0.33)
        XCTAssertEqual(m["yield_strength"], 240); XCTAssertEqual(m["density"], 2700)
        XCTAssertEqual(StressStudy.title(StressStudy.custom), "Custom…")
        XCTAssertTrue(StressStudy.menu.last == StressStudy.custom)
    }

    /// A study's numbers keep three significant figures, however small.
    func testStudyNumbersKeepThreeFigures() {
        XCTAssertEqual(StressResult.figures(0.0255, "MPa"), "0.0255 MPa")
        XCTAssertEqual(StressResult.figures(0.00000183, "mm"), "0.00000183 mm")
        XCTAssertEqual(StressResult.figures(123.456, "MPa"), "123 MPa")
        XCTAssertEqual(StressResult.figures(9817.2), "9817")
        XCTAssertEqual(StressResult.figures(2.5), "2.50")
        XCTAssertEqual(StressResult.figures(0), "0")
    }

    /// Gravity adds the body's own weight (down Z, the engine's up axis) to the loads, and is
    /// enough on its own: a study needs fixed faces and something pulling.
    func testAStressStudyTakesGravity() throws {
        let one = [0: "Beam"]
        var s = StressStudy()
        s.toggle(Pick(kind: .face, body: 0, index: 2, point: .zero))
        XCTAssertNil(s.json(bodies: one), "nothing loads it yet")
        s.gravity = true
        var loads = try XCTUnwrap(s.json(bodies: one)?["loads"] as? [[String: Any]])
        XCTAssertEqual(loads.count, 1)
        XCTAssertEqual(loads[0]["gravity"] as? [Double], [0, 0, -9.81])
        s.picking = .load
        s.toggle(Pick(kind: .face, body: 0, index: 5, point: .zero))
        loads = try XCTUnwrap(s.json(bodies: one)?["loads"] as? [[String: Any]])
        XCTAssertEqual(loads.count, 2)
        XCTAssertEqual(loads[0]["faces"] as? [Int], [5])
        XCTAssertEqual(loads[1]["gravity"] as? [Double], [0, 0, -9.81])
    }

    /// The batch ported on the spec sends what trigon-core's test proves the engine runs.
    func testTheSolidBatchSendsWhatTheEngineTakes() throws {
        func send(_ c: ModelCommand, _ fill: (inout CommandDialog) -> Void) throws -> (String, [String: Any]) {
            var d = CommandDialog(c)
            fill(&d)
            return try XCTUnwrap(d.engineCommand(bodies: bodies, profilePoints: []), c.rawValue)
        }
        var (name, p) = try send(.draft) { $0.toggle(face(1)) }
        XCTAssertEqual(name, "solid.draft"); XCTAssertEqual(p["angle"] as? String, "3.0 deg"); XCTAssertEqual(p["neutral"] as? String, "XY")
        (name, p) = try send(.offsetFace) { $0.toggle(face(2)) }
        XCTAssertEqual(name, "solid.offset_face"); XCTAssertEqual(p["distance"] as? Double, 1)
        (name, p) = try send(.splitBody) { $0.toggle(face(3)); $0.choices["across"] = "Z" }
        XCTAssertEqual(name, "solid.split_body")
        let plane = try XCTUnwrap(p["plane"] as? [String: Any])
        XCTAssertEqual(plane["origin"] as? [Double], [0, 0, 3], "through the tapped point")
        XCTAssertEqual(plane["normal"] as? [Double], [0, 0, 1])
        (name, p) = try send(.thread) { $0.toggle(face(4)) }
        XCTAssertEqual(name, "solid.thread"); XCTAssertEqual(p["modeled"] as? Bool, false)
        (name, p) = try send(.scale) { $0.toggle(face(5)) }
        XCTAssertEqual(name, "solid.scale"); XCTAssertEqual(p["bodies"] as? [String], ["Body1"])
        (name, p) = try send(.torus) { _ in }
        XCTAssertEqual(name, "solid.torus"); XCTAssertEqual(p["major"] as? Double, 20)
        (name, p) = try send(.planeAngle) { _ in }
        XCTAssertEqual(name, "construct.plane.at_angle"); XCTAssertEqual(p["angle"] as? String, "30.0 deg")
        (name, p) = try send(.midplane) { $0.toggle(face(6)); $0.toggle(face(7)) }
        XCTAssertEqual(name, "construct.plane.midplane")
        XCTAssertEqual((p["b"] as? [String: Any])?["face"] as? [Double], [0, 0, 7], "the second face goes into the second field")
        // The construction the engine's `construction_from_taps` runs, from the same taps.
        (name, p) = try send(.planeTwoEdges) { $0.toggle(edge(1)); $0.toggle(edge(2)) }
        XCTAssertEqual(name, "construct.plane.two_edges")
        XCTAssertEqual((p["b"] as? [String: Any])?["edge"] as? [Double], [2, 0, 0])
        (name, p) = try send(.planeTangent) { $0.toggle(face(3)) }
        XCTAssertEqual(name, "construct.plane.tangent"); XCTAssertEqual(p["at"] as? [Double], [0, 0, 3])
        (name, p) = try send(.axisCylinder) { $0.toggle(face(4)) }
        XCTAssertEqual(name, "construct.axis.through_cylinder")
        (name, p) = try send(.axisEdge) { $0.toggle(edge(5)) }
        XCTAssertEqual(name, "construct.axis.edge"); XCTAssertEqual((p["edge"] as? [String: Any])?["edge"] as? [Double], [5, 0, 0])
        (name, p) = try send(.axisTwoPlanes) { $0.toggle(face(6)); $0.toggle(face(7)) }
        XCTAssertEqual(name, "construct.axis.two_planes")
        (name, p) = try send(.pointCenter) { $0.toggle(edge(8)) }
        XCTAssertEqual(name, "construct.point.center"); XCTAssertEqual((p["of"] as? [String: Any])?["edge"] as? [Double], [8, 0, 0])
        (name, p) = try send(.pointTwoEdges) { $0.toggle(edge(1)); $0.toggle(edge(9)) }
        XCTAssertEqual(name, "construct.point.two_edges"); XCTAssertEqual((p["b"] as? [String: Any])?["edge"] as? [Double], [9, 0, 0])
    }

    /// Cam takes the cam's outline as points on its edges (one body's), a revolute cam joint
    /// and a follower joint, and the follower's kind; only a roller sends its radius. What it
    /// sends, trigon-core's `the_apps_cam_runs` runs.
    func testCamSendsItsOutlineAndJoints() throws {
        let names = [0: "Disc", 1: "Tappet"], occ = [0: "Disc:1", 1: "Tappet:1"]
        var d = CommandDialog(.cam)
        XCTAssertEqual(ModelCommand.cam.spec.jointMenus, ["a", "b"])
        for key in ModelCommand.cam.spec.jointMenus { d.dynamicOptions[key] = ["Cam", "Follower"] }
        d.choices["b"] = "Follower"
        XCTAssertNil(d.engineCommand(bodies: names, profilePoints: [], occurrences: occ), "no outline yet")
        d.toggle(Pick(kind: .edge, body: 0, index: 2, point: SIMD3(10, 30, 5)))
        d.toggle(Pick(kind: .edge, body: 1, index: 4, point: SIMD3(40, 0, 5)))
        var (name, p) = try XCTUnwrap(d.engineCommand(bodies: names, profilePoints: [], occurrences: occ))
        XCTAssertEqual(name, "joint.cam")
        XCTAssertEqual(p["a"] as? String, "Cam"); XCTAssertEqual(p["b"] as? String, "Follower")
        let profile = try XCTUnwrap(p["profile"] as? [String: Any])
        XCTAssertEqual(profile["edges"] as? [[Double]], [[10, 30, 5]], "the first body's edges only")
        XCTAssertEqual(profile["occurrence"] as? String, "Disc:1")
        XCTAssertEqual(p["follower"] as? String, "knife"); XCTAssertNil(p["radius"]); XCTAssertNil(p["flip"])
        d.choices["follower"] = "roller"; d.values["Roller radius"] = 6; d.choices["side"] = "other"
        (name, p) = try XCTUnwrap(d.engineCommand(bodies: names, profilePoints: [], occurrences: occ))
        XCTAssertEqual(p["radius"] as? Double, 6); XCTAssertEqual(p["flip"] as? Bool, true)
        d.choices["b"] = "Cam"
        XCTAssertNil(d.engineCommand(bodies: names, profilePoints: [], occurrences: occ), "the cam cannot follow itself")
    }

    /// Contact Set takes two or more parts, each once, by occurrence. What it sends,
    /// trigon-core's `the_apps_contact_set_runs` runs.
    func testContactSetSendsItsParts() throws {
        let names = [0: "Arm", 1: "Stop", 2: "Loose"], occ = [0: "Arm:1", 1: "Stop:1"]
        var d = CommandDialog(.contactSet)
        let tap = { (body: Int) in Pick(kind: .face, body: body, index: 0, point: .zero) }
        d.toggle(tap(0))
        XCTAssertNil(d.engineCommand(bodies: names, profilePoints: [], occurrences: occ), "a set of one")
        d.toggle(tap(2))
        XCTAssertNil(d.engineCommand(bodies: names, profilePoints: [], occurrences: occ), "a body with no component is no part")
        d.toggle(tap(1))
        let (name, p) = try XCTUnwrap(d.engineCommand(bodies: names, profilePoints: [], occurrences: occ))
        XCTAssertEqual(name, "contact.create")
        XCTAssertEqual(p["occurrences"] as? [String], ["Arm:1", "Stop:1"])
        XCTAssertTrue(ModelCommand.assembleTools.contains(.contactSet))
    }

    /// A field that takes bodies holds whole bodies, whichever face or edge was tapped, so the
    /// body lights whole (Combine's target and tools); a body in the target is not a tool too.
    func testBodyFieldsHoldWholeBodies() throws {
        let names = [0: "A", 1: "B", 2: "C"]
        var d = CommandDialog(.combine)
        d.toggle(face(1))
        XCTAssertEqual(d.picks.map(\.kind), [.body], "the target is the body")
        XCTAssertEqual(d.picks.first?.index, Pick.wholeBody)
        XCTAssertEqual(d.active, "tools")
        d.toggle(Pick(kind: .edge, body: 1, index: 3, point: .zero))
        d.toggle(Pick(kind: .face, body: 2, index: 0, point: .zero))
        d.toggle(Pick(kind: .face, body: 0, index: 5, point: .zero))
        let (name, p) = try XCTUnwrap(d.engineCommand(bodies: names, profilePoints: []))
        XCTAssertEqual(name, "solid.combine"); XCTAssertEqual(p["target"] as? String, "A")
        XCTAssertEqual(p["tools"] as? [String], ["B", "C"], "the target is no tool")
    }

    /// Rib and Web take curves of one sketch and send them with the sketch, down into the part
    /// by default; a depth of 0 means up to the part, and Both sides makes the wall symmetric.
    /// Coil sends its size, turns, pitch and section. What they send, trigon-core's
    /// `the_apps_rib_web_and_coil_run` runs.
    func testRibWebAndCoilSendWhatTheEngineTakes() throws {
        func curve(_ id: String, _ sketch: String = "Sketch1") -> Pick {
            Pick(kind: .curve, body: 0, index: 0, point: .zero, sketch: sketch, curve: id)
        }
        var rib = CommandDialog(.rib)
        XCTAssertNil(rib.engineCommand(bodies: bodies, profilePoints: []), "no curves yet")
        rib.toggle(curve("l1"))
        rib.toggle(curve("l2", "Sketch2"))
        rib.toggle(curve("l3"))
        var (name, p) = try XCTUnwrap(rib.engineCommand(bodies: bodies, profilePoints: []))
        XCTAssertEqual(name, "solid.rib")
        XCTAssertEqual(p["sketch"] as? String, "Sketch1")
        XCTAssertEqual(p["curves"] as? [String], ["l1", "l3"], "curves of the first sketch only")
        XCTAssertEqual(p["thickness"] as? Double, 2)
        XCTAssertEqual(p["direction"] as? String, "normal")
        XCTAssertNil(p["depth"], "0 is up to the part")
        XCTAssertNil(p["symmetric"]); XCTAssertNil(p["flip"])
        var web = CommandDialog(.web)
        web.toggle(curve("l1"))
        web.values["Depth"] = 5
        web.choices["side"] = "both"
        (name, p) = try XCTUnwrap(web.engineCommand(bodies: bodies, profilePoints: []))
        XCTAssertEqual(name, "solid.web")
        XCTAssertEqual(p["depth"] as? Double, 5)
        XCTAssertEqual(p["symmetric"] as? Bool, true)
        web.choices["side"] = "other"
        XCTAssertEqual(try XCTUnwrap(web.engineCommand(bodies: bodies, profilePoints: [])).1["flip"] as? Bool, true)
        var coil = CommandDialog(.coil)
        coil.choices["section"] = "square"
        (name, p) = try XCTUnwrap(coil.engineCommand(bodies: bodies, profilePoints: []))
        XCTAssertEqual(name, "solid.coil")
        XCTAssertEqual(p["diameter"] as? Double, 40)
        XCTAssertEqual(p["revolutions"] as? Double, 2)
        XCTAssertEqual(p["pitch"] as? Double, 8)
        XCTAssertEqual(p["section_size"] as? Double, 4)
        XCTAssertEqual(p["section"] as? String, "square")
        XCTAssertEqual(p["operation"] as? String, "new")
        coil.values["Section size"] = 50
        XCTAssertNil(coil.engineCommand(bodies: bodies, profilePoints: []), "a section reaching the axis")
    }

    /// Measure keeps two picks at most (a third replaces the first), sends them as the engine's
    /// selections, and reads its answer as rows: a distance and angle between two, areas of each.
    func testMeasureSendsSelectionsAndReadsRows() throws {
        var m = Measurement()
        XCTAssertTrue(m.params(bodies: bodies).isEmpty, "nothing picked measures the design")
        m.toggle(face(1)); m.toggle(face(2)); m.toggle(edge(3))
        XCTAssertEqual(m.picks.map(\.index), [2, 3])
        let items = try XCTUnwrap(m.params(bodies: bodies)["items"] as? [[String: Any]])
        XCTAssertEqual(items.first?["type"] as? String, "face")
        XCTAssertEqual(items.last?["type"] as? String, "edge")
        XCTAssertEqual(items.first?["index"] as? Int, 2)
        let rows = Measurement.rows(["distance_mm": 20.0, "angle_deg": 0.0,
                                     "items": [["area_mm2": 1200.0], ["area_mm2": 1200.0]]])
        XCTAssertEqual(rows.first?.0, "Distance")
        XCTAssertEqual(rows.first?.1, "20.000 mm")
        XCTAssertTrue(rows.contains { $0.0 == "Area 2" })
        let design = Measurement.rows(["bodies": [["name": "Body1", "volume_mm3": 24000.0, "mass_g": 31.0]]])
        XCTAssertEqual(design.first?.1, "24000.0 mm³")
    }

    /// The design's centre of mass: each body's centre weighted by its mass (a 30 g body at
    /// x = 0 and a 10 g one at x = 40 balance at x = 10), listed and marked by a cross.
    func testTheCentreOfMassWeighsTheBodies() throws {
        let answer: [String: Any] = ["bodies": [["name": "A", "mass_g": 30.0, "center_of_mass": [0.0, 0.0, 5.0]],
                                                ["name": "B", "mass_g": 10.0, "center_of_mass": [40.0, 8.0, 5.0]]]]
        let c = try XCTUnwrap(Measurement.centreOfMass(answer))
        XCTAssertEqual(c.x, 10, accuracy: 1e-9); XCTAssertEqual(c.y, 2, accuracy: 1e-9); XCTAssertEqual(c.z, 5, accuracy: 1e-9)
        XCTAssertEqual(Measurement.rows(answer).last?.0, "Centre of mass")
        XCTAssertEqual(Measurement.rows(answer).last?.1, "10.000, 2.000, 5.000 mm")
        XCTAssertNil(Measurement.centreOfMass(["items": [["area_mm2": 1.0]]]), "a pick has no centre of mass")
        let centred = Measurement.rows(["bodies": [["mass_g": 1.0, "center_of_mass": [-1e-9, 0.0, 3.0]]]])
        XCTAssertEqual(centred.last?.1, "0.000, 0.000, 3.000 mm", "no minus zero")
        let cross = Measurement.cross(at: c, size: 3)
        XCTAssertEqual(cross.count, 3)
        XCTAssertTrue(cross.allSatisfy { $0.count == 2 && simd_distance($0[0], $0[1]) == 6 && simd_distance(($0[0] + $0[1]) / 2, c) < 1e-12 })
    }

    /// A section across Y at 25% of a design spanning y = 0…40 cuts at y = 10, keeping the low
    /// side (beyond the plane is cut away); flipped, it keeps the high side.
    func testASectionPlaneCutsWhereItSays() {
        var s = SectionCut(axis: "Y", at: 0.25, flip: false)
        let lo = SIMD3<Double>(0, 0, 0), hi = SIMD3<Double>(10, 40, 5)
        XCTAssertEqual(s.plane(lo: lo, hi: hi), SIMD4<Float>(0, 1, 0, 10))
        s.flip = true
        XCTAssertEqual(s.plane(lo: lo, hi: hi), SIMD4<Float>(0, -1, 0, -10))
        s.at = 7
        XCTAssertEqual(s.plane(lo: lo, hi: hi).w, -40, "held within the design")
    }

    func curve(_ sketch: String, _ id: String) -> Pick { Pick(kind: .curve, body: -1, index: -1, point: .zero, sketch: sketch, curve: id) }

    /// Loft takes sketches, a tap on any of a sketch's curves picking it, in the order tapped;
    /// Sweep a profile sketch, then its path as curves of one sketch. They send what
    /// trigon-core's tests run.
    func testLoftAndSweepSendSketchesAndCurves() throws {
        var loft = CommandDialog(.loft)
        XCTAssertFalse(loft.takes(face(1)))
        loft.toggle(curve("Bottom", "c1"))
        loft.toggle(curve("Top", "c9"))
        XCTAssertNil(CommandDialog(.loft).engineCommand(bodies: bodies, profilePoints: []), "a loft needs two sections")
        var (name, p) = try XCTUnwrap(loft.engineCommand(bodies: bodies, profilePoints: []))
        XCTAssertEqual(name, "solid.loft")
        XCTAssertEqual((p["sections"] as? [[String: String]])?.map { $0["sketch"] ?? "" }, ["Bottom", "Top"])
        XCTAssertEqual(p["operation"] as? String, "new")
        loft.toggle(curve("Bottom", "c2"))
        XCTAssertEqual(loft.picks.compactMap(\.sketch), ["Top"], "another curve of a picked sketch takes it out")
        // A guide rail, or a centre line (which wins: the engine takes one or the other).
        var guided = CommandDialog(.loft)
        guided.toggle(curve("Bottom", "c1"))
        guided.toggle(curve("Top", "c9"))
        guided.active = "rails"
        guided.toggle(curve("Guide", "g1"))
        let loftRailed = try XCTUnwrap(guided.engineCommand(bodies: bodies, profilePoints: [])).1
        XCTAssertEqual((loftRailed["rails"] as? [[String: Any]])?.first?["curves"] as? [String], ["g1"])
        guided.active = "centerline"
        guided.toggle(curve("Spine", "s1"))
        let centred = try XCTUnwrap(guided.engineCommand(bodies: bodies, profilePoints: [])).1
        XCTAssertEqual((centred["centerline"] as? [String: Any])?["sketch"] as? String, "Spine")
        XCTAssertNil(centred["rails"], "not with rails")

        var sweep = CommandDialog(.sweep)
        sweep.toggle(curve("Profile", "p1"))
        XCTAssertEqual(sweep.active, "path", "the profile is one pick")
        sweep.toggle(curve("Path", "a"))
        sweep.toggle(curve("Path", "b"))
        XCTAssertFalse(sweep.takes(curve("Other", "z")), "a path is one sketch's curves")
        (name, p) = try XCTUnwrap(sweep.engineCommand(bodies: bodies, profilePoints: []))
        XCTAssertEqual(name, "solid.sweep")
        XCTAssertEqual(p["sketch"] as? String, "Profile")
        XCTAssertEqual(p["path_sketch"] as? String, "Path")
        XCTAssertEqual(p["path"] as? [String], ["a", "b"])
        XCTAssertNil(p["twist"])
        sweep.values["Twist"] = 90
        XCTAssertEqual(sweep.engineCommand(bodies: bodies, profilePoints: [])?.1["twist"] as? String, "90.0 deg")
        XCTAssertNil(p["scale"], "the same size to the end unless asked")
        sweep.values["Scale"] = 2
        XCTAssertEqual(sweep.engineCommand(bodies: bodies, profilePoints: [])?.1["scale"] as? Double, 2)
        // A guide rail: its curves go with their sketch, and the rail rules the size and turn.
        sweep.active = "rail"
        sweep.toggle(curve("Rail", "r1"))
        let railed = try XCTUnwrap(sweep.engineCommand(bodies: bodies, profilePoints: [])).1
        let rails = try XCTUnwrap(railed["rails"] as? [[String: Any]])
        XCTAssertEqual(rails.first?["sketch"] as? String, "Rail")
        XCTAssertEqual(rails.first?["curves"] as? [String], ["r1"])
        XCTAssertNil(railed["twist"], "a rail rules the turn")
        XCTAssertNil(railed["scale"], "and the size")
    }

    /// A tap picks the nearest curve of the sketches shown, within reach.
    func testATapFindsAShownSketchCurve() {
        let shown = [ShownSketch(name: "A", curves: [ShownCurve(id: "a1", points: [SIMD3(0, 0, 0), SIMD3(10, 0, 0)])]),
                     ShownSketch(name: "B", curves: [ShownCurve(id: "b1", points: [SIMD3(0, 20, 0), SIMD3(10, 20, 0)]),
                                                     ShownCurve(id: "b2", points: [SIMD3(0, 30, 0), SIMD3(10, 30, 0)])])]
        let flat = { (p: SIMD3<Double>) -> SIMD2<Double>? in SIMD2(p.x, p.y) }
        let hit = ShownSketch.curve(in: shown, near: SIMD2(5, 21), radius: 3, project: flat)
        XCTAssertEqual(hit?.sketch, "B")
        XCTAssertEqual(hit?.curve, "b1")
        XCTAssertEqual(hit?.kind, .curve)
        XCTAssertNil(ShownSketch.curve(in: shown, near: SIMD2(5, 10), radius: 3, project: flat))
    }

    /// A feature's menu: suppress or unsuppress, move a step earlier or later (not past either
    /// end), delete; each as trigon-core's test runs it.
    /// The feature tree's other commands, as trigon-core's `the_feature_tree_commands_run` runs
    /// them: roll the history to just after a feature; rename one (nothing for a blank or the
    /// same name); and what deleting one takes or breaks, from `timeline.dependents`.
    func testFeatureTreeCommands() throws {
        let (roll, p) = try XCTUnwrap(FeatureAction.rollHere.command(name: "Box1", suppressed: false, index: 0, count: 2))
        XCTAssertEqual(roll, "timeline.roll_to"); XCTAssertEqual(p["feature"] as? String, "Box1")
        let (rename, q) = try XCTUnwrap(FeatureAction.rename("Box1", to: " Base Block "))
        XCTAssertEqual(rename, "timeline.rename"); XCTAssertEqual(q["name"] as? String, "Base Block")
        XCTAssertNil(FeatureAction.rename("Box1", to: "  ")); XCTAssertNil(FeatureAction.rename("Box1", to: "Box1"))
        XCTAssertEqual(FeatureAction.affected(["deleted_with_it": ["Sketch2"], "would_fail": ["Fillet1", "Shell1"]]), ["Sketch2", "Fillet1", "Shell1"])
        XCTAssertEqual(FeatureAction.affected([:]), [])
    }

    func testFeatureActionsSendTimelineCommands() throws {
        var c = try XCTUnwrap(FeatureAction.moveEarlier.command(name: "S", suppressed: false, index: 2, count: 3))
        XCTAssertEqual(c.0, "timeline.reorder"); XCTAssertEqual(c.1["feature"] as? String, "S"); XCTAssertEqual(c.1["position"] as? Int, 1)
        XCTAssertNil(FeatureAction.moveEarlier.command(name: "A", suppressed: false, index: 0, count: 3))
        c = try XCTUnwrap(FeatureAction.moveLater.command(name: "A", suppressed: false, index: 0, count: 3))
        XCTAssertEqual(c.1["position"] as? Int, 1)
        XCTAssertNil(FeatureAction.moveLater.command(name: "C", suppressed: false, index: 2, count: 3))
        c = try XCTUnwrap(FeatureAction.delete.command(name: "C", suppressed: false, index: 2, count: 3))
        XCTAssertEqual(c.0, "timeline.delete"); XCTAssertEqual(c.1["feature"] as? String, "C")
        c = try XCTUnwrap(FeatureAction.suppress.command(name: "C", suppressed: true, index: 2, count: 3))
        XCTAssertEqual(c.0, "timeline.suppress"); XCTAssertEqual(c.1["suppressed"] as? Bool, false)
        XCTAssertEqual(FeatureAction.suppress.title(suppressed: true), "Unsuppress")
    }

    /// A picked file goes in by its kind: CAD as solid bodies, meshes as mesh bodies, DXF and SVG
    /// as sketch curves; anything else is refused. Export names the file after the design.
    func testInsertAndExportByFileKind() throws {
        let step = try XCTUnwrap(Interchange.insert(URL(fileURLWithPath: "/tmp/Bracket.STEP")))
        XCTAssertEqual(step.0, "file.insert_step"); XCTAssertEqual(step.1["path"] as? String, "/tmp/Bracket.STEP")
        XCTAssertEqual(Interchange.insert(URL(fileURLWithPath: "/tmp/a.igs"))?.0, "file.insert_step")
        XCTAssertEqual(Interchange.insert(URL(fileURLWithPath: "/tmp/a.3dm"))?.0, "file.insert_step")
        XCTAssertEqual(Interchange.insert(URL(fileURLWithPath: "/tmp/a.stl"))?.0, "file.insert_mesh")
        XCTAssertEqual(Interchange.insert(URL(fileURLWithPath: "/tmp/a.glb"))?.0, "file.insert_mesh")
        XCTAssertNil(Interchange.insert(URL(fileURLWithPath: "/tmp/a.pdf")))
        // Drawings go into the sketch being edited, or a new one on XY.
        XCTAssertEqual(Interchange.insert(URL(fileURLWithPath: "/tmp/Plate.DXF"))?.0, "sketch.insert_dxf")
        let svg = try XCTUnwrap(Interchange.insert(URL(fileURLWithPath: "/tmp/logo.svg")))
        XCTAssertEqual(svg.0, "sketch.insert_svg"); XCTAssertEqual(svg.1["path"] as? String, "/tmp/logo.svg")
        XCTAssertEqual(Interchange.allExtensions.count, Interchange.designExtensions.count + Interchange.cadExtensions.count + Interchange.meshExtensions.count + 2)
        XCTAssertTrue(Interchange.cadExtensions.contains("step") && Interchange.meshExtensions.contains("3mf"))
        let out = Interchange.export("step", name: "My Part", in: URL(fileURLWithPath: "/tmp"))
        XCTAssertEqual(out.0, "file.export"); XCTAssertEqual(out.1["path"] as? String, "/tmp/My Part.step")
    }

    /// The engine leaves a body out of a mesh file when it can't make a mesh of it, and calls that done. One that is a
    /// mesh has no place in a STEP file, which is as good without it.
    func testAnExportSaysWhatItLacks() {
        let stl = URL(fileURLWithPath: "/tmp/Case.stl"), step = URL(fileURLWithPath: "/tmp/Case.step")
        XCTAssertNil(Interchange.leftOut(["path": stl.path, "bytes": 4684], of: stl))
        XCTAssertNil(Interchange.leftOut(["skipped": [String]()], of: stl))
        XCTAssertNil(Interchange.leftOut(nil, of: stl))
        let lid = Interchange.leftOut(["path": stl.path, "skipped": ["Lid"]], of: stl)
        XCTAssertEqual(lid?.message, "\u{201C}Lid\u{201D} can\u{2019}t be written as STL, as no mesh can be made of one of its faces. No file was made. Undo what last changed that shape, or export STEP.")
        XCTAssertEqual(lid?.usable, false)
        XCTAssertEqual(Interchange.leftOut(["skipped": ["Lid", "Base", "Pin"]], of: stl)?.message.hasPrefix("\u{201C}Lid\u{201D}, \u{201C}Base\u{201D}, and \u{201C}Pin\u{201D} can\u{2019}t"), true)
        XCTAssertEqual(Interchange.leftOut(["skipped": ["a", "b", "c", "d"]], of: stl)?.message.hasPrefix("4 bodies can\u{2019}t"), true)
        let scan = Interchange.leftOut(["path": step.path, "skipped": ["Scan"]], of: step)
        XCTAssertEqual(scan?.message, "\u{201C}Scan\u{201D} is a mesh, and a STEP file only holds exact shapes. All the others are in it.")
        XCTAssertEqual(scan?.usable, true)
    }

    /// Interference's answer as rows: the two bodies, the overlap's volume, its box (drawn in
    /// the viewport); none says so.
    func testClashesFromTheInterferenceAnswer() throws {
        let json: [String: Any] = ["interferences": [["a": "Body1", "b": "Body2", "volume_mm3": 70.677,
                                                      "bbox": ["min": [0.0, 0, 0], "max": [3.0, 3, 10]], "center": [1.27, 1.27, 5]]]]
        let c = try XCTUnwrap(Clash.all(json).first)
        XCTAssertEqual(c.title, "Body1 and Body2")
        XCTAssertEqual(c.detail, "70.7 mm³ overlap")
        XCTAssertEqual(c.max, SIMD3(3, 3, 10))
        XCTAssertEqual(c.edges.count, 12, "a box outline")
        XCTAssertEqual(Clash.all(["interferences": [Any]()]), [])
        var incomplete = try XCTUnwrap((json["interferences"] as? [[String: Any]])?.first)
        incomplete.removeValue(forKey: "volume_mm3")
        XCTAssertTrue(Clash.all(["interferences": [incomplete]]).isEmpty)
    }

    func testInterferenceRequiresCompleteCoverageBeforeShowingClearance() {
        let clear: [String: Any] = ["count": 0, "interferences": [Any](), "unchecked": [[String: Any]](),
                                    "truncated": false, "skipped_pairs": 0, "budget_exceeded": false, "pairs_not_checked": 0]
        XCTAssertNil(InterferenceReport(clear).warning)
        XCTAssertNotNil(InterferenceReport(nil).warning)
        XCTAssertNotNil(InterferenceReport([:]).warning)
        for (field, value) in ["count": 1, "truncated": true, "skipped_pairs": 2, "budget_exceeded": true,
                               "pairs_not_checked": 1, "unchecked": [["a": "plate", "reason": "mesh"]]] as [String: Any] {
            var partial = clear
            partial[field] = value
            XCTAssertNotNil(InterferenceReport(partial).warning, field)
            partial.removeValue(forKey: field)
            XCTAssertNotNil(InterferenceReport(partial).warning, field)
        }

        let hit: [String: Any] = ["a": "plate:1", "b": "plate:2", "volume_mm3": 60,
                                  "bbox": ["min": [22, 0, 0], "max": [24, 10, 3]]]
        var answer = clear
        answer["count"] = 1
        answer["interferences"] = [hit]
        answer["unchecked"] = [["a": "bracket", "reason": "mesh body"]]
        let report = InterferenceReport(answer)
        XCTAssertEqual(report.clashes.first?.edges.count, 12)
        XCTAssertTrue(report.warning?.contains("bracket") == true)
        answer["unchecked"] = [[String: Any]]()
        answer["count"] = 2
        answer["interferences"] = [hit, NSNull()]
        XCTAssertEqual(InterferenceReport(answer).clashes.count, 1)
        XCTAssertNotNil(InterferenceReport(answer).warning)
    }

    /// Zebra and Draft as the shader takes them: a mode, a stripe count, the pull direction and
    /// the sine of the draft angle.
    func testSurfaceAnalysisUniforms() {
        let zebra = SurfaceAnalysis(kind: .zebra, stripes: 16)
        XCTAssertEqual(zebra.mode, 1)
        XCTAssertEqual(zebra.stripeCount, 16)
        var draft = SurfaceAnalysis(kind: .draft)
        XCTAssertEqual(draft.mode, 2)
        XCTAssertEqual(draft.pull, SIMD4<Float>(0, 0, 1, Float(sin(1.0 * Double.pi / 180))))
        draft.direction = "-Y"; draft.angle = 3
        XCTAssertEqual(draft.pull.x, 0); XCTAssertEqual(draft.pull.y, -1); XCTAssertEqual(draft.pull.w, Float(sin(3.0 * Double.pi / 180)), accuracy: 1e-6)
        XCTAssertEqual(SurfaceAnalysis.directions, ["+X", "-X", "+Y", "-Y", "+Z", "-Z"])
    }

    /// The Curvature Map is the engine's (`trigon.curvature_map`), drawn on the results ramp,
    /// not a shader mode; any other analysis, or none, switches it off.
    func testTheCurvatureMapAsksTheEngine() {
        var map = SurfaceAnalysis(kind: .curvature)
        XCTAssertEqual(map.mode, 0)
        XCTAssertEqual(SurfaceAnalysis.curvatureRadius(map), 10)
        map.radius = 25
        XCTAssertEqual(SurfaceAnalysis.curvatureRadius(map), 25)
        XCTAssertNil(SurfaceAnalysis.curvatureRadius(SurfaceAnalysis(kind: .zebra)))
        XCTAssertNil(SurfaceAnalysis.curvatureRadius(nil))
    }

    /// The Surface tab's commands send what trigon-core's surface test runs.
    func testSurfaceCommandsSendWhatTheEngineRuns() throws {
        func send(_ c: ModelCommand, sketch: String? = "Floor", _ fill: (inout CommandDialog) -> Void = { _ in }) throws -> (String, [String: Any]) {
            var d = CommandDialog(c, sketch: sketch)
            fill(&d)
            return try XCTUnwrap(d.engineCommand(bodies: [0: "Walls", 1: "Floor", 2: "Roof"], profilePoints: []), c.rawValue)
        }
        var (name, p) = try send(.surfaceExtrude)
        XCTAssertEqual(name, "surface.extrude"); XCTAssertEqual(p["sketch"] as? String, "Floor"); XCTAssertEqual(p["distance"] as? Double, 10)
        XCTAssertNil(p["operation"], "a surface is its own body")
        (name, p) = try send(.surfaceRevolve) { $0.choices["axis"] = "Y" }
        XCTAssertEqual(name, "surface.revolve"); XCTAssertEqual(p["axis"] as? String, "Y"); XCTAssertEqual(p["angle"] as? String, "360.0 deg")
        (name, p) = try send(.patch)
        XCTAssertEqual(name, "surface.patch"); XCTAssertEqual(p["sketch"] as? String, "Floor")
        (name, p) = try send(.stitch) { $0.toggle(Pick(kind: .face, body: 0, index: 0, point: .zero)); $0.toggle(Pick(kind: .face, body: 1, index: 0, point: .zero)) }
        XCTAssertEqual(name, "surface.stitch"); XCTAssertEqual(p["bodies"] as? [String], ["Walls", "Floor"])
        XCTAssertNil(CommandDialog(.stitch).engineCommand(bodies: bodies, profilePoints: []), "stitching takes two or more")
        (name, p) = try send(.thicken) { $0.toggle(Pick(kind: .face, body: 2, index: 0, point: .zero)) }
        XCTAssertEqual(name, "surface.thicken"); XCTAssertEqual(p["bodies"] as? [String], ["Roof"]); XCTAssertEqual(p["thickness"] as? Double, 1)
        XCTAssertEqual(p["operation"] as? String, "new")
        (name, p) = try send(.offsetSurface) { $0.toggle(face(0)) }
        XCTAssertEqual(name, "surface.offset"); XCTAssertEqual(p["faces"] as? [[Double]], [[0, 0, 0]]); XCTAssertEqual(p["distance"] as? Double, 2)
        (name, p) = try send(.surfaceLoft) { $0.toggle(curve("Floor", "a")); $0.toggle(curve("Roof", "b")) }
        XCTAssertEqual(name, "surface.loft"); XCTAssertEqual((p["sections"] as? [[String: String]])?.map { $0["sketch"] ?? "" }, ["Floor", "Roof"])
        (name, p) = try send(.surfaceSweep) { $0.toggle(curve("Side", "s")); $0.toggle(curve("Path", "a")) }
        XCTAssertEqual(name, "surface.sweep"); XCTAssertEqual(p["path"] as? [String], ["a"])
        XCTAssertEqual(ModelCommand.surfaceTools.count, 8)
    }

    /// Trim, extend, blend and the other surface edits send what trigon-core's surface-modify
    /// test runs: the tapped point says which side to keep, edges are named by points on them.
    func testSurfaceEditsSendWhatTheEngineRuns() throws {
        let names = [0: "Floor", 1: "Roof"]
        let tap = { (kind: Pick.Kind, body: Int, p: SIMD3<Double>) in Pick(kind: kind, body: body, index: 0, point: p) }
        func send(_ c: ModelCommand, _ fill: (inout CommandDialog) -> Void) throws -> (String, [String: Any]) {
            var d = CommandDialog(c)
            fill(&d)
            return try XCTUnwrap(d.engineCommand(bodies: names, profilePoints: []), c.rawValue)
        }
        var (name, p) = try send(.surfaceTrim) { $0.toggle(tap(.face, 0, SIMD3(2, 0, 0))); $0.choices["plane"] = "YZ" }
        XCTAssertEqual(name, "surface.trim"); XCTAssertEqual(p["body"] as? String, "Floor")
        XCTAssertEqual(p["keep"] as? [Double], [2, 0, 0]); XCTAssertEqual(p["plane"] as? String, "YZ"); XCTAssertNil(p["tool"])
        (name, p) = try send(.surfaceTrim) { $0.toggle(tap(.face, 0, SIMD3(2, 0, 0))); $0.toggle(tap(.face, 1, SIMD3(0, 0, 10))) }
        XCTAssertNil(p["plane"], "a tapped face cuts instead of the plane")
        XCTAssertEqual((p["tool"] as? [String: Any])?["body"] as? String, "Roof")
        XCTAssertEqual((p["tool"] as? [String: Any])?["point"] as? [Double], [0, 0, 10])

        (name, p) = try send(.surfaceExtend) { $0.toggle(tap(.edge, 0, SIMD3(5, 0, 0))); $0.values["Distance"] = 3 }
        XCTAssertEqual(name, "surface.extend"); XCTAssertEqual(p["body"] as? String, "Floor")
        XCTAssertEqual(p["edges"] as? [[Double]], [[5, 0, 0]]); XCTAssertEqual(p["distance"] as? Double, 3)
        XCTAssertEqual(p["mode"] as? String, "natural")
        XCTAssertNil(CommandDialog(.surfaceExtend).engineCommand(bodies: names, profilePoints: []), "no edge")

        (name, p) = try send(.ruledSurface) { $0.toggle(tap(.edge, 0, SIMD3(2, 5, 0))); $0.values["Distance"] = 4 }
        XCTAssertEqual(name, "surface.ruled"); XCTAssertEqual(p["edges"] as? [[Double]], [[2, 5, 0]]); XCTAssertEqual(p["mode"] as? String, "normal")

        (name, p) = try send(.blendSurface) { $0.toggle(tap(.edge, 0, SIMD3(2, -5, 0))); $0.toggle(tap(.edge, 1, SIMD3(2, -5, 10))) }
        XCTAssertEqual(name, "surface.blend")
        XCTAssertEqual((p["from"] as? [String: Any])?["body"] as? String, "Floor")
        XCTAssertEqual((p["to"] as? [String: Any])?["edges"] as? [[Double]], [[2, -5, 10]])
        XCTAssertEqual(p["continuity"] as? [String], ["g1", "g1"])

        (name, p) = try send(.untrim) { $0.toggle(tap(.face, 0, SIMD3(1, 1, 0))) }
        XCTAssertEqual(name, "surface.untrim"); XCTAssertEqual((p["face"] as? [String: Any])?["point"] as? [Double], [1, 1, 0])
        (name, p) = try send(.reverseNormal) { $0.toggle(tap(.face, 1, .zero)) }
        XCTAssertEqual(name, "surface.reverse_normal"); XCTAssertEqual(p["body"] as? String, "Roof")
        (name, p) = try send(.unstitch) { $0.toggle(tap(.face, 0, .zero)) }
        XCTAssertEqual(name, "surface.unstitch"); XCTAssertEqual(p["body"] as? String, "Floor")

        XCTAssertEqual(ModelCommand.surfaceEdits, [.surfaceTrim, .untrim, .surfaceExtend, .blendSurface, .ruledSurface, .reverseNormal, .unstitch])
    }

    /// The Sheet Metal tab's commands send what trigon-core's sheet metal test runs.
    func testSheetMetalCommandsSendWhatTheEngineRuns() throws {
        func send(_ c: ModelCommand, _ fill: (inout CommandDialog) -> Void = { _ in }) throws -> (String, [String: Any]) {
            var d = CommandDialog(c, sketch: "Base")
            fill(&d)
            return try XCTUnwrap(d.engineCommand(bodies: [0: "Body1"], profilePoints: []), c.rawValue)
        }
        let edge = { (x: Double) in Pick(kind: .edge, body: 0, index: 3, point: SIMD3(x, 0, 2)) }
        var (name, p) = try send(.sheetRules) { $0.values["Thickness"] = 2; $0.values["Bend Radius"] = 2 }
        XCTAssertEqual(name, "sheet.manage_rules"); XCTAssertEqual(p["thickness"] as? String, "2.0 mm")
        XCTAssertEqual(p["bend_radius"] as? String, "2.0 mm"); XCTAssertEqual(p["active"] as? Bool, true)
        (name, p) = try send(.baseFlange)
        XCTAssertEqual(name, "sheet.flange"); XCTAssertEqual((p["base"] as? [String: Any])?["sketch"] as? String, "Base")
        (name, p) = try send(.edgeFlange) { $0.toggle(edge(20)) }
        XCTAssertEqual(name, "sheet.flange"); XCTAssertEqual(p["edges"] as? [[Double]], [[20, 0, 2]])
        XCTAssertEqual(p["height"] as? Double, 15); XCTAssertEqual(p["angle"] as? String, "90.0 deg")
        (name, p) = try send(.hem) { $0.toggle(edge(20)) }
        XCTAssertEqual(name, "sheet.hem"); XCTAssertEqual(p["length"] as? Double, 6)
        (name, p) = try send(.fold) { $0.toggle(curve("Bend", "l1")) }
        XCTAssertEqual(name, "sheet.fold"); XCTAssertEqual(p["sketch"] as? String, "Bend"); XCTAssertEqual(p["curve"] as? String, "l1")
        XCTAssertEqual(p["angle"] as? String, "90.0 deg")
        (name, p) = try send(.unfold) { $0.toggle(face(1)) }
        XCTAssertEqual(name, "sheet.unfold"); XCTAssertEqual(p["body"] as? String, "Body1")
        (name, p) = try send(.refold) { $0.toggle(face(1)) }
        XCTAssertEqual(name, "sheet.refold")
        (name, p) = try send(.convertSheet) { $0.toggle(face(5)) }
        XCTAssertEqual(name, "sheet.convert"); XCTAssertEqual(p["body"] as? String, "Body1"); XCTAssertEqual(p["face"] as? [Double], [0, 0, 5])
        XCTAssertEqual(ModelCommand.sheetCreate + ModelCommand.sheetModify, [.baseFlange, .edgeFlange, .pathFlange, .sheetTab, .hem, .fold, .jog, .bead, .perforate, .unfold, .refold, .convertSheet, .sheetRules])
    }

    /// Assembly: bodies become components; a joint ties a face of one occurrence to a face of
    /// another (nothing to send while a body is no component); Drive turns a joint of the design.
    func testAssemblyCommandsSendWhatTheEngineRuns() throws {
        let names = [0: "Base", 1: "Arm"], occ = [0: "Base:1", 1: "Arm:1"]
        let tap = { (body: Int, p: SIMD3<Double>) in Pick(kind: .face, body: body, index: 0, point: p) }
        var c = CommandDialog(.componentsFromBodies)
        c.toggle(tap(0, .zero)); c.toggle(tap(1, .zero))
        var (name, p) = try XCTUnwrap(c.engineCommand(bodies: names, profilePoints: []))
        XCTAssertEqual(name, "component.from_bodies"); XCTAssertEqual(p["bodies"] as? [String], ["Base", "Arm"])
        var j = CommandDialog(.joint)
        j.choices["type"] = "revolute"
        j.toggle(tap(0, SIMD3(20, 20, 10)))
        XCTAssertEqual(j.active, "b", "then the other part's face")
        j.toggle(tap(1, SIMD3(10, 2, 0)))
        XCTAssertNil(j.engineCommand(bodies: names, profilePoints: []), "the bodies are no components yet")
        (name, p) = try XCTUnwrap(j.engineCommand(bodies: names, profilePoints: [], occurrences: occ))
        XCTAssertEqual(name, "joint.create"); XCTAssertEqual(p["type"] as? String, "revolute")
        XCTAssertEqual((p["a"] as? [String: Any])?["occurrence"] as? String, "Base:1")
        XCTAssertEqual((p["b"] as? [String: Any])?["face"] as? [Double], [10, 2, 0])
        var drive = CommandDialog(.driveJoint)
        XCTAssertNil(drive.engineCommand(bodies: names, profilePoints: []), "no joint to drive")
        drive.dynamicOptions["joint"] = ["Hinge"]
        XCTAssertEqual(drive.options(for: "joint").map(\.0), ["Hinge"])
        drive.values["Value"] = 90
        (name, p) = try XCTUnwrap(drive.engineCommand(bodies: names, profilePoints: []))
        XCTAssertEqual(name, "joint.drive"); XCTAssertEqual(p["joint"] as? String, "Hinge"); XCTAssertEqual(p["value"] as? Double, 90)
    }

    /// The joint extras send what trigon-core's joint-extras test runs: their joint menus list
    /// the design's joints, two menus naming one joint send nothing (but a Screw on one
    /// cylindrical joint), and parts are named by their occurrences.
    func testJointExtrasSendWhatTheEngineRuns() throws {
        let names = [0: "Base", 1: "Arm", 2: "Pin"], occ = [0: "Base:1", 1: "Arm:1", 2: "Pin:1"]
        let tap = { (body: Int) in Pick(kind: .face, body: body, index: 0, point: .zero) }
        func dialog(_ c: ModelCommand, _ set: (inout CommandDialog) -> Void = { _ in }) -> CommandDialog {
            var d = CommandDialog(c)
            for key in c.spec.jointMenus { d.dynamicOptions[key] = ["A", "B"] }
            set(&d)
            return d
        }
        func send(_ d: CommandDialog) throws -> (String, [String: Any]) {
            try XCTUnwrap(d.engineCommand(bodies: names, profilePoints: [], occurrences: occ))
        }
        XCTAssertEqual(ModelCommand.jointLimits.spec.jointMenus, ["joint"])
        XCTAssertEqual(ModelCommand.gear.spec.jointMenus, ["a", "b"])

        var (name, p) = try send(dialog(.jointLimits) { $0.values["Min"] = -30; $0.values["Max"] = 30 })
        XCTAssertEqual(name, "joint.limits"); XCTAssertEqual(p["joint"] as? String, "A")
        XCTAssertEqual(p["min"] as? Double, -30); XCTAssertEqual(p["max"] as? Double, 30)
        (name, p) = try send(dialog(.jointLimits) { $0.values["Min"] = 0; $0.values["Max"] = 0 })
        XCTAssertNil(p["min"], "both zero clears the limits"); XCTAssertNil(p["max"])

        XCTAssertNil(dialog(.gear).engineCommand(bodies: names, profilePoints: [], occurrences: occ), "a gear needs two joints")
        (name, p) = try send(dialog(.gear) { $0.choices["b"] = "B"; $0.values["Teeth A"] = 10; $0.values["Teeth B"] = 20 })
        XCTAssertEqual(name, "joint.gear"); XCTAssertEqual(p["a"] as? String, "A"); XCTAssertEqual(p["b"] as? String, "B")
        XCTAssertEqual(p["ra"] as? Double, 10); XCTAssertEqual(p["rb"] as? Double, 20)
        (name, p) = try send(dialog(.gear) { $0.choices["b"] = "B"; $0.choices["mesh"] = "internal" })
        XCTAssertEqual(p["internal"] as? Bool, true)

        (name, p) = try send(dialog(.motionLink) { $0.choices["b"] = "B"; $0.values["Ratio"] = 2 })
        XCTAssertEqual(name, "joint.motion_link"); XCTAssertEqual(p["ratio"] as? Double, 2); XCTAssertEqual(p["offset"] as? Double, 0)

        (name, p) = try send(dialog(.rackPinion) { $0.choices["b"] = "B"; $0.values["Radius"] = 12 })
        XCTAssertEqual(name, "joint.rack_pinion"); XCTAssertEqual(p["radius"] as? Double, 12)

        (name, p) = try send(dialog(.screw) { $0.values["Pitch"] = 1.5 })
        XCTAssertEqual(name, "joint.screw"); XCTAssertEqual(p["joint"] as? String, "A", "one cylindrical joint")
        XCTAssertNil(p["a"]); XCTAssertEqual(p["pitch"] as? Double, 1.5)
        (name, p) = try send(dialog(.screw) { $0.choices["b"] = "B" })
        XCTAssertEqual(p["a"] as? String, "A"); XCTAssertEqual(p["b"] as? String, "B")

        var rigid = dialog(.rigidGroup)
        rigid.toggle(tap(1))
        XCTAssertNil(rigid.engineCommand(bodies: names, profilePoints: [], occurrences: occ), "a group of one")
        rigid.toggle(tap(2))
        (name, p) = try send(rigid)
        XCTAssertEqual(name, "joint.rigid_group"); XCTAssertEqual(p["occurrences"] as? [String], ["Arm:1", "Pin:1"])

        var built = dialog(.asBuiltJoint) { $0.choices["type"] = "revolute" }
        built.toggle(tap(0))
        XCTAssertEqual(built.active, "b")
        built.toggle(tap(1))
        XCTAssertNil(built.engineCommand(bodies: names, profilePoints: []), "no components yet")
        (name, p) = try send(built)
        XCTAssertEqual(name, "joint.as_built"); XCTAssertEqual(p["type"] as? String, "revolute")
        XCTAssertEqual(p["a"] as? String, "Base:1"); XCTAssertEqual(p["b"] as? String, "Arm:1")

        (name, p) = try send(dialog(.explode) { $0.values["Scale"] = 1.5 })
        XCTAssertEqual(name, "trigon.explode"); XCTAssertEqual(p["scale"] as? Double, 1.5)
        (name, p) = try send(dialog(.explode) { $0.choices["show"] = "assembled" })
        XCTAssertEqual(name, "explode.show"); XCTAssertEqual(p["view"] as? String, "none")

        XCTAssertEqual(ModelCommand.assembleTools, [.componentsFromBodies, .joint, .asBuiltJoint, .driveJoint, .jointLimits, .rigidGroup,
                                                    .gear, .rackPinion, .screw, .cam, .motionLink, .contactSet, .explode])
    }

    /// The Plastic tab's commands send what trigon-core's plastic test runs.
    func testPlasticCommandsSendWhatTheEngineRuns() throws {
        func send(_ c: ModelCommand, _ fill: (inout CommandDialog) -> Void = { _ in }) throws -> (String, [String: Any]) {
            var d = CommandDialog(c)
            fill(&d)
            return try XCTUnwrap(d.engineCommand(bodies: bodies, profilePoints: []), c.rawValue)
        }
        var (name, p) = try send(.plasticRule)
        XCTAssertEqual(name, "plastic.manage_rules"); XCTAssertEqual(p["thickness"] as? String, "2.0 mm")
        XCTAssertEqual(p["draft"] as? String, "1.0 deg"); XCTAssertEqual(p["active"] as? Bool, true)
        (name, p) = try send(.boss) { $0.toggle(face(2)) }
        XCTAssertEqual(name, "plastic.boss"); XCTAssertEqual(p["position"] as? [Double], [0, 0, 2])
        XCTAssertEqual(p["diameter"] as? Double, 8); XCTAssertEqual(p["hole_diameter"] as? Double, 3)
        (name, p) = try send(.lip) { $0.toggle(face(20)); $0.choices["type"] = "groove" }
        XCTAssertEqual(name, "plastic.lip"); XCTAssertEqual(p["face"] as? [Double], [0, 0, 20]); XCTAssertEqual(p["type"] as? String, "groove")
        (name, p) = try send(.rest) { $0.toggle(face(0)) }
        XCTAssertEqual(name, "plastic.rest"); XCTAssertEqual(p["width"] as? Double, 10)
        (name, p) = try send(.snapFit) { $0.toggle(face(10)) }
        XCTAssertEqual(name, "plastic.snap_fit"); XCTAssertEqual(p["hook"] as? [Double], [0, 0, 1])
        XCTAssertEqual(p["catch_depth"] as? Double, 1)
        XCTAssertNil(CommandDialog(.boss).engineCommand(bodies: bodies, profilePoints: []), "a boss needs a face")
        XCTAssertEqual(ModelCommand.plasticTools, [.boss, .snapFit, .lip, .rest, .plasticRule])
    }

    /// Convert Mesh: the tapped mesh body, rebuilt as faces by Trigon's command (which makes its
    /// component active for it).
    func testConvertMeshSendsTrigonsCommand() throws {
        XCTAssertNil(CommandDialog(.convertMesh).engineCommand(bodies: bodies, profilePoints: []))
        var d = CommandDialog(.convertMesh)
        d.toggle(face(0))
        let (name, p) = try XCTUnwrap(d.engineCommand(bodies: bodies, profilePoints: []))
        XCTAssertEqual(name, "trigon.convert_mesh"); XCTAssertEqual(p["body"] as? String, "Body1")
        XCTAssertEqual(p["tolerance"] as? String, "0.05 mm")
    }

    /// The Browser's components: every occurrence in `component.list`, nested ones too, each
    /// once, with whether it is grounded; Ground toggles it.
    func testOccurrencesFromTheComponentList() throws {
        let json: [String: Any] = ["components": [
            ["id": 0, "name": "Design", "children": [["id": 4, "name": "Base:1", "grounded": true], ["id": 6, "name": "Arm:1", "grounded": false]]],
            ["id": 3, "name": "Base", "children": [["id": 9, "name": "Screw:1", "grounded": false]], "occurrences": [["id": 4, "name": "Base:1"]]],
            ["id": 5, "name": "Arm", "children": [Any]()],
        ]]
        let all = Occurrence.all(json)
        XCTAssertEqual(all.map(\.name), ["Base:1", "Arm:1", "Screw:1"])
        XCTAssertEqual(all.map(\.grounded), [true, false, false])
        let (name, p) = all[1].groundCommand
        XCTAssertEqual(name, "occurrence.ground"); XCTAssertEqual(p["occurrence"] as? String, "Arm:1"); XCTAssertEqual(p["grounded"] as? Bool, true)
        XCTAssertEqual(all[0].groundCommand.1["grounded"] as? Bool, false)
    }

    func testGroundingLinkedCopiesAddressesOnlyTheChosenPlacement() {
        let fixed = Occurrence(id: 5, name: "Plate", grounded: true, component: 7)
        let free = Occurrence(id: 8, name: "Plate", grounded: false, component: 7)
        for copy in [fixed, free] {
            let (command, params) = copy.placementGroundCommand
            XCTAssertEqual(command, "occurrence.ground")
            XCTAssertEqual(params["occurrence"] as? Int, copy.id)
            XCTAssertEqual(params["grounded"] as? Bool, !copy.grounded)
        }
    }

    /// Delete in the Browser: a component by the component its placement names (trigon-core
    /// takes its bodies with it, as one undo step), bodies by name.
    func testBrowserDeleteSendsWhatTheEngineRuns() throws {
        let json: [String: Any] = ["components": [
            ["id": 0, "name": "Design", "children": [["id": 6, "name": "Arm:1", "component": 5, "grounded": false]]],
        ]]
        let arm = try XCTUnwrap(Occurrence.all(json).first)
        XCTAssertEqual(arm.component, 5)
        let (name, p) = try XCTUnwrap(arm.deleteCommand)
        XCTAssertEqual(name, "trigon.delete_component"); XCTAssertEqual(p["component"] as? Int, 5)
        XCTAssertNil(Occurrence(id: 1, name: "Old:1", grounded: false).deleteCommand, "no component, nothing to delete")
        let (remove, q) = Occurrence.deleteBodies(["Body1", "Body3"])
        XCTAssertEqual(remove, "solid.remove"); XCTAssertEqual(q["bodies"] as? [String], ["Body1", "Body3"])
    }
}

extension CommandTests {
    func testLinkedPlacementStepsStayExactAndRespectDesignUnits() throws {
        for unit in LengthUnit.allCases {
            var offset = AssemblyPlacement(offsets: ["0", "2", "-3"], untilContact: true, clearance: "0.5")
            let copy = Occurrence(id: 12, name: "Arm:2", grounded: false, component: 7)
            let steps = AssemblyPlacement.steps(unit)
            XCTAssertEqual(steps.count, 3)
            for _ in 0..<10 { offset.offsets[0] = try XCTUnwrap(offset.stepped(0, by: -steps[0])) }
            let expected = unit == .inch ? -2.54 : -1.0
            for action in [PlacementEdit.Action.move, .duplicate] {
                let edit = PlacementEdit(source: copy, action: action)
                let (_, args) = try XCTUnwrap(edit.command(offset, units: unit))
                let delta = try XCTUnwrap(args["translate"] as? [Double])
                XCTAssertEqual(delta[0], expected, accuracy: 1e-10)
                XCTAssertEqual(delta[1], unit.millimetres(2))
                XCTAssertEqual(delta[2], unit.millimetres(-3))
                XCTAssertEqual(args["occurrence"] as? Int, 12)
                XCTAssertEqual(args["until_contact"] != nil, action == .move)
            }
            XCTAssertEqual(offset.stepped(0, by: steps[1]), "0")
        }
    }

    func testPlacementStepsLeaveInvalidInputForCorrection() {
        for bad in ["", "-", "NaN", "inf", "2x", "1e308"] {
            let offset = AssemblyPlacement(offsets: [bad, "0", "0"])
            XCTAssertNil(offset.stepped(0, by: 1))
            XCTAssertEqual(offset.stepped(1, by: -1), "-1")
        }
    }

    func testPlacementTurnsUseParentAxesAndKeepThePivotInMillimetres() throws {
        let copy = Occurrence(id: 12, name: "Arm:2", grounded: false, component: 7, origin: SIMD3(50, 7, -3))
        let edit = PlacementEdit(source: copy, action: .move)
        for axis in 0..<3 {
            var offset = AssemblyPlacement(turnAxis: axis, turnDegrees: -90)
            let (command, args) = try XCTUnwrap(edit.command(offset, units: .inch))
            XCTAssertEqual(command, "occurrence.move")
            XCTAssertEqual(args["occurrence"] as? Int, 12)
            XCTAssertEqual(args["axis"] as? [Double], (0..<3).map { $0 == axis ? 1.0 : 0.0 })
            XCTAssertEqual(args["origin"] as? [Double], [50, 7, -3])
            XCTAssertEqual(args["angle"] as? Double, -Double.pi / 2)
            offset.turnDegrees = 180
            offset.offsets[0] = "2"
            let combined = try XCTUnwrap(edit.command(offset, units: .inch))
            XCTAssertEqual(combined.1["translate"] as? [Double], [50.8, 0, 0])
            XCTAssertEqual(combined.1["angle"] as? Double, Double.pi)
            offset.untilContact = true
            XCTAssertNil(edit.command(offset, units: .inch))
        }
    }

    func testPivotUsesOnlySiblingOriginsInOffsetMode() throws {
        let arm = Occurrence(id: 1, name: "Arm", grounded: false, component: 7, origin: SIMD3(10, 20, 30), parent: 0)
        let pin = Occurrence(id: 2, name: "Pin", grounded: true, component: 8, origin: SIMD3(40, 60, 80), parent: 0)
        let edit = PlacementEdit(source: arm, action: .move)
        var draft = AssemblyPlacement(offsets: ["1", "0", "0"], turnDegrees: 90, pivotReference: pin)
        let (_, args) = try XCTUnwrap(edit.command(draft, units: .inch))
        XCTAssertEqual(args["origin"] as? [Double], [40, 60, 80])
        XCTAssertEqual(args["translate"] as? [Double], [25.4, 0, 0])
        draft.setAbsolute(true, for: arm, units: .inch)
        let (_, absolute) = try XCTUnwrap(edit.command(draft, units: .inch))
        XCTAssertEqual(absolute["origin"] as? [Double], [10, 20, 30])
        draft.setAbsolute(false, for: arm, units: .inch)
        draft.pivotReference?.parent = 9
        XCTAssertNil(edit.command(draft, units: .inch))
        draft.pivotReference = arm
        XCTAssertNil(edit.command(draft, units: .inch))
    }

    func testCustomPlacementAngleCombinesWithPositionWithoutChangingContactRules() throws {
        let copy = Occurrence(id: 12, name: "Arm:2", grounded: false, component: 7, origin: SIMD3(25.4, 7, -3))
        let edit = PlacementEdit(source: copy, action: .move)
        var draft = AssemblyPlacement(turnAxis: 1, turnDegrees: nil, customDegrees: " −22.5 ")
        draft.setAbsolute(true, for: copy, units: .inch)
        draft.offsets[0] = "2"
        let (_, args) = try XCTUnwrap(edit.command(draft, units: .inch))
        XCTAssertEqual(args["angle"] as? Double, -Double.pi / 8)
        XCTAssertEqual(args["axis"] as? [Double], [0, 1, 0])
        XCTAssertEqual(args["origin"] as? [Double], [25.4, 7, -3])
        XCTAssertEqual(args["translate"] as? [Double], [25.4, 0, 0])
        draft.untilContact = true
        XCTAssertNil(edit.command(draft, units: .inch))
        draft.customDegrees = "0"
        XCTAssertNotNil(edit.command(draft, units: .inch))
        draft.untilContact = false
        for invalid in ["", "-", "NaN", "inf", "360", "-360", "22 deg"] {
            draft.customDegrees = invalid
            XCTAssertNil(edit.command(draft, units: .inch))
        }
    }

    func testTurnRequiresAFreePlacementWithAKnownOrigin() throws {
        let turn = AssemblyPlacement(turnDegrees: 90)
        let child: [String: Any] = ["id": 8, "name": "Pin", "component": 4, "transform": [[1.0]]]
        let copy = try XCTUnwrap(Occurrence.all(["components": [["children": [child]]]]).first)
        XCTAssertNil(PlacementEdit(source: copy, action: .move).command(turn, units: .mm))
        let fixed = Occurrence(id: 9, name: "Pin", grounded: true, component: 4, origin: .zero)
        XCTAssertNil(PlacementEdit(source: fixed, action: .move).command(turn, units: .mm))
    }

    func testOrientationMatchUsesRelativeRotationAndRejectsInvalidTargets() throws {
        let start = simd_double3x3(simd_quatd(angle: .pi / 3, axis: SIMD3(1, 0, 0)))
        let pin = Occurrence(id: 1, name: "Pin", grounded: false, component: 7, origin: SIMD3(10, 20, 30),
                             parent: 0, placementAxes: start)
        let edit = PlacementEdit(source: pin, action: .move)
        var other = Occurrence(id: 2, name: "Arm", grounded: true, component: 8, origin: .zero,
                               parent: 0, placementAxes: start)
        XCTAssertNil(edit.turnToMatch(other))
        other.placementAxes = simd_double3x3(diagonal: SIMD3(-1, 1, 1))
        XCTAssertNil(edit.turnToMatch(other))
        let target = simd_double3x3(simd_quatd(angle: .pi, axis: SIMD3(0, 1, 0))) * start
        other.placementAxes = target
        var draft = AssemblyPlacement(offsets: ["1", "0", "0"], turnDegrees: 90, pivotReference: other,
                                      orientationReference: other)
        let (_, args) = try XCTUnwrap(edit.command(draft, units: .cm))
        let axis = try XCTUnwrap(args["axis"] as? [Double])
        let rotation = simd_quatd(angle: try XCTUnwrap(args["angle"] as? Double), axis: SIMD3(axis))
        for i in 0..<3 { XCTAssertLessThan(simd_distance(rotation.act(start[i]), target[i]), 1e-9) }
        XCTAssertEqual(args["origin"] as? [Double], [10, 20, 30])
        XCTAssertEqual(args["translate"] as? [Double], [10, 0, 0])
        draft.untilContact = true
        XCTAssertNil(edit.command(draft, units: .mm))
        draft.untilContact = false
        draft.orientationReference?.parent = 9
        XCTAssertNil(edit.command(draft, units: .mm))
    }

    func testRotationFrameIsIndependentOfPivotAndOffsetFrame() throws {
        let transform: [[Double]] = [[0, 1, 0, 0], [-1, 0, 0, 0], [0, 0, 1, 0], [10, 20, 30, 1]]
        let child: [String: Any] = ["id": 2, "component": 7, "name": "Pin", "transform": transform]
        let pin = try XCTUnwrap(Occurrence.all(["components": [["id": 0, "children": [child]]]]).first)
        let pivot = Occurrence(id: 1, name: "Plate", grounded: true, component: 8, origin: SIMD3(5, 6, 7), parent: 0)
        let edit = PlacementEdit(source: pin, action: .move)
        var draft = AssemblyPlacement(offsets: ["3", "0", "0"], turnAxis: 1, turnDegrees: -90,
                                      pivotReference: pivot, turnInPlacementAxes: true)
        let (_, local) = try XCTUnwrap(edit.command(draft, units: .mm))
        XCTAssertEqual(local["axis"] as? [Double], [-1, 0, 0])
        XCTAssertEqual(local["origin"] as? [Double], [5, 6, 7])
        XCTAssertEqual(local["translate"] as? [Double], [3, 0, 0])
        draft.usePlacementAxes = true
        draft.turnInPlacementAxes = false
        let (_, parent) = try XCTUnwrap(edit.command(draft, units: .mm))
        XCTAssertEqual(parent["axis"] as? [Double], [0, 1, 0])
        XCTAssertEqual(parent["translate"] as? [Double], [0, 3, 0])
        draft.turnInPlacementAxes = true
        draft.usePlacementAxes = false
        var missing = pin
        missing.placementAxes = nil
        XCTAssertNil(PlacementEdit(source: missing, action: .move).command(draft, units: .mm))
        draft.untilContact = true
        XCTAssertNil(edit.command(draft, units: .mm))
    }

    func testPlacementAxesRotateOffsetsButKeepPositionsInParentCoordinates() throws {
        func placement(xScale: Double) throws -> Occurrence {
            let transform: [[Double]] = [[0, xScale, 0, 0], [-1, 0, 0, 0], [0, 0, 1, 0], [10, 20, 30, 1]]
            let child: [String: Any] = ["id": 2, "component": 7, "name": "Pin", "transform": transform]
            return try XCTUnwrap(Occurrence.all(["components": [["id": 0, "children": [child]]]]).first)
        }
        let pin = try placement(xScale: 1)
        var draft = AssemblyPlacement(offsets: ["1", "2", "-3"], usePlacementAxes: true)
        let (_, duplicate) = try XCTUnwrap(draft.duplicate(pin, units: .cm))
        XCTAssertEqual(duplicate["translate"] as? [Double], [-20, 10, -30])
        draft.untilContact = true
        let edit = PlacementEdit(source: pin, action: .move)
        let (_, contact) = try XCTUnwrap(edit.command(draft, units: .cm))
        XCTAssertEqual(contact["translate"] as? [Double], [-20, 10, -30])
        draft.setAbsolute(true, for: pin, units: .cm)
        draft.offsets[0] = "5"
        XCTAssertEqual(draft.parentTranslation(.cm, for: pin), [40, 0, 0])
        draft.setAbsolute(false, for: pin, units: .cm)
        let scaled = try placement(xScale: 2)
        XCTAssertNil(draft.parentTranslation(.cm, for: scaled))
        draft.usePlacementAxes = false
        XCTAssertEqual(draft.parentTranslation(.cm, for: scaled), [10, 20, -30])
    }

    func testSpacingUsesAllThreeParentCoordinatesAndPreservesTheOtherDraft() throws {
        let start = Occurrence(id: 1, name: "Arm", grounded: false, component: 7, origin: SIMD3(10, 20, 30), parent: 0)
        var end = Occurrence(id: 2, name: "Pin", grounded: true, component: 8, origin: SIMD3(-30, 60, 50), parent: 0)
        var draft = AssemblyPlacement(offsets: ["-", "", "0"])
        draft.space(.halfway, toward: end, from: start, units: .cm)
        let (_, duplicate) = try XCTUnwrap(draft.duplicate(start, units: .cm))
        XCTAssertEqual(duplicate["translate"] as? [Double], [-20, 20, 10])
        draft.setAbsolute(true, for: start, units: .cm)
        draft.space(.beyond, toward: end, from: start, units: .cm)
        XCTAssertEqual(draft.offsets, ["-7.0", "10.0", "7.0"])
        let (_, move) = try XCTUnwrap(PlacementEdit(source: start, action: .move).command(draft, units: .cm))
        XCTAssertEqual(move["translate"] as? [Double], [-80, 80, 40])
        draft.setAbsolute(false, for: start, units: .cm)
        end.parent = 9
        draft.space(.beyond, toward: end, from: start, units: .cm)
        XCTAssertEqual(draft.offsets, ["-2.0", "2.0", "1.0"])
    }

    func testAlignOriginsKeepsSpacingAlongTheChosenParentAxis() throws {
        let copy = Occurrence(id: 1, name: "Arm", grounded: false, component: 7, origin: SIMD3(10, 20, 30), parent: 0)
        var pin = Occurrence(id: 2, name: "Pin", grounded: true, component: 8, origin: SIMD3(40, 60, 80), parent: 0)
        var draft = AssemblyPlacement(offsets: ["-", "2.50", ""])
        draft.align(along: 1, with: pin, for: copy, units: .cm)
        XCTAssertEqual(draft.offsets, ["3.0", "2.50", "5.0"])
        let (_, args) = try XCTUnwrap(draft.duplicate(copy, units: .cm))
        XCTAssertEqual(args["translate"] as? [Double], [30, 25, 50])
        draft.setAbsolute(true, for: copy, units: .cm)
        draft.align(along: 2, with: pin, for: copy, units: .cm)
        XCTAssertEqual(draft.translation(.cm, from: copy.origin), [30, 40, 0])
        pin.parent = 9
        draft.align(along: 0, with: pin, for: copy, units: .cm)
        XCTAssertEqual(draft.translation(.cm, from: copy.origin), [30, 40, 0])
    }

    func testMatchingPlacementCoordinatesStaysInTheParentFrame() throws {
        func child(_ id: Int, x: Double) -> [String: Any] {
            ["id": id, "component": 7, "name": "Pin", "transform": [
                [1.0, 0, 0, 0], [0.0, 1, 0, 0], [0.0, 0, 1, 0], [x, 7, -3, 1]
            ]]
        }
        let all = Occurrence.all(["components": [
            ["id": 0, "children": [child(1, x: 25.4), child(2, x: -25.4)]],
            ["id": 4, "children": [child(3, x: 100)]]
        ]])
        let source = try XCTUnwrap(all.first)
        XCTAssertEqual(all.filter(source.canMatch).map(\.id), [2])
        let sibling = try XCTUnwrap(all.first { $0.id == 2 })
        let nested = try XCTUnwrap(all.first { $0.id == 3 })
        var draft = AssemblyPlacement(offsets: ["0", "2", "-"])
        draft.match(0, of: sibling, for: source, units: .inch)
        XCTAssertEqual(draft.offsets, ["-2.0", "2", "-"])
        draft.match(0, of: nested, for: source, units: .inch)
        XCTAssertEqual(draft.offsets[0], "-2.0")
        draft.setAbsolute(true, for: source, units: .inch)
        draft.match(0, of: sibling, for: source, units: .inch)
        XCTAssertEqual(draft.offsets[0], "-1.0")
        let (_, args) = try XCTUnwrap(draft.duplicate(source, units: .inch))
        XCTAssertEqual(args["translate"] as? [Double], [-50.8, 0, 0])
    }

    func testPositionUsesParentCoordinatesAndRetainsEachDraft() throws {
        let copy = Occurrence(id: 12, name: "Arm:2", grounded: false, component: 7, origin: SIMD3(25.4, -7.3, 0))
        var offset = AssemblyPlacement(offsets: ["-", "0", "0"])
        offset.setAbsolute(true, for: copy, units: .inch)
        XCTAssertEqual(offset.translation(.inch, from: copy.origin), [0, 0, 0])
        XCTAssertNil(offset.duplicate(copy, units: .inch))
        offset.offsets[0] = "-2"
        offset.offsets[2] = "1"
        for action in [PlacementEdit.Action.move, .duplicate] {
            let edit = PlacementEdit(source: copy, action: action)
            let (_, args) = try XCTUnwrap(edit.command(offset, units: .inch))
            let delta = try XCTUnwrap(args["translate"] as? [Double])
            XCTAssertEqual(delta[0], -76.2, accuracy: 1e-10)
            XCTAssertEqual(delta[1], 0)
            XCTAssertEqual(delta[2], 25.4)
            XCTAssertEqual(args["occurrence"] as? Int, 12)
        }
        offset.setAbsolute(false, for: copy, units: .inch)
        XCTAssertEqual(offset.offsets, ["-", "0", "0"])
        offset.setAbsolute(true, for: copy, units: .inch)
        XCTAssertEqual(offset.offsets[0], "-2")
        XCTAssertNil(offset.translation(.inch))
    }

    func testAbsoluteMoveRespectsContactAndRefusesAnOverflowingDelta() throws {
        let copy = Occurrence(id: 3, name: "Base", grounded: false, component: 7, origin: SIMD3(50, 0, 0))
        var placement = AssemblyPlacement(untilContact: true, clearance: "2")
        placement.setAbsolute(true, for: copy, units: .mm)
        let edit = PlacementEdit(source: copy, action: .move)
        XCTAssertNil(edit.command(placement, units: .mm))
        placement.offsets[0] = "0"
        let (_, args) = try XCTUnwrap(edit.command(placement, units: .mm))
        XCTAssertEqual(args["translate"] as? [Double], [-50, 0, 0])
        XCTAssertEqual(args["until_contact"] as? [String: Double], ["clearance": 2])
        placement.offsets[0] = "1e308"
        XCTAssertNil(placement.translation(.mm, from: SIMD3(-1e308, 0, 0)))
    }

    func testMovePlacementUsesRelativeOffsetsAndRespectsGrounding() throws {
        let copy = Occurrence(id: 12, name: "Arm:2", grounded: false, component: 7)
        let move = PlacementEdit(source: copy, action: .move)
        var offset = AssemblyPlacement(offsets: ["-2", "0", "0.5"])
        let (command, args) = try XCTUnwrap(move.command(offset, units: .inch))
        XCTAssertEqual(command, "occurrence.move")
        XCTAssertEqual(args["occurrence"] as? Int, 12)
        XCTAssertEqual(args["translate"] as? [Double], [-50.8, 0, 12.7])
        XCTAssertEqual(args["space"] as? String, "local")
        XCTAssertEqual(args.count, 3)
        let fixed = Occurrence(id: 12, name: "Arm:2", grounded: true, component: 7)
        XCTAssertNil(PlacementEdit(source: fixed, action: .move).command(offset, units: .mm))
        XCTAssertEqual(PlacementEdit(source: fixed, action: .duplicate).command(offset, units: .mm)?.0, "occurrence.copy")
        XCTAssertNil(move.command(AssemblyPlacement(), units: .mm))
        for value in ["", "NaN", "inf", "1e308"] {
            offset.offsets[0] = value
            XCTAssertNil(move.command(offset, units: .m))
        }
    }

    func testContactMoveConvertsClearanceAndKeepsTheTravelLimit() throws {
        let copy = Occurrence(id: 5, name: "Arm", grounded: false, component: 7)
        let move = PlacementEdit(source: copy, action: .move)
        var offset = AssemblyPlacement(offsets: ["-2", "0", "0"], untilContact: true, clearance: "0.5")
        let (command, args) = try XCTUnwrap(move.command(offset, units: .inch))
        XCTAssertEqual(command, "occurrence.move")
        XCTAssertEqual(args["translate"] as? [Double], [-50.8, 0, 0])
        XCTAssertEqual(args["until_contact"] as? [String: Double], ["clearance": 12.7])
        XCTAssertNil(PlacementEdit(source: copy, action: .duplicate).command(offset, units: .inch)?.1["until_contact"])
        for bad in ["-1", "inf", "NaN", "", "1001"] {
            offset.clearance = bad
            XCTAssertNil(move.command(offset, units: .m))
        }
        offset.untilContact = false
        XCTAssertNil(try XCTUnwrap(move.command(offset, units: .mm)).1["until_contact"])
    }

    func testContactMoveReportsStopsAndIncompleteChecks() throws {
        let edit = PlacementEdit(source: Occurrence(id: 5, name: "Plate", grounded: false, component: 7), action: .move)
        let pair = ["a": "Plate", "b": "Wall"]
        var stop: [String: Any] = ["travel_mm": 25.4, "stopped_by": pair, "overlapping_at_start": [], "unchecked": []]
        func feedback() throws -> String {
            try XCTUnwrap(edit.feedback(["occurrence": 5, "until_contact": stop], units: .inch, untilContact: true))
        }
        XCTAssertEqual(try feedback(), "Moved 1 in. Stopped at Wall.")
        stop["stopped_by"] = NSNull()
        stop["unchecked"] = [pair]
        stop["overlapping_at_start"] = [pair]
        let report = try feedback()
        XCTAssertTrue(report.contains("full 1 in"))
        XCTAssertTrue(report.contains("Existing overlaps"))
        XCTAssertTrue(report.contains("incomplete"))
        XCTAssertTrue(edit.feedback(["occurrence": 5], untilContact: true)?.contains("verify contact") == true)
    }

    func testMovePlacementReportsJointReversion() {
        let edit = PlacementEdit(source: Occurrence(id: 5, name: "Arm", grounded: false, component: 7), action: .move)
        XCTAssertNil(edit.feedback(["occurrence": 5]))
        XCTAssertNotNil(edit.feedback(["occurrence": 6]))
        XCTAssertNotNil(edit.feedback(["occurrence": 5, "reverted": true]))
        XCTAssertEqual(edit.feedback(["occurrence": 5, "reverted": true, "warning": "Held by hinge"]), "Held by hinge")
    }

    func testDuplicateUsesTheSelectedPlacementAndRelativeDesignUnits() throws {
        let copy = Occurrence(id: 12, name: "Arm:2", grounded: false, component: 7)
        var offset = AssemblyPlacement(offsets: ["-2", "0", "0.5"])
        let (command, args) = try XCTUnwrap(offset.duplicate(copy, units: .inch))
        XCTAssertEqual(command, "occurrence.copy")
        XCTAssertEqual(args["occurrence"] as? Int, 12)
        XCTAssertEqual(args["translate"] as? [Double], [-50.8, 0, 12.7])
        XCTAssertEqual(args.count, 2)
        XCTAssertNil(AssemblyPlacement().duplicate(copy, units: .mm))
        for value in ["", "NaN", "inf", "1e308"] {
            offset.offsets[0] = value
            XCTAssertNil(offset.duplicate(copy, units: .m))
        }
    }

    func testLinkedPlacementAndRelink() throws {
        for ext in ["TRIGON", "solidcraft", "sc"] {
            let url = URL(fileURLWithPath: "/parts/Arm.\(ext)")
            XCTAssertEqual(Interchange.insert(url)?.0, "component.insert_design")
            var placement = AssemblyPlacement(offsets: [" 1 ", "-0.5", "0"], flexible: true)
            let (name, args) = try XCTUnwrap(placement.command(url, units: .inch))
            XCTAssertEqual(name, "component.insert_design")
            XCTAssertEqual(args["translate"] as? [Double], [25.4, -12.7, 0])
            for flag in ["structure", "reuse", "flexible"] { XCTAssertEqual(args[flag] as? Bool, true) }
            placement.offsets[1] = "NaN"
            XCTAssertNil(placement.command(url, units: .mm))
            let relink = try XCTUnwrap(placement.command(url, units: .mm, replacing: 7))
            XCTAssertEqual(relink.0, "component.relink")
            XCTAssertEqual(relink.1["component"] as? Int, 7)
            XCTAssertEqual(relink.1["path"] as? String, url.path)
            XCTAssertNil(relink.1["translate"])
            XCTAssertNil(relink.1["occurrence"])
            let swap = try XCTUnwrap(placement.command(url, units: .mm, replacing: 7, occurrence: 42))
            XCTAssertEqual(swap.0, "component.relink")
            XCTAssertEqual(swap.1["component"] as? Int, 7)
            XCTAssertEqual(swap.1["occurrence"] as? Int, 42)
            XCTAssertNil(swap.1["translate"])
            XCTAssertNil(swap.1["flexible"])
            XCTAssertNil(placement.command(url, units: .mm, occurrence: 42))
        }
    }

    func testAssemblyBOMIncludesSuppressedPartsOnlyWhenSelectedForListAndCSV() {
        let file = URL(fileURLWithPath: "/tmp/assembly.csv")
        var view = AssemblyBOMOptions()
        XCTAssertEqual(view.levels, "flat")
        XCTAssertFalse(view.includeSuppressed)
        for level in ["flat", "top", "all"] {
            view.levels = level
            for include in [false, true, false] {
                view.includeSuppressed = include
                let list = view.parameters()
                let csv = view.parameters(csv: file)
                for params in [list, csv] {
                    XCTAssertEqual(params["levels"] as? String, level)
                    XCTAssertEqual(params["show_suppressed_parts"] as? Bool, include)
                }
                XCTAssertNil(list["path"])
                XCTAssertNil(list["format"])
                XCTAssertEqual(csv["path"] as? String, file.path)
                XCTAssertEqual(csv["format"] as? String, "csv")
            }
        }
    }

    func testAssemblyStatusAndQuantities() {
        let links: [[String: Any]] = [
            ["component": 1, "name": "Arm", "path": "arm.trigon", "found": false],
            ["component": 2, "name": "Plate", "path": "plate.sc", "found": true, "changed": true],
            ["component": 3, "name": "Bolt", "path": "bolt.sc", "found": true, "changed": false]
        ]
        let sources = AssemblySource.list(["links": links])
        XCTAssertEqual(sources.map(\.id), [1, 2, 3])
        XCTAssertEqual(sources.map(\.status), ["Source unavailable. Relink to a saved design.", "Update available", "Up to date"])
        let rows: [[String: Any]] = [["definition": "Bolt", "part_number": "M3", "count": 6], ["definition": "Arm", "count": 1]]
        let parts = AssemblyPart.list(["rows": rows])
        XCTAssertEqual(parts.map(\.name), ["M3", "Arm"])
        XCTAssertEqual(parts.map(\.quantity), [6, 1])
    }

    func testAssemblyShowsMaterialTotalsAndUnknownQuantities() {
        let rows: [[String: Any]] = [
            ["definition": "Cable", "count": 1, "quantity": 1050.25, "quantity_unit": "mm"],
            ["definition": "Pack", "count": 2, "quantity": 12, "quantity_unit": "pieces"],
            ["definition": "Mixed", "count": 3, "quantity": NSNull(), "quantity_unknown": "mixed"],
            ["definition": "Broken", "count": 4, "quantity": NSNull(), "quantity_unknown": "invalid"],
            ["definition": "Bolt", "count": 5]
        ]
        let parts = AssemblyPart.list(["rows": rows])
        XCTAssertEqual(parts.map(\.quantityText), ["1050.25 mm", "12 pieces", "Mixed units", "Invalid quantity", "5"])
    }

    func testAssemblySourceUsesResolvedFilesAndReportsAccessFailures() {
        let base: [String: Any] = ["component": 3, "name": "Plate", "path": "plate.trigon",
                                   "file": "/moved/plate.trigon", "found": true, "changed": false]
        func source(_ fields: [String: Any]) -> AssemblySource? {
            AssemblySource.list(["links": [base.merging(fields) { _, value in value }]]).first
        }
        XCTAssertEqual(source([:])?.sourceURL?.path, "/moved/plate.trigon")
        XCTAssertNil(source(["file": "plate.trigon"])?.sourceURL)
        XCTAssertNil(source(["file": "/moved/plate.step"])?.sourceURL)
        XCTAssertNil(source(["file": "//server/plate.trigon"])?.sourceURL)
        XCTAssertNil(source(["found": false])?.sourceURL)
        XCTAssertNil(source(["changed": NSNull()])?.sourceURL)
        for (state, label) in [("missing", "Source missing"), ("unreadable", "Cannot read source"),
                               ("not_allowed", "Access blocked")] {
            let link = source(["state": state, "reason": "Details", "changed": true])
            XCTAssertEqual(link?.status, label + ". Details")
            XCTAssertNil(link?.sourceURL)
            XCTAssertEqual(link?.needsUpdate, false)
        }
    }

    func testAssemblyBuildListKeepsItemPathsAndTotalCounts() {
        let rows: [[String: Any]] = [
            ["item": 1, "definition": "Pair", "count": 2],
            ["item": "1.1", "definition": "Plate", "part_number": "P-10", "each": 2, "count": 4]
        ]
        let parts = AssemblyPart.list(["rows": rows])
        XCTAssertEqual(parts.map(\.item), ["1", "1.1"])
        XCTAssertEqual(parts.map(\.name), ["Pair", "P-10"])
        XCTAssertEqual(parts.map(\.quantity), [2, 4])
    }

    func testPlacementJointsTargetOneOccurrenceAndRespectPendingChanges() throws {
        let base: [String: Any] = ["component": 7, "name": "Arm", "path": "arm.trigon", "structure": true,
                                   "flexible": [12], "found": true, "changed": false]
        func link(_ fields: [String: Any]) throws -> AssemblySource {
            try XCTUnwrap(AssemblySource.list(["links": [base.merging(fields) { _, value in value }]]).first)
        }
        let fixed = Occurrence(id: 11, name: "Arm:1", grounded: true, component: 7)
        let moving = Occurrence(id: 12, name: "Arm:2", grounded: true, component: 7)
        let other = Occurrence(id: 13, name: "Arm:3", grounded: true, component: 8)
        let source = try link([:])
        let params = try XCTUnwrap(source.jointMode(fixed, movable: true))
        XCTAssertEqual(params["component"] as? Int, 7)
        XCTAssertEqual(params["occurrence"] as? Int, 11)
        XCTAssertEqual(params["flexible"] as? Bool, true)
        XCTAssertNil(source.jointMode(other, movable: true))
        XCTAssertNil(source.jointMode(moving, movable: true))
        XCTAssertNil(try link(["structure": false]).jointMode(fixed, movable: true))
        for state: [String: Any] in [["changed": true], ["changed": NSNull()], ["found": false]] {
            let stale = try link(state)
            XCTAssertNil(stale.jointMode(fixed, movable: true))
            XCTAssertEqual(stale.jointMode(moving, movable: false)?["flexible"] as? Bool, false)
        }
    }

    func testAssemblyBatchOnlyIncludesAvailableChangedDesigns() {
        let links: [[String: Any]] = [
            ["component": 1, "name": "Arm", "path": "arm.trigon", "found": false, "changed": true],
            ["component": 2, "name": "Plate", "path": "plate.sc", "found": true, "changed": true],
            ["component": 3, "name": "Bolt", "path": "bolt.sc", "found": true, "changed": false],
            ["component": 4, "name": "Base", "path": "base.trigon", "found": true, "changed": NSNull()],
            ["component": 5, "name": "Nut", "path": "nut.step", "found": true, "changed": true, "importer": "step"],
            ["component": 6, "name": "Top", "path": "top.trigon", "found": true, "changed": true]
        ]
        let sources = AssemblySource.list(["links": links])
        XCTAssertEqual(sources.filter(\.needsUpdate).map(\.id), [2, 6])
        XCTAssertEqual(AssemblySource.updateIDs(sources, excluding: []), [2, 6])
        XCTAssertEqual(AssemblySource.updateIDs(sources, excluding: [2, 99]), [6])
        XCTAssertEqual(AssemblySource.updateIDs(sources, excluding: [2, 6]), [])
    }

    func testMakeLocalReportsHistoryAndPreservesEngineMessages() {
        let reply: [String: Any] = ["history": false, "notices": ["Kept components."], "warnings": ["Source missing."]]
        XCTAssertEqual(AssemblySource.localFeedback(reply),
                       "Kept the geometry without source history.\nKept components.\nSource missing.")
        XCTAssertEqual(AssemblySource.localFeedback(["history": true]), "Copied the source history into this design.")
        XCTAssertEqual(AssemblySource.localFeedback(nil), "Couldn’t confirm the link was removed.")
    }

    func testRelinkReportsEveryJointWarningInOrder() {
        let warnings = ["Check the shoulder face.", "Re-pick the elbow face."]
        XCTAssertEqual(AssemblySource.linkWarnings(["warnings": warnings]), warnings.joined(separator: "\n"))
        XCTAssertNil(AssemblySource.linkWarnings(["warnings": [String]()]))
        XCTAssertNil(AssemblySource.linkWarnings(nil))
    }

    func testAssemblyUpdateReportsPartialSuccessAndAllWarnings() {
        let reply: [String: Any] = ["updated": ["Plate", "Top"], "failed": [["name": "Arm"]],
                                    "warnings": ["Arm could not be read.", "Check the hinge."]]
        XCTAssertEqual(AssemblySource.updateFeedback(reply),
                       "Updated Plate, Top.\nKept saved geometry for Arm.\nArm could not be read.\nCheck the hinge.")
        XCTAssertEqual(AssemblySource.updateFeedback(["updated": [String]()]), "Already up to date.")
        XCTAssertNotEqual(AssemblySource.updateFeedback(nil), "Already up to date.")
    }
}
