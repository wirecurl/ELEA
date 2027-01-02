import SwiftUI

/// One of several things to choose, or to take back once it `isSet`.
struct Chip: View {
    let icon: ImageResource?
    /// A dot of the colour it stands for.
    var mark: Color?
    let text: Text
    let isSet: Bool
    /// What VoiceOver says instead.
    var told: Text?
    let action: () -> Void

    var body: some View {
        Button(action: action) { ChipLabel(icon: icon, mark: mark, text: text, isSet: isSet) }
            .buttonStyle(.plain)
            .accessibilityLabel(told ?? text)
            .accessibilityAddTraits(isSet ? .isSelected : [])
    }
}

/// How a chip looks, for one that opens a menu.
struct ChipLabel: View {
    let icon: ImageResource?
    var mark: Color?
    let text: Text
    let isSet: Bool

    var body: some View {
        HStack(spacing: 6) {
            if let icon { Lucide(icon, size: 16, relativeTo: .subheadline) }
            if let mark { Circle().fill(mark).frame(width: 14, height: 14) }
            text.type(.labelLarge).lineLimit(1)
        }
        .foregroundStyle(isSet ? Palette.onAccent : Palette.text)
        .padding(.horizontal, 12)
        .padding(.vertical, 6)
        .frame(minHeight: 36)
        .background(isSet ? Palette.accent : .clear, in: .capsule)
        .overlay { if !isSet { Capsule().strokeBorder(Palette.secondaryText.opacity(0.45)) } }
        // As high as a finger needs.
        .padding(.vertical, 4)
        .contentShape(.rect)
    }
}
