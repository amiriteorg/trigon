import XCTest

/// The Undo and Redo buttons list what each step is, latest first: the first undoes one step,
/// the next goes back to before an older one, saying how many steps that is.
final class UndoMenuTests: XCTestCase {
    func testStepsAreNamed() {
        let items = UndoMenu.items(["Fillet", "Box"], verb: "Undo")
        XCTAssertEqual(items.map(\.title), ["Undo Fillet", "Undo Box (2 steps)"])
        XCTAssertEqual(items.map(\.steps), [1, 2])
        XCTAssertEqual(UndoMenu.items(["Fillet"], verb: "Redo").map(\.title), ["Redo Fillet"])
        XCTAssertTrue(UndoMenu.items([], verb: "Undo").isEmpty)
        XCTAssertEqual(UndoMenu.items(Array(repeating: "Box", count: 30), verb: "Undo").count, 10, "the latest ten")
    }
}
