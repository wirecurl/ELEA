import EleaEngine
import SwiftUI

/// What the sections of an editor are about, kept while other controls show.
@Observable
final class SectionTables {
    let curve: CurveTable
    let tools: PhotoTools
    var tone = Tone.shadows
    /// The numbers whose shape shows.
    var shaped: Set<Amount> = []

    init(_ desk: EditDesk) { (curve, tools) = (CurveTable(desk), PhotoTools(desk)) }
}

/// The numbers and sections of a part: below the photo one of them with the others to choose from, and beside it all.
struct AmountControls: View {
    let desk: EditDesk
    let part: EditPart
    let tables: SectionTables
    let place: ControlPlace
    @Binding var chosen: EditChoice?

    private var shown: EditChoice? { chosen ?? part.first }
    private var amounts: [Amount] { desk.amounts(of: part) }

    var body: some View {
        switch place {
        case .narrow: narrow
        case .beside:
            ScrollView {
                VStack(spacing: 4) {
                    ForEach(amounts, id: \.self, content: slider)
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
        case .below, .low:
            VStack(spacing: 4) {
                switch shown {
                case .amount(let amount): slider(amount)
                case .section(let section): controls(of: section)
                case nil: EmptyView()
                }
                AmountChips(
                    desk: desk,
                    choices: amounts.map(EditChoice.amount) + part.sections.map(EditChoice.section),
                    shown: shown
                ) { chosen = $0 }
            }
            .padding(.vertical, place == .low ? 0 : 8)
        }
    }

    /// What there is to set with its values, of which only the chosen one has its slider, or the section that is open.
    private var narrow: some View {
        ScrollView {
            if case .section(let section) = shown {
                HStack(spacing: 0) {
                    IconAction(icon: .lucideChevronLeft, name: .editListBack) { chosen = part.first }
                    Text(section.name).type(.labelLarge).accessibilityAddTraits(.isHeader)
                    Spacer(minLength: 0)
                }
                controls(of: section)
            } else {
                VStack(spacing: 0) {
                    ForEach(amounts, id: \.self) { amount in
                        if .amount(amount) == shown {
                            slider(amount).background(Palette.card, in: .rect(cornerRadius: 16)).padding(.horizontal, 4)
                        } else {
                            let dial = desk.grip(of: amount).dial
                            ListedChoice(name: dial.name, value: dial) { chosen = .amount(amount) }
                        }
                    }
                    ForEach(part.sections, id: \.self) { section in
                        ListedChoice(name: section.name, value: nil) { chosen = .section(section) }
                    }
                }
            }
        }
        .contentMargins(.vertical, 4, for: .scrollContent)
        // A section begins at its top, however far down the list it was chosen.
        .id(section)
    }

    private var section: EditSection? { if case .section(let section) = shown { section } else { nil } }

    private var line: AmountSlider.Line {
        switch place {
        case .below, .narrow: .stack
        case .low: .single
        case .beside: .list
        }
    }

    private func slider(_ amount: Amount) -> some View {
        VStack(spacing: 4) {
            let grip = desk.grip(of: amount)
            AmountSlider(grip: grip, line: line, isChosen: .amount(amount) == shown, tool: tool(for: amount)) {
                chosen = .amount(amount)
            }
            if tables.shaped.contains(amount) {
                ForEach(amount.shape, id: \.self) {
                    AmountSlider(grip: desk.grip(of: $0), line: .list) { chosen = .amount(amount) }
                }
                // Without any of it there is no shape to see.
                .disabled(grip.dial.isNeutral)
            }
        }
        .padding(.horizontal, Metrics.titleMargin)
        // Each has its own finger and place.
        .id(amount)
    }

    private func tool(for amount: Amount) -> IconAction? {
        switch amount {
        case .temperature: tables.tools.action(.white, icon: .lucidePipette, name: .editWhitePick)
        case .sharpness: shapeAction(of: amount, name: .editSharpnessShape)
        case .vignette: shapeAction(of: amount, name: .editVignetteShape)
        case .grain: shapeAction(of: amount, name: .editGrainShape)
        default: nil
        }
    }

    private func shapeAction(of amount: Amount, name: LocalizedStringResource) -> IconAction {
        IconAction(icon: .lucideSlidersHorizontal, name: name, isOn: tables.shaped.contains(amount)) {
            tables.shaped.formSymmetricDifference([amount])
        }
    }

    @ViewBuilder
    private func controls(of section: EditSection) -> some View {
        @Bindable var tables = tables
        switch section {
        case .curves: ToneCurve(desk: desk, table: tables.curve, place: place)
        case .ranges: RangeControls(desk: desk, tools: tables.tools)
        case .grading: GradingControls(desk: desk, tone: $tables.tone)
        }
    }
}

/// What is not chosen in a list, with its value, or without one what leads on.
private struct ListedChoice: View {
    let name: LocalizedStringResource
    let value: Dial?
    let action: () -> Void

    var body: some View {
        Button(action: action) {
            HStack(spacing: 8) {
                Text(name).type(.labelLarge).foregroundStyle(Palette.text).multilineTextAlignment(.leading)
                Spacer(minLength: 0)
                if let value {
                    Text(verbatim: value.told)
                        .type(.labelLarge)
                        .monospacedDigit()
                        .foregroundStyle(value.isNeutral ? Palette.secondaryText : Palette.accent)
                } else {
                    Lucide(.lucideChevronRight, size: 20).foregroundStyle(Palette.secondaryText)
                }
            }
            .padding(.horizontal, Metrics.titleMargin)
            .frame(minHeight: 44)
            .contentShape(.rect)
        }
        .buttonStyle(.plain)
    }
}

/// A slider below its name and number, or between them if there is room. In a list the one is marked that a swipe over the
/// photo turns.
struct AmountSlider: View {
    enum Line {
        case stack, list
        /// With as little height as possible.
        case single
    }

    let grip: DialGrip
    let line: Line
    var isChosen = false
    /// What sets it in another way, or more of it.
    var tool: IconAction?
    var onChoose: () -> Void = {}
    @Environment(\.isEnabled) private var isEnabled
    @ScaledMetric(relativeTo: .subheadline) private var nameWidth: CGFloat = 116
    @ScaledMetric(relativeTo: .subheadline) private var numberWidth: CGFloat = 46

    private static let least: CGFloat = 130

    var body: some View {
        if line == .single {
            ViewThatFits(in: .horizontal) {
                HStack(spacing: 12) {
                    name.lineLimit(1)
                    slider.frame(minWidth: Self.least, idealWidth: Self.least)
                    tool.padding(.vertical, -1)
                    number
                }
                stack
            }
        } else if line == .list, tool == nil {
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
                name.frame(maxWidth: .infinity, alignment: .leading)
                // As high as the number, so that the slider stays where it is.
                tool.padding(.vertical, -1)
                number
            }
            slider
        }
    }

    /// The slider says it to VoiceOver.
    private var name: some View {
        Text(grip.dial.name).type(.labelLarge).foregroundStyle(colour).accessibilityHidden(true)
    }

    private var colour: Color { !isEnabled ? Palette.secondaryText : line == .list && isChosen ? Palette.accent : Palette.text }

    private var slider: some View {
        DialSlider(grip: grip, onTouch: onChoose).frame(minHeight: 44)
    }

    private var number: some View { DialNumber(grip: grip) }
}

/// What there is to set, in a row to swipe through, and what is set already.
private struct AmountChips: View {
    let desk: EditDesk
    let choices: [EditChoice]
    let shown: EditChoice?
    let onChoose: (EditChoice) -> Void
    @Environment(\.accessibilityReduceMotion) private var reduceMotion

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
