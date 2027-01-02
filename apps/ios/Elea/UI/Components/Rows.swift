import SwiftUI

/// What a row of a card says: an icon, what it is, and more about it below.
struct RowText: View {
    let icon: ImageResource
    let title: Text
    var detail: Text?
    var color = Palette.text

    var body: some View {
        HStack(spacing: 16) {
            Lucide(icon, size: 20).foregroundStyle(color == Palette.text ? Palette.secondaryText : color)
            VStack(alignment: .leading, spacing: 2) {
                title.type(.titleMedium).foregroundStyle(color)
                if let detail { detail.type(.bodySmall).foregroundStyle(Palette.secondaryText) }
            }
            .multilineTextAlignment(.leading)
            .frame(maxWidth: .infinity, alignment: .leading)
        }
    }
}

extension View {
    /// The room a row has around it in a card.
    func cardRow() -> some View {
        padding(.horizontal, 16).padding(.vertical, 12).frame(maxWidth: .infinity, minHeight: 56, alignment: .leading).contentShape(.rect)
    }
}

/// A row that only tells something.
struct FactRow: View {
    let icon: ImageResource
    let title: Text
    let detail: Text

    var body: some View {
        RowText(icon: icon, title: title, detail: detail).cardRow().accessibilityElement(children: .combine)
    }
}

/// A row that leads to another page.
struct LinkRow: View {
    let icon: ImageResource
    let title: Text
    var detail: Text?
    let action: () -> Void

    var body: some View {
        Button(action: action) {
            HStack(spacing: 12) {
                RowText(icon: icon, title: title, detail: detail)
                Lucide(.lucideChevronRight, size: 18).foregroundStyle(Palette.secondaryText)
            }
            .cardRow()
        }
        .buttonStyle(PressedRowStyle())
        .accessibilityElement(children: .combine)
    }
}

/// A row that is one of several things: its name, what is chosen, and the rest behind it.
struct ChoiceRow<Value: Hashable>: View {
    let icon: ImageResource
    let title: Text
    let options: [(value: Value, label: Text)]
    @Binding var chosen: Value

    var body: some View {
        Menu {
            Picker(selection: $chosen) {
                ForEach(options, id: \.value) { $0.label.tag($0.value) }
            } label: {
                title
            }
            .pickerStyle(.inline)
            .labelsHidden()
        } label: {
            HStack(spacing: 12) {
                RowText(icon: icon, title: title, detail: label)
                Lucide(.lucideChevronDown, size: 18).foregroundStyle(Palette.secondaryText)
            }
            .cardRow()
        }
        .buttonStyle(PressedRowStyle())
        .accessibilityLabel(title)
        .accessibilityValue(label ?? Text(verbatim: ""))
    }

    private var label: Text? { options.first { $0.value == chosen }?.label }
}

/// A row that is on or off.
struct SwitchRow: View {
    let icon: ImageResource
    let title: Text
    var detail: Text?
    let isOn: Bool
    let onChange: @MainActor (Bool) -> Void

    var body: some View {
        Toggle(isOn: Binding(get: { isOn }, set: onChange)) { RowText(icon: icon, title: title, detail: detail) }
            .tint(Palette.accent)
            .cardRow()
    }
}

struct PressedRowStyle: ButtonStyle {
    func makeBody(configuration: Configuration) -> some View {
        configuration.label.overlay(Palette.text.opacity(configuration.isPressed ? 0.06 : 0))
    }
}

struct PressedTileStyle: ButtonStyle {
    func makeBody(configuration: Configuration) -> some View {
        configuration.label.opacity(configuration.isPressed ? 0.7 : 1)
    }
}
