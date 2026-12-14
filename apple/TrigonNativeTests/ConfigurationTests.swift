import XCTest

/// Configurations: the table as the engine gives it, and what the panel sends. trigon-core's
/// `the_apps_configurations_run` runs the same commands.
final class ConfigurationTests: XCTestCase {
    let json: [String: Any] = [
        "active": "Default",
        "columns": ["param:width", "suppress:Fillet1", "joint:Hinge"],
        "rows": [["id": 3, "name": "Default", "values": ["param:width": "40 mm", "suppress:Fillet1": "false"]],
                 ["id": 4, "name": "Large", "values": ["param:width": "80 mm", "suppress:Fillet1": "true"]]],
    ]

    func testTheTableReadsColumnsRowsAndTheActiveRow() throws {
        let t = ConfigTable(json)
        XCTAssertEqual(t.columns.map(\.kind), [.parameter("width"), .suppression("Fillet1"), .other])
        XCTAssertEqual(t.columns.map(\.label), ["width", "Fillet1", "joint:Hinge"])
        XCTAssertEqual(t.rows.map(\.name), ["Default", "Large"])
        XCTAssertEqual(t.activeRow?.id, 3)
        XCTAssertTrue(t.rows[1].suppresses("suppress:Fillet1"))
        XCTAssertFalse(t.rows[0].suppresses("suppress:Fillet1"))
        XCTAssertTrue(ConfigTable([:]).isEmpty)
    }

    func testThePanelSendsWhatTheEngineRuns() throws {
        let t = ConfigTable(json)
        let large = t.rows[1], width = t.columns[0], fillet = t.columns[1]
        var (name, p) = ConfigTable.activate(large)
        XCTAssertEqual(name, "config.activate"); XCTAssertEqual(p["row"] as? String, "Large")

        (name, p) = try XCTUnwrap(ConfigTable.configure(parameters: ["width"], features: ["Fillet1"]))
        XCTAssertEqual(name, "config.configure")
        XCTAssertEqual(p["params"] as? [String], ["width"]); XCTAssertEqual(p["features"] as? [String], ["Fillet1"])
        XCTAssertNil(ConfigTable.configure())

        (name, p) = t.addRow(from: t.activeRow)
        XCTAssertEqual(name, "config.row"); XCTAssertEqual(p["name"] as? String, "Config 3"); XCTAssertEqual(p["from"] as? String, "Default")

        (name, p) = try XCTUnwrap(ConfigTable.set(large, width, to: " 90 mm "))
        XCTAssertEqual(name, "trigon.config_set", "sets the cell, and applies it when the row is active")
        XCTAssertEqual(p["row"] as? String, "Large"); XCTAssertEqual(p["values"] as? [String: String], ["param:width": "90 mm"])
        XCTAssertNil(ConfigTable.set(large, width, to: "80 mm"), "unchanged")
        XCTAssertNil(ConfigTable.set(large, t.columns[2], to: "x"), "not edited here")
        XCTAssertEqual((ConfigTable.set(large, fillet, to: "false")?.1["values"] as? [String: String])?["suppress:Fillet1"], "false")

        XCTAssertEqual(ConfigTable.removeColumn(width)?.1["param"] as? String, "width")
        XCTAssertEqual(ConfigTable.removeColumn(fillet)?.1["feature"] as? String, "Fillet1")
        XCTAssertEqual(ConfigTable.rename(large, to: "Big")?.1["rename"] as? String, "Big")
        XCTAssertNil(ConfigTable.rename(large, to: "Large"))
        XCTAssertEqual(ConfigTable.delete(large).1["delete"] as? Bool, true)
        XCTAssertEqual(ConfigTable.update(large).0, "config.update_from_design")
    }
}
