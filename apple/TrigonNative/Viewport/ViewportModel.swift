import MetalKit
import SwiftUI
import simd

/// The viewport's state for SwiftUI: the renderer, the navigation, and what is picked. Platform
/// views feed it points in view coordinates; it moves the camera and asks for a frame.
@MainActor
final class ViewportModel: ObservableObject {
    @Published private(set) var selection: Pick?
    @Published private(set) var sceneRevision: UInt64 = 0
    /// The sketch being edited (nil outside one), and the tool drawing on it.
    @Published private(set) var sketch: SketchInfo?
    @Published var drawing = SketchDrawing()
    /// The last sketch's profiles, offered for Extrude, and which of them are picked.
    @Published private(set) var profiles: [SketchProfile] = []
    @Published var pickedProfiles: Set<Int> = []
    /// Where finished sketch shapes go: the document runs them in the engine.
    var onCommand: ((String, [String: Any]) -> Void)?
    /// A face being pushed or pulled by a drag, and what it reads.
    @Published private(set) var pushPull: PushPull?
    @Published private(set) var rounding: EdgeRound?
    @Published private(set) var readout: String?
    private var pushStart = SIMD2<Double>()
    private var scene = SceneSnapshot()
    /// The shape drawn last, offered for exact sizes.
    @Published var drawn: DrawnShape?
    private var shapeStartedThisTouch = false

    let navigation = Navigation()
    private(set) var renderer: Renderer?
    weak var view: MTKView?
    private var lastStep: TimeInterval?
    private var hasFramed = false

    func attach(_ view: MTKView) -> Renderer? {
        self.view = view
        if renderer == nil { renderer = Renderer(view: view) }
        renderer?.onDraw = { [weak self] in Task { @MainActor in self?.afterDraw() } }
        return renderer
    }

    var size: SIMD2<Double> {
        guard let v = view else { return SIMD2(1, 1) }
        return SIMD2(Double(v.bounds.width), Double(v.bounds.height))
    }

    func show(_ scene: SceneSnapshot) {
        guard let renderer else { return }
        renderer.load(scene)
        self.scene = scene
        sceneRevision = scene.revision
        if !hasFramed, !scene.isEmpty {
            renderer.camera.fit(min: scene.min, max: scene.max, aspect: size.x / max(size.y, 1))
            hasFramed = true
        }
        redraw()
    }

    func fit(_ scene: SceneSnapshot) {
        guard let renderer, !scene.isEmpty else { return }
        navigation.stop()
        renderer.camera.fit(min: scene.min, max: scene.max, aspect: size.x / max(size.y, 1))
        redraw()
    }

    // MARK: Push and pull

    /// A drag that starts on the selected flat face pushes or pulls it (true); anything else
    /// is for navigation (false).
    func beginPushPull(_ p: SIMD2<Double>) -> Bool {
        if beginRound(p) { return true }
        guard !isSketching, let sel = selection, sel.kind == .face, let hit = pick(p), hit.kind == .face,
              hit.body == sel.body, hit.index == sel.index, let body = scene.bodies.first(where: { $0.id == sel.body }),
              let held = PushPull(body: body, face: sel.index, point: hit.point) else { return false }
        navigation.stop()
        pushPull = held
        pushStart = p
        readout = "0.0 mm"
        updateOverlays()
        redraw()
        return true
    }

    /// A drag that starts on the selected edge rounds it.
    private func beginRound(_ p: SIMD2<Double>) -> Bool {
        guard !isSketching, let sel = selection, sel.kind == .edge, let hit = pick(p), hit.kind == .edge,
              hit.body == sel.body, hit.index == sel.index, let body = scene.bodies.first(where: { $0.id == sel.body }),
              let held = EdgeRound(body: body, edge: sel.index) else { return false }
        navigation.stop()
        rounding = held
        pushStart = p
        readout = "R 0.0 mm"
        updateOverlays()
        redraw()
        return true
    }

    func movePushPull(_ p: SIMD2<Double>) {
        if var held = rounding, let renderer {
            let cam = renderer.camera, size = self.size
            let mid = held.segments[held.segments.count / 2].0
            let r = held.radius(drag: p - pushStart, start: pushStart, mmPerPoint: cam.scale(atDepth: cam.depth(of: mid), height: size.y),
                                project: { cam.project($0, size: size) })
            held.radius = (r * 10).rounded() / 10
            rounding = held
            readout = String(format: "R %.1f mm", held.radius)
            updateOverlays()
            redraw()
            return
        }
        guard var held = pushPull, let renderer else { return }
        let cam = renderer.camera, size = self.size
        guard let d = PushPull.distance(drag: p - pushStart, from: held.point, normal: held.normal, project: { cam.project($0, size: size) }) else { return }
        // Whole tenths of a millimetre: a finger is not that precise, and the readout stays calm.
        held.distance = (d * 10).rounded() / 10
        pushPull = held
        readout = String(format: "%+.1f mm", held.distance)
        updateOverlays()
        redraw()
    }

    /// Lets go: the face moves by the distance read, as one step.
    func endPushPull() {
        if let held = rounding, held.radius >= 0.1 {
            onCommand?("solid.fillet", ["edges": [["body": held.body, "index": held.index]], "radius": held.radius])
        }
        rounding = nil
        if let held = pushPull, abs(held.distance) >= 0.1 {
            onCommand?("solid.press_pull", ["face": [held.point.x, held.point.y, held.point.z], "distance": held.distance])
        }
        pushPull = nil
        readout = nil
        updateOverlays()
        redraw()
    }

    // MARK: Sketching

    var isSketching: Bool { sketch != nil }

    /// Shows the sketch being edited; entering one turns the view to face its plane.
    func show(sketch next: SketchInfo?) {
        let entering = sketch == nil && next != nil
        sketch = next
        if entering, let next { face(next) }
        if next == nil { drawing.anchor = nil; drawing.cursor = nil; drawn = nil }
        updateOverlays()
        redraw()
    }

    /// Looks straight at the sketch plane, from the side its normal points to.
    private func face(_ s: SketchInfo) {
        guard let renderer else { return }
        navigation.stop()
        var cam = renderer.camera
        let distance = simd_distance(cam.eye, cam.focus)
        let n = s.normal
        let focus = cam.focus - n * simd_dot(cam.focus - s.origin, n)
        cam.orientation = simd_quatd(simd_double3x3(columns: (simd_normalize(s.xAxis), simd_normalize(simd_cross(n, s.xAxis)), n)))
        cam.focus = focus
        cam.eye = focus + n * distance
        renderer.camera = cam
    }

    /// The sketch point under screen point `p`: where its ray meets the plane, or a sketch
    /// point within `SketchDrawing.snap` points of it, exactly.
    func sketchPoint(_ p: SIMD2<Double>) -> SIMD2<Double>? {
        guard let renderer, let s = sketch else { return nil }
        let cam = renderer.camera
        for q in s.points {
            if let at = cam.project(q.world, size: size), simd_distance(at, p) <= SketchDrawing.snap { return q.local }
        }
        let (o, d) = cam.ray(through: p, size: size)
        let denom = simd_dot(d, s.normal)
        guard abs(denom) > 1e-9 else { return nil }
        let t = simd_dot(s.origin - o, s.normal) / denom
        guard t > 0 else { return nil }
        return s.local(o + d * t)
    }

    func sketchDown(_ p: SIMD2<Double>) {
        guard let q = sketchPoint(p) else { return }
        shapeStartedThisTouch = drawing.anchor == nil
        if drawing.anchor == nil { drawing.anchor = q }
        drawing.cursor = q
        updateOverlays()
        redraw()
    }

    func sketchMove(_ p: SIMD2<Double>) {
        guard let q = sketchPoint(p) else { return }
        drawing.cursor = drawing.squared(q)
        updateOverlays()
        redraw()
    }

    /// The end of a touch: a drag draws from where it began to here; a tap adds a point, and
    /// a tap on the line's last point ends the line.
    func sketchUp(_ p: SIMD2<Double>, dragged: Bool) {
        guard let raw = sketchPoint(p) else { return }
        let q = drawing.squared(raw)
        if !dragged && shapeStartedThisTouch {
            drawing.cursor = q
        } else if let a = drawing.anchor, !dragged, simd_distance(a, q) < 1e-6 {
            drawing.anchor = nil
        } else if let command = drawing.command(to: q) {
            onCommand?(command.name, command.params)
            drawing.anchor = drawing.tool == .line ? q : nil
        }
        shapeStartedThisTouch = false
        drawing.cursor = q
        updateOverlays()
        redraw()
    }

    /// Ends the shape in progress (a line's chain), keeping the tool.
    func endShape() {
        drawing.anchor = nil
        updateOverlays()
        redraw()
    }

    private func updateOverlays() {
        guard let renderer else { return }
        func segments(_ lines: [[SIMD3<Double>]]) -> [Float] {
            lines.flatMap { line in
                zip(line, line.dropFirst()).flatMap { a, b in [Float(a.x), Float(a.y), Float(a.z), Float(b.x), Float(b.y), Float(b.z)] }
            }
        }
        guard let s = sketch else {
            // Outside a sketch: the profiles offered for Extrude, picked ones bright.
            let closed = { (r: [SIMD3<Double>]) in r + r.prefix(1) }
            let rings = { (p: SketchProfile) in [closed(p.outline)] + p.holes.map(closed) }
            renderer.overlays = [
                (segments(profiles.indices.filter { !pickedProfiles.contains($0) }.flatMap { rings(profiles[$0]) }), SIMD4(0.75, 0.78, 0.82, 0.8), 1.25),
                (segments(pickedProfiles.sorted().flatMap { rings(profiles[$0]) }), SIMD4(0.25, 0.62, 1.0, 1), 3),
                (segments(pushPull?.preview ?? []), SIMD4(0.25, 0.62, 1.0, 1), 2.5),
                (segments(rounding?.preview ?? []), SIMD4(0.25, 0.62, 1.0, 1), 4),
            ]
            return
        }
        renderer.overlays = [
            (segments(s.curves.filter(\.reference).map(\.points)), SIMD4(0.55, 0.58, 0.62, 0.7), 1),
            (segments(s.curves.filter { $0.construction && !$0.reference }.map(\.points)), SIMD4(0.95, 0.62, 0.25, 1), 1.25),
            (segments(s.curves.filter { !$0.construction && !$0.reference }.map(\.points)), SIMD4(0.93, 0.95, 0.97, 1), 2),
            (segments(drawing.preview(on: s)), SIMD4(0.25, 0.62, 1.0, 1), 2),
        ]
    }

    func redraw() {
        view?.setNeedsDisplayCompat()
    }

    /// A flick turning on: frames until it stops, then none.
    private func afterDraw() {
        guard let renderer, navigation.isAnimating else { lastStep = nil; return }
        let now = ProcessInfo.processInfo.systemUptime
        let dt = min(1.0 / 30, now - (lastStep ?? now - 1.0 / 120))
        lastStep = now
        if let next = navigation.step(camera: renderer.camera, dt: dt, size: size) {
            renderer.camera = next
            redraw()
        }
    }

    // MARK: Input, in view points

    func pick(_ p: SIMD2<Double>) -> Pick? {
        renderer?.pick(at: CGPoint(x: p.x, y: p.y), viewSize: CGSize(width: size.x, height: size.y))
    }

    /// Offers a finished sketch's profiles (none: nothing offered).
    func show(profiles next: [SketchProfile]) {
        if next != profiles { pickedProfiles = [] }
        profiles = next
        updateOverlays()
        redraw()
    }

    /// The smallest offered profile under screen point `p`.
    private func profile(at p: SIMD2<Double>) -> Int? {
        guard let renderer, !isSketching else { return nil }
        let cam = renderer.camera, size = self.size
        return profiles.indices
            .filter { profiles[$0].contains(p, project: { cam.project($0, size: size) }) }
            .min { profiles[$0].area < profiles[$1].area }
    }

    func tap(_ p: SIMD2<Double>) {
        navigation.stop()
        if let i = profile(at: p) {
            if pickedProfiles.contains(i) { pickedProfiles.remove(i) } else { pickedProfiles.insert(i) }
            updateOverlays()
            redraw()
            return
        }
        let hit = pick(p)
        selection = hit
        renderer?.selection = hit
        redraw()
    }

    func hover(_ p: SIMD2<Double>?) {
        guard let renderer else { return }
        let hit = p.flatMap { pick($0) }
        if hit != renderer.hover {
            renderer.hover = hit
            redraw()
        }
    }

    func beginOrbit(_ p: SIMD2<Double>) {
        guard let renderer else { return }
        let anchor = Navigation.anchor(at: p, pick: pick(p), camera: renderer.camera, size: size)
        navigation.beginOrbit(at: p, camera: renderer.camera, anchor: anchor, time: ProcessInfo.processInfo.systemUptime)
    }

    func moveOrbit(_ p: SIMD2<Double>) {
        guard let renderer, let cam = navigation.moveOrbit(to: p, size: size, time: ProcessInfo.processInfo.systemUptime) else { return }
        renderer.camera = cam
        redraw()
    }

    func endOrbit() {
        navigation.endOrbit(time: ProcessInfo.processInfo.systemUptime)
        redraw()
    }

    func beginGrab(_ a: SIMD2<Double>, _ b: SIMD2<Double>) {
        guard let renderer else { return }
        let centre = (a + b) / 2
        let anchor = Navigation.anchor(at: centre, pick: pick(centre), camera: renderer.camera, size: size)
        navigation.beginGrab(a, b, camera: renderer.camera, anchor: anchor)
    }

    func moveGrab(_ a: SIMD2<Double>, _ b: SIMD2<Double>) {
        guard let renderer, let cam = navigation.moveGrab(a, b, size: size) else { return }
        renderer.camera = cam
        redraw()
    }

    func endGrab() { navigation.endGrab() }
}

extension MTKView {
    /// Asks for one frame (the view draws on demand).
    func setNeedsDisplayCompat() {
        #if os(iOS)
        setNeedsDisplay()
        #else
        needsDisplay = true
        #endif
    }
}
