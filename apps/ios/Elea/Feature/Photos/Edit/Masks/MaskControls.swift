import EleaEngine
import SwiftUI

/// The masks of a photo, and what the chosen one of them changes: below the photo one number with the others to choose
/// from, and beside it all.
struct MaskControls: View {
    let desk: EditDesk
    let masking: Masking
    let search: MaskSearch
    let place: ControlPlace

    /// Whether the masks are to show where the shapes of the chosen one do.
    @State private var showsMasks = false

    var body: some View {
        if let choice = search.choice { PersonControls(search: search, choice: choice, place: place) } else { masks }
    }

    @ViewBuilder private var masks: some View {
        switch place {
        case .below, .low:
            VStack(spacing: place == .low ? 0 : 4) {
                if masking.paints {
                    BrushControls(masking: masking, line: place == .low ? .single : .list)
                } else if masking.mask == nil {
                    about
                } else {
                    slider(masking.part, line: place == .low ? .single : .stack)
                    partChips
                }
                if place == .below, masking.shapes.count > 1 { shapeChips }
                HStack(spacing: 0) {
                    if place == .low { choice } else { maskChips }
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
                    if masking.shapes.count > 1 { shapeChips }
                    numbers { slider($0, line: .list) }
                }
                .padding(.vertical, 8)
            }
        case .narrow:
            ScrollView {
                VStack(spacing: 0) {
                    choice
                    actions.frame(maxWidth: .infinity, alignment: .trailing).padding(.trailing, 4)
                    numbers(listed)
                }
            }
            .contentMargins(.vertical, 4, for: .scrollContent)
        }
    }

    @ViewBuilder
    private func numbers(_ row: @escaping (MaskPart) -> some View) -> some View {
        if masking.paints {
            BrushControls(masking: masking, line: place == .narrow ? .stack : .list)
        } else if masking.mask == nil {
            about
        } else {
            ForEach(masking.parts, id: \.self, content: row)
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

    private func slider(_ part: MaskPart, line: SliderLine) -> some View {
        Group {
            switch part {
            case .range: range(line)
            case .tolerance: tolerance(line)
            case .feather, .amount:
                if let grip = masking.grip(of: part) {
                    AmountSlider(grip: grip, line: line, isChosen: part == masking.part) { masking.choose(part) }
                }
            }
        }
        .padding(.horizontal, Metrics.titleMargin)
        // Each mask has its own, with its own finger and place.
        .id(Slid(mask: masking.index, shape: masking.shape, part: part))
    }

    private func range(_ line: SliderLine) -> some View {
        let grip = masking.range
        let hasTools = desk.drawsShapes || desk.drawsTints
        return NamedSlider(name: .editMaskBrightness, line: line, isChosen: masking.part == .range, hasTool: hasTools) {
            RangeSlider(name: .editMaskBrightness, grip: grip) { masking.choose(.range) }
        } number: {
            ResettingNumber(name: .editMaskBrightness, told: grip.told, isNeutral: grip.range == nil, onReset: grip.onClear)
        } tool: {
            HStack(spacing: 0) {
                if desk.drawsShapes {
                    IconAction(
                        icon: .lucideContrast,
                        name: .editMaskRangeInvert,
                        isOn: grip.range?.isInverted == true,
                        action: masking.invertRange
                    )
                    .disabled(grip.range == nil)
                }
                if desk.drawsTints {
                    IconAction(icon: .lucidePipette, name: .editMaskTintPick, isOn: masking.picksTint) {
                        masking.pickTint(!masking.picksTint)
                    }
                }
            }
        }
    }

    @ViewBuilder
    private func tolerance(_ line: SliderLine) -> some View {
        if let tint = masking.mask?.tint, let grip = masking.grip(of: .tolerance) {
            VStack(spacing: 0) {
                NamedSlider(name: grip.dial.name, line: line, isChosen: masking.part == .tolerance, hasTool: true) {
                    DialSlider(grip: grip) { masking.choose(.tolerance) }
                } number: {
                    DialNumber(grip: grip)
                } tool: {
                    HStack(spacing: 0) {
                        Circle()
                            .fill(tint.colour)
                            .stroke(Palette.secondaryText.opacity(0.45))
                            .frame(width: 18, height: 18)
                            .accessibilityHidden(true)
                        IconAction(icon: .lucideX, name: .editMaskTintRemove, action: masking.clearTint)
                    }
                }
                if desk.drawsShapes { sides(of: tint).padding(.horizontal, -Metrics.titleMargin) }
            }
        }
    }

    private func sides(of tint: MaskTint) -> some View {
        ChipRow(values: [false, true], chosen: tint.isInverted) { isInverted in
            Chip(icon: nil, text: Text(isInverted ? .editMaskTintBut : .editMaskTintOnly), isSet: isInverted == tint.isInverted) {
                if isInverted != tint.isInverted { masking.invertTint() }
            }
        }
    }

    private struct Slid: Hashable {
        let mask: Int?
        let shape: Int
        let part: MaskPart
    }

    @ViewBuilder
    private func listed(_ part: MaskPart) -> some View {
        if part == masking.part {
            slider(part, line: .stack).background(Palette.card, in: .rect(cornerRadius: 16)).padding(.horizontal, 4)
        } else {
            let (name, told, isNeutral) = told(of: part)
            ListedChoice(name: name, told: told, isNeutral: isNeutral) { masking.choose(part) }
        }
    }

    private func told(of part: MaskPart) -> (name: LocalizedStringResource, value: String, isNeutral: Bool) {
        guard let dial = masking.grip(of: part)?.dial else {
            return (.editMaskBrightness, masking.range.told, masking.range.range == nil)
        }
        return (dial.name, dial.told, dial.isNeutral)
    }

    private var partChips: some View {
        ChipRow(values: masking.parts, chosen: masking.part) { part in
            let (name, told, isNeutral) = told(of: part)
            let text = Dial.chip(name, told, isPlain: isNeutral || part == masking.part)
            return Chip(icon: nil, text: Text(verbatim: text), isSet: part == masking.part) { masking.choose(part) }
        }
    }

    /// Where there is one row for both: the shapes of the chosen mask if it has several, beside an icon that leads back and
    /// does not roll away with them.
    @ViewBuilder private var choice: some View {
        if masking.shapes.count > 1, !showsMasks {
            HStack(spacing: 0) {
                IconAction(icon: .lucideArrowLeft, name: .editMasksBack) { showsMasks = true }.padding(.leading, 8)
                shapeChips
            }
            .onChange(of: masking.index) { showsMasks = false }
        } else {
            maskChips
                .onChange(of: masking.shapes.count) { showsMasks = false }
        }
    }

    private var maskChips: some View {
        let all = masking.all
        return ChipRow(values: Array(all.indices), chosen: masking.index) { index in
            Chip(icon: all[index].kind.icon, text: Text(verbatim: all[index].name), isSet: index == masking.index) {
                masking.choose(index)
                showsMasks = false
            }
        }
    }

    /// Each with what it does to those before it.
    private var shapeChips: some View {
        let shapes = masking.shapes
        return ChipRow(values: Array(shapes.indices), chosen: masking.shape) { index in
            let shape = shapes[index]
            return Chip(
                icon: shape.joining?.icon ?? shape.kind.icon,
                text: Text(verbatim: shape.name),
                isSet: index == masking.shape,
                told: Text(verbatim: shape.told)
            ) {
                masking.choose(shape: index)
            }
        }
    }

    private var actions: some View {
        HStack(spacing: 0) {
            if let mask = masking.mask {
                IconAction(icon: .lucideEye, name: .editMaskArea, isOn: masking.showsArea) { masking.showArea(!masking.showsArea) }
                IconAction(icon: .lucideBrush, name: .editMaskBrush, isOn: masking.paints) { masking.paint(!masking.paints) }
                IconMenu(icon: .lucideEllipsisVertical, name: .moreActions) { more(of: mask) }
            }
            IconMenu(icon: .lucidePlus, name: .editMaskAdd) { further }
        }
    }

    @ViewBuilder
    private func more(of mask: MaskState) -> some View {
        if mask.shapes.count > 1, let shape = masking.alone {
            Section {
                more(of: shape)
            } header: {
                Text(verbatim: shape.told)
            }
            Section {
                changes(of: mask)
            } header: {
                Text(.editMaskWhole)
            }
        } else {
            changes(of: mask)
        }
    }

    /// What becomes of the chosen one of several. The first one goes with its mask.
    @ViewBuilder
    private func more(of shape: ShapeState) -> some View {
        if let joining = shape.joining {
            Picker(selection: Binding(get: { joining }, set: masking.join)) {
                ForEach(MaskJoining.all, id: \.self) { joining in
                    Label(title: { Text(joining.name) }, icon: { Image(joining.icon) }).tag(joining)
                }
            } label: {
                Text(verbatim: shape.told)
            }
            .pickerStyle(.inline)
            .labelsHidden()
        }
        Toggle(isOn: Binding(get: { shape.isAround }, set: { _ in masking.invertShape() })) {
            Label(title: { Text(.editShapeInvert) }, icon: { Image(.lucideContrast) })
        }
        if shape.joining != nil {
            MenuAction(icon: .lucideTrash2, name: .editShapeDelete, role: .destructive, action: masking.removeShape)
        }
    }

    @ViewBuilder
    private func changes(of mask: MaskState) -> some View {
        Toggle(isOn: Binding(get: { mask.isInverted && !mask.kind.isAround }, set: { _ in masking.invert() })) {
            Label(title: { Text(.editMaskInvert) }, icon: { Image(.lucideContrast) })
        }
        MenuAction(icon: .lucideCopy, name: .editMaskDuplicate, action: masking.duplicate).disabled(!mask.canCopy)
        MenuAction(icon: .lucideTrash2, name: .editMaskDelete, role: .destructive, action: masking.remove)
    }

    /// A mask, or where the server draws that a shape of the chosen one.
    @ViewBuilder private var further: some View {
        let limit = desk.masks.limit
        let mask = desk.drawsShapes ? masking.mask : nil
        Section {
            kinds(joining: nil)
        } header: {
            if let limit { Text(limit.told) } else if mask != nil { Text(.editMaskNew) }
        }
        .disabled(limit != nil)
        if let mask {
            Section {
                ForEach(MaskJoining.all, id: \.self) { joining in
                    Menu {
                        kinds(joining: joining)
                    } label: {
                        Label(title: { Text(joining.name) }, icon: { Image(joining.icon) })
                    }
                }
            } header: {
                Text(mask.limit?.told ?? .editMaskThis)
            }
            .disabled(mask.limit != nil)
        }
    }

    @ViewBuilder
    private func kinds(joining: MaskJoining?) -> some View {
        MenuAction(icon: .lucideSquareAxisHorizontal, name: .editMaskGradient) { masking.add(.gradient, joining: joining) }
        MenuAction(icon: .lucideCircleDashed, name: .editMaskCircle) { masking.add(.circle, joining: joining) }
        MenuAction(icon: .lucideBrush, name: .editMaskBrush) { masking.beginPainting(joining: joining) }
        ForEach(Sought.all, id: \.self) { found($0, joining: joining) }
    }

    /// What the server finds, and all around that.
    @ViewBuilder
    private func found(_ sought: Sought, joining: MaskJoining?) -> some View {
        switch desk.offer(sought) {
        case .none: EmptyView()
        case .turnedOff: if joining == nil { Blocked(kind: sought.kinds.itself, reason: sought.off) }
        case .ready:
            if let limit = desk.limit(for: sought, in: joining == nil ? nil : masking.index) {
                Blocked(kind: sought.kinds.itself, reason: limit.told)
            } else {
                add(sought, isAround: false, joining: joining)
                // Taking away what is around something is keeping only that, and the other way round.
                if joining == nil || joining == .add { add(sought, isAround: true, joining: joining) }
            }
        }
    }

    private func add(_ sought: Sought, isAround: Bool, joining: MaskJoining?) -> some View {
        let kind = isAround ? sought.kinds.around : sought.kinds.itself
        return MenuAction(icon: kind.icon, name: kind.name) { search.add(sought, isAround: isAround, joining: joining) }
    }
}

private extension MaskTint {
    var colour: Color { Color(.sRGB, red: Double(red) / 255, green: Double(green) / 255, blue: Double(blue) / 255) }
}

/// A mask there cannot be, and why.
private struct Blocked: View {
    let kind: MaskKind
    let reason: LocalizedStringResource

    var body: some View {
        Button {
        } label: {
            Text(kind.name)
            Text(reason)
            Image(kind.icon)
        }
        .disabled(true)
    }
}

extension MaskLimit {
    var told: LocalizedStringResource {
        switch self {
        case .masks(let most): .editMasksMost(Int(most))
        case .parts(let most): .editShapesMost(Int(most))
        case .shapes(let most): .editShapesMostAll(Int(most))
        case .subjects: .editSubjectsMost
        case .otherSubject: .editSubjectOther
        }
    }
}

extension MaskJoining {
    static let all = [Self.add, .subtract, .within]

    var name: LocalizedStringResource {
        switch self {
        case .add: .editShapeAdd
        case .subtract: .editShapeSubtract
        case .within: .editShapeWithin
        }
    }

    var icon: ImageResource {
        switch self {
        case .add: .lucideSquaresUnite
        case .subtract: .lucideSquaresSubtract
        case .within: .lucideSquaresIntersect
        }
    }
}

extension ShapeState {
    /// What its chip says beside the icon for what it does.
    var name: String {
        let kind = String(localized: kind.name)
        let name = number.map { String(localized: .editMaskName(kind, Int($0))) } ?? kind
        return isAround ? String(localized: .editShapeAround(name)) : name
    }

    /// Also with what it does.
    var told: String { joining.map { String(localized: .editShapeName(String(localized: $0.name), name)) } ?? name }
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
        case .person: .editMaskPerson
        case .aroundPerson: .editMaskAroundPerson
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
