import CoreGraphics
import Foundation

/// What one finger does on the photo from where it begins to move.
protocol Stroke: AnyObject {
    func begin(at point: CGPoint)
    /// Unless it `isSure`, a second finger may still show that this was no stroke.
    func move(to point: CGPoint, isSure: Bool)
    func end()
    /// Leaves everything as it was before it began.
    func cancel()
}

/// What fingers do to the photo, everywhere the same.
protocol StageTouches {
    /// What one finger that landed at a point does from there on; nil if it has nothing to do.
    func stroke(at point: CGPoint) -> Stroke?
    /// Whether a finger lies still.
    func hold(_ isHeld: Bool)
    /// A finger that did nothing else lifts.
    func tap(at point: CGPoint)
}

/// Makes out what fingers want on the photo, with times in seconds.
final class StageFingers {
    /// How long a finger has to lie still. One that begins to swipe slowly does not.
    static let hold: TimeInterval = 0.25
    /// A second finger this soon after the first began to move was to land with it.
    static let together: TimeInterval = 0.3
    /// How far a finger goes before it is a stroke, and the part of that which is still lying still.
    private static let slop: CGFloat = 8
    private static let still: CGFloat = 2

    private enum Meaning {
        case open, stroke, hold
        /// Several fingers, until all of them are gone.
        case many
    }

    private let touches: StageTouches
    private let start: CGPoint
    private var meaning = Meaning.open
    private var stroke: Stroke?
    private var rest: CGPoint
    private var restsSince: TimeInterval
    private var strokesSince: TimeInterval

    init(_ touches: StageTouches, at point: CGPoint, time: TimeInterval) {
        self.touches = touches
        (start, rest) = (point, point)
        (restsSince, strokesSince) = (time, time)
    }

    /// How much longer the finger has to lie still; nil once it has done something.
    func patience(at now: TimeInterval) -> TimeInterval? {
        meaning == .open ? max(restsSince + Self.hold - now, 0) : nil
    }

    /// The finger has lain still for so long.
    func lieStill() {
        meaning = .hold
        touches.hold(true)
    }

    /// So many fingers are on the photo now, and the first one is at a point.
    func move(to point: CGPoint, of count: Int, at now: TimeInterval) {
        if count > 1, meaning != .many {
            leave(isLost: meaning == .open || (meaning == .stroke && !isSure(now)))
            meaning = .many
        } else if meaning == .open, distance(point, start) > Self.slop {
            meaning = .stroke
            strokesSince = now
            stroke = touches.stroke(at: start)
            stroke?.begin(at: point)
        } else if meaning == .open, distance(point, rest) > Self.still {
            (rest, restsSince) = (point, now)
        }
        stroke?.move(to: point, isSure: isSure(now))
    }

    /// Ends what they do, as if it had never begun if that is lost.
    func leave(isLost: Bool) {
        if meaning == .hold { touches.hold(false) }
        if meaning == .open, !isLost { touches.tap(at: start) }
        if isLost { stroke?.cancel() } else { stroke?.end() }
        stroke = nil
    }

    private func isSure(_ now: TimeInterval) -> Bool { now - strokesSince >= Self.together }

    private func distance(_ a: CGPoint, _ b: CGPoint) -> CGFloat { hypot(a.x - b.x, a.y - b.y) }
}
