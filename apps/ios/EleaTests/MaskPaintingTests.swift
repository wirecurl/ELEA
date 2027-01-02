import CoreGraphics
import EleaEngine
import Foundation
import Testing

@testable import Elea

@MainActor
struct MaskPaintingTests {
    private let editor = FakeEditor()
    private let desk: EditDesk
    private let masking: Masking
    private let zoom: StageZoom

    init() throws {
        desk = EditDesk(editor, session: Session(device: "") { _ in throw Problem.Unreachable }, developer: try Developer(), side: 2)
        masking = Masking(desk)
        zoom = StageZoom(desk)
        zoom.size = CGSize(width: 400, height: 300)
    }

    private var touches: EditTouches {
        EditTouches(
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

    /// The point of the stage at a part of the photo.
    private func at(_ across: CGFloat, _ down: CGFloat) throws -> CGPoint {
        try #require(zoom.shown).point(at: CGPoint(x: across, y: down))
    }

    private func paint() throws {
        let stroke = try #require(touches.stroke(at: try at(0.2, 0.5)))
        stroke.begin(at: try at(0.3, 0.5))
        stroke.move(to: try at(0.5, 0.5), isSure: true)
        stroke.end()
    }

    @Test func `a stroke begins a mask, which is there once the finger lifts`() throws {
        masking.beginPainting()
        #expect(masking.paints && masking.mask == nil && masking.alone == nil && masking.index == 0)
        #expect(masking.all.map(\.kind) == [.brush] && desk.masks.masks.isEmpty, "its chip is there before it")
        #expect(masking.grip == nil && masking.wished == nil)

        let stroke = try #require(touches.stroke(at: try at(0.2, 0.5)))
        let on = try at(0.3, 0.5)
        stroke.begin(at: on)
        #expect(masking.painted?.finger == on && masking.painted?.radius == 50)
        let first = masking.wished
        stroke.move(to: try at(0.5, 0.5), isSure: true)
        #expect(first != nil && masking.wished != first && desk.masks.masks.isEmpty)
        stroke.end()
        #expect(editor.now.strokes == ["paint 0.0: 20,50 30,50 50,50"] && editor.now.drags == 1)
        #expect(masking.painted == nil && masking.mask?.kind == .brush && masking.paints && masking.showsArea)
        try paint()
        #expect(masking.all.count == 1 && editor.now.strokes.count == 2, "the next one goes on in it")
    }

    @Test func `a tap paints one dab, and a second finger leaves nothing of a stroke`() throws {
        masking.beginPainting()
        let stroke = try #require(touches.stroke(at: try at(0.2, 0.5)))
        stroke.begin(at: try at(0.3, 0.5))
        stroke.cancel()
        #expect(masking.painted == nil && editor.now.strokes.isEmpty && masking.wished == nil)
        let on = try at(0.2, 0.5)
        #expect(touches.takesAll && touches.tap(at: on))
        #expect(editor.now.strokes == ["paint 0.0: 20,50 20,50"])
        masking.paint(false)
        #expect(!touches.takesAll && !touches.tap(at: on) && masking.grip != nil)
    }

    @Test func `while a finger paints it shows where, without lines, and not where the photo is plain`() throws {
        masking.add(.circle)
        masking.showArea(false)
        #expect(masking.showsLines)
        masking.paint(true)
        #expect(!masking.showsLines && masking.showsArea && masking.grip == nil)
        desk.preview.isPlain = true
        #expect(masking.wished == nil)
    }

    @Test func `when its first stroke is undone the mask begins anew`() throws {
        masking.add(.circle)
        masking.beginPainting()
        try paint()
        #expect(masking.index == 1)
        editor.change { $0.masks.removeLast() }
        desk.undo()
        #expect(masking.index == 1 && masking.mask == nil && masking.paints && masking.all.count == 2)
        try paint()
        #expect(masking.all.map(\.kind) == [.circle, .brush])
        masking.choose(0)
        #expect(!masking.paints && masking.index == 0)
    }

    @Test func `a stroke begins a shape that joins as said, also again after it was undone`() throws {
        masking.add(.gradient)
        masking.beginPainting(joining: .subtract)
        #expect(masking.mask != nil && masking.alone == nil && masking.shape == 1)
        #expect(masking.shapes.map(\.joining) == [nil, .subtract] && desk.masks.masks[0].shapes.count == 1)
        try paint()
        #expect(editor.now.strokes == ["paint 0.1: 20,50 30,50 50,50"] && masking.alone?.joining == .subtract)
        editor.change { $0.masks[0].state.shapes.removeLast() }
        desk.undo()
        #expect(masking.shape == 1 && masking.shapes.count == 2 && masking.paints)
        masking.paint(false)
        #expect(masking.shape == 0 && masking.shapes.count == 1 && !masking.paints)
        try paint(nothingAt: 0.05)
    }

    /// Where no finger paints, and nothing of the mask is, a finger turns its number.
    private func paint(nothingAt place: CGFloat) throws {
        let on = try at(place, 0.02)
        #expect((touches.stroke(at: on) as? ToldStroke)?.stroke is DialStroke)
    }

    @Test func `no stroke begins what there is no room for`() throws {
        editor.change { ($0.mostMasks, $0.mostShapes) = (1, 1) }
        masking.add(.circle)
        masking.beginPainting()
        #expect(!masking.paints && masking.index == 0)
        masking.beginPainting(joining: .add)
        #expect(!masking.paints && masking.shapes.count == 1)
        masking.paint(true)
        editor.change { $0.takesStroke = false }
        let on = try at(0.2, 0.5)
        #expect(touches.stroke(at: on) == nil && touches.tap(at: on) && editor.now.strokes.isEmpty)
    }

    @Test func `the brush changes without a step of the edit, and its ring shows meanwhile`() {
        masking.beginPainting()
        let drags = editor.now.drags
        let takeBack = masking.size.remember()
        masking.size.onChange(80)
        #expect(
            masking.isSizing && masking.size.value() == 80 && masking.reach(at: .zero, in: CGRect(x: 0, y: 0, width: 1, height: 1)) == 80
        )
        takeBack()
        #expect(!masking.isSizing && masking.size.dial.isNeutral)
        masking.softness.onChange(10)
        masking.softness.onLetGo()
        #expect(!masking.isSizing && masking.brush.softness == 10 && editor.now.drags == drags)
        masking.erase(true)
        #expect(masking.brush.erases)
        masking.beginPainting()
        #expect(!masking.brush.erases, "there is nothing to erase yet")
    }

    @Test func `shapes are added, joined, inverted and removed`() {
        masking.add(.circle, joining: .add)
        #expect(masking.all.isEmpty, "there is no mask to add to")
        masking.add(.gradient)
        masking.add(.circle, joining: .within)
        #expect(masking.shape == 1 && masking.alone?.joining == .within && masking.parts.contains(.feather))
        masking.join(.add)
        masking.invertShape()
        #expect(masking.alone?.joining == .add && masking.alone?.isAround == true && masking.mask?.isInverted == false)
        masking.grip(of: .feather)?.onChange(10)
        #expect(editor.now.masks[0].state.shapes[1].circle?.feather == 10)
        masking.choose(shape: 0)
        #expect(!masking.parts.contains(.feather) && masking.outline?.isClosed == false && masking.otherOutlines.map(\.isClosed) == [true])
        masking.removeShape()
        #expect(masking.shapes.count == 2, "the first one goes with its mask")
        masking.choose(shape: 1)
        masking.removeShape()
        #expect(masking.shapes.count == 1 && masking.shape == 0)
    }

    @Test func `another mask begins with its first shape`() {
        masking.add(.gradient)
        masking.add(.circle, joining: .add)
        masking.add(.circle)
        masking.choose(0)
        #expect(masking.shape == 0)
        masking.choose(shape: 1)
        masking.choose(0)
        #expect(masking.shape == 1, "it is chosen already")
    }

    @Test func `where the brush was shows until the mask itself does`() async throws {
        masking.beginPainting()
        let stroke = try #require(touches.stroke(at: try at(0.2, 0.5)))
        stroke.begin(at: try at(0.3, 0.5))
        masking.follow(masking.wished)
        for _ in 0..<200 where strongest != 200 { try await Task.sleep(for: .milliseconds(10)) }
        #expect(strongest == 200)
        stroke.end()
        masking.follow(masking.wished)
        #expect(strongest == 200)
        for _ in 0..<200 where strongest != 1 { try await Task.sleep(for: .milliseconds(10)) }
        #expect(strongest == 1)
    }

    /// The most there is of the mask in what shows of it.
    private var strongest: UInt8? { (masking.area?.dataProvider?.data as Data?)?.max() }

    @Test func `a shape says what it does, what it is and whether that is all around it`() {
        var shape = FakeEditor.FakeMask.shape(.circle, joining: .subtract)
        shape.number = 2
        let circle = String(localized: .editMaskName(String(localized: .editMaskCircle), 2))
        #expect(shape.name == circle && shape.told == String(localized: .editShapeName(String(localized: .editShapeSubtract), circle)))
        (shape.joining, shape.isAround) = (nil, true)
        #expect(shape.told == String(localized: .editShapeAround(circle)))
    }
}
