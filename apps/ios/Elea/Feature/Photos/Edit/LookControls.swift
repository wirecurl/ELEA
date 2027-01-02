import EleaEngine
import SwiftUI

/// Lays a look or preset on the photo, as strong as wanted. `onKeep` asks how to keep light and colour as a preset.
struct LookControls: View {
    let desk: EditDesk
    /// Tiles below each other, for a place beside the photo.
    let isGrid: Bool
    /// What an admin is to know where nothing can be made of a part of the photo.
    let lack: ImprovementLack?
    @Binding var opened: LookShelf.ID?
    let onKeep: () -> Void

    private var looks: Looks { desk.looks }

    var body: some View {
        let shelves = LookShelf.shelves(of: looks.offers)
        let shelf = shown(of: shelves)
        let offers = looks.offers.filter { $0.kind == .correction } + shelf.offers
        VStack(spacing: 4) {
            HStack(spacing: 0) {
                ShelfMenu(shelves: shelves, shelf: shelf) { opened = $0 }
                Spacer(minLength: 8)
                fitSwitch
                IconAction(icon: .lucideBookmarkPlus, name: .presetSaveTitle, action: onKeep).disabled(!desk.state.hasColour)
            }
            .padding(.leading, Metrics.titleMargin)
            .padding(.trailing, EditBar.margin)
            .dynamicTypeSize(...DynamicTypeSize.xLarge)
            if isGrid {
                strength
                ScrollView {
                    LazyVGrid(columns: [GridItem(.adaptive(minimum: LookTile.width), spacing: 0)], spacing: 4) { tiles(offers) }
                        .padding(.horizontal, EditBar.margin)
                    hints(shelves)
                }
            } else {
                TileStrip(name: .looks, place: shelf.id, chosen: looks.laid?.offer) { tiles(offers) }
                strength
                hints(shelves)
            }
        }
        .padding(.bottom, 8)
    }

    /// That of the photo's own preset, until somebody looks at another.
    private func shown(of shelves: [LookShelf]) -> LookShelf {
        let chosen = looks.chosen
        return shelves.first { $0.id == opened } ?? shelves.first { shelf in chosen.map(shelf.offers.contains) == true } ?? shelves[0]
    }

    @ViewBuilder
    private func tiles(_ offers: [LookOffer]) -> some View {
        LookTile(
            name: String(localized: .lookNone),
            picture: looks.plain,
            isChosen: looks.laid == nil && looks.awaited == nil
        ) {
            if looks.laid != nil || looks.awaited != nil { looks.lay(nil) }
        }
        ForEach(offers, id: \.id) { offer in
            let fit = looks[offer.id]
            let isAwaited = looks.awaited == offer.id
            let isChosen = isAwaited || (looks.awaited == nil && looks.laid?.offer == offer.id)
            LookTile(
                name: offer.title,
                picture: fit?.tile,
                isChosen: isChosen,
                isAwaited: isAwaited,
                isAway: fit != nil && fit?.look == nil
            ) {
                if !isChosen { looks.lay(offer) }
            }
            .id(offer.id)
            .onAppear { looks.want(offer.id) }
            .onDisappear { looks.unwant(offer.id) }
        }
    }

    /// Whether the look is fitted to the photo, as each is when it is chosen, or has its values as they are.
    private var fitSwitch: some View {
        let isFitted = looks.laid?.isExact != true
        // The correction is nothing but fitted, and what is gone cannot be fitted again.
        let isSwitch = looks.chosen.map { $0.kind != .correction } == true && looks.laid?.isMixable == true
        return IconAction(icon: .lucideWandSparkles, name: .lookFit, isOn: isFitted && isSwitch) { looks.setFitted(!isFitted) }
            .disabled(!isSwitch)
    }

    /// Without a look it is there as well, so that the photo stays put.
    private var strength: some View { StrengthRow(grip: desk.strength).disabled(looks.laid?.isMixable != true) }

    private func hints(_ shelves: [LookShelf]) -> some View {
        let gone = looks.chosen == nil && !looks.offers.isEmpty ? looks.laid?.name.map { String(localized: .lookGone($0)) } : nil
        let later = looks.later > 0 ? String(localized: .looksLater(looks.later)) : nil
        let imports = shelves.count == 1 && looks.later == 0 && !looks.offers.isEmpty ? String(localized: .looksImportHint) : nil
        let all =
            [gone].compactMap(\.self) + (looks.chosen?.remarks ?? [])
            + [later, imports, lack.map { String(localized: $0.told) }].compactMap(\.self)
        return VStack(alignment: .leading, spacing: 4) {
            ForEach(all, id: \.self) {
                Text(verbatim: $0).type(.bodySmall).foregroundStyle(Palette.secondaryText).fixedSize(horizontal: false, vertical: true)
            }
        }
        .frame(maxWidth: .infinity, alignment: .leading)
        .padding(.horizontal, Metrics.titleMargin)
    }
}

/// A slider for how strong something is.
struct StrengthRow: View {
    let grip: DialGrip

    var body: some View {
        HStack(spacing: 12) {
            Text(grip.dial.name).type(.labelLarge).foregroundStyle(Palette.text).accessibilityHidden(true)
            DialSlider(grip: grip)
            DialNumber(grip: grip)
        }
        .lineLimit(1)
        .padding(.horizontal, Metrics.titleMargin)
        .frame(minHeight: 44)
        // The words leave the slider room beside the photo too.
        .dynamicTypeSize(...DynamicTypeSize.xxxLarge)
    }
}

private extension ImprovementLack {
    var told: LocalizedStringResource {
        switch self {
        case .turnedOff: .editImproveOff
        case .noModel: .editImproveNotReady
        }
    }
}

/// Says which of the shelves is shown, and lets the user choose another.
private struct ShelfMenu: View {
    let shelves: [LookShelf]
    let shelf: LookShelf
    let onChoose: (LookShelf.ID) -> Void

    var body: some View {
        if shelves.count > 1 {
            Menu {
                Picker(
                    selection: Binding {
                        shelf.id
                    } set: {
                        onChoose($0)
                    }
                ) {
                    ForEach(shelves) { Text(verbatim: $0.name).tag($0.id) }
                } label: {
                    Text(.looksCollection)
                }
                .pickerStyle(.inline)
                .labelsHidden()
            } label: {
                HStack(spacing: 6) {
                    name
                    Lucide(.lucideChevronDown, size: 18).foregroundStyle(Palette.secondaryText)
                }
                .frame(minHeight: 44)
                .contentShape(.rect)
            }
            .buttonStyle(.plain)
            .accessibilityLabel(Text(.looksCollection))
            .accessibilityValue(Text(verbatim: shelf.name))
        } else {
            name.accessibilityAddTraits(.isHeader)
        }
    }

    private var name: some View {
        Text(verbatim: shelf.name).type(.labelLarge).foregroundStyle(Palette.text).lineLimit(1)
    }
}

/// The tiles of a place side by side, at first with the chosen one in sight.
struct TileStrip<Place: Hashable, ID: Hashable, Content: View>: View {
    let name: LocalizedStringResource
    let place: Place
    let chosen: ID?
    /// For a few tiles that leave room for long names.
    var isWide = false
    @ViewBuilder let content: Content
    @ScaledMetric(relativeTo: .footnote) private var scale: CGFloat = 1

    var body: some View {
        ScrollViewReader { strip in
            ScrollView(.horizontal) {
                let tiles = content.frame(width: min((isWide ? LookTile.wide : LookTile.width) * scale, LookTile.most))
                Group {
                    // One that is lazy is only as high as its first tiles, whose names may be shorter.
                    if isWide { HStack(alignment: .top, spacing: 0) { tiles } } else { LazyHStack(alignment: .top, spacing: 0) { tiles } }
                }
                .padding(.horizontal, EditBar.margin)
            }
            .scrollIndicators(.hidden)
            .fixedSize(horizontal: false, vertical: true)
            .onChange(of: place, initial: true) { if let chosen { strip.scrollTo(chosen, anchor: .center) } }
            .onChange(of: chosen) { if let chosen { withAnimation { strip.scrollTo(chosen) } } }
        }
        .accessibilityElement(children: .contain)
        .accessibilityLabel(Text(name))
    }
}

/// The photo in a look, with its `name` below.
struct LookTile: View {
    static let width: CGFloat = 80
    /// With room for a longer name below a picture of the same size.
    static let wide: CGFloat = 92
    /// As wide as it gets.
    static let most: CGFloat = 120

    let name: String
    let picture: UIImage?
    let isChosen: Bool
    /// It was chosen but is not fitted yet.
    var isAwaited = false
    /// It cannot be laid on now.
    var isAway = false
    /// Whether its name may be wider than the picture, and take two lines.
    var isWide = false
    let action: () -> Void

    var body: some View {
        Button(action: action) {
            VStack(spacing: 4) {
                let radius: CGFloat = isChosen ? 9 : 13
                Color.clear
                    .aspectRatio(1, contentMode: .fit)
                    .background(Palette.inactive)
                    .overlay { if let picture { Image(uiImage: picture).resizable().scaledToFill() } }
                    .clipShape(.rect(cornerRadius: radius, style: .continuous))
                    .overlay { if isAwaited { ProgressView().tint(Palette.mark) } }
                    .padding(isChosen ? 4 : 0)
                    .overlay {
                        if isChosen { RoundedRectangle(cornerRadius: 13, style: .continuous).strokeBorder(Palette.accent, lineWidth: 2) }
                    }
                    .padding(.horizontal, isWide ? (Self.wide - Self.width) / 2 : 0)
                Text(verbatim: name)
                    .type(.bodySmall)
                    .foregroundStyle(isChosen ? Palette.text : Palette.secondaryText)
                    .lineLimit(isWide ? 2 : 1)
                    .multilineTextAlignment(.center)
                    .fixedSize(horizontal: false, vertical: isWide)
                    .padding(.horizontal, isWide ? -3 : 0)
                    // A tile is no wider, and hardly anything of a name would be left.
                    .dynamicTypeSize(...DynamicTypeSize.xxxLarge)
            }
            .padding(4)
            .opacity(isAway ? 0.4 : 1)
            .contentShape(.rect)
            // Once its picture comes the name would lie over the button for who explores by touch.
            .accessibilityHidden(true)
        }
        .buttonStyle(PressedTileStyle())
        .accessibilityLabel(Text(verbatim: name))
        .accessibilityValue(isAwaited ? Text(.lookFitting(name)) : Text(verbatim: ""))
        .accessibilityAddTraits(isChosen ? .isSelected : [])
    }
}
