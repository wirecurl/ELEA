import CoreGraphics
import EleaEngine
import Foundation

/// What fingers do to a crop.
protocol CropHands: AnyObject {
    /// The side or corner that a finger at a point takes hold of.
    func grip(at point: CGPoint) -> CropGrip?
    func begin()
    func grab()
    /// Since `grab`.
    func drag(_ grip: CropGrip, by distance: CGSize)
    /// As if there had been no `grab`.
    func takeBack()
    /// Leaves it as it was dragged.
    func letGo()
    /// Moves the photo below the crop, and enlarges it around a point.
    func pinch(at point: CGPoint, by distance: CGSize, factor: Double)
    func end()
}

/// Makes out what fingers want on the crop: one at a side or corner drags that, one elsewhere the photo below it, and two
/// enlarge the photo as well. Times are in seconds.
final class CropFingers<Finger: Hashable> {
    /// How far a finger goes before it drags.
    private let slop: CGFloat = 8

    private let hands: CropHands
    private let first: Finger
    private let start: CGPoint
    private let grip: CropGrip?
    private var places: [Finger: CGPoint]
    /// Since when the first one drags.
    private var drags: TimeInterval?
    private var pinches = false

    init(_ hands: CropHands, _ first: Finger, at point: CGPoint) {
        self.hands = hands
        (self.first, start) = (first, point)
        grip = hands.grip(at: point)
        places = [first: point]
        hands.begin()
    }

    /// Where the fingers that are on the stage are now.
    func move(to current: [Finger: CGPoint], at now: TimeInterval) {
        let before = places
        places = current
        // One that just landed has not moved yet.
        let both = current.keys.filter { before[$0] != nil }
        if current.count > 1, !pinches {
            pinches = true
            if let drags, grip != nil {
                // The first of two fingers that land together meant nothing by itself.
                if now - drags < StageFingers.together { hands.takeBack() } else { hands.letGo() }
            }
        }
        if both.count > 1 {
            let (old, new) = (both.compactMap { before[$0] }, both.compactMap { current[$0] })
            let (from, to) = (middle(old), middle(new))
            let (wasApart, isApart) = (spread(old, from), spread(new, to))
            hands.pinch(at: from, by: distance(from, to), factor: wasApart > 0 && isApart > 0 ? isApart / wasApart : 1)
        } else if !pinches, let point = current[first], let last = before[first] {
            let way = distance(start, point)
            if drags == nil, hypot(way.width, way.height) > slop {
                drags = now
                if grip != nil { hands.grab() }
            }
            guard drags != nil else { return }
            if let grip { hands.drag(grip, by: way) } else { hands.pinch(at: point, by: distance(last, point), factor: 1) }
        }
    }

    func end() { hands.end() }

    private func middle(_ points: [CGPoint]) -> CGPoint {
        let count = CGFloat(points.count)
        return CGPoint(x: points.map(\.x).reduce(0, +) / count, y: points.map(\.y).reduce(0, +) / count)
    }

    /// How far points are from their middle.
    private func spread(_ points: [CGPoint], _ middle: CGPoint) -> CGFloat {
        points.map { hypot($0.x - middle.x, $0.y - middle.y) }.reduce(0, +) / CGFloat(points.count)
    }

    private func distance(_ from: CGPoint, _ to: CGPoint) -> CGSize { CGSize(width: to.x - from.x, height: to.y - from.y) }
}

nonisolated extension CropGrip {
    static let all = CropGrip(across: 0, down: 0)

    /// The side or corner of a crop at `box` that a finger takes hold of from up to `reach` away. The middle third of a
    /// narrow crop is left for moving the photo.
    static func at(_ point: CGPoint, of box: CGRect, reach: CGFloat) -> Self? {
        func side(_ at: CGFloat, _ from: CGFloat, _ to: CGFloat) -> Int8? {
            let inside = min(reach, (to - from) / 3)
            if at < from - reach || at > to + reach { return nil }
            return at < from + inside ? -1 : at > to - inside ? 1 : 0
        }
        guard let across = side(point.x, box.minX, box.maxX), let down = side(point.y, box.minY, box.maxY) else { return nil }
        let grip = Self(across: across, down: down)
        return grip == .all ? nil : grip
    }
}
