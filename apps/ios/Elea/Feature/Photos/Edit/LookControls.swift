import EleaEngine
import SwiftUI

/// Lays a look or preset on the photo, as strong as wanted. `onKeep` asks how to keep light and colour as a preset.
struct LookControls: View {
    let desk: EditDesk
    /// Tiles below each other, for a place beside the photo.
    let isGrid: Bool
    let onKeep: () -> Void
    @State private var opened: LookShelf.ID?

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
                    LazyVGrid(columns: [GridItem(.adaptive(minimum: 80), spacing: 0)], spacing: 4) { tiles(offers) }
                        .padding(.horizontal, EditBar.margin)
                    hints(shelves)
                }
            } else {
                LookStrip(shelf: shelf.id, chosen: looks.laid?.offer) { tiles(offers) }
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
    private var strength: some View {
        let value = looks.laid?.strength ?? 0
        return HStack(spacing: 12) {
            Text(.lookStrength).type(.labelLarge).foregroundStyle(Palette.text).accessibilityHidden(true)
            Slider(
                value: Binding {
                    value
                } set: {
                    looks.setStrength($0.rounded())
                },
                in: 0...100
            ) {
                Text(.lookStrength)
            } onEditingChanged: {
                if !$0 { looks.letGo() }
            }
            .tint(Palette.accent)
            .accessibilityValue(Text(verbatim: value.formatted(.number.precision(.fractionLength(0)))))
            .sensoryFeedback(trigger: value) { $1 == 100 && $0 != 0 ? .selection : nil }
            Text(value, format: .number.precision(.fractionLength(0)))
                .type(.labelLarge)
                .monospacedDigit()
                .foregroundStyle(Palette.secondaryText)
                .frame(minWidth: 30, alignment: .trailing)
                .accessibilityHidden(true)
        }
        .disabled(looks.laid?.isMixable != true)
        .lineLimit(1)
        .padding(.horizontal, Metrics.titleMargin)
        .frame(minHeight: 44)
        // The words leave the slider room beside the photo too.
        .dynamicTypeSize(...DynamicTypeSize.xxxLarge)
    }

    private func hints(_ shelves: [LookShelf]) -> some View {
        let gone = looks.chosen == nil && !looks.offers.isEmpty ? looks.laid?.name.map { String(localized: .lookGone($0)) } : nil
        let later = looks.later > 0 ? String(localized: .looksLater(looks.later)) : nil
        let imports = shelves.count == 1 && looks.later == 0 && !looks.offers.isEmpty ? String(localized: .looksImportHint) : nil
        let all = [gone].compactMap(\.self) + (looks.chosen?.remarks ?? []) + [later, imports].compactMap(\.self)
        return VStack(alignment: .leading, spacing: 4) {
            ForEach(all, id: \.self) {
                Text(verbatim: $0).type(.bodySmall).foregroundStyle(Palette.secondaryText).fixedSize(horizontal: false, vertical: true)
            }
        }
        .frame(maxWidth: .infinity, alignment: .leading)
        .padding(.horizontal, Metrics.titleMargin)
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

/// The tiles side by side, at first with the chosen one in sight.
private struct LookStrip<Content: View>: View {
    let shelf: LookShelf.ID
    let chosen: String?
    @ViewBuilder let content: Content
    @ScaledMetric(relativeTo: .footnote) private var width: CGFloat = 80

    var body: some View {
        ScrollViewReader { strip in
            ScrollView(.horizontal) {
                LazyHStack(alignment: .top, spacing: 0) {
                    Group { content }.frame(width: min(width, LookTile.most))
                }
                .padding(.horizontal, EditBar.margin)
            }
            .scrollIndicators(.hidden)
            .fixedSize(horizontal: false, vertical: true)
            .onChange(of: shelf, initial: true) { if let chosen { strip.scrollTo(chosen, anchor: .center) } }
            .onChange(of: chosen) { if let chosen { withAnimation { strip.scrollTo(chosen) } } }
        }
        .accessibilityElement(children: .contain)
        .accessibilityLabel(Text(.looks))
    }
}

/// The photo in a look, with its `name` below.
struct LookTile: View {
    /// As wide as it gets.
    static let most: CGFloat = 120

    let name: String
    let picture: UIImage?
    let isChosen: Bool
    /// It was chosen but is not fitted yet.
    var isAwaited = false
    /// It cannot be laid on now.
    var isAway = false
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
                Text(verbatim: name)
                    .type(.bodySmall)
                    .foregroundStyle(isChosen ? Palette.text : Palette.secondaryText)
                    .lineLimit(1)
                    // A tile is no wider, and hardly anything of a name would be left.
                    .dynamicTypeSize(...DynamicTypeSize.xxxLarge)
            }
            .padding(4)
            .opacity(isAway ? 0.4 : 1)
            .contentShape(.rect)
        }
        .buttonStyle(PressedTileStyle())
        .accessibilityLabel(Text(verbatim: name))
        .accessibilityValue(isAwaited ? Text(.lookFitting(name)) : Text(verbatim: ""))
        .accessibilityAddTraits(isChosen ? .isSelected : [])
    }
}
