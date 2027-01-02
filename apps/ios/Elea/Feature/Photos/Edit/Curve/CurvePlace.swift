import CoreGraphics
import EleaEngine

/// Where the values of a tone curve are in an area of a size.
nonisolated struct CurvePlace {
    /// The brightest value.
    static let end = 255.0
    /// Room for the points at the ends of a curve.
    private static let margin: CGFloat = 12

    let size: CGSize

    private var room: CGSize { CGSize(width: size.width - 2 * Self.margin, height: size.height - 2 * Self.margin) }

    func of(_ point: CurvePoint) -> CGPoint {
        CGPoint(
            x: Self.margin + point.from / Self.end * room.width,
            y: size.height - Self.margin - point.to / Self.end * room.height
        )
    }

    func point(at place: CGPoint) -> CurvePoint {
        CurvePoint(
            from: (place.x - Self.margin) / room.width * Self.end,
            to: (size.height - Self.margin - place.y) / room.height * Self.end
        )
    }

    /// The index of the point that is closest to a place; nil when none is within reach.
    func nearest(of points: [CurvePoint], to place: CGPoint, within reach: CGFloat) -> Int? {
        let distances = points.map { point in
            let there = of(point)
            return hypot(there.x - place.x, there.y - place.y)
        }
        return distances.indices.min { distances[$0] < distances[$1] }.flatMap { distances[$0] <= reach ? $0 : nil }
    }
}

/// On which side a finger is ahead of the point it drags: 1 for right or up, -1 for left or down, else 0.
nonisolated struct CurveStop: Equatable {
    var across = 0
    var up = 0

    init() {}

    /// What keeps a point that was to go elsewhere: the end of the curve or the point next to it.
    init(of wanted: CurvePoint, at now: CurvePoint) {
        across = Self.side(wanted.from - now.from)
        up = Self.side(wanted.to - now.to)
    }

    /// Whether the point did not touch there before.
    func isNew(since before: Self) -> Bool {
        (across != 0 && across != before.across) || (up != 0 && up != before.up)
    }

    /// Points are at whole numbers.
    private static func side(_ way: Double) -> Int { abs(way) > 0.5 ? (way > 0 ? 1 : -1) : 0 }
}
