import SwiftUI

/// The page of everything before there is a library to show: the mark, and a form under it.
struct ConnectPage<Content: View>: View {
    @ViewBuilder let content: Content

    var body: some View {
        GeometryReader { page in
            ScrollView {
                VStack(spacing: 0) {
                    Image(.mark).resizable().frame(width: 64, height: 64).padding(.bottom, 20).accessibilityHidden(true)
                    content
                }
                .frame(maxWidth: 420)
                .padding(24)
                .frame(maxWidth: .infinity, minHeight: page.size.height)
                .followsCaret()
            }
            .scrollBounceBehavior(.basedOnSize)
            .scrollDismissesKeyboard(.interactively)
        }
    }
}

struct Heading: View {
    let title: Text
    let text: Text

    var body: some View {
        VStack(spacing: 6) {
            title.type(.titleLarge).foregroundStyle(Palette.text).accessibilityAddTraits(.isHeader)
            text.type(.bodyMedium).foregroundStyle(Palette.secondaryText)
        }
        .multilineTextAlignment(.center)
        .padding(.bottom, 24)
    }
}
