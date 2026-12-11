import QuartzCore
import UIKit

/// The view SolidCraft draws into. It owns the CAMetalLayer and reads input the native way:
///
/// - Apple Pencil: every coalesced sample (240 Hz) of a stroke, hover before contact (M2 iPad Pro
///   and later) so SolidCraft highlights and snaps under the tip, and double tap / squeeze.
/// - Fingers: a tap presses and picks, a drag from empty space orbits, two pan, pinch zooms, and
///   the same with the system's "Only Draw with Apple Pencil" on (or nothing could be tapped).
/// - Trackpad and mouse: the iPadOS pointer, with hover and two-finger scroll.
/// - Hardware keyboard: SolidCraft's shortcuts; the software keyboard only while a field is edited.
///
/// Frames come from a CADisplayLink asking for 120 Hz, and only when input arrived or SolidCraft
/// asked to redraw.
final class CanvasView: UIView, UIGestureRecognizerDelegate, UIPencilInteractionDelegate, UIKeyInput {
    override class var layerClass: AnyClass { CAMetalLayer.self }

    private var core: OpaquePointer?
    private var link: CADisplayLink?
    /// The finger driving the pointer, if one is; a second finger hands over to the gestures.
    private var pointerTouch: UITouch?
    private var lastPinch: CGFloat = 1
    /// The twist so far in this rotation gesture, and how much of it has been sent.
    private var twistSent: CGFloat = 0
    private var lastPan: CGPoint = .zero
    private var lastScroll: CGPoint = .zero
    private var wantsKeyboard = false
    private var returnHeld = false
    /// How far the software keyboard reaches into the view: the interface keeps out of it.
    private var keyboardOverlap: CGFloat = 0
    private let pickers = DocumentPickers()

    override init(frame: CGRect) {
        super.init(frame: frame)
        isMultipleTouchEnabled = true
        backgroundColor = .black
        let metal = layer as! CAMetalLayer
        metal.isOpaque = true
        metal.pixelFormat = .bgra8Unorm

        let pencil = UIPencilInteraction()
        pencil.delegate = self
        addInteraction(pencil)

        let hover = UIHoverGestureRecognizer(target: self, action: #selector(hovered(_:)))
        addGestureRecognizer(hover)

        let pan = UIPanGestureRecognizer(target: self, action: #selector(panned(_:)))
        pan.minimumNumberOfTouches = 2
        pan.maximumNumberOfTouches = 2
        pan.allowedTouchTypes = [NSNumber(value: UITouch.TouchType.direct.rawValue)]
        pan.delegate = self
        addGestureRecognizer(pan)

        let pinch = UIPinchGestureRecognizer(target: self, action: #selector(pinched(_:)))
        pinch.allowedTouchTypes = [NSNumber(value: UITouch.TouchType.direct.rawValue)]
        pinch.delegate = self
        addGestureRecognizer(pinch)

        // Two fingers twisting turn the model with them (with Free orbit, SolidCraft's choice).
        let twist = UIRotationGestureRecognizer(target: self, action: #selector(twisted(_:)))
        twist.allowedTouchTypes = [NSNumber(value: UITouch.TouchType.direct.rawValue)]
        twist.delegate = self
        addGestureRecognizer(twist)

        // Touch and hold: the context menu, as everywhere on iPadOS (a right click for SolidCraft).
        let hold = UILongPressGestureRecognizer(target: self, action: #selector(held(_:)))
        hold.minimumPressDuration = 0.45
        hold.allowableMovement = 8
        hold.allowedTouchTypes = [NSNumber(value: UITouch.TouchType.direct.rawValue)]
        hold.cancelsTouchesInView = false
        hold.delegate = self
        addGestureRecognizer(hold)

        // Two fingers tap to undo, three to redo (Procreate, Shapr3D and other iPad apps do); not
        // when the fingers pinched or panned instead.
        for (fingers, action) in [(2, #selector(undoTap(_:))), (3, #selector(redoTap(_:)))] {
            let tap = UITapGestureRecognizer(target: self, action: action)
            tap.numberOfTouchesRequired = fingers
            tap.allowedTouchTypes = [NSNumber(value: UITouch.TouchType.direct.rawValue)]
            tap.cancelsTouchesInView = false
            tap.delegate = self
            tap.require(toFail: pinch)
            tap.require(toFail: pan)
            tap.require(toFail: twist)
            addGestureRecognizer(tap)
        }

        // Three fingers swipe left to undo and right to redo, as across iPadOS (Shapr3D too).
        for (direction, action) in [(UISwipeGestureRecognizer.Direction.left, #selector(undoSwipe(_:))), (.right, #selector(redoSwipe(_:)))] {
            let swipe = UISwipeGestureRecognizer(target: self, action: action)
            swipe.direction = direction
            swipe.numberOfTouchesRequired = 3
            swipe.allowedTouchTypes = [NSNumber(value: UITouch.TouchType.direct.rawValue)]
            swipe.cancelsTouchesInView = false
            swipe.delegate = self
            addGestureRecognizer(swipe)
        }

        // Trackpad and mouse-wheel scrolling (no touches), routed like a two-finger pan.
        let scroll = UIPanGestureRecognizer(target: self, action: #selector(scrolled(_:)))
        scroll.allowedScrollTypesMask = .all
        scroll.allowedTouchTypes = []
        scroll.delegate = self
        addGestureRecognizer(scroll)

        let center = NotificationCenter.default
        center.addObserver(self, selector: #selector(pause), name: UIApplication.didEnterBackgroundNotification, object: nil)
        center.addObserver(self, selector: #selector(resume), name: UIApplication.willEnterForegroundNotification, object: nil)
        center.addObserver(self, selector: #selector(keyboardMoved(_:)), name: UIResponder.keyboardWillChangeFrameNotification, object: nil)
        center.addObserver(self, selector: #selector(keyboardMoved(_:)), name: UIResponder.keyboardWillHideNotification, object: nil)
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError("CanvasView is made in code") }

    deinit {
        link?.invalidate()
        if let core { trigon_free(core) }
    }

    // MARK: Lifecycle

    override func didMoveToWindow() {
        super.didMoveToWindow()
        guard let window else {
            link?.isPaused = true
            return
        }
        contentScaleFactor = window.screen.scale
        start()
        _ = becomeFirstResponder()
    }

    private func start() {
        if link == nil {
            let link = CADisplayLink(target: self, selector: #selector(tick))
            link.preferredFrameRateRange = CAFrameRateRange(minimum: 60, maximum: 120, preferred: 120)
            link.add(to: .main, forMode: .common)
            self.link = link
        }
        link?.isPaused = false
    }

    private var pixelSize: (UInt32, UInt32) {
        let s = contentScaleFactor
        return (UInt32(max(1, (bounds.width * s).rounded())), UInt32(max(1, (bounds.height * s).rounded())))
    }

    override func layoutSubviews() {
        super.layoutSubviews()
        guard bounds.width > 0, bounds.height > 0 else { return }
        let (w, h) = pixelSize
        if let core {
            trigon_resize(core, w, h, Float(contentScaleFactor))
        } else {
            // The surface needs a sized layer, so the core starts at the first real layout.
            core = trigon_new(Unmanaged.passUnretained(layer).toOpaque(), w, h, Float(contentScaleFactor))
            if core == nil { NSLog("Trigon: the GPU did not start") }
            safeAreaInsetsDidChange()
            updatePencilOnly()
        }
    }

    override func safeAreaInsetsDidChange() {
        super.safeAreaInsetsDidChange()
        guard let core else { return }
        let i = safeAreaInsets
        trigon_set_safe_area(core, Float(i.top), Float(i.left), Float(i.bottom), Float(i.right))
    }

    @objc private func keyboardMoved(_ note: Notification) {
        var overlap: CGFloat = 0
        if note.name != UIResponder.keyboardWillHideNotification,
           let end = (note.userInfo?[UIResponder.keyboardFrameEndUserInfoKey] as? NSValue)?.cgRectValue,
           let screen = window?.screen
        {
            // Screen coordinates; a floating or undocked keyboard covers little or nothing.
            let frame = convert(end, from: screen.coordinateSpace)
            overlap = max(0, bounds.maxY - frame.minY)
        }
        guard overlap != keyboardOverlap, let core else { return }
        keyboardOverlap = overlap
        // The interface lays out above the keyboard: a field at the bottom (the assistant's
        // message box) moves up instead of being typed into blind.
        trigon_set_keyboard(core, Float(overlap))
    }

    @objc private func pause() {
        link?.isPaused = true
        // iPadOS may end a backgrounded app without another call.
        if let core { trigon_save_prefs(core) }
    }
    @objc private func resume() { if window != nil { link?.isPaused = false } }

    @objc private func tick() {
        guard let core, trigon_needs_frame(core) else { return }
        let flags = trigon_frame(core)
        setWantsKeyboard(flags & UInt32(TRIGON_WANTS_KEYBOARD) != 0)
        takeClipboard(core)
        pickers.present(core, from: self)
    }

    private func takeClipboard(_ core: OpaquePointer) {
        var buf = [CChar](repeating: 0, count: 4096)
        var n = trigon_take_clipboard(core, &buf, buf.count)
        if n >= buf.count {
            buf = [CChar](repeating: 0, count: n + 1)
            n = trigon_take_clipboard(core, &buf, buf.count)
        }
        if n > 0 && n < buf.count { UIPasteboard.general.string = String(cString: buf) }
    }

    // MARK: Pencil, fingers, pointer

    private func updatePencilOnly() {
        guard let core else { return }
        trigon_set_pencil_only(core, UIPencilInteraction.prefersPencilOnlyDrawing)
    }

    private func source(_ touch: UITouch) -> UInt32 {
        switch touch.type {
        case .pencil: return UInt32(TRIGON_PENCIL)
        case .indirectPointer: return UInt32(TRIGON_INDIRECT)
        default: return UInt32(TRIGON_FINGER)
        }
    }

    private func send(_ touch: UITouch, _ phase: Int, at p: CGPoint) {
        guard let core else { return }
        trigon_pointer(core, source(touch), UInt32(phase), Float(p.x), Float(p.y))
    }

    override func touchesBegan(_ touches: Set<UITouch>, with event: UIEvent?) {
        for touch in touches {
            if touch.type == .pencil { updatePencilOnly() }
            if touch.type == .direct {
                // A second finger is a gesture, not a click: let go of the first one's press.
                if let first = pointerTouch {
                    send(first, TRIGON_CANCEL, at: first.location(in: self))
                    pointerTouch = nil
                    continue
                }
                if (event?.allTouches?.filter { $0.type == .direct }.count ?? 0) > 1 { continue }
                pointerTouch = touch
            }
            send(touch, TRIGON_DOWN, at: touch.location(in: self))
        }
    }

    override func touchesMoved(_ touches: Set<UITouch>, with event: UIEvent?) {
        for touch in touches where touch.type != .direct || touch === pointerTouch {
            // Every sample since the last event: a pencil reports at 240 Hz, the screen at 120.
            let samples = event?.coalescedTouches(for: touch) ?? [touch]
            for s in samples { send(touch, TRIGON_MOVE, at: s.preciseLocation(in: self)) }
        }
    }

    override func touchesEnded(_ touches: Set<UITouch>, with event: UIEvent?) {
        finish(touches, TRIGON_UP)
    }

    override func touchesCancelled(_ touches: Set<UITouch>, with event: UIEvent?) {
        finish(touches, TRIGON_CANCEL)
    }

    private func finish(_ touches: Set<UITouch>, _ phase: Int) {
        for touch in touches where touch.type != .direct || touch === pointerTouch {
            send(touch, phase, at: touch.preciseLocation(in: self))
            if touch === pointerTouch { pointerTouch = nil }
        }
    }

    @objc private func hovered(_ g: UIHoverGestureRecognizer) {
        guard let core else { return }
        // A pencil hovers above the glass (zOffset > 0); the trackpad pointer doesn't.
        let src = g.zOffset > 0 ? UInt32(TRIGON_PENCIL) : UInt32(TRIGON_INDIRECT)
        let p = g.location(in: self)
        switch g.state {
        case .began, .changed: trigon_pointer(core, src, UInt32(TRIGON_HOVER), Float(p.x), Float(p.y))
        case .ended, .cancelled: trigon_pointer(core, src, UInt32(TRIGON_LEAVE), Float(p.x), Float(p.y))
        default: break
        }
    }

    private func gesturePhase(_ state: UIGestureRecognizer.State) -> UInt32 {
        switch state {
        case .began: return UInt32(TRIGON_GESTURE_START)
        case .ended: return UInt32(TRIGON_GESTURE_END)
        case .cancelled, .failed: return UInt32(TRIGON_GESTURE_CANCEL)
        default: return UInt32(TRIGON_GESTURE_MOVE)
        }
    }

    /// SolidCraft pans and zooms the model only under its pointer, and the first finger's
    /// cancelled press took the pointer away: the gesture puts it between the fingers, and takes
    /// it away again when they lift.
    private func pointGesture(_ g: UIGestureRecognizer) {
        guard let core else { return }
        let p = g.location(in: self)
        switch g.state {
        case .began, .changed: trigon_pointer(core, UInt32(TRIGON_FINGER), UInt32(TRIGON_HOVER), Float(p.x), Float(p.y))
        case .ended, .cancelled, .failed: trigon_pointer(core, UInt32(TRIGON_FINGER), UInt32(TRIGON_LEAVE), Float(p.x), Float(p.y))
        default: break
        }
    }

    @objc private func panned(_ g: UIPanGestureRecognizer) {
        guard let core else { return }
        pointGesture(g)
        let t = g.translation(in: self)
        if g.state == .began { lastPan = .zero }
        trigon_pan(core, Float(t.x - lastPan.x), Float(t.y - lastPan.y), gesturePhase(g.state))
        lastPan = t
    }

    @objc private func scrolled(_ g: UIPanGestureRecognizer) {
        guard let core else { return }
        let t = g.translation(in: self)
        if g.state == .began { lastScroll = .zero }
        trigon_pan(core, Float(t.x - lastScroll.x), Float(t.y - lastScroll.y), gesturePhase(g.state))
        lastScroll = t
    }

    @objc private func held(_ g: UILongPressGestureRecognizer) {
        guard let core, g.state == .began, g.numberOfTouches == 1 else { return }
        // The finger's press stops being one (no click, no drag) and becomes a right click.
        if let first = pointerTouch {
            send(first, TRIGON_CANCEL, at: first.location(in: self))
            pointerTouch = nil
        }
        let p = g.location(in: self)
        trigon_secondary_click(core, Float(p.x), Float(p.y))
    }

    @objc private func undoTap(_ g: UITapGestureRecognizer) { if g.state == .ended { shortcut("Z") } }
    @objc private func undoSwipe(_ g: UISwipeGestureRecognizer) { if g.state == .ended { shortcut("Z") } }
    @objc private func redoSwipe(_ g: UISwipeGestureRecognizer) { if g.state == .ended { shortcut("Y") } }
    @objc private func redoTap(_ g: UITapGestureRecognizer) { if g.state == .ended { shortcut("Y") } }

    /// Command and a key, pressed and released: SolidCraft's Cmd+Z and Cmd+Y.
    private func shortcut(_ key: String) {
        guard let core else { return }
        let command = UInt32(TRIGON_COMMAND)
        key.withCString {
            trigon_key(core, $0, true, command)
            trigon_key(core, $0, false, command)
        }
    }

    @objc private func pinched(_ g: UIPinchGestureRecognizer) {
        guard let core else { return }
        pointGesture(g)
        if g.state == .began { lastPinch = 1 }
        if g.scale > 0 && lastPinch > 0 { trigon_zoom(core, Float(g.scale / lastPinch)) }
        lastPinch = g.scale
    }

    /// Below this twist (radians, about 9°) a pinch or pan isn't a turn: fingers that spread or
    /// slide never keep a perfect angle, and the view shouldn't wobble with them.
    private static let twistDeadZone: CGFloat = 0.16

    @objc private func twisted(_ g: UIRotationGestureRecognizer) {
        guard let core else { return }
        pointGesture(g)
        if g.state == .began { twistSent = 0 }
        guard g.state == .began || g.state == .changed else { return }
        // Past the dead zone the model follows the fingers from where they are, with no jump.
        let r = g.rotation
        let wanted = abs(r) <= Self.twistDeadZone ? 0 : r - (r > 0 ? Self.twistDeadZone : -Self.twistDeadZone)
        if wanted != twistSent { trigon_rotate(core, Float(wanted - twistSent)) }
        twistSent = wanted
    }

    func gestureRecognizer(_ g: UIGestureRecognizer, shouldRecognizeSimultaneouslyWith other: UIGestureRecognizer) -> Bool {
        true
    }

    // MARK: Apple Pencil double tap and squeeze

    private func pencilAction(_ preferred: UIPencilPreferredAction) {
        guard let core else { return }
        switch preferred {
        case .ignore: return
        case .switchPrevious, .switchEraser: trigon_pencil_action(core, UInt32(TRIGON_PENCIL_SWITCH_PREVIOUS))
        default: trigon_pencil_action(core, UInt32(TRIGON_PENCIL_SHOW_PALETTE))
        }
    }

    func pencilInteraction(_ interaction: UIPencilInteraction, didReceiveTap tap: UIPencilInteraction.Tap) {
        pencilAction(UIPencilInteraction.preferredTapAction)
    }

    func pencilInteraction(_ interaction: UIPencilInteraction, didReceiveSqueeze squeeze: UIPencilInteraction.Squeeze) {
        if squeeze.phase == .ended { pencilAction(UIPencilInteraction.preferredSqueezeAction) }
    }

    // MARK: Keyboard

    override var canBecomeFirstResponder: Bool { true }

    /// The three-finger swipes are Trigon's (undo and redo in SolidCraft's history), not the
    /// system's text-editing ones, which would find no undo manager here.
    override var editingInteractionConfiguration: UIEditingInteractionConfiguration { .none }

    /// No software keyboard unless SolidCraft is editing text; hardware keys arrive either way.
    private let noKeyboard = UIView(frame: .zero)
    override var inputView: UIView? { wantsKeyboard ? nil : noKeyboard }

    private func setWantsKeyboard(_ on: Bool) {
        guard on != wantsKeyboard else { return }
        wantsKeyboard = on
        reloadInputViews()
    }

    var hasText: Bool { true }

    func insertText(_ text: String) {
        guard let core else { return }
        if text == "\n" {
            // A hardware Return already went as a key; the software keyboard's goes here.
            if !returnHeld { pressKey("Enter", mods: 0) }
            return
        }
        trigon_text(core, text)
    }

    func deleteBackward() {
        pressKey("Backspace", mods: 0)
    }

    private func pressKey(_ name: String, mods: UInt32) {
        guard let core else { return }
        trigon_key(core, name, true, mods)
        trigon_key(core, name, false, mods)
    }

    override func paste(_ sender: Any?) {
        guard let core, let text = UIPasteboard.general.string else { return }
        trigon_paste(core, text)
    }

    override func canPerformAction(_ action: Selector, withSender sender: Any?) -> Bool {
        action == #selector(paste(_:)) ? UIPasteboard.general.hasStrings : super.canPerformAction(action, withSender: sender)
    }

    private func modifierBits(_ flags: UIKeyModifierFlags) -> UInt32 {
        var bits: UInt32 = 0
        if flags.contains(.shift) { bits |= UInt32(TRIGON_SHIFT) }
        if flags.contains(.control) { bits |= UInt32(TRIGON_CONTROL) }
        if flags.contains(.alternate) { bits |= UInt32(TRIGON_OPTION) }
        if flags.contains(.command) { bits |= UInt32(TRIGON_COMMAND) }
        return bits
    }

    override func pressesBegan(_ presses: Set<UIPress>, with event: UIPressesEvent?) {
        if !handle(presses, pressed: true) { super.pressesBegan(presses, with: event) }
    }

    override func pressesEnded(_ presses: Set<UIPress>, with event: UIPressesEvent?) {
        if !handle(presses, pressed: false) { super.pressesEnded(presses, with: event) }
    }

    override func pressesCancelled(_ presses: Set<UIPress>, with event: UIPressesEvent?) {
        if !handle(presses, pressed: false) { super.pressesCancelled(presses, with: event) }
    }

    /// Hardware keys to SolidCraft as egui key names. Backspace goes through deleteBackward and
    /// text through insertText (both also fire for hardware keys); Cmd+V through paste(_:).
    private func handle(_ presses: Set<UIPress>, pressed: Bool) -> Bool {
        guard let core else { return false }
        var handled = false
        for press in presses {
            guard let key = press.key else { continue }
            let mods = modifierBits(key.modifierFlags)
            trigon_modifiers(core, mods)
            if key.keyCode == .keyboardReturnOrEnter { returnHeld = pressed }
            if key.keyCode == .keyboardV && key.modifierFlags.contains(.command) { continue }
            guard let name = Self.keyName(key) else { continue }
            trigon_key(core, name, pressed, mods)
            handled = true
        }
        return handled
    }

    private static func keyName(_ key: UIKey) -> String? {
        switch key.keyCode {
        case .keyboardEscape: return "Escape"
        case .keyboardReturnOrEnter, .keypadEnter: return "Enter"
        case .keyboardTab: return "Tab"
        case .keyboardSpacebar: return "Space"
        case .keyboardDeleteForward: return "Delete"
        case .keyboardLeftArrow: return "ArrowLeft"
        case .keyboardRightArrow: return "ArrowRight"
        case .keyboardUpArrow: return "ArrowUp"
        case .keyboardDownArrow: return "ArrowDown"
        case .keyboardHome: return "Home"
        case .keyboardEnd: return "End"
        case .keyboardPageUp: return "PageUp"
        case .keyboardPageDown: return "PageDown"
        case .keyboardDeleteOrBackspace: return nil
        default: break
        }
        let c = key.charactersIgnoringModifiers.uppercased()
        guard c.count == 1, let ch = c.first, ch.isLetter || ch.isNumber else { return nil }
        return String(ch)
    }
}
