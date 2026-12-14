import XCTest
import simd

/// What keeps moving after the hand lets go, and how views are reached: flights land exactly,
/// glides slow to a stop, the wheel zooms by its notches toward the pointer.
final class MotionFeelTests: XCTestCase {
    let size = SIMD2<Double>(1180, 820)

    func camera() -> Camera { Camera.looking(at: SIMD3(10, -5, 3), distance: 240) }

    /// Runs `nav` at 120 frames a second until it stops (at most `seconds`); the last camera and
    /// how many frames it took.
    func settle(_ nav: Navigation, from cam: Camera, seconds: Double = 5) -> (Camera, Int) {
        var cam = cam, frames = 0
        while nav.isAnimating, frames < Int(seconds * 120) {
            if let next = nav.step(camera: cam, dt: 1.0 / 120, size: size) { cam = next }
            frames += 1
        }
        return (cam, frames)
    }

    /// A flight lands exactly on its target, eases (slow at both ends, fast in the middle), takes
    /// about `flightTime`, and turns by the shorter way.
    func testAFlightLandsOnItsViewAndEases() {
        let from = camera()
        let to = Camera.looking(at: SIMD3(0, 0, 0), distance: 60, yaw: .pi / 2, pitch: 0.2)
        let nav = Navigation()
        nav.fly(from: from, to: to)
        var cams = [from]
        while nav.isAnimating, cams.count < 600 { if let c = nav.step(camera: cams.last!, dt: 1.0 / 120, size: size) { cams.append(c) } }
        let last = cams.last!
        XCTAssertEqual(simd_distance(last.eye, to.eye), 0, accuracy: 1e-9)
        XCTAssertEqual(simd_distance(last.focus, to.focus), 0, accuracy: 1e-9)
        XCTAssertEqual(Double(cams.count - 1) / 120, Navigation.flightTime, accuracy: 2.0 / 120)
        let steps = zip(cams, cams.dropFirst()).map { simd_distance($0.focus, $1.focus) }
        let mid = steps[steps.count / 2]
        XCTAssertLessThan(steps.first!, mid / 4, "starts slowly")
        XCTAssertLessThan(steps.last!, mid / 4, "lands softly")
        // Every frame keeps the camera looking along its own axis at its focus.
        for c in cams { XCTAssertEqual(simd_dot(simd_normalize(c.eye - c.focus), c.back), 1, accuracy: 1e-9) }
    }

    /// Two fingers that let go while sliding keep sliding the same way, slowing to a stop; the
    /// point they held stays on the line they were moving along.
    func testTwoFingersLetGoGlideAndStop() throws {
        let nav = Navigation()
        let start = camera()
        let anchor = start.focus
        let a0 = SIMD2<Double>(500, 400), b0 = SIMD2<Double>(700, 400)
        nav.beginGrab(a0, b0, camera: start, anchor: anchor, time: 0)
        var cam = start
        for i in 1...6 {
            let d = SIMD2<Double>(Double(i) * 6, 0)  // 6 points a frame at 120 Hz: 720 points/s
            cam = try XCTUnwrap(nav.moveGrab(a0 + d, b0 + d, size: size, time: Double(i) / 120))
        }
        let before = try XCTUnwrap(cam.project(anchor, size: size))
        nav.endGrab(time: 6.0 / 120 + 0.004)
        XCTAssertTrue(nav.isAnimating, "a moving release glides")
        let (after, frames) = settle(nav, from: cam)
        XCTAssertFalse(nav.isAnimating, "it stops")
        XCTAssertLessThan(frames, 240, "within two seconds")
        let landed = try XCTUnwrap(after.project(anchor, size: size))
        XCTAssertGreaterThan(landed.x - before.x, 60, "it kept going right")
        XCTAssertEqual(landed.y, before.y, accuracy: 0.5, "along the same line")
        XCTAssertEqual(after.depth(of: anchor), cam.depth(of: anchor), accuracy: 1e-6, "a slide keeps the held point's depth: no zoom")
    }

    /// Fingers held still before lifting don't glide.
    func testAStillReleaseDoesNotGlide() {
        let nav = Navigation()
        let start = camera()
        nav.beginGrab(SIMD2(500, 400), SIMD2(700, 400), camera: start, anchor: start.focus, time: 0)
        _ = nav.moveGrab(SIMD2(520, 400), SIMD2(720, 400), size: size, time: 0.02)
        nav.endGrab(time: 0.4)
        XCTAssertFalse(nav.isAnimating)
    }

    /// Wheel notches add up and ease in: three notches of 1.1 bring the camera 1.1³ closer to
    /// the point under the pointer, which stays where it was on screen.
    func testWheelNotchesZoomTowardThePointer() throws {
        let nav = Navigation()
        let start = camera()
        let pointer = SIMD2<Double>(300, 250)
        let anchor = start.pointFacing(start.focus, through: pointer, size: size)
        for _ in 0..<3 { nav.wheel(ratio: 1.1, toward: anchor) }
        let (end, frames) = settle(nav, from: start)
        XCTAssertLessThan(frames, 120, "well under a second")
        let ratio = simd_distance(start.eye, anchor) / simd_distance(end.eye, anchor)
        XCTAssertEqual(ratio, pow(1.1, 3), accuracy: 0.02)
        let at = try XCTUnwrap(end.project(anchor, size: size))
        XCTAssertEqual(simd_distance(at, pointer), 0, accuracy: 0.5)
    }

    /// While a hand turns the design, and while a flick carries on, the pivot is known (it is
    /// marked); once still, it isn't.
    func testThePivotShowsWhileTurning() {
        let nav = Navigation()
        let cam = camera()
        nav.beginOrbit(at: SIMD2(400, 400), camera: cam, anchor: cam.focus, time: 0)
        XCTAssertEqual(nav.pivot, cam.focus)
        var c = cam
        for i in 1...6 { c = nav.moveOrbit(to: SIMD2(400 + Double(i) * 8, 400), size: size, time: Double(i) / 120) ?? c }
        nav.endOrbit(time: 6.0 / 120 + 0.004)
        XCTAssertEqual(nav.pivot, cam.focus, "a flick still turns about it")
        _ = settle(nav, from: c)
        XCTAssertNil(nav.pivot)
    }
}

/// Two fingers must keep their roles for the whole gesture: swapped, the grab reads a half-turn
/// twist and flips the model (and the floor) upside down.
final class FingerOrderTests: XCTestCase {
    func testTheFingersKeepTheirOrderWhateverOrderTheyComeIn() {
        let a = SIMD2<Double>(100, 400), b = SIMD2<Double>(500, 420)
        var first: [Int: SIMD2<Double>] = [:]
        first[7] = a
        first[3] = b
        var second: [Int: SIMD2<Double>] = [:]
        second[3] = b + SIMD2(4, 0)
        second[7] = a + SIMD2(4, 0)
        let start = Navigation.ordered(first), now = Navigation.ordered(second)
        XCTAssertEqual(start, [b, a])
        XCTAssertEqual(now, [b + SIMD2(4, 0), a + SIMD2(4, 0)], "the same finger first both times")
        // Kept in order, a small slide keeps the model upright.
        let cam = Camera.looking(at: .zero, distance: 200)
        let size = SIMD2<Double>(1180, 820)
        let moved = Camera.grab(from: cam, anchor: .zero, startTouches: (start[0], start[1]), touches: (now[0], now[1]), size: size)
        XCTAssertGreaterThan(simd_dot(moved.upward, Camera.up), 0.5, "still upright")
        // Swapped, the same slide turns it upside down: the bug the order prevents.
        let swapped = Camera.grab(from: cam, anchor: .zero, startTouches: (start[0], start[1]), touches: (now[1], now[0]), size: size)
        XCTAssertLessThan(simd_dot(swapped.upward, Camera.up), 0)
    }
}
