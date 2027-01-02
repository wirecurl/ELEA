import EleaEngine
import Metal
import Testing

@testable import Elea

@MainActor
struct EditPreviewTests {
    private let developer: Developer
    private let editor: FakeEditor
    private let preview: EditPreview

    init() throws {
        developer = try Developer()
        editor = FakeEditor(Self.edit(1), on: Negative.of(picture: .scene, isWide: false))
        preview = EditPreview(of: editor, by: developer)
    }

    private static func edit(_ exposure: Double, _ further: String = "") -> SampleEdit {
        SampleSettings(name: "light", adjustments: "\"exposure\":\(exposure)\(further)").edit
    }

    private func settled(_ isTrue: () -> Bool) async throws {
        for _ in 0..<500 where !isTrue() { try await Task.sleep(for: .milliseconds(10)) }
        #expect(isTrue())
    }

    @Test
    func drawsCoarselyAtOnceAndFinelyWhenNothingMoves() async throws {
        preview.changed()
        #expect(editor.now.drawn.isEmpty, "there is no stage yet")
        preview.stage = PixelSize(width: 360, height: 360)
        try await settled { editor.now.drawn == [.coarse, .fine] && preview.scene?.look.development.table.size == 65 }
        #expect(preview.scene?.place(on: preview.stage) == PixelPlace(left: 0, top: 45, size: PixelSize(width: 360, height: 270)))
    }

    @Test
    func leavesOutWhatChangesAgainBeforeItIsDrawn() async throws {
        preview.stage = PixelSize(width: 360, height: 360)
        for step in 1...200 {
            editor.change { $0.edit = Self.edit(Double(step) / 100) }
            preview.changed()
            if step % 20 == 0 { try await Task.sleep(for: .milliseconds(5)) }
        }
        try await settled { editor.now.drawn.last == .fine && preview.scene?.look.development.exposure == 2 }
        #expect(editor.now.drawn.count < 40)
        #expect(editor.now.negatives == 1, "the photo is the same all along")
    }

    @Test
    func keepsUpWithASliderThatMovesMoreSlowlyThanItDraws() async throws {
        preview.stage = PixelSize(width: 360, height: 360)
        try await settled { editor.now.drawn == [.coarse, .fine] }
        for step in 1...30 {
            editor.change { $0.edit = Self.edit(Double(step) / 100) }
            preview.changed()
            try await Task.sleep(for: .milliseconds(40))
        }
        #expect(editor.now.drawn.count { $0 == .coarse } > 20, "each change shows before the next one")
        try await settled { editor.now.drawn.last == .fine }
    }

    @Test
    func comparesWithThePhotoWithoutLightAndColour() async throws {
        preview.stage = PixelSize(width: 360, height: 360)
        try await settled { editor.now.drawn == [.coarse, .fine] }
        preview.isPlain = true
        try await settled { preview.scene?.look.development.exposure == 0 }
        preview.isPlain = false
        try await settled { preview.scene?.look.development.exposure == 1 }
    }

    @Test
    func findsOutWhatIsWhereOnlyForWhatNeedsIt() async throws {
        preview.stage = PixelSize(width: 360, height: 360)
        try await settled { preview.scene != nil }
        #expect(preview.scene?.photo.light == nil && preview.scene?.photo.areas == nil)
        editor.change { $0.edit = Self.edit(1, #","evenLight":40,"clarity":20,"grain":{"amount":50}"#) }
        preview.changed()
        try await settled { preview.scene?.photo.light != nil && preview.scene?.photo.areas != nil }
        let grain = try #require(preview.scene?.grain?.texture)
        #expect((grain.width, grain.height) == (360, 270), "as large as it shows")
        preview.stage = PixelSize(width: 720, height: 720)
        try await settled { preview.scene?.grain?.texture.width == 720 }
    }

    @Test
    func keepsTheLightBehindAPhotoThatIsSharpened() async throws {
        let lit = Negative.of(picture: .scene, isWide: false).lit(codes: .colours)
        editor.change { $0.negative = lit }
        preview.stage = PixelSize(width: 360, height: 360)
        try await settled { preview.scene != nil }
        #expect(preview.scene?.photo.codes == nil, "nothing asks for other light")
        editor.change { $0.edit = SampleSettings(name: "warm", adjustments: #""temperature":40"#, isLit: true).edit }
        preview.changed()
        try await settled { preview.scene?.photo.codes?.texture.width == 512 }
        let codes = preview.scene?.photo.codes?.texture
        editor.change { $0.needsNegative = true }
        preview.changed()
        try await settled { editor.now.negatives == 2 && preview.scene?.look.development.table.size == 65 }
        #expect(codes != nil && preview.scene?.photo.codes?.texture === codes)
        let spot = #"{"radius":0.03,"pieces":[{"points":[[0.5,0.4]],"from":[0.2,0.2]}]}"#
        let retouched = lit.retouchedAs(edit: SampleSettings(name: "spot", adjustments: "", spots: [spot]).edit)
        editor.change { ($0.negative, $0.needsRetouch) = (retouched, true) }
        preview.changed()
        try await settled { editor.now.negatives == 3 && preview.scene?.photo.codes.map { $0.texture !== codes } == true }
        editor.change { $0.negative = retouched.lit(codes: .scene) }
        preview.changed()
        try await settled { preview.scene?.photo.codes?.texture.width == 720 }
    }

    @Test
    func takesOnlyTheMasksAnewThatAreElsewhere() async throws {
        func edit(_ exposure: Double, _ across: Double) -> SampleEdit {
            let place = #""radii":[0.2,0.2],"angle":0,"feather":50},"adjustments":{"exposure":1}}"#
            let masks = [0.2, across].map { #"{"circle":{"centre":[\#($0),0.4],"# + place }
            return SampleSettings(name: "masked", adjustments: #""exposure":\#(exposure)"#, masks: masks).edit
        }
        var covers: [ObjectIdentifier?] { (preview.scene?.look.layers ?? []).map { $0.cover.map { ObjectIdentifier($0.texture) } } }
        editor.change { $0.edit = edit(0, 0.6) }
        preview.stage = PixelSize(width: 360, height: 360)
        try await settled { covers.count == 2 }
        let first = covers
        editor.change { $0.edit = edit(1, 0.7) }
        preview.changed()
        try await settled { preview.scene?.look.development.exposure == 1 }
        #expect(covers[0] == first[0] && covers[1] != first[1])
        preview.isPlain = true
        try await settled { covers.isEmpty }
        preview.isPlain = false
        try await settled { covers.count == 2 }
        #expect(covers[0] == first[0], "they are kept for that")
    }

    @Test
    func takesTheEdgesOfASubjectOnceForAllItsMasks() async throws {
        func edit(_ exposure: Int) -> SampleEdit {
            let masks = ["a", "a", "b"].map { #"{"subject":{"map":"\#(String(repeating: $0, count: 64))"},"adjustments":{"exposure":1}}"# }
            return SampleSettings(name: "masked", adjustments: #""exposure":\#(exposure)"#, masks: masks).edit
        }
        var edges: [ObjectIdentifier?] { (preview.scene?.look.edges ?? []).map { $0.map { ObjectIdentifier($0.texture) } } }
        editor.change {
            $0.negative = Negative.of(picture: .scene, isWide: false).taught(); $0.edit = edit(0)
        }
        preview.stage = PixelSize(width: 360, height: 360)
        try await settled { edges.count == 2 }
        let first = edges
        #expect(preview.scene?.look.layers.map(\.subject) == [0, 0, 1])
        editor.change { $0.edit = edit(1) }
        preview.changed()
        try await settled { preview.scene?.look.development.exposure == 1 }
        #expect(edges == first)
    }

    @Test
    func takesThePhotoAnewWhenTheEditAsksForAnother() async throws {
        preview.stage = PixelSize(width: 360, height: 360)
        try await settled { editor.now.drawn == [.coarse, .fine] }
        editor.change {
            $0.negative = Negative.of(picture: .colours, isWide: false)
            $0.needsNegative = true
        }
        preview.changed()
        try await settled { preview.scene?.photo.picture.texture.width == 512 }
        #expect(editor.now.negatives == 2)
    }

    @Test
    func getsAllColoursAsSoonAsTheServerHasThem() async throws {
        preview.stage = PixelSize(width: 360, height: 360)
        try await settled { preview.scene != nil }
        editor.change {
            $0.widenings = [.making, .widened]
            $0.negative = Negative.of(picture: .scene, isWide: true)
        }
        await preview.widen()
        try await settled { preview.scene?.photo.space == .displayP3 }
        #expect(editor.now.widenings.isEmpty)
        await preview.widen()
        #expect(editor.now.negatives == 2, "there is nothing more to get")
    }

    @Test
    func drawsNothingOnceItIsClosed() async throws {
        preview.stage = PixelSize(width: 360, height: 360)
        preview.close()
        try await Task.sleep(for: .milliseconds(300))
        #expect(preview.scene == nil)
    }
}
