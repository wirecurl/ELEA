import CoreGraphics
import EleaEngine
import Foundation
import Observation

/// A tone curve under a finger. It drags the points; a tap sets one anywhere, and a second one takes it away.
@Observable
final class CurveTable {
    /// How close to a point a finger takes hold of it.
    static let reach: CGFloat = 24
    /// How far a finger goes before it drags.
    private static let slop: CGFloat = 8
    /// How soon after a tap another one belongs to it, in seconds.
    private static let twice: TimeInterval = 0.3
    /// How far VoiceOver moves a point at once.
    private static let stride = 5.0

    private struct Hold {
        let index: Int
        let start: CGPoint
        /// From the finger to the point, so that it does not jump below it.
        let away: CGSize
        /// Takes the point away again that began with this.
        let takesBack: (() -> Void)?
        var drags = false
        var stop = CurveStop()
        /// Where the finger left the points.
        var points: [CurvePoint]
    }

    private struct Tap {
        let index: Int
        let time: TimeInterval
        let takesBack: (() -> Void)?
    }

    var channel = Channel.all {
        didSet { if channel != oldValue { (chosen, tap) = (0, nil) } }
    }
    private var chosen = 0
    /// Counts what a finger feels: a point more or less, or one that goes no further.
    private(set) var ticks = 0

    @ObservationIgnored var size = CGSize.zero
    /// Whether it lies in a list, which a finger scrolls anywhere but on the points.
    @ObservationIgnored var isInList = false
    @ObservationIgnored private let desk: EditDesk
    @ObservationIgnored private var hold: Hold?
    @ObservationIgnored private var tap: Tap?

    init(_ desk: EditDesk) { self.desk = desk }

    var curve: Curve { desk.curves[channel] }

    /// The index of the point that the buttons are about. An undo can take the chosen one away.
    var current: Int { min(chosen, curve.points.count - 1) }

    var canRemove: Bool { isBetween(current) }

    /// Whether a point is none of the two ends, which stay.
    func isBetween(_ index: Int) -> Bool { index > 0 && index < curve.points.count - 1 }

    /// Whether a finger at a place takes hold of something right away.
    func holds(at place: CGPoint) -> Bool {
        area.nearest(of: isInList ? curve.points : curve.line, to: place, within: Self.reach) != nil
    }

    func press(at place: CGPoint, time: TimeInterval) {
        let near = area.nearest(of: curve.points, to: place, within: Self.reach)
        let last = tap
        tap = nil
        if let near, let last, last.index == near, time - last.time < Self.twice { return leaveOut(last) }
        let takeBack = desk.remember()
        guard let index = near ?? add({ [channel, area] in $0.addCurvePoint(channel: channel, at: area.point(at: place)) })
        else { return }
        if near == nil { ticks += 1 }
        chosen = index
        let there = area.of(curve.points[index])
        hold = Hold(
            index: index,
            start: place,
            away: CGSize(width: there.x - place.x, height: there.y - place.y),
            takesBack: near == nil ? takeBack : nil,
            points: curve.points
        )
    }

    func move(to place: CGPoint) {
        // Another finger can undo what it bends meanwhile.
        guard var hold, hold.points == curve.points else { return }
        if !hold.drags, hypot(place.x - hold.start.x, place.y - hold.start.y) <= Self.slop { return }
        hold.drags = true
        let wanted = area.point(at: CGPoint(x: place.x + hold.away.width, y: place.y + hold.away.height))
        desk.recolour { $0.moveCurvePoint(channel: channel, index: UInt32(hold.index), to: wanted) }
        let stop = CurveStop(of: wanted, at: curve.points[hold.index])
        if stop.isNew(since: hold.stop) { ticks += 1 }
        (hold.stop, hold.points) = (stop, curve.points)
        self.hold = hold
    }

    func release(time: TimeInterval) {
        guard let hold else { return }
        if !hold.drags { tap = Tap(index: hold.index, time: time, takesBack: hold.takesBack) }
        self.hold = nil
        desk.letGo()
    }

    /// Takes the point away that was tapped twice. If the first tap set it, it is as if there had been none.
    private func leaveOut(_ last: Tap) {
        guard isBetween(last.index) else { return }
        ticks += 1
        if let takeBack = last.takesBack {
            takeBack()
            chosen = last.index - 1
        } else {
            remove(last.index)
        }
    }

    var canSplit: Bool { desk.canSplit(channel) }

    /// Puts a point where there is most room.
    func split() {
        guard let index = add({ [channel] in $0.splitCurve(channel: channel) }) else { return }
        chosen = index
        desk.letGo()
    }

    func remove(_ index: Int) {
        desk.recolour { $0.removeCurvePoint(channel: channel, index: UInt32(index)) }
        desk.letGo()
        chosen = index - 1
    }

    /// Moves a point to the right or up by so many steps, or back.
    func step(_ index: Int, across: Double = 0, up: Double = 0) {
        let point = curve.points[index]
        let to = CurvePoint(from: point.from + across * Self.stride, to: point.to + up * Self.stride)
        desk.recolour { $0.moveCurvePoint(channel: channel, index: UInt32(index), to: to) }
        desk.letGo()
    }

    private var area: CurvePlace { CurvePlace(size: size) }

    private func add(_ act: (PhotoEditor) -> UInt32?) -> Int? {
        var index: UInt32?
        desk.recolour { index = act($0) }
        return index.map(Int.init)
    }
}
