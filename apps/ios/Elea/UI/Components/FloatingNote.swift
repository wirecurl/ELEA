import SwiftUI

/// What there is to know about what it floats over, and a way to try again what failed.
struct FloatingNote: View {
    let text: Text
    var onRetry: (() -> Void)?

    var body: some View {
        HStack(spacing: 12) {
            text.type(.bodyMedium).foregroundStyle(Palette.text)
            if let onRetry {
                Button(action: onRetry) { Text(.retry).type(.labelLarge).foregroundStyle(Palette.accent) }.buttonStyle(.plain)
            }
        }
        .padding(.horizontal, 16)
        .padding(.vertical, 10)
        .glassEffect(.regular, in: .rect(cornerRadius: 20))
    }
}
