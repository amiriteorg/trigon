import simd

/// The viewport's camera: where the eye is, which way it looks, and how wide it sees. Distances
/// are millimetres in the design's world (Z up); screen points are the view's points, y down.
///
/// Navigation is direct manipulation. Every gesture works from the camera as it was when the
/// gesture began (`start`), so a frame never adds error to the last one: what is under the
/// fingers at the start is under them at every frame, however long the gesture runs.
struct Camera: Equatable {
    /// The eye, in world millimetres.
    var eye: SIMD3<Double>
    /// World-from-camera rotation: the camera looks down its −Z with +Y up.
    var orientation: simd_quatd
    /// Vertical field of view, radians.
    var fov: Double = 30 * .pi / 180
    /// The point orbits turn about when nothing is under the finger: the middle of the design.
    var focus: SIMD3<Double>

    static let up = SIMD3<Double>(0, 0, 1)

    var right: SIMD3<Double> { orientation.act(SIMD3(1, 0, 0)) }
    var upward: SIMD3<Double> { orientation.act(SIMD3(0, 1, 0)) }
    /// From the scene toward the eye.
    var back: SIMD3<Double> { orientation.act(SIMD3(0, 0, 1)) }

    /// A camera looking at `focus` from `distance` away, `yaw` about Z from the −Y side and
    /// `pitch` above the horizon (the isometric-ish view CAD apps open with).
    static func looking(at focus: SIMD3<Double>, distance: Double, yaw: Double = -.pi / 4, pitch: Double = 0.55) -> Camera {
        let back = SIMD3(sin(yaw) * cos(pitch), -cos(yaw) * cos(pitch), sin(pitch))
        let right = simd_normalize(simd_cross(up, back))
        let upward = simd_cross(back, right)
        let q = simd_quatd(simd_double3x3(columns: (right, upward, back)))
        return Camera(eye: focus + back * distance, orientation: q, focus: focus)
    }

    /// A camera at `eye` looking at `target`, `up` towards the top of the screen (a render
    /// camera saved with a scene, put back in the viewport).
    static func looking(from eye: SIMD3<Double>, at target: SIMD3<Double>, up: SIMD3<Double>, fov: Double) -> Camera {
        let delta = eye - target
        let back = simd_length(delta) > 1e-9 ? simd_normalize(delta) : SIMD3(0, 0, 1)
        var right = simd_cross(up, back)
        if simd_length(right) < 1e-9 { right = simd_cross(SIMD3(0, 1, 0), back) }
        if simd_length(right) < 1e-9 { right = simd_cross(SIMD3(1, 0, 0), back) }
        right = simd_normalize(right)
        let upward = simd_cross(back, right)
        let q = simd_quatd(simd_double3x3(columns: (right, upward, back)))
        return Camera(eye: eye, orientation: q, fov: fov, focus: target)
    }

    /// Frames a box: the whole of it in view, from the current direction.
    mutating func fit(min lo: SIMD3<Double>, max hi: SIMD3<Double>, aspect: Double, shift: Double = 0) {
        let centre = (lo + hi) / 2
        let radius = max(simd_length(hi - lo) / 2, 1)
        let halfFov = min(fov, fov * max(aspect, 1e-3)) / 2
        let distance = radius / sin(halfFov) * 1.25
        focus = centre
        eye = centre + back * distance
        // Moved down the screen by `shift` (a fraction of its height): the glass chrome covers
        // the top, so the design sits in the clear part below it.
        if shift != 0 {
            let k = scale(atDepth: distance, height: 1)
            focus += upward * (shift * k)
            eye += upward * (shift * k)
        }
    }

    /// The same view direction, closed in on the box `lo`…`hi` until its corners fill `fill` of
    /// the view.
    func framing(min lo: SIMD3<Double>, max hi: SIMD3<Double>, aspect: Double, fill: Double = 0.9) -> Camera {
        framing((0..<8).map { i in SIMD3(i & 1 == 0 ? lo.x : hi.x, i & 2 == 0 ? lo.y : hi.y, i & 4 == 0 ? lo.z : hi.z) },
                aspect: aspect, fill: fill)
    }

    /// The same view direction, closed in on `points` until they fill `fill` of the view on their
    /// widest side, centred on screen: the tightest framing that still shows all of them (a
    /// product shot of the design, its round parts as tight as its square ones).
    func framing(_ points: [SIMD3<Double>], aspect: Double, fill: Double = 0.9) -> Camera {
        guard let first = points.first else { return self }
        let ty = tan(fov / 2) * fill, tx = ty * max(aspect, 1e-3)
        let box = points.dropFirst().reduce((first, first)) { (simd_min($0.0, $1), simd_max($0.1, $1)) }
        var c = (box.0 + box.1) / 2
        var distance = 1e-3
        // Fit the distance, centre the points' extent on screen, twice over, then fit once more.
        for pass in 0..<3 {
            distance = 1e-3
            for p in points {
                let d = p - c, along = simd_dot(d, back)
                distance = Swift.max(distance, along + abs(simd_dot(d, right)) / tx, along + abs(simd_dot(d, upward)) / ty)
            }
            guard pass < 2 else { break }
            var xr = (Double.infinity, -Double.infinity), yr = (Double.infinity, -Double.infinity)
            for p in points {
                let d = p - c, depth = Swift.max(distance - simd_dot(d, back), 1e-9)
                let x = simd_dot(d, right) / depth, y = simd_dot(d, upward) / depth
                xr = (Swift.min(xr.0, x), Swift.max(xr.1, x))
                yr = (Swift.min(yr.0, y), Swift.max(yr.1, y))
            }
            c += right * ((xr.0 + xr.1) / 2 * distance) + upward * ((yr.0 + yr.1) / 2 * distance)
        }
        var cam = self
        cam.focus = c
        cam.eye = c + back * distance
        return cam
    }

    /// Whether every corner of the box `lo`…`hi` is in front of the camera and on a screen of `size`.
    func shows(min lo: SIMD3<Double>, max hi: SIMD3<Double>, size: SIMD2<Double>) -> Bool {
        (0..<8).allSatisfy { i in
            let p = SIMD3(i & 1 == 0 ? lo.x : hi.x, i & 2 == 0 ? lo.y : hi.y, i & 4 == 0 ? lo.z : hi.z)
            guard let s = project(p, size: size) else { return false }
            return s.x >= 0 && s.y >= 0 && s.x <= size.x && s.y <= size.y
        }
    }

    // MARK: Projection

    /// Depth of `p` in front of the eye (along the view direction).
    func depth(of p: SIMD3<Double>) -> Double { simd_dot(p - eye, -back) }

    /// World millimetres per screen point at `depth`, for a view `height` points tall.
    func scale(atDepth depth: Double, height: Double) -> Double { 2 * depth * tan(fov / 2) / max(height, 1) }

    /// Where `p` is on a screen of `size` points, or nil behind the eye.
    func project(_ p: SIMD3<Double>, size: SIMD2<Double>) -> SIMD2<Double>? {
        let d = p - eye
        let z = simd_dot(d, -back)
        guard z > 1e-9 else { return nil }
        let k = scale(atDepth: z, height: size.y)
        return SIMD2(size.x / 2 + simd_dot(d, right) / k, size.y / 2 - simd_dot(d, upward) / k)
    }

    /// The ray from the eye through screen point `s` (unit direction).
    func ray(through s: SIMD2<Double>, size: SIMD2<Double>) -> (origin: SIMD3<Double>, direction: SIMD3<Double>) {
        let k = scale(atDepth: 1, height: size.y)
        let dir = -back + right * ((s.x - size.x / 2) * k) - upward * ((s.y - size.y / 2) * k)
        return (eye, simd_normalize(dir))
    }

    /// Where the ray through `s` meets the plane through `point` facing the camera: a place
    /// to grab when the finger is over empty space.
    func pointFacing(_ point: SIMD3<Double>, through s: SIMD2<Double>, size: SIMD2<Double>) -> SIMD3<Double> {
        let (o, d) = ray(through: s, size: size)
        let t = simd_dot(point - o, -back) / max(simd_dot(d, -back), 1e-9)
        return o + d * t
    }

    func viewMatrix() -> simd_float4x4 {
        let r = right, u = upward, b = back
        let m = simd_double4x4(rows: [
            SIMD4(r.x, r.y, r.z, -simd_dot(r, eye)),
            SIMD4(u.x, u.y, u.z, -simd_dot(u, eye)),
            SIMD4(b.x, b.y, b.z, -simd_dot(b, eye)),
            SIMD4(0, 0, 0, 1),
        ])
        return Camera.float(m)
    }

    /// Reverse-Z perspective (depth 1 near, 0 far) with an infinite far plane: precise depth
    /// across a whole design, from a screw to the building it is in.
    func projectionMatrix(aspect: Double, near: Double) -> simd_float4x4 {
        let f = 1 / tan(fov / 2)
        return Camera.float(simd_double4x4(rows: [
            SIMD4(f / max(aspect, 1e-6), 0, 0, 0),
            SIMD4(0, f, 0, 0),
            SIMD4(0, 0, 0, near),
            SIMD4(0, 0, -1, 0),
        ]))
    }

    /// The GPU's single precision, from the camera's double.
    static func float(_ m: simd_double4x4) -> simd_float4x4 {
        simd_float4x4(columns: (SIMD4<Float>(m.columns.0), SIMD4<Float>(m.columns.1), SIMD4<Float>(m.columns.2), SIMD4<Float>(m.columns.3)))
    }

    // MARK: Direct manipulation

    /// One finger: the design turns about `pivot` (the point first touched) as if the finger
    /// pushed it round: horizontally about the world's up axis, vertically about the screen's
    /// horizontal, half a turn for a drag the height of the view. `drag` is the finger's
    /// movement since `start`, in points.
    static func orbit(from start: Camera, about pivot: SIMD3<Double>, drag: SIMD2<Double>, height: Double) -> Camera {
        let k = Double.pi / max(height, 1)
        let yaw = simd_quatd(angle: -drag.x * k, axis: up)
        var cam = start
        cam.rotate(by: yaw, about: pivot)
        // Pitch about the turned camera's right axis, stopping short of looking straight down
        // or up (past the pole the world would turn upside down under the finger).
        let limit = 0.499 * Double.pi
        let pitchNow = asin(max(-1, min(1, simd_dot(cam.back, up))))
        let wanted = max(-limit, min(limit, pitchNow + drag.y * k))
        cam.rotate(by: simd_quatd(angle: -(wanted - pitchNow), axis: cam.right), about: pivot)
        return cam
    }

    /// Two fingers grab the design at `anchor` (the point under them when they landed): their
    /// centroid moving drags it, spreading them brings it closer, twisting them turns it about
    /// the view direction, all at once, and `anchor` stays exactly under the centroid.
    static func grab(from start: Camera, anchor: SIMD3<Double>, startTouches a0: (SIMD2<Double>, SIMD2<Double>),
                     touches a: (SIMD2<Double>, SIMD2<Double>), size: SIMD2<Double>) -> Camera {
        var cam = start
        let spread0 = max(simd_length(a0.1 - a0.0), 1)
        let spread = max(simd_length(a.1 - a.0), 1)
        let angle0 = atan2(a0.1.y - a0.0.y, a0.1.x - a0.0.x)
        let angle = atan2(a.1.y - a.0.y, a.1.x - a.0.x)
        // Twist: the screen turns with the fingers (y down, so a clockwise twist on screen is a
        // positive angle and turns the world clockwise about the view axis).
        cam.rotate(by: simd_quatd(angle: angle - angle0, axis: cam.back), about: anchor)
        // Pinch: the eye moves along its line to the anchor, apart → closer.
        let ratio = max(0.02, min(50, spread0 / spread))
        cam.eye = anchor + (cam.eye - anchor) * ratio
        cam.focus = anchor + (cam.focus - anchor) * ratio
        // Pan: slide in the image plane until the anchor is under the centroid. A slide keeps
        // the anchor's depth, so one step lands it exactly.
        let centroid = (a.0 + a.1) / 2
        if let now = cam.project(anchor, size: size) {
            let k = cam.scale(atDepth: cam.depth(of: anchor), height: size.y)
            let shift = cam.right * ((centroid.x - now.x) * k) - cam.upward * ((centroid.y - now.y) * k)
            cam.eye -= shift
            cam.focus -= shift
        }
        return cam
    }

    /// Turns the camera rigidly about `pivot`: the world appears to turn the other way.
    mutating func rotate(by q: simd_quatd, about pivot: SIMD3<Double>) {
        eye = pivot + q.act(eye - pivot)
        focus = pivot + q.act(focus - pivot)
        orientation = simd_normalize(q * orientation)
    }
}

/// Orthographic shadow projection for casting the studio environment's brightest light onto the
/// ground plane `z = min.z`: light view-projection matrix (Metal clip Z in [0, 1], 0 nearest
/// the light) and world-space ground quad XY bounds covering both the model and its cast shadow.
struct ShadowProjection: Equatable {
    var lightViewProj: simd_float4x4
    var quadMin: SIMD2<Float>
    var quadMax: SIMD2<Float>
    var mapWidth: Float
    var mapDepth: Float

    /// Rotates an environment-frame direction (+Z up) by `+rotation` radians about +Z (the
    /// inverse of `Shaders.metal`'s `envUV` turn `Rz(-rotation)`), clamping grazing elevations so
    /// low-sun shadows stay long and crisp without blowing up the shadow map.
    static func worldLight(envDirection: SIMD3<Double>, rotation: Double) -> SIMD3<Double> {
        let c = cos(rotation), s = sin(rotation)
        let raw = SIMD3<Double>(c * envDirection.x - s * envDirection.y,
                                s * envDirection.x + c * envDirection.y,
                                envDirection.z)
        let len = simd_length(raw)
        if len < 1e-9 { return SIMD3(0, 0, 1) }
        var d = raw / len
        if d.z < 0.18 {
            let xy = hypot(d.x, d.y)
            if xy < 1e-9 { return SIMD3(0, 0, 1) }
            let k = sqrt(1 - 0.18 * 0.18) / xy
            d = SIMD3(d.x * k, d.y * k, 0.18)
        }
        return d
    }

    static func build(min lo: SIMD3<Double>, max hi: SIMD3<Double>, lightDir: SIMD3<Double>) -> ShadowProjection {
        let l = worldLight(envDirection: lightDir, rotation: 0)
        let refUp = abs(l.z) < 0.99 ? SIMD3<Double>(0, 0, 1) : SIMD3<Double>(0, 1, 0)
        let right = simd_normalize(simd_cross(refUp, l))
        let up = simd_cross(l, right)

        let corners: [SIMD3<Double>] = [
            SIMD3(lo.x, lo.y, lo.z), SIMD3(hi.x, lo.y, lo.z), SIMD3(lo.x, hi.y, lo.z), SIMD3(hi.x, hi.y, lo.z),
            SIMD3(lo.x, lo.y, hi.z), SIMD3(hi.x, lo.y, hi.z), SIMD3(lo.x, hi.y, hi.z), SIMD3(hi.x, hi.y, hi.z),
        ]
        var minX = Double.infinity, maxX = -Double.infinity
        var minY = Double.infinity, maxY = -Double.infinity
        var minZ = Double.infinity, maxZ = -Double.infinity
        var qMin = SIMD2<Double>(lo.x, lo.y)
        var qMax = SIMD2<Double>(hi.x, hi.y)
        for p in corners {
            let lx = simd_dot(p, right), ly = simd_dot(p, up), lz = simd_dot(p, l)
            minX = min(minX, lx); maxX = max(maxX, lx)
            minY = min(minY, ly); maxY = max(maxY, ly)
            minZ = min(minZ, lz); maxZ = max(maxZ, lz)
            let t = (p.z - lo.z) / l.z
            let g = SIMD3<Double>(p.x - l.x * t, p.y - l.y * t, lo.z)
            qMin = simd_min(qMin, SIMD2(g.x, g.y))
            qMax = simd_max(qMax, SIMD2(g.x, g.y))
            let gLz = simd_dot(g, l)
            minZ = min(minZ, gLz); maxZ = max(maxZ, gLz)
        }
        let spanXY = max(maxX - minX, maxY - minY, 1.0)
        let padXY = spanXY * 0.22
        let halfSpan = spanXY * 0.5 + padXY
        let cx = 0.5 * (minX + maxX), cy = 0.5 * (minY + maxY)
        let spanZ = max(maxZ - minZ, 1.0)
        let padZ = spanZ * 0.1 + 1.0
        let nearL = maxZ + padZ
        let farL = minZ - padZ
        let depth = nearL - farL

        let sx = 1.0 / halfSpan
        let sz = -1.0 / depth
        let m = simd_float4x4(columns: (
            SIMD4<Float>(Float(right.x * sx), Float(up.x * sx), Float(l.x * sz), 0),
            SIMD4<Float>(Float(right.y * sx), Float(up.y * sx), Float(l.y * sz), 0),
            SIMD4<Float>(Float(right.z * sx), Float(up.z * sx), Float(l.z * sz), 0),
            SIMD4<Float>(Float(-cx * sx),     Float(-cy * sx),  Float(nearL / depth), 1)
        ))
        let modelHalf = SIMD2<Double>(max((hi.x - lo.x) * 0.5, 1.0), max((hi.y - lo.y) * 0.5, 1.0))
        let qPad = max(modelHalf.x, modelHalf.y) * 2.0 + padXY
        return ShadowProjection(
            lightViewProj: m,
            quadMin: SIMD2<Float>(Float(qMin.x - qPad), Float(qMin.y - qPad)),
            quadMax: SIMD2<Float>(Float(qMax.x + qPad), Float(qMax.y + qPad)),
            mapWidth: Float(halfSpan * 2.0),
            mapDepth: Float(depth)
        )
    }
}
