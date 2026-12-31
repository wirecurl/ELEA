import SwiftUI

/// The big title a top-level page starts with. It scrolls away with the
/// content, and the capsule of `topLevelPage` takes its place.
struct LargeTitle: View {
    let text: Text

    var body: some View {
        // A size smaller before a word is parted.
        ViewThatFits(in: .horizontal) {
            text.type(.headlineLarge).lineLimit(1)
            text.type(.headlineMedium).lineLimit(1)
            text.type(.headlineLarge)
        }
        .foregroundStyle(Palette.text)
        .multilineTextAlignment(.leading)
        .accessibilityElement(children: .combine)
        .accessibilityAddTraits(.isHeader)
    }
}

/// Beside a large title: turns while the library is brought up to date, if that takes a while. Its room is always there.
struct RefreshMark: View {
    let isRefreshing: Bool
    @State private var isShown = false
    @Environment(\.accessibilityReduceMotion) private var reduceMotion

    var body: some View {
        Color.clear
            .frame(width: 20, height: 20)
            // Not only made invisible, as it would go on turning.
            .overlay {
                if isShown {
                    ProgressView()
                        .controlSize(.small)
                        .tint(Palette.secondaryText)
                        .accessibilityLabel(Text(.refreshing))
                        .transition(.opacity)
                }
            }
            .animation(reduceMotion ? nil : .smooth(duration: 0.25), value: isShown)
            .task(id: isRefreshing) {
                // Most are over before anybody could read a sign of them.
                if isRefreshing, (try? await Task.sleep(for: .seconds(1))) == nil { return }
                isShown = isRefreshing
            }
    }
}

extension View {
    /// For the scrolling content of a top-level page: its ground, the room for
    /// the floating bar, and `capsule` in glass once the large title is gone.
    /// The content starts at the window's edge and leaves the status bar its height itself:
    /// scrolling to a row of a `List` takes no notice of content margins.
    func topLevelPage(@ViewBuilder capsule: () -> some View) -> some View {
        modifier(TopLevelPage(capsule: capsule()))
    }
}

private struct TopLevelPage<Capsule: View>: ViewModifier {
    let capsule: Capsule
    @State private var isTitleGone = false
    @ScaledMetric(lineOf: .headlineLarge) private var titleLine: CGFloat
    @Environment(\.statusBarHeight) private var statusBarHeight

    func body(content: Content) -> some View {
        let gone = titleLine + 6
        content
            .onScrollGeometryChange(for: Bool.self) {
                $0.contentOffset.y + $0.contentInsets.top > gone
            } action: { _, isGone in
                isTitleGone = isGone
            }
            .ignoresSafeArea(.container, edges: .top)
            .contentMargins(.top, statusBarHeight, for: .scrollIndicators)
            .scrollEdgeEffectHidden(!isTitleGone, for: .top)
            .roomForFloatingBar()
            .titleCapsule(isShown: isTitleGone) { capsule }
            .background(Palette.page)
            .toolbarVisibility(.hidden, for: .navigationBar)
    }
}

extension View {
    /// Shows `capsule` in glass at the top once the large title is gone.
    func titleCapsule(isShown: Bool, @ViewBuilder capsule: () -> some View) -> some View {
        modifier(CapsuleOverlay(isShown: isShown, capsule: capsule()))
    }
}

private struct CapsuleOverlay<Capsule: View>: ViewModifier {
    let isShown: Bool
    let capsule: Capsule
    @Environment(\.accessibilityReduceMotion) private var reduceMotion

    func body(content: Content) -> some View {
        content
            // Not in the navigation bar: over the large title an empty one takes the taps meant for that, and one that
            // comes and goes has SwiftUI draw the page further and further from where it reacts.
            .overlay(alignment: .top) {
                if isShown { capsule.glassEffect(.regular.interactive(), in: .capsule) }
            }
            .animation(reduceMotion ? nil : .smooth(duration: 0.25), value: isShown)
    }
}

struct TitleCapsule: View {
    let text: Text

    var body: some View {
        text.type(.titleMedium, weight: .semibold)
            .lineLimit(1)
            .foregroundStyle(Palette.text)
            .padding(.horizontal, 18)
            .frame(height: 44)
            // As the titles in the system's bars, which stop growing with it.
            .dynamicTypeSize(...DynamicTypeSize.xxLarge)
            .accessibilityElement(children: .combine)
            .accessibilityAddTraits(.isHeader)
    }
}

/// A top-level page of a title and cards.
struct TitlePage<Content: View, Actions: View>: View {
    let title: LocalizedStringResource
    /// Changes when the person asks for the open tab again, which leads back to the top.
    let returns: Int
    var isRefreshing = false
    @ViewBuilder let content: Content
    /// What can be done on the page, at the top right.
    @ViewBuilder let actions: Actions
    @State private var position = ScrollPosition()
    @Environment(\.statusBarHeight) private var statusBarHeight

    var body: some View {
        ScrollView {
            VStack(spacing: 24) {
                HStack(spacing: 12) {
                    LargeTitle(text: Text(title))
                    RefreshMark(isRefreshing: isRefreshing)
                }
                .frame(maxWidth: .infinity, alignment: .leading)
                .padding(.horizontal, Metrics.titleMargin)
                .padding(.top, statusBarHeight + 12)
                content.padding(.horizontal, Metrics.pageMargin)
            }
            .padding(.bottom, 16)
            .readableWidth()
        }
        .scrollPosition($position)
        .onChange(of: returns) { withAnimation { position.scrollTo(edge: .top) } }
        .topLevelPage { TitleCapsule(text: Text(title)) }
        .overlay(alignment: .topTrailing) {
            if Actions.self != EmptyView.self {
                HStack(spacing: 0) { actions }.floatingActions(padding: 0).padding(.trailing, 16)
            }
        }
    }
}

extension TitlePage where Actions == EmptyView {
    init(title: LocalizedStringResource, returns: Int, isRefreshing: Bool = false, @ViewBuilder content: () -> Content) {
        self.init(title: title, returns: returns, isRefreshing: isRefreshing, content: content) { EmptyView() }
    }
}
