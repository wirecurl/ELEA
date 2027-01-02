import SwiftUI

/// A ruler of degrees that is drawn past its middle, with a line for each and a stronger one for every fifth.
struct Ruler: View {
    let grip: DialGrip
    /// What the dial was at when the finger began to turn it.
    @State private var start: Double?
    @GestureState private var isHeld = false
    @Environment(\.isEnabled) private var isEnabled

    private static let gap: CGFloat = 9
    /// So close to level it is level, which a finger alone would hardly meet.
    private static let level = 0.4

    private var dial: Dial { grip.dial }

    var body: some View {
        Canvas { context, size in draw(context, size) }
            .frame(height: 48)
            .contentShape(.rect)
            .gesture(
                DragGesture(minimumDistance: 8)
                    .updating($isHeld) { _, isHeld, _ in isHeld = true }
                    .onChanged { drag in
                        let from = start ?? grip.value()
                        start = from
                        let value = Self.value(from: from, by: drag.translation.width, along: dial)
                        if value != grip.value() { grip.onChange(value) }
                    }
            )
            // Also when the system takes the finger away.
            .onChange(of: isHeld) {
                if isHeld { return }
                start = nil
                grip.onLetGo()
            }
            .sensoryFeedback(trigger: dial.value) { isHeld ? dial.marks.tick(from: $0, to: $1)?.feedback : nil }
            .accessibilityElement()
            .accessibilityLabel(Text(dial.name))
            .accessibilityValue(Text(.editDegrees(dial.told)))
            .accessibilityAdjustableAction { way in
                switch way {
                case .increment: step(by: 1)
                case .decrement: step(by: -1)
                @unknown default: break
                }
            }
    }

    /// The ruler goes with the finger, so to the left there is more.
    static func value(from start: Double, by distance: CGFloat, along dial: Dial) -> Double {
        let place = start - distance / gap
        return abs(place) < level ? 0 : min(max(dial.step(at: place), dial.range.lowerBound), dial.range.upperBound)
    }

    private func step(by degrees: Double) {
        grip.onChange(dial.step(at: dial.value + degrees))
        grip.onLetGo()
    }

    private func draw(_ context: GraphicsContext, _ size: CGSize) {
        let middle = size.width / 2
        for degree in Int(dial.range.lowerBound)...Int(dial.range.upperBound) {
            let x = middle + (Double(degree) - dial.value) * Self.gap
            let away = abs(x - middle) / middle
            if away > 1 { continue }
            let isFifth = degree.isMultiple(of: 5)
            let line = Path.upright(at: x, height: isFifth ? 20 : 12, in: size)
            let colour = Palette.secondaryText.opacity(1 - away * away)
            context.stroke(line, with: .color(colour), style: StrokeStyle(lineWidth: isFifth ? 2 : 1, lineCap: .round))
        }
        let pointer = Path.upright(at: middle, height: size.height - 12, in: size)
        let colour = isEnabled ? Palette.accent : Palette.secondaryText
        context.stroke(pointer, with: .color(colour), style: StrokeStyle(lineWidth: 3, lineCap: .round))
    }
}

private extension Path {
    static func upright(at x: CGFloat, height: CGFloat, in size: CGSize) -> Path {
        Path { path in path.addLines([CGPoint(x: x, y: (size.height - height) / 2), CGPoint(x: x, y: (size.height + height) / 2)]) }
    }
}
