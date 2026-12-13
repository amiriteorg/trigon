import MetalKit
import SwiftUI
import simd

/// The Metal viewport in SwiftUI, with each platform's own input.
struct ViewportView {
    @ObservedObject var model: ViewportModel
}

@MainActor private func configure(_ view: MTKView, model: ViewportModel) {
    view.device = MTLCreateSystemDefaultDevice()
    // Draw on demand: a still view costs no GPU time; ProMotion runs moves at 120 Hz.
    view.enableSetNeedsDisplay = true
    view.isPaused = true
    view.preferredFramesPerSecond = 120
    view.delegate = model.attach(view)
}

#if os(iOS)
extension ViewportView: UIViewRepresentable {
    func makeUIView(context: Context) -> TouchViewport {
        let view = TouchViewport(frame: .zero)
        view.model = model
        configure(view, model: model)
        return view
    }
    func updateUIView(_ view: TouchViewport, context: Context) {}
}

/// Fingers move the design directly: one turns it about the point touched, two grab it (drag,
/// spread and twist at once). A finger that barely moves taps, and picks what it touched. The
/// pencil taps too; a trackpad's pointer hovers.
final class TouchViewport: MTKView {
    weak var model: ViewportModel?
    private var fingers: [UITouch: SIMD2<Double>] = [:]
    private var downAt: SIMD2<Double>?
    private var moved = false
    private var pushing = false
    /// Below this movement (points) a touch is a tap, not a drag.
    static let slop = 6.0

    override init(frame: CGRect, device: MTLDevice?) {
        super.init(frame: frame, device: device)
        isMultipleTouchEnabled = true
        contentScaleFactor = UIScreen.main.scale
        addGestureRecognizer(UIHoverGestureRecognizer(target: self, action: #selector(hovered(_:))))
    }
    required init(coder: NSCoder) { super.init(coder: coder) }

    override func layoutSubviews() {
        super.layoutSubviews()
        model?.renderer?.scale = Double(contentScaleFactor)
    }

    private func at(_ t: UITouch) -> SIMD2<Double> {
        let p = t.preciseLocation(in: self)
        return SIMD2(Double(p.x), Double(p.y))
    }

    override func touchesBegan(_ touches: Set<UITouch>, with event: UIEvent?) {
        guard let model else { return }
        for t in touches where t.type == .direct || t.type == .pencil { fingers[t] = at(t) }
        switch fingers.count {
        case 1:
            downAt = fingers.values.first
            moved = false
            if model.isSketching, let p = downAt { model.sketchDown(p) }
        case 2:
            // A second finger: whatever the first was doing becomes a grab with both.
            if model.navigation.isOrbiting { model.endOrbit(); model.navigation.stop() }
            let ps = Array(fingers.values)
            model.beginGrab(ps[0], ps[1])
            downAt = nil
        default:
            break
        }
    }

    override func touchesMoved(_ touches: Set<UITouch>, with event: UIEvent?) {
        guard let model else { return }
        for t in touches where fingers[t] != nil { fingers[t] = at(t) }
        if fingers.count == 2 {
            let keys = Array(fingers.keys).sorted { ObjectIdentifier($0) < ObjectIdentifier($1) }
            if let a = fingers[keys[0]], let b = fingers[keys[1]] { model.moveGrab(a, b) }
            return
        }
        guard fingers.count == 1, let p = fingers.values.first, let start = downAt else { return }
        if model.isSketching {
            if simd_length(p - start) > Self.slop { moved = true }
            model.sketchMove(p)
            return
        }
        if !moved, simd_length(p - start) > Self.slop {
            moved = true
            // A drag that starts on the selected face moves that face; any other turns the view.
            pushing = model.beginPushPull(start)
            if !pushing { model.beginOrbit(start) }
        }
        if moved { if pushing { model.movePushPull(p) } else { model.moveOrbit(p) } }
    }

    override func touchesEnded(_ touches: Set<UITouch>, with event: UIEvent?) {
        guard let model else { return }
        let wasGrab = fingers.count == 2
        for t in touches { fingers[t] = nil }
        if wasGrab {
            model.endGrab()
            // The finger left on the glass can keep turning from where it is.
            if let p = fingers.values.first { downAt = p; moved = true; model.beginOrbit(p) }
            return
        }
        if fingers.isEmpty, model.isSketching {
            if let t = touches.first { model.sketchUp(at(t), dragged: moved) }
            downAt = nil
            moved = false
            return
        }
        if fingers.isEmpty, pushing {
            model.endPushPull()
            pushing = false
            downAt = nil
            moved = false
            return
        }
        if fingers.isEmpty {
            if moved { model.endOrbit() } else if let p = downAt { model.tap(p) }
            downAt = nil
            moved = false
        }
    }

    override func touchesCancelled(_ touches: Set<UITouch>, with event: UIEvent?) {
        for t in touches { fingers[t] = nil }
        model?.endGrab()
        model?.navigation.stop()
        downAt = nil
        moved = false
    }

    @objc private func hovered(_ g: UIHoverGestureRecognizer) {
        let p = g.location(in: self)
        switch g.state {
        case .began, .changed: model?.hover(SIMD2(Double(p.x), Double(p.y)))
        default: model?.hover(nil)
        }
    }
}
#else
extension ViewportView: NSViewRepresentable {
    func makeNSView(context: Context) -> PointerViewport {
        let view = PointerViewport(frame: .zero)
        view.model = model
        configure(view, model: model)
        return view
    }
    func updateNSView(_ view: PointerViewport, context: Context) {}
}

/// The Mac's mouse and trackpad: a click picks, a drag turns the design about the point under
/// the pointer; on the trackpad two fingers turn it (with ⇧ they slide it), a pinch zooms and a
/// rotation twists, all about the point under the pointer. A mouse wheel zooms there.
final class PointerViewport: MTKView {
    weak var model: ViewportModel?
    private var downAt: SIMD2<Double>?
    private var dragging = false
    private var pushing = false
    private var scrollStart: SIMD2<Double>?
    private var scrolled = SIMD2<Double>()
    private var pinchStart: SIMD2<Double>?
    private var magnification = 0.0
    private var rotation = 0.0

    override var acceptsFirstResponder: Bool { true }
    override var isFlipped: Bool { true }

    override func viewDidChangeBackingProperties() {
        super.viewDidChangeBackingProperties()
        model?.renderer?.scale = Double(window?.backingScaleFactor ?? 2)
    }

    override func updateTrackingAreas() {
        super.updateTrackingAreas()
        trackingAreas.forEach(removeTrackingArea)
        addTrackingArea(NSTrackingArea(rect: bounds, options: [.mouseMoved, .activeInKeyWindow, .inVisibleRect, .mouseEnteredAndExited], owner: self))
    }

    private func at(_ e: NSEvent) -> SIMD2<Double> {
        let p = convert(e.locationInWindow, from: nil)
        return SIMD2(Double(p.x), Double(p.y))
    }

    override func mouseMoved(with e: NSEvent) {
        if model?.isSketching == true { model?.sketchMove(at(e)) } else { model?.hover(at(e)) }
    }
    override func mouseExited(with e: NSEvent) { model?.hover(nil) }

    override func mouseDown(with e: NSEvent) {
        downAt = at(e)
        dragging = false
        if model?.isSketching == true { model?.sketchDown(at(e)) }
    }
    override func mouseDragged(with e: NSEvent) {
        guard let model, let start = downAt else { return }
        let p = at(e)
        if model.isSketching {
            if simd_length(p - start) > 3 { dragging = true }
            model.sketchMove(p)
            return
        }
        if !dragging, simd_length(p - start) > 3 {
            dragging = true
            pushing = model.beginPushPull(start)
            if !pushing { model.beginOrbit(start) }
        }
        if dragging { if pushing { model.movePushPull(p) } else { model.moveOrbit(p) } }
    }
    override func mouseUp(with e: NSEvent) {
        if model?.isSketching == true {
            model?.sketchUp(at(e), dragged: dragging)
            downAt = nil
            dragging = false
            return
        }
        if pushing {
            model?.endPushPull()
            pushing = false
        } else if dragging { model?.endOrbit() } else if let p = downAt { model?.tap(p) }
        downAt = nil
        dragging = false
    }

    override func scrollWheel(with e: NSEvent) {
        guard let model else { return }
        let p = at(e)
        if e.phase == [] && e.momentumPhase == [] {
            // A mouse wheel: zoom at the pointer, a tenth per notch.
            let f = pow(0.9, Double(e.scrollingDeltaY) / (e.hasPreciseScrollingDeltas ? 10 : 1))
            model.beginGrab(p - SIMD2(50, 0), p + SIMD2(50, 0))
            model.moveGrab(p - SIMD2(50 / f, 0), p + SIMD2(50 / f, 0))
            model.endGrab()
            return
        }
        if e.phase == .began { scrollStart = p; scrolled = .zero }
        guard let start = scrollStart else { return }
        scrolled += SIMD2(Double(e.scrollingDeltaX), Double(e.scrollingDeltaY))
        if e.modifierFlags.contains(.shift) {
            if e.phase == .began { model.beginGrab(start, start + SIMD2(100, 0)) }
            model.moveGrab(start + scrolled, start + scrolled + SIMD2(100, 0))
            if e.phase == .ended || e.phase == .cancelled { model.endGrab(); scrollStart = nil }
        } else {
            if e.phase == .began { model.beginOrbit(start) }
            model.moveOrbit(start - scrolled)
            if e.phase == .ended || e.phase == .cancelled { model.endOrbit(); scrollStart = nil }
        }
    }

    private func pinchPair(_ p: SIMD2<Double>) -> (SIMD2<Double>, SIMD2<Double>) {
        let spread = 100 * (1 + magnification)
        let dir = SIMD2(cos(rotation), sin(rotation))
        return (p - dir * spread / 2, p + dir * spread / 2)
    }

    override func magnify(with e: NSEvent) { gesture(e) { $0.magnification += Double(e.magnification) } }
    override func rotate(with e: NSEvent) { gesture(e) { $0.rotation -= Double(e.rotation) * .pi / 180 } }

    private func gesture(_ e: NSEvent, change: (PointerViewport) -> Void) {
        guard let model else { return }
        if e.phase == .began || pinchStart == nil {
            pinchStart = at(e); magnification = 0; rotation = 0
            if let s = pinchStart { let (a, b) = pinchPair(s); model.beginGrab(a, b) }
        }
        change(self)
        if let s = pinchStart { let (a, b) = pinchPair(s); model.moveGrab(a, b) }
        if e.phase == .ended || e.phase == .cancelled { model.endGrab(); pinchStart = nil }
    }
}
#endif
