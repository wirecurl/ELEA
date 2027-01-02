import CoreGraphics
import EleaEngine
import Foundation
import ImageIO
import UniformTypeIdentifiers

/// The file of a photo, of which only parts are read into pixels: all of it would take 200 MB and more.
nonisolated final class PhotoFile {
    /// The MIME types of what the system reads. It develops a RAW in its own way, so that is not one of them.
    static let types: [String] = (CGImageSourceCopyTypeIdentifiers() as? [String] ?? []).compactMap(UTType.init)
        .filter { !$0.conforms(to: .rawImage) }.flatMap { $0.tags[.mimeType] ?? [] }

    /// Upright.
    let size: PixelSize
    private let source: CGImageSource
    private let posture: Posture

    init?(_ bytes: Data) {
        guard let source = CGImageSourceCreateWithData(bytes as CFData, [kCGImageSourceShouldCache: false] as CFDictionary),
            let about = CGImageSourceCopyPropertiesAtIndex(source, 0, nil) as? [CFString: Any],
            let width = about[kCGImagePropertyPixelWidth] as? Int, let height = about[kCGImagePropertyPixelHeight] as? Int
        else { return nil }
        self.source = source
        posture = Posture(orientation: about[kCGImagePropertyOrientation] as? Int ?? 1)
        size = posture.swaps ? PixelSize(width: height, height: width) : PixelSize(width: width, height: height)
    }

    /// How many pixels there are by every so many of them.
    func size(every: Int) -> PixelSize { PixelSize(width: max(size.width / every, 1), height: max(size.height / every, 1)) }

    /// The pixels of an area of the upright photo by every so many of them: red, green, blue and a byte that does not count.
    func pixels(of area: PixelArea, every: Int, in space: CGColorSpace) -> Data? {
        let options = [kCGImageSourceShouldCache: false, kCGImageSourceSubsampleFactor: every] as [CFString: Any]
        let (width, height) = (Int(area.right) - Int(area.left), Int(area.bottom) - Int(area.top))
        guard width > 0, height > 0, let image = CGImageSourceCreateImageAtIndex(source, 0, options as CFDictionary),
            let context = CGContext(
                data: nil,
                width: width,
                height: height,
                bitsPerComponent: 8,
                bytesPerRow: width * 4,
                space: space,
                bitmapInfo: CGImageAlphaInfo.noneSkipLast.rawValue
            )
        else { return nil }
        // Not every format is read in fewer pixels.
        let isWhole = image.width == (posture.swaps ? size.height : size.width)
        let times = CGFloat(isWhole ? every : 1)
        let upright = isWhole ? size : size(every: every)
        let wanted = CGRect(x: Int(area.left), y: Int(area.top), width: width, height: height)
            .applying(CGAffineTransform(scaleX: times, y: times))
        guard let part = image.cropping(to: posture.inFile(wanted, of: upright)) else { return nil }
        context.interpolationQuality = times == 1 ? .none : .high
        // From here on down the photo is down, as in what `posture` tells.
        context.concatenate(CGAffineTransform(a: 1, b: 0, c: 0, d: -1, tx: 0, ty: CGFloat(height)))
        context.scaleBy(x: 1 / times, y: 1 / times)
        context.concatenate(posture.turning(CGSize(width: part.width, height: part.height)))
        context.concatenate(CGAffineTransform(a: 1, b: 0, c: 0, d: -1, tx: 0, ty: CGFloat(part.height)))
        context.draw(part, in: CGRect(x: 0, y: 0, width: part.width, height: part.height))
        return context.data.map { Data(bytes: $0, count: width * height * 4) }
    }
}

/// How a camera held a photo: its rows are columns if it `swaps`, and it is then mirrored across and down.
nonisolated struct Posture: Equatable {
    let swaps: Bool
    let across: Bool
    let down: Bool

    /// By the number of the Exif tag for it.
    init(orientation: Int) {
        swaps = (5...8).contains(orientation)
        across = [2, 3, 6, 7].contains(orientation)
        down = [3, 4, 7, 8].contains(orientation)
    }

    /// Where a part of the upright photo of a size is in its file.
    func inFile(_ part: CGRect, of size: PixelSize) -> CGRect {
        let x = across ? CGFloat(size.width) - part.maxX : part.minX
        let y = down ? CGFloat(size.height) - part.maxY : part.minY
        return swaps
            ? CGRect(x: y, y: x, width: part.height, height: part.width) : CGRect(x: x, y: y, width: part.width, height: part.height)
    }

    /// From a point in a part of the file of this size to the one in the upright part.
    func turning(_ size: CGSize) -> CGAffineTransform {
        let (width, height) = swaps ? (size.height, size.width) : (size.width, size.height)
        let turned = swaps ? CGAffineTransform(a: 0, b: 1, c: 1, d: 0, tx: 0, ty: 0) : .identity
        let mirrored = CGAffineTransform(
            a: across ? -1 : 1,
            b: 0,
            c: 0,
            d: down ? -1 : 1,
            tx: across ? width : 0,
            ty: down ? height : 0
        )
        return turned.concatenating(mirrored)
    }
}
