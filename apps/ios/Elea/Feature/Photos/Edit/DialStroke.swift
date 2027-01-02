import CoreGraphics

/// Turns a dial by the way a finger goes to the side, and in finer steps the further it goes up or down meanwhile. All of
/// it is one step of the edit.
final class DialStroke: Stroke {
    /// The shortest and the longest way over the photo from one end of a dial to the other.
    private static let ways: ClosedRange<CGFloat> = 280...640
    /// How far a finger may stray up or down from where it began before it changes less than the whole.
    private static let stray: CGFloat = 48
    /// How much further away it changes half of that, two times as far a third and so on, and the least.
    private static let half: CGFloat = 64
    private static let finest: CGFloat = 0.125

    private let grip: DialGrip
    private let way: CGFloat
    private let onTick: (Marks.Tick) -> Void
    private var takeBack: () -> Void = {}
    private var start = CGPoint.zero
    private var last: CGFloat = 0
    /// Between the steps of the dial, which last was at `value`.
    private var place: Double
    private var value: Double

    init(_ grip: DialGrip, across width: CGFloat, onTick: @escaping (Marks.Tick) -> Void) {
        self.grip = grip
        self.onTick = onTick
        way = min(max(width, Self.ways.lowerBound), Self.ways.upperBound)
        value = grip.value()
        place = value
    }

    /// What part of its way a finger changes something by that is so far above or below where it began.
    static func fineness(at distance: CGFloat) -> CGFloat { max(1 / (1 + max(distance - stray, 0) / half), finest) }

    func begin(at point: CGPoint) {
        (start, last) = (point, point.x)
        takeBack = grip.remember()
    }

    func move(to point: CGPoint, isSure: Bool) {
        // Another finger can undo what it turns meanwhile.
        guard grip.value() == value else { return }
        let dial = grip.dial
        let part = (point.x - last) / way * Self.fineness(at: abs(point.y - start.y))
        last = point.x
        let range = dial.range
        place = min(max(place + part * (range.upperBound - range.lowerBound), range.lowerBound), range.upperBound)
        let next = dial.step(at: place)
        if next == value { return }
        grip.onChange(next)
        let now = grip.value()
        if isSure, let tick = dial.marks.tick(from: value, to: now) { onTick(tick) }
        value = now
    }

    func end() { grip.onLetGo() }

    func cancel() { takeBack() }
}
