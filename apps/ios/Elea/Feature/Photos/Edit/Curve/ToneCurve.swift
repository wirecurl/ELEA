import EleaEngine
import SwiftUI

/// Curves for all channels together and for each, bent by points that a finger drags.
struct ToneCurve: View {
    let desk: EditDesk
    @Bindable var table: CurveTable
    let place: ControlPlace

    private static let channels = [
        SectionChoice(value: Channel.all, name: .editCurveMaster),
        SectionChoice(value: Channel.red, name: .editCurveRed),
        SectionChoice(value: Channel.green, name: .editCurveGreen),
        SectionChoice(value: Channel.blue, name: .editCurveBlue),
    ]

    var body: some View {
        VStack(spacing: 4) {
            SectionBar(desk: desk, section: .curves, choices: Self.channels, chosen: $table.channel)
            CurveArea(table: table, isInList: place.isBeside)
                // All of it shows beside the photo on a phone.
                .frame(height: place == .narrow ? 160 : 180)
                .padding(.horizontal, Metrics.titleMargin)
            HStack(spacing: 0) {
                VStack(alignment: .leading, spacing: 2) {
                    Text(table.curve.points[table.current].told).type(.labelLarge).monospacedDigit()
                    Text(.editCurveHint).type(.bodySmall).foregroundStyle(Palette.secondaryText)
                        .fixedSize(horizontal: false, vertical: true)
                }
                .frame(maxWidth: .infinity, alignment: .leading)
                IconAction(icon: .lucidePlus, name: .editCurveAdd, action: table.split).disabled(!table.canSplit)
                IconAction(icon: .lucideMinus, name: .editCurveRemove) { table.remove(table.current) }.disabled(!table.canRemove)
            }
            .padding(.leading, Metrics.titleMargin)
            .padding(.trailing, 8)
        }
    }
}

private struct CurveArea: View {
    let table: CurveTable
    let isInList: Bool

    var body: some View {
        GeometryReader { area in
            let place = CurvePlace(size: area.size)
            let curve = table.curve
            ZStack(alignment: .topLeading) {
                Canvas { canvas, _ in
                    canvas.stroke(Self.grid(in: place), with: .color(Palette.secondaryText.opacity(0.3)), lineWidth: 0.5)
                    var line = Path()
                    line.addLines(curve.line.map(place.of))
                    canvas.stroke(line, with: .color(color), style: StrokeStyle(lineWidth: 2, lineCap: .round, lineJoin: .round))
                    for (index, point) in curve.points.enumerated() {
                        let radius: CGFloat = index == table.current ? 8 : 6
                        canvas.fill(Self.circle(at: place.of(point), radius: radius + 2), with: .color(Palette.card))
                        canvas.fill(Self.circle(at: place.of(point), radius: radius), with: .color(color))
                    }
                }
                ForEach(curve.points.indices, id: \.self) { spoken($0, at: place.of(curve.points[$0])) }
                TouchSurface { CurveRecognizer(table) }.accessibilityHidden(true)
            }
            .onChange(of: area.size, initial: true) { table.size = area.size }
        }
        .onChange(of: isInList, initial: true) { table.isInList = isInList }
        .background(Palette.card, in: .rect(cornerRadius: 12))
        .sensoryFeedback(Marks.Tick.mark.feedback, trigger: table.ticks)
    }

    private var color: Color {
        switch table.channel {
        case .all: Palette.text
        case .red: Palette.redChannel
        case .green: Palette.greenChannel
        case .blue: Palette.blueChannel
        }
    }

    /// Quarters, and where nothing is changed.
    private static func grid(in place: CurvePlace) -> Path {
        var path = Path()
        func line(_ from: (Double, Double), _ to: (Double, Double)) {
            path.move(to: place.of(CurvePoint(from: from.0 * CurvePlace.end, to: from.1 * CurvePlace.end)))
            path.addLine(to: place.of(CurvePoint(from: to.0 * CurvePlace.end, to: to.1 * CurvePlace.end)))
        }
        for quarter in stride(from: 0, through: 1, by: 0.25) {
            line((quarter, 0), (quarter, 1))
            line((0, quarter), (1, quarter))
        }
        line((0, 0), (1, 1))
        return path
    }

    private static func circle(at middle: CGPoint, radius: CGFloat) -> Path {
        Path(ellipseIn: CGRect(x: middle.x - radius, y: middle.y - radius, width: 2 * radius, height: 2 * radius))
    }

    /// VoiceOver finds each point where it is and moves it in steps.
    private func spoken(_ index: Int, at middle: CGPoint) -> some View {
        Color.clear
            .frame(width: 2 * CurveTable.reach, height: 2 * CurveTable.reach)
            .accessibilityElement()
            .accessibilityLabel(Text(.editCurvePoint(index + 1)))
            .accessibilityValue(Text(table.curve.points[index].told))
            .accessibilityAdjustableAction { direction in
                switch direction {
                case .increment: table.step(index, up: 1)
                case .decrement: table.step(index, up: -1)
                @unknown default: break
                }
            }
            .accessibilityActions {
                Button(.editCurveLeft) { table.step(index, across: -1) }
                Button(.editCurveRight) { table.step(index, across: 1) }
                if table.isBetween(index) { Button(.editCurveRemove) { table.remove(index) } }
            }
            .position(middle)
            .allowsHitTesting(false)
    }
}

extension CurvePoint {
    fileprivate var told: LocalizedStringResource { .editCurvePosition(Int(from.rounded()), Int(to.rounded())) }
}
