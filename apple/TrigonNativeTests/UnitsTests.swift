import XCTest

/// A design shown in other units: lengths are shown and typed in them, while everything sent to
/// the engine stays in millimetres (or carries its unit).
final class UnitsTests: XCTestCase {
    func testAUnitConvertsAndFormats() {
        XCTAssertEqual(LengthUnit.inch.shown(25.4), 1, accuracy: 1e-12)
        XCTAssertEqual(LengthUnit.cm.millimetres(2.5), 25, accuracy: 1e-12)
        XCTAssertEqual(LengthUnit.mm.format(12.345), "12.35 mm")
        XCTAssertEqual(LengthUnit.inch.format(25.4), "1 in")
        XCTAssertEqual(LengthUnit.m.format(1500), "1.5 m")
        XCTAssertEqual(LengthUnit(engine: "in"), .inch)
        XCTAssertEqual(LengthUnit(engine: "nonsense"), .mm)
    }

    /// A dialog's length field shows and takes the unit; what it keeps (and sends) is mm.
    /// Other fields (an angle, a count) are as typed.
    func testADialogsLengthsAreShownInTheUnit() {
        var d = CommandDialog(.box)
        d.values["Length"] = 25.4
        XCTAssertEqual(d.shown("Length", in: .inch), 1, accuracy: 1e-12)
        d.setShown("Length", 2, in: .inch)
        XCTAssertEqual(d.values["Length"] ?? 0, 50.8, accuracy: 1e-12)
        var pattern = CommandDialog(.pattern)
        pattern.setShown("Count", 6, in: .inch)
        XCTAssertEqual(pattern.values["Count"], 6, "a count is not a length")
        XCTAssertEqual(CommandDialog.unitLabel("mm", in: .inch), "in")
        XCTAssertEqual(CommandDialog.unitLabel("deg", in: .inch), "deg")
    }

    /// A dialog's lengths start at round values in the units shown (40 mm is 1.5 in, not
    /// 1.574803); in mm they are the command's own.
    func testDefaultLengthsAreRoundInTheUnitShown() {
        XCTAssertEqual(LengthUnit.inch.round(40), 38.1, accuracy: 1e-9)
        XCTAssertEqual(LengthUnit.mm.round(40), 40)
        XCTAssertEqual(LengthUnit.cm.round(43), 45, accuracy: 1e-9)
        XCTAssertEqual(LengthUnit.inch.round(0.5), 0.5, "a length under a step keeps its size")
        let d = CommandDialog(.box, unit: .inch)
        XCTAssertEqual(d.shown("Length", in: .inch), 1.5, accuracy: 1e-9)
        XCTAssertEqual(CommandDialog(.box, unit: .mm).values["Length"], 40)
    }

    /// A number typed for a sketch dimension is in the units shown; a formula passes through.
    func testTypedDimensionsAreInTheUnitShown() throws {
        let line = [(id: "c1", kind: "line")]
        let typed = try XCTUnwrap(SketchConstraint.dimension(line, expression: "2", unit: .inch))
        XCTAssertEqual(typed.1["value"] as? String, "2 in")
        let mark = ConstraintMark(id: "d1", kind: "distance", anchors: [], value: 10, param: "d1")
        XCTAssertEqual(mark.edit("3", unit: .cm)?.1["expression"] as? String, "3 cm")
        let angle = ConstraintMark(id: "d2", kind: "angle", anchors: [], value: 30, param: "d2")
        XCTAssertEqual(angle.edit("45", unit: .cm)?.1["expression"] as? String, "45 deg")
    }

    /// Measurements read in the unit shown.
    func testMeasurementsReadInTheUnitShown() {
        let rows = Measurement.rows(["distance_mm": 25.0], unit: .cm)
        XCTAssertEqual(rows.first?.1, "2.500 cm")
        let body = Measurement.rows(["bodies": [["name": "Body1", "volume_mm3": 1000.0, "area_mm2": 600.0]]], unit: .cm)
        XCTAssertEqual(body.first { $0.0 == "Body1 volume" }?.1, "1.0 cm³")
        XCTAssertEqual(body.first { $0.0 == "Body1 area" }?.1, "6.0 cm²")
        XCTAssertEqual(Measurement.rows(["distance_mm": 25.0], unit: .mm).first?.1, "25.000 mm", "mm reads as before")
    }

    /// The feature inspector shows a plain length in the unit shown, and a bare number typed
    /// there is in that unit; an expression with parameters, or another kind of value, is left as
    /// the engine wrote it.
    func testTheInspectorShowsAndTakesTheUnitShown() {
        XCTAssertEqual(LengthUnit.inch.inspected("25.4", unit: "mm").expression, "1")
        XCTAssertEqual(LengthUnit.inch.inspected("25.4", unit: "mm").unit, "in")
        XCTAssertEqual(LengthUnit.cm.inspected("12 mm", unit: "mm").expression, "1.2")
        XCTAssertEqual(LengthUnit.mm.inspected("2 in", unit: "mm").expression, "50.8", "a length typed in another unit")
        XCTAssertEqual(LengthUnit.mm.inspected("10", unit: "mm").expression, "10", "mm reads as before")
        let formula = LengthUnit.inch.inspected("width * 2", unit: "mm")
        XCTAssertEqual(formula.expression, "width * 2")
        XCTAssertEqual(formula.unit, "mm", "a formula's value is still in mm")
        XCTAssertEqual(LengthUnit.inch.inspected("30", unit: "deg").expression, "30")
        XCTAssertEqual(LengthUnit.inch.typed("2", unit: "mm"), "2 in")
        XCTAssertEqual(LengthUnit.inch.typed("width * 2", unit: "mm"), "width * 2")
        XCTAssertEqual(LengthUnit.inch.typed("45", unit: "deg"), "45")
        XCTAssertEqual(LengthUnit.mm.typed("5", unit: "mm"), "5 mm")
    }

    /// A study's displacement reads in the unit shown.
    func testDisplacementReadsInTheUnitShown() {
        XCTAssertEqual(LengthUnit.inch.figures(0.254), "0.0100 in")
        XCTAssertEqual(LengthUnit.mm.figures(0.0123), "0.0123 mm")
    }
}
