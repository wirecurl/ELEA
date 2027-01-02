import EleaEngine
import SwiftUI

/// Straightens, turns and crops the photo, and tilts it on servers that draw that.
struct CropControls: View {
    let desk: EditDesk
    let table: CropTable
    /// Beside the photo, with all of it below each other.
    let isList: Bool
    @State private var showsTilts = false

    var body: some View {
        if isList {
            ScrollView { controls.padding(.vertical, 8) }
        } else {
            controls.padding(.vertical, 8)
        }
    }

    private var controls: some View {
        VStack(spacing: 4) {
            straighten
            if !isList, showsTilts { tilts }
            RatioChips(desk: desk)
            turns
            if isList { tilts }
        }
    }

    @ViewBuilder private var tilts: some View {
        if desk.drawsPerspective {
            ForEach([Amount.vertical, .horizontal], id: \.self) { AmountSlider(grip: desk.grip(of: $0), isList: true) }
                .padding(.horizontal, Metrics.titleMargin)
        }
    }

    private var straighten: some View {
        let grip = desk.grip(of: .straighten)
        return VStack(spacing: 0) {
            HStack(spacing: 0) {
                Color.clear.frame(height: 0)
                Button(action: grip.reset) {
                    Text(.editDegrees(grip.dial.told))
                        .type(.labelLarge)
                        .monospacedDigit()
                        .foregroundStyle(grip.dial.isNeutral ? Palette.secondaryText : Palette.accent)
                        .frame(minWidth: 72, minHeight: 44)
                        .contentShape(.rect)
                }
                .buttonStyle(.plain)
                .disabled(grip.dial.isNeutral)
                .accessibilityLabel(Text(.editLevel))
                HStack(spacing: 0) {
                    if desk.drawsPerspective, !isList {
                        IconAction(icon: .lucideRotate3D, name: .editPerspective, isOn: showsTilts) { showsTilts.toggle() }
                    }
                    Spacer(minLength: 0)
                }
                .frame(maxWidth: .infinity)
            }
            .fixedSize(horizontal: false, vertical: true)
            .dynamicTypeSize(...DynamicTypeSize.xxxLarge)
            Ruler(grip: grip)
        }
    }

    /// In one row where there is room, so that the photo stays put when a ratio has an orientation.
    private var turns: some View {
        ViewThatFits(in: .horizontal) {
            HStack(spacing: 12) {
                turnActions
                orientations
            }
            VStack(spacing: 0) {
                turnActions
                orientations
            }
        }
    }

    private var turnActions: some View {
        HStack(spacing: 0) {
            IconAction(icon: .lucideRotateCcwSquare, name: .actionTurnLeft) { table.turn(isClockwise: false) }
            IconAction(icon: .lucideRotateCwSquare, name: .actionTurnRight) { table.turn(isClockwise: true) }
            IconAction(icon: .lucideCaretsToAxisDashedVertical, name: .editMirror, action: table.mirror)
            IconAction(icon: .lucideWandSparkles, name: .editAutomatic, action: desk.level)
        }
        // As the system's own bars: they show what is held in large.
        .dynamicTypeSize(...DynamicTypeSize.xLarge)
    }

    @ViewBuilder private var orientations: some View {
        if desk.crop.hasOrientation {
            HStack(spacing: 8) {
                orientation(.editAcross, isUpright: false)
                orientation(.editUpright, isUpright: true)
            }
            .accessibilityElement(children: .contain)
            .accessibilityLabel(Text(.editOrientation))
        }
    }

    private func orientation(_ name: LocalizedStringResource, isUpright: Bool) -> some View {
        Chip(icon: nil, text: Text(name), isSet: desk.crop.isUpright == isUpright) { desk.cut { $0.setUpright(isUpright: isUpright) } }
    }
}

/// The ratios a crop can be kept to; off are those the photo is too small for.
private struct RatioChips: View {
    let desk: EditDesk

    private static let all: [Ratio] = [.free, .original, .square, .fourToThree, .threeToTwo, .sixteenToNine]

    var body: some View {
        ScrollView(.horizontal) {
            HStack(spacing: 8) {
                ForEach(Self.all, id: \.self) { ratio in
                    let isPossible = desk.takes(ratio)
                    Chip(icon: nil, text: Text(ratio.name), isSet: desk.crop.ratio == ratio) { desk.cut { $0.setRatio(ratio: ratio) } }
                        .disabled(!isPossible)
                        .opacity(isPossible ? 1 : 0.4)
                }
            }
        }
        .contentMargins(.horizontal, Metrics.titleMargin, for: .scrollContent)
        .scrollIndicators(.hidden)
        .accessibilityElement(children: .contain)
        .accessibilityLabel(Text(.editRatio))
    }
}

extension Ratio {
    fileprivate var name: LocalizedStringResource {
        switch self {
        case .free: .editRatioFree
        case .original: .editRatioOriginal
        case .square: .editRatioSquare
        case .fourToThree: .editRatio43
        case .threeToTwo: .editRatio32
        case .sixteenToNine: .editRatio169
        }
    }
}
