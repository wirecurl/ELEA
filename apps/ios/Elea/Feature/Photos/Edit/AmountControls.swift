import EleaEngine
import SwiftUI

/// The numbers of a part: below the photo one of them with the others to choose from, and beside it all.
struct AmountControls: View {
    let desk: EditDesk
    let amounts: [Amount]
    let isList: Bool
    @Binding var chosen: Amount?

    var body: some View {
        if isList {
            ScrollView {
                VStack(spacing: 4) { ForEach(amounts, id: \.self, content: slider) }.padding(.vertical, 8)
            }
        } else {
            let shown = chosen ?? amounts[0]
            VStack(spacing: 4) {
                slider(shown)
                AmountChips(desk: desk, amounts: amounts, shown: shown) { chosen = $0 }
            }
            .padding(.vertical, 8)
        }
    }

    private func slider(_ amount: Amount) -> some View {
        AmountSlider(
            dial: desk.dial(of: amount),
            isList: isList,
            onChange: { desk.set(amount, to: $0) },
            onLetGo: desk.letGo,
            onReset: { desk.reset(amount) }
        )
        .padding(.horizontal, Metrics.titleMargin)
        // Each has its own finger and place.
        .id(amount)
    }
}

/// A slider below its name and number, or in a list between them if there is room.
private struct AmountSlider: View {
    let dial: Dial
    let isList: Bool
    let onChange: (Double) -> Void
    let onLetGo: () -> Void
    let onReset: () -> Void
    @ScaledMetric(relativeTo: .subheadline) private var nameWidth: CGFloat = 104
    @ScaledMetric(relativeTo: .subheadline) private var numberWidth: CGFloat = 46

    private static let least: CGFloat = 130

    var body: some View {
        if isList {
            ViewThatFits(in: .horizontal) {
                HStack(spacing: 8) {
                    name.lineLimit(1).frame(width: nameWidth, alignment: .leading)
                    slider.frame(minWidth: Self.least, idealWidth: Self.least)
                    number.frame(width: numberWidth, alignment: .trailing)
                }
                stack
            }
        } else {
            stack
        }
    }

    private var stack: some View {
        VStack(spacing: 0) {
            HStack(spacing: 12) {
                name
                Spacer(minLength: 0)
                number
            }
            slider
        }
    }

    /// The slider says it to VoiceOver.
    private var name: some View {
        Text(dial.name).type(.labelLarge).foregroundStyle(Palette.text).accessibilityHidden(true)
    }

    private var slider: some View {
        DialSlider(dial: dial, onChange: onChange, onLetGo: onLetGo, onReset: onReset).frame(minHeight: 44)
    }

    private var number: some View { DialNumber(dial: dial, onReset: onReset) }
}

/// What there is to set, in a row to swipe through, and what is set already.
private struct AmountChips: View {
    let desk: EditDesk
    let amounts: [Amount]
    let shown: Amount
    let onChoose: (Amount) -> Void
    @Environment(\.accessibilityReduceMotion) private var reduceMotion

    var body: some View {
        ScrollViewReader { row in
            ScrollView(.horizontal) {
                HStack(spacing: 8) {
                    ForEach(amounts, id: \.self) { amount in
                        Chip(icon: nil, text: Text(verbatim: text(of: amount)), isSet: amount == shown) { onChoose(amount) }
                    }
                }
            }
            .contentMargins(.horizontal, Metrics.titleMargin, for: .scrollContent)
            .scrollIndicators(.hidden)
            .onAppear { row.scrollTo(shown) }
            .onChange(of: shown) { withAnimation(reduceMotion ? nil : .smooth(duration: 0.25)) { row.scrollTo(shown) } }
        }
    }

    /// Without the value of the one that shows: it stands above, and here would move the others while it changes.
    private func text(of amount: Amount) -> String {
        let dial = desk.dial(of: amount)
        let name = String(localized: dial.name)
        return amount == shown || dial.isNeutral ? name : "\(name) \(dial.told)"
    }
}
