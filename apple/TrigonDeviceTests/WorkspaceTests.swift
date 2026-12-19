import MetalKit
import XCTest
@testable import Trigon

final class WorkspaceTests: XCTestCase {
    func testBundledFixtureOpensWithAllLinksAfterInstallation() async throws {
        let bundle = try XCTUnwrap(Bundle.main.resourceURL).appendingPathComponent(Examples.bundleFolder)
        let folder = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
        defer { try? FileManager.default.removeItem(at: folder) }
        let installed = Examples.install(from: bundle, to: folder, record: [:])
        XCTAssertEqual(installed.keys.filter { $0.hasPrefix("Fixture ") }.count, 4)
        let path = folder.appendingPathComponent("Fixture Assembly.trigon")
        let engine = Engine()
        try await engine.open(path, location: path)
        let result = try await engine.execute("component.links") as? [String: Any]
        let links = try XCTUnwrap(result?["links"] as? [[String: Any]])
        XCTAssertEqual(links.count, 3)
        XCTAssertTrue(links.allSatisfy { $0["found"] as? Bool == true && $0["changed"] as? Bool == false })
        let scene = await engine.scene()
        XCTAssertEqual(scene.bodies.count, 9)
    }

    func testOfflineFixturePinTurnsAroundItsOwnAxisAndUndoes() async throws {
        let bundle = try XCTUnwrap(Bundle.main.resourceURL).appendingPathComponent(Examples.bundleFolder)
        let url = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString + ".trigon")
        try FileManager.default.copyItem(at: bundle.appendingPathComponent("Fixture Assembly.trigon"), to: url)
        defer { try? FileManager.default.removeItem(at: url) }
        let engine = Engine()
        try await engine.open(url, location: url)
        let initial = await engine.occurrences()
        let pin = try XCTUnwrap(initial.first { $0.origin == SIMD3(38, 18, 0) })
        let edit = PlacementEdit(source: pin, action: .move)
        let (turn, params) = try XCTUnwrap(edit.command(AssemblyPlacement(turnDegrees: 90), units: .mm))
        try await engine.execute(turn, params)
        let turned = await engine.occurrences()
        let selected = try XCTUnwrap(turned.first { $0.id == pin.id })
        let tilt = AssemblyPlacement(turnAxis: 0, turnDegrees: 90, turnInPlacementAxes: true)
        let (move, args) = try XCTUnwrap(PlacementEdit(source: selected, action: .move).command(tilt, units: .mm))
        try await engine.execute(move, args)
        let tilted = await engine.occurrences()
        let result = try XCTUnwrap(tilted.first { $0.id == pin.id })
        let axes = try XCTUnwrap(result.placementAxes)
        XCTAssertEqual(axes[2].x, 1, accuracy: 1e-9)
        XCTAssertEqual(axes[0].y, 1, accuracy: 1e-9)
        XCTAssertEqual(result.origin, pin.origin)
        XCTAssertEqual(tilted.filter { $0.id != pin.id }, initial.filter { $0.id != pin.id })
        try await engine.execute("edit.undo")
        let undone = await engine.occurrences()
        XCTAssertEqual(undone, turned)
    }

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

    func testRotateLinkedCopyOfflineAboutItsOwnOriginAndUndo() async throws {
        let source = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString + ".trigon")
        defer { try? FileManager.default.removeItem(at: source) }
        let part = Engine()
        try await part.execute("solid.box", ["length": 20, "width": 10, "height": 3])
        try await part.save(source, location: source)
        let parent = Engine()
        let inserted = try await parent.execute("component.insert_design", ["path": source.path, "structure": true])
        let first = try XCTUnwrap((inserted as? [String: Any])?["occurrence"] as? Int)
        let copy = try await parent.execute("occurrence.copy", ["occurrence": first, "translate": [50, 7, 0]])
        let second = try XCTUnwrap((copy as? [String: Any])?["occurrence"] as? Int)
        try FileManager.default.removeItem(at: source)
        func transform(_ id: Int) async throws -> [[Double]] {
            let list = try await parent.execute("component.list") as? [String: Any]
            let root = (list?["components"] as? [[String: Any]])?.first
            let children = try XCTUnwrap(root?["children"] as? [[String: Any]])
            return try XCTUnwrap(children.first { $0["id"] as? Int == id }?["transform"] as? [[Double]])
        }
        let fixed = try await transform(first)
        let before = try await transform(second)
        let placements = await parent.occurrences()
        let target = try XCTUnwrap(placements.first { $0.id == second })
        let edit = PlacementEdit(source: target, action: .move)
        let reference = try XCTUnwrap(placements.first { $0.id == first })
        var spacing = AssemblyPlacement()
        spacing.space(.halfway, toward: reference, from: target, units: .mm)
        let (duplicate, midpoint) = try XCTUnwrap(spacing.duplicate(target, units: .mm))
        let placed = try await parent.execute(duplicate, midpoint)
        let middleID = try XCTUnwrap((placed as? [String: Any])?["occurrence"] as? Int)
        let middle = try await transform(middleID)
        XCTAssertEqual(middle[3], [25, 3.5, 0, 1])
        let trio = await parent.occurrences()
        XCTAssertEqual(trio.first { $0.id == middleID }?.component, target.component)
        try await parent.execute("edit.undo")
        let remaining = await parent.occurrences()
        XCTAssertEqual(remaining, placements)

        let orbit = AssemblyPlacement(offsets: ["3", "0", "0"], turnDegrees: 90, pivotReference: reference)
        let (rotate, around) = try XCTUnwrap(edit.command(orbit, units: .mm))
        try await parent.execute(rotate, around)
        let swung = try await transform(second)
        XCTAssertEqual(swung[3][0], -4, accuracy: 1e-9)
        XCTAssertEqual(swung[3][1], 50, accuracy: 1e-9)
        let pivot = try await transform(first)
        XCTAssertEqual(pivot, fixed)
        try await parent.execute("edit.undo")
        let afterOrbitUndo = try await transform(second)
        XCTAssertEqual(afterOrbitUndo, before)

        var aligned = AssemblyPlacement()
        aligned.align(along: 0, with: reference, for: target, units: .mm)
        let (align, shift) = try XCTUnwrap(edit.command(aligned, units: .mm))
        try await parent.execute(align, shift)
        let inLine = try await transform(second)
        XCTAssertEqual(inLine[3], [50, 0, 0, 1])
        let afterAlignment = try await transform(first)
        XCTAssertEqual(afterAlignment, fixed)
        try await parent.execute("edit.undo")
        let unaligned = try await transform(second)
        XCTAssertEqual(unaligned, before)

        var custom = AssemblyPlacement(turnDegrees: nil, customDegrees: "-22.5")
        custom.setAbsolute(true, for: target, units: .mm)
        custom.offsets[0] = "80"
        let (move, args) = try XCTUnwrap(edit.command(custom, units: .mm))
        try await parent.execute(move, args)
        let angled = try await transform(second)
        XCTAssertEqual(angled[0][0], cos(.pi / 8), accuracy: 1e-9)
        XCTAssertEqual(angled[0][1], -sin(.pi / 8), accuracy: 1e-9)
        XCTAssertEqual(angled[3][0], 80, accuracy: 1e-9)
        XCTAssertEqual(angled[3][1], 7, accuracy: 1e-9)
        let original = try await transform(first)
        XCTAssertEqual(original, fixed)
        try await parent.execute("edit.undo")
        let reset = try await transform(second)
        XCTAssertEqual(reset, before)

        let (command, params) = try XCTUnwrap(edit.command(AssemblyPlacement(turnDegrees: 90), units: .inch))
        try await parent.execute(command, params)
        let turned = try await transform(second)
        XCTAssertEqual(turned[0][0], 0, accuracy: 1e-9)
        XCTAssertEqual(turned[0][1], 1, accuracy: 1e-9)
        for i in 0..<3 { XCTAssertEqual(turned[3][i], before[3][i], accuracy: 1e-9) }
        let unchanged = try await transform(first)
        XCTAssertEqual(unchanged, fixed)
        try await parent.execute("edit.undo")
        let restored = try await transform(second)
        XCTAssertEqual(restored, before)

        try await parent.execute("edit.redo")
        let assembly = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString + ".trigon")
        defer { try? FileManager.default.removeItem(at: assembly) }
        try await parent.save(assembly, location: assembly)
        try await parent.open(assembly, location: assembly)
        let reopened = try await transform(second)
        XCTAssertEqual(reopened, turned)

        // A quarter turn takes placement X to parent Y, even with the source offline.
        let loaded = await parent.occurrences()
        let rotated = try XCTUnwrap(loaded.first { $0.id == second })
        let local = AssemblyPlacement(offsets: ["12", "0", "0"], usePlacementAxes: true)
        let localEdit = PlacementEdit(source: rotated, action: .move)
        let (slide, translation) = try XCTUnwrap(localEdit.command(local, units: .mm))
        try await parent.execute(slide, translation)
        let shifted = try await transform(second)
        XCTAssertEqual(shifted[3][0], 50, accuracy: 1e-9)
        XCTAssertEqual(shifted[3][1], 19, accuracy: 1e-9)
        let stationary = try await transform(first)
        XCTAssertEqual(stationary, fixed)
        try await parent.execute("edit.undo")
        let unshifted = try await transform(second)
        XCTAssertEqual(unshifted, turned)

        let longer = Engine()
        try await longer.execute("solid.box", ["length": 30, "width": 10, "height": 3])
        try await longer.save(source, location: source)
        let component = try XCTUnwrap(target.component)
        let update = try await parent.execute("component.update_links", ["component": component])
        XCTAssertEqual(((update as? [String: Any])?["updated"] as? [String])?.count, 1)
        let refreshed = try await transform(second)
        let sibling = try await transform(first)
        XCTAssertEqual(refreshed, turned)
        XCTAssertEqual(sibling, fixed)
    }

    func testAbsoluteLinkedCopyAndContactOffline() async throws {
        let source = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString + ".trigon")
        defer { try? FileManager.default.removeItem(at: source) }
        let part = Engine()
        try await part.execute("solid.box", ["length": 20, "width": 10, "height": 3])
        try await part.save(source, location: source)
        let parent = Engine()
        try await parent.execute("component.insert_design", ["path": source.path, "structure": true, "translate": [10, 7, -3]])
        try FileManager.default.removeItem(at: source)
        let initial = await parent.occurrences()
        let base = try XCTUnwrap(initial.first)
        XCTAssertEqual(base.origin, SIMD3(10, 7, -3))

        var position = AssemblyPlacement()
        position.setAbsolute(true, for: base, units: .cm)
        position.offsets[0] = "6"
        let duplicate = PlacementEdit(source: base, action: .duplicate)
        let (command, args) = try XCTUnwrap(duplicate.command(position, units: .cm))
        try await parent.execute(command, args)
        let pair = await parent.occurrences()
        let copy = try XCTUnwrap(pair.first { $0.id != base.id })
        XCTAssertEqual(copy.origin, SIMD3(60, 7, -3))
        XCTAssertEqual(copy.component, base.component)

        var destination = AssemblyPlacement(untilContact: true, clearance: "2")
        destination.setAbsolute(true, for: copy, units: .mm)
        destination.offsets[0] = "0"
        let move = PlacementEdit(source: copy, action: .move)
        let (name, params) = try XCTUnwrap(move.command(destination, units: .mm))
        try await parent.execute(name, params)
        let moved = await parent.occurrences()
        let stop = try XCTUnwrap(moved.first { $0.id == copy.id }?.origin)
        XCTAssertEqual(stop.x, 32, accuracy: 0.01)
        XCTAssertEqual(stop.y, 7)
        XCTAssertEqual(stop.z, -3)
        XCTAssertEqual(moved.first { $0.id == base.id }, base)
        try await parent.execute("edit.undo")
        let restored = await parent.occurrences()
        XCTAssertEqual(restored, pair)

        // Match only the sibling's X coordinate, leaving a separate row along Y.
        var aligned = AssemblyPlacement(offsets: ["0", "2", "0"])
        aligned.match(0, of: base, for: copy, units: .cm)
        let (align, coordinates) = try XCTUnwrap(move.command(aligned, units: .cm))
        try await parent.execute(align, coordinates)
        let matched = await parent.occurrences()
        XCTAssertEqual(matched.first { $0.id == copy.id }?.origin, SIMD3(10, 27, -3))
        XCTAssertEqual(matched.first { $0.id == base.id }, base)
        try await parent.execute("edit.undo")
        let unaligned = await parent.occurrences()
        XCTAssertEqual(unaligned, pair)
    }
}
