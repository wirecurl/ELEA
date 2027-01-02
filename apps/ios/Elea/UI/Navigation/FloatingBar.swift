import SwiftUI

extension EnvironmentValues {
    /// Where what floats at the bottom ends, from the bottom of the safe area:
    /// below it where a home indicator leaves room, as the system's own bars.
    @Entry var floatingOffset: CGFloat = 0
    /// Of the window, whatever bars a page puts below it.
    @Entry var statusBarHeight: CGFloat = 0
}

extension EdgeInsets {
    /// `floatingOffset` in a window with these.
    var floatingOffset: CGFloat { max(bottom - 12, 16) - bottom }
}

/// The tabs of the app, which float above the content.
struct FloatingBar: View {
    static let height: CGFloat = 58

    let selected: AppTab
    let onSelect: (AppTab) -> Void

    var body: some View { TabPill(places: AppTab.allCases, selected: selected, onSelect: onSelect) }
}

extension View {
    /// Room below what scrolls for the floating bar, which no page owns.
    func roomForFloatingBar() -> some View {
        modifier(FloatingBarRoom())
    }
}

private struct FloatingBarRoom: ViewModifier {
    /// Below the page: more than any home indicator takes, less than any keyboard.
    private nonisolated static let keyboardRoom: CGFloat = 100

    /// The bar is behind the keyboard then.
    @State private var isTyping = false
    @Environment(\.floatingOffset) private var floatingOffset

    func body(content: Content) -> some View {
        content
            // The system leaves the edge effect out under a bar that draws nothing at all.
            .safeAreaBar(edge: .bottom, spacing: 0) {
                Palette.page.opacity(0.01).frame(height: isTyping ? 0 : FloatingBar.height + floatingOffset)
            }
            .scrollEdgeEffectStyle(.soft, for: .vertical)
            .onGeometryChange(for: Bool.self) {
                $0.safeAreaInsets.bottom > Self.keyboardRoom
            } action: {
                isTyping = $0
            }
    }
}
