import EleaEngine
import SwiftUI

/// Looks for the whole photo, or what makes more of a part of it.
struct LookPage: View {
    let desk: EditDesk
    let improvements: Improvements
    /// Tiles below each other, for a place beside the photo.
    let isGrid: Bool
    let onKeep: () -> Void
    /// Goes on with a mask of what the photo has.
    let onAdjust: (Int) -> Void

    @State private var shelf: LookShelf.ID?
    @State private var lookHeight: CGFloat = 0

    var body: some View {
        VStack(spacing: 4) {
            if !improvements.parts.isEmpty { PartChips(improvements: improvements) }
            if improvements.part == .photo {
                let lack = improvements.parts.isEmpty ? desk.improvementLack : nil
                LookControls(desk: desk, isGrid: isGrid, lack: lack, opened: $shelf, onKeep: onKeep)
                    .onGeometryChange(for: CGFloat.self, of: \.size.height) { lookHeight = $0 }
            } else {
                ImprovementControls(improvements: improvements, isGrid: isGrid, onAdjust: onAdjust)
                    // As high, so that the photo stays put.
                    .frame(minHeight: isGrid ? nil : lookHeight, alignment: .top)
                    .fixedSize(horizontal: false, vertical: !isGrid)
            }
        }
    }
}

/// Chooses what is to look better.
private struct PartChips: View {
    let improvements: Improvements

    var body: some View {
        ChipRow(values: improvements.parts, chosen: improvements.part) { part in
            let name = String(localized: improvements.name(of: part))
            let sought = part != improvements.part && improvements.state(of: part) == .searching ? improvements.sought(of: part) : nil
            return Chip(
                icon: improvements.icon(of: part),
                text: Text(verbatim: name),
                isSet: part == improvements.part,
                told: sought.map { Text(verbatim: "\(name), \(String(localized: $0.searching))") }
            ) {
                improvements.open(part)
            }
        }
        .dynamicTypeSize(...DynamicTypeSize.xxxLarge)
        .accessibilityElement(children: .contain)
        .accessibilityLabel(Text(.editImprove))
    }
}

private struct ImprovementControls: View {
    let improvements: Improvements
    let isGrid: Bool
    let onAdjust: (Int) -> Void

    var body: some View {
        VStack(spacing: 4) {
            // Who is hardly there leaves the choice of somebody else.
            if hasChoice || !improvements.tiles.isEmpty { heading }
            if improvements.tiles.isEmpty { nothing } else { controls }
        }
        .padding(.bottom, 8)
        .task(id: improvements.rounds) { await improvements.draw() }
        .onChange(of: improvements.told, initial: true) { _, told in
            if let told { AccessibilityNotification.Announcement(told).post() }
        }
    }

    private var hasChoice: Bool { !improvements.choices.isEmpty }

    @ViewBuilder private var controls: some View {
        let strength = StrengthRow(grip: improvements.strength).disabled(improvements.laid == nil)
        if isGrid {
            strength
            ScrollView {
                LazyVGrid(columns: [GridItem(.adaptive(minimum: LookTile.wide), spacing: 0)], spacing: 4) { tiles }
                    .padding(.horizontal, EditBar.margin)
                if hasChoice { hint.padding(.horizontal, Metrics.titleMargin) }
            }
        } else {
            let name = improvements.name(of: improvements.part)
            TileStrip(name: name, place: improvements.part, chosen: improvements.laid?.improvement, isWide: true) { tiles }
            strength
            if hasChoice, improvements.told != nil { hint.padding(.horizontal, Metrics.titleMargin) }
        }
    }

    private var heading: some View {
        HStack(spacing: 8) {
            if hasChoice {
                SomebodyRow(improvements: improvements)
            } else {
                HStack(spacing: 8) {
                    if improvements.state == .searching { ProgressView().accessibilityHidden(true) }
                    hint
                }
                .padding(.leading, Metrics.titleMargin)
            }
            IconAction(icon: .lucideSlidersHorizontal, name: .editImproveAdjust) {
                if let laid = improvements.laid { onAdjust(Int(laid.mask)) }
            }
            .disabled(improvements.laid == nil)
            .dynamicTypeSize(...DynamicTypeSize.xLarge)
        }
        .padding(.trailing, EditBar.margin)
    }

    private var hint: some View {
        Text(verbatim: improvements.told ?? "")
            .type(.bodySmall)
            .foregroundStyle(Palette.secondaryText)
            .fixedSize(horizontal: false, vertical: true)
            .frame(maxWidth: .infinity, alignment: .leading)
    }

    private var tiles: some View {
        ForEach(improvements.tiles) { tile in
            let isChosen = tile.improvement == improvements.laid?.improvement
            LookTile(
                name: String(localized: tile.improvement?.name ?? .lookNone),
                picture: improvements.picture(of: tile),
                isChosen: isChosen,
                isWide: true
            ) {
                improvements.choose(tile)
                if isChosen, let name = tile.improvement?.name { AccessibilityNotification.Announcement(Self.gone(name)).post() }
            }
            .disabled(tile.stage == nil)
            .id(tile.improvement)
        }
    }

    private static func gone(_ name: LocalizedStringResource) -> String {
        String(localized: .editImproveRemoved(String(localized: name)))
    }

    /// In place of all that, why there is none.
    private var nothing: some View {
        VStack(spacing: 8) {
            Text(verbatim: improvements.told ?? "")
                .type(.bodyMedium)
                .foregroundStyle(Palette.text)
                .multilineTextAlignment(.center)
                .fixedSize(horizontal: false, vertical: true)
            if case .failed(let problem) = improvements.state, problem.canPass {
                QuietButton(title: .retry, action: improvements.retry)
            }
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity)
        .padding(.horizontal, Metrics.titleMargin)
        // The photo needs room as well.
        .dynamicTypeSize(...(.accessibility3))
    }
}

/// Chooses whom the improvements are for: all persons or one of them, each as a cut-out of the photo.
private struct SomebodyRow: View {
    let improvements: Improvements

    var body: some View {
        let chosen = improvements.choices.first(where: \.state.isChosen)?.id
        ScrollViewReader { row in
            ScrollView(.horizontal) { HStack(spacing: 0) { ForEach(improvements.choices) { entry($0) } } }
                .contentMargins(.leading, Metrics.titleMargin - 4, for: .scrollContent)
                .scrollIndicators(.hidden)
                .onChange(of: chosen, initial: true) { if let chosen { withAnimation { row.scrollTo(chosen) } } }
        }
        .dynamicTypeSize(...DynamicTypeSize.xxxLarge)
        .accessibilityElement(children: .contain)
        .accessibilityLabel(Text(.editImproveWhom))
    }

    private func entry(_ somebody: Improvements.Somebody) -> some View {
        let state = somebody.state
        return Button {
            improvements.choose(somebody)
        } label: {
            Group {
                if let letter = somebody.letter {
                    CutOut(picture: improvements.cut(of: somebody), letter: letter, isSmall: true)
                } else {
                    everyone
                }
            }
            .overlay {
                if state.isChosen { RoundedRectangle(cornerRadius: 13, style: .continuous).strokeBorder(Palette.accent, lineWidth: 2) }
            }
            // As with the tiles, the button has the name.
            .accessibilityHidden(true)
        }
        .buttonStyle(PressedTileStyle())
        .disabled(!state.isFree)
        .opacity(state.isFree ? 1 : 0.4)
        .accessibilityLabel(Text(name(of: somebody)))
        .accessibilityAddTraits(state.isChosen ? .isSelected : [])
    }

    private func name(of somebody: Improvements.Somebody) -> LocalizedStringResource {
        guard let letter = somebody.letter, let side = somebody.state.side else { return .editImproveEveryone }
        return .editPersonsName(letter, String(localized: side.name))
    }

    private var everyone: some View {
        HStack(spacing: 6) {
            Lucide(.lucideUsers, size: 18)
            Text(.editImproveEveryone).type(.labelLarge).lineLimit(1)
        }
        .foregroundStyle(Palette.text)
        .padding(.horizontal, 10)
        .frame(minHeight: Improvements.cut.height)
        .background(Palette.inactive, in: .rect(cornerRadius: 10, style: .continuous))
        .padding(4)
        .contentShape(.rect)
    }
}

extension Improvements {
    /// What there is to say of the part.
    var told: String? {
        guard let sought = sought(of: part) else { return nil }
        switch state {
        case .unasked: return nil
        // Once one can choose somebody only their colours are looked at, which is over at once.
        case .searching: return choices.isEmpty ? String(localized: sought.searching) : nil
        case .none: return String(localized: sought.none)
        case .full: return String(localized: .editSubjectsMost)
        case .failed(let problem): return String(localized: sought.told(problem))
        case .found:
            let taken: LocalizedStringResource? = choices.allSatisfy(\.state.isFree) ? nil : .editPersonsFull
            let all = [limit?.told, taken].compactMap(\.self) + unsuited.map(\.told)
            return all.isEmpty ? nil : all.map { String(localized: $0) }.joined(separator: " ")
        }
    }
}

private extension Improvements {
    func name(of part: Part) -> LocalizedStringResource {
        switch sought(of: part) {
        case nil: .editImprovePhoto
        case .sky: .editImproveSky
        case .person: .editImprovePersons
        case .subject: .editImproveSubject
        }
    }

    func icon(of part: Part) -> ImageResource {
        switch sought(of: part) {
        // Xcode leaves “image” out of the names it makes.
        case nil: ImageResource(name: "lucide-image", bundle: .main)
        case .sky: .lucideCloud
        case .person: .lucideUsers
        case .subject: .lucideSquareUser
        }
    }
}

private extension Improvement {
    var name: LocalizedStringResource {
        switch self {
        case .bluer: .editImproveBluer
        case .dramatic: .editImproveDramatic
        case .evening: .editImproveEvening
        case .brighter: .editImproveBrighter
        case .standOut: .editImproveStandOut
        case .greyAround: .editImproveGreyAround
        }
    }
}

private extension Unsuited {
    var told: LocalizedStringResource {
        switch self {
        case .white: .editImproveWhite
        case .dark: .editImproveDark
        case .glowing: .editImproveGlowing
        case .noBlue: .editImproveNoBlue
        case .noClouds: .editImproveNoClouds
        case .onlyBlue: .editImproveOnlyBlue
        case .greenish: .editImproveGreenish
        case .alone: .editImproveAlone
        case .colourless: .editImproveColourless
        }
    }
}
