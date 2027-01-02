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
    /// Whether one finger does something wherever it is, so that it need not lie still for anything.
    var takesAll: Bool { get }
    /// What one finger that landed at a point does from there on; nil if it has nothing to do.
    func stroke(at point: CGPoint) -> Stroke?
    /// Whether a finger lies still.
    func hold(_ isHeld: Bool)
    /// A finger that did nothing else lifts. Says whether that did something; otherwise two of them are a double tap.
    func tap(at point: CGPoint) -> Bool
    func doubleTap(at point: CGPoint)
    /// Several fingers went on.
    func pinch(_ pinch: Pinch)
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
    /// How close together two taps are one double tap, in time from landing to landing and in place.
    private static let twice: TimeInterval = 0.5
    private static let reach: CGFloat = 48

    /// Where and when a finger landed that did nothing but tap.
    struct Tap {
        let point: CGPoint
        let time: TimeInterval
    }

    private enum Meaning {
        case open, stroke, hold
        /// Several fingers, until all of them are gone.
        case many
    }

    private let touches: StageTouches
    private let landing: Tap
    private let last: Tap?
    private var meaning = Meaning.open
    private var stroke: Stroke?
    private var rest: CGPoint
    private var restsSince: TimeInterval
    private var strokesSince: TimeInterval

    /// The first finger lands, after a `last` tap that may be one of two.
    init(_ touches: StageTouches, at point: CGPoint, time: TimeInterval, after last: Tap? = nil) {
        (self.touches, self.last) = (touches, last)
        (landing, rest) = (Tap(point: point, time: time), point)
        (restsSince, strokesSince) = (time, time)
    }

    /// How much longer the finger has to lie still; nil once it has done something.
    func patience(at now: TimeInterval) -> TimeInterval? {
        meaning == .open && !touches.takesAll ? max(restsSince + Self.hold - now, 0) : nil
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
        } else if meaning == .open, distance(point, landing.point) > Self.slop {
            meaning = .stroke
            strokesSince = now
            stroke = touches.stroke(at: landing.point)
            stroke?.begin(at: point)
        } else if meaning == .open, distance(point, rest) > Self.still {
            (rest, restsSince) = (point, now)
        }
        stroke?.move(to: point, isSure: isSure(now))
    }

    /// Ends what they do, as if it had never begun if that is lost. Tells of a tap that may be the first of two.
    @discardableResult
    func leave(isLost: Bool) -> Tap? {
        if meaning == .hold { touches.hold(false) }
        if isLost { stroke?.cancel() } else { stroke?.end() }
        stroke = nil
        guard meaning == .open, !isLost, !touches.tap(at: landing.point) else { return nil }
        guard let last, landing.time - last.time < Self.twice, distance(landing.point, last.point) < Self.reach else { return landing }
        touches.doubleTap(at: landing.point)
        return nil
    }

    private func isSure(_ now: TimeInterval) -> Bool { now - strokesSince >= Self.together }

    private func distance(_ a: CGPoint, _ b: CGPoint) -> CGFloat { hypot(a.x - b.x, a.y - b.y) }
}
