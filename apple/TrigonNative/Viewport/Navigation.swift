import Foundation
import simd

/// Turns fingers, trackpads and mice into camera moves, the same way on iPad and Mac. Each
/// gesture keeps the camera it started from and recomputes from it every frame (see `Camera`),
/// so the design stays under the hand; a flick keeps turning and slows to a stop.
final class Navigation {
    private enum State {
        case idle
        case orbit(start: Camera, pivot: SIMD3<Double>, from: SIMD2<Double>, last: SIMD2<Double>)
        case grab(start: Camera, anchor: SIMD3<Double>, from: (SIMD2<Double>, SIMD2<Double>))
    }
    private var state = State.idle
    /// Recent finger positions with times, for the flick's speed.
    private var trail: [(SIMD2<Double>, TimeInterval)] = []
    /// A flick still turning: points per second, and the pivot it turns about.
    private var spin: (velocity: SIMD2<Double>, pivot: SIMD3<Double>)?

    /// How a flick slows: its speed falls by e every this many seconds.
    static let spinDecay: TimeInterval = 0.32

    var isAnimating: Bool { spin != nil }

    /// The point a gesture at `p` holds on to: what is under it, else the plane through the
    /// design's middle facing the camera.
    static func anchor(at p: SIMD2<Double>, pick: Pick?, camera: Camera, size: SIMD2<Double>) -> SIMD3<Double> {
        pick?.point ?? camera.pointFacing(camera.focus, through: p, size: size)
    }

    // MARK: One finger, or a mouse button: orbit

    func beginOrbit(at p: SIMD2<Double>, camera: Camera, anchor: SIMD3<Double>, time: TimeInterval) {
        spin = nil
        state = .orbit(start: camera, pivot: anchor, from: p, last: p)
        trail = [(p, time)]
    }

    func moveOrbit(to p: SIMD2<Double>, size: SIMD2<Double>, time: TimeInterval) -> Camera? {
        guard case let .orbit(start, pivot, from, _) = state else { return nil }
        state = .orbit(start: start, pivot: pivot, from: from, last: p)
        trail.append((p, time))
        trail.removeAll { time - $0.1 > 0.08 }
        return Camera.orbit(from: start, about: pivot, drag: p - from, height: size.y)
    }

    /// Lets go: a finger still moving keeps the design turning.
    func endOrbit(time: TimeInterval) {
        guard case let .orbit(_, pivot, _, _) = state else { return }
        state = .idle
        if let first = trail.first, let last = trail.last, last.1 - first.1 > 0.008, time - last.1 < 0.05 {
            let v = (last.0 - first.0) / (last.1 - first.1)
            if simd_length(v) > 120 { spin = (v, pivot) }
        }
        trail = []
    }

    /// One frame of a flick: the camera after `dt` seconds more, or nil once it has stopped.
    func step(camera: Camera, dt: TimeInterval, size: SIMD2<Double>) -> Camera? {
        guard let s = spin else { return nil }
        let next = Camera.orbit(from: camera, about: s.pivot, drag: s.velocity * dt, height: size.y)
        let v = s.velocity * exp(-dt / Self.spinDecay)
        spin = simd_length(v) < 20 ? nil : (v, s.pivot)
        return next
    }

    func stop() { spin = nil; state = .idle; trail = [] }

    // MARK: Two fingers, or trackpad pan / pinch / rotate: grab

    func beginGrab(_ a: SIMD2<Double>, _ b: SIMD2<Double>, camera: Camera, anchor: SIMD3<Double>) {
        spin = nil
        state = .grab(start: camera, anchor: anchor, from: (a, b))
    }

    func moveGrab(_ a: SIMD2<Double>, _ b: SIMD2<Double>, size: SIMD2<Double>) -> Camera? {
        guard case let .grab(start, anchor, from) = state else { return nil }
        return Camera.grab(from: start, anchor: anchor, startTouches: from, touches: (a, b), size: size)
    }

    func endGrab() {
        if case .grab = state { state = .idle }
    }

    var isGrabbing: Bool { if case .grab = state { true } else { false } }
    var isOrbiting: Bool { if case .orbit = state { true } else { false } }
}
