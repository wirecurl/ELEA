import CoreGraphics
import EleaEngine

/// A stroke while a finger draws it.
struct Painted {
    let painting: Painting
    /// How often it went on, by which one tells it from before.
    let steps: Int
    /// Where the finger is on the stage, and how far the brush reaches there.
    let finger: CGPoint
    let radius: CGFloat
}

/// Paints along the way of a finger, which is one step of the edit when it lifts.
final class PaintStroke: Stroke {
    private let masking: Masking
    private let painting: Painting
    private let mask: MaskPlace
    /// Of the photo on the stage.
    private let photo: CGRect
    private var steps = 0

    init(_ masking: Masking, _ painting: Painting, to mask: MaskPlace, in photo: CGRect) {
        (self.masking, self.painting, self.mask, self.photo) = (masking, painting, mask, photo)
    }

    func begin(at point: CGPoint) { go(to: point) }

    func move(to point: CGPoint, isSure: Bool) { go(to: point) }

    private func go(to point: CGPoint) {
        let place = photo.part(of: point)
        painting.goTo(x: place.x, y: place.y)
        steps += 1
        let radius = painting.radiusAt(x: place.x, y: place.y, width: photo.width)
        masking.show(Painted(painting: painting, steps: steps, finger: point, radius: radius))
    }

    func end() { masking.keep(painting, to: mask) }

    func cancel() { masking.show(nil) }
}
