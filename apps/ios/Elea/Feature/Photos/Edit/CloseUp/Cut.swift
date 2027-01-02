import CoreGraphics
import EleaEngine
import Metal
import simd

/// What the screen shows of a photo.
nonisolated struct Sight: Equatable {
    /// By how much the pixels of a picture may be enlarged before that shows.
    static let enlarged = 1.1

    /// 0 to 1 across and down the photo.
    let area: CGRect
    /// Of the screen, along the longer side of the whole photo.
    let pixels: Double
    /// Along that side of the picture, which is not enough.
    let known: Int
    let space: ColourSpace

    /// What to read for it of a photo of this size, in at most so many pixels.
    func cut(of size: PixelSize, most: Int) -> Cut {
        let scale = pixels / Double(max(size.width, size.height))
        var every = 1
        while Double(every * 2) * scale <= Self.enlarged { every *= 2 }
        var cut = Cut(area: area, every: every)
        while cut.pixels(of: size) > Double(most) { cut.every *= 2 }
        return cut
    }
}

/// An area of a photo, 0 to 1 across and down, by every so many of its pixels.
nonisolated struct Cut: Equatable {
    /// How many times as much of a photo is read as the screen shows, so that not every move has it read again.
    private static let around = 2.25

    var area: CGRect
    var every: Int

    /// Whether it has all that another one would show.
    func serves(_ other: Self) -> Bool { every <= other.every && area.contains(other.area) }

    func pixels(of size: PixelSize) -> Double {
        area.width * Double(size.width) * area.height * Double(size.height) / Double(every * every)
    }

    /// With as much around it as so many pixels allow.
    func grown(most: Int, in size: PixelSize) -> Self {
        let more = min(max(Double(most) / pixels(of: size), 1), Self.around).squareRoot()
        let (width, height) = (min(area.width * more, 1), min(area.height * more, 1))
        let left = min(max(area.midX - width / 2, 0), 1 - width)
        let top = min(max(area.midY - height / 2, 0), 1 - height)
        return Self(area: CGRect(x: left, y: top, width: width, height: height), every: every)
    }
}

nonisolated extension PixelArea {
    /// The whole pixels of a picture of this size that have an area of it, 0 to 1, and so many `more` on each side.
    init(around area: CGRect, of size: PixelSize, more: Int = 0) {
        func side(_ from: CGFloat, _ to: CGFloat, _ length: Int) -> (UInt32, UInt32) {
            let start = min(max(Int((from * CGFloat(length)).rounded(.down)) - more, 0), length - 1)
            return (UInt32(start), UInt32(min(max(Int((to * CGFloat(length)).rounded(.up)) + more, start + 1), length)))
        }
        let (across, down) = (side(area.minX, area.maxX, size.width), side(area.minY, area.maxY, size.height))
        self.init(left: across.0, top: down.0, right: across.1, bottom: down.1)
    }

    var width: Int { Int(right) - Int(left) }
    var height: Int { Int(bottom) - Int(top) }

    func contains(_ other: Self) -> Bool {
        left <= other.left && top <= other.top && right >= other.right && bottom >= other.bottom
    }

    /// Nil if they have nothing in common.
    func common(with other: Self) -> Self? {
        let (left, top) = (max(left, other.left), max(top, other.top))
        let (right, bottom) = (min(right, other.right), min(bottom, other.bottom))
        return left < right && top < bottom ? Self(left: left, top: top, right: right, bottom: bottom) : nil
    }
}

nonisolated extension DevelopScene {
    /// What a stage shows of the photo when what the edit leaves of it is at a place there; nil while the picture has pixels
    /// enough for that.
    func sight(at place: CGRect, on stage: PixelSize) -> Sight? {
        // Pixels of the stage for one of the picture.
        let times = place.width / Double(framing.width)
        let seen = place.intersection(CGRect(x: 0, y: 0, width: stage.width, height: stage.height))
        guard times > Sight.enlarged, !seen.isEmpty else { return nil }
        let toPhoto = filling(place).toPhoto
        let corners = [(seen.minX, seen.minY), (seen.maxX, seen.minY), (seen.minX, seen.maxY), (seen.maxX, seen.maxY)].map { x, y in
            let there = toPhoto * SIMD3(x, y, 1)
            return CGPoint(x: min(max(there.x / there.z, 0), 1), y: min(max(there.y / there.z, 0), 1))
        }
        let (across, down) = (corners.map(\.x), corners.map(\.y))
        guard let left = across.min(), let right = across.max(), let top = down.min(), let bottom = down.max(), left < right, top < bottom
        else { return nil }
        let picture = photo.picture.texture
        let known = max(picture.width, picture.height)
        return Sight(
            area: CGRect(x: left, y: top, width: right - left, height: bottom - top),
            pixels: times * Double(known),
            known: known,
            space: photo.space
        )
    }
}
