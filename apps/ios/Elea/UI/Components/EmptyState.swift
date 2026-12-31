import SwiftUI

struct EmptyState: View {
    let icon: ImageResource
    let title: LocalizedStringResource
    let text: LocalizedStringResource

    var body: some View {
        VStack(spacing: 6) {
            Lucide(icon, size: 36).foregroundStyle(Palette.secondaryText).padding(.bottom, 10)
            Text(title).type(.titleMedium).foregroundStyle(Palette.text)
            Text(text).type(.bodyMedium).foregroundStyle(Palette.secondaryText)
        }
        .multilineTextAlignment(.center)
        .frame(maxWidth: 360)
        .padding(32)
        .accessibilityElement(children: .combine)
    }
}
