import Foundation
import simd

/// Turns fingers, trackpads and mice into camera moves, the same way on iPad and Mac. Each
/// gesture keeps the camera it started from and recomputes from it every frame (see `Camera`),
/// so the design stays under the hand. Letting go keeps the motion: a flick keeps turning, two
/// fingers that let go while moving keep sliding, zooming and twisting, each slowing to a stop;
/// a chosen view is flown to, not jumped to.
final class Navigation {
    private enum State {
        case idle
        case orbit(start: Camera, pivot: SIMD3<Double>, from: SIMD2<Double>, last: SIMD2<Double>)
        case grab(start: Camera, anchor: SIMD3<Double>, from: (SIMD2<Double>, SIMD2<Double>))
    }

    /// What keeps moving with no hand on the design.
    enum Motion {
        /// A flick turning on: points per second, about the pivot it was turning about.
        case spin(velocity: SIMD2<Double>, pivot: SIMD3<Double>)
        /// Two fingers let go while moving: the slide (points per second), the zoom (spread's
        /// log per second, apart > 0) and the twist (radians per second) carry on about `anchor`,
        /// each falling by e every `decay` seconds.
        case drift(pan: SIMD2<Double>, zoom: Double, twist: Double, anchor: SIMD3<Double>, decay: TimeInterval)
        /// A move to a chosen view (Fit, Home, a standard view, the triad), eased in and out.
        case flight(from: Camera, to: Camera, elapsed: TimeInterval, duration: TimeInterval)
    }

    private var state = State.idle
    /// Recent finger positions with times, for the flick's speed.
    private var trail: [(SIMD2<Double>, TimeInterval)] = []
    /// Recent two-finger samples (centroid, log spread, angle) with times, for the drift.
    private var grabTrail: [(centroid: SIMD2<Double>, spread: Double, angle: Double, time: TimeInterval)] = []
    private(set) var motion: Motion?

    /// How a flick slows: its speed falls by e every this many seconds.
    static let spinDecay: TimeInterval = 0.32
    /// How two fingers' glide slows.
    static let driftDecay: TimeInterval = 0.28
    /// How a mouse wheel's notch eases in: fast, so the wheel still feels direct.
    static let wheelDecay: TimeInterval = 0.08
    /// How long a flight to a view takes.
    static let flightTime: TimeInterval = 0.42

    var isAnimating: Bool { motion != nil }

    /// What the design is turning about while a hand turns it or a flick carries on (shown as a
    /// small mark), else nil.
    var pivot: SIMD3<Double>? {
        if case let .orbit(_, pivot, _, _) = state { return pivot }
        if case let .spin(_, pivot) = motion { return pivot }
        return nil
    }

    /// Fingers in one fixed order (by their identity), the same at every frame of a gesture. An
    /// order that changed mid-gesture would swap the fingers' roles, which a grab reads as a
    /// half-turn twist: the model and the floor flip upside down.
    static func ordered<K: Comparable>(_ fingers: [K: SIMD2<Double>]) -> [SIMD2<Double>] {
        fingers.sorted { $0.key < $1.key }.map(\.value)
    }

    /// The point a gesture at `p` holds on to: what is under it, else the plane through the
    /// design's middle facing the camera.
    static func anchor(at p: SIMD2<Double>, pick: Pick?, camera: Camera, size: SIMD2<Double>) -> SIMD3<Double> {
        pick?.point ?? camera.pointFacing(camera.focus, through: p, size: size)
    }

    // MARK: One finger, or a mouse button: orbit

    func beginOrbit(at p: SIMD2<Double>, camera: Camera, anchor: SIMD3<Double>, time: TimeInterval) {
        motion = nil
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
            if simd_length(v) > 120 { motion = .spin(velocity: v, pivot: pivot) }
        }
        trail = []
    }

    // MARK: Two fingers, or trackpad pan / pinch / rotate: grab

    func beginGrab(_ a: SIMD2<Double>, _ b: SIMD2<Double>, camera: Camera, anchor: SIMD3<Double>, time: TimeInterval = 0) {
        motion = nil
        state = .grab(start: camera, anchor: anchor, from: (a, b))
        grabTrail = [Self.sample(a, b, time)]
    }

    func moveGrab(_ a: SIMD2<Double>, _ b: SIMD2<Double>, size: SIMD2<Double>, time: TimeInterval = 0) -> Camera? {
        guard case let .grab(start, anchor, from) = state else { return nil }
        grabTrail.append(Self.sample(a, b, time))
        grabTrail.removeAll { time - $0.time > 0.08 }
        return Camera.grab(from: start, anchor: anchor, startTouches: from, touches: (a, b), size: size)
    }

    /// Lets go: fingers still moving keep sliding, zooming or twisting, whichever they were doing
    /// fast enough to mean it.
    func endGrab(time: TimeInterval = 0) {
        guard case let .grab(_, anchor, _) = state else { return }
        state = .idle
        defer { grabTrail = [] }
        guard let first = grabTrail.first, let last = grabTrail.last, last.time - first.time > 0.008, time - last.time < 0.05 else { return }
        let dt = last.time - first.time
        var pan = (last.centroid - first.centroid) / dt
        var zoom = (last.spread - first.spread) / dt
        var twist = remainder(last.angle - first.angle, 2 * .pi) / dt
        if simd_length(pan) < 120 { pan = .zero }
        if abs(zoom) < 0.35 { zoom = 0 }
        if abs(twist) < 0.6 { twist = 0 }
        if pan != .zero || zoom != 0 || twist != 0 {
            motion = .drift(pan: pan, zoom: zoom, twist: twist, anchor: anchor, decay: Self.driftDecay)
        }
    }

    private static func sample(_ a: SIMD2<Double>, _ b: SIMD2<Double>, _ time: TimeInterval) -> (centroid: SIMD2<Double>, spread: Double, angle: Double, time: TimeInterval) {
        ((a + b) / 2, log(max(simd_length(b - a), 1)), atan2(b.y - a.y, b.x - a.x), time)
    }

    // MARK: The mouse wheel

    /// One wheel step: zoom by `ratio` (> 1 closer) toward `anchor`, eased in over a few frames.
    /// Steps add up while they ease, so a fast spin of the wheel zooms smoothly and far.
    func wheel(ratio: Double, toward anchor: SIMD3<Double>) {
        let impulse = log(max(ratio, 1e-3)) / Self.wheelDecay
        if case let .drift(pan, zoom, twist, _, decay) = motion, decay == Self.wheelDecay {
            motion = .drift(pan: pan, zoom: zoom + impulse, twist: twist, anchor: anchor, decay: decay)
        } else {
            motion = .drift(pan: .zero, zoom: impulse, twist: 0, anchor: anchor, decay: Self.wheelDecay)
        }
    }

    // MARK: Flying to a view

    /// Flies from `camera` to `target` (Fit, Home, a standard view).
    func fly(from camera: Camera, to target: Camera, duration: TimeInterval = Navigation.flightTime) {
        state = .idle
        motion = .flight(from: camera, to: target, elapsed: 0, duration: duration)
    }

    /// The camera `t` (0…1, eased) of the way from `a` to `b`: the turn by the shorter way, the
    /// distance by ratio (so a big zoom doesn't rush its last part), the focus straight across.
    static func between(_ a: Camera, _ b: Camera, _ t: Double) -> Camera {
        let e = t * t * (3 - 2 * t)
        var cam = b
        cam.orientation = simd_slerp(a.orientation, b.orientation, e)
        cam.focus = a.focus + (b.focus - a.focus) * e
        let da = max(simd_distance(a.eye, a.focus), 1e-6), db = max(simd_distance(b.eye, b.focus), 1e-6)
        let d = exp(log(da) + (log(db) - log(da)) * e)
        cam.eye = cam.focus + cam.back * d
        cam.fov = a.fov + (b.fov - a.fov) * e
        return cam
    }

    // MARK: Frames

    /// One frame of whatever is still moving: the camera after `dt` seconds more, or nil once
    /// it has stopped.
    func step(camera: Camera, dt: TimeInterval, size: SIMD2<Double>) -> Camera? {
        switch motion {
        case nil:
            return nil
        case let .spin(velocity, pivot):
            let next = Camera.orbit(from: camera, about: pivot, drag: velocity * dt, height: size.y)
            let v = velocity * exp(-dt / Self.spinDecay)
            motion = simd_length(v) < 20 ? nil : .spin(velocity: v, pivot: pivot)
            return next
        case let .drift(pan, zoom, twist, anchor, decay):
            // The fingers as if still there: two points about the anchor's place on screen,
            // moved, spread and turned by one frame's worth.
            guard let at = camera.project(anchor, size: size) else { motion = nil; return nil }
            let half = SIMD2<Double>(100, 0)
            let a0 = at - half, b0 = at + half
            let k = exp(zoom * dt), turn = twist * dt
            let r = SIMD2(half.x * k * cos(turn) - half.y * k * sin(turn), half.x * k * sin(turn) + half.y * k * cos(turn))
            let c = at + pan * dt
            let next = Camera.grab(from: camera, anchor: anchor, startTouches: (a0, b0), touches: (c - r, c + r), size: size)
            let f = exp(-dt / decay)
            let (p, z, w) = (pan * f, zoom * f, twist * f)
            let still = simd_length(p) < 8 && abs(z) < 0.02 && abs(w) < 0.03
            motion = still ? nil : .drift(pan: p, zoom: z, twist: w, anchor: anchor, decay: decay)
            return next
        case let .flight(from, to, elapsed, duration):
            let t = min(1, (elapsed + dt) / max(duration, 1e-3))
            motion = t >= 1 ? nil : .flight(from: from, to: to, elapsed: elapsed + dt, duration: duration)
            return Self.between(from, to, t)
        }
    }

    func stop() { motion = nil; state = .idle; trail = []; grabTrail = [] }

    var isGrabbing: Bool { if case .grab = state { true } else { false } }
    var isOrbiting: Bool { if case .orbit = state { true } else { false } }
}
