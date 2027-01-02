import EleaEngine
import SwiftUI

/// What the sections of an editor are about, kept while other controls show.
@Observable
final class SectionTables {
    let curve: CurveTable
    let tools: PhotoTools
    var tone = Tone.shadows

    init(_ desk: EditDesk) { (curve, tools) = (CurveTable(desk), PhotoTools(desk)) }
}

/// The numbers and sections of a part: below the photo one of them with the others to choose from, and beside it all.
struct AmountControls: View {
    let desk: EditDesk
    let part: EditPart
    let tables: SectionTables
    let isList: Bool
    @Binding var chosen: EditChoice?

    private var shown: EditChoice? { chosen ?? part.first }

    var body: some View {
        if isList {
            ScrollView {
                VStack(spacing: 4) {
                    ForEach(part.amounts, id: \.self, content: slider)
                    ForEach(part.sections, id: \.self) { section in
                        Text(section.name)
                            .type(.labelLarge)
                            .frame(maxWidth: .infinity, alignment: .leading)
                            .padding(.horizontal, Metrics.titleMargin)
                            .padding(.top, 16)
                            .accessibilityAddTraits(.isHeader)
                        controls(of: section)
                    }
                }
                .padding(.vertical, 8)
            }
        } else {
            VStack(spacing: 4) {
                switch shown {
                case .amount(let amount): slider(amount)
                case .section(let section): controls(of: section)
                case nil: EmptyView()
                }
                AmountChips(desk: desk, part: part, shown: shown) { chosen = $0 }
            }
            .padding(.vertical, 8)
        }
    }

    private func slider(_ amount: Amount) -> some View {
        AmountSlider(
            grip: desk.grip(of: amount),
            isList: isList,
            isChosen: .amount(amount) == shown,
            tool: tool(for: amount),
            onChoose: { chosen = .amount(amount) }
        )
        .padding(.horizontal, Metrics.titleMargin)
        // Each has its own finger and place.
        .id(amount)
    }

    private func tool(for amount: Amount) -> ToolSwitch? {
        amount == .temperature ? ToolSwitch(tools: tables.tools, tool: .white, icon: .lucidePipette, name: .editWhitePick) : nil
    }

    @ViewBuilder
    private func controls(of section: EditSection) -> some View {
        @Bindable var tables = tables
        switch section {
        case .curves: ToneCurve(desk: desk, table: tables.curve, isList: isList)
        case .ranges: RangeControls(desk: desk, tools: tables.tools)
        case .grading: GradingControls(desk: desk, tone: $tables.tone)
        }
    }
}

/// A slider below its name and number, or in a list between them if there is room. There the one is marked that a swipe
/// over the photo turns.
struct AmountSlider: View {
    let grip: DialGrip
    let isList: Bool
    var isChosen = false
    /// What sets it by the photo.
    var tool: ToolSwitch?
    var onChoose: () -> Void = {}
    @ScaledMetric(relativeTo: .subheadline) private var nameWidth: CGFloat = 104
    @ScaledMetric(relativeTo: .subheadline) private var numberWidth: CGFloat = 46

    private static let least: CGFloat = 130

    var body: some View {
        if isList, tool == nil {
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
                // As high as the number, so that the slider stays where it is.
                tool.padding(.vertical, -1)
                number
            }
            slider
        }
    }

    /// The slider says it to VoiceOver.
    private var name: some View {
        Text(grip.dial.name).type(.labelLarge).foregroundStyle(isList && isChosen ? Palette.accent : Palette.text).accessibilityHidden(true)
    }

    private var slider: some View {
        DialSlider(grip: grip, onTouch: onChoose).frame(minHeight: 44)
    }

    private var number: some View { DialNumber(grip: grip) }
}

/// What there is to set, in a row to swipe through, and what is set already.
private struct AmountChips: View {
    let desk: EditDesk
    let part: EditPart
    let shown: EditChoice?
    let onChoose: (EditChoice) -> Void
    @Environment(\.accessibilityReduceMotion) private var reduceMotion

    private var choices: [EditChoice] { part.amounts.map(EditChoice.amount) + part.sections.map(EditChoice.section) }

    var body: some View {
        ScrollViewReader { row in
            ScrollView(.horizontal) {
                HStack(spacing: 8) {
                    ForEach(choices, id: \.self) { choice in
                        Chip(icon: nil, text: Text(verbatim: text(of: choice)), isSet: choice == shown) { onChoose(choice) }
                    }
                }
            }
            .contentMargins(.horizontal, Metrics.titleMargin, for: .scrollContent)
            .scrollIndicators(.hidden)
            .onAppear { show(in: row) }
            .onChange(of: shown) { withAnimation(reduceMotion ? nil : .smooth(duration: 0.25)) { show(in: row) } }
        }
    }

    /// In the middle, for the chip that was open may get its value and push this one on.
    private func show(in row: ScrollViewProxy) {
        // Unwrapped: an optional is another identity, which no chip has.
        if let shown { row.scrollTo(shown, anchor: .center) }
    }

    /// Without the value of the one that shows: it stands above, and here would move the others while it changes.
    private func text(of choice: EditChoice) -> String {
        switch choice {
        case .section(let section): return String(localized: section.name)
        case .amount(let amount):
            let dial = desk.grip(of: amount).dial
            let name = String(localized: dial.name)
            return choice == shown || dial.isNeutral ? name : "\(name) \(dial.told)"
        }
    }
}

/// Turns a tool for the photo on and off.
struct ToolSwitch: View {
    let tools: PhotoTools
    let tool: PhotoTools.Tool
    let icon: ImageResource
    let name: LocalizedStringResource

    private var isOn: Bool { tools.tool == tool }

    var body: some View {
        IconAction(icon: icon, name: name, isOn: isOn) { tools.turn(tool, isOn: !isOn) }
    }
}
