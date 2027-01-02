import EleaEngine
import Observation
import SwiftUI

/// The crop under the fingers: where it lies on the stage, and what they do to it there.
@Observable
final class CropTable {
    /// From how far a finger takes hold of a side or corner.
    static let reach: CGFloat = 28
    /// How much of the crop one action of VoiceOver moves it by, enlarges it by, and how much of the frame a side.
    private static let (move, growth, side) = (0.1, 1.15, 0.02)

    /// Whether a finger is on it.
    private(set) var isTouched = false
    /// Counts when a crop without a ratio of its own comes to one of the usual ones.
    private(set) var ratios = 0
    /// All the ways it was turned here, clockwise in degrees, and how often it was mirrored.
    private(set) var turned = 0.0
    private(set) var flips = 0.0
    /// Where the photo stays while a side of the crop is dragged over it.
    private var held: (scale: Double, origin: CGPoint)?

    /// Where the crop is shown, as large as it fits.
    @ObservationIgnored var room = CGRect.zero
    @ObservationIgnored private let desk: EditDesk
    @ObservationIgnored private var takesBack: () -> Void = {}

    init(_ desk: EditDesk) { self.desk = desk }

    /// How it lies in a room.
    func lie(in room: CGRect) -> CropLie {
        let crop = desk.crop.crop
        guard let held else { return CropLie(of: crop, in: room) }
        return CropLie(scale: held.scale, middle: .zero).keeping(held.origin, with: crop)
    }

    private var lie: CropLie { lie(in: room) }

    func step(across: Double, down: Double) {
        let crop = desk.crop.crop
        desk.cut { $0.dragCrop(grip: .all, x: across * crop.width * Self.move, y: down * crop.height * Self.move) }
    }

    /// Takes more of the photo or less.
    func grow(isLarger: Bool) {
        let middle = desk.crop.crop.middle
        desk.cut { $0.zoomCrop(factor: isLarger ? 1 / Self.growth : Self.growth, x: middle.x, y: middle.y) }
    }

    /// Moves a side to the right or down, or back.
    func step(_ grip: CropGrip, isForward: Bool) {
        let way = isForward ? Self.side : -Self.side
        desk.cut { $0.dragCrop(grip: grip, x: way * self.desk.crop.frameWidth, y: way * self.desk.crop.frameHeight) }
    }

    func turn(isClockwise: Bool) {
        swinging {
            desk.cut { $0.turn(quarters: isClockwise ? 1 : 3) }
            turned += isClockwise ? 90 : -90
        }
    }

    func mirror() {
        swinging {
            desk.cut { $0.mirror() }
            flips += 1
        }
    }

    private func swinging(_ act: () -> Void) {
        if desk.isSaving { return }
        withAnimation(Self.motion) {
            held = nil
            act()
        }
    }

    private static var motion: Animation? { UIAccessibility.isReduceMotionEnabled ? nil : .smooth(duration: 0.3) }
}

extension CropTable: CropHands {
    func grip(at point: CGPoint) -> CropGrip? { .at(point, of: lie.rect(of: desk.crop.crop), reach: Self.reach) }

    func begin() { isTouched = true }

    func grab() {
        takesBack = desk.remember()
        let lie = lie
        held = (lie.scale, lie.origin(of: desk.crop.crop))
        desk.reshape { $0.grabCrop() }
    }

    func drag(_ grip: CropGrip, by distance: CGSize) {
        let (before, scale) = (desk.crop.nearRatio, lie.scale)
        desk.reshape { $0.dragCrop(grip: grip, x: distance.width / scale, y: distance.height / scale) }
        let ratio = desk.crop.nearRatio
        if ratio != nil, ratio != before { ratios += 1 }
    }

    func takeBack() {
        takesBack()
        settle()
    }

    func letGo() {
        takesBack = {}
        desk.letGo()
        settle()
    }

    func pinch(at point: CGPoint, by distance: CGSize, factor: Double) {
        let (lie, crop) = (lie, desk.crop.crop)
        let origin = lie.origin(of: crop)
        let spot = CGPoint(x: (point.x - origin.x) / lie.scale, y: (point.y - origin.y) / lie.scale)
        if factor != 1 { desk.reshape { $0.zoomCrop(factor: factor, x: spot.x, y: spot.y) } }
        let scale = self.lie.scale
        desk.reshape { $0.dragCrop(grip: .all, x: -distance.width / scale, y: -distance.height / scale) }
    }

    func end() {
        isTouched = false
        letGo()
    }

    /// Lets the crop go back into the middle, as large as there is room for.
    private func settle() {
        guard held != nil else { return }
        withAnimation(Self.motion) { held = nil }
    }
}
