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
            let name = String(localized: part.name)
            let isSearching = part != improvements.part && improvements.state(of: part) == .searching
            return Chip(
                icon: part.icon,
                text: Text(verbatim: name),
                isSet: part == improvements.part,
                told: isSearching ? Text(verbatim: "\(name), \(String(localized: part.sought.searching))") : nil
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
        Group { if improvements.tiles.isEmpty { nothing } else { controls } }
            .padding(.bottom, 8)
            .task(id: improvements.rounds) { await improvements.draw() }
            .onChange(of: improvements.told, initial: true) { _, told in
                if let told { AccessibilityNotification.Announcement(told).post() }
            }
    }

    private var controls: some View {
        let strength = StrengthRow(grip: improvements.strength).disabled(improvements.laid == nil)
        return VStack(spacing: 4) {
            heading
            if isGrid {
                strength
                ScrollView {
                    LazyVGrid(columns: [GridItem(.adaptive(minimum: 80), spacing: 0)], spacing: 4) { tiles }
                        .padding(.horizontal, EditBar.margin)
                }
            } else {
                TileStrip(name: improvements.part.name, place: improvements.part, chosen: improvements.laid?.improvement) { tiles }
                strength
            }
        }
    }

    private var heading: some View {
        HStack(spacing: 8) {
            if improvements.state == .searching { ProgressView().accessibilityHidden(true) }
            Text(verbatim: improvements.told ?? "")
                .type(.bodySmall)
                .foregroundStyle(Palette.secondaryText)
                .fixedSize(horizontal: false, vertical: true)
                .frame(maxWidth: .infinity, alignment: .leading)
            IconAction(icon: .lucideSlidersHorizontal, name: .editImproveAdjust) {
                if let laid = improvements.laid { onAdjust(Int(laid.mask)) }
            }
            .disabled(improvements.laid == nil)
            .dynamicTypeSize(...DynamicTypeSize.xLarge)
        }
        .padding(.leading, Metrics.titleMargin)
        .padding(.trailing, EditBar.margin)
    }

    private var tiles: some View {
        ForEach(improvements.tiles) { tile in
            let isChosen = tile.improvement == improvements.laid?.improvement
            LookTile(
                name: String(localized: tile.improvement?.name ?? .lookNone),
                picture: improvements.picture(of: tile),
                isChosen: isChosen,
                lines: 2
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

extension Improvements {
    /// What there is to say of the part.
    var told: String? {
        let sought = part.sought
        switch state {
        case .searching: return String(localized: sought.searching)
        case .none: return String(localized: sought.none)
        case .full: return String(localized: .editSubjectsMost)
        case .failed(let problem): return String(localized: sought.told(problem))
        case .found:
            let all = [limit?.told].compactMap(\.self) + unsuited.map(\.told)
            return all.isEmpty ? nil : all.map { String(localized: $0) }.joined(separator: " ")
        }
    }
}

private extension Improvements.Part {
    var name: LocalizedStringResource {
        switch self {
        case .photo: .editImprovePhoto
        case .sky: .editImproveSky
        }
    }

    var icon: ImageResource {
        switch self {
        // Xcode leaves “image” out of the names it makes.
        case .photo: ImageResource(name: "lucide-image", bundle: .main)
        case .sky: .lucideCloud
        }
    }

    /// What is looked for to improve it.
    var sought: Sought { .sky }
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
