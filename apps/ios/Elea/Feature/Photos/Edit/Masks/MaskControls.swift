import EleaEngine
import SwiftUI

/// The masks of a photo, and what the chosen one of them changes: below the photo one number with the others to choose
/// from, and beside it all.
struct MaskControls: View {
    let desk: EditDesk
    let masking: Masking
    let place: ControlPlace

    var body: some View {
        switch place {
        case .below, .low:
            VStack(spacing: place == .low ? 0 : 4) {
                if masking.mask == nil {
                    about
                } else {
                    slider(masking.part, line: place == .low ? .single : .stack)
                    partChips
                }
                HStack(spacing: 0) {
                    maskChips
                    actions.padding(.trailing, 8)
                }
            }
            .padding(.vertical, place == .low ? 0 : 4)
        case .beside:
            ScrollView {
                VStack(spacing: 4) {
                    HStack(spacing: 0) {
                        maskChips
                        actions.padding(.trailing, 8)
                    }
                    if masking.mask == nil { about } else { ForEach(masking.parts, id: \.self) { slider($0, line: .list) } }
                }
                .padding(.vertical, 8)
            }
        case .narrow:
            ScrollView {
                VStack(spacing: 0) {
                    maskChips
                    actions.frame(maxWidth: .infinity, alignment: .trailing).padding(.trailing, 4)
                    if masking.mask == nil { about } else { ForEach(masking.parts, id: \.self, content: listed) }
                }
            }
            .contentMargins(.vertical, 4, for: .scrollContent)
        }
    }

    private var about: some View {
        Text(.editMasksAbout)
            .type(.bodyMedium)
            .foregroundStyle(Palette.secondaryText)
            .frame(maxWidth: .infinity, alignment: .leading)
            .padding(.horizontal, Metrics.titleMargin)
            .padding(.vertical, 8)
    }

    private func slider(_ part: MaskPart, line: AmountSlider.Line) -> some View {
        AmountSlider(grip: masking.grip(of: part), line: line, isChosen: part == masking.part) { masking.choose(part) }
            .padding(.horizontal, Metrics.titleMargin)
            // Each mask has its own, with its own finger and place.
            .id(Slid(mask: masking.index, part: part))
    }

    private struct Slid: Hashable {
        let mask: Int?
        let part: MaskPart
    }

    @ViewBuilder
    private func listed(_ part: MaskPart) -> some View {
        if part == masking.part {
            slider(part, line: .stack).background(Palette.card, in: .rect(cornerRadius: 16)).padding(.horizontal, 4)
        } else {
            let dial = masking.grip(of: part).dial
            ListedChoice(name: dial.name, value: dial) { masking.choose(part) }
        }
    }

    private var partChips: some View {
        ChipRow(values: masking.parts, chosen: masking.part) { part in
            let dial = masking.grip(of: part).dial
            Chip(icon: nil, text: Text(verbatim: dial.chip(isOpen: part == masking.part)), isSet: part == masking.part) {
                masking.choose(part)
            }
        }
    }

    private var maskChips: some View {
        ChipRow(values: Array(masking.all.indices), chosen: masking.index) { index in
            let mask = masking.all[index]
            Chip(icon: mask.kind.icon, text: Text(verbatim: mask.name), isSet: index == masking.index) { masking.choose(index) }
        }
    }

    private var actions: some View {
        HStack(spacing: 0) {
            if let mask = masking.mask {
                IconAction(icon: .lucideEye, name: .editMaskArea, isOn: masking.showsArea) { masking.showArea(!masking.showsArea) }
                IconMenu(icon: .lucideEllipsisVertical, name: .moreActions) {
                    Toggle(isOn: Binding(get: { mask.isInverted && !mask.kind.isAround }, set: { _ in masking.invert() })) {
                        Label(title: { Text(.editMaskInvert) }, icon: { Image(.lucideContrast) })
                    }
                    MenuAction(icon: .lucideCopy, name: .editMaskDuplicate, action: masking.duplicate).disabled(!mask.canCopy)
                    MenuAction(icon: .lucideTrash2, name: .editMaskDelete, role: .destructive, action: masking.remove)
                }
            }
            IconMenu(icon: .lucidePlus, name: .editMaskAdd) {
                let limit = desk.masks.limit
                Section {
                    MenuAction(icon: .lucideSquareAxisHorizontal, name: .editMaskGradient) { masking.add(.gradient) }
                    MenuAction(icon: .lucideCircleDashed, name: .editMaskCircle) { masking.add(.circle) }
                } header: {
                    if let limit { Text(limit.told) }
                }
                .disabled(limit != nil)
            }
        }
    }
}

private extension MaskLimit {
    var told: LocalizedStringResource {
        switch self {
        case .masks(let most): .editMasksMost(Int(most))
        case .shapes(let most): .editShapesMostAll(Int(most))
        }
    }
}

extension MaskState {
    var name: String {
        // The number is that of the person.
        if kind == .aroundPerson { return String(localized: .editMaskAroundPersonName(Int(number))) }
        return String(localized: .editMaskName(String(localized: kind.name), Int(number)))
    }
}

extension MaskKind {
    /// Whether its name says that it is all but something.
    var isAround: Bool {
        switch self {
        case .background, .aroundSky, .aroundPerson, .aroundEveryone: true
        case .gradient, .circle, .brush, .subject, .sky, .person, .everyone: false
        }
    }

    var name: LocalizedStringResource {
        switch self {
        case .gradient: .editMaskGradient
        case .circle: .editMaskCircle
        case .brush: .editMaskBrush
        case .subject: .editMaskSubject
        case .background: .editMaskBackground
        case .sky: .editMaskSky
        case .aroundSky: .editMaskAroundSky
        case .person, .aroundPerson: .editMaskPerson
        case .everyone: .editMaskEveryone
        case .aroundEveryone: .editMaskAroundEveryone
        }
    }

    var icon: ImageResource {
        switch self {
        case .gradient: .lucideSquareAxisHorizontal
        case .circle: .lucideCircleDashed
        case .brush: .lucideBrush
        case .subject: .lucideSquareUser
        case .background, .aroundEveryone: .lucideWallpaper
        case .sky: .lucideCloud
        case .aroundSky: .lucideMountain
        case .person: .lucideUser
        case .aroundPerson: .lucideUserX
        case .everyone: .lucideUsers
        }
    }
}
