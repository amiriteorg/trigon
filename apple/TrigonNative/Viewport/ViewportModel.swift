import MetalKit
import SwiftUI
import simd

/// The viewport's state for SwiftUI: the renderer, the navigation, and what is picked. Platform
/// views feed it points in view coordinates; it moves the camera and asks for a frame.
@MainActor
final class ViewportModel: ObservableObject {
    @Published private(set) var selection: Pick?
    @Published private(set) var sceneRevision: UInt64 = 0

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

    func tap(_ p: SIMD2<Double>) {
        navigation.stop()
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
