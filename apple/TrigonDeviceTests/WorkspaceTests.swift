import MetalKit
import XCTest
@testable import Trigon

final class WorkspaceTests: XCTestCase {
    @MainActor
    func testInterruptedSketchThenBuildAndUndo() async throws {
        let engine = Engine()
        try await engine.execute("sketch.create", ["plane": "XY"])
        let sketch = await engine.sketch()
        let info = try XCTUnwrap(sketch)
        let device = try XCTUnwrap(MTLCreateSystemDefaultDevice())
        let view = TouchViewport(frame: CGRect(x: 0, y: 0, width: 1024, height: 768), device: device)
        let model = ViewportModel()
        view.model = model
        view.isPaused = true
        view.delegate = try XCTUnwrap(model.attach(view))
        XCTAssertTrue(view.isMultipleTouchEnabled)
        model.show(sketch: info)
        model.drawing.tool = .rectangle
        var commands: [(String, [String: Any])] = []
        model.onCommand = { commands.append(($0, $1)) }
        let start = SIMD2<Double>(350, 260)
        let end = SIMD2<Double>(650, 520)
        model.sketchDown(start)
        XCTAssertNotNil(model.drawing.anchor)
        model.sketchCancel()
        XCTAssertNil(model.drawing.anchor)
        XCTAssertTrue(commands.isEmpty)

        model.sketchDown(start)
        model.sketchUp(start, dragged: false)
        let anchor = try XCTUnwrap(model.drawing.anchor)
        model.sketchDown(end)
        model.sketchCancel()
        XCTAssertEqual(model.drawing.anchor, anchor)
        model.sketchDown(end)
        model.sketchUp(end, dragged: false)
        XCTAssertEqual(commands.map { $0.0 }, ["sketch.rectangle.two_point"])
        let (command, params) = try XCTUnwrap(commands.first)
        try await engine.execute(command, params)
        try await engine.execute("sketch.finish")
        try await engine.execute("solid.extrude", ["sketch": info.name, "distance": 5])
        let built = await engine.scene()
        XCTAssertEqual(built.bodies.count, 1)
        try await engine.execute("edit.undo")
        let undone = await engine.scene()
        XCTAssertTrue(undone.bodies.isEmpty)
    }

    func testLinkedPlacementsStopAtGroundedSibling() async throws {
        let source = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString + ".trigon")
        defer { try? FileManager.default.removeItem(at: source) }
        let part = Engine()
        try await part.execute("solid.box", ["name": "Base", "length": 20, "width": 10, "height": 3])
        try await part.save(source, location: source)
        let parent = Engine()
        let insert = try await parent.execute("component.insert_design", ["path": source.path, "structure": true])
        let first = try XCTUnwrap((insert as? [String: Any])?["occurrence"] as? Int)
        let copy = try await parent.execute("occurrence.copy", ["occurrence": first, "translate": [50, 0, 0]])
        let second = try XCTUnwrap((copy as? [String: Any])?["occurrence"] as? Int)
        // The engine grounds the first placement in an empty design. Exercise both actions.
        let initial = await parent.occurrences()
        let base = try XCTUnwrap(initial.first { $0.id == first })
        XCTAssertTrue(base.grounded)
        XCTAssertEqual(initial.first { $0.id == second }?.grounded, false)
        let (release, releaseParams) = base.placementGroundCommand
        try await parent.execute(release, releaseParams)
        let released = await parent.occurrences()
        let free = try XCTUnwrap(released.first { $0.id == first })
        XCTAssertFalse(free.grounded)
        XCTAssertEqual(released.first { $0.id == second }?.grounded, false)
        let (ground, groundParams) = free.placementGroundCommand
        try await parent.execute(ground, groundParams)
        let moved = try await parent.execute("occurrence.move", [
            "occurrence": second, "space": "local", "translate": [-100, 0, 0], "until_contact": ["clearance": 2]
        ])
        let stop = try XCTUnwrap((moved as? [String: Any])?["until_contact"] as? [String: Any])
        XCTAssertEqual(try XCTUnwrap(stop["travel_mm"] as? Double), 28, accuracy: 0.01)
        let after = try await parent.execute("component.list")
        let placements = Occurrence.all(try XCTUnwrap(after as? [String: Any]))
        XCTAssertEqual(placements.first { $0.id == first }?.grounded, true)
        XCTAssertEqual(placements.first { $0.id == second }?.grounded, false)

        // Undo the stop, then use three coarse steps to approach it again from 50 mm.
        try await parent.execute("edit.undo")
        let sibling = try XCTUnwrap(placements.first { $0.id == second })
        var offset = AssemblyPlacement(untilContact: true, clearance: "2")
        let coarse = try XCTUnwrap(AssemblyPlacement.steps(.mm).last)
        for _ in 0..<3 { offset.offsets[0] = try XCTUnwrap(offset.stepped(0, by: -coarse)) }
        let edit = PlacementEdit(source: sibling, action: .move)
        let (command, params) = try XCTUnwrap(edit.command(offset, units: .mm))
        let repeated = try await parent.execute(command, params)
        let again = try XCTUnwrap((repeated as? [String: Any])?["until_contact"] as? [String: Any])
        XCTAssertEqual(try XCTUnwrap(again["travel_mm"] as? Double), 28, accuracy: 0.01)
    }
}
