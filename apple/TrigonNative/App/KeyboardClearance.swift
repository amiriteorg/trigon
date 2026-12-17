import SwiftUI

/// Where a panel goes while the on-screen keyboard is up: lifted until its bottom clears the
/// keyboard, never above `ceiling` (the ribbon), and no taller than the room between them (it
/// scrolls inside). With the keyboard down it stays where it is, as tall as its content.
enum KeyboardClearance {
    static let margin: CGFloat = 10

    /// The panel's height and how far it rises, from its top and content height as laid out,
    /// the keyboard's top (nil: no keyboard) and the highest the panel may go; all in the
    /// window's points.
    static func layout(top: CGFloat, content: CGFloat, keyboardTop: CGFloat?, ceiling: CGFloat) -> (height: CGFloat, lift: CGFloat) {
        guard let keyboardTop, keyboardTop.isFinite else { return (content, 0) }
        let room = max(0, keyboardTop - margin - ceiling)
        let height = min(content, room)
        let lift = max(0, top + height - (keyboardTop - margin))
        return (height, min(lift, max(0, top - ceiling)))
    }
}

#if os(iOS)
/// Keeps a panel clear of the on-screen keyboard, by `KeyboardClearance`.
struct ClearOfKeyboard: ViewModifier {
    let ceiling: CGFloat
    @State private var keyboardTop: CGFloat?
    @State private var top: CGFloat = 0
    @State private var content: CGFloat = 0

    func body(content panel: Content) -> some View {
        let (height, lift) = KeyboardClearance.layout(top: top, content: content, keyboardTop: keyboardTop, ceiling: ceiling)
        ScrollView {
            panel.onGeometryChange(for: CGFloat.self) { $0.size.height } action: { content = $0 }
        }
        .scrollBounceBehavior(.basedOnSize)
        // No panel open, no room taken (so no touches meant for the model are caught here);
        // as wide as the panel, not the column.
        .frame(height: content > 0 ? height : 0)
        .fixedSize(horizontal: true, vertical: false)
        .onGeometryChange(for: CGFloat.self) { $0.frame(in: .global).minY } action: { top = $0 }
        .offset(y: -lift)
        .trigonAnimation(Theme.Motion.interactive, value: lift)
        .onReceive(NotificationCenter.default.publisher(for: UIResponder.keyboardWillChangeFrameNotification)) { note in
            guard let end = note.userInfo?[UIResponder.keyboardFrameEndUserInfoKey] as? CGRect else { return }
            // Off screen (hidden), or only the shortcut bar of a hardware keyboard: no lift.
            let screen = UIScreen.main.bounds.height
            keyboardTop = end.minY >= screen - 80 ? nil : end.minY
        }
        .onReceive(NotificationCenter.default.publisher(for: UIResponder.keyboardWillHideNotification)) { _ in keyboardTop = nil }
    }
}
#endif

extension View {
    /// On iPad, lifts the panel clear of the on-screen keyboard (and scrolls it when it is
    /// still too tall); on the Mac, nothing.
    @ViewBuilder func clearOfKeyboard(ceiling: CGFloat) -> some View {
        #if os(iOS)
        modifier(ClearOfKeyboard(ceiling: ceiling))
        #else
        self
        #endif
    }
}
