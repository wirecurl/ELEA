import CoreGraphics
import EleaEngine
import Observation

/// Where a photo is on its page, and what of the page nothing floats over.
@Observable
final class PhotoSpot {
    var photo = CGRect.zero
    var page = CGRect.zero
    var free = CGRect.zero
}

/// The frame a user puts around a face, or changes.
@Observable
final class Framer {
    /// From how far a finger takes hold of a corner.
    private static let reach: CGFloat = 28

    /// The one whose frame is moved; nil for somebody nobody found.
    let face: PhotoFace?
    /// The turn and crop of the photo it is for.
    let geometry: String?
    /// The frames around the other faces.
    let others: [Frame]
    private(set) var frame: Frame?
    let spot: PhotoSpot

    @ObservationIgnored private var held: (grip: Grip, frame: Frame)?

    init(face: PhotoFace?, in faces: PhotoFaces, spot: PhotoSpot) {
        self.face = face
        self.spot = spot
        geometry = faces.geometry
        others = faces.faces.filter { $0.id != face?.id }.compactMap(\.frame)
        frame = face?.face.frame
    }

    /// There is something to keep.
    var isDone: Bool { frame != nil && frame != face?.face.frame }

    private var frames: FaceFrames { FaceFrames(photo: spot.photo) }

    func tap(at point: CGPoint) {
        if grip(at: point) == nil { frame = frames.around(point) }
    }

    /// Returns whether a finger at `point` draws a frame or takes hold of the one there is.
    func grasp(at point: CGPoint) -> Bool {
        held = nil
        guard let frame else { return true }
        held = grip(at: point).map { ($0, frame) }
        return held != nil
    }

    func drag(from start: CGPoint, by distance: CGSize) {
        frame =
            if let held {
                frames.dragged(held.frame, by: held.grip, distance)
            } else {
                frames.between(start, CGPoint(x: start.x + distance.width, y: start.y + distance.height))
            }
    }

    func putInTheMiddle() { frame = frames.around(CGPoint(x: spot.page.midX, y: spot.page.midY)) }

    func move(by distance: CGSize) { if let frame { self.frame = frames.dragged(frame, by: .whole, distance) } }

    func grow(by points: CGFloat) { if let frame { self.frame = frames.grown(frame, by: points) } }

    /// Whether what is this high and floats at the foot would cover the frame, and at the top would not.
    func isCovered(by height: CGFloat) -> Bool {
        guard let shown = frame?.on(spot.photo) else { return false }
        return shown.maxY > spot.page.maxY - height && shown.minY > height
    }

    private func grip(at point: CGPoint) -> Grip? { frame.flatMap { Grip.at(point, of: $0.on(spot.photo), reach: Self.reach) } }
}
