import CoreGraphics
import EleaEngine
import Foundation
import Metal
import Testing

@testable import Elea

/// The graphics chip against the core, which draws as the server does.
nonisolated struct DevelopTests {
    private let developer: Developer

    init() throws { developer = try Developer() }

    @Test(arguments: SampleSettings.all)
    func drawsAnEditAsTheCoreDoes(_ sample: SampleSettings) async throws {
        for isWide in [false, true] {
            let negative = Negative.of(picture: sample.needsPlaces ? .scene : .colours, isWide: isWide)
            let drawn = try await developer.picture(of: sample.scene(of: negative, by: developer))
            let gap = try Gap(between: drawn, and: negative.drawnAs(edit: sample.edit))
            #expect(gap.mean < 0.35 && gap.most <= 3, "\(sample.name)\(isWide ? " wide" : ""): \(gap)")
        }
    }

    @Test(arguments: SampleSettings.masked)
    func `draws masks as the core does`(_ sample: SampleSettings) async throws {
        for (isWide, isLit) in [(false, false), (true, false), (false, true)] {
            var sample = sample
            sample.isLit = isLit
            let photo = Negative.of(picture: .scene, isWide: isWide).taught()
            let negative = isLit ? photo.lit(codes: .scene) : photo
            let drawn = try await developer.picture(of: sample.scene(of: negative, by: developer))
            let core = negative.drawnAs(edit: sample.edit)
            let gap = try Gap(between: drawn, and: core)
            let isClose = gap.most <= 3 || isWide && gap.beyond < 0.0001
            #expect(gap.mean < 0.35 && isClose, "\(sample.name)\(isWide ? " wide" : "")\(isLit ? " lit" : ""): \(gap)")
            sample.masks = []
            #expect(try Gap(between: negative.drawnAs(edit: sample.edit), and: core).mean > 1, "\(sample.name) does something")
        }
    }

    @Test(arguments: SampleSettings.lit)
    func `draws from the light behind a photo as the core does`(_ sample: SampleSettings) async throws {
        for isWide in [false, true] {
            // Of half its size, as the server has it behind a large one.
            let negative = Negative.of(picture: .scene, isWide: isWide).lit(codes: Picture.scene.halved)
            let drawn = try await developer.picture(of: sample.scene(of: negative, by: developer))
            let core = negative.drawnAs(edit: sample.edit)
            let gap = try Gap(between: drawn, and: core)
            // At the edge of sRGB a step of Display P3, which a hair decides, is up to seven of a channel.
            let isClose = gap.most <= 3 || isWide && gap.beyond < 0.0001
            #expect(gap.mean < 0.35 && isClose, "\(sample.name)\(isWide ? " wide" : ""): \(gap)")
            guard !sample.adjustments.isEmpty else { continue }
            var plain = sample
            plain.isLit = false
            #expect(try Gap(between: negative.drawnAs(edit: plain.edit), and: core).mean > 1, "\(sample.name) is another from the picture")
        }
    }

    @Test func `beside a smaller picture there is nothing`() async throws {
        let scene = try await SampleSettings(name: "plain", adjustments: "")
            .scene(of: Negative.of(picture: .colours, isWide: false), by: developer)
        let drawn = try developer.picture(
            of: scene,
            at: scene.filling(CGRect(x: 20, y: 0, width: 60, height: 80)),
            100,
            80
        )
        #expect(drawn.opacity(x: 19, y: 40) == 0 && drawn.opacity(x: 80, y: 40) == 0)
        #expect(drawn.opacity(x: 20, y: 40) == 255 && drawn.opacity(x: 79, y: 40) == 255)
    }
}

/// The whole photo below its crop, against what the core leaves of it.
nonisolated struct SpreadPhotoTests {
    private static let lies = [
        #""mirrored":false,"quarterTurns":0,"straighten":0,"crop":{"left":0.25,"top":0.2,"width":0.5,"height":0.6}"#,
        #""mirrored":true,"quarterTurns":1,"straighten":0,"crop":{"left":0.1,"top":0.2,"width":0.5,"height":0.6}"#,
        #""mirrored":false,"quarterTurns":0,"straighten":8,"crop":{"left":0.2,"top":0.2,"width":0.6,"height":0.6}"#,
        #""mirrored":true,"quarterTurns":3,"straighten":-20,"crop":{"left":0.3,"top":0.3,"width":0.4,"height":0.4}"#,
        #""mirrored":false,"quarterTurns":0,"straighten":3,"crop":{"left":0.3,"top":0.3,"width":0.4,"height":0.4},"perspective":{"vertical":40,"horizontal":-20}"#,
    ]
    private static let adjustments = #""exposure":0.5,"vignette":{"amount":-60,"midpoint":30,"feather":60,"roundness":-40}"#

    private let developer: Developer
    private let negative = Negative.of(picture: .scene, isWide: false)

    init() throws { developer = try Developer() }

    private func spread(_ sample: SampleSettings) -> SpreadPhoto {
        let crop = sample.edit.crop(width: 720, height: 540)
        // Each pixel of the frame is one of the stage, a little to the right and down.
        let lie = CropLie(scale: 1, middle: .zero).keeping(CGPoint(x: 10, y: 20), with: crop.crop)
        return SpreadPhoto(crop: crop, lie: lie)
    }

    private func drawn(_ spread: SpreadPhoto, of sample: SampleSettings, _ width: Int, _ height: Int) async throws -> Picture {
        let scene = try await sample.scene(of: negative, by: developer)
        let size = CGSize(width: width, height: height)
        return try developer.picture(of: spread.scene(of: scene), at: spread.place(on: size, density: 1), width, height)
    }

    @Test(arguments: lies)
    func `what is below the crop is what it leaves`(_ geometry: String) async throws {
        let sample = SampleSettings(name: "spread", adjustments: Self.adjustments, geometry: geometry)
        let spread = spread(sample)
        let crop = spread.lie.rect(of: spread.crop.crop)
        let all = try await drawn(spread, of: sample, 800, 800)
        let closed = try await developer.picture(of: sample.scene(of: negative, by: developer))
        let same = try Gap(between: all.part(crop), and: closed)
        #expect(same.mean < 0.05 && same.most <= 3, "\(same)")
        let gap = try Gap(between: closed, and: negative.drawnAs(edit: sample.edit))
        // Between the pixels of a turned photo each goes its own way.
        #expect(gap.mean < 0.8, "\(gap)")
    }

    @Test func `beside the photo there is nothing`() async throws {
        let sample = SampleSettings(name: "turned", adjustments: "", geometry: Self.lies[3])
        let all = try await drawn(spread(sample), of: sample, 800, 800)
        #expect(all.opacity(x: 12, y: 22) == 0 && all.opacity(x: 280, y: 380) == 255)
        // Upright it fills its frame, and no more.
        let upright = SampleSettings(name: "upright", adjustments: "")
        let whole = try await drawn(spread(upright), of: upright, 800, 800)
        #expect(whole.opacity(x: 10, y: 20) == 255 && whole.opacity(x: 729, y: 559) == 255)
        #expect(whole.opacity(x: 9, y: 20) == 0 && whole.opacity(x: 730, y: 559) == 0 && whole.opacity(x: 10, y: 560) == 0)
    }

    @Test func `a swing ends where the photo is, and begins where it was`() async throws {
        let (before, after) = (
            SampleSettings(name: "before", adjustments: ""), SampleSettings(name: "after", adjustments: "", geometry: turned)
        )
        let middle = CGPoint(x: 400, y: 400)
        func spread(_ sample: SampleSettings, _ swing: Swing) -> SpreadPhoto {
            SpreadPhoto(crop: sample.edit.crop(width: 720, height: 540), lie: CropLie(scale: 1, middle: middle), swing: swing)
        }
        let old = try await drawn(spread(before, .none), of: before, 800, 800)
        let begun = try await drawn(spread(after, Swing(degrees: -90)), of: after, 800, 800)
        #expect(try Gap(between: old, and: begun).mean < 0.5)
        let mirrored = try await drawn(spread(before, Swing(across: -1)), of: before, 800, 800)
        #expect(try Gap(between: old, and: mirrored).mean > 5)
    }

    private let turned = #""mirrored":false,"quarterTurns":1,"straighten":0,"crop":{"left":0,"top":0,"width":1,"height":1}"#
}

nonisolated private extension Picture {
    func opacity(x: Int, y: Int) -> UInt8 { pixels[(y * Int(width) + x) * 4 + 3] }

    func part(_ rectangle: CGRect) -> Picture {
        let (left, top) = (Int(rectangle.minX.rounded()), Int(rectangle.minY.rounded()))
        let (across, down) = (Int(rectangle.width.rounded()), Int(rectangle.height.rounded()))
        var part = Data(capacity: across * down * 4)
        for row in top..<(top + down) { part.append(pixels[((row * Int(width) + left) * 4)..<((row * Int(width) + left + across) * 4)]) }
        return Picture(width: UInt32(across), height: UInt32(down), pixels: part, version: 0, standsIn: false)
    }
}
