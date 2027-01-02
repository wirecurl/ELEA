import EleaEngine
import SwiftUI

/// How bright a photo is from where to where, 0 to 100.
struct RangeGrip {
    enum End {
        case low, high
    }

    static let whole = 0.0...100.0
    /// As those of a dial.
    static let marks = Marks(range: whole, every: 5, neutral: 0)

    /// Nil for all of it.
    let range: MaskRange?
    /// All until `onLetGo` is one step.
    let onChange: (_ low: Double, _ high: Double) -> Void
    let onLetGo: () -> Void
    let onClear: () -> Void

    var low: Double { range?.low ?? Self.whole.lowerBound }
    var high: Double { range?.high ?? Self.whole.upperBound }

    var told: String {
        let ends = (Int(low.rounded()), Int(high.rounded()))
        return String(localized: range?.isInverted == true ? .editMaskRangeBut(ends.0, ends.1) : .editMaskRange(ends.0, ends.1))
    }

    /// Takes one end to a place, no further than to the other one.
    func move(_ end: End, to place: Double) {
        let value = min(max(place.rounded(), Self.whole.lowerBound), Self.whole.upperBound)
        let (low, high) = end == .low ? (min(value, high), high) : (low, max(value, low))
        if (low, high) != (self.low, self.high) { onChange(low, high) }
    }

    /// Which end a finger on one of them takes: where both lie together the one that can go its way.
    func end(under end: End, going way: Double) -> End { low < high ? end : way < 0 ? .low : .high }
}

/// A slider with two ends, as the system has none. Two taps set it back.
struct RangeSlider: View {
    let name: LocalizedStringResource
    let grip: RangeGrip
    /// A finger is on it.
    var onTouch: () -> Void = {}

    private struct Hold {
        let end: RangeGrip.End
        let from: Double
    }

    @State private var hold: Hold?
    /// Also over when something else takes the finger away.
    @GestureState private var isHeld = false
    @State private var resets = 0

    /// As the knob of the system's slider.
    private static let knob = CGSize(width: 38, height: 24)

    var body: some View {
        GeometryReader { room in
            let way = max(room.size.width - Self.knob.width, 1)
            ZStack(alignment: .leading) {
                LinearGradient(colors: [Palette.dark, Palette.light], startPoint: .leading, endPoint: .trailing)
                    .frame(height: 6)
                    .clipShape(.capsule)
                    .overlay { Capsule().strokeBorder(Palette.secondaryText.opacity(0.45)) }
                knob(.low, at: grip.low, along: way)
                knob(.high, at: grip.high, along: way)
            }
            .frame(maxHeight: .infinity)
        }
        .frame(height: 44)
        .onChange(of: isHeld) {
            if isHeld || hold == nil { return }
            hold = nil
            grip.onLetGo()
        }
        .simultaneousGesture(TapGesture(count: 2).onEnded(reset))
        .sensoryFeedback(trigger: grip.low, felt)
        .sensoryFeedback(trigger: grip.high, felt)
        .sensoryFeedback(Marks.Tick.stop.feedback, trigger: resets)
        .accessibilityRepresentation {
            VStack {
                end(.low, .editMaskRangeLow, at: grip.low)
                end(.high, .editMaskRangeHigh, at: grip.high)
            }
            .accessibilityAction(named: Text(.editNeutral(String(localized: name))), reset)
        }
    }

    private func felt(_ old: Double, _ new: Double) -> SensoryFeedback? {
        hold == nil ? nil : RangeGrip.marks.tick(from: old, to: new)?.feedback
    }

    private func knob(_ end: RangeGrip.End, at value: Double, along way: CGFloat) -> some View {
        Capsule()
            .fill(.white)
            .shadow(color: .black.opacity(0.2), radius: 3, y: 1)
            .frame(width: Self.knob.width, height: Self.knob.height)
            .frame(maxHeight: .infinity)
            .contentShape(.rect)
            .offset(x: value / RangeGrip.whole.upperBound * way)
            .gesture(
                DragGesture(minimumDistance: 1, coordinateSpace: .global)
                    .onChanged { drag in
                        let went = drag.translation.width
                        let hold = hold ?? begin(end, going: went)
                        grip.move(hold.end, to: hold.from + went / way * RangeGrip.whole.upperBound)
                    }
                    .updating($isHeld) { _, isHeld, _ in isHeld = true }
            )
    }

    private func begin(_ end: RangeGrip.End, going way: CGFloat) -> Hold {
        onTouch()
        let end = grip.end(under: end, going: way)
        let begun = Hold(end: end, from: end == .low ? grip.low : grip.high)
        hold = begun
        return begun
    }

    /// For VoiceOver each end is a slider of its own.
    private func end(_ end: RangeGrip.End, _ name: LocalizedStringResource, at value: Double) -> some View {
        Slider(
            value: Binding {
                value
            } set: { place in
                grip.move(end, to: place)
                grip.onLetGo()
            },
            in: RangeGrip.whole
        ) {
            Text(name)
        }
        .accessibilityValue(Text(verbatim: value.formatted(.number.precision(.fractionLength(0)))))
    }

    private func reset() {
        if grip.range == nil { return }
        resets += 1
        grip.onClear()
    }
}
