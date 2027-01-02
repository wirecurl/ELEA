import CoreGraphics
import EleaEngine
import Foundation
import Testing

@testable import Elea

@MainActor
struct MaskRangeTests {
    private let editor = FakeEditor()
    private let desk: EditDesk
    private let masking: Masking

    init() throws {
        desk = EditDesk(editor, session: Session(device: "") { _ in throw Problem.Unreachable }, developer: try Developer(), side: 2)
        masking = Masking(desk)
    }

    private func touches() -> EditTouches {
        let zoom = StageZoom(desk)
        zoom.size = CGSize(width: 400, height: 300)
        return EditTouches(
            desk: desk,
            tools: PhotoTools(desk),
            masking: masking,
            search: nil,
            grip: masking.grip,
            zoom: zoom,
            onTurn: { _ in },
            motion: nil
        )
    }

    /// Before that no point of the stage is one of the photo.
    private func show() async throws {
        desk.preview.stage = PixelSize(width: 400, height: 300)
        for _ in 0..<500 where desk.preview.scene == nil { try await Task.sleep(for: .milliseconds(10)) }
    }

    @Test func `an end goes no further than to the other one and the edge`() {
        var (ends, changes) = (MaskRange(low: 20, high: 60, isInverted: false), 0)
        func move(_ end: RangeGrip.End, to place: Double) {
            RangeGrip(
                range: ends,
                onChange: { (ends.low, ends.high, changes) = ($0, $1, changes + 1) },
                onLetGo: {},
                onClear: {}
            ).move(end, to: place)
        }
        move(.low, to: 70)
        #expect(ends == MaskRange(low: 60, high: 60, isInverted: false))
        move(.low, to: -5)
        move(.high, to: 130)
        #expect(ends == MaskRange(low: 0, high: 100, isInverted: false) && changes == 3)
        move(.high, to: 99.7)
        #expect(changes == 3, "it is there already")
    }

    @Test func `of two ends that lie together a finger takes the one that can go its way`() {
        func grip(_ low: Double, _ high: Double) -> RangeGrip {
            RangeGrip(
                range: MaskRange(low: low, high: high, isInverted: false),
                onChange: { _, _ in },
                onLetGo: {},
                onClear: {}
            )
        }
        #expect(grip(40, 40).end(under: .high, going: -1) == .low && grip(40, 40).end(under: .low, going: 1) == .high)
        #expect(grip(40, 50).end(under: .high, going: -1) == .high && grip(40, 50).end(under: .low, going: 1) == .low)
    }

    @Test func `how bright the photo is where a mask is changes in one step, and shows meanwhile`() {
        masking.add(.gradient)
        masking.showArea(false)
        masking.choose(.range)
        let drags = editor.now.drags
        #expect(masking.range.range == nil && (masking.range.low, masking.range.high) == (0, 100))
        masking.range.move(.low, to: 30)
        masking.range.move(.low, to: 40)
        #expect(masking.range.low == 40 && masking.wished != nil && editor.now.drags == drags)
        masking.range.onLetGo()
        #expect(masking.wished == nil && editor.now.drags == drags + 1)
        masking.invertRange()
        #expect(masking.range.range?.isInverted == true)
        #expect(masking.range.told == String(localized: .editMaskRangeBut(40, 100)))
        masking.range.onClear()
        #expect(masking.range.range == nil && masking.range.told == String(localized: .editMaskRange(0, 100)))
    }

    @Test func `a swipe over the photo turns nothing while the brightness is open`() {
        masking.add(.gradient)
        masking.choose(.range)
        #expect(masking.part == .range && masking.grip == nil)
    }

    @Test func `a tap picks the colour a mask is left in and shows where that is`() async throws {
        try await show()
        masking.add(.gradient)
        masking.showArea(false)
        #expect(!masking.parts.contains(.tolerance))
        masking.pickTint(true)
        #expect(masking.told == String(localized: .editMaskTintAbout))
        #expect(touches().stroke(at: CGPoint(x: 200, y: 150)) == nil, "nothing is dragged meanwhile")
        #expect(touches().tap(at: CGPoint(x: 200, y: 150)))
        #expect(editor.now.tinted == [CGPoint(x: 0.5, y: 0.5)] && editor.now.picked.isEmpty)
        #expect(!masking.picksTint && masking.told == nil && masking.showsArea && masking.part == .tolerance)

        let tolerance = try #require(masking.grip(of: .tolerance))
        #expect(tolerance.value() == 30 && tolerance.dial.range == 0...100)
        tolerance.onChange(55)
        tolerance.onLetGo()
        masking.invertTint()
        #expect(masking.mask?.tint == MaskTint(red: 200, green: 60, blue: 50, tolerance: 55, isInverted: true))
        masking.clearTint()
        #expect(masking.mask?.tint == nil && masking.part == .range && !masking.parts.contains(.tolerance))
    }

    @Test func `where no colour can be taken it says why and waits for another tap`() async throws {
        try await show()
        masking.add(.gradient)
        editor.change { $0.picking = .tooDark }
        masking.pickTint(true)
        #expect(touches().tap(at: CGPoint(x: 200, y: 150)))
        #expect(masking.picksTint && masking.told == String(localized: .editWhiteDark) && masking.mask?.tint == nil)
        #expect(touches().tap(at: CGPoint(x: 200, y: -5)), "beside the photo")
        #expect(editor.now.tinted.count == 1 && masking.picksTint)
    }

    @Test func `another mask, shape or value is not to get the colour`() {
        masking.pickTint(true)
        #expect(!masking.picksTint, "there is none")
        masking.add(.gradient)
        masking.add(.circle)
        masking.pickTint(true)
        masking.choose(0)
        #expect(!masking.picksTint)
        masking.pickTint(true)
        masking.choose(.amount(.contrast))
        #expect(!masking.picksTint)
        masking.pickTint(true)
        masking.beginPainting()
        #expect(!masking.picksTint && masking.told == nil)
    }
}
