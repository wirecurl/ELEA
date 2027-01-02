import EleaEngine
import SwiftUI

/// The sliders for the colours of some hues.
struct RangeControls: View {
    let desk: EditDesk
    @Binding var range: ColourRange

    private static let choices = ColourRange.all.map { SectionChoice(value: $0, name: $0.name, mark: $0.colour) }

    var body: some View {
        VStack(spacing: 4) {
            SectionBar(desk: desk, section: .ranges, choices: Self.choices, chosen: $range)
            AmountLines(desk: desk, amounts: range.amounts)
        }
    }
}

/// The sliders for the colour that is laid over the dark, the middle or the light of a photo.
struct GradingControls: View {
    let desk: EditDesk
    @Binding var tone: Tone

    private static let choices = Tone.all.map { SectionChoice(value: $0, name: $0.name) }

    var body: some View {
        VStack(spacing: 4) {
            SectionBar(desk: desk, section: .grading, choices: Self.choices, chosen: $tone)
            AmountLines(desk: desk, amounts: tone.amounts + [.balance, .blending])
        }
    }
}

/// A slider for each of the numbers, all of them in sight, since only together they make a colour.
private struct AmountLines: View {
    let desk: EditDesk
    let amounts: [Amount]

    var body: some View {
        VStack(spacing: 0) {
            ForEach(amounts, id: \.self) { AmountSlider(grip: desk.grip(of: $0), isList: true) }
        }
        .padding(.horizontal, Metrics.titleMargin)
    }
}
