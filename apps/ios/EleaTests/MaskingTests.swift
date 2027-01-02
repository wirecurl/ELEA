import CoreGraphics
import EleaEngine
import Foundation
import SwiftUI
import Testing

@testable import Elea

@MainActor
struct MaskingTests {
    private let editor = FakeEditor()
    private let desk: EditDesk
    private let masking: Masking
    private let place = CGRect(x: 0, y: 0, width: 400, height: 200)

    init() throws {
        desk = EditDesk(editor, session: Session(device: "") { _ in throw Problem.Unreachable }, developer: try Developer(), side: 2)
        masking = Masking(desk)
    }

    private func stroke(_ grip: MaskGrip) throws -> MaskStroke {
        let shape = MaskShape(try #require(masking.outline), in: place)
        return MaskStroke(masking, try #require(shape.handles.first { $0.grip == grip }), in: place)
    }

    @Test func `a new mask is chosen and shows where it is, each in a step of its own`() {
        #expect(masking.index == nil && masking.grip == nil && masking.outline == nil && masking.wished == nil)
        masking.add(.gradient)
        masking.add(.circle)
        #expect(masking.index == 1 && masking.showsArea && editor.now.drags == 2)
        #expect(masking.parts.prefix(2) == [.range, .feather] && masking.part == .amount(.exposure))
        masking.choose(0)
        #expect(masking.parts == [.range] + MaskPart.amounts && masking.mask?.kind == .gradient)
    }

    @Test func `no more masks are made than there can be`() {
        editor.change { $0.mostMasks = 1 }
        masking.add(.circle)
        masking.showArea(false)
        #expect(desk.masks.limit == .masks(most: 1))
        masking.duplicate()
        masking.add(.gradient)
        #expect(masking.all.count == 1 && masking.index == 0 && !masking.showsArea)
    }

    @Test func `a copy is chosen, and after a mask is gone the one before it`() {
        masking.add(.gradient)
        masking.add(.circle)
        masking.choose(0)
        masking.duplicate()
        #expect(masking.index == 2 && masking.mask?.kind == .gradient)
        masking.choose(1)
        masking.invert()
        #expect(masking.mask?.isInverted == true)
        masking.remove()
        #expect(masking.index == 0 && masking.all.map(\.kind) == [.gradient, .gradient])
        masking.remove()
        masking.remove()
        masking.remove()
        #expect(masking.index == nil)
    }

    @Test func `a mask that somebody undoes leaves its place to the last one`() {
        masking.add(.circle)
        masking.add(.gradient)
        editor.change { $0.masks.removeLast() }
        desk.undo()
        #expect(masking.index == 0 && masking.mask?.kind == .circle)
    }

    @Test func `while light and colour change neither area nor lines are in the way`() throws {
        masking.add(.circle)
        #expect(masking.wished != nil && masking.showsLines)
        let grip = try #require(masking.grip)
        grip.onChange(0.5)
        #expect(grip.value() == 0.5 && masking.wished == nil && !masking.showsLines)
        grip.onLetGo()
        #expect(masking.showsLines && !masking.showsArea)
        #expect(editor.now.masks[0].state.amounts == [.exposure: 0.5] && editor.now.amounts.isEmpty)
    }

    @Test func `where it is shows while its edge changes, and then as before`() throws {
        masking.add(.circle)
        masking.showArea(false)
        masking.choose(.feather)
        let grip = try #require(masking.grip(of: .feather))
        #expect(grip.dial.isNeutral && grip.dial.range == 0...100)
        let takeBack = grip.remember()
        grip.onChange(20)
        #expect(grip.value() == 20 && masking.wished?.index == 0 && masking.showsLines)
        takeBack()
        #expect(grip.value() == 50 && masking.wished == nil && !masking.showsArea)
        grip.onChange(0)
        grip.reset()
        #expect(grip.value() == 50 && masking.wished == nil)
    }

    @Test func `a finger drags what it holds by the way it goes`() throws {
        masking.add(.circle)
        masking.showArea(false)
        let drags = editor.now.drags
        let stroke = try stroke(.middle)
        // It landed some way from the handle.
        stroke.begin(at: CGPoint(x: 210, y: 90))
        stroke.move(to: CGPoint(x: 250, y: 90), isSure: false)
        #expect(masking.wished != nil)
        stroke.move(to: CGPoint(x: 290, y: 70), isSure: true)
        stroke.end()
        #expect(editor.now.reshapes == ["middle to 0.6 0.5", "middle to 0.7 0.4"] && editor.now.drags == drags + 1)
        #expect(masking.wished == nil)
    }

    @Test func `a second finger takes the drag back, and what is undone below one is not dragged on`() throws {
        masking.add(.circle)
        var stroke = try stroke(.middle)
        stroke.begin(at: .zero)
        stroke.move(to: CGPoint(x: 40, y: 0), isSure: false)
        stroke.cancel()
        #expect(masking.outline?.handles[0].at == MaskPoint(x: 0.5, y: 0.5))

        stroke = try self.stroke(.middle)
        stroke.begin(at: .zero)
        editor.change { $0.masks = [] }
        desk.undo()
        stroke.move(to: CGPoint(x: 80, y: 0), isSure: true)
        #expect(editor.now.reshapes == ["middle to 0.6 0.5", "back"])
    }

    @Test func `over the photo a finger takes what is there of a mask, and elsewhere turns its number`() {
        let zoom = StageZoom(desk)
        zoom.size = CGSize(width: 400, height: 300)
        func touched(_ x: CGFloat, _ y: CGFloat) -> Stroke? {
            let touches = EditTouches(
                desk: desk,
                tools: PhotoTools(desk),
                masking: masking,
                search: nil,
                grip: masking.grip,
                zoom: zoom,
                onTurn: { _ in },
                motion: nil
            )
            return touches.stroke(at: CGPoint(x: x, y: y))
        }
        #expect(touched(200, 150) == nil)
        masking.add(.circle)
        #expect(touched(200, 150) is MaskStroke && (touched(20, 20) as? ToldStroke)?.stroke is DialStroke)
        zoom.follow(Pinch(centre: CGPoint(x: 400, y: 150), distance: .zero, factor: 2))
        #expect(touched(0, 150) is MaskStroke && (touched(100, 150) as? ToldStroke)?.stroke is DialStroke, "it went to the left")
        desk.preview.isPlain = true
        #expect(!(touched(0, 150) is MaskStroke), "what does not show is not held")
    }

    @Test func `further shapes show beside the first, which may be none that has lines`() {
        editor.change { $0.masks = [.init(.circle, shapes: 3), .init(.brush, shapes: 2)] }
        desk.undo()
        #expect(masking.outline != nil && masking.otherOutlines.count == 2)
        masking.choose(1)
        #expect(masking.outline == nil && masking.otherOutlines.isEmpty && masking.parts == [.range] + MaskPart.amounts)
        #expect(masking.grip != nil)
    }

    @Test func `to compare the photo shows without anything over it`() {
        masking.add(.circle)
        desk.preview.isPlain = true
        #expect(masking.wished == nil && !masking.showsLines)
    }

    @Test func `the area is that of the last change, and gone when nobody wants it`() async throws {
        masking.add(.circle)
        masking.follow(masking.wished)
        masking.add(.gradient)
        masking.follow(masking.wished)
        for _ in 0..<200 where masking.area.flatMap(strongest) != 2 { try await Task.sleep(for: .milliseconds(10)) }
        #expect(masking.area.flatMap(strongest) == 2)
        masking.follow(nil)
        #expect(masking.area == nil)
    }

    /// The most there is of a mask in a picture of it.
    private func strongest(_ area: CGImage) -> UInt8? { (area.dataProvider?.data as Data?)?.max() }

    @Test func `no picture comes of an area that is not whole`() {
        #expect(CGImage.covering(MaskArea(width: 2, height: 2, bytes: Data([0, 255]))) == nil)
        #expect(CGImage.covering(MaskArea(width: 0, height: 0, bytes: Data())) == nil)
    }

    @Test func `the area lies over the photo in one colour, as strong as the mask is`() throws {
        let area = try #require(CGImage.covering(MaskArea(width: 2, height: 1, bytes: Data([0, 255]))))
        let drawn = Canvas { context, size in
            var image = context.resolve(Image(decorative: area, scale: 1).renderingMode(.template))
            image.shading = .color(Palette.masked)
            context.draw(image, in: CGRect(origin: .zero, size: size))
        }
        let renderer = ImageRenderer(content: drawn.frame(width: 40, height: 10).background(.black))
        let picture = try #require(renderer.cgImage)
        #expect(colour(of: picture, at: 2)[0] < 10)
        let red = colour(of: picture, at: picture.width - 3)
        #expect((120...140).contains(red[0]) && red[1] < 15 && red[2] < 40)
    }

    private func colour(of picture: CGImage, at x: Int) -> [UInt8] {
        var pixel = [UInt8](repeating: 0, count: 4)
        let space = CGColorSpace(name: CGColorSpace.sRGB) ?? CGColorSpaceCreateDeviceRGB()
        let context = CGContext(
            data: &pixel,
            width: 1,
            height: 1,
            bitsPerComponent: 8,
            bytesPerRow: 4,
            space: space,
            bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue
        )
        context?.draw(picture, in: CGRect(x: -x, y: -picture.height / 2, width: picture.width, height: picture.height))
        return pixel
    }

    @Test func `a server that draws no masks gets none`() throws {
        #expect(desk.parts == EditPart.allCases)
        editor.change { $0.drawsMasks = false }
        let old = EditDesk(editor, session: desk.session, developer: try Developer(), side: 2)
        #expect(old.parts == EditPart.allCases.filter { $0 != .masks })
    }

    @Test func `masks are called by their kind and number`() {
        #expect(FakeEditor.FakeMask(.circle, number: 2).state.name == "\(String(localized: .editMaskCircle)) 2")
        #expect(FakeEditor.FakeMask(.aroundPerson, number: 3).state.name == String(localized: .editMaskAroundPersonName(3)))
    }
}
