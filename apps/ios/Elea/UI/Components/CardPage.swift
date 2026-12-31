import SwiftUI

/// A page opened from another: `title` in the bar, and under it cards.
struct CardPage<Content: View>: View {
    let title: Text
    @ViewBuilder let content: Content

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 24) { content }
                .padding(.horizontal, Metrics.pageMargin)
                .padding(.top, 8)
                .padding(.bottom, 24)
                .readableWidth()
        }
        .scrollEdgeEffectStyle(.soft, for: .vertical)
        .background(Palette.page)
        .pageTitle(title)
    }
}

extension View {
    /// Lines do not get longer than they read well, however wide the window.
    func readableWidth() -> some View {
        frame(maxWidth: Metrics.readable).frame(maxWidth: .infinity)
    }
}

/// Rows as one card, under their title.
struct CardSection<Content: View>: View {
    let title: Text
    @ViewBuilder let content: Content

    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            title.type(.titleMedium, weight: .semibold)
                .foregroundStyle(Palette.text)
                .frame(maxWidth: .infinity, alignment: .leading)
                .padding(.horizontal, Metrics.titleMargin - Metrics.pageMargin)
                .accessibilityAddTraits(.isHeader)
            Segments { content }
        }
    }
}
