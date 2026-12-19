import XCTest
import simd

/// The sketch tools' promises: what each draws, and the plane they draw on.
final class SketchingTests: XCTestCase {
    func testPinchDiscardsOnlyTheUnplacedSketchPoint() {
        var drawing = SketchDrawing()
        drawing.anchor = SIMD2(5, 6)
        drawing.cursor = SIMD2(9, 10)
        drawing.cancelPreview(startedHere: true)
        XCTAssertNil(drawing.anchor)
        XCTAssertNil(drawing.cursor)

        drawing.anchor = SIMD2(2, 4)
        drawing.through = [SIMD2(3, 5)]
        drawing.cursor = SIMD2(9, 10)
        drawing.cancelPreview(startedHere: false)
        XCTAssertEqual(drawing.anchor, SIMD2(2, 4))
        XCTAssertEqual(drawing.through, [SIMD2(3, 5)])
        XCTAssertNil(drawing.cursor)
    }

    func testPinchDropsSpatialPreviewWithoutAddingASplinePoint() {
        var drawing = SketchDrawing(tool: .spline3d)
        drawing.points3 = [SIMD3(1, 2, 3)]
        drawing.cursor3 = SIMD3(3, 4, 5)
        drawing.cancelPreview(startedHere: false)
        XCTAssertNil(drawing.cursor3)
        XCTAssertEqual(drawing.points3, [SIMD3(1, 2, 3)])
    }

    /// A sketch on a plane 5 mm up, tilted: points go into its coordinates and back unchanged.
    func testPointsRoundTripThroughThePlane() throws {
        let json: [String: Any] = [
            "active": true, "name": "Sketch1",
            "plane": ["origin": [1, 2, 5], "x": [0, 1, 0], "y": [-1, 0, 0]],
            "curves": [["points": [[1, 2, 5], [1, 7, 5]], "construction": false, "reference": false]],
            "points": [["at": [1, 2, 5], "local": [0, 0]]],
            "profiles": 0,
        ]
        let s = try XCTUnwrap(SketchInfo(json: json))
        XCTAssertEqual(s.normal, SIMD3(0, 0, 1))
        let q = SIMD2<Double>(3, -4)
        XCTAssertEqual(simd_distance(s.local(s.world(q)), q), 0, accuracy: 1e-12)
        XCTAssertEqual(s.curves.first?.points.count, 2)
        XCTAssertNil(SketchInfo(json: ["active": false]), "no sketch being edited")
    }

    /// From the first point to the second: a line between them, a rectangle on them as
    /// opposite corners, a circle about the first through the second. One point is nothing yet.
    func testEachToolsCommand() throws {
        var d = SketchDrawing()
        XCTAssertNil(d.command(to: SIMD2(1, 1)), "no first point")
        d.anchor = SIMD2(0, 0)
        XCTAssertNil(d.command(to: SIMD2(0, 0)), "nothing between a point and itself")
        let line = try XCTUnwrap(d.command(to: SIMD2(3, 4)))
        XCTAssertEqual(line.name, "sketch.line")
        XCTAssertEqual(line.params["points"] as? [[Double]], [[0, 0], [3, 4]])
        d.tool = .rectangle
        let rect = try XCTUnwrap(d.command(to: SIMD2(3, 4)))
        XCTAssertEqual(rect.name, "sketch.rectangle.two_point")
        XCTAssertEqual(rect.params["p1"] as? [Double], [3, 4])
        d.tool = .circle
        let circle = try XCTUnwrap(d.command(to: SIMD2(3, 4)))
        XCTAssertEqual(circle.name, "sketch.circle.center")
        XCTAssertEqual(try XCTUnwrap(circle.params["radius"] as? Double), 5, accuracy: 1e-12)
    }

    /// The rubber band shows the shape the next point would make, on the plane.
    func testTheRubberBandIsTheShapeToCome() throws {
        let s = try XCTUnwrap(SketchInfo(json: ["active": true, "plane": ["origin": [0, 0, 5], "x": [1, 0, 0], "y": [0, 1, 0]]]))
        var d = SketchDrawing(tool: .rectangle, anchor: SIMD2(0, 0), cursor: SIMD2(4, 2))
        let rect = try XCTUnwrap(d.preview(on: s).first)
        XCTAssertEqual(rect.count, 5, "four sides, closed")
        XCTAssertTrue(rect.allSatisfy { $0.z == 5 }, "on the plane")
        d.tool = .circle
        let ring = try XCTUnwrap(d.preview(on: s).first)
        XCTAssertTrue(ring.allSatisfy { abs(simd_length(SIMD2($0.x, $0.y)) - sqrt(20)) < 1e-9 }, "through the cursor")
        d.anchor = nil
        XCTAssertTrue(d.preview(on: s).isEmpty, "nothing before the first point")
    }

    /// A tap picks a profile when it lands inside it and not in one of its holes.
    func testAProfileContainsWhatIsInsideItButNotItsHoles() throws {
        let json: [String: Any] = [
            "outline": [[0, 0, 0], [10, 0, 0], [10, 10, 0], [0, 10, 0]],
            "holes": [[[3, 3, 0], [7, 3, 0], [7, 7, 0], [3, 7, 0]]],
            "point": [1, 1], "area": 84,
        ]
        let p = try XCTUnwrap(SketchProfile(json: json))
        let flat = { (q: SIMD3<Double>) -> SIMD2<Double>? in SIMD2(q.x, q.y) }
        XCTAssertTrue(p.contains(SIMD2(1, 1), project: flat), "in the square")
        XCTAssertFalse(p.contains(SIMD2(5, 5), project: flat), "in the hole")
        XCTAssertFalse(p.contains(SIMD2(12, 5), project: flat), "outside")
        XCTAssertFalse(p.contains(SIMD2(1, 1), project: { _ in nil }), "behind the camera")
        XCTAssertNil(SketchProfile(json: ["outline": [[0, 0, 0]], "point": [0, 0]]), "not a profile")
    }

    /// The shape just drawn offers its sizes: a line its length, a rectangle its width and
    /// height on its bottom and left sides, a circle its diameter; a number typed becomes a
    /// dimension in millimetres.
    func testADrawnShapeOffersItsSizes() throws {
        let line = try XCTUnwrap(DrawnShape(tool: .line, params: ["points": [[0.0, 0.0], [3.0, 4.0]]],
                                            result: ["created": ["curves": ["l7"], "points": ["p1", "p2"]]]))
        XCTAssertEqual(line.sizes.map(\.label), ["Length"])
        XCTAssertEqual(line.sizes.first?.entity, "l7")
        XCTAssertEqual(try XCTUnwrap(line.sizes.first?.value), 5, accuracy: 1e-12)
        let rect = try XCTUnwrap(DrawnShape(tool: .rectangle, params: ["p0": [0.0, 0.0], "p1": [-8.0, 3.0]],
                                            result: ["sides": ["bottom": "l1", "right": "l2", "top": "l3", "left": "l4"], "created": [:]]))
        XCTAssertEqual(rect.sizes.map(\.entity), ["l1", "l4"])
        XCTAssertEqual(rect.sizes.map(\.value), [8, 3])
        let circle = try XCTUnwrap(DrawnShape(tool: .circle, params: ["center": [0.0, 0.0], "radius": 2.5],
                                              result: ["created": ["curves": ["c1"]]]))
        XCTAssertEqual(circle.sizes.first?.type, "diameter")
        XCTAssertEqual(circle.sizes.first?.value, 5)
        let (command, params) = DrawnShape.dimension(rect.sizes[0], to: "25")
        XCTAssertEqual(command, "sketch.dimension")
        XCTAssertEqual(params["value"] as? String, "25.0 mm")
        XCTAssertEqual(DrawnShape.dimension(rect.sizes[0], to: "width * 2").1["value"] as? String, "width * 2", "expressions pass through")
        XCTAssertNil(DrawnShape(tool: .line, params: [:], result: "nothing"), "no reply, no sizes")
    }

    /// A line drawn nearly level or upright is made exactly so, and asks the engine to keep it
    /// that way; a slanted one is left alone, and so are the other tools.
    func testANearlyLevelLineIsMadeLevel() throws {
        var d = SketchDrawing(tool: .line, anchor: SIMD2(0, 0))
        XCTAssertEqual(d.squared(SIMD2(20, 1)), SIMD2(20, 0), "2.9° off level")
        XCTAssertEqual(d.squared(SIMD2(-1, 30)), SIMD2(0, 30), "1.9° off upright")
        XCTAssertEqual(d.squared(SIMD2(20, 5)), SIMD2(20, 5), "14° is a slant")
        XCTAssertEqual(try XCTUnwrap(d.command(to: SIMD2(20, 0))).params["infer"] as? Bool, true)
        d.tool = .rectangle
        XCTAssertEqual(d.squared(SIMD2(20, 1)), SIMD2(20, 1), "only lines square up")
    }

    /// Free points land on a grid that suits the zoom: a 1-2-5 step about eight points across
    /// on screen, so a rectangle drawn by finger comes out 40 × 25 mm, not 38.73 × 24.91.
    func testFreePointsLandOnARoundGrid() {
        XCTAssertEqual(SketchDrawing.gridStep(mmPerPoint: 0.1), 1)
        XCTAssertEqual(SketchDrawing.gridStep(mmPerPoint: 0.3), 5)
        XCTAssertEqual(SketchDrawing.gridStep(mmPerPoint: 0.02), 0.2)
        XCTAssertEqual(SketchDrawing.gridStep(mmPerPoint: 3), 50)
        let p = SketchDrawing.onGrid(SIMD2(38.73, -24.91), step: 5)
        XCTAssertEqual(p.x, 40, accuracy: 1e-9)
        XCTAssertEqual(p.y, -25, accuracy: 1e-9)
        var d = SketchDrawing()
        d.tool = .circle
        d.anchor = SIMD2(0, 0)
        d.step = 1
        let radius = d.command(to: SIMD2(3.1, 4.2))?.params["radius"] as? Double
        XCTAssertEqual(radius ?? 0, 5, accuracy: 1e-9, "a circle's radius rounds to the grid too")
    }

    /// Three-point shapes take a middle point before the last; each new tool sends its engine
    /// command with the points in the order the engine wants them.
    func testTheNewToolsSendTheirCommands() throws {
        var arc = SketchDrawing(tool: .threePointArc, anchor: SIMD2(0, 0))
        XCTAssertTrue(arc.wantsMore(after: SIMD2(10, 0)), "the end comes before the through point")
        XCTAssertNil(arc.command(to: SIMD2(10, 0)))
        arc.through = [SIMD2(10, 0)]
        let (name, p) = try XCTUnwrap(arc.command(to: SIMD2(5, 5)))
        XCTAssertEqual(name, "sketch.arc.three_point")
        XCTAssertEqual(p["start"] as? [Double], [0, 0])
        XCTAssertEqual(p["end"] as? [Double], [10, 0])
        XCTAssertEqual(p["through"] as? [Double], [5, 5])

        let rect = try XCTUnwrap(SketchDrawing(tool: .centerRectangle, anchor: SIMD2(1, 1)).command(to: SIMD2(4, 3)))
        XCTAssertEqual(rect.name, "sketch.rectangle.center")
        XCTAssertEqual(rect.params["corner"] as? [Double], [4, 3])

        var poly = SketchDrawing(tool: .polygon, anchor: SIMD2(0, 0))
        poly.sides = 5
        let polygon = try XCTUnwrap(poly.command(to: SIMD2(0, 10)))
        XCTAssertEqual(polygon.name, "sketch.polygon.inscribed")
        XCTAssertEqual(polygon.params["sides"] as? Int, 5)
        XCTAssertEqual(polygon.params["radius"] as? Double ?? 0, 10, accuracy: 1e-9)
        // A plain number of degrees: the engine's polygon takes no expression for its angle.
        XCTAssertEqual(polygon.params["angle"] as? Double ?? 0, 90, accuracy: 1e-9)

        var slot = SketchDrawing(tool: .slot, anchor: SIMD2(0, 0))
        slot.width = 4
        XCTAssertEqual(try XCTUnwrap(slot.command(to: SIMD2(20, 0))).params["width"] as? Double, 4)

        let point = try XCTUnwrap(SketchDrawing(tool: .point, anchor: SIMD2(2, 3)).command(to: SIMD2(2, 3)))
        XCTAssertEqual(point.name, "sketch.point")

        let c = try XCTUnwrap(SketchDrawing.circle(through: SIMD2(1, 0), SIMD2(0, 1), SIMD2(-1, 0)))
        XCTAssertEqual(simd_length(c.0), 0, accuracy: 1e-12)
        XCTAssertEqual(c.1, 1, accuracy: 1e-12)
        XCTAssertNil(SketchDrawing.circle(through: SIMD2(0, 0), SIMD2(1, 1), SIMD2(2, 2)), "points in a line have no circle")
    }

    /// The Select tool picks the curve nearest the tap; constraints are offered only for what
    /// can take them; a single curve's dimension is its length, diameter or radius.
    func testSelectionConstraintsAndDimensions() throws {
        var s = SketchInfo()
        s.curves = [SketchInfo.Curve(points: [SIMD3(0, 0, 0), SIMD3(10, 0, 0)], construction: false, reference: false, id: "l1", kind: "line"),
                    SketchInfo.Curve(points: [SIMD3(0, 5, 0), SIMD3(10, 5, 0)], construction: false, reference: false, id: "l2", kind: "line")]
        let screen = { (p: SIMD3<Double>) -> SIMD2<Double>? in SIMD2(p.x * 10, p.y * 10) }
        XCTAssertEqual(s.curve(near: SIMD2(50, 3), radius: 16, project: screen), "l1")
        XCTAssertEqual(s.curve(near: SIMD2(50, 47), radius: 16, project: screen), "l2")
        XCTAssertNil(s.curve(near: SIMD2(50, 25), radius: 16, project: screen), "nothing near")

        let lines: [(id: String, kind: String)] = [("l1", "line"), ("l2", "line")]
        XCTAssertEqual(SketchConstraint.parallel.command(lines)?.0, "sketch.constraint.parallel")
        XCTAssertNil(SketchConstraint.tangent.command(lines), "two lines are not tangent")
        XCTAssertNil(SketchConstraint.horizontalVertical.command(lines), "one line at a time")
        XCTAssertEqual(SketchConstraint.horizontalVertical.command([("l1", "line")])?.1["line"] as? String, "l1")
        XCTAssertEqual(SketchConstraint.tangent.command([("l1", "line"), ("c1", "circle")])?.0, "sketch.constraint.tangent")
        XCTAssertNil(SketchConstraint.equal.command([("l1", "line"), ("c1", "circle")]))

        let d = try XCTUnwrap(SketchConstraint.dimension([("c1", "circle")], value: 12))
        XCTAssertEqual(d.1["type"] as? String, "diameter")
        XCTAssertEqual(d.1["value"] as? String, "12.0 mm")
        // Between two curves: parallel lines their distance, other lines their angle, a line
        // and a circle the gap, two circles their centres; the label and unit say which.
        var two = try XCTUnwrap(SketchConstraint.dimension(lines, value: 5, parallel: true))
        XCTAssertEqual(two.1["entities"] as? [String], ["l1", "l2"]); XCTAssertEqual(two.1["type"] as? String, "auto")
        XCTAssertEqual(two.1["value"] as? String, "5.0 mm")
        XCTAssertEqual(SketchConstraint.dimensionLabel(lines, parallel: true)?.0, "Distance")
        two = try XCTUnwrap(SketchConstraint.dimension(lines, value: 30, parallel: false))
        XCTAssertEqual(two.1["value"] as? String, "30.0 deg")
        XCTAssertEqual(SketchConstraint.dimensionLabel(lines, parallel: false)?.1, "°")
        let circles: [(id: String, kind: String)] = [("c1", "circle"), ("c2", "arc")]
        two = try XCTUnwrap(SketchConstraint.dimension(circles, value: 20))
        XCTAssertEqual(two.1["entities"] as? [String], ["c1.center", "c2.center"]); XCTAssertEqual(two.1["type"] as? String, "distance")
        XCTAssertEqual(SketchConstraint.dimensionLabel(circles)?.0, "Centres")
        XCTAssertEqual(SketchConstraint.dimensionLabel([("l1", "line"), ("c1", "circle")])?.0, "Gap")
        XCTAssertNil(SketchConstraint.dimension([("s1", "spline"), ("l1", "line")], value: 5), "a spline has no such dimension")
        XCTAssertNil(SketchConstraint.dimension(lines + [("l3", "line")], value: 5), "two curves at most")
        var info = SketchInfo()
        info.curves = [SketchInfo.Curve(points: [SIMD3(0, 0, 0), SIMD3(10, 0, 0)], construction: false, reference: false, id: "l1"),
                       SketchInfo.Curve(points: [SIMD3(5, 3, 0), SIMD3(-5, 3, 0)], construction: false, reference: false, id: "l2"),
                       SketchInfo.Curve(points: [SIMD3(0, 0, 0), SIMD3(5, 5, 0)], construction: false, reference: false, id: "l3")]
        XCTAssertTrue(info.parallel("l1", "l2"), "opposite directions are parallel too")
        XCTAssertFalse(info.parallel("l1", "l3"))
    }

    /// Trim and Extend are one tap on a curve; Offset a curve, then the side; Fillet two curves.
    /// They send what trigon-core's test runs, and a tap on nothing sends nothing.
    func testModifyToolsSendWhatTheEngineRuns() throws {
        var d = SketchDrawing()
        d.tool = .trim
        XCTAssertNil(d.modify(curve: nil, at: SIMD2(1, 2)))
        var c = try XCTUnwrap(d.modify(curve: "l2", at: SIMD2(10, 3)))
        XCTAssertEqual(c.name, "sketch.trim"); XCTAssertEqual(c.params["curve"] as? String, "l2"); XCTAssertEqual(c.params["at"] as? [Double], [10, 3])
        d.tool = .extend
        c = try XCTUnwrap(d.modify(curve: "l4", at: SIMD2(5, 10)))
        XCTAssertEqual(c.name, "sketch.extend")

        d.tool = .offset; d.amount = 2
        XCTAssertNil(d.modify(curve: "c1", at: SIMD2(45, 0)), "first the curve")
        XCTAssertEqual(d.selected, ["c1"])
        c = try XCTUnwrap(d.modify(curve: nil, at: SIMD2(40, 0)), "then the side, anywhere")
        XCTAssertEqual(c.name, "sketch.offset"); XCTAssertEqual(c.params["curves"] as? [String], ["c1"])
        XCTAssertEqual(c.params["distance"] as? Double, 2); XCTAssertEqual(c.params["side"] as? [Double], [40, 0])
        XCTAssertEqual(d.selected, [])

        d.tool = .fillet; d.amount = 1.5
        XCTAssertNil(d.modify(curve: "a", at: .zero))
        XCTAssertNil(d.modify(curve: "a", at: .zero), "the same curve again waits for another")
        c = try XCTUnwrap(d.modify(curve: "b", at: .zero))
        XCTAssertEqual(c.name, "sketch.fillet"); XCTAssertEqual(c.params["a"] as? String, "a"); XCTAssertEqual(c.params["b"] as? String, "b")
        XCTAssertEqual(c.params["radius"] as? Double, 1.5)
        XCTAssertTrue(SketchTool.fillet.modifies); XCTAssertFalse(SketchTool.line.modifies)
    }

    /// Chamfer, Ellipse, Mirror and the further constraints send what trigon-core's
    /// sketch-extras test runs.
    func testSketchExtrasSendWhatTheEngineRuns() throws {
        var d = SketchDrawing(tool: .chamfer)
        d.amount = 3
        XCTAssertNil(d.modify(curve: "a", at: SIMD2(0, 0)), "the first line waits for the second")
        let chamfer = try XCTUnwrap(d.modify(curve: "b", at: SIMD2(20, 5)))
        XCTAssertEqual(chamfer.name, "sketch.chamfer.equal_distance")
        XCTAssertEqual(chamfer.params["a"] as? String, "a"); XCTAssertEqual(chamfer.params["b"] as? String, "b")
        XCTAssertEqual(chamfer.params["distance"] as? Double, 3)
        XCTAssertTrue(SketchTool.chamfer.modifies)

        var e = SketchDrawing(tool: .ellipse, anchor: SIMD2(50, 0))
        XCTAssertTrue(e.wantsMore(after: SIMD2(60, 0)), "the major axis, then a point on the minor side")
        e.through = [SIMD2(60, 0)]
        let ellipse = try XCTUnwrap(e.command(to: SIMD2(50, 4)))
        XCTAssertEqual(ellipse.name, "sketch.ellipse")
        XCTAssertEqual(ellipse.params["center"] as? [Double], [50, 0])
        XCTAssertEqual(ellipse.params["major"] as? [Double], [60, 0])
        XCTAssertEqual(ellipse.params["minor"] as? [Double], [50, 4])
        e.cursor = SIMD2(50, 4)
        XCTAssertFalse(e.preview(on: SketchInfo()).isEmpty, "a rubber band while drawing")

        let circle = (id: "c1", kind: "circle"), inner = (id: "c2", kind: "circle"), axis = (id: "l1", kind: "line")
        var m = try XCTUnwrap(SketchConstraint.mirror.command([circle, inner, axis]))
        XCTAssertEqual(m.0, "sketch.mirror"); XCTAssertEqual(m.1["entities"] as? [String], ["c1", "c2"]); XCTAssertEqual(m.1["line"] as? String, "l1")
        XCTAssertNil(SketchConstraint.mirror.command([axis, circle]), "the mirror line is picked last")
        m = try XCTUnwrap(SketchConstraint.concentric.command([circle, inner]))
        XCTAssertEqual(m.0, "sketch.constraint.concentric")
        XCTAssertNil(SketchConstraint.concentric.command([circle, axis]))
        m = try XCTUnwrap(SketchConstraint.symmetry.command([circle, inner, axis]))
        XCTAssertEqual(m.0, "sketch.constraint.symmetry"); XCTAssertEqual(m.1["line"] as? String, "l1")
        XCTAssertEqual(m.1["a"] as? String, "c1"); XCTAssertEqual(m.1["b"] as? String, "c2")
        m = try XCTUnwrap(SketchConstraint.fix.command([axis]))
        XCTAssertEqual(m.0, "sketch.constraint.fix"); XCTAssertEqual(m.1["entities"] as? [String], ["l1"])
        // Midpoint: two lines, the second's middle onto the first's; collinear: two lines.
        let other = (id: "l2", kind: "line")
        m = try XCTUnwrap(SketchConstraint.midpoint.command([axis, other]))
        XCTAssertEqual(m.0, "sketch.constraint.midpoint"); XCTAssertEqual(m.1["a"] as? String, "l1"); XCTAssertEqual(m.1["b"] as? String, "l2")
        XCTAssertNil(SketchConstraint.midpoint.command([circle, axis]), "a circle has no middle point to put on a line")
        m = try XCTUnwrap(SketchConstraint.collinear.command([axis, other]))
        XCTAssertEqual(m.0, "sketch.constraint.collinear")
        XCTAssertNil(SketchConstraint.collinear.command([axis, circle]))
    }

    /// The 3-point rectangle (an edge, then how far across), the edge polygon (one edge, the
    /// panel's sides, built to its left) and the conic (its ends, then the apex) send what
    /// trigon-core's test runs, with a rubber band while drawing.
    func testThreePointRectangleEdgePolygonAndConic() throws {
        var r = SketchDrawing(tool: .threePointRectangle, anchor: SIMD2(0, 0))
        XCTAssertTrue(r.wantsMore(after: SIMD2(8, 6)), "the first edge, then the far side")
        r.through = [SIMD2(8, 6)]
        let rect = try XCTUnwrap(r.command(to: SIMD2(5, 9)))
        XCTAssertEqual(rect.name, "sketch.rectangle.three_point")
        XCTAssertEqual(rect.params["p0"] as? [Double], [0, 0]); XCTAssertEqual(rect.params["p1"] as? [Double], [8, 6])
        XCTAssertEqual(rect.params["p2"] as? [Double], [5, 9])
        r.cursor = SIMD2(5, 9)
        XCTAssertEqual(r.preview(on: SketchInfo()).first?.count, 5, "a closed rectangle")

        var e = SketchDrawing(tool: .edgePolygon, anchor: SIMD2(20, 0))
        e.sides = 6
        XCTAssertFalse(e.wantsMore(after: SIMD2(30, 0)), "two taps: one edge")
        let poly = try XCTUnwrap(e.command(to: SIMD2(30, 0)))
        XCTAssertEqual(poly.name, "sketch.polygon.edge")
        XCTAssertEqual(poly.params["p0"] as? [Double], [20, 0]); XCTAssertEqual(poly.params["p1"] as? [Double], [30, 0])
        XCTAssertEqual(poly.params["sides"] as? Int, 6)
        e.cursor = SIMD2(30, 0)
        let ring = try XCTUnwrap(e.preview(on: SketchInfo()).first)
        XCTAssertEqual(ring.count, 7)
        XCTAssertEqual(ring.map(\.y).max() ?? 0, 10 * 3.0.squareRoot(), accuracy: 1e-9, "built to the edge's left, as the engine does")

        var c = SketchDrawing(tool: .conic, anchor: SIMD2(40, 0))
        XCTAssertTrue(c.wantsMore(after: SIMD2(50, 0)))
        c.through = [SIMD2(50, 0)]
        let conic = try XCTUnwrap(c.command(to: SIMD2(45, 8)))
        XCTAssertEqual(conic.name, "sketch.conic")
        XCTAssertEqual(conic.params["start"] as? [Double], [40, 0]); XCTAssertEqual(conic.params["end"] as? [Double], [50, 0])
        XCTAssertEqual(conic.params["apex"] as? [Double], [45, 8]); XCTAssertEqual(conic.params["rho"] as? Double, 0.5)
        c.cursor = SIMD2(45, 8)
        let curve = try XCTUnwrap(c.preview(on: SketchInfo()).first)
        XCTAssertEqual(curve.map(\.y).max() ?? 0, 4, accuracy: 0.01, "a parabola peaks half way to its apex")
    }

    /// A spline takes every tap until Done (open) or a tap on its first point (closed); text
    /// is one tap, with the panel's words and height.
    func testSplineAndText() throws {
        var d = SketchDrawing(tool: .spline, anchor: SIMD2(0, 0))
        XCTAssertTrue(d.wantsMore(after: SIMD2(10, 5)), "a spline goes on")
        d.through = [SIMD2(10, 5)]
        XCTAssertTrue(d.wantsMore(after: SIMD2(20, 0)))
        XCTAssertNil(d.command(to: SIMD2(20, 0)), "taps do not finish it")
        d.through.append(SIMD2(20, 0))
        let open = try XCTUnwrap(d.spline(closed: false))
        XCTAssertEqual(open.name, "sketch.spline.fit_point")
        XCTAssertEqual(open.params["points"] as? [[Double]], [[0, 0], [10, 5], [20, 0]])
        XCTAssertEqual(open.params["periodic"] as? Bool, false)
        XCTAssertEqual(try XCTUnwrap(d.spline(closed: true)).params["periodic"] as? Bool, true)
        d.through = []
        XCTAssertNil(d.spline(closed: false), "two points at least")
        d.through = [SIMD2(5, 5)]
        XCTAssertNil(d.spline(closed: true), "a closed one takes three")
        d.cursor = SIMD2(9, 9)
        XCTAssertFalse(d.preview(on: SketchInfo()).isEmpty)

        var t = SketchDrawing(tool: .text, anchor: SIMD2(3, 4))
        t.text = "TRIGON"; t.textHeight = 6
        let text = try XCTUnwrap(t.command(to: SIMD2(3, 4)))
        XCTAssertEqual(text.name, "sketch.text"); XCTAssertEqual(text.params["text"] as? String, "TRIGON")
        XCTAssertEqual(text.params["at"] as? [Double], [3, 4]); XCTAssertEqual(text.params["height"] as? Double, 6)
        t.text = "  "
        XCTAssertNil(t.command(to: SIMD2(3, 4)), "no words, no text")
        XCTAssertTrue(SketchTool.text.isOneTap && SketchTool.point.isOneTap && !SketchTool.spline.isOneTap)
    }

    /// The selected curves patterned: a row along the sketch's X at the spacing, or round its
    /// origin; at least two copies, and something selected.
    func testSketchPatterns() throws {
        var p = SketchPattern(kind: .rectangular, count: 4, spacing: 10)
        var c = try XCTUnwrap(p.command(["c1", "c2"]))
        XCTAssertEqual(c.0, "sketch.pattern.rectangular")
        XCTAssertEqual(c.1["entities"] as? [String], ["c1", "c2"]); XCTAssertEqual(c.1["count"] as? Int, 4)
        XCTAssertEqual(c.1["spacing"] as? Double, 10)
        p.kind = .circular; p.count = 6
        c = try XCTUnwrap(p.command(["c1"]))
        XCTAssertEqual(c.0, "sketch.pattern.circular")
        XCTAssertEqual(c.1["center"] as? [Double], [0, 0]); XCTAssertEqual(c.1["count"] as? Int, 6); XCTAssertEqual(c.1["angle"] as? Double, 360)
        XCTAssertNil(p.command([]), "nothing selected")
        p.count = 1
        XCTAssertNil(p.command(["c1"]), "one is no pattern")
    }

    /// A tangent arc starts from the end of a line or arc tapped first (its point named as the
    /// engine names it) and ends at the second tap; with no curve end there, nothing.
    func testTangentArcStartsFromACurveEnd() throws {
        var s = SketchInfo()
        s.curves = [SketchInfo.Curve(points: [SIMD3(0, 0, 0), SIMD3(20, 0, 0)], construction: false, reference: false, id: "l1", kind: "line"),
                    SketchInfo.Curve(points: [SIMD3(0, 5, 0), SIMD3(5, 5, 0)], construction: false, reference: false, id: "c1", kind: "circle")]
        XCTAssertEqual(s.end(near: SIMD2(20, 0), within: 0.5), "l1.end")
        XCTAssertEqual(s.end(near: SIMD2(0.2, 0.1), within: 0.5), "l1.start")
        XCTAssertNil(s.end(near: SIMD2(10, 0), within: 0.5), "the middle of a line is no end")
        XCTAssertNil(s.end(near: SIMD2(5, 5), within: 0.5), "a circle has no ends")
        let d = SketchDrawing(tool: .tangentArc, anchor: SIMD2(20, 0))
        XCTAssertNil(d.command(to: SIMD2(30, 10)), "it needs the sketch to find its start")
        let c = try XCTUnwrap(d.tangentArc(to: SIMD2(30, 10), on: s))
        XCTAssertEqual(c.name, "sketch.arc.tangent"); XCTAssertEqual(c.params["start"] as? String, "l1.end")
        XCTAssertEqual(c.params["end"] as? [Double], [30, 10])
        XCTAssertNil(SketchDrawing(tool: .tangentArc, anchor: SIMD2(10, 0)).tangentArc(to: SIMD2(30, 10), on: s))
    }

    /// The selected curves moved (by X, Y and a turn about the origin), copied there, or
    /// scaled about the origin; nothing for nothing selected or a factor that is no size.
    func testSketchTransforms() throws {
        var t = SketchTransform(dx: 10, dy: -5, angle: 30, factor: 2)
        var c = try XCTUnwrap(t.move(["c1"], copy: false))
        XCTAssertEqual(c.0, "sketch.move"); XCTAssertEqual(c.1["entities"] as? [String], ["c1"])
        XCTAssertEqual(c.1["translate"] as? [Double], [10, -5]); XCTAssertEqual(c.1["angle"] as? Double, 30)
        XCTAssertEqual(c.1["center"] as? [Double], [0, 0]); XCTAssertEqual(c.1["copy"] as? Bool, false)
        XCTAssertEqual(try XCTUnwrap(t.move(["c1"], copy: true)).1["copy"] as? Bool, true)
        c = try XCTUnwrap(t.scale(["c1", "l2"]))
        XCTAssertEqual(c.0, "sketch.scale"); XCTAssertEqual(c.1["base"] as? [Double], [0, 0]); XCTAssertEqual(c.1["factor"] as? Double, 2)
        XCTAssertNil(t.move([], copy: false)); XCTAssertNil(t.scale([]))
        t.factor = 0
        XCTAssertNil(t.scale(["c1"]), "no size")
        t = SketchTransform(dx: 0, dy: 0, angle: 0, factor: 1)
        XCTAssertNil(t.move(["c1"], copy: false), "a move by nothing")
        XCTAssertNil(t.scale(["c1"]), "a scale by one")
    }

    /// Turning, scaling and a round pattern go about the point given (the origin unless set).
    func testTransformsAboutAPoint() throws {
        var t = SketchTransform(dx: 0, dy: 0, angle: 90, factor: 3)
        t.pivot = SIMD2(5, -2)
        XCTAssertEqual(try XCTUnwrap(t.move(["c1"], copy: false)).1["center"] as? [Double], [5, -2])
        XCTAssertEqual(try XCTUnwrap(t.scale(["c1"])).1["base"] as? [Double], [5, -2])
        var p = SketchPattern(kind: .circular, count: 6, spacing: 10)
        p.center = SIMD2(10, 10)
        XCTAssertEqual(try XCTUnwrap(p.command(["c1"])).1["center"] as? [Double], [10, 10])
        XCTAssertEqual(SketchTransform().pivot, .zero, "the origin by default")
    }

    /// The Select tool's dimension takes an expression as the Parameters table does: a
    /// parameter or a formula passes through as written, a bare number gets the unit, nothing
    /// typed makes no dimension.
    func testASelectedDimensionTakesAnExpression() throws {
        let line = [(id: "l1", kind: "line")]
        XCTAssertEqual(SketchConstraint.dimension(line, expression: "width / 2")?.1["value"] as? String, "width / 2")
        XCTAssertEqual(SketchConstraint.dimension(line, expression: "12")?.1["value"] as? String, "12 mm")
        XCTAssertEqual(SketchConstraint.dimension([("a", "line"), ("b", "line")], expression: "30", parallel: false)?.1["value"] as? String, "30 deg")
        XCTAssertNil(SketchConstraint.dimension(line, expression: "  "))
    }

    /// The Select tool takes points as well as curves: a tap near a corner picks the corner, and
    /// two points dimension as an aligned, horizontal or vertical distance; a point and a line
    /// their distance apart.
    func testPointsArePickedAndDimensioned() throws {
        let json: [String: Any] = ["active": true, "plane": ["origin": [0, 0, 0], "x": [1, 0, 0], "y": [0, 1, 0]],
                                   "curves": [["id": "l1", "kind": "line", "points": [[0, 0, 0], [10, 0, 0]]]],
                                   "points": [["id": "p1", "at": [0, 0, 0], "local": [0, 0]], ["id": "p2", "at": [10, 0, 0], "local": [10, 0]]]]
        let s = try XCTUnwrap(SketchInfo(json: json))
        let flat = { (q: SIMD3<Double>) -> SIMD2<Double>? in SIMD2(q.x * 10, q.y * 10) }
        XCTAssertEqual(s.point(near: SIMD2(98, 3), radius: 14, project: flat), "p2")
        XCTAssertNil(s.point(near: SIMD2(50, 0), radius: 14, project: flat), "the line's middle is no point")
        XCTAssertEqual(SketchConstraint.dimensionLabel([("p1", "point"), ("p2", "point")])?.0, "Distance")
        let h = try XCTUnwrap(SketchConstraint.dimension([("p1", "point"), ("p2", "point")], expression: "30", axis: "horizontal"))
        XCTAssertEqual(h.1["type"] as? String, "horizontal")
        XCTAssertEqual(h.1["entities"] as? [String], ["p1", "p2"])
        XCTAssertEqual(SketchConstraint.dimension([("p1", "point"), ("p2", "point")], expression: "30")?.1["type"] as? String, "distance")
        XCTAssertEqual(SketchConstraint.dimension([("p1", "point"), ("l1", "line")], expression: "5")?.1["type"] as? String, "auto")
    }

    /// Dragging a point or curve in Select mode picks points first, carries companions, excludes
    /// the dragged point from snap targets, emits coincident snap on drop, and formats ΔX/ΔY.
    func testSketchDragPicksPointsFirstSnapsAndFormatsDelta() throws {
        let json: [String: Any] = [
            "active": true,
            "plane": ["origin": [0, 0, 0], "x": [1, 0, 0], "y": [0, 1, 0]],
            "curves": [
                ["id": "l1", "kind": "line", "points": [[0, 0, 0], [10, 0, 0]]],
                ["id": "l2", "kind": "line", "points": [[20, 5, 0], [30, 5, 0]]],
            ],
            "points": [
                ["id": "p1", "at": [0, 0, 0], "local": [0, 0], "determined": true],
                ["id": "p2", "at": [10, 0, 0], "local": [10, 0], "determined": false],
                ["id": "p3", "at": [20, 5, 0], "local": [20, 5], "determined": false],
            ],
        ]
        let s = try XCTUnwrap(SketchInfo(json: json))
        XCTAssertEqual(s.pointDetermined, [true, false, false])
        let flat = { (q: SIMD3<Double>) -> SIMD2<Double>? in SIMD2(q.x * 10, q.y * 10) }

        // Grabbing near p2 prefers the point over line l1.
        var drag = try XCTUnwrap(SketchDrag.begin(at: SIMD2(9.8, 0.2), screen: SIMD2(98, 2), in: s, selected: ["p2", "l2"], project: flat))
        XCTAssertTrue(drag.isPoint)
        XCTAssertEqual(drag.entity, "p2")
        XCTAssertEqual(drag.with, ["l2"])
        XCTAssertEqual(drag.params(to: SIMD2(15, 4))["to"] as? [Double], [15, 4])

        // Grabbing mid-line grabs the curve l1.
        let lineDrag = try XCTUnwrap(SketchDrag.begin(at: SIMD2(5, 0), screen: SIMD2(50, 0), in: s, selected: [], project: flat))
        XCTAssertFalse(lineDrag.isPoint)
        XCTAssertEqual(lineDrag.entity, "l1")

        // SnapTargets excluding p2 omits p2 (10, 0) and l1, while keeping p3 (20, 5).
        let targets = SnapTargets(s, excludingPointID: "p2")
        XCTAssertFalse(targets.points.contains(SIMD2(10, 0)))
        XCTAssertTrue(targets.points.contains(SIMD2(20, 5)))
        XCTAssertEqual(s.pointID(at: SIMD2(20, 5), excluding: "p2"), "p3")

        // Dropping onto p3 emits a coincident constraint for sketch.drag_end.
        drag.snapPointID = "p3"
        let end = drag.endParams()
        let constraint = try XCTUnwrap(end["constraint"] as? [String: Any])
        XCTAssertEqual(constraint["command"] as? String, "sketch.constraint.coincident")
        XCTAssertEqual((constraint["params"] as? [String: Any])?["b"] as? String, "p3")

        // Live drag label shows ΔX, ΔY or "Fixed" when constraints hold it at reached == 0.
        XCTAssertTrue(drag.liveLabel(to: SIMD2(15, -2), unit: .mm).contains("+5"))
        drag.reached = 0
        XCTAssertEqual(drag.liveLabel(to: SIMD2(15, 0), unit: .mm), "Fixed")

        // Exact point placement builds sketch.move_point.
        let mp = SketchTransform.movePoint("p2", to: SIMD2(12, 8))
        XCTAssertEqual(mp.0, "sketch.move_point")
        XCTAssertEqual(mp.1["to"] as? [Double], [12, 8])
    }
}
