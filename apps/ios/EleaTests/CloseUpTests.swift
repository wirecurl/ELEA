import CoreGraphics
import EleaEngine
import Foundation
import ImageIO
import Testing
import UIKit
import UniformTypeIdentifiers

@testable import Elea

nonisolated struct PhotoFileTests {
    private static let size = PixelSize(width: 720, height: 540)

    /// As the system itself puts it upright.
    fileprivate static func upright(_ file: Data) throws -> Picture {
        let options =
            [
                kCGImageSourceCreateThumbnailFromImageAlways: true, kCGImageSourceCreateThumbnailWithTransform: true,
                kCGImageSourceThumbnailMaxPixelSize: 720,
            ] as [CFString: Any]
        let source = try #require(CGImageSourceCreateWithData(file as CFData, nil))
        return try Picture(of: #require(CGImageSourceCreateThumbnailAtIndex(source, 0, options as CFDictionary)))
    }

    @Test(arguments: 1...8)
    func `a part is upright however the camera was held`(_ orientation: Int) throws {
        let bytes = try Picture.scene.file(orientation: orientation)
        let file = try #require(PhotoFile(bytes))
        #expect(file.size == (orientation < 5 ? Self.size : PixelSize(width: 540, height: 720)))
        let whole = try Self.upright(bytes)
        for area in [PixelArea(left: 31, top: 17, right: 290, bottom: 401), PixelArea(around: .unit, of: file.size)] {
            let part = try #require(file.picture(of: area, every: 1))
            #expect(try Gap(between: part, and: whole.part(area)).most <= 1, "\(area)")
        }
    }

    @Test(arguments: [UTType.tiff, .jpeg, .heic], [1, 6])
    func `every other pixel is where it is among all of them`(_ type: UTType, _ orientation: Int) throws {
        let file = try #require(PhotoFile(Picture.scene.smoothed.file(type, orientation: orientation)))
        let size = file.size(every: 2)
        #expect(size == (orientation == 1 ? PixelSize(width: 360, height: 270) : PixelSize(width: 270, height: 360)))
        let (area, twice) = (
            PixelArea(left: 40, top: 30, right: 240, bottom: 250), PixelArea(left: 80, top: 60, right: 480, bottom: 500)
        )
        let half = try #require(file.picture(of: area, every: 2))
        let all = try #require(file.picture(of: twice, every: 1))
        #expect(try Gap(between: half, and: all.halved).mean < 2.5)
    }

    @Test func `what is no photo is none`() {
        #expect(PhotoFile(Data("not a photo".utf8)) == nil)
        #expect(PhotoFile(Data()) == nil)
    }

    @Test func `asks for what it reads, and leaves a RAW to the server`() {
        #expect(PhotoFile.types.contains("image/jpeg") && PhotoFile.types.contains("image/heic"))
        #expect(!PhotoFile.types.contains { $0.contains("dng") || $0.contains("cr2") || $0.contains("nef") })
    }
}

nonisolated struct CutTests {
    private let size = PixelSize(width: 8000, height: 6000)

    private func sight(_ area: CGRect, pixels: Double) -> Sight { Sight(area: area, pixels: pixels, known: 2048, space: .srgb) }

    @Test(arguments: [(8000.0, 1), (20_000, 1), (4500, 1), (4400, 2), (3000, 2), (2200, 4)])
    func `reads no more pixels than the screen shows`(_ pixels: Double, _ every: Int) {
        let area = CGRect(x: 0.4, y: 0.4, width: 0.1, height: 0.1)
        #expect(sight(area, pixels: pixels).cut(of: size, most: 8_000_000) == Cut(area: area, every: every))
    }

    @Test func `reads fewer where there is no memory for them`() {
        let cut = sight(.unit, pixels: 8000).cut(of: size, most: 8_000_000)
        #expect(cut.every == 4 && cut.pixels(of: size) == 3_000_000)
    }

    @Test func `reads more around it, but nothing beside the photo`() {
        let some = Cut(area: CGRect(x: 0.4, y: 0.4, width: 0.2, height: 0.2), every: 1)
        let grown = some.grown(most: 8_000_000, in: size)
        #expect(abs(grown.area.width - 0.3) < 1e-9 && abs(grown.area.minX - 0.35) < 1e-9)
        #expect(grown.serves(some) && !some.serves(grown))
        let corner = Cut(area: CGRect(x: 0.9, y: 0, width: 0.1, height: 0.1), every: 1).grown(most: 8_000_000, in: size)
        #expect(abs(corner.area.maxX - 1) < 1e-9 && corner.area.minY == 0 && abs(corner.area.width - 0.15) < 1e-9)
        #expect(some.grown(most: 1_920_000, in: size).area.width.isNearly(0.2), "there is no memory for more")
    }

    @Test func `what has too few pixels does not serve`() {
        let (fine, coarse) = (Cut(area: .unit, every: 1), Cut(area: .unit, every: 2))
        #expect(fine.serves(coarse) && !coarse.serves(fine))
    }

    @Test func `an area has all pixels it touches`() {
        let area = PixelArea(around: CGRect(x: 0.101, y: 0.5, width: 0.2, height: 0.5), of: PixelSize(width: 100, height: 50))
        #expect(area == PixelArea(left: 10, top: 25, right: 31, bottom: 50))
        #expect(area.common(with: PixelArea(left: 31, top: 0, right: 90, bottom: 50)) == nil)
    }
}

/// One after the other, as a warning about memory reaches all of them.
@MainActor
@Suite(.serialized)
struct CloseUpTests {
    private static let stage = PixelSize(width: 360, height: 360)
    /// Twice as large as fitting, which shows each pixel of the file as one.
    private static let place = CGRect(x: -100, y: -60, width: 720, height: 540)
    private let editor: FakeEditor
    private let preview: EditPreview
    private let developer: Developer
    private let file: Data

    init() throws {
        file = try Picture.scene.file()
        developer = try Developer()
        editor = FakeEditor(Self.edit, on: .of(picture: Picture.scene.halved, isWide: false))
        preview = EditPreview(of: editor, by: developer)
    }

    private static let edit = SampleSettings(name: "light", adjustments: #""exposure":0.5,"contrast":20"#).edit
    private static let sharp = Refinement(sharpness: 90, radius: 1, protection: 0, noise: 30, colourNoise: 20)

    private func settled(_ isTrue: () -> Bool) async throws {
        for _ in 0..<500 where !isTrue() { try await Task.sleep(for: .milliseconds(10)) }
        #expect(isTrue())
    }

    private func show(_ place: CGRect = place) async throws {
        preview.stage = Self.stage
        try await settled { preview.scene?.look.development.table.size == 65 }
        preview.look(at: place)
    }

    /// Each pixel of the file as one, where it is in sight.
    private func seen(_ picture: (DevelopScene) throws -> Picture) throws -> Picture {
        try picture(#require(preview.scene)).part(PixelArea(left: 100, top: 60, right: 460, bottom: 420))
    }

    private func drawn(_ scene: DevelopScene) throws -> Picture {
        try developer.picture(of: scene, at: scene.filling(CGRect(x: 0, y: 0, width: 720, height: 540)), 720, 540)
    }

    @Test func `an enlarged photo shows the pixels of its file`() async throws {
        editor.change { $0.files = [.file(bytes: file)] }
        try await show()
        try await settled { preview.scene?.closeUp != nil }
        let core = Negative.of(picture: .scene, isWide: false).drawnAs(edit: Self.edit)
        let gap = try Gap(between: seen(drawn), and: core.part(PixelArea(left: 100, top: 60, right: 460, bottom: 420)))
        #expect(gap.mean < 0.35 && gap.most <= 3, "\(gap)")
    }

    /// What changes the light behind the photo, which the edit starts from.
    nonisolated private static let lit = [
        SampleSettings(name: "warm", adjustments: #""temperature":60,"exposure":-1,"process":2"#, isLit: true),
        SampleSettings(
            name: "masked",
            adjustments: #""process":2"#,
            isLit: true,
            masks: [
                #"{"circle":{"centre":[0.4,0.35],"radii":[0.3,0.25],"angle":0,"feather":70},"adjustments":{"temperature":60,"exposure":-1}}"#
            ]
        ),
        SampleSettings(
            name: "subject",
            adjustments: #""process":2"#,
            isLit: true,
            masks: [#"{"subject":{"map":"\#(String(repeating: "a", count: 64))"},"adjustments":{"temperature":60,"exposure":-1}}"#]
        ),
    ]

    @Test(arguments: lit)
    func `its pixels are drawn from the light of the sensor where the edit starts from that`(_ sample: SampleSettings) async throws {
        let codes = Picture.scene.halved
        editor.change {
            $0.edit = sample.edit
            $0.negative = Negative.of(picture: Picture.scene.halved, isWide: false).taught().lit(codes: codes)
            $0.files = [.file(bytes: file)]
        }
        try await show()
        try await settled { preview.scene?.closeUp != nil && preview.scene?.look.development.table.size == 65 }
        #expect(preview.scene?.photo.codes != nil)
        let core = Negative.of(picture: .scene, isWide: false).taught().lit(codes: codes).drawnAs(edit: sample.edit)
        let gap = try Gap(between: seen(drawn), and: core.part(PixelArea(left: 100, top: 60, right: 460, bottom: 420)))
        // The edges of a subject come from the smaller picture here, and from all pixels there.
        #expect(gap.mean < 0.35 && (gap.most <= 3 || gap.most <= 5 && gap.beyond < 0.0005), "\(sample.name): \(gap)")
    }

    /// In sight, and showing what is far from there.
    nonisolated private static let spot = #"{"radius":0.03,"pieces":[{"points":[[0.45,0.35]],"from":[0.45,0.3]}]}"#
    nonisolated private static let eye = #"{"at":[0.35,0.4],"radius":0.05,"least":1.05}"#

    nonisolated private static let retouched = [
        SampleSettings(name: "light", adjustments: #""exposure":0.5"#, spots: [spot], eyes: [eye]),
        SampleSettings(name: "warm", adjustments: #""temperature":60,"exposure":-1,"process":2"#, isLit: true, spots: [spot], eyes: [eye]),
    ]

    @Test(arguments: retouched)
    func `its pixels have the spots and eyes of the edit, and the light behind them the spots`(_ sample: SampleSettings) async throws {
        let codes = Picture.scene.halved
        func negative(_ picture: Picture) -> Negative {
            Negative.of(picture: picture, isWide: false).lit(codes: codes).retouchedAs(edit: sample.edit)
        }
        editor.change {
            $0.edit = sample.edit
            $0.negative = negative(.scene.halved)
            $0.files = [.file(bytes: file)]
        }
        try await show()
        try await settled { preview.scene?.closeUp != nil && preview.scene?.look.development.table.size == 65 }
        let area = PixelArea(left: 100, top: 60, right: 460, bottom: 420)
        let (shown, core) = (try seen(drawn), negative(.scene).drawnAs(edit: sample.edit).part(area))
        #expect(try Gap(between: shown, and: core).mean < 0.35)
        let without = Negative.of(picture: .scene, isWide: false).lit(codes: codes).drawnAs(edit: sample.edit)
        for place in [PixelArea(left: 312, top: 240, right: 336, bottom: 264), PixelArea(left: 232, top: 268, right: 272, bottom: 308)] {
            let inside = PixelArea(
                left: place.left - area.left,
                top: place.top - area.top,
                right: place.right - area.left,
                bottom: place.bottom - area.top
            )
            let near = try Gap(between: shown.part(inside), and: core.part(inside))
            #expect(near.mean < 1, "\(sample.name): \(near)")
            #expect(try Gap(between: without.part(place), and: core.part(inside)).mean > near.mean * 3 + 1, "there is something to see")
        }
    }

    @Test(arguments: [1, 6])
    func `spots lie on the photo as it is displayed`(_ orientation: Int) async throws {
        let bytes = try Picture.scene.file(orientation: orientation)
        let edit = SampleSettings(name: "spots", adjustments: "", spots: [Self.spot], eyes: [Self.eye]).edit
        editor.change {
            $0.edit = edit
            $0.files = [.file(bytes: bytes)]
        }
        let sight = Sight(area: CGRect(x: 0.3, y: 0.3, width: 0.3, height: 0.3), pixels: 720, known: 360, space: .srgb)
        let reader = CloseUpReader(editor)
        let read = try #require(await reader.read(sight))
        #expect(read.part.width < read.size.width && read.part.height < read.size.height)
        let whole = try Negative.of(picture: PhotoFileTests.upright(bytes), isWide: false)
        func gap(_ pixels: CloseUpPixels, _ edit: Negative) throws -> Gap {
            let (data, all) = (try #require(pixels.refined(nil, pixels.part)), edit.picture().part(pixels.part))
            return try Gap(between: Picture(width: all.width, height: all.height, pixels: data, version: 0, standsIn: false), and: all)
        }
        #expect(try gap(read, whole.retouchedAs(edit: edit)).most <= 2)
        let plain = SampleSettings(name: "plain", adjustments: "").edit
        #expect(try gap(#require(await reader.retouched(read, plain.retouch())), whole).most <= 1)
        await reader.close()
        editor.change { $0.files = [] }
        #expect(await reader.retouched(read, plain.retouch()) == nil, "the file is gone")
    }

    @Test func `another spot gets to what was read already`() async throws {
        editor.change { $0.files = [.file(bytes: file)] }
        try await show()
        try await settled { preview.scene?.closeUp != nil }
        let first = try #require(preview.scene?.closeUp?.picture.texture)
        let sample = Self.retouched[0]
        editor.change {
            $0.edit = sample.edit
            $0.negative = Negative.of(picture: .scene.halved, isWide: false).retouchedAs(edit: sample.edit)
            $0.needsRetouch = true
        }
        preview.changed()
        try await settled { preview.scene?.closeUp != nil && preview.scene?.closeUp?.picture.texture !== first }
        try await settled { preview.scene?.look.development.table.size == 65 }
        let core = Negative.of(picture: .scene, isWide: false).retouchedAs(edit: sample.edit).drawnAs(edit: sample.edit)
        let gap = try Gap(between: seen(drawn), and: core.part(PixelArea(left: 100, top: 60, right: 460, bottom: 420)))
        #expect(gap.mean < 0.35, "\(gap)")
        #expect(editor.now.fileRequests == 1 && !editor.now.needsRetouch)
    }

    @Test func `while all of it shows the file is left alone`() async throws {
        editor.change { $0.files = [.making] }
        try await show(CGRect(x: 0, y: 45, width: 360, height: 270))
        try await Task.sleep(for: .milliseconds(300))
        #expect(editor.now.fileRequests == 0)
    }

    @Test func `a photo that has no more pixels is not fetched`() async throws {
        editor.change {
            $0.crop.crop.width = 360
            $0.crop.crop.height = 270
        }
        try await show()
        try await Task.sleep(for: .milliseconds(300))
        #expect(editor.now.fileRequests == 0)
    }

    @Test func `without the file the picture stays, and the next move asks again`() async throws {
        try await show()
        try await settled { editor.now.fileRequests == 1 }
        #expect(preview.scene?.closeUp == nil && preview.problem == nil)
        editor.change { $0.files = [.making, .file(bytes: file)] }
        preview.look(at: Self.place.offsetBy(dx: 5, dy: 0))
        try await settled { preview.scene?.closeUp != nil }
        #expect(editor.now.fileRequests == 3)
    }

    @Test func `a file nobody can read is fetched once`() async throws {
        editor.change { $0.files = [.file(bytes: Data("not a photo".utf8))] }
        try await show()
        try await settled { editor.now.fileRequests == 1 }
        preview.look(at: Self.place.offsetBy(dx: 5, dy: 0))
        try await Task.sleep(for: .milliseconds(400))
        #expect(editor.now.fileRequests == 1 && preview.scene?.closeUp == nil && preview.problem == nil)
    }

    @Test func `a small move needs nothing more, and a long one another part`() async throws {
        editor.change { $0.files = [.file(bytes: file)] }
        // Each pixel of the file as four.
        let place = CGRect(x: -500, y: -400, width: 1440, height: 1080)
        try await show(place)
        try await settled { preview.scene?.closeUp != nil }
        let first = preview.scene?.closeUp?.place
        preview.look(at: place.offsetBy(dx: 20, dy: 10))
        try await Task.sleep(for: .milliseconds(400))
        #expect(preview.scene?.closeUp?.place == first)
        preview.look(at: place.offsetBy(dx: 400, dy: 300))
        try await settled { preview.scene?.closeUp?.place != first }
        #expect(editor.now.fileRequests == 1, "the file is kept")
    }

    @Test func `a slider refines what is in sight and leaves the picture below for later`() async throws {
        editor.change { $0.files = [.file(bytes: file)] }
        let darkroom = Darkroom(editor: editor, developer: developer)
        let pixels = try #require(
            await CloseUpReader(editor).read(
                Sight(
                    area: CGRect(x: 0.25, y: 0.25, width: 0.25, height: 0.25),
                    pixels: 1440,
                    known: 360,
                    space: .srgb
                )
            )
        )
        let sight = Sight(area: CGRect(x: 0.3, y: 0.3, width: 0.1, height: 0.1), pixels: 1440, known: 360, space: .srgb)
        await darkroom.take(pixels)
        _ = try await darkroom.scene(.fine, plain: false, on: Self.stage, sight: sight)
        let before = editor.now.negatives
        editor.change {
            $0.refinement = Self.sharp
            $0.needsNegative = true
        }
        let coarse = try await darkroom.scene(.coarse, plain: false, on: Self.stage, sight: sight)
        #expect(coarse.closeUp?.cut == sight.area && editor.now.negatives == before)
        let fine = try await darkroom.scene(.fine, plain: false, on: Self.stage, sight: sight)
        #expect(fine.closeUp?.cut == pixels.cut.area && editor.now.negatives == before + 1)
        let uncovered = Sight(area: CGRect(x: 0.6, y: 0.6, width: 0.3, height: 0.3), pixels: 1440, known: 360, space: .srgb)
        editor.change { $0.needsNegative = true }
        _ = try await darkroom.scene(.coarse, plain: false, on: Self.stage, sight: uncovered)
        #expect(editor.now.negatives == before + 2, "the picture shows there")
        editor.change { $0.needsRetouch = true }
        _ = try await darkroom.scene(.coarse, plain: false, on: Self.stage, sight: sight)
        #expect(editor.now.negatives == before + 3, "the light behind a close-up gets other spots")
    }

    @Test func `a part is refined as the whole photo is`() async throws {
        editor.change { $0.files = [.file(bytes: file)] }
        let sight = Sight(area: CGRect(x: 0.3, y: 0.3, width: 0.3, height: 0.3), pixels: 720, known: 360, space: .srgb)
        let pixels = try #require(await CloseUpReader(editor).read(sight))
        let whole = PixelArea(around: .unit, of: pixels.size)
        let ground = closeUpGround(read: ReadPixels(area: whole, pixels: Picture.scene.pixels), width: 720, height: 540)
        let all = try #require(ground?.pixels(part: whole, refinement: Self.sharp, scale: 1))
        for area in [pixels.part, try #require(pixels.part(in: sight.area))] {
            let refined = try #require(pixels.refined(Self.sharp, area))
            let expected = Picture(width: 720, height: 540, pixels: all, version: 0, standsIn: false).part(area)
            let some = Picture(width: expected.width, height: expected.height, pixels: refined, version: 0, standsIn: false)
            #expect(try Gap(between: some, and: expected).most == 0)
        }
    }

    @Test func `other colours need other pixels`() async throws {
        editor.change { $0.files = [.file(bytes: file)] }
        try await show()
        try await settled { preview.scene?.closeUp != nil }
        editor.change {
            $0.widenings = [.widened]
            $0.negative = Negative.of(picture: Picture.scene.halved, isWide: true)
        }
        await preview.widen()
        try await settled { preview.scene?.photo.space == .displayP3 && preview.scene?.closeUp == nil }
        preview.look(at: Self.place)
        try await settled { preview.scene?.closeUp != nil }
        #expect(editor.now.fileRequests == 1)
    }

    @Test func `it is let go of when iOS wants memory back, and read again with the next move`() async throws {
        editor.change { $0.files = [.file(bytes: file)] }
        try await show()
        try await settled { preview.scene?.closeUp != nil }
        NotificationCenter.default.post(name: UIApplication.didReceiveMemoryWarningNotification, object: nil)
        try await settled { preview.scene?.closeUp == nil }
        preview.look(at: Self.place.offsetBy(dx: 5, dy: 0))
        try await settled { preview.scene?.closeUp != nil }
        #expect(editor.now.fileRequests == 2)
    }

    @Test func `nothing is read once it is closed`() async throws {
        editor.change { $0.files = [.file(bytes: file)] }
        try await show()
        preview.close()
        try await Task.sleep(for: .milliseconds(400))
        #expect(preview.scene?.closeUp == nil)
    }
}

nonisolated extension CGRect {
    fileprivate static let unit = CGRect(x: 0, y: 0, width: 1, height: 1)
}

nonisolated extension CGFloat {
    fileprivate func isNearly(_ other: CGFloat) -> Bool { abs(self - other) < 1e-9 }
}

nonisolated extension PhotoFile {
    fileprivate func picture(of area: PixelArea, every: Int) -> Picture? {
        guard let space = CGColorSpace(name: CGColorSpace.sRGB) else { return nil }
        return pixels(of: area, every: every, in: space).map {
            Picture(width: UInt32(area.width), height: UInt32(area.height), pixels: $0, version: 0, standsIn: false)
        }
    }
}

nonisolated extension Picture {
    fileprivate init(of image: CGImage) throws {
        let space = try #require(CGColorSpace(name: CGColorSpace.sRGB))
        let (width, height) = (image.width, image.height)
        let context = try #require(
            CGContext(
                data: nil,
                width: width,
                height: height,
                bitsPerComponent: 8,
                bytesPerRow: width * 4,
                space: space,
                bitmapInfo: CGImageAlphaInfo.noneSkipLast.rawValue
            )
        )
        context.draw(image, in: CGRect(x: 0, y: 0, width: width, height: height))
        let pixels = try Data(bytes: #require(context.data), count: width * height * 4)
        self.init(width: UInt32(width), height: UInt32(height), pixels: pixels, version: 0, standsIn: false)
    }

    /// As a camera writes it that was held in this way.
    fileprivate func file(_ type: UTType = .tiff, orientation: Int = 1) throws -> Data {
        let space = try #require(CGColorSpace(name: CGColorSpace.sRGB))
        let provider = try #require(CGDataProvider(data: pixels as CFData))
        let image = try #require(
            CGImage(
                width: Int(width),
                height: Int(height),
                bitsPerComponent: 8,
                bitsPerPixel: 32,
                bytesPerRow: Int(width) * 4,
                space: space,
                bitmapInfo: CGBitmapInfo(rawValue: CGImageAlphaInfo.noneSkipLast.rawValue),
                provider: provider,
                decode: nil,
                shouldInterpolate: false,
                intent: .defaultIntent
            )
        )
        let file = NSMutableData()
        let target = try #require(CGImageDestinationCreateWithData(file, type.identifier as CFString, 1, nil))
        let about = [kCGImagePropertyOrientation: orientation, kCGImageDestinationLossyCompressionQuality: 1] as [CFString: Any]
        CGImageDestinationAddImage(target, image, about as CFDictionary)
        #expect(CGImageDestinationFinalize(target))
        return file as Data
    }

    fileprivate func part(_ area: PixelArea) -> Picture {
        var part = Data(capacity: area.width * area.height * 4)
        for row in Int(area.top)..<Int(area.bottom) {
            part.append(pixels[((row * Int(width) + Int(area.left)) * 4)..<((row * Int(width) + Int(area.right)) * 4)])
        }
        return Picture(width: UInt32(area.width), height: UInt32(area.height), pixels: part, version: 0, standsIn: false)
    }

    /// Each pixel the mean of four.
    var halved: Picture { mean(width: Int(width) / 2, height: Int(height) / 2, step: 2, reach: 2) }

    /// Without what is finer than every other pixel can show.
    fileprivate var smoothed: Picture { mean(width: Int(width), height: Int(height), step: 1, reach: 6) }

    private func mean(width: Int, height: Int, step: Int, reach: Int) -> Picture {
        let all = [UInt8](pixels)
        let (across, down) = (Int(self.width), Int(self.height))
        var some = Data(capacity: width * height * 4)
        for y in 0..<height {
            for x in 0..<width {
                var sum = SIMD4<Int>()
                for (row, column) in (0..<reach).flatMap({ row in (0..<reach).map { (row, $0) } }) {
                    let start = (min(y * step + row, down - 1) * across + min(x * step + column, across - 1)) * 4
                    for channel in 0..<4 { sum[channel] += Int(all[start + channel]) }
                }
                for channel in 0..<4 { some.append(UInt8((sum[channel] + reach * reach / 2) / (reach * reach))) }
            }
        }
        return Picture(width: UInt32(width), height: UInt32(height), pixels: some, version: 0, standsIn: false)
    }
}
