import MetalKit
import SwiftUI
import simd

/// The viewport's state for SwiftUI: the renderer, the navigation, and what is picked. Platform
/// views feed it points in view coordinates; it moves the camera and asks for a frame.
@MainActor
final class ViewportModel: ObservableObject {
    /// What is selected, in the order it was picked: bodies, faces and edges, any mix.
    @Published private(set) var selections: [Pick] = []
    /// The last thing picked (what one-pick panels such as Appearance read).
    var selection: Pick? { selections.last }
    /// What a tap on the model selects.
    @Published var filter = SelectionFilter.auto
    /// What a one-finger or mouse drag on the model does (two fingers always turn, slide and zoom).
    @Published var dragMode = DragMode.orbit
    /// Where a one-finger pan or zoom began.
    private var dragStart: SIMD2<Double>?
    /// Taps add to the selection (or take out what is in it) instead of replacing it: the
    /// Add button for fingers alone; ⇧ or ⌘ with a click or a tap does it for one pick.
    @Published var adding = false
    /// The scene's body names by index, to keep the selection on its bodies when the model
    /// changes under it.
    private var bodyNames: [Int: String] = [:]
    /// The last tap on the model, to tell a double tap.
    private var lastTap: (time: TimeInterval, at: SIMD2<Double>, pick: Pick)?
    @Published private(set) var sceneRevision: UInt64 = 0
    /// The world's X, Y and Z axes as the camera sees them: screen directions (y down) and
    /// how much each points toward the viewer, for the axis triad.
    /// The cube's pose: its own observable, so a frame of navigation redraws the cube alone,
    /// not the whole screen.
    let cubePose = CubePose()
    /// The sketch being edited (nil outside one), and the tool drawing on it.
    @Published private(set) var sketch: SketchInfo? { didSet { snapTargets = sketch.map { SnapTargets($0) } ?? SnapTargets() } }
    /// The sketch tool's state. Published only when what the panels show changes (the tool, the
    /// shape so far, its settings), not as the finger moves: the cursor and the grid step change
    /// every move and are drawn by the viewport alone.
    private var previousTool: SketchTool?
    var drawing = SketchDrawing() {
        didSet { if oldValue.tool != drawing.tool { previousTool = oldValue.tool } }
        willSet { if newValue.shown != drawing.shown { objectWillChange.send() } }
    }
    /// What the sketch's points can snap to, and what the point being drawn snapped to last.
    private var snapTargets = SnapTargets()
    private var snapped: SketchSnap?
    /// The size of the shape being drawn and where the finger is (view points), to show by it.
    let liveLabel = LiveLabel()
    let constraintMarks = ConstraintMarks()

    /// The sketch's constraint marks projected to the screen; marks that fall on one spot (a
    /// side held level and sized) stand side by side.
    private func placeConstraintMarks() {
        guard let renderer, let s = sketch, !s.constraints.isEmpty else {
            if !constraintMarks.placed.isEmpty { constraintMarks.placed = [] }
            return
        }
        let cam = renderer.camera
        var taken: [SIMD2<Int>: Int] = [:]
        var placed: [ConstraintMarks.Placed] = []
        for c in s.constraints {
            for (k, a) in c.anchors.enumerated() {
                guard let p = cam.project(a, size: size) else { continue }
                let cell = SIMD2(Int((p.x / 24).rounded()), Int((p.y / 24).rounded()))
                let n = taken[cell, default: 0]
                taken[cell] = n + 1
                placed.append(.init(id: "\(c.id)-\(k)", text: c.badge, at: p + SIMD2(Double(n) * 26 + 14, -14), dimension: c.isDimension, mark: c))
            }
        }
        if placed != constraintMarks.placed { constraintMarks.placed = placed }
    }
    private var live: (text: String, at: SIMD2<Double>)? {
        get { liveLabel.value }
        set { liveLabel.value = newValue }
    }
    /// The last sketch's profiles, offered for Extrude, and which of them are picked.
    @Published private(set) var profiles: [SketchProfile] = []
    @Published var pickedProfiles: Set<Int> = []
    /// The finished sketches shown in the Browser, drawn as lines on their planes.
    var shownSketches: [ShownSketch] = [] { didSet { updateOverlays(); redraw() } }
    /// Lines an inspection draws over the model (Interference's overlap boxes).
    var markers: [[SIMD3<Double>]] = [] { didSet { updateOverlays(); redraw() } }
    /// The construction planes, axes and points, drawn in construction amber.
    var construction: [ConstructionItem] = [] { didSet { if construction != oldValue { updateOverlays(); redraw() } } }
    /// Marks drawn over the model, seen through it (the centre of mass, inside the part).
    var pointMarkers: [[SIMD3<Double>]] = [] { didSet { updateOverlays(); redraw() } }
    /// Extrude's pull handle while its dialog is open, and what a drag of it sets (the distance).
    /// Move's gizmo: an arrow per axis from where the bodies are, each a fixed size on screen;
    /// dragging one changes that axis's value by how far the finger goes along it.
    struct GizmoArrow: Equatable {
        var base: SIMD3<Double>
        /// Unit, the axis.
        var axis: SIMD3<Double>
        /// The value the arrow's drag starts from.
        var value: Double
        var color: SIMD4<Float>
    }

    var gizmo: [GizmoArrow] = [] { didSet { if gizmo != oldValue { updateOverlays(); redraw() } } }
    /// An arrow dragged: its index and the value it now gives.
    var onGizmo: ((Int, Double) -> Void)?
    /// The arrow being dragged: which, the arrow as the drag began, and where along it.
    private var gizmoDrag: (index: Int, start: PullHandle, t0: Double, v0: Double)?

    /// Move's turn ring: a circle about Z round the bodies (a fixed size on screen) and the turn
    /// it starts from, degrees; dragging round it turns them, in 5° steps.
    struct GizmoTurn: Equatable {
        var centre: SIMD3<Double>
        var value: Double
        /// The axis it turns about (Move's is Z; Revolve's its revolve axis).
        var axis = SIMD3<Double>(0, 0, 1)
    }

    var gizmoTurn: GizmoTurn? { didSet { if gizmoTurn != oldValue { updateOverlays(); redraw() } } }
    var onGizmoTurn: ((Double) -> Void)?
    /// The ring being dragged: the finger's angle round its middle on screen as the drag began,
    /// and the turn then.
    private var turnDrag: (centre: SIMD2<Double>, last: Double, travel: Double, v0: Double, sign: Double)?

    /// The turn ring as points in the world: a circle about Z, 95 points out on screen (beyond
    /// the axis arrows' tips, so the two are not confused).
    private func turnRing(_ t: GizmoTurn) -> [SIMD3<Double>] {
        guard let cam = renderer?.camera else { return [] }
        let r = 95 * cam.scale(atDepth: max(cam.depth(of: t.centre), 1e-6), height: size.y)
        let n = simd_normalize(t.axis)
        let u = simd_normalize(simd_cross(n, abs(n.z) < 0.9 ? SIMD3(0, 0, 1) : SIMD3(1, 0, 0)))
        let v = simd_cross(n, u)
        return (0...48).map { i in
            let a = Double(i) / 48 * 2 * .pi
            return t.centre + (u * cos(a) + v * sin(a)) * r
        }
    }

    /// Arrow `a` of the gizmo as a handle the length it is drawn (70 points on screen).
    private func gizmoHandle(_ a: GizmoArrow) -> PullHandle? {
        guard let cam = renderer?.camera else { return nil }
        let k = cam.scale(atDepth: max(cam.depth(of: a.base), 1e-6), height: size.y)
        return PullHandle(base: a.base, normal: a.axis, distance: 70 * k)
    }

    /// Whether the pull handle also outlines the extrusion it makes (Extrude's does; a
    /// fillet's, which the live preview shows, does not).
    var pullOutlinesProfiles = true
    var pullHandle: PullHandle? { didSet { if pullHandle != oldValue { updateOverlays(); redraw() } } }
    var onPull: ((Double) -> Void)?
    /// Keep the initial depth and grab offset stable across preview updates.
    private var pullDrag: (depth: Double, offset: Double, vertical: (y: Double, scale: Double)?)?
    /// Where finished sketch shapes go: the document runs them in the engine.
    var onCommand: ((String, [String: Any]) -> Void)?
    /// Live interactive sketch drag callbacks (point/curve dragging in Select mode).
    var onSketchDrag: (([String: Any]) async -> (at: SIMD2<Double>?, reached: Double, sketch: SketchInfo?))?
    var onSketchDragEnd: (([String: Any]) async -> Void)?
    var onSketchDragCancel: (() async -> Void)?
    /// Active point/curve drag while dragging with the Select tool.
    private var sketchDrag: SketchDrag?
    private var dragDownScreen: SIMD2<Double>?
    private var dragFrame: Task<Void, Never>?
    private var pendingDragTarget: (local: SIMD2<Double>, screen: SIMD2<Double>)?
    /// Active 3D wire vertex drag in a 3D sketch.
    private var wireDrag: (wire: String, index: Int, startWorld: SIMD3<Double>, currentWorld: SIMD3<Double>)?
    /// Sketch point or curve under the pointer when hovering in Select mode.
    private var hoveredSketchEntity: String?
    /// While a command's dialog is open, picks go to it (it says which it takes) instead of
    /// selecting; what it holds is highlighted.
    var dialogTakes: ((Pick) -> Bool)?
    var onDialogPick: ((Pick) -> Void)?
    var dialogPicks: [Pick] = [] {
        didSet {
            guard dialogPicks != oldValue else { return }
            // Sketch curves are lit by the overlays; the renderer lights faces and edges.
            lightSelection()
            updateOverlays()
        }
    }
    /// The shape drawn last, offered for exact sizes.
    @Published var drawn: DrawnShape?
    private var shapeStartedThisTouch = false

    let navigation = Navigation()
    private(set) var renderer: Renderer?
    weak var view: MTKView?
    /// Non-published hook fired whenever the camera or studio redraws (zero SwiftUI overhead at
    /// 120 FPS), used by progressive path tracing to pause while moving and resume when still.
    var onViewportChanged: (() -> Void)?
    private var lastStep: TimeInterval?
    /// The scene shown last, for Fit from a gesture.
    private var lastScene: SceneSnapshot?
    private var hasFramed = false

    func attach(_ view: MTKView) -> Renderer? {
        self.view = view
        if renderer == nil { renderer = Renderer(view: view) }
        renderer?.onDraw = { [weak self] in Task { @MainActor in self?.afterDraw() } }
        renderer?.onResize = { [weak self] in Task { @MainActor in self?.onViewportChanged?() } }
        return renderer
    }

    var size: SIMD2<Double> {
        guard let v = view else { return SIMD2(1, 1) }
        return SIMD2(Double(v.bounds.width), Double(v.bounds.height))
    }

    func show(_ scene: SceneSnapshot) {
        guard let renderer else { return }
        // The selection stays on its bodies by name; what is gone leaves it.
        let names = Dictionary(scene.bodies.map { ($0.id, $0.name) }, uniquingKeysWith: { a, _ in a })
        let index = Dictionary(scene.bodies.map { ($0.name, $0.id) }, uniquingKeysWith: { a, _ in a })
        let kept = selections.compactMap { p -> Pick? in
            guard let name = bodyNames[p.body], let now = index[name] else { return nil }
            var p = p
            p.body = now
            return p
        }
        bodyNames = names
        renderer.load(scene)
        if kept != selections { selections = kept }
        lightSelection()
        renderer.grid = Self.grid(for: scene)
        sceneRevision = scene.revision
        lastScene = scene
        if !hasFramed, !scene.isEmpty {
            navigation.stop()
            renderer.camera.fit(min: scene.min, max: scene.max, aspect: size.x / max(size.y, 1), shift: Self.chromeShift)
            hasFramed = true
        }
        redraw()
    }

    func fit(_ scene: SceneSnapshot) {
        guard let renderer, let (lo, hi) = framed(scene) else { return }
        var target = renderer.camera
        target.fit(min: lo, max: hi, aspect: size.x / max(size.y, 1), shift: Self.chromeShift)
        fly(to: target)
    }

    /// When true (system Reduce Motion), camera flights jump straight to the target view.
    var reduceMotion = false

    /// Flies the view to `target` instead of jumping there (jumps immediately under Reduce Motion).
    func fly(to target: Camera) {
        guard let renderer else { return }
        if reduceMotion {
            navigation.stop()
            renderer.camera = target
            lastStep = nil
            redraw()
            return
        }
        navigation.fly(from: renderer.camera, to: target)
        lastStep = nil
        redraw()
    }

    /// Fits the design shown last (a two-finger double tap).
    func fitShown() {
        if let scene = lastScene { fit(scene) }
    }

    /// The camera now (nil before the viewport is up).
    var camera: Camera? { renderer?.camera }

    /// A turntable's frame: `start` turned about the world's up axis through `pivot` (the
    /// design's centre, so it stays put on screen).
    func turn(from start: Camera, by angle: Double, about pivot: SIMD3<Double>) {
        guard let renderer else { return }
        var cam = start
        cam.rotate(by: simd_quatd(angle: angle, axis: Camera.up), about: pivot)
        renderer.camera = cam
        redraw()
    }

    /// Cuts the view with a section plane (normal xyz, offset w), or nil for the whole design.
    func setSection(_ plane: SIMD4<Float>?) {
        renderer?.section = plane
        redraw()
    }

    /// Puts the camera back (after a preview).
    /// Draws a surface analysis over the model, or none.
    func setAnalysis(_ analysis: SurfaceAnalysis?) {
        renderer?.analysis = analysis
        redraw()
    }

    func setCamera(_ cam: Camera) {
        renderer?.camera = cam
        redraw()
    }

    /// What Fit and the standard views frame: the bodies and the sketches shown with them.
    func framed(_ scene: SceneSnapshot) -> (SIMD3<Double>, SIMD3<Double>)? {
        var points = shownSketches.flatMap { $0.curves.flatMap(\.points) }
        if !scene.isEmpty { points += [scene.min, scene.max] }
        guard let first = points.first else { return nil }
        return points.dropFirst().reduce((first, first)) { (simd_min($0.0, $1), simd_max($0.1, $1)) }
    }

    /// How much more of the screen the glass chrome covers at the top (the ribbon) than at the
    /// bottom (the navigation and History bars), as a fraction of its height: fitted designs
    /// centre in the clear space between them.
    static let chromeShift = 0.015

    // MARK: Sketching

    var isSketching: Bool { sketch != nil }

    /// Shows the sketch being edited; entering one turns the view to face its plane.
    func show(sketch next: SketchInfo?) {
        let entering = sketch == nil && next != nil
        if entering || next == nil {
            previousTool = nil
            ring = nil
        }
        sketch = next
        // A flat sketch turns the view square to its plane; a 3D sketch keeps the view in space.
        if entering, let next, !next.threeD { face(next) }
        if next == nil {
            dragFrame?.cancel()
            dragFrame = nil
            drawing.anchor = nil; drawing.cursor = nil; drawing.through = []; drawing.selected = []; drawn = nil; drawing.points3 = []; drawing.cursor3 = nil
            sketchDrag = nil; dragDownScreen = nil; pendingDragTarget = nil; wireDrag = nil; hoveredSketchEntity = nil; live = nil; snapped = nil
        }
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
        fly(to: cam)
    }

    /// The sketch point under screen point `p`, snapped as Shapr3D and Fusion infer it (see
    /// `SketchSnap`): onto a point, centre, midpoint or curve within `SketchDrawing.snap` screen
    /// points, lined up with a point, squared from a line's start, else on a grid that suits the
    /// zoom. With `grid` false, just where the ray meets the plane.
    func sketchPoint(_ p: SIMD2<Double>, grid: Bool = true) -> SIMD2<Double>? {
        guard let renderer, let s = sketch else { return nil }
        let cam = renderer.camera
        let (o, d) = cam.ray(through: p, size: size)
        let denom = simd_dot(d, s.normal)
        guard abs(denom) > 1e-9 else { return nil }
        let t = simd_dot(s.origin - o, s.normal) / denom
        guard t > 0 else { return nil }
        let hit = o + d * t
        guard grid else { return s.local(hit) }
        let mmPerPoint = cam.scale(atDepth: cam.depth(of: hit), height: size.y)
        drawing.step = SketchDrawing.gridStep(mmPerPoint: mmPerPoint)
        let squares = [.line, .slot, .edgePolygon].contains(drawing.tool)
        let found = SketchSnap.find(s.local(hit), in: snapTargets, tolerance: SketchDrawing.snap * mmPerPoint,
                                    anchor: squares ? drawing.anchor : nil, step: drawing.step)
        snapped = found
        return found.point
    }

    /// Preserve fine Pencil strokes when grid rounding would erase a line or distort a small shape.
    private func drawingEndpoint(_ p: SIMD2<Double>, pencil: Bool) -> SIMD2<Double>? {
        guard let point = sketchPoint(p) else { return nil }
        guard pencil, let anchor = drawing.anchor, snapped?.kind == .grid else { return point }
        let rectangle = drawing.tool == .rectangle || drawing.tool == .centerRectangle
        let collapsedLine = drawing.tool == .line && simd_distance(anchor, point) < 1e-6
        guard collapsedLine || drawing.tool == .circle || (rectangle && (anchor.x == point.x || anchor.y == point.y)),
              let raw = sketchPoint(p, grid: false) else { return point }
        if drawing.tool == .circle {
            guard simd_distance(anchor, raw) < drawing.step else { return point }
            // The circle command rounds its radius separately from the endpoint.
            drawing.step = 0
        }
        snapped = SketchSnap(point: raw, kind: .free)
        return raw
    }

    /// Shows the shape's size by the finger at `p` (view points), or nothing.
    private func showLive(_ p: SIMD2<Double>) {
        // Nothing to show until the shape has a size.
        guard let a = drawing.anchor, let c = drawing.cursor, simd_distance(a, c) > 1e-9 else { live = nil; return }
        live = drawing.live(to: c).map { ($0, p) }
    }

    /// Where a 3D tool's point lands under screen point `p`: on a 3D point already drawn (or
    /// a sketch point) within `SketchDrawing.snap` screen points, exactly; else on the model under
    /// the finger (a face or an edge); else on the sketch plane.
    func point3(_ p: SIMD2<Double>) -> SIMD3<Double>? {
        guard let renderer, let s = sketch else { return nil }
        let cam = renderer.camera
        let ends = s.wires.flatMap { w in [w.points.first, w.points.last].compactMap { $0 } } + drawing.points3 + s.points.map(\.world)
        let near = ends.compactMap { e in cam.project(e, size: size).map { (e, simd_distance($0, p)) } }
            .filter { $0.1 <= SketchDrawing.snap }.min { $0.1 < $1.1 }
        if let (e, _) = near { return e }
        if let hit = renderer.pick(at: CGPoint(x: p.x, y: p.y), viewSize: CGSize(width: size.x, height: size.y), kinds: [.face, .edge]) {
            return hit.point
        }
        guard let q = sketchPoint(p, grid: false) else { return nil }
        return s.world(q)
    }

    func sketchDown(_ p: SIMD2<Double>) {
        if drawing.tool.isThreeD {
            drawing.cursor3 = point3(p)
            updateOverlays()
            redraw()
            return
        }
        if drawing.tool == .select {
            guard let s = sketch, let cam = renderer?.camera else { return }
            let project = { (q: SIMD3<Double>) in cam.project(q, size: self.size) }
            if s.threeD, let hit = s.wirePoint(near: p, radius: 18, project: project) {
                wireDrag = (hit.wire, hit.index, hit.world, hit.world)
                dragDownScreen = p
                return
            }
            if let q = sketchPoint(p, grid: false),
               let drag = SketchDrag.begin(at: q, screen: p, in: s, selected: drawing.selected, hitRadius: 18, project: project) {
                sketchDrag = drag
                dragDownScreen = p
                pendingDragTarget = nil
            }
            return
        }
        if drawing.tool.modifies { return }
        guard let q = sketchPoint(p) else { return }
        shapeStartedThisTouch = drawing.anchor == nil
        if drawing.anchor == nil { drawing.anchor = q }
        drawing.cursor = q
        showLive(p)
        updateOverlays()
        redraw()
    }

    /// Pointer hover in Sketch mode (macOS mouseMoved / iPad trackpad): highlights grabbable
    /// points and curves in Select mode, or updates the rubber band for drawing tools.
    func sketchHover(_ p: SIMD2<Double>) {
        if drawing.tool == .select {
            guard let s = sketch, let cam = renderer?.camera else { return }
            let project = { (q: SIMD3<Double>) in cam.project(q, size: self.size) }
            let hit = s.point(near: p, radius: 16, project: project) ?? s.curve(near: p, radius: 16, project: project)
            if hit != hoveredSketchEntity {
                hoveredSketchEntity = hit
                updateOverlays()
                redraw()
            }
            return
        }
        sketchMove(p)
    }

    func sketchMove(_ p: SIMD2<Double>, pencil: Bool = false) {
        if drawing.tool.isThreeD {
            drawing.cursor3 = point3(p)
            updateOverlays()
            redraw()
            return
        }
        if drawing.tool == .select {
            if let w = wireDrag, let renderer {
                let cam = renderer.camera
                let target = dragPosition(p, from: w.startWorld, camera: cam)
                let (o, d) = cam.ray(through: target, size: size)
                let denom = simd_dot(d, cam.back)
                if abs(denom) > 1e-9 {
                    let t = simd_dot(w.startWorld - o, cam.back) / denom
                    if t > 0 {
                        wireDrag?.currentWorld = o + d * t
                        updateOverlays()
                        redraw()
                    }
                }
                return
            }
            guard var drag = sketchDrag, let s = sketch, let renderer else { return }
            if !drag.moved, let down = dragDownScreen, simd_distance(p, down) <= 4 { return }
            drag.moved = true
            let cam = renderer.camera
            let target = drag.isPoint ? dragPosition(p, from: s.world(drag.startLocal), camera: cam) : p
            guard let raw = sketchPoint(target, grid: false) else { return }
            let worldRaw = s.world(raw)
            let mmPerPoint = cam.scale(atDepth: max(cam.depth(of: worldRaw), 1e-6), height: size.y)
            let step = SketchDrawing.gridStep(mmPerPoint: mmPerPoint)
            let targets = drag.isPoint ? SnapTargets(s, excludingPointID: drag.entity) : snapTargets
            var found = SketchSnap.find(raw, in: targets, tolerance: SketchDrawing.snap * mmPerPoint, anchor: drag.startLocal, step: step)
            // Preserve a fine Pencil adjustment inside the starting grid cell.
            if pencil, drag.isPoint, found.kind == .grid, simd_distance(found.point, drag.startLocal) < 1e-9 {
                found = SketchSnap(point: raw, kind: .free)
            }
            snapped = found
            drag.snapPointID = (drag.isPoint && found.kind == .point) ? s.pointID(at: found.point, excluding: drag.entity) : nil
            sketchDrag = drag
            live = (drag.liveLabel(to: found.point), p)
            enqueueSketchDrag(to: found.point, screen: p)
            updateOverlays()
            redraw()
            return
        }
        if drawing.tool.modifies { return }
        guard let q = drawingEndpoint(p, pencil: pencil) else { return }
        drawing.cursor = q
        showLive(p)
        updateOverlays()
        redraw()
    }

    /// A fingertip can land beside a vertex. Move it by the finger's travel before snapping.
    private func dragPosition(_ p: SIMD2<Double>, from vertex: SIMD3<Double>, camera: Camera) -> SIMD2<Double> {
        #if os(iOS)
        if let down = dragDownScreen, let start = camera.project(vertex, size: size) {
            return start + (p - down)
        }
        #endif
        return p
    }

    private func enqueueSketchDrag(to local: SIMD2<Double>, screen: SIMD2<Double>) {
        if dragFrame != nil {
            pendingDragTarget = (local, screen)
            return
        }
        guard let drag = sketchDrag, let onDrag = onSketchDrag else { return }
        let params = drag.params(to: local)
        dragFrame = Task { @MainActor [weak self] in
            guard !Task.isCancelled else { return }
            let reply = await onDrag(params)
            guard let self, !Task.isCancelled else { return }
            self.dragFrame = nil
            if var active = self.sketchDrag {
                if let at = reply.at { active.fromLocal = at }
                active.reached = reply.reached
                self.sketchDrag = active
                self.live = (active.liveLabel(to: local), screen)
            }
            if let updated = reply.sketch {
                self.sketch = updated
                self.updateOverlays()
                self.redraw()
            }
            if let next = self.pendingDragTarget, self.sketchDrag != nil {
                self.pendingDragTarget = nil
                self.enqueueSketchDrag(to: next.local, screen: next.screen)
            }
        }
    }

    /// Cancels an active live sketch drag (e.g. a second finger dropped down to zoom mid-drag).
    func sketchCancel() {
        if sketchDrag != nil {
            dragFrame?.cancel()
            dragFrame = nil
        }
        wireDrag = nil
        dragDownScreen = nil
        pendingDragTarget = nil
        drawing.cancelPreview(startedHere: shapeStartedThisTouch)
        shapeStartedThisTouch = false
        let cancelDrag = sketchDrag?.moved == true
        sketchDrag = nil
        live = nil
        snapped = nil
        if cancelDrag {
            Task { @MainActor [weak self] in
                await self?.onSketchDragCancel?()
            }
        }
        updateOverlays()
        redraw()
    }

    /// The end of a touch: a drag draws from where it began to here; a tap adds a point, and
    /// a tap on the line's last point ends the line.
    func sketchUp(_ p: SIMD2<Double>, dragged: Bool, pencil: Bool = false) {
        if drawing.tool.isThreeD {
            // Each tap a point in space: a 3D line's next segment, a 3D spline's next point.
            if let q = point3(p), let command = drawing.add3D(q) { onCommand?(command.name, command.params) }
            drawing.cursor3 = drawing.points3.isEmpty ? nil : drawing.cursor3
            updateOverlays()
            redraw()
            return
        }
        if drawing.tool == .select {
            dragDownScreen = nil
            if let w = wireDrag {
                wireDrag = nil
                if dragged, simd_distance(w.currentWorld, w.startWorld) > 1e-6 {
                    let q = w.currentWorld
                    onCommand?("sketch.move3d", ["wire": w.wire, "index": w.index, "to": [q.x, q.y, q.z]])
                }
                updateOverlays()
                redraw()
                return
            }
            if let drag = sketchDrag, dragged || drag.moved {
                let endParams = drag.endParams()
                let finalTarget = pendingDragTarget
                sketchDrag = nil
                pendingDragTarget = nil
                live = nil
                snapped = nil
                Task { @MainActor [weak self] in
                    guard let self else { return }
                    if let target = finalTarget, let onDrag = self.onSketchDrag {
                        _ = await onDrag(drag.params(to: target.local))
                    }
                    await self.onSketchDragEnd?(endParams)
                }
                updateOverlays()
                redraw()
                return
            }
            sketchDrag = nil
            // A tap picks the point under it (a corner, an end, a centre), else the curve, or
            // takes it out again; a tap on nothing clears.
            guard !dragged, let s = sketch, let cam = renderer?.camera else { return }
            let project = { (q: SIMD3<Double>) in cam.project(q, size: self.size) }
            if let id = s.point(near: p, radius: 18, project: project) ?? s.curve(near: p, radius: 18, project: project) {
                if let i = drawing.selected.firstIndex(of: id) { drawing.selected.remove(at: i) } else { drawing.selected.append(id) }
            } else {
                drawing.selected = []
            }
            updateOverlays()
            redraw()
            return
        }
        if drawing.tool.modifies {
            // A tap picks the curve under it; the point is where it landed, off the grid.
            guard !dragged, let s = sketch, let cam = renderer?.camera, let q = sketchPoint(p, grid: false) else { return }
            let id = s.curve(near: p, radius: 16, project: { cam.project($0, size: size) })
            if let command = drawing.modify(curve: id, at: q) { onCommand?(command.name, command.params) }
            updateOverlays()
            redraw()
            return
        }
        guard let q = drawingEndpoint(p, pencil: pencil && dragged) else { return }
        if drawing.tool.isOneTap {
            // A point, or a line of text, is one tap.
            if let command = drawing.command(to: q) { onCommand?(command.name, command.params) }
            drawing.anchor = nil
        } else if drawing.tool == .spline, let a = drawing.anchor, !dragged, simd_distance(a, q) < 1e-6,
                  let command = drawing.spline(closed: true) {
            // Back on its first point: a closed spline.
            onCommand?(command.name, command.params)
            drawing.anchor = nil
            drawing.through = []
        } else if !dragged && shapeStartedThisTouch {
            drawing.cursor = q
        } else if let a = drawing.anchor, !dragged, simd_distance(a, q) < 1e-6 {
            drawing.anchor = nil
            drawing.through = []
        } else if drawing.tool == .tangentArc, drawing.anchor != nil, !dragged, let s = sketch {
            // On from the end tapped first, if a line or arc ends there.
            if let command = drawing.tangentArc(to: q, on: s) { onCommand?(command.name, command.params) }
            drawing.anchor = nil
        } else if drawing.wantsMore(after: q) {
            // A middle point of a three-point shape.
            drawing.through.append(q)
        } else if let command = drawing.command(to: q) {
            onCommand?(command.name, command.params)
            drawing.anchor = drawing.tool == .line ? q : nil
            drawing.through = []
        }
        shapeStartedThisTouch = false
        drawing.cursor = q
        if drawing.anchor == nil { live = nil; snapped = nil } else { showLive(p) }
        updateOverlays()
        redraw()
    }

    /// Finishes the spline being drawn, open, through the points tapped.
    func finishSpline() {
        if drawing.tool == .spline3d {
            if let command = drawing.spline3D() { onCommand?(command.name, command.params) }
        } else if let command = drawing.spline(closed: false) {
            onCommand?(command.name, command.params)
        }
        endShape()
    }

    /// Step back within a draft without undoing an already committed segment.
    func backOnePoint() {
        guard isSketching, drawing.hasDraftPoint else { return }
        if !drawing.points3.isEmpty { drawing.points3.removeLast() }
        else if !drawing.through.isEmpty { drawing.through.removeLast() }
        else { drawing.anchor = nil }
        drawing.cursor = nil
        drawing.cursor3 = nil
        live = nil
        snapped = nil
        updateOverlays()
        redraw()
    }

    /// Ends the shape in progress (a line's chain), keeping the tool.
    func endShape() {
        drawing.anchor = nil
        drawing.through = []
        drawing.points3 = []
        drawing.cursor3 = nil
        live = nil
        snapped = nil
        updateOverlays()
        redraw()
    }

    private func updateOverlays() {
        guard let renderer else { return }
        placeConstraintMarks()
        // Each segment's two ends, flat, into one array made once: this runs every frame of an
        // orbit, and an array per segment was four times slower (1.19 ms against 0.29 for
        // 50,000 points, measured).
        func segments(_ lines: [[SIMD3<Double>]]) -> [Float] {
            var out: [Float] = []
            out.reserveCapacity(lines.reduce(0) { $0 + max($1.count - 1, 0) } * 6)
            for line in lines where line.count > 1 {
                for i in 1..<line.count {
                    let a = line[i - 1], b = line[i]
                    out.append(Float(a.x)); out.append(Float(a.y)); out.append(Float(a.z))
                    out.append(Float(b.x)); out.append(Float(b.y)); out.append(Float(b.z))
                }
            }
            return out
        }
        // The point the design turns about, while it turns: a small screen-sized cross.
        var pivotMark: [[SIMD3<Double>]] = []
        if let pivot = navigation.pivot {
            let cam = renderer.camera
            let k = cam.scale(atDepth: max(cam.depth(of: pivot), 1e-6), height: size.y) * 7
            pivotMark = [[pivot - cam.right * k, pivot + cam.right * k], [pivot - cam.upward * k, pivot + cam.upward * k]]
        }
        let picked = dialogPicks.filter { $0.kind == .curve }
        // A picked sketch (no curve: Loft's sections, Sweep's profile) lights whole; a picked path
        // curve lights alone.
        let isLit = { (s: ShownSketch, c: ShownCurve) in picked.contains { $0.sketch == s.name && ($0.curve == nil || $0.curve == c.id) } }
        let all = shownSketches.flatMap { s in s.curves.map { (s, $0) } }
        renderer.sceneLines = [
            (segments(all.filter { !isLit($0.0, $0.1) }.map(\.1.points)), SIMD4(0.80, 0.82, 0.86, sketch == nil ? 0.95 : 0.6), 1.5),
            (segments(all.filter { isLit($0.0, $0.1) }.map(\.1.points)), SIMD4(1, 1, 1, 1), 3.5),
            (segments(markers), SIMD4(1, 1, 1, 1), 2.5),
            (segments(ConstructionItem.drawn(construction, size: constructionSize)), SIMD4(0.95, 0.62, 0.25, 0.9), 1.5),
        ]
        guard let s = sketch else {
            // Outside a sketch: the profiles offered for Extrude, picked ones bright.
            let closed = { (r: [SIMD3<Double>]) in r + r.prefix(1) }
            let rings = { (p: SketchProfile) in [closed(p.outline)] + p.holes.map(closed) }
            // The pull handle: the extrusion as lines, and the arrow to drag (a shaft, a head
            // and a square grip at its tip, sized on screen).
            var handle: [[SIMD3<Double>]] = []
            var outcome: [[SIMD3<Double>]] = []
            let cam = renderer.camera
            let arrow = { (h: PullHandle) -> [[SIMD3<Double>]] in
                let k = cam.scale(atDepth: max(cam.depth(of: h.tip), 1e-6), height: self.size.y)
                let side = simd_length(simd_cross(cam.back, h.normal)) > 1e-6 ? simd_normalize(simd_cross(cam.back, h.normal)) : cam.right
                let head = h.distance >= 0 ? -h.normal : h.normal
                return [[h.base, h.tip],
                        [h.tip, h.tip + (head * 1.6 + side) * 7 * k], [h.tip, h.tip + (head * 1.6 - side) * 7 * k],
                        [h.tip + (side + cam.upward) * 5 * k, h.tip + (side - cam.upward) * 5 * k, h.tip + (-side - cam.upward) * 5 * k,
                         h.tip + (-side + cam.upward) * 5 * k, h.tip + (side + cam.upward) * 5 * k]]
            }
            var gizmoLines: [(points: [Float], color: SIMD4<Float>, width: Float)] =
                gizmo.compactMap { a in gizmoHandle(a).map { (segments(arrow($0)), a.color, 3.5) } }
            if let t = gizmoTurn { gizmoLines.append((segments([turnRing(t)]), SIMD4(0.96, 0.80, 0.36, 1), 3)) }
            if let h = pullHandle {
                handle = arrow(h)
                let chosen = pickedProfiles.isEmpty ? profiles : pickedProfiles.sorted().filter { $0 < profiles.count }.map { profiles[$0] }
                if pullOutlinesProfiles { outcome = h.preview(chosen) }
            }
            renderer.overlays = [
                (segments(outcome), SIMD4(0.9, 0.92, 0.95, 0.55), 1.25),
                (segments(handle), SIMD4(1, 1, 1, 1), 3),
                (segments(profiles.indices.filter { !pickedProfiles.contains($0) }.flatMap { rings(profiles[$0]) }), SIMD4(0.75, 0.78, 0.82, 0.8), 1.25),
                (segments(pickedProfiles.sorted().flatMap { rings(profiles[$0]) }), SIMD4(0.97, 0.98, 1.0, 1), 3),
                (segments(pointMarkers), SIMD4(1, 1, 1, 1), 3),
                (segments(pivotMark), SIMD4(1, 1, 1, 0.9), 2.5),
            ] + gizmoLines
            return
        }
        // What the point being drawn snapped to: dashed guides from the points it lines up
        // with, and a mark at screen size (a square on a point, a circle on a centre, a
        // triangle on a midpoint, a cross on a curve).
        var guides: [[SIMD3<Double>]] = []
        var mark: [[SIMD3<Double>]] = []
        if let found = snapped, (drawing.tool != .select || sketchDrag != nil), !drawing.tool.modifies {
            let cam = renderer.camera
            let at = s.world(found.point)
            let k = cam.scale(atDepth: max(cam.depth(of: at), 1e-6), height: size.y)
            let (x, y) = (s.xAxis * k, s.yAxis * k)
            for g in found.guides {
                let (a, b) = (s.world(g.from), s.world(g.to))
                let length = simd_distance(a, b), dash = 6 * k, gap = 4 * k
                guard length > 1e-9 else { continue }
                var t = 0.0
                while t < length {
                    guides.append([a + (b - a) * (t / length), a + (b - a) * (min(t + dash, length) / length)])
                    t += dash + gap
                }
            }
            let r = 6.0
            switch found.kind {
            case .point:
                mark = [[at + (-x - y) * r, at + (x - y) * r, at + (x + y) * r, at + (-x + y) * r, at + (-x - y) * r]]
            case .center:
                mark = [(0...24).map { at + (x * cos(Double($0) * .pi / 12) + y * sin(Double($0) * .pi / 12)) * r }]
            case .midpoint:
                mark = [[at + y * r * 1.2, at + (x * 1.04 - y * 0.6) * r, at + (-x * 1.04 - y * 0.6) * r, at + y * r * 1.2]]
            case .onCurve:
                mark = [[at + (-x - y) * r * 0.8, at + (x + y) * r * 0.8], [at + (-x + y) * r * 0.8, at + (x - y) * r * 0.8]]
            case .aligned, .squared, .grid, .free:
                break
            }
        }
        renderer.overlays = [
            (segments(guides), SIMD4(0.85, 0.87, 0.9, 0.75), 1.25),
            (segments(mark), SIMD4(1, 1, 1, 1), 2),
            (segments(s.curves.filter(\.reference).map(\.points)), SIMD4(0.55, 0.58, 0.62, 0.7), 1),
            (segments(s.curves.filter { $0.construction && !$0.reference }.map(\.points)), SIMD4(0.95, 0.62, 0.25, 1), 1.25),
            // What can still move bright, what constraints hold muted (as Fusion shows free curves
            // apart from held ones): the eye goes to what is left to constrain.
            (segments(s.curves.filter { !$0.construction && !$0.reference && !$0.determined }.map(\.points)), SIMD4(0.97, 0.98, 1.0, 1), 2),
            (segments(s.curves.filter { !$0.construction && !$0.reference && $0.determined }.map(\.points)), SIMD4(0.62, 0.66, 0.72, 1), 2),
            // The 3D curves: drawn ones bright, those taken from the model dim.
            (segments(s.wires.filter { !$0.reference }.map(\.points)), SIMD4(0.97, 0.98, 1.0, 1), 2.25),
            (segments(s.wires.filter(\.reference).map(\.points)), SIMD4(0.55, 0.58, 0.62, 0.7), 1),
            (segments(drawing.preview(on: s)), SIMD4(0.97, 0.98, 1.0, 1), 2),
            // Hovered or actively dragged curve highlight.
            (segments(s.curves.filter { $0.id == hoveredSketchEntity || $0.id == sketchDrag?.entity }.map(\.points)), SIMD4(1.0, 1.0, 1.0, 0.9), 4),
            (segments(s.curves.filter { drawing.selected.contains($0.id) }.map(\.points)), SIMD4(1.0, 1.0, 1.0, 1), 5),
            // Grabbable sketch vertex handles: free points bright, held ones muted; selected/dragged/hovered emphasized.
            (segments(s.points.indices.filter { i in
                let det = i < s.pointDetermined.count && s.pointDetermined[i]
                let id = i < s.pointIDs.count ? s.pointIDs[i] : ""
                return !det && !drawing.selected.contains(id) && id != sketchDrag?.entity && id != hoveredSketchEntity
            }.map { i -> [SIMD3<Double>] in
                let c = s.points[i].world
                let k = renderer.camera.scale(atDepth: max(renderer.camera.depth(of: c), 1e-6), height: size.y) * (drawing.tool == .select ? 4.0 : 2.8)
                let (x, y) = (s.xAxis * k, s.yAxis * k)
                return [c - x - y, c + x - y, c + x + y, c - x + y, c - x - y]
            }), SIMD4(0.97, 0.98, 1.0, 0.95), 2.0),
            (segments(s.points.indices.filter { i in
                let det = i < s.pointDetermined.count && s.pointDetermined[i]
                let id = i < s.pointIDs.count ? s.pointIDs[i] : ""
                return det && !drawing.selected.contains(id) && id != sketchDrag?.entity && id != hoveredSketchEntity
            }.map { i -> [SIMD3<Double>] in
                let c = s.points[i].world
                let k = renderer.camera.scale(atDepth: max(renderer.camera.depth(of: c), 1e-6), height: size.y) * 3.0
                let (x, y) = (s.xAxis * k, s.yAxis * k)
                return [c - x - y, c + x - y, c + x + y, c - x + y, c - x - y]
            }), SIMD4(0.62, 0.66, 0.72, 0.85), 1.75),
            // Picked, hovered or dragged points: larger bright square handle.
            (segments(s.points.indices.filter { i in
                guard i < s.pointIDs.count else { return false }
                let id = s.pointIDs[i]
                return drawing.selected.contains(id) || id == sketchDrag?.entity || id == hoveredSketchEntity
            }.map { i -> [SIMD3<Double>] in
                let c = s.points[i].world
                let k = renderer.camera.scale(atDepth: max(renderer.camera.depth(of: c), 1e-6), height: size.y) * 6.5
                let (x, y) = (s.xAxis * k, s.yAxis * k)
                return [c - x - y, c + x - y, c + x + y, c - x + y, c - x - y]
            }), SIMD4(1.0, 1.0, 1.0, 1), 2.75),
            // Live 3D wire vertex drag rubber-band preview.
            (segments(wireDrag.map { [[$0.startWorld, $0.currentWorld]] } ?? []), SIMD4(1.0, 1.0, 1.0, 0.9), 2.5),
            (segments(pointMarkers), SIMD4(1, 1, 1, 1), 3),
        ]
    }

    /// A standard view (Front, Top, Isometric…) of the design, from the same distance.
    func setView(_ name: String, scene: SceneSnapshot) {
        guard let renderer else { return }
        navigation.stop()
        let angles: [String: (Double, Double)] = [
            "Front": (0, 0), "Back": (.pi, 0), "Left": (-.pi / 2, 0), "Right": (.pi / 2, 0),
            "Top": (0, .pi / 2 - 1e-6), "Bottom": (0, -.pi / 2 + 1e-6), "Isometric": (-.pi / 4, 0.6155),
        ]
        guard let (yaw, pitch) = angles[name] else { return }
        setView(yaw: yaw, pitch: pitch, scene: scene)
    }

    /// The view from the orientation cube's `part` (a face, edge or corner), fitted.
    func view(from part: SIMD3<Int>, scene: SceneSnapshot) {
        let (yaw, pitch) = CubeGeometry.angles(for: part)
        setView(yaw: yaw, pitch: pitch, scene: scene)
    }

    /// Flies to the view at `yaw` and `pitch` (`Camera.looking`), fitted to the design.
    private func setView(yaw: Double, pitch: Double, scene: SceneSnapshot) {
        guard let renderer else { return }
        let cam = renderer.camera
        let distance = simd_distance(cam.eye, cam.focus)
        var next = Camera.looking(at: cam.focus, distance: distance, yaw: yaw, pitch: pitch)
        next.fov = cam.fov
        if let (lo, hi) = framed(scene) { next.fit(min: lo, max: hi, aspect: size.x / max(size.y, 1), shift: Self.chromeShift) }
        fly(to: next)
    }

    /// A ground grid suited to the design: a 1-2-5 step about a tenth of its size, twenty steps
    /// each way from the origin, every fifth line major.
    static func grid(for scene: SceneSnapshot) -> (minor: [Float], major: [Float]) {
        let size = scene.isEmpty ? 100 : max(simd_reduce_max(scene.max - scene.min), 1)
        let raw = size / 10
        let base = pow(10, floor(log10(raw)))
        let step = [1.0, 2, 5, 10].map { $0 * base }.first { $0 >= raw } ?? base * 10
        let n = 20
        var minor: [Float] = [], major: [Float] = []
        for i in -n...n {
            let t = Float(Double(i) * step), e = Float(Double(n) * step)
            let lines: [Float] = [t, -e, 0, t, e, 0, -e, t, 0, e, t, 0]
            if i % 5 == 0 { major += lines } else { minor += lines }
        }
        return (minor, major)
    }

    func redraw(notify: Bool = true) {
        if let cam = renderer?.camera {
            cubePose.axes = [SIMD3<Double>(1, 0, 0), SIMD3(0, 1, 0), SIMD3(0, 0, 1)].map { a in
                (SIMD2(simd_dot(a, cam.right), -simd_dot(a, cam.upward)), simd_dot(a, cam.back))
            }
        }
        // Notify before Metal redraws so clearing a live ray-traced overlay restores Metal's
        // model pass in the very same frame without flickering.
        if notify { onViewportChanged?() }
        view?.setNeedsDisplayCompat()
    }

    /// Shows only the studio backdrop in Metal while a progressive ray-traced frame is overlaid.
    func setBackdropOnly(_ on: Bool) {
        guard let renderer, renderer.backdropOnly != on else { return }
        renderer.backdropOnly = on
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
            if navigation.pivot != nil || !navigation.isAnimating { updateOverlays() }
            // Schedule on the next run-loop turn so iOS MTKView (isPaused = true) never drops a
            // setNeedsDisplay() issued while still inside draw(in:).
            DispatchQueue.main.async { [weak self] in self?.redraw() }
        }
    }

    // MARK: Input, in view points

    /// The light appearance's 3D view (a pale ground, lines in ink), or the graphite one.
    func setLightView(_ light: Bool) {
        guard let renderer, renderer.lightView != light else { return }
        renderer.lightView = light
        redraw()
    }

    /// The Render workspace's live studio (nil: the modelling look). The model is lit by the
    /// scene's environment, on its backdrop, with a shadow on the floor.
    func setStudio(_ studio: Studio?) {
        guard let renderer, renderer.studio != studio else { return }
        renderer.studio = studio
        redraw()
    }

    /// How big construction is drawn: about the model's size (60 mm with nothing in the design).
    private var constructionSize: Double {
        guard let s = lastScene, !s.isEmpty else { return 60 }
        return max(simd_length(s.max - s.min) * 0.6, 10)
    }

    /// What a finger held on the model offers: everything under it, front to back.
    struct HoldMenu: Equatable {
        let at: SIMD2<Double>
        let picks: [Pick]
    }

    /// The hold menu shown, or nil.
    @Published var holdMenu: HoldMenu?
    /// The command ring, held open on empty space at this point (view points), or nil.
    @Published var ring: SIMD2<Double>?
    var pencilCommandsEnabled = true

    func toggleTools(at point: SIMD2<Double>? = nil) {
        guard !previewing, dialogTakes == nil, holdMenu == nil else { return }
        ring = ring == nil ? (point ?? size / 2) : nil
    }

    /// An accidental Pencil gesture must never discard a partially drawn shape.
    func switchToPreviousTool() {
        guard let sketch, let previousTool, !previousTool.isThreeD || sketch.threeD,
              drawing.anchor == nil, drawing.points3.isEmpty, drawing.through.isEmpty,
              ring == nil, sketchDrag == nil, wireDrag == nil else { return }
        drawing.tool = previousTool
        endShape()
    }

    /// A finger held still at `p`: lists everything under it, front to back, so what is
    /// hidden behind can be picked (as Select Other does in Fusion). False when nothing is
    /// there, or a sketch is being drawn.
    func hold(_ p: SIMD2<Double>) -> Bool {
        guard let renderer, !isSketching else { return false }
        #if os(iOS)
        // Resting on a handle before pulling it must leave the drag available.
        if grabsHandle(p) || gizmo.compactMap(gizmoHandle).contains(where: { grabs($0, p) }) { return false }
        if let turn = gizmoTurn, grabsTurn(turn, at: p) { return false }
        #endif
        let (o, d) = renderer.camera.ray(through: p, size: size)
        var picks = PickStack.under(lastScene?.bodies ?? [], origin: o, direction: d)
        if let takes = dialogTakes { picks = picks.filter { takes($0) || takes($0.wholeBody) } }
        // Nothing under the finger: the command ring, unless a dialog is open.
        if picks.isEmpty, dialogTakes == nil {
            navigation.stop()
            ring = p
            return true
        }
        guard !picks.isEmpty else { return false }
        navigation.stop()
        holdMenu = HoldMenu(at: p, picks: picks)
        return true
    }

    /// The hold menu's choice: into the open dialog's field, else selected (added to the
    /// selection when adding).
    func choose(_ pick: Pick) {
        holdMenu = nil
        renderer?.hover = nil
        if let takes = dialogTakes {
            if takes(pick) { onDialogPick?(pick) } else if takes(pick.wholeBody) { onDialogPick?(pick.wholeBody) }
            return
        }
        select(pick, extend: adding)
    }

    /// Lights what a hold menu row is about, while the finger is on it.
    func preview(_ pick: Pick?) {
        guard let renderer, renderer.hover != pick else { return }
        renderer.hover = pick
        redraw()
    }

    func pick(_ p: SIMD2<Double>, kinds: Set<Pick.Kind> = [.face, .edge]) -> Pick? {
        renderer?.pick(at: CGPoint(x: p.x, y: p.y), viewSize: CGSize(width: size.x, height: size.y), kinds: kinds)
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

    /// A dialog's result is on show: a tap for the dialog first puts the design back, so it
    /// picks what is really there, not the preview (see `restForPick`).
    var previewing = false { didSet { if previewing != oldValue { lightSelection() } } }
    /// Puts the design back from its preview, then taps at the point again.
    var restForPick: ((SIMD2<Double>) -> Void)?

    func tap(_ p: SIMD2<Double>, extend: Bool = false) {
        navigation.stop()
        if previewing, dialogTakes != nil, let rest = restForPick {
            previewing = false
            rest(p)
            return
        }
        // A dialog that takes sketch curves (Loft, Sweep) gets the nearest shown one first.
        if let takes = dialogTakes, let renderer, let curve = ShownSketch.curve(in: shownSketches, near: p, radius: 22,
                                                                               project: { [size] in renderer.camera.project($0, size: size) }),
           takes(curve) {
            onDialogPick?(curve)
            return
        }
        if let i = profile(at: p) {
            if pickedProfiles.contains(i) { pickedProfiles.remove(i) } else { pickedProfiles.insert(i) }
            updateOverlays()
            redraw()
            return
        }
        // A dialog's field says what it takes: the filter is for selecting.
        if let takes = dialogTakes {
            if let hit = pick(p), takes(hit) { onDialogPick?(hit) }
            return
        }
        var hit = pick(p, kinds: filter.kinds)
        let now = ProcessInfo.processInfo.systemUptime
        // A second tap on the same body, quickly and close by, takes the whole body (as a double
        // click does in Fusion); under the Body filter every tap does.
        if let h = hit, let last = lastTap, now - last.time < 0.4, simd_distance(last.at, p) < 24, last.pick.body == h.body,
           last.pick.kind != .body {
            selections.removeAll { $0.same(as: last.pick) }
            hit = h.wholeBody
            lastTap = nil
        } else {
            lastTap = hit.map { (now, p, $0) }
            if filter == .body { hit = hit?.wholeBody }
        }
        select(hit, extend: extend || adding)
    }

    /// Selects `pick`: in place of the selection, or toggled in it when `extend`ing. Nothing
    /// (a tap on empty space) clears the selection unless extending.
    func select(_ pick: Pick?, extend: Bool = false) {
        let next = Selection.picking(pick, in: selections, extend: extend)
        guard next != selections else { return }
        selections = next
        lightSelection()
    }

    /// Selects body `index` (from the Browser), alone or toggled in the selection.
    func selectBody(_ index: Int, extend: Bool = false) {
        select(.body(index), extend: extend)
    }

    /// Selects these bodies and nothing else (Select All).
    func selectBodies(_ indices: [Int]) {
        selections = indices.map { .body($0) }
        lightSelection()
    }

    func clearSelection() {
        guard !selections.isEmpty else { return }
        selections = []
        lightSelection()
    }

    /// Lights what is selected, or what the open dialog holds.
    private func lightSelection() {
        // Sketch curves are lit by the overlays; the renderer lights bodies, faces and edges.
        // A previewed result numbers its faces and edges anew: the picks (made on the design at
        // rest) would light the wrong ones, so the preview itself shows what was picked.
        renderer?.selection = previewing ? [] : dialogPicks.isEmpty ? selections : dialogPicks.filter { $0.kind != .curve }
        redraw(notify: false)
    }

    func hover(_ p: SIMD2<Double>?) {
        guard let renderer else { return }
        if p == nil, isSketching, sketchDrag == nil, wireDrag == nil {
            hoveredSketchEntity = nil
            drawing.cursor = nil
            drawing.cursor3 = nil
            live = nil
            snapped = nil
            updateOverlays()
            redraw()
        }
        // Under a dialog the pointer shows what a tap would give it; else what the filter selects.
        var hit = p.flatMap { pick($0, kinds: dialogTakes == nil ? filter.kinds : [.face, .edge]) }
        if dialogTakes == nil, filter == .body { hit = hit?.wholeBody }
        if hit != renderer.hover {
            renderer.hover = hit
            redraw(notify: false)
        }
    }

    func beginOrbit(_ p: SIMD2<Double>) {
        guard let renderer else { return }
        let anchor = Navigation.anchor(at: p, pick: pick(p), camera: renderer.camera, size: size)
        navigation.beginOrbit(at: p, camera: renderer.camera, anchor: anchor, time: ProcessInfo.processInfo.systemUptime)
        updateOverlays()
    }

    func moveOrbit(_ p: SIMD2<Double>) {
        guard let renderer, let cam = navigation.moveOrbit(to: p, size: size, time: ProcessInfo.processInfo.systemUptime) else { return }
        renderer.camera = cam
        updateOverlays()
        redraw()
    }

    func endOrbit() {
        navigation.endOrbit(time: ProcessInfo.processInfo.systemUptime)
        lastStep = nil
        updateOverlays()
        redraw()
    }

    func beginGrab(_ a: SIMD2<Double>, _ b: SIMD2<Double>) {
        guard let renderer else { return }
        let centre = (a + b) / 2
        let anchor = Navigation.anchor(at: centre, pick: pick(centre), camera: renderer.camera, size: size)
        navigation.beginGrab(a, b, camera: renderer.camera, anchor: anchor, time: ProcessInfo.processInfo.systemUptime)
    }

    func moveGrab(_ a: SIMD2<Double>, _ b: SIMD2<Double>) {
        guard let renderer, let cam = navigation.moveGrab(a, b, size: size, time: ProcessInfo.processInfo.systemUptime) else { return }
        renderer.camera = cam
        redraw()
    }

    // MARK: One finger or the mouse, by the drag mode

    /// Starts a one-finger (or mouse) drag at `p`: it turns, slides or zooms by `dragMode`.
    /// Whether the view looks (nearly) straight along `direction`.
    func looksAlong(_ direction: SIMD3<Double>) -> Bool {
        guard let cam = renderer?.camera else { return false }
        return abs(simd_dot(simd_normalize(direction), cam.back)) > 0.95
    }

    /// Whether screen point `p` is on the pull handle: within a fingertip of its arrow.
    private func grabsHandle(_ p: SIMD2<Double>) -> Bool {
        guard let h = pullHandle else { return false }
        return grabs(h, p)
    }

    /// Whether a finger at `p` is on handle `h`'s arrow (its shaft, or its tip, which is wider).
    private func grabs(_ h: PullHandle, _ p: SIMD2<Double>) -> Bool {
        handleDistance(h, p) != nil
    }

    private func handleDistance(_ h: PullHandle, _ p: SIMD2<Double>) -> Double? {
        guard let cam = renderer?.camera,
              let a = cam.project(h.base, size: size), let b = cam.project(h.tip, size: size) else { return nil }
        let d = b - a, l2 = simd_length_squared(d)
        let f = l2 > 0 ? min(max(simd_dot(p - a, d) / l2, 0), 1) : 0
        let distance = simd_distance(a + d * f, p)
        return distance <= 26 || simd_distance(b, p) <= 34 ? distance : nil
    }

    private func grabsTurn(_ turn: GizmoTurn, at p: SIMD2<Double>) -> Bool {
        guard let cam = renderer?.camera else { return false }
        return turnRing(turn).contains { point in
            guard let q = cam.project(point, size: size) else { return false }
            return simd_distance(q, p) <= 22
        }
    }

    func beginDrag(_ p: SIMD2<Double>) {
        if !gizmo.isEmpty, let cam = renderer?.camera {
            let (o, d) = cam.ray(through: p, size: size)
            var nearest = Double.infinity
            for (i, a) in gizmo.enumerated() {
                guard let h = gizmoHandle(a), let distance = handleDistance(h, p), distance < nearest,
                      let t0 = h.along(rayOrigin: o, direction: d) else { continue }
                nearest = distance
                gizmoDrag = (i, h, t0, a.value)
            }
            if gizmoDrag != nil { return }
        }
        if let t = gizmoTurn, let cam = renderer?.camera, let c = cam.project(t.centre, size: size), grabsTurn(t, at: p) {
            // Seen from below, a turn round +Z goes the other way on screen.
            let sign = simd_dot(cam.back, simd_normalize(t.axis)) >= 0 ? -1.0 : 1.0
            turnDrag = (c, atan2(p.y - c.y, p.x - c.x), 0, t.value, sign)
            return
        }
        if grabsHandle(p), let handle = pullHandle, let cam = renderer?.camera {
            #if os(iOS)
            let (o, d) = cam.ray(through: p, size: size)
            // Near parallel rays cannot measure depth reliably. Lock the gesture to vertical
            // travel at the initial scale so changes in preview depth never feed back into it.
            if abs(simd_dot(simd_normalize(d), handle.normal)) > 0.95 {
                let scale = cam.scale(atDepth: max(cam.depth(of: handle.tip), 1e-6), height: size.y)
                pullDrag = (handle.distance, 0, (p.y, scale))
            } else if let start = handle.along(rayOrigin: o, direction: d) {
                pullDrag = (handle.distance, handle.distance - start, nil)
            }
            #else
            pullDrag = (handle.distance, 0, nil)
            #endif
            return
        }
        switch dragMode {
        case .orbit: beginOrbit(p)
        case .pan, .zoom:
            dragStart = p
            beginGrab(p - SIMD2(60, 0), p + SIMD2(60, 0))
        }
    }

    func moveDrag(_ p: SIMD2<Double>, pencil: Bool = false) {
        if var t = turnDrag {
            // Unwrap each sample so crossing the opposite side of the ring keeps the turn continuous.
            let angle = atan2(p.y - t.centre.y, p.x - t.centre.x)
            t.travel += remainder(angle - t.last, 2 * .pi)
            t.last = angle
            turnDrag = t
            let step = pencil ? 1.0 : 5.0
            let degrees = (t.travel * 180 / .pi * t.sign / step).rounded() * step
            onGizmoTurn?(t.v0 + degrees)
            return
        }
        if let g = gizmoDrag, let cam = renderer?.camera {
            let (o, d) = cam.ray(through: p, size: size)
            guard let t = g.start.along(rayOrigin: o, direction: d) else { return }
            let step = SketchDrawing.gridStep(mmPerPoint: cam.scale(atDepth: max(cam.depth(of: g.start.base), 1e-6), height: size.y))
            let travel = t - g.t0
            let snapped = PullHandle.snapped(travel, step: step)
            // A short Pencil stroke can be smaller than half a grid step.
            onGizmo?(g.index, g.v0 + (pencil && snapped == 0 ? travel : snapped))
            return
        }
        if let pullDrag {
            // The distance where the finger's ray passes nearest the handle's line, on the
            // zoom's grid so it lands on round sizes.
            guard var h = pullHandle, let cam = renderer?.camera else { return }
            let raw: Double
            let scale: Double
            if let vertical = pullDrag.vertical {
                scale = vertical.scale
                raw = pullDrag.depth + (vertical.y - p.y) * scale
            } else {
                let (o, d) = cam.ray(through: p, size: size)
                guard let t = h.along(rayOrigin: o, direction: d) else { return }
                scale = cam.scale(atDepth: max(cam.depth(of: h.tip), 1e-6), height: size.y)
                raw = t + pullDrag.offset
            }
            let step = SketchDrawing.gridStep(mmPerPoint: scale)
            let snapped = PullHandle.dragged(raw, step: step)
            // Resume snapping only when it cannot drop back into the fine adjustment range.
            let nearStart = min(abs(raw - pullDrag.depth), abs(snapped - pullDrag.depth)) <= step / 2
            let v = pencil && nearStart && abs(raw) > 1e-6 ? raw : snapped
            if v != h.distance {
                h.distance = v
                pullHandle = h
                onPull?(v)
            }
            return
        }
        guard let start = dragStart else { moveOrbit(p); return }
        if dragMode == .pan {
            let d = p - start
            moveGrab(start - SIMD2(60, 0) + d, start + SIMD2(60, 0) + d)
        } else {
            // Up zooms in, down out: twice as close for every 150 points.
            let k = pow(2, -(p.y - start.y) / 150)
            moveGrab(start - SIMD2(60 * k, 0), start + SIMD2(60 * k, 0))
        }
    }

    func endDrag() {
        if gizmoDrag != nil { gizmoDrag = nil; return }
        if turnDrag != nil { turnDrag = nil; return }
        if pullDrag != nil { pullDrag = nil; return }
        if dragStart != nil { dragStart = nil; endGrab() } else { endOrbit() }
    }

    // MARK: The orientation cube

    /// Dragging the cube turns the model about the design's centre, as a finger on the model
    /// does about the point it touched; half a turn for 200 points.
    func cubeDragBegan() {
        guard let renderer else { return }
        let centre = lastScene.flatMap { framed($0) }.map { ($0.0 + $0.1) / 2 } ?? renderer.camera.focus
        navigation.beginOrbit(at: .zero, camera: renderer.camera, anchor: centre, time: ProcessInfo.processInfo.systemUptime)
        updateOverlays()
    }

    func cubeDragged(_ t: CGSize) {
        moveOrbit(SIMD2(Double(t.width), Double(t.height)) * (size.y / 200))
    }

    /// The cube stops where it is let go (no flick: on a target this small a flick overshoots).
    func cubeDragEnded() {
        endOrbit()
        navigation.stop()
        updateOverlays()
        redraw()
    }

    /// Lets two fingers go: what they were still doing glides on.
    func endGrab() {
        navigation.endGrab(time: ProcessInfo.processInfo.systemUptime)
        lastStep = nil
        redraw()
    }

    /// One mouse-wheel step at `p`: zoom by `ratio` (> 1 closer) toward what is under the pointer,
    /// eased over a few frames.
    func wheel(at p: SIMD2<Double>, ratio: Double) {
        guard let renderer else { return }
        let anchor = Navigation.anchor(at: p, pick: pick(p), camera: renderer.camera, size: size)
        navigation.wheel(ratio: ratio, toward: anchor)
        lastStep = nil
        redraw()
    }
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


/// The view cube's pose, as the camera turns.
@MainActor
final class CubePose: ObservableObject {
    @Published var axes: [(SIMD2<Double>, Double)] = []
}

/// The size of the shape being drawn, by the finger: the label alone redraws as it changes.
@MainActor
final class LiveLabel: ObservableObject {
    @Published var value: (text: String, at: SIMD2<Double>)?
}

/// The sketch's constraint marks where they fall on screen, published on their own: they move
/// with every frame of an orbit, and only their layer redraws for it.
final class ConstraintMarks: ObservableObject {
    struct Placed: Identifiable, Equatable {
        let id: String
        let text: String
        let at: SIMD2<Double>
        let dimension: Bool
        /// The constraint it marks, to change or remove when tapped.
        let mark: ConstraintMark
    }

    @Published var placed: [Placed] = []
}
