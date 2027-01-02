import CoreGraphics

/// How several fingers went on together.
nonisolated struct Pinch: Equatable {
    /// The middle of them before.
    let centre: CGPoint
    let distance: CGSize
    /// How many times as far apart they are.
    let factor: Double

    init(centre: CGPoint, distance: CGSize, factor: Double) {
        (self.centre, self.distance, self.factor) = (centre, distance, factor)
    }

    /// Nil for a single one. One that just landed has not moved yet.
    init?<Finger: Hashable>(from before: [Finger: CGPoint], to current: [Finger: CGPoint]) {
        let both = current.keys.filter { before[$0] != nil }
        guard both.count > 1 else { return nil }
        let (old, new) = (both.compactMap { before[$0] }, both.compactMap { current[$0] })
        let (from, to) = (Self.middle(of: old), Self.middle(of: new))
        let (wasApart, isApart) = (Self.spread(of: old, from), Self.spread(of: new, to))
        centre = from
        distance = CGSize(width: to.x - from.x, height: to.y - from.y)
        factor = wasApart > 0 && isApart > 0 ? isApart / wasApart : 1
    }

    private static func middle(of points: [CGPoint]) -> CGPoint {
        let count = CGFloat(points.count)
        return CGPoint(x: points.map(\.x).reduce(0, +) / count, y: points.map(\.y).reduce(0, +) / count)
    }

    /// How far points are from their middle.
    private static func spread(of points: [CGPoint], _ middle: CGPoint) -> CGFloat {
        points.map { hypot($0.x - middle.x, $0.y - middle.y) }.reduce(0, +) / CGFloat(points.count)
    }
}
