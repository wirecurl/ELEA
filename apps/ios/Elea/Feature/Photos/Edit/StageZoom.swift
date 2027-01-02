import CoreGraphics
import EleaEngine
import Observation

/// How much of a photo shows.
nonisolated struct Zoom: Equatable {
    /// How many times larger than fitting.
    var scale = 1.0
    /// The point of the photo in the middle of its room, 0 to 1 across and down.
    var middle = CGPoint(x: 0.5, y: 0.5)

    static let none = Self()
}

/// The room for a photo, and the photo's size as it fits in there.
nonisolated struct ZoomRoom {
    /// Enough to show each pixel of a large photo as a few.
    static let most = 32.0

    let size: CGSize
    let fitted: CGSize

    /// Nil where there is no room.
    init?(of size: CGSize, for crop: CropBox) {
        let scale = min(size.width / crop.width, size.height / crop.height)
        guard scale > 0, scale.isFinite else { return nil }
        self.size = size
        fitted = CGSize(width: crop.width * scale, height: crop.height * scale)
    }

    func place(of zoom: Zoom) -> CGRect {
        let (width, height) = (fitted.width * zoom.scale, fitted.height * zoom.scale)
        return CGRect(
            x: size.width / 2 - zoom.middle.x * width,
            y: size.height / 2 - zoom.middle.y * height,
            width: width,
            height: height
        )
    }

    /// Within the limits, and with the edges of the photo outside of the room once it is larger than that.
    func clamped(_ zoom: Zoom) -> Zoom {
        let scale = min(max(zoom.scale, 1), Self.most)
        func inside(_ middle: Double, _ shown: Double, _ room: Double) -> Double {
            if shown <= room { return 0.5 }
            let half = room / shown / 2
            return min(max(middle, half), 1 - half)
        }
        return Zoom(
            scale: scale,
            middle: CGPoint(
                x: inside(zoom.middle.x, fitted.width * scale, size.width),
                y: inside(zoom.middle.y, fitted.height * scale, size.height)
            )
        )
    }

    /// So many times as large, with what is at a point of the room staying there.
    func enlarged(_ zoom: Zoom, by factor: Double, at point: CGPoint) -> Zoom {
        let scale = min(max(zoom.scale * factor, 1), Self.most)
        let less = 1 / zoom.scale - 1 / scale
        return clamped(
            Zoom(
                scale: scale,
                middle: CGPoint(
                    x: zoom.middle.x + (point.x - size.width / 2) / fitted.width * less,
                    y: zoom.middle.y + (point.y - size.height / 2) / fitted.height * less
                )
            )
        )
    }

    func moved(_ zoom: Zoom, by distance: CGSize) -> Zoom {
        let (width, height) = (fitted.width * zoom.scale, fitted.height * zoom.scale)
        let middle = CGPoint(x: zoom.middle.x - distance.width / width, y: zoom.middle.y - distance.height / height)
        return clamped(Zoom(scale: zoom.scale, middle: middle))
    }
}

/// How far the editor enlarges what the crop leaves of the photo. While that is cropped all of it shows.
@Observable
final class StageZoom {
    /// From here on it is worth it to see each pixel of the photo as one of the screen, else it gets `closeUp` as large.
    private static let worth = 1.25
    private static let closeUp = 2.5
    /// For who cannot use two fingers: how much larger at a time, and what part of the room it goes on by.
    private static let growth = 1.5
    private static let step = 0.5

    /// As wanted for the last crop and room.
    private var wanted = Zoom.none
    /// Of the stage, in points.
    var size = CGSize.zero
    @ObservationIgnored private let desk: EditDesk

    init(_ desk: EditDesk) { self.desk = desk }

    private var room: ZoomRoom? { ZoomRoom(of: size, for: desk.crop.crop) }

    /// How many times larger than fitting.
    var scale: Double { room?.clamped(wanted).scale ?? 1 }

    var isEnlarged: Bool { scale > 1 }

    /// Where on the stage the photo is; nil while it fits.
    var place: CGRect? { isEnlarged ? shown : nil }

    /// The same, also while it fits; nil where there is no room.
    var shown: CGRect? { room.map { $0.place(of: $0.clamped(wanted)) } }

    func follow(_ pinch: Pinch) { change { $0.moved($0.enlarged($1, by: pinch.factor, at: pinch.centre), by: pinch.distance) } }

    /// To where each pixel of the photo is one of the screen, which has `density` of them a point, or back to all of it.
    func toggle(at point: CGPoint, density: Double) {
        change { room, zoom in
            guard zoom.scale == 1 else { return .none }
            let whole = self.desk.crop.crop.width / (room.fitted.width * density)
            return room.enlarged(zoom, by: whole < Self.worth ? Self.closeUp : whole, at: point)
        }
    }

    /// Around the middle.
    func grow(isLarger: Bool) {
        change { $0.enlarged($1, by: isLarger ? Self.growth : 1 / Self.growth, at: CGPoint(x: $0.size.width / 2, y: $0.size.height / 2)) }
    }

    /// Shows what is further to the right or below, or back.
    func step(across: Double, down: Double) {
        change {
            $0.moved($1, by: CGSize(width: -across * $0.size.width * Self.step, height: -down * $0.size.height * Self.step))
        }
    }

    private func change(_ next: (ZoomRoom, Zoom) -> Zoom) {
        if let room { wanted = next(room, room.clamped(wanted)) }
    }
}
