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
                ChipRow(values: amounts.map(EditChoice.amount) + part.sections.map(EditChoice.section), chosen: shown) { choice in
                    Chip(icon: nil, text: Text(verbatim: text(of: choice)), isSet: choice == shown) { chosen = choice }
                }
            }
            .padding(.vertical, place == .low ? 0 : 8)
        }
    }

    private func text(of choice: EditChoice) -> String {
        switch choice {
        case .section(let section): String(localized: section.name)
        case .amount(let amount): desk.grip(of: amount).dial.chip(isOpen: choice == shown)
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
                            ListedChoice(name: dial.name, told: dial.told, isNeutral: dial.isNeutral) { chosen = .amount(amount) }
                        }
                    }
                    ForEach(part.sections, id: \.self) { section in
                        ListedChoice(name: section.name) { chosen = .section(section) }
                    }
                }
            }
        }
        .contentMargins(.vertical, 4, for: .scrollContent)
        // A section begins at its top, however far down the list it was chosen.
        .id(section)
    }

    private var section: EditSection? { if case .section(let section) = shown { section } else { nil } }

    private var line: SliderLine {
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
struct ListedChoice: View {
    let name: LocalizedStringResource
    var told: String?
    var isNeutral = true
    let action: () -> Void

    var body: some View {
        Button(action: action) {
            // As in `NamedSlider`, a word is not to break.
            ViewThatFits(in: .horizontal) {
                HStack(spacing: 8) {
                    title
                    Spacer(minLength: 0)
                    value
                }
                VStack(alignment: .leading, spacing: 2) {
                    title
                    value.frame(maxWidth: .infinity, alignment: .trailing)
                }
                .padding(.vertical, 8)
            }
            .padding(.horizontal, Metrics.titleMargin)
            .frame(minHeight: 44)
            .contentShape(.rect)
        }
        .buttonStyle(.plain)
    }

    private var title: some View {
        Text(name).type(.labelLarge).foregroundStyle(Palette.text).multilineTextAlignment(.leading)
    }

    @ViewBuilder private var value: some View {
        if let told {
            Text(verbatim: told)
                .type(.labelLarge)
                .monospacedDigit()
                .foregroundStyle(isNeutral ? Palette.secondaryText : Palette.accent)
        } else {
            Lucide(.lucideChevronRight, size: 20).foregroundStyle(Palette.secondaryText)
        }
    }
}

/// A slider for an amount, with its name and value.
struct AmountSlider: View {
    let grip: DialGrip
    let line: SliderLine
    var isChosen = false
    /// What sets it in another way, or more of it.
    var tool: IconAction?
    var onChoose: () -> Void = {}

    var body: some View {
        NamedSlider(name: grip.dial.name, line: line, isChosen: isChosen, hasTool: tool != nil) {
            DialSlider(grip: grip, onTouch: onChoose)
        } number: {
            DialNumber(grip: grip)
        } tool: {
            tool
        }
    }
}

enum SliderLine {
    case stack, list
    /// With as little height as possible.
    case single
}

/// A slider below its name and number, or between them if there is room. In a list the one is marked that a swipe over the
/// photo turns.
struct NamedSlider<Slider: View, Number: View, Tool: View>: View {
    let name: LocalizedStringResource
    let line: SliderLine
    var isChosen = false
    var hasTool = false
    @ViewBuilder let slider: Slider
    @ViewBuilder let number: Number
    /// What sets it in another way, or more of it.
    @ViewBuilder let tool: Tool
    @Environment(\.isEnabled) private var isEnabled
    @ScaledMetric(relativeTo: .subheadline) private var nameWidth: CGFloat = 116
    @ScaledMetric(relativeTo: .subheadline) private var numberWidth: CGFloat = 46

    private static var least: CGFloat { 130 }

    var body: some View {
        if line == .single {
            ViewThatFits(in: .horizontal) {
                HStack(spacing: 12) {
                    title.lineLimit(1)
                    high.frame(minWidth: Self.least, idealWidth: Self.least)
                    tool.padding(.vertical, -1)
                    number
                }
                stack
            }
        } else if line == .list, !hasTool {
            ViewThatFits(in: .horizontal) {
                HStack(spacing: 8) {
                    title.lineLimit(1).frame(width: nameWidth, alignment: .leading)
                    high.frame(minWidth: Self.least, idealWidth: Self.least)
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
            // Large text would else break within a word.
            ViewThatFits(in: .horizontal) {
                HStack(spacing: 12) {
                    title.frame(maxWidth: .infinity, alignment: .leading)
                    values
                }
                VStack(alignment: .leading, spacing: 0) {
                    title.padding(.top, 8)
                    HStack(spacing: 12) { values }.frame(maxWidth: .infinity, alignment: .trailing)
                }
                VStack(alignment: .leading, spacing: 0) {
                    title.padding(.top, 8)
                    number
                    tool.frame(maxWidth: .infinity, alignment: .trailing)
                }
            }
            high
        }
    }

    @ViewBuilder private var values: some View {
        // As high as the number, so that the slider stays where it is.
        tool.padding(.vertical, -1)
        number
    }

    private var high: some View { slider.frame(minHeight: 44) }

    /// The slider says it to VoiceOver.
    private var title: some View {
        Text(name).type(.labelLarge).foregroundStyle(colour).accessibilityHidden(true)
    }

    private var colour: Color { !isEnabled ? Palette.secondaryText : line == .list && isChosen ? Palette.accent : Palette.text }
}

/// Chips to choose one of some values by, in a row to swipe through.
struct ChipRow<Value: Hashable>: View {
    let values: [Value]
    let chosen: Value?
    @ViewBuilder let chip: (Value) -> Chip
    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    @State private var room: CGFloat = 0
    @State private var widths: [Value: CGFloat] = [:]

    var body: some View {
        ScrollViewReader { row in
            ScrollView(.horizontal) {
                HStack(spacing: 8) {
                    ForEach(values, id: \.self) { value in
                        chip(value).onGeometryChange(for: CGFloat.self, of: \.size.width) { widths[value] = $0 }
                    }
                }
            }
            .contentMargins(.horizontal, Metrics.titleMargin, for: .scrollContent)
            .scrollIndicators(.hidden)
            // Else it gives way where the text is large.
            .fixedSize(horizontal: false, vertical: true)
            .onAppear { show(in: row) }
            .onChange(of: chosen) { withAnimation(reduceMotion ? nil : .smooth(duration: 0.25)) { show(in: row) } }
            // Others before it push it on.
            .onChange(of: values) { show(in: row) }
            // What comes up beside the row takes from its width.
            .onGeometryChange(for: CGFloat.self, of: \.size.width) { room = $0 }
            .onChange(of: isWide) { show(in: row) }
            .onChange(of: room) { show(in: row) }
        }
    }

    /// Whether the row is too narrow for all of the chosen chip.
    private var isWide: Bool {
        chosen.flatMap { widths[$0] }.map { $0 > room - 2 * Metrics.titleMargin } ?? false
    }

    /// In the middle, for the chip that was open may get its value and push this one on, or else from where it begins.
    private func show(in row: ScrollViewProxy) {
        // Unwrapped: an optional is another identity, which no chip has.
        if let chosen { row.scrollTo(chosen, anchor: isWide ? .leading : .center) }
    }
}
