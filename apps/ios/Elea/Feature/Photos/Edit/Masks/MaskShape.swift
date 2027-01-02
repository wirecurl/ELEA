import CoreGraphics
import EleaEngine

/// A shape of a mask on the stage, in points.
nonisolated struct MaskShape: Equatable {
    /// What a finger took hold of, and where that was.
    struct Held: Equatable {
        let grip: MaskGrip
        let point: CGPoint
    }

    /// How far from a handle and from a line a finger still takes hold of it.
    private static let reach: CGFloat = 28
    private static let lineReach: CGFloat = 20
    /// How far beyond the top of a circle the handle is that turns it.
    private static let gap: CGFloat = 32

    /// That of its middle first.
    let handles: [Held]
    let lines: [[CGPoint]]
    let isClosed: Bool
    /// From the top of a circle to the handle that turns it.
    let stem: [CGPoint]

    /// Where the photo is at `place`.
    init(_ outline: MaskOutline, in place: CGRect) {
        let point = { (point: MaskPoint) in place.point(at: CGPoint(x: point.x, y: point.y)) }
        let middle = outline.handles.first.map { point($0.at) } ?? .zero
        var stem: [CGPoint] = []
        handles = outline.handles.map { handle in
            let top = point(handle.at)
            guard handle.grip == .turn else { return Held(grip: handle.grip, point: top) }
            let way = CGPoint(x: top.x - middle.x, y: top.y - middle.y)
            let part = Self.gap / max(hypot(way.x, way.y), 1)
            let end = CGPoint(x: top.x + way.x * part, y: top.y + way.y * part)
            stem = [top, end]
            return Held(grip: .turn, point: end)
        }
        lines = outline.lines.map { $0.map(point) }
        isClosed = outline.isClosed
        self.stem = stem
    }

    /// What a finger at a point takes hold of: the closest handle, or else a line.
    func held(at point: CGPoint) -> Held? {
        if let handle = handles.min(by: { away($0.point, from: point) < away($1.point, from: point) }),
            away(handle.point, from: point) <= Self.reach
        {
            return handle
        }
        if isClosed {
            guard let edge = lines.first, let first = edge.first else { return nil }
            let near = nearest(to: point, on: edge + [first])
            return away(near, from: point) <= Self.lineReach ? Held(grip: .edge, point: near) : nil
        }
        // Each leads through its handle.
        let near = zip(lines, handles).map { line, handle in (handle, away(nearest(to: point, on: line), from: point)) }
        return near.min { $0.1 < $1.1 }.flatMap { $0.1 <= Self.lineReach ? $0.0 : nil }
    }

    /// The point on a line through some points that is closest to another one.
    private func nearest(to point: CGPoint, on line: [CGPoint]) -> CGPoint {
        let near = zip(line, line.dropFirst()).map { from, to in
            let way = CGPoint(x: to.x - from.x, y: to.y - from.y)
            let part =
                ((point.x - from.x) * way.x + (point.y - from.y) * way.y) / max(way.x * way.x + way.y * way.y, .leastNonzeroMagnitude)
            let inside = min(max(part, 0), 1)
            return CGPoint(x: from.x + way.x * inside, y: from.y + way.y * inside)
        }
        return near.min { away($0, from: point) < away($1, from: point) } ?? CGPoint(x: CGFloat.infinity, y: .infinity)
    }

    private func away(_ one: CGPoint, from other: CGPoint) -> CGFloat { hypot(one.x - other.x, one.y - other.y) }
}

nonisolated extension CGRect {
    /// The point at a part of the way across and down, which may be beside it.
    func point(at part: CGPoint) -> CGPoint { CGPoint(x: minX + part.x * width, y: minY + part.y * height) }

    func part(of point: CGPoint) -> CGPoint { CGPoint(x: (point.x - minX) / width, y: (point.y - minY) / height) }
}
