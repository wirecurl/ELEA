import CoreGraphics
import EleaEngine
import simd

/// How a photo lies below its crop on the stage, in points.
nonisolated struct CropLie: Equatable {
    /// Of a pixel of the frame.
    var scale: Double
    /// Of the crop.
    var middle: CGPoint

    init(scale: Double, middle: CGPoint) { (self.scale, self.middle) = (scale, middle) }

    /// As large as the crop fits into a room, in its middle.
    init(of crop: CropBox, in room: CGRect) {
        scale = max(min(room.width / crop.width, room.height / crop.height), .leastNonzeroMagnitude)
        middle = CGPoint(x: room.midX, y: room.midY)
    }

    init(of crop: CropBox, filling place: CGRect) {
        self.init(scale: place.width / crop.width, middle: CGPoint(x: place.midX, y: place.midY))
    }

    func rect(of crop: CropBox) -> CGRect {
        let (width, height) = (crop.width * scale, crop.height * scale)
        return CGRect(x: middle.x - width / 2, y: middle.y - height / 2, width: width, height: height)
    }

    /// Where the frame begins with such a crop.
    func origin(of crop: CropBox) -> CGPoint {
        CGPoint(x: middle.x - crop.middle.x * scale, y: middle.y - crop.middle.y * scale)
    }

    /// The same frame with another crop in it.
    func keeping(_ origin: CGPoint, with crop: CropBox) -> Self {
        Self(scale: scale, middle: CGPoint(x: origin.x + crop.middle.x * scale, y: origin.y + crop.middle.y * scale))
    }
}

nonisolated extension CropBox {
    var middle: CGPoint { CGPoint(x: left + width / 2, y: top + height / 2) }
}

/// How a photo that is turned or mirrored still differs from where it comes to rest.
nonisolated struct Swing: Equatable {
    /// Clockwise, in degrees.
    var degrees = 0.0
    /// 1 as it is to be, -1 mirrored.
    var across = 1.0

    static let none = Self()
}

/// The whole photo below its crop.
nonisolated struct SpreadPhoto: Equatable {
    let crop: CropState
    let lie: CropLie
    var swing = Swing.none

    /// Without grain, which goes by what the crop leaves in the end.
    func scene(of scene: DevelopScene) -> DevelopScene {
        var scene = scene
        if scene.corners != nil { scene.corners = crop.corners }
        scene.grain = nil
        return scene
    }

    /// Where it is on a stage of this `size` in points, of which each is `density` pixels.
    func place(on size: CGSize, density: Double) -> DevelopPlace {
        let origin = lie.origin(of: crop.crop)
        let frame = CGRect(x: origin.x, y: origin.y, width: crop.frameWidth * lie.scale, height: crop.frameHeight * lie.scale)
        let (middle, angle) = (lie.middle, swing.degrees * .pi / 180)
        // On edge it is as good as gone, but not so that nothing could be told of it.
        let across = abs(swing.across) < 1e-3 ? 1e-3 : swing.across
        let toMiddle = simd_double3x3(rows: [SIMD3(1 / density, 0, -middle.x), SIMD3(0, 1 / density, -middle.y), SIMD3(0, 0, 1)])
        let back = simd_double3x3(rows: [
            SIMD3(cos(angle) / across, sin(angle) / across, middle.x), SIMD3(-sin(angle), cos(angle), middle.y), SIMD3(0, 0, 1),
        ])
        let toPoint = back * toMiddle
        return DevelopPlace(
            seen: CGRect(x: 0, y: 0, width: size.width * density, height: size.height * density),
            toPhoto: simd_double3x3(rows: crop.rows) * simd_double3x3(from: frame) * toPoint,
            toShown: simd_double3x3(from: lie.rect(of: crop.crop)) * toPoint,
            isOpen: true
        )
    }
}
