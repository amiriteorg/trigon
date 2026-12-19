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
final class TouchViewport: MTKView, UIPencilInteractionDelegate {
    weak var model: ViewportModel?
    private var fingers: [UITouch: SIMD2<Double>] = [:]
    private var downAt: SIMD2<Double>?
    private var moved = false
    /// Below this movement (points) a touch is a tap, not a drag.
    static let slop = 6.0
    // Match the sketch point drag threshold for the Pencil. Keep finger taps more forgiving.
    private var dragThreshold: Double { fingers.keys.first?.type == .pencil ? 4 : Self.slop }
    /// Two fingers landing together: where and when, to tell a two-finger tap from a grab.
    private var pairDown: (points: [SIMD2<Double>], time: TimeInterval)?
    /// The last two-finger tap's time: a second one soon after fits the design.
    private var lastPairTap: TimeInterval?
    /// A finger held still on the model opens the list of what is under it (see `hold`).
    private var holdTimer: Timer?
    /// The finger now down was held: lifting it is not a tap, and moving it does not orbit.
    private var held = false
    static let holdTime: TimeInterval = 0.5

    private func cancelHold() {
        holdTimer?.invalidate()
        holdTimer = nil
    }

    private func startHold() {
        cancelHold()
        holdTimer = Timer.scheduledTimer(withTimeInterval: Self.holdTime, repeats: false) { [weak self] _ in
            MainActor.assumeIsolated { self?.fireHold() }
        }
    }

    private func fireHold() {
        holdTimer = nil
        guard let model, fingers.count == 1, !moved, let p = downAt, model.hold(p) else { return }
        held = true
        UIImpactFeedbackGenerator(style: .medium).impactOccurred()
    }

    override init(frame: CGRect, device: MTLDevice?) {
        super.init(frame: frame, device: device)
        isMultipleTouchEnabled = true
        contentScaleFactor = UIScreen.main.scale
        // VoiceOver names it and passes touches through to it (orbit, pick, sketch).
        isAccessibilityElement = true
        accessibilityLabel = "Model"
        accessibilityTraits = .allowsDirectInteraction
        addInteraction(UIPencilInteraction(delegate: self))
        for type in [UITouch.TouchType.pencil, .indirectPointer] {
            let hover = UIHoverGestureRecognizer(target: self, action: #selector(hovered(_:)))
            hover.allowedTouchTypes = [NSNumber(value: type.rawValue)]
            addGestureRecognizer(hover)
        }
    }
    required init(coder: NSCoder) { super.init(coder: coder) }

    override func layoutSubviews() {
        super.layoutSubviews()
        model?.renderer?.scale = Double(contentScaleFactor)
    }

    /// The fingers on the glass in their fixed order (see `Navigation.ordered`).
    private var pair: [SIMD2<Double>] {
        Navigation.ordered(Dictionary(uniqueKeysWithValues: fingers.map { (ObjectIdentifier($0.key), $0.value) }))
    }

    private func at(_ t: UITouch) -> SIMD2<Double> {
        let p = t.preciseLocation(in: self)
        return SIMD2(Double(p.x), Double(p.y))
    }

    override func touchesBegan(_ touches: Set<UITouch>, with event: UIEvent?) {
        guard let model else { return }
        let before = fingers.count
        // Keep the active input until lift. Only two fingers can start a camera grab.
        // UIKit delivers a set, so prefer the Pencil explicitly on a simultaneous landing.
        if before == 0, let pencil = touches.first(where: { $0.type == .pencil }) {
            fingers[pencil] = at(pencil)
        } else if fingers.keys.first?.type != .pencil {
            for t in touches where t.type == .direct {
                if fingers.count == 2 { break }
                fingers[t] = at(t)
            }
        }
        guard fingers.count != before else { return }
        switch fingers.count {
        case 1:
            downAt = fingers.values.first
            moved = false
            held = false
            if model.holdMenu != nil { model.holdMenu = nil; model.preview(nil) }
            if model.ring != nil { model.ring = nil }
            if model.isSketching, let p = downAt { model.sketchDown(p) } else { startHold() }
        case 2:
            cancelHold()
            // A second finger: whatever the first was doing becomes a grab with both.
            if model.isSketching { model.sketchCancel() }
            if moved && !model.isSketching { model.endDrag() }
            moved = false
            held = false
            model.navigation.stop()
            let ps = pair
            model.beginGrab(ps[0], ps[1])
            pairDown = (ps, ProcessInfo.processInfo.systemUptime)
            downAt = nil
        default:
            break
        }
    }

    override func touchesMoved(_ touches: Set<UITouch>, with event: UIEvent?) {
        guard let model, touches.contains(where: { fingers[$0] != nil }) else { return }
        for t in touches where fingers[t] != nil { fingers[t] = at(t) }
        if fingers.count == 2 {
            let ps = pair
            movePair(ps, model: model)
            return
        }
        if let p = fingers.values.first { moveSingle(p, model: model) }
    }

    private func movePair(_ points: [SIMD2<Double>], model: ViewportModel) {
        // The pair is ordered by touch identity. A pinch that returns to its start is still a pinch.
        if let down = pairDown, zip(down.points, points).contains(where: { simd_distance($0, $1) >= Self.slop * 2 }) {
            pairDown = nil
            lastPairTap = nil
        }
        model.moveGrab(points[0], points[1])
    }

    private func moveSingle(_ p: SIMD2<Double>, model: ViewportModel) {
        guard let start = downAt, !held else { return }
        if model.isSketching {
            if simd_length(p - start) > dragThreshold { moved = true }
            // Selection stays a tap through the same slop used on lift.
            if moved || model.drawing.tool != .select {
                model.sketchMove(p, pencil: moved && fingers.keys.first?.type == .pencil)
            }
            return
        }
        if !moved, simd_length(p - start) > dragThreshold {
            moved = true
            cancelHold()
            model.beginDrag(start)
        }
        if moved { model.moveDrag(p, pencil: fingers.keys.first?.type == .pencil) }
    }

    override func touchesEnded(_ touches: Set<UITouch>, with event: UIEvent?) {
        guard let model, let ending = touches.first(where: { fingers[$0] != nil }) else { return }
        let wasGrab = fingers.count == 2
        // UIKit can deliver the final movement only on lift, even for an entire quick stroke.
        let end = at(ending)
        if !wasGrab, let start = downAt, fingers[ending] != end,
           moved || simd_distance(end, start) > dragThreshold {
            moveSingle(end, model: model)
        }
        if wasGrab {
            var changed = false
            for touch in touches where fingers[touch] != nil {
                let position = at(touch)
                if fingers[touch] != position {
                    fingers[touch] = position
                    changed = true
                }
            }
            if changed { movePair(pair, model: model) }
        }
        for t in touches { fingers[t] = nil }
        if wasGrab {
            // Two fingers that barely moved and lifted quickly tapped; two such taps fit the design.
            let now = ProcessInfo.processInfo.systemUptime
            if let down = pairDown, now - down.time < 0.3 {
                if let last = lastPairTap, now - last < 0.45 {
                    lastPairTap = nil
                    pairDown = nil
                    model.endGrab()
                    model.navigation.stop()
                    model.fitShown()
                    // A finger still down after a tap starts nothing.
                    downAt = nil
                    moved = false
                    return
                }
                lastPairTap = now
            }
            pairDown = nil
            model.endGrab()
            // The finger left on the glass can keep turning outside a sketch.
            // In a sketch wait for a fresh touch before drawing or selecting.
            guard !model.isSketching else { return }
            if let p = fingers.values.first { downAt = p; moved = true; model.beginOrbit(p) }
            return
        }
        if fingers.isEmpty, model.isSketching {
            if downAt != nil { model.sketchUp(end, dragged: moved, pencil: ending.type == .pencil) }
            downAt = nil
            moved = false
            return
        }
        if fingers.isEmpty { cancelHold() }
        if fingers.isEmpty, held {
            // The hold opened its list: lifting the finger leaves it open to choose from.
            held = false
            downAt = nil
            moved = false
            return
        }
        if fingers.isEmpty {
            // ⇧ or ⌘ on a keyboard adds the tap to the selection, as a click does on the Mac.
            let extend = event.map { !$0.modifierFlags.intersection([.shift, .command]).isEmpty } ?? false
            if moved { model.endDrag() } else if let p = downAt { model.tap(p, extend: extend) }
            downAt = nil
            moved = false
        }
    }

    override func touchesCancelled(_ touches: Set<UITouch>, with event: UIEvent?) {
        guard touches.contains(where: { fingers[$0] != nil }) else { return }
        fingers.removeAll()
        cancelHold()
        held = false
        if model?.isSketching == true { model?.sketchCancel() }
        else if moved { model?.endDrag() }
        pairDown = nil
        lastPairTap = nil
        model?.endGrab()
        model?.navigation.stop()
        downAt = nil
        moved = false
    }

    func pencilInteraction(_ interaction: UIPencilInteraction, didReceiveTap tap: UIPencilInteraction.Tap) {
        pencilAction(UIPencilInteraction.preferredTapAction, at: tap.hoverPose?.location)
    }

    func pencilInteraction(_ interaction: UIPencilInteraction, didReceiveSqueeze squeeze: UIPencilInteraction.Squeeze) {
        guard squeeze.phase == .ended else { return }
        pencilAction(UIPencilInteraction.preferredSqueezeAction, at: squeeze.hoverPose?.location)
    }

    func pencilAction(_ action: UIPencilPreferredAction, at point: CGPoint?) {
        guard fingers.isEmpty, let model, model.pencilCommandsEnabled else { return }
        switch action {
        case .showContextualPalette:
            model.toggleTools(at: point.map { SIMD2(Double($0.x), Double($0.y)) })
        case .switchPrevious:
            model.switchToPreviousTool()
        default:
            break
        }
    }

    @objc private func hovered(_ g: UIHoverGestureRecognizer) {
        guard fingers.isEmpty else { return }
        if g.allowedTouchTypes.first?.intValue == UITouch.TouchType.pencil.rawValue,
           !UIPencilInteraction.prefersHoverToolPreview {
            model?.hover(nil)
            return
        }
        let p = g.location(in: self)
        let pt = SIMD2(Double(p.x), Double(p.y))
        switch g.state {
        case .began, .changed:
            if model?.isSketching == true { model?.sketchHover(pt) } else { model?.hover(pt) }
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
        if model?.isSketching == true { model?.sketchHover(at(e)) } else { model?.hover(at(e)) }
    }
    override func mouseExited(with e: NSEvent) { model?.hover(nil) }

    /// A right-click lists everything under the pointer, front to back, as holding a finger
    /// does on iPad, to pick what is hidden behind.
    override func rightMouseDown(with e: NSEvent) {
        guard let model, !model.isSketching else { return super.rightMouseDown(with: e) }
        model.holdMenu = nil
        _ = model.hold(at(e))
    }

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
            model.beginDrag(start)
        }
        if dragging { model.moveDrag(p) }
    }
    override func mouseUp(with e: NSEvent) {
        if model?.isSketching == true {
            model?.sketchUp(at(e), dragged: dragging)
            downAt = nil
            dragging = false
            return
        }
        // ⇧ or ⌘ adds the click to the selection (or takes it out), as in Fusion and SolidCraft.
        let extend = !e.modifierFlags.intersection([.shift, .command]).isEmpty
        if dragging { model?.endDrag() } else if let p = downAt { model?.tap(p, extend: extend) }
        downAt = nil
        dragging = false
    }

    override func scrollWheel(with e: NSEvent) {
        guard let model else { return }
        let p = at(e)
        if e.phase == [] && e.momentumPhase == [] {
            // A mouse wheel: zoom toward what is under the pointer, a tenth per notch, eased in
            // over a few frames so notches flow into one move.
            let f = pow(0.9, Double(e.scrollingDeltaY) / (e.hasPreciseScrollingDeltas ? 10 : 1))
            model.wheel(at: p, ratio: 1 / f)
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
