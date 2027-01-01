import SwiftUI

/// Looks through choices that are more than fit on a screen; fewer need none.
struct ChoiceField: View {
    private static let from = 9

    let label: LocalizedStringResource
    let count: Int
    @Binding var text: String

    var body: some View {
        if count >= Self.from {
            HStack(spacing: 12) {
                Lucide(.lucideSearch, size: 18).foregroundStyle(Palette.secondaryText)
                TextField(text: $text) { Text(label).foregroundStyle(Palette.secondaryText) }
                    .textFieldStyle(.plain)
                    .type(.bodyLarge)
                    .foregroundStyle(Palette.text)
                    .submitLabel(.done)
                    .autocorrectionDisabled()
            }
            .padding(.horizontal, 16)
            .frame(minHeight: 52)
            .background(Palette.card, in: .rect(cornerRadius: 16, style: .continuous))
        }
    }
}

extension String {
    var isBlank: Bool { allSatisfy(\.isWhitespace) }

    /// Whether `name` has this, whatever its case and accents, or this is nothing.
    func isFound(in name: String) -> Bool {
        let sought = trimmingCharacters(in: .whitespacesAndNewlines)
        return sought.isEmpty || name.localizedStandardContains(sought)
    }
}
