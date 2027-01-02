import EleaEngine
import Foundation
import UIKit

/// The pixels of a part of a photo, as they are in its file.
nonisolated struct CloseUpPixels: Sendable {
    let cut: Cut
    /// The same in pixels.
    let part: PixelArea
    /// What there is of them: as much around the part as it takes to refine that.
    let told: PixelArea
    let pixels: Data
    /// Of the whole photo by every so many of its pixels, and in its file.
    let size: PixelSize
    let fileSize: PixelSize
    let space: ColourSpace

    private var scale: Double { 1 / Double(cut.every) }

    /// 0 to 1 across and down the photo, whose last pixels may be left out.
    func place(of area: PixelArea) -> CGRect {
        let (width, height) = (Double(fileSize.width) * scale, Double(fileSize.height) * scale)
        return CGRect(
            x: Double(area.left) / width,
            y: Double(area.top) / height,
            width: Double(area.width) / width,
            height: Double(area.height) / height
        )
    }

    /// What there is of an area of the photo, 0 to 1.
    func part(in area: CGRect) -> PixelArea? {
        // Up to the middle of the pixels beside it, between which the last one is drawn.
        PixelArea(around: area, of: size, more: 1).common(with: part)
    }

    /// Some of the part with the sharpness and the noise reduction of an edit.
    func refined(_ refinement: Refinement?, _ area: PixelArea) -> Data? {
        guard let refinement else { return pixels(of: area) }
        let (width, height) = (UInt32(size.width), UInt32(size.height))
        guard let needed = neededToRefine(part: area, width: width, height: height, scale: scale) else { return nil }
        // Whole rows, which are in one piece.
        let rows = PixelArea(left: told.left, top: needed.top, right: told.right, bottom: needed.bottom)
        return refinePart(
            refinement: refinement,
            pixels: pixels(of: rows),
            told: rows,
            part: area,
            width: width,
            height: height,
            scale: scale
        )
    }

    private func pixels(of area: PixelArea) -> Data {
        let (row, top) = (told.width * 4, Int(area.top) - Int(told.top))
        if area.width == told.width { return pixels[(top * row)..<((top + area.height) * row)] }
        var some = Data(capacity: area.width * area.height * 4)
        for index in top..<(top + area.height) {
            let start = index * row + (Int(area.left) - Int(told.left)) * 4
            some.append(pixels[start..<(start + area.width * 4)])
        }
        return some
    }
}

/// Reads parts of the photo of an editor without its edit.
actor CloseUpReader {
    /// What part of the memory of the device one may take at most, and how many pixels it has at most: 32 MB.
    private static let share: UInt64 = 256
    private static let mostPixels = 8_000_000
    private static let patience = 20

    nonisolated let most = min(Int(ProcessInfo.processInfo.physicalMemory / share / 4), mostPixels)
    private let editor: PhotoEditor
    private var opening: Task<Data?, Never>?
    private var opened: PhotoFile?
    /// To fetch it again would not help.
    private var isUnreadable = false

    init(_ editor: PhotoEditor) { self.editor = editor }

    /// What is in sight and some more around it. Nil if the file is not to be had now, or has no more pixels than are known.
    func read(_ sight: Sight) async -> CloseUpPixels? {
        guard let file = await file(), !Task.isCancelled, let space = sight.space.named else { return nil }
        let cut = sight.cut(of: file.size, most: most).grown(most: most, in: file.size)
        let size = file.size(every: cut.every)
        guard max(size.width, size.height) > sight.known else { return nil }
        let part = PixelArea(around: cut.area, of: size)
        guard
            let told = neededToRefine(
                part: part,
                width: UInt32(size.width),
                height: UInt32(size.height),
                scale: 1 / Double(cut.every)
            ), let pixels = file.pixels(of: told, every: cut.every, in: space)
        else { return nil }
        return CloseUpPixels(
            cut: cut,
            part: part,
            told: told,
            pixels: pixels,
            size: size,
            fileSize: file.size,
            space: sight.space
        )
    }

    /// The file is read anew when it is needed again.
    func close() { (opening, opened) = (nil, nil) }

    private func file() async -> PhotoFile? {
        if let opened { return opened }
        if isUnreadable { return nil }
        let opening = opening ?? Task { await fetch() }
        self.opening = opening
        let bytes = await opening.value
        // Without the server it is tried again with the next move.
        if self.opening == opening { self.opening = nil }
        if opened == nil, let bytes {
            opened = PhotoFile(bytes)
            isUnreadable = opened == nil
        }
        return opened
    }

    private func fetch() async -> Data? {
        let editor = editor
        for _ in 0..<Self.patience {
            switch try? await blocking({ try editor.unedited(types: PhotoFile.types) }) {
            case .file(let bytes): return bytes
            case .making: guard (try? await Task.sleep(for: .seconds(1))) != nil else { return nil }
            case nil: return nil
            }
        }
        return nil
    }
}

/// Has what the screen shows of an enlarged photo read from its file, once its picture has too few pixels for that.
final class CloseUp {
    /// How long fingers have to rest before it is read, and how long it stays for a photo that is whole again.
    private static let rest = Duration.milliseconds(120)
    private static let stays = Duration.seconds(10)

    private let reader: CloseUpReader
    private let onRead: (CloseUpPixels?) async -> Void
    private var has: CloseUpPixels?
    private var reading: Task<Void, Never>?
    private var warnings: Task<Void, Never>?

    init(of editor: PhotoEditor, onRead: @escaping (CloseUpPixels?) async -> Void) {
        reader = CloseUpReader(editor)
        self.onRead = onRead
        warnings = Task { [weak self] in
            for await _ in NotificationCenter.default.notifications(named: UIApplication.didReceiveMemoryWarningNotification).map({ _ in })
            {
                await self?.letGo()
            }
        }
    }

    /// Nil where the picture is good enough.
    func show(_ sight: Sight?) {
        reading?.cancel()
        reading = Task { [weak self] in await self?.follow(sight) }
    }

    /// Whether what was read has all that is in sight.
    func serves(_ sight: Sight) -> Bool {
        guard let has, has.space == sight.space else { return false }
        return has.cut.serves(sight.cut(of: has.fileSize, most: reader.most))
    }

    func close() {
        reading?.cancel()
        warnings?.cancel()
    }

    private func follow(_ sight: Sight?) async {
        guard let sight else {
            guard (try? await Task.sleep(for: Self.stays)) != nil else { return }
            return await letGo()
        }
        if serves(sight) { return }
        guard (try? await Task.sleep(for: Self.rest)) != nil, let read = await reader.read(sight), !Task.isCancelled else { return }
        has = read
        await onRead(read)
    }

    private func letGo() async {
        await reader.close()
        guard has != nil else { return }
        has = nil
        await onRead(nil)
    }
}

nonisolated extension ColourSpace {
    fileprivate var named: CGColorSpace? {
        switch self {
        case .srgb: CGColorSpace(name: CGColorSpace.sRGB)
        case .displayP3: CGColorSpace(name: CGColorSpace.displayP3)
        }
    }
}
