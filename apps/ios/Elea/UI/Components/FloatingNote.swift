import SwiftUI

/// What there is to know about what it floats over, and a way to try again what failed.
struct FloatingNote: View {
    let text: Text
    var onRetry: (() -> Void)?

    var body: some View {
        FloatingCard {
            text.type(.bodyMedium).foregroundStyle(Palette.text)
        } actions: {
            if let onRetry { FloatingAction(name: .retry, action: onRetry) }
        }
    }
}

/// What can be done stands beside the rest, or below it where the text is large.
struct FloatingCard<Content: View, Actions: View>: View {
    @ViewBuilder let content: Content
    @ViewBuilder let actions: Actions
    @Environment(\.dynamicTypeSize) private var typeSize

    var body: some View {
        let isLarge = typeSize.isAccessibilitySize
        let layout = isLarge ? AnyLayout(VStackLayout(alignment: .trailing, spacing: 8)) : AnyLayout(HStackLayout(spacing: 12))
        layout {
            HStack(spacing: 12) { content }.frame(maxWidth: isLarge ? .infinity : nil, alignment: .leading)
            actions
        }
        .padding(.horizontal, 16)
        .padding(.vertical, 10)
        .glassEffect(.regular, in: .rect(cornerRadius: 20))
    }
}

/// What can be done about what a `FloatingCard` tells.
struct FloatingAction: View {
    let name: LocalizedStringResource
    let action: () -> Void

    var body: some View {
        Button(action: action) { Text(name).type(.labelLarge).foregroundStyle(Palette.accent) }.buttonStyle(.plain)
    }
}
