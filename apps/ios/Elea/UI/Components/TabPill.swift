import SwiftUI

/// Somewhere a pill of tabs leads to.
nonisolated protocol TabPlace: Hashable {
    var title: LocalizedStringResource { get }
    @MainActor var icon: ImageResource { get }
    var shortcut: KeyboardShortcut? { get }
}

private nonisolated let space = "pill"

/// Tabs as a pill of glass, the open one inverted and named. Slide along the pill, and the tab under the finger opens on
/// letting go.
struct TabPill<Place: TabPlace>: View {
    let places: [Place]
    let selected: Place
    /// Below each other, for a place beside something.
    var isRail = false
    let onSelect: (Place) -> Void

    @State private var frames: [Place: CGRect] = [:]
    @GestureState private var hovered: Place?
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
        Group {
            if isRail {
                tabs(areNamed: false)
            } else {
                // Many tabs on a narrow phone leave no room for a name.
                ViewThatFits(in: .horizontal) {
                    tabs(areNamed: true)
                    tabs(areNamed: false)
                }
            }
        }
        .padding(6)
        .coordinateSpace(.named(space))
        .contentShape(.capsule)
        .highPriorityGesture(slide)
        .glassEffect(.regular.interactive(), in: .capsule)
        .accessibilityElement(children: .contain)
        .accessibilityLabel(Text(.tabs))
        .accessibilityAddTraits(.isTabBar)
    }

    private func tabs(areNamed: Bool) -> some View {
        let line = isRail ? AnyLayout(VStackLayout(spacing: 2)) : AnyLayout(HStackLayout(spacing: 2))
        return line {
            ForEach(places, id: \.self) { place in
                TabButton(
                    place: place,
                    isActive: place == (hovered ?? selected),
                    isSelected: place == selected,
                    isNamed: areNamed
                ) { onSelect(place) }
                .onGeometryChange(for: CGRect.self) {
                    $0.frame(in: .named(space))
                } action: {
                    frames[place] = $0
                }
            }
        }
    }

    private var slide: some Gesture {
        DragGesture(minimumDistance: 8, coordinateSpace: .named(space))
            .updating($hovered) { value, hovered, _ in hovered = place(at: value.location) ?? hovered }
            .onEnded { value in
                guard let place = place(at: value.location) else { return }
                if place != selected { chosenBySliding += 1 }
                onSelect(place)
            }
    }

    private func place(at point: CGPoint) -> Place? {
        frames.first { _, frame in
            isRail ? frame.minY <= point.y && point.y < frame.maxY : frame.minX <= point.x && point.x < frame.maxX
        }?.key
    }
}

private struct TabButton<Place: TabPlace>: View {
    let place: Place
    /// Shows as the one to open: the open one, or while sliding the one under the finger.
    let isActive: Bool
    let isSelected: Bool
    /// Whether it says what it is while it is active.
    let isNamed: Bool
    let action: () -> Void

    var body: some View {
        Button(action: action) {
            HStack(spacing: 8) {
                Lucide(place.icon)
                if isActive, isNamed {
                    Text(place.title).type(.labelLarge).lineLimit(1).transition(.opacity)
                }
            }
            .foregroundStyle(isActive ? Palette.inverseText : Palette.secondaryText)
            .padding(.horizontal, isActive && isNamed ? 16 : 12)
            .frame(minWidth: 46, minHeight: 46)
            .background(isActive ? Palette.text : .clear, in: .capsule)
            .contentShape(.capsule)
        }
        .buttonStyle(.plain)
        .accessibilityLabel(Text(place.title))
        .accessibilityAddTraits(isSelected ? .isSelected : [])
        .accessibilityShowsLargeContentViewer {
            Image(place.icon)
            Text(place.title)
        }
        .keyboardShortcut(place.shortcut)
    }
}
