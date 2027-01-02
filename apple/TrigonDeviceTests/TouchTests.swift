import MetalKit
import XCTest
@testable import Trigon

/// Feed the same UIKit callbacks as a quick drag with no intermediate move event.
private final class SampleTouch: UITouch {
    var point = CGPoint.zero
    var input: UITouch.TouchType = .direct
    override var type: UITouch.TouchType { input }
    override func preciseLocation(in view: UIView?) -> CGPoint { point }
}

final class TouchTests: XCTestCase {
    @MainActor
    func testBackOnePointKeepsEarlierSketchPointsWithoutAnEngineEdit() {
        let model = ViewportModel()
        model.onCommand = { name, _ in XCTFail("Unexpected command \(name)") }
        model.show(sketch: SketchInfo())
        model.drawing.tool = .spline
        model.drawing.anchor = .zero
        model.drawing.through = [SIMD2(1, 2), SIMD2(3, 4)]
        model.drawing.cursor = SIMD2(5, 6)
        model.backOnePoint()
        XCTAssertEqual(model.drawing.through, [SIMD2(1, 2)])
        XCTAssertNil(model.drawing.cursor)
        model.backOnePoint()
        XCTAssertEqual(model.drawing.anchor, .zero)
        model.backOnePoint()
        XCTAssertFalse(model.drawing.hasDraftPoint)
        var spatial = SketchInfo()
        spatial.threeD = true
        model.show(sketch: spatial)
        model.drawing.tool = .spline3d
        model.drawing.points3 = [.zero, SIMD3(1, 2, 3)]
        model.backOnePoint()
        XCTAssertEqual(model.drawing.points3, [.zero])
        model.backOnePoint()
        model.backOnePoint()
        XCTAssertFalse(model.drawing.hasDraftPoint)
    }

    @MainActor
    func testEndOnPullFollowsVerticalTravelAndReturnsToStart() throws {
        let view = TouchViewport(frame: CGRect(x: 0, y: 0, width: 1024, height: 768),
                                 device: try XCTUnwrap(MTLCreateSystemDefaultDevice()))
        let model = ViewportModel()
        view.model = model
        view.isPaused = true
        let renderer = try XCTUnwrap(model.attach(view))
        view.delegate = renderer
        model.setCamera(.looking(at: .zero, distance: 200))
        let cam = renderer.camera
        for input in [UITouch.TouchType.direct, .pencil] {
            let handle = PullHandle(base: cam.focus, normal: cam.back, distance: 10)
            model.pullHandle = handle
            let tip = try XCTUnwrap(cam.project(handle.tip, size: model.size))
            let touch = SampleTouch()
            touch.input = input
            touch.point = CGPoint(x: tip.x, y: tip.y)
            view.touchesBegan([touch], with: nil)
            touch.point.y -= 40
            view.touchesMoved([touch], with: nil)
            let depth = try XCTUnwrap(model.pullHandle).distance
            XCTAssertGreaterThan(depth, 10)
            XCTAssertLessThan(depth, 20)
            touch.point.x += 40
            view.touchesMoved([touch], with: nil)
            XCTAssertEqual(try XCTUnwrap(model.pullHandle).distance, depth)
            touch.point.y += 40
            view.touchesEnded([touch], with: nil)
            XCTAssertEqual(try XCTUnwrap(model.pullHandle).distance, 10, accuracy: 1e-8)
        }
    }

    @MainActor
    func testFingerContactDoesNotCancelAPencilRectangle() throws {
        let view = TouchViewport(frame: CGRect(x: 0, y: 0, width: 1024, height: 768),
                                 device: try XCTUnwrap(MTLCreateSystemDefaultDevice()))
        let model = ViewportModel()
        view.model = model
        view.isPaused = true
        view.delegate = try XCTUnwrap(model.attach(view))
        model.show(sketch: SketchInfo())
        model.drawing.tool = .rectangle
        var commands: [String] = []
        model.onCommand = { name, _ in commands.append(name) }
        for simultaneous in [false, true] {
            let pencil = SampleTouch(), finger = SampleTouch()
            pencil.input = .pencil
            pencil.point = CGPoint(x: 300, y: 250)
            finger.point = CGPoint(x: 800, y: 600)
            view.touchesBegan(simultaneous ? [pencil, finger] : [pencil], with: nil)
            pencil.point.x += 120
            view.touchesMoved([pencil], with: nil)
            if !simultaneous { view.touchesBegan([finger], with: nil) }
            XCTAssertFalse(model.navigation.isGrabbing)
            pencil.point.y += 150
            view.touchesEnded([pencil], with: nil)
            view.touchesEnded([finger], with: nil)
        }
        XCTAssertEqual(commands, ["sketch.rectangle.two_point", "sketch.rectangle.two_point"])
        XCTAssertNil(model.drawing.anchor)
    }

    @MainActor
    func testFingerCancellationLeavesPencilPullActive() throws {
        let view = TouchViewport(frame: CGRect(x: 0, y: 0, width: 1024, height: 768),
                                 device: try XCTUnwrap(MTLCreateSystemDefaultDevice()))
        let model = ViewportModel()
        view.model = model
        view.isPaused = true
        let renderer = try XCTUnwrap(model.attach(view))
        view.delegate = renderer
        let cam = renderer.camera
        let handle = PullHandle(base: cam.focus, normal: cam.right, distance: 6)
        model.pullHandle = handle
        let tip = try XCTUnwrap(cam.project(handle.tip, size: model.size))
        let pencil = SampleTouch(), finger = SampleTouch()
        pencil.input = .pencil
        pencil.point = CGPoint(x: tip.x, y: tip.y)
        view.touchesBegan([pencil], with: nil)
        pencil.point.x += 40
        view.touchesMoved([pencil], with: nil)
        let first = try XCTUnwrap(model.pullHandle).distance
        view.touchesBegan([finger], with: nil)
        view.touchesCancelled([finger], with: nil)
        pencil.point.x += 80
        view.touchesEnded([pencil], with: nil)
        XCTAssertGreaterThan(try XCTUnwrap(model.pullHandle).distance, first)
        XCTAssertFalse(model.navigation.isGrabbing)
    }

    @MainActor
    func testPencilPaletteUsesHoverOrCenterAndHonorsDisabledActions() throws {
        let view = TouchViewport(frame: CGRect(x: 0, y: 0, width: 1024, height: 768),
                                 device: try XCTUnwrap(MTLCreateSystemDefaultDevice()))
        let model = ViewportModel()
        view.model = model
        view.isPaused = true
        view.delegate = try XCTUnwrap(model.attach(view))
        XCTAssertTrue(view.interactions.contains { $0 is UIPencilInteraction })
        for action in [UIPencilPreferredAction.ignore, .runSystemShortcut, .showColorPalette, .switchEraser] {
            view.pencilAction(action, at: nil)
            XCTAssertNil(model.ring)
        }
        view.pencilAction(.showContextualPalette, at: CGPoint(x: 350, y: 480))
        XCTAssertEqual(model.ring, SIMD2(350, 480))
        view.pencilAction(.showContextualPalette, at: nil)
        XCTAssertNil(model.ring)
        model.show(sketch: SketchInfo())
        view.pencilAction(.showContextualPalette, at: nil)
        XCTAssertEqual(model.ring, SIMD2(512, 384))
        model.show(sketch: nil)
        XCTAssertNil(model.ring)
        model.pencilCommandsEnabled = false
        view.pencilAction(.showContextualPalette, at: nil)
        XCTAssertNil(model.ring)
    }

    @MainActor
    func testPencilPreviousToolProtectsPartialWorkAndActiveTouches() throws {
        let view = TouchViewport(frame: CGRect(x: 0, y: 0, width: 1024, height: 768),
                                 device: try XCTUnwrap(MTLCreateSystemDefaultDevice()))
        let model = ViewportModel()
        view.model = model
        view.isPaused = true
        view.delegate = try XCTUnwrap(model.attach(view))
        model.show(sketch: SketchInfo())
        model.drawing.tool = .rectangle
        view.pencilAction(.switchPrevious, at: nil)
        XCTAssertEqual(model.drawing.tool, .line)
        view.pencilAction(.switchPrevious, at: nil)
        XCTAssertEqual(model.drawing.tool, .rectangle)
        let finger = SampleTouch()
        finger.point = CGPoint(x: 400, y: 300)
        view.touchesBegan([finger], with: nil)
        view.pencilAction(.showContextualPalette, at: nil)
        XCTAssertNil(model.ring)
        view.touchesEnded([finger], with: nil)
        let anchor = try XCTUnwrap(model.drawing.anchor)
        view.pencilAction(.switchPrevious, at: nil)
        XCTAssertEqual(model.drawing.tool, .rectangle)
        XCTAssertEqual(model.drawing.anchor, anchor)
    }

    @MainActor
    func testLeavingHoverClearsOnlyThePreviewAndKeepsTheNextLineAnchor() throws {
        let view = TouchViewport(frame: CGRect(x: 0, y: 0, width: 1024, height: 768),
                                 device: try XCTUnwrap(MTLCreateSystemDefaultDevice()))
        let model = ViewportModel()
        view.model = model
        view.isPaused = true
        view.delegate = try XCTUnwrap(model.attach(view))
        model.show(sketch: SketchInfo())
        model.drawing.tool = .line
        model.onCommand = { name, _ in XCTFail("Unexpected command \(name)") }
        model.sketchDown(SIMD2(400, 350))
        model.sketchUp(SIMD2(400, 350), dragged: false)
        let anchor = try XCTUnwrap(model.drawing.anchor)
        model.sketchHover(SIMD2(650, 400))
        XCTAssertNotNil(model.drawing.cursor)
        model.hover(nil)
        XCTAssertNil(model.drawing.cursor)
        XCTAssertEqual(model.drawing.anchor, anchor)
    }

    @MainActor
    func testExtraFingerCannotEndAGrabOrPlaceASketchPoint() throws {
        let view = TouchViewport(frame: CGRect(x: 0, y: 0, width: 1024, height: 768),
                                 device: try XCTUnwrap(MTLCreateSystemDefaultDevice()))
        let model = ViewportModel()
        view.model = model
        view.isPaused = true
        view.delegate = try XCTUnwrap(model.attach(view))
        model.show(sketch: SketchInfo())
        model.drawing.tool = .rectangle
        model.onCommand = { name, _ in XCTFail("Unexpected command \(name)") }
        let first = SampleTouch(), second = SampleTouch(), extra = SampleTouch()
        first.point = CGPoint(x: 300, y: 250)
        second.point = CGPoint(x: 660, y: 510)
        view.touchesBegan([first], with: nil)
        view.touchesBegan([second], with: nil)
        view.touchesBegan([extra], with: nil)
        view.touchesCancelled([extra], with: nil)
        XCTAssertTrue(model.navigation.isGrabbing)
        view.touchesEnded([first], with: nil)
        second.point.x += 60
        view.touchesEnded([second], with: nil)
        XCTAssertFalse(model.navigation.isGrabbing)
        XCTAssertFalse(model.navigation.isOrbiting)
        XCTAssertNil(model.drawing.anchor)
    }

    @MainActor
    func testSmallFingerMovementStillSelectsASketchPoint() throws {
        let view = TouchViewport(frame: CGRect(x: 0, y: 0, width: 1024, height: 768),
                                 device: try XCTUnwrap(MTLCreateSystemDefaultDevice()))
        let model = ViewportModel()
        view.model = model
        view.isPaused = true
        let renderer = try XCTUnwrap(model.attach(view))
        view.delegate = renderer
        var sketch = SketchInfo()
        sketch.points = [(.zero, .zero)]
        sketch.pointIDs = ["corner"]
        model.show(sketch: sketch)
        model.drawing.tool = .select
        let p = try XCTUnwrap(renderer.camera.project(.zero, size: model.size))
        let finger = SampleTouch()
        finger.point = CGPoint(x: p.x, y: p.y)
        view.touchesBegan([finger], with: nil)
        finger.point.x += 5
        view.touchesMoved([finger], with: nil)
        view.touchesEnded([finger], with: nil)
        XCTAssertEqual(model.drawing.selected, ["corner"])
    }

    @MainActor
    func testShortPencilStrokeDragsASketchPoint() async throws {
        let view = TouchViewport(frame: CGRect(x: 0, y: 0, width: 1024, height: 768),
                                 device: try XCTUnwrap(MTLCreateSystemDefaultDevice()))
        let model = ViewportModel()
        view.model = model
        view.isPaused = true
        let renderer = try XCTUnwrap(model.attach(view))
        view.delegate = renderer
        var sketch = SketchInfo()
        sketch.points = [(.zero, .zero)]
        sketch.pointIDs = ["corner"]
        model.show(sketch: sketch)
        model.drawing.tool = .select
        let p = try XCTUnwrap(renderer.camera.project(.zero, size: model.size))
        let pencil = SampleTouch()
        pencil.input = .pencil
        let frame = expectation(description: "Pencil drag frame")
        model.onSketchDrag = { params in
            XCTAssertNotEqual(params["to"] as? [Double], [0, 0])
            frame.fulfill()
            return (nil, 1, nil)
        }
        pencil.point = CGPoint(x: p.x, y: p.y)
        view.touchesBegan([pencil], with: nil)
        pencil.point.x += 5
        view.touchesMoved([pencil], with: nil)
        await fulfillment(of: [frame], timeout: 2)
        view.touchesEnded([pencil], with: nil)
        XCTAssertTrue(model.drawing.selected.isEmpty)
    }

    @MainActor
    func testShortPencilPullOnLift() throws {
        let view = TouchViewport(frame: CGRect(x: 0, y: 0, width: 1024, height: 768),
                                 device: try XCTUnwrap(MTLCreateSystemDefaultDevice()))
        let model = ViewportModel()
        view.model = model
        view.isPaused = true
        let renderer = try XCTUnwrap(model.attach(view))
        view.delegate = renderer
        let handle = PullHandle(base: renderer.camera.focus, normal: renderer.camera.right, distance: 5)
        model.pullHandle = handle
        let tip = try XCTUnwrap(renderer.camera.project(handle.tip, size: model.size))
        let pencil = SampleTouch()
        pencil.input = .pencil
        var values: [Double] = []
        model.onPull = { values.append($0) }
        pencil.point = CGPoint(x: tip.x, y: tip.y)
        view.touchesBegan([pencil], with: nil)
        pencil.point.x += 5
        view.touchesEnded([pencil], with: nil)
        XCTAssertGreaterThan(try XCTUnwrap(values.last), 5)
    }

    @MainActor
    func testPencilCircleSmallerThanOneGridStepKeepsPreviewRadius() throws {
        let view = TouchViewport(frame: CGRect(x: 0, y: 0, width: 1024, height: 768),
                                 device: try XCTUnwrap(MTLCreateSystemDefaultDevice()))
        let model = ViewportModel()
        view.model = model
        view.isPaused = true
        let renderer = try XCTUnwrap(model.attach(view))
        view.delegate = renderer
        model.show(sketch: SketchInfo())
        model.drawing.tool = .circle
        let p = try XCTUnwrap(renderer.camera.project(.zero, size: model.size))
        let pencil = SampleTouch()
        pencil.input = .pencil
        var radius: Double?
        model.onCommand = { name, args in
            XCTAssertEqual(name, "sketch.circle.center")
            radius = args["radius"] as? Double
        }
        pencil.point = CGPoint(x: p.x, y: p.y)
        view.touchesBegan([pencil], with: nil)
        let step = model.drawing.step
        pencil.point.x += 3
        pencil.point.y += 3
        view.touchesMoved([pencil], with: nil)
        let preview = simd_distance(try XCTUnwrap(model.drawing.anchor), try XCTUnwrap(model.drawing.cursor))
        XCTAssertGreaterThan(preview, 0)
        XCTAssertLessThan(preview, step)
        view.touchesEnded([pencil], with: nil)
        XCTAssertEqual(try XCTUnwrap(radius), preview, accuracy: 1e-9)
    }

    @MainActor
    func testPencilPullCanFineTuneAGridAlignedDepthInBothDirections() throws {
        let view = TouchViewport(frame: CGRect(x: 0, y: 0, width: 1024, height: 768),
                                 device: try XCTUnwrap(MTLCreateSystemDefaultDevice()))
        let model = ViewportModel()
        view.model = model
        view.isPaused = true
        let renderer = try XCTUnwrap(model.attach(view))
        view.delegate = renderer
        model.setCamera(.looking(at: .zero, distance: 200))
        let cam = renderer.camera
        let handle = PullHandle(base: cam.focus, normal: cam.right, distance: 6)
        model.pullHandle = handle
        let tip = try XCTUnwrap(cam.project(handle.tip, size: model.size))
        let pencil = SampleTouch()
        pencil.input = .pencil
        pencil.point = CGPoint(x: tip.x, y: tip.y)
        view.touchesBegan([pencil], with: nil)
        pencil.point.x += 5
        view.touchesMoved([pencil], with: nil)
        XCTAssertGreaterThan(try XCTUnwrap(model.pullHandle).distance, 6)
        pencil.point.x -= 10
        view.touchesMoved([pencil], with: nil)
        XCTAssertLessThan(try XCTUnwrap(model.pullHandle).distance, 6)
        pencil.point.x += 5
        view.touchesEnded([pencil], with: nil)
        XCTAssertEqual(try XCTUnwrap(model.pullHandle).distance, 6, accuracy: 1e-9)

        // An off-grid start must not jump backwards when snapping resumes.
        let offGrid = PullHandle(base: cam.focus, normal: cam.right, distance: 5.5)
        model.pullHandle = offGrid
        let start = try XCTUnwrap(cam.project(offGrid.tip, size: model.size))
        pencil.point = CGPoint(x: start.x, y: start.y)
        view.touchesBegan([pencil], with: nil)
        pencil.point.x += 7
        view.touchesMoved([pencil], with: nil)
        let fine = try XCTUnwrap(model.pullHandle).distance
        pencil.point.x += 1
        view.touchesEnded([pencil], with: nil)
        XCTAssertGreaterThanOrEqual(try XCTUnwrap(model.pullHandle).distance, fine)
    }

    @MainActor
    func testPencilRectangleInsideOneGridCell() throws {
        let view = TouchViewport(frame: CGRect(x: 0, y: 0, width: 1024, height: 768),
                                 device: try XCTUnwrap(MTLCreateSystemDefaultDevice()))
        let model = ViewportModel()
        view.model = model
        view.isPaused = true
        let renderer = try XCTUnwrap(model.attach(view))
        view.delegate = renderer
        model.show(sketch: SketchInfo())
        model.drawing.tool = .rectangle
        let p = try XCTUnwrap(renderer.camera.project(.zero, size: model.size))
        let pencil = SampleTouch()
        pencil.input = .pencil
        var corner: [Double]?
        model.onCommand = { name, args in
            XCTAssertEqual(name, "sketch.rectangle.two_point")
            corner = args["p1"] as? [Double]
        }
        pencil.point = CGPoint(x: p.x, y: p.y)
        view.touchesBegan([pencil], with: nil)
        pencil.point.x += 3
        pencil.point.y += 3
        view.touchesMoved([pencil], with: nil)
        let preview = try XCTUnwrap(model.drawing.cursor)
        XCTAssertNotEqual(preview.x, 0)
        XCTAssertNotEqual(preview.y, 0)
        view.touchesEnded([pencil], with: nil)
        XCTAssertEqual(corner, [preview.x, preview.y])
    }

    @MainActor
    func testShortPencilMoveAlongArrowOnLift() throws {
        let view = TouchViewport(frame: CGRect(x: 0, y: 0, width: 1024, height: 768),
                                 device: try XCTUnwrap(MTLCreateSystemDefaultDevice()))
        let model = ViewportModel()
        view.model = model
        view.isPaused = true
        let renderer = try XCTUnwrap(model.attach(view))
        view.delegate = renderer
        model.setCamera(.looking(at: .zero, distance: 200))
        let cam = renderer.camera
        model.gizmo = [.init(base: cam.focus, axis: cam.right, value: 7, color: .zero)]
        var value: Double?
        model.onGizmo = { _, next in value = next }
        let pencil = SampleTouch()
        pencil.input = .pencil
        pencil.point = CGPoint(x: 550, y: 384)
        view.touchesBegan([pencil], with: nil)
        pencil.point.x += 5
        view.touchesEnded([pencil], with: nil)
        XCTAssertGreaterThan(try XCTUnwrap(value), 7)
    }

    @MainActor
    func testQuickStrokeUsesLiftPosition() throws {
        let view = TouchViewport(frame: CGRect(x: 0, y: 0, width: 1024, height: 768),
                                 device: try XCTUnwrap(MTLCreateSystemDefaultDevice()))
        let model = ViewportModel()
        view.model = model
        view.isPaused = true
        view.delegate = try XCTUnwrap(model.attach(view))
        model.show(sketch: SketchInfo())
        model.drawing.tool = .rectangle
        var commands: [String] = []
        model.onCommand = { name, _ in commands.append(name) }
        let finger = SampleTouch()
        finger.point = CGPoint(x: 300, y: 250)
        view.touchesBegan([finger], with: nil)
        finger.point = CGPoint(x: 660, y: 510)
        view.touchesEnded([finger], with: nil)
        XCTAssertEqual(commands, ["sketch.rectangle.two_point"])
        XCTAssertNil(model.drawing.anchor)
    }

    @MainActor
    func testPullHandleUsesLiftPosition() throws {
        let view = TouchViewport(frame: CGRect(x: 0, y: 0, width: 1024, height: 768),
                                 device: try XCTUnwrap(MTLCreateSystemDefaultDevice()))
        let model = ViewportModel()
        view.model = model
        view.isPaused = true
        let renderer = try XCTUnwrap(model.attach(view))
        view.delegate = renderer
        let handle = PullHandle(base: renderer.camera.focus, normal: SIMD3(1, 0, 0), distance: 5)
        model.pullHandle = handle
        let tip = try XCTUnwrap(renderer.camera.project(handle.tip, size: model.size))
        XCTAssertFalse(model.hold(tip))
        XCTAssertNil(model.ring)
        var values: [Double] = []
        model.onPull = { values.append($0) }
        let finger = SampleTouch()
        for distance in [5.0, 20, 40] {
            let p = try XCTUnwrap(renderer.camera.project(handle.base + handle.normal * distance, size: model.size))
            finger.point = CGPoint(x: p.x, y: p.y)
            switch distance {
            case 5: view.touchesBegan([finger], with: nil)
            case 20: view.touchesMoved([finger], with: nil)
            default: view.touchesEnded([finger], with: nil)
            }
        }
        XCTAssertEqual(try XCTUnwrap(values.last), 40, accuracy: 0.001)
    }

    @MainActor
    func testMoveUsesTheNearestArrowWhenHitAreasOverlap() throws {
        let view = TouchViewport(frame: CGRect(x: 0, y: 0, width: 1024, height: 768),
                                 device: try XCTUnwrap(MTLCreateSystemDefaultDevice()))
        let model = ViewportModel()
        view.model = model
        view.isPaused = true
        let renderer = try XCTUnwrap(model.attach(view))
        view.delegate = renderer
        let cam = renderer.camera
        model.gizmo = [cam.right, cam.upward].map { .init(base: cam.focus, axis: $0, value: 0, color: .zero) }
        var chosen: Int?
        model.onGizmo = { index, _ in chosen = index }
        let finger = SampleTouch()
        finger.point = CGPoint(x: 512, y: 364)
        view.touchesBegan([finger], with: nil)
        finger.point.y -= 30
        view.touchesEnded([finger], with: nil)
        XCTAssertEqual(chosen, 1)
    }

    @MainActor
    func testSketchCornerFollowsFingerTravelFromEitherSide() async throws {
        let view = TouchViewport(frame: CGRect(x: 0, y: 0, width: 1024, height: 768),
                                 device: try XCTUnwrap(MTLCreateSystemDefaultDevice()))
        let model = ViewportModel()
        view.model = model
        view.isPaused = true
        let renderer = try XCTUnwrap(model.attach(view))
        view.delegate = renderer
        var sketch = SketchInfo()
        sketch.points = [(.zero, .zero)]
        sketch.pointIDs = ["corner"]
        model.show(sketch: sketch)
        model.drawing.tool = .select
        let p = try XCTUnwrap(renderer.camera.project(.zero, size: model.size))
        var targets: [[Double]] = []
        for offset in [-14.0, 14.0] {
            let frame = expectation(description: "Drag frame")
            model.onSketchDrag = { params in
                if let target = params["to"] as? [Double] { targets.append(target) }
                frame.fulfill()
                return (nil, 1, nil)
            }
            let finger = SampleTouch()
            finger.point = CGPoint(x: p.x + offset, y: p.y)
            view.touchesBegan([finger], with: nil)
            finger.point.x += 85
            finger.point.y += 52
            view.touchesMoved([finger], with: nil)
            await fulfillment(of: [frame], timeout: 2)
            view.touchesCancelled([finger], with: nil)
        }
        XCTAssertEqual(targets.count, 2)
        XCTAssertEqual(targets.first, targets.last)
        XCTAssertNotEqual(targets.first, [0, 0])
    }

    @MainActor
    func testSpatialVertexKeepsItsDistanceFromTheFinger() throws {
        let view = TouchViewport(frame: CGRect(x: 0, y: 0, width: 1024, height: 768),
                                 device: try XCTUnwrap(MTLCreateSystemDefaultDevice()))
        let model = ViewportModel()
        view.model = model
        view.isPaused = true
        let renderer = try XCTUnwrap(model.attach(view))
        view.delegate = renderer
        var sketch = SketchInfo()
        sketch.threeD = true
        sketch.wires = [.init(id: "wire", points: [.zero, SIMD3(100, 0, 0)])]
        model.show(sketch: sketch)
        model.drawing.tool = .select
        var target: [Double]?
        model.onCommand = { name, params in
            XCTAssertEqual(name, "sketch.move3d")
            target = params["to"] as? [Double]
        }
        let start = try XCTUnwrap(renderer.camera.project(.zero, size: model.size))
        let finger = SampleTouch()
        finger.point = CGPoint(x: start.x + 14, y: start.y)
        view.touchesBegan([finger], with: nil)
        finger.point.x += 70
        view.touchesEnded([finger], with: nil)
        let xyz = try XCTUnwrap(target)
        let end = try XCTUnwrap(renderer.camera.project(SIMD3(xyz[0], xyz[1], xyz[2]), size: model.size))
        XCTAssertEqual(end.x - start.x, 70, accuracy: 0.001)
        XCTAssertEqual(end.y, start.y, accuracy: 0.001)
    }

    @MainActor
    func testPinchUsesBothLiftPositionsWithoutPlacingASketchPoint() throws {
        let view = TouchViewport(frame: CGRect(x: 0, y: 0, width: 1024, height: 768),
                                 device: try XCTUnwrap(MTLCreateSystemDefaultDevice()))
        let model = ViewportModel()
        view.model = model
        view.isPaused = true
        let renderer = try XCTUnwrap(model.attach(view))
        view.delegate = renderer
        model.show(sketch: SketchInfo())
        model.drawing.tool = .rectangle
        model.onCommand = { name, _ in XCTFail("Unexpected command \(name)") }
        let left = SampleTouch(), right = SampleTouch()
        left.point = CGPoint(x: 412, y: 384)
        right.point = CGPoint(x: 612, y: 384)
        let focus = renderer.camera.focus
        let before = simd_distance(renderer.camera.eye, focus)
        view.touchesBegan([left, right], with: nil)
        left.point.x -= 100
        right.point.x += 100
        view.touchesEnded([left, right], with: nil)
        XCTAssertEqual(simd_distance(renderer.camera.eye, focus), before / 2, accuracy: 0.001)
        XCTAssertNil(model.drawing.anchor)
        XCTAssertFalse(model.navigation.isGrabbing)
    }

    @MainActor
    func testPullingTheShaftPreservesTheInitialDistance() throws {
        let view = TouchViewport(frame: CGRect(x: 0, y: 0, width: 1024, height: 768),
                                 device: try XCTUnwrap(MTLCreateSystemDefaultDevice()))
        let model = ViewportModel()
        view.model = model
        view.isPaused = true
        let renderer = try XCTUnwrap(model.attach(view))
        view.delegate = renderer
        let cam = renderer.camera
        let handle = PullHandle(base: cam.focus, normal: cam.right, distance: 40)
        model.pullHandle = handle
        let finger = SampleTouch()
        for distance in [20.0, 30, 40] {
            let p = try XCTUnwrap(cam.project(handle.base + handle.normal * distance, size: model.size))
            finger.point = CGPoint(x: p.x, y: p.y)
            switch distance {
            case 20: view.touchesBegan([finger], with: nil)
            case 30: view.touchesMoved([finger], with: nil)
            default: view.touchesEnded([finger], with: nil)
            }
        }
        XCTAssertEqual(try XCTUnwrap(model.pullHandle).distance, 60, accuracy: 0.001)
    }

    @MainActor
    func testPencilCanDrawAShortDiagonalInsideOneGridCell() throws {
        let view = TouchViewport(frame: CGRect(x: 0, y: 0, width: 1024, height: 768),
                                 device: try XCTUnwrap(MTLCreateSystemDefaultDevice()))
        let model = ViewportModel()
        view.model = model
        view.isPaused = true
        let renderer = try XCTUnwrap(model.attach(view))
        view.delegate = renderer
        model.show(sketch: SketchInfo())
        model.setCamera(.looking(from: SIMD3(0, 0, 200), at: .zero, up: SIMD3(0, 1, 0), fov: .pi / 6))
        model.drawing.tool = .line
        var points: [[Double]]?
        model.onCommand = { name, args in
            XCTAssertEqual(name, "sketch.line")
            points = args["points"] as? [[Double]]
        }
        let pencil = SampleTouch()
        pencil.input = .pencil
        pencil.point = CGPoint(x: 512, y: 384)
        view.touchesBegan([pencil], with: nil)
        pencil.point = CGPoint(x: 516, y: 381)
        view.touchesMoved([pencil], with: nil)
        let end = try XCTUnwrap(model.drawing.cursor)
        XCTAssertGreaterThan(end.x, 0)
        XCTAssertGreaterThan(end.y, 0)
        view.touchesEnded([pencil], with: nil)
        XCTAssertEqual(points, [[0, 0], [end.x, end.y]])
        XCTAssertEqual(model.drawing.anchor, end)
    }

    @MainActor
    func testPencilTurnsBySingleDegreesAndFingerKeepsFiveDegreeSteps() throws {
        let view = TouchViewport(frame: CGRect(x: 0, y: 0, width: 1024, height: 768),
                                 device: try XCTUnwrap(MTLCreateSystemDefaultDevice()))
        let model = ViewportModel()
        view.model = model
        view.isPaused = true
        let renderer = try XCTUnwrap(model.attach(view))
        view.delegate = renderer
        let cam = renderer.camera
        model.gizmoTurn = .init(centre: cam.focus, value: 10, axis: cam.back)
        var angles: [Double] = []
        model.onGizmoTurn = { angles.append($0) }
        for input in [UITouch.TouchType.pencil, .direct] {
            let touch = SampleTouch()
            touch.input = input
            touch.point = CGPoint(x: 607, y: 384)
            view.touchesBegan([touch], with: nil)
            let a = 4 * Double.pi / 180
            touch.point = CGPoint(x: 512 + 95 * cos(a), y: 384 - 95 * sin(a))
            view.touchesEnded([touch], with: nil)
        }
        XCTAssertEqual(angles, [14, 15])
    }

    @MainActor
    func testRotationRingContinuesPastHalfATurnAndReverses() throws {
        let view = TouchViewport(frame: CGRect(x: 0, y: 0, width: 1024, height: 768),
                                 device: try XCTUnwrap(MTLCreateSystemDefaultDevice()))
        let model = ViewportModel()
        view.model = model
        view.isPaused = true
        let renderer = try XCTUnwrap(model.attach(view))
        view.delegate = renderer
        let cam = renderer.camera
        model.gizmoTurn = .init(centre: cam.focus, value: 10, axis: cam.back)
        var angles: [Double] = []
        model.onGizmoTurn = { angles.append($0) }
        let finger = SampleTouch()
        finger.point = CGPoint(x: 607, y: 384)
        view.touchesBegan([finger], with: nil)
        for degrees in [90.0, 170, 190, 270, 190, 170] {
            let a = degrees * .pi / 180
            finger.point = CGPoint(x: 512 + 95 * cos(a), y: 384 - 95 * sin(a))
            view.touchesMoved([finger], with: nil)
        }
        view.touchesEnded([finger], with: nil)
        XCTAssertEqual(angles, [100, 180, 200, 280, 200, 180])
    }

    @MainActor
    func testCancelledDragIgnoresLateSolverFrame() async throws {
        let view = TouchViewport(frame: CGRect(x: 0, y: 0, width: 1024, height: 768),
                                 device: try XCTUnwrap(MTLCreateSystemDefaultDevice()))
        let model = ViewportModel()
        view.model = model
        view.isPaused = true
        let renderer = try XCTUnwrap(model.attach(view))
        view.delegate = renderer
        var sketch = SketchInfo()
        sketch.name = "Plate"
        sketch.points = [(.zero, .zero)]
        sketch.pointIDs = ["corner"]
        model.show(sketch: sketch)
        model.drawing.tool = .select
        let p = try XCTUnwrap(renderer.camera.project(.zero, size: model.size))
        let first = SampleTouch(), second = SampleTouch()
        let returned = expectation(description: "Solver returned after two-finger grab")
        model.onSketchDrag = { [weak view] _ in
            second.point = CGPoint(x: 180, y: 200)
            view?.touchesBegan([second], with: nil)
            var stale = sketch
            stale.points = [(SIMD3(8, 5, 0), SIMD2(8, 5))]
            DispatchQueue.main.async { returned.fulfill() }
            return (nil, 1, stale)
        }
        first.point = CGPoint(x: p.x, y: p.y)
        view.touchesBegan([first], with: nil)
        first.point.x += 50
        view.touchesMoved([first], with: nil)
        await fulfillment(of: [returned], timeout: 2)
        XCTAssertTrue(model.navigation.isGrabbing)
        XCTAssertEqual(model.sketch?.points.first?.local, .zero)
        view.touchesEnded([first, second], with: nil)
    }

    /// An edge is found where it was touched, all along it: what is rounded or measured there is asked for by that point,
    /// and one somewhere else along the line of sight can be nearer another edge.
    @MainActor
    func testAnEdgeIsPickedWhereItIsTouched() async throws {
        let view = TouchViewport(frame: CGRect(x: 0, y: 0, width: 1024, height: 768),
                                 device: try XCTUnwrap(MTLCreateSystemDefaultDevice()))
        let model = ViewportModel()
        view.model = model
        view.isPaused = true
        let renderer = try XCTUnwrap(model.attach(view))
        view.delegate = renderer
        let engine = Engine()
        try await engine.execute("solid.box", ["length": 40, "width": 90, "height": 30])
        model.show(try await engine.scene())
        let (from, to) = (SIMD3(0.0, 0, 30), SIMD3(40.0, 90, 30))
        var found = 0
        for (start, end) in [(from, SIMD3(0, 90, 30)), (from, SIMD3(40, 0, 30)), (SIMD3(40, 0, 30), to), (SIMD3(40, 0, 0), SIMD3(40, 90, 0))] {
            let way = simd_normalize(end - start)
            for share in [0.15, 0.5, 0.85] {
                let at = start + (end - start) * share
                let seen = try XCTUnwrap(renderer.camera.project(at, size: model.size))
                guard let pick = model.pick(seen, kinds: [.edge]) else { continue }
                found += 1
                let off = pick.point - start
                XCTAssertLessThan(simd_length(off - way * simd_dot(off, way)), 0.5, "off the edge, \(share) of the way from \(start) to \(end)")
                XCTAssertLessThan(simd_distance(pick.point, at), 1.5, "\(share) of the way from \(start) to \(end)")
            }
        }
        XCTAssertGreaterThan(found, 8, "edges that can be seen")
    }
}
