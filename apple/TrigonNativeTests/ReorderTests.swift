import XCTest

/// A history chip dragged onto another moves the feature there: the drag carries the feature's
/// name, and the drop asks the engine to put it at that position; anything else, or a drop
/// back on itself, does nothing.
final class ReorderTests: XCTestCase {
    func testADraggedChipMovesTheFeature() throws {
        let payload = FeatureAction.dragPayload("Fillet1")
        let (command, params) = try XCTUnwrap(FeatureAction.reorder(dropped: payload, onto: 1, from: 3, count: 5))
        XCTAssertEqual(command, "timeline.reorder")
        XCTAssertEqual(params["feature"] as? String, "Fillet1")
        XCTAssertEqual(params["position"] as? Int, 1)
        XCTAssertNil(FeatureAction.reorder(dropped: payload, onto: 3, from: 3, count: 5), "dropped on itself")
        XCTAssertNil(FeatureAction.reorder(dropped: "Fillet1", onto: 1, from: 3, count: 5), "not a feature dragged from the history")
        XCTAssertNil(FeatureAction.reorder(dropped: payload, onto: 9, from: 3, count: 5), "past the end")
    }
}
