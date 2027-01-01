import SwiftUI

/// A page that comes up from below: its title, what there is to choose, and the button that is done with it.
struct SheetPage<Content: View, Footer: View>: View {
    let title: LocalizedStringResource
    @ViewBuilder let content: Content
    @ViewBuilder let footer: Footer

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 16) {
                Text(title)
                    .type(.titleLarge)
                    .foregroundStyle(Palette.text)
                    .padding(.horizontal, Metrics.titleMargin - Metrics.pageMargin)
                    .accessibilityAddTraits(.isHeader)
                content
            }
            .padding(.horizontal, Metrics.pageMargin)
            .padding(.vertical, 24)
        }
        .scrollDismissesKeyboard(.interactively)
        .safeAreaInset(edge: .bottom, spacing: 0) {
            Group(subviews: footer) { buttons in
                // Room around nothing would cover the page.
                if !buttons.isEmpty {
                    VStack(spacing: 8) { buttons }
                        .padding(.horizontal, Metrics.titleMargin)
                        .padding(.vertical, 8)
                        .background(Palette.page)
                }
            }
        }
        .background(Palette.page)
        .presentationDetents([.medium, .large])
        .presentationDragIndicator(.visible)
    }
}

/// What a sheet says about its choices, in line with its title.
struct SheetText: View {
    let text: Text

    init(_ text: LocalizedStringResource) { self.text = Text(text) }
    init(_ text: Text) { self.text = text }

    var body: some View {
        text.type(.bodyMedium)
            .foregroundStyle(Palette.secondaryText)
            .padding(.horizontal, Metrics.titleMargin - Metrics.pageMargin)
            .fixedSize(horizontal: false, vertical: true)
    }
}

/// A row that is chosen or not, with a picture before it.
struct CheckRow<Picture: View>: View {
    let title: Text
    var detail: Text?
    let isChosen: Bool
    let onToggle: () -> Void
    @ViewBuilder let picture: Picture

    var body: some View {
        Button(action: onToggle) {
            HStack(spacing: 14) {
                picture
                VStack(alignment: .leading, spacing: 2) {
                    title.type(.titleMedium).foregroundStyle(Palette.text).lineLimit(2)
                    if let detail { detail.type(.bodySmall).foregroundStyle(Palette.secondaryText) }
                }
                .multilineTextAlignment(.leading)
                .frame(maxWidth: .infinity, alignment: .leading)
                // Its room is always there, so the text stays as it is when the row is chosen.
                Lucide(.lucideCircleCheck).foregroundStyle(Palette.accent).opacity(isChosen ? 1 : 0)
            }
            .cardRow()
        }
        .buttonStyle(PressedRowStyle())
        .accessibilityElement(children: .combine)
        .accessibilityAddTraits(isChosen ? .isSelected : [])
    }
}

extension CheckRow where Picture == EmptyView {
    init(title: Text, detail: Text? = nil, isChosen: Bool, onToggle: @escaping () -> Void) {
        self.init(title: title, detail: detail, isChosen: isChosen, onToggle: onToggle) { EmptyView() }
    }
}
