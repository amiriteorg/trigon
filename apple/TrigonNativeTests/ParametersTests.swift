import XCTest

final class ParametersTests: XCTestCase {
    /// Rows from `parameters.list`: user parameters first, then the model's, each feature's
    /// under its feature; a user parameter can be deleted only while nothing uses it.
    func testRowsFromTheList() throws {
        let json: [String: Any] = ["parameters": [
            ["name": "d1", "expression": "w", "unit": "mm", "value": 15.0, "source": "feature", "feature": "Box1", "input": "Length", "used_by": [String]()],
            ["name": "w", "expression": "15 mm", "unit": "mm", "value": 15.0, "source": "user", "comment": "width", "used_by": ["d1"]],
            ["name": "spare", "expression": "3", "unit": "", "value": 3.0, "source": "user", "used_by": [String]()],
            ["name": "bad", "expression": "nope", "unit": "mm", "value": 0.0, "source": "user", "error": "unknown name `nope`"],
        ]]
        let rows = Parameter.rows(json)
        XCTAssertEqual(rows.map(\.name), ["w", "spare", "bad", "d1"])
        XCTAssertEqual(rows[0].label, "w")
        XCTAssertEqual(rows[3].label, "Box1 · Length")
        XCTAssertEqual(rows[0].valueText, "15 mm")
        XCTAssertEqual(rows[1].valueText, "3")
        XCTAssertFalse(rows[0].deletable, "used by d1")
        XCTAssertTrue(rows[1].deletable)
        XCTAssertFalse(rows[3].deletable, "a feature's input is not deleted here")
        XCTAssertEqual(rows[2].error, "unknown name `nope`")
        XCTAssertEqual(Parameter.change(rows[3], to: " 2 * w ")?.1["expression"] as? String, "2 * w")
        XCTAssertNil(Parameter.change(rows[3], to: "w"), "unchanged sends nothing")
        XCTAssertNil(Parameter.change(rows[3], to: "  "), "empty sends nothing")
        let add = try XCTUnwrap(Parameter.add(name: "t ", expression: "2 mm"))
        XCTAssertEqual(add.0, "parameters.change")
        XCTAssertEqual(add.1["name"] as? String, "t")
        XCTAssertNil(Parameter.add(name: "", expression: "2"))
    }
}
