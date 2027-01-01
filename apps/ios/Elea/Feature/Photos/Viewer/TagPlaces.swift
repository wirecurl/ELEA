import CoreGraphics
import EleaEngine

/// A face to put a tag at: where its `frame` is, how large its tag is, and whose turn it is where room is short.
nonisolated struct Tagged {
    let frame: CGRect
    let tag: CGSize
    /// Lower comes first.
    let rank: Int
}

/// Finds places for the tags of faces: near their faces, never over one another and hardly over other faces.
nonisolated enum TagPlaces {
    /// A tag that would cover more than this share of itself with other faces is left out.
    private static let tolerated: CGFloat = 0.12
    /// A tag that would cover more than this share of its own face is left out, as on the small faces of a crowd.
    private static let covered: CGFloat = 0.3
    /// What it costs a tag to cover a part of its own face, as a share of covering another.
    private static let own: CGFloat = 0.25
    /// What each step down the order of preferred places costs, as a share of the tag.
    private static let preference: CGFloat = 0.01

    /// Where the tags go within `bounds`, each `gap` away from its frame. A face whose tag finds no such place has nil, as in
    /// a crowd; its frame has to do.
    static func find(for faces: [Tagged], in bounds: CGRect, gap: CGFloat) -> [CGRect?] {
        var placed = [CGRect?](repeating: nil, count: faces.count)
        let order = faces.indices.sorted {
            let (one, other) = (faces[$0], faces[$1])
            return one.rank == other.rank ? one.frame.area > other.frame.area : one.rank < other.rank
        }
        for index in order {
            let face = faces[index]
            guard face.tag.width > 0, face.tag.width <= bounds.width, face.tag.height <= bounds.height else { continue }
            let area = face.tag.width * face.tag.height
            var least = CGFloat.infinity
            for (step, candidate) in candidates(for: face, gap: gap).enumerated() {
                let box = candidate.pushed(into: bounds)
                if placed.contains(where: { $0?.sharedArea(box) ?? 0 > 0 }) { continue }
                let others = faces.indices.reduce(0) { $1 == index ? $0 : $0 + box.sharedArea(faces[$1].frame) }
                let own = box.sharedArea(face.frame)
                if others > area * tolerated || own > face.frame.area * covered { continue }
                let cost = others + own * Self.own + CGFloat(step) * preference * area
                if cost < least { (least, placed[index]) = (cost, box) }
            }
        }
        return placed
    }

    /// The preferred first: under the face, over it, beside it, and at the foot of its frame.
    private static func candidates(for face: Tagged, gap: CGFloat) -> [CGRect] {
        let (frame, tag) = (face.frame, face.tag)
        let (center, middle) = (frame.midX - tag.width / 2, frame.midY - tag.height / 2)
        let (under, over) = (frame.maxY + gap, frame.minY - gap - tag.height)
        let places = [
            (center, under), (center, over), (frame.minX, under), (frame.maxX - tag.width, under), (frame.minX, over),
            (frame.maxX - tag.width, over), (frame.maxX + gap, middle), (frame.minX - gap - tag.width, middle),
            (center, frame.maxY - gap - tag.height),
        ]
        return places.map { CGRect(origin: CGPoint(x: $0.0, y: $0.1), size: tag) }
    }
}

nonisolated extension Frame {
    /// Where this part of a photo is that is shown at `photo`.
    func on(_ photo: CGRect) -> CGRect {
        CGRect(
            x: photo.minX + left * photo.width,
            y: photo.minY + top * photo.height,
            width: width * photo.width,
            height: height * photo.height
        )
    }
}

nonisolated private extension CGRect {
    var area: CGFloat { width * height }

    func sharedArea(_ other: CGRect) -> CGFloat {
        let shared = intersection(other)
        return shared.isNull ? 0 : shared.area
    }

    /// Moved into `bounds`, to their start where it is larger.
    func pushed(into bounds: CGRect) -> CGRect {
        CGRect(
            origin: CGPoint(x: max(bounds.minX, min(minX, bounds.maxX - width)), y: max(bounds.minY, min(minY, bounds.maxY - height))),
            size: size
        )
    }
}
