import XCTest

@MainActor
final class UndoTests: XCTestCase {
    /// A change undone can be redone, and redone undone again, each applying the right side:
    /// the opposite is registered while the undo runs, as UndoManager needs it.
    func testAChangeUndoesAndRedoes() {
        let undo = UndoManager()
        undo.groupsByEvent = false
        var applied: [String] = []
        let tag = { (d: [String: Any]) in applied.append(d["k"] as? String ?? "") }
        let owner = NSObject()
        undo.beginUndoGrouping()
        UndoStep.register(on: undo, target: owner, name: "Appearance", undo: ["k": "back"], redo: ["k": "forward"], apply: tag)
        undo.endUndoGrouping()
        XCTAssertTrue(undo.canUndo)
        XCTAssertEqual(undo.undoActionName, "Appearance")
        undo.undo()
        XCTAssertEqual(applied, ["back"])
        XCTAssertTrue(undo.canRedo, "an undone change can be redone")
        undo.redo()
        XCTAssertEqual(applied, ["back", "forward"])
        XCTAssertTrue(undo.canUndo, "and undone again")
        undo.undo()
        XCTAssertEqual(applied, ["back", "forward", "back"])
    }
}
