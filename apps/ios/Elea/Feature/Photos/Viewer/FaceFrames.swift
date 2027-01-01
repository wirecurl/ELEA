import CoreGraphics
import EleaEngine

/// What of a frame a finger holds.
nonisolated enum Grip: Equatable {
    case whole
    /// The corner at the end or start, and at the foot or top.
    case corner(atEnd: Bool, atFoot: Bool)

    private static let corners = [false, true].flatMap { foot in [false, true].map { Grip.corner(atEnd: $0, atFoot: foot) } }

    /// What a finger at `point` takes hold of, a corner from `reach` away; nil beside the frame.
    static func at(_ point: CGPoint, of frame: CGRect, reach: CGFloat) -> Grip? {
        let isInside = frame.contains(point)
        let near = corners.map { ($0, $0.distance(from: point, in: frame)) }.min { $0.1 < $1.1 }
        guard let (corner, away) = near, away <= reach else { return isInside ? .whole : nil }
        // Even a frame as small as a finger can be moved by its middle.
        let toMiddle = hypot(frame.midX - point.x, frame.midY - point.y)
        return !isInside || away < toMiddle ? corner : .whole
    }

    private func distance(from point: CGPoint, in frame: CGRect) -> CGFloat {
        guard case .corner(let atEnd, let atFoot) = self else { return .infinity }
        return hypot((atEnd ? frame.maxX : frame.minX) - point.x, (atFoot ? frame.maxY : frame.minY) - point.y)
    }
}

/// Puts frames around faces in a photo shown at `photo`: they stay within it, and no side gets so short that the corners
/// cannot be told apart.
nonisolated struct FaceFrames {
    let photo: CGRect

    /// What the server takes as a side, in parts of the photo's.
    private static let least = 0.005
    private static let leastShown = 24.0
    /// How large a head usually is on the screen, higher than wide.
    private static let head = CGSize(width: 88, height: 110)

    private var leastWidth: Double { Self.shortest(on: photo.width) }
    private var leastHeight: Double { Self.shortest(on: photo.height) }

    private static func shortest(on shown: CGFloat) -> Double { min(1, max(least, leastShown / shown)) }

    /// A frame around the face at `point`, as large as a head usually is, or smaller on a small photo.
    func around(_ point: CGPoint) -> Frame {
        let scale = min(1, photo.width / 3 / Self.head.width, photo.height / 3 / Self.head.height)
        let (width, height) = (Self.head.width * scale / photo.width, Self.head.height * scale / photo.height)
        return fit(Frame(left: across(point.x) - width / 2, top: down(point.y) - height / 2, width: width, height: height))
    }

    /// The frame drawn from one point to another.
    func between(_ one: CGPoint, _ other: CGPoint) -> Frame {
        let (left, right) = (across(min(one.x, other.x)), across(max(one.x, other.x)))
        let (top, bottom) = (down(min(one.y, other.y)), down(max(one.y, other.y)))
        return fit(Frame(left: left, top: top, width: right - left, height: bottom - top))
    }

    /// `frame` with what a finger holds of it moved by `distance`; the corner across from one that moves stays.
    func dragged(_ frame: Frame, by grip: Grip, _ distance: CGSize) -> Frame {
        let (x, y) = (distance.width / photo.width, distance.height / photo.height)
        guard case .corner(let atEnd, let atFoot) = grip else {
            return fit(Frame(left: frame.left + x, top: frame.top + y, width: frame.width, height: frame.height))
        }
        let (left, width) = Self.side(from: frame.left, frame.width, by: x, atEnd: atEnd, least: leastWidth)
        let (top, height) = Self.side(from: frame.top, frame.height, by: y, atEnd: atFoot, least: leastHeight)
        return fit(Frame(left: left, top: top, width: width, height: height))
    }

    /// `frame` with each side longer by so many points, or shorter, around the same middle.
    func grown(_ frame: Frame, by points: CGFloat) -> Frame {
        let (x, y) = (points / photo.width, points / photo.height)
        return fit(Frame(left: frame.left - x / 2, top: frame.top - y / 2, width: frame.width + x, height: frame.height + y))
    }

    private static func side(
        from start: Double,
        _ length: Double,
        by distance: Double,
        atEnd: Bool,
        least: Double
    ) -> (start: Double, length: Double) {
        if atEnd { return (start, min(max(length + distance, least), max(least, 1 - start))) }
        let end = start + length
        let moved = min(max(start + distance, 0), max(0, end - least))
        return (moved, end - moved)
    }

    private func fit(_ frame: Frame) -> Frame {
        let (width, height) = (min(max(frame.width, leastWidth), 1), min(max(frame.height, leastHeight), 1))
        return Frame(
            left: min(max(frame.left, 0), 1 - width),
            top: min(max(frame.top, 0), 1 - height),
            width: width,
            height: height
        )
    }

    private func across(_ x: CGFloat) -> Double { min(max((x - photo.minX) / photo.width, 0), 1) }
    private func down(_ y: CGFloat) -> Double { min(max((y - photo.minY) / photo.height, 0), 1) }
}
