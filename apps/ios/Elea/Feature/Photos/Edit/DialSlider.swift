import SwiftUI

/// A slider for a dial, along which a finger feels the marks. Two taps set it back.
struct DialSlider: View {
    let grip: DialGrip
    /// A finger is on it.
    var onTouch: () -> Void = {}
    /// Only a finger feels the marks, not what else moves the slider, such as VoiceOver.
    @State private var isHeld = false
    @State private var resets = 0
    @Environment(\.isEnabled) private var isEnabled

    private var dial: Dial { grip.dial }

    var body: some View {
        Slider(
            value: Binding {
                dial.value
            } set: { place in
                let value = dial.step(at: place)
                if value != dial.value { grip.onChange(value) }
                if !isHeld { grip.onLetGo() }
            },
            in: dial.range,
            // It fills from there, also one that goes back to its end.
            neutralValue: max(dial.range.lowerBound, 0)
        ) {
            Text(dial.name)
        } onEditingChanged: { isEditing in
            isHeld = isEditing
            if isEditing { onTouch() } else { grip.onLetGo() }
        }
        .tint(dial.track.isEmpty ? Palette.accent : .clear)
        .background {
            if !dial.track.isEmpty {
                LinearGradient(colors: dial.track, startPoint: .leading, endPoint: .trailing)
                    .frame(height: 6)
                    .clipShape(.capsule)
                    .opacity(isEnabled ? 1 : 0.5)
            }
        }
        .simultaneousGesture(TapGesture(count: 2).onEnded(reset))
        .sensoryFeedback(trigger: dial.value) { isHeld ? dial.marks.tick(from: $0, to: $1)?.feedback : nil }
        .sensoryFeedback(Marks.Tick.stop.feedback, trigger: resets)
        .accessibilityValue(Text(verbatim: dial.told))
        .accessibilityAction(named: Text(.editNeutral(String(localized: dial.name))), reset)
    }

    private func reset() {
        if dial.isNeutral { return }
        resets += 1
        grip.reset()
    }
}

/// The value of a dial, which is set back with a tap.
struct DialNumber: View {
    let grip: DialGrip

    var body: some View {
        ResettingNumber(name: grip.dial.name, told: grip.dial.told, isNeutral: grip.dial.isNeutral, onReset: grip.reset)
    }
}

/// A value that a tap sets back.
struct ResettingNumber: View {
    let name: LocalizedStringResource
    let told: String
    let isNeutral: Bool
    let onReset: () -> Void
    @Environment(\.isEnabled) private var isEnabled

    var body: some View {
        Button(action: onReset) {
            Text(verbatim: told)
                .type(.labelLarge)
                .monospacedDigit()
                .lineLimit(1)
                .foregroundStyle(isNeutral || !isEnabled ? Palette.secondaryText : Palette.accent)
                .frame(minWidth: 44, minHeight: 44, alignment: .trailing)
                .contentShape(.rect)
        }
        .buttonStyle(.plain)
        .disabled(isNeutral)
        .accessibilityLabel(Text(.editNeutral(String(localized: name))))
    }
}
