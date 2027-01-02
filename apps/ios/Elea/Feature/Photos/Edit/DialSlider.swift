import SwiftUI

/// A slider for a dial, along which a finger feels the marks. Two taps set it back.
struct DialSlider: View {
    let dial: Dial
    let onChange: (Double) -> Void
    /// The end of a drag, all of which is one step.
    let onLetGo: () -> Void
    let onReset: () -> Void
    /// Only a finger feels the marks, not what else moves the slider, such as VoiceOver.
    @State private var isHeld = false
    @State private var resets = 0
    @Environment(\.isEnabled) private var isEnabled

    var body: some View {
        Slider(
            value: Binding {
                dial.value
            } set: { place in
                let value = dial.step(at: place)
                if value != dial.value { onChange(value) }
                if !isHeld { onLetGo() }
            },
            in: dial.range,
            // It fills from there, also one that goes back to its end.
            neutralValue: max(dial.range.lowerBound, 0)
        ) {
            Text(dial.name)
        } onEditingChanged: { isEditing in
            isHeld = isEditing
            if !isEditing { onLetGo() }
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
        onReset()
    }
}

/// The value of a dial, which is set back with a tap.
struct DialNumber: View {
    let dial: Dial
    let onReset: () -> Void
    @Environment(\.isEnabled) private var isEnabled

    var body: some View {
        Button(action: onReset) {
            Text(verbatim: dial.told)
                .type(.labelLarge)
                .monospacedDigit()
                .lineLimit(1)
                .foregroundStyle(dial.isNeutral || !isEnabled ? Palette.secondaryText : Palette.accent)
                .frame(minWidth: 44, minHeight: 44, alignment: .trailing)
                .contentShape(.rect)
        }
        .buttonStyle(.plain)
        .disabled(dial.isNeutral)
        .accessibilityLabel(Text(.editNeutral(String(localized: dial.name))))
    }
}
