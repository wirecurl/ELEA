import SwiftUI

/// The one filled button of a form, as wide as its fields.
struct ActionButton: View {
    let title: LocalizedStringResource
    var isBusy = false
    let action: () -> Void
    @Environment(\.isEnabled) private var isEnabled

    var body: some View {
        Button(action: action) {
            ZStack {
                Text(title).type(.titleMedium).opacity(isBusy ? 0 : 1)
                if isBusy { ProgressView().tint(Palette.onAccent) }
            }
            .foregroundStyle(isEnabled ? Palette.onAccent : Palette.secondaryText)
            .frame(maxWidth: .infinity, minHeight: 52)
            .background(isEnabled ? Palette.accent : Palette.inactive, in: .capsule)
            .contentShape(.capsule)
        }
        .buttonStyle(ActionStyle())
        .allowsHitTesting(!isBusy)
        .accessibilityLabel(Text(title))
    }
}

/// Unlike the plain one it leaves a disabled button as it is drawn: that fades its text until it is hard to read.
private struct ActionStyle: ButtonStyle {
    func makeBody(configuration: Configuration) -> some View {
        configuration.label.opacity(configuration.isPressed ? 0.75 : 1)
    }
}

/// What else can be done on a page with an `ActionButton`.
struct QuietButton: View {
    let title: LocalizedStringResource
    let action: () -> Void

    var body: some View {
        Button(action: action) {
            Text(title).type(.labelLarge).foregroundStyle(Palette.accent).padding(.horizontal, 16).frame(minHeight: 44).contentShape(.rect)
        }
        .buttonStyle(.plain)
    }
}

/// A line to write in, `field`, with its name above and what is wrong with it below.
struct FormField<Field: View>: View {
    let label: LocalizedStringResource
    var problem: String?
    @ViewBuilder let field: Field

    var body: some View {
        VStack(alignment: .leading, spacing: 6) {
            Text(label).type(.labelLarge).foregroundStyle(Palette.secondaryText).padding(.horizontal, 4).accessibilityHidden(true)
            HStack(spacing: 0) { field }
                .textFieldStyle(.plain)
                .type(.bodyLarge)
                .foregroundStyle(Palette.text)
                .padding(.leading, 16)
                .frame(minHeight: 52)
                .background(Palette.card, in: .rect(cornerRadius: 16, style: .continuous))
                .overlay {
                    if problem != nil { RoundedRectangle(cornerRadius: 16, style: .continuous).strokeBorder(Palette.error) }
                }
            if let problem { ProblemText(problem).padding(.horizontal, 4) }
        }
    }
}

struct ProblemText: View {
    private let text: String

    init(_ text: String) { self.text = text }

    var body: some View {
        Text(verbatim: text)
            .type(.bodyMedium)
            .foregroundStyle(Palette.error)
            .fixedSize(horizontal: false, vertical: true)
            .frame(maxWidth: .infinity, alignment: .leading)
            .onChange(of: text, initial: true) { AccessibilityNotification.Announcement(text).post() }
    }
}
