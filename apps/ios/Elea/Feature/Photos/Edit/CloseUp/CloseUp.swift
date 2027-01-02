import EleaEngine
import Foundation
import UIKit

/// The pixels of a part of a photo, as they are in its file but for its spots and eyes.
nonisolated struct CloseUpPixels: Sendable {
    let cut: Cut
    /// The same in pixels.
    let part: PixelArea
    /// What there is of them: as much around the part as it takes to refine that.
    let ground: CloseUpGround
    let retouch: Retouch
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
        ground.pixels(part: area, refinement: refinement, scale: scale)
    }

    /// On this ground.
    func with(_ ground: CloseUpGround, _ retouch: Retouch) -> Self {
        Self(cut: cut, part: part, ground: ground, retouch: retouch, size: size, fileSize: fileSize, space: space)
    }
}

/// Reads parts of the photo of an editor without the light and colour of its edit.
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
        let (width, height) = (UInt32(size.width), UInt32(size.height))
        let part = PixelArea(around: cut.area, of: size)
        let retouch = editor.retouch()
        guard let told = neededToRefine(part: part, width: width, height: height, scale: 1 / Double(cut.every)),
            let pixels = file.pixels(of: told, every: cut.every, in: space),
            let plain = closeUpGround(read: ReadPixels(area: told, pixels: pixels), width: width, height: height),
            let ground = plain.retouched(retouch, from: file, every: cut.every, in: space)
        else { return nil }
        return CloseUpPixels(
            cut: cut,
            part: part,
            ground: ground,
            retouch: retouch,
            size: size,
            fileSize: file.size,
            space: sight.space
        )
    }

    /// The same with these spots and eyes. Nil if the file is not to be had any more.
    func retouched(_ pixels: CloseUpPixels, _ retouch: Retouch) async -> CloseUpPixels? {
        guard let file = await file(), let space = pixels.space.named else { return nil }
        return pixels.ground.retouched(retouch, from: file, every: pixels.cut.every, in: space).map { pixels.with($0, retouch) }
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

nonisolated extension CloseUpGround {
    /// With these spots and eyes. What they show of the rest of the photo is read.
    fileprivate func retouched(_ retouch: Retouch, from file: PhotoFile, every: Int, in space: CGColorSpace) -> CloseUpGround? {
        var others: [ReadPixels] = []
        for area in needed(retouch: retouch) {
            guard let pixels = file.pixels(of: area, every: every, in: space) else { return nil }
            others.append(ReadPixels(area: area, pixels: pixels))
        }
        return retouched(retouch: retouch, others: others)
    }
}

/// Has what the screen shows of an enlarged photo read from its file, once its picture has too few pixels for that.
final class CloseUp {
    /// How long fingers have to rest before it is read, and how long it stays for a photo that is whole again.
    private static let rest = Duration.milliseconds(120)
    private static let stays = Duration.seconds(10)

    private let editor: PhotoEditor
    private let reader: CloseUpReader
    private let onRead: (CloseUpPixels?) async -> Void
    private var has: CloseUpPixels?
    private var reading: Task<Void, Never>?
    private var retouching: Task<Void, Never>?
    private var warnings: Task<Void, Never>?

    init(of editor: PhotoEditor, onRead: @escaping (CloseUpPixels?) async -> Void) {
        self.editor = editor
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

    /// To be told of every change of the edit: what was read gets its spots and eyes, and shows those it has until then.
    func followRetouch() {
        guard retouching == nil, let has, !has.retouch.isSame(other: editor.retouch()) else { return }
        retouching = Task { [weak self] in await self?.retouch() }
    }

    private func retouch() async {
        defer { retouching = nil }
        while let has, !Task.isCancelled {
            let retouch = editor.retouch()
            if has.retouch.isSame(other: retouch) { return }
            let other = await reader.retouched(has, retouch)
            // Another part may have been read meanwhile.
            guard has.ground === self.has?.ground else { continue }
            guard let other else { return await letGo() }
            self.has = other
            await onRead(other)
        }
    }

    func close() {
        reading?.cancel()
        retouching?.cancel()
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
        followRetouch()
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
