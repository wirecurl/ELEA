import EleaEngine
import SwiftUI

/// The sliders for the colours of some hues, which a finger on the photo finds as well.
struct RangeControls: View {
    let desk: EditDesk
    @Bindable var tools: PhotoTools

    private static let choices = ColourRange.all.map { SectionChoice(value: $0, name: $0.name, mark: $0.colour) }

    var body: some View {
        VStack(spacing: 4) {
            SectionBar(
                desk: desk,
                section: .ranges,
                choices: Self.choices,
                chosen: $tools.range,
                tool: ToolSwitch(tools: tools, tool: .ranges, icon: .lucideMoveVertical, name: .editAim)
            )
            if tools.tool == .ranges { parts }
            AmountLines(desk: desk, amounts: tools.range.amounts)
        }
    }

    /// What of a colour a finger on the photo changes.
    private var parts: some View {
        ScrollView(.horizontal) {
            HStack(spacing: 8) {
                ForEach(ColourPart.all, id: \.self) { part in
                    Chip(icon: nil, text: Text(part.name), isSet: part == tools.part) { tools.part = part }
                }
            }
        }
        .contentMargins(.horizontal, Metrics.titleMargin, for: .scrollContent)
        .scrollIndicators(.hidden)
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
