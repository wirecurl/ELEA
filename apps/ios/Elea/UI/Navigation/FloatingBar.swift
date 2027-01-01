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

/// The tabs float above the content as a pill of glass, the open one inverted
/// and named. Slide along the pill, and the tab under the finger opens on
/// letting go.
struct FloatingBar: View {
    static let height: CGFloat = 58
    private nonisolated static let space = "pill"

    let selected: AppTab
    let onSelect: (AppTab) -> Void

    @State private var frames: [AppTab: CGRect] = [:]
    @GestureState private var hovered: AppTab?
    @State private var chosenBySliding = 0
    @Environment(\.accessibilityReduceMotion) private var reduceMotion

    var body: some View {
        pill
            .animation(reduceMotion ? nil : .snappy(duration: 0.3), value: hovered ?? selected)
            // As the system's own bars: they keep their size and show what is held in large.
            .dynamicTypeSize(...DynamicTypeSize.xLarge)
            .sensoryFeedback(.selection, trigger: hovered) { _, new in new != nil }
            .sensoryFeedback(.impact, trigger: chosenBySliding)
    }

    private var pill: some View {
        HStack(spacing: 2) {
            ForEach(AppTab.allCases, id: \.self) { tab in
                TabButton(tab: tab, isActive: tab == (hovered ?? selected), isSelected: tab == selected) { onSelect(tab) }
                    .onGeometryChange(for: CGRect.self) {
                        $0.frame(in: .named(Self.space))
                    } action: {
                        frames[tab] = $0
                    }
            }
        }
        .padding(6)
        .coordinateSpace(.named(Self.space))
        .contentShape(.capsule)
        .highPriorityGesture(slide)
        .glassEffect(.regular.interactive(), in: .capsule)
        .accessibilityElement(children: .contain)
        .accessibilityLabel(Text(.tabs))
        .accessibilityAddTraits(.isTabBar)
    }

    private var slide: some Gesture {
        DragGesture(minimumDistance: 8, coordinateSpace: .named(Self.space))
            .updating($hovered) { value, hovered, _ in hovered = tab(at: value.location.x) ?? hovered }
            .onEnded { value in
                guard let tab = tab(at: value.location.x) else { return }
                if tab != selected { chosenBySliding += 1 }
                onSelect(tab)
            }
    }

    private func tab(at x: CGFloat) -> AppTab? {
        frames.first { $0.value.minX <= x && x < $0.value.maxX }?.key
    }
}

private struct TabButton: View {
    let tab: AppTab
    /// Shows as the one to open: the open one, or while sliding the one under the finger.
    let isActive: Bool
    let isSelected: Bool
    let action: () -> Void

    var body: some View {
        Button(action: action) {
            HStack(spacing: 8) {
                Lucide(tab.icon)
                if isActive {
                    Text(tab.title).type(.labelLarge).lineLimit(1).transition(.opacity)
                }
            }
            .foregroundStyle(isActive ? Palette.inverseText : Palette.secondaryText)
            .padding(.horizontal, isActive ? 16 : 12)
            .frame(minWidth: 46, minHeight: 46)
            .background(isActive ? Palette.text : .clear, in: .capsule)
            .contentShape(.capsule)
        }
        .buttonStyle(.plain)
        .accessibilityLabel(Text(tab.title))
        .accessibilityAddTraits(isSelected ? .isSelected : [])
        .accessibilityShowsLargeContentViewer {
            Image(tab.icon)
            Text(tab.title)
        }
        .keyboardShortcut(tab.shortcut)
    }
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
