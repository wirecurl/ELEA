import CoreGraphics
import EleaEngine
import Foundation
import Testing

@testable import Elea

@MainActor
struct PhotoToolsTests {
    private let editor = FakeEditor()
    private let desk: EditDesk
    private let tools: PhotoTools
    private let place = CGPoint(x: 0.25, y: 0.5)
    private let red = Amount.range(range: .red, part: .saturation)

    init() throws {
        desk = EditDesk(editor, session: Session(device: "") { _ in throw Problem.Unreachable }, developer: try Developer(), side: 2)
        tools = PhotoTools(desk)
    }

    @Test func `a tap takes the white balance once, in a step of its own`() {
        tools.tap(at: place)
        #expect(editor.now.picked.isEmpty && tools.told == nil)
        tools.turn(.white, isOn: true)
        #expect(tools.told == String(localized: .editWhiteAbout))
        tools.tap(at: place)
        #expect(editor.now.picked == [place] && editor.now.drags == 1 && tools.tool == nil)
    }

    @Test func `where there is no white it says why, and can be tapped elsewhere`() {
        tools.turn(.white, isOn: true)
        for (problem, text) in [
            (Picking.tooBright, LocalizedStringResource.editWhiteBright), (.tooDark, .editWhiteDark),
            (.tooColourful, .editWhiteColourful), (.beside, .editWhiteAbout),
        ] {
            editor.change { $0.picking = problem }
            tools.tap(at: place)
            #expect(tools.tool == .white && tools.told == String(localized: text))
        }
        tools.turn(.white, isOn: false)
        tools.turn(.white, isOn: true)
        #expect(tools.problem == nil)
    }

    @Test func `a finger that goes up changes more of the colour it began on, two points for each step`() throws {
        editor.change { ($0.ranges, $0.amounts) = ([.red, .orange], [red: 10]) }
        desk.undo()
        tools.range = .blue
        tools.turn(.ranges, isOn: true)
        var ticks: [Marks.Tick] = []
        let stroke = try #require(tools.stroke(at: place) { ticks.append($0) })
        #expect(tools.range == .red && tools.aimed == [.red, .orange])
        #expect(tools.told == "\(String(localized: .editRangeRed)), \(String(localized: .editRangeOrange))")
        stroke.begin(at: CGPoint(x: 0, y: 100))
        stroke.move(to: CGPoint(x: 90, y: 86), isSure: false)
        #expect(editor.now.amounts[red] == 17 && ticks.isEmpty, "it could still be none")
        stroke.move(to: CGPoint(x: 90, y: 78), isSure: true)
        #expect(editor.now.amounts[red] == 21 && ticks == [.mark])
        stroke.move(to: CGPoint(x: 90, y: 120), isSure: true)
        #expect(editor.now.amounts[red] == 0 && ticks == [.mark, .stop])
        stroke.end()
        #expect(editor.now.drags == 1)
    }

    @Test func `a second finger takes back what the first one began`() throws {
        editor.change { $0.ranges = [.red] }
        tools.turn(.ranges, isOn: true)
        let stroke = try #require(tools.stroke(at: place) { _ in })
        stroke.begin(at: .zero)
        stroke.move(to: CGPoint(x: 0, y: -40), isSure: false)
        stroke.cancel()
        #expect(editor.now.amounts[red] == nil && editor.now.reshapes == ["back"])
    }

    @Test func `what somebody undoes below a finger is not changed on`() throws {
        editor.change { $0.ranges = [.red] }
        tools.turn(.ranges, isOn: true)
        let stroke = try #require(tools.stroke(at: place) { _ in })
        stroke.begin(at: .zero)
        stroke.move(to: CGPoint(x: 0, y: -40), isSure: true)
        editor.change { $0.amounts = [:] }
        desk.undo()
        stroke.move(to: CGPoint(x: 0, y: -60), isSure: true)
        #expect(editor.now.amounts[red] == nil)
    }

    @Test func `a tap only chooses the range, and a grey place has none`() {
        editor.change { $0.ranges = [.aqua] }
        tools.turn(.ranges, isOn: true)
        #expect(tools.told == String(localized: .editAimAbout))
        tools.tap(at: place)
        #expect(tools.range == .aqua && editor.now.amounts.isEmpty && tools.tool == .ranges)
        editor.change { $0.ranges = [] }
        #expect(tools.stroke(at: place) { _ in } == nil)
        #expect(tools.range == .aqua && tools.told == String(localized: .editAimColourless))
        tools.stop()
        #expect(tools.aimed == nil && tools.told == nil)
    }

    @Test func `a point of the stage is a part of the picture in its middle`() async throws {
        let size = CGSize(width: 400, height: 600)
        #expect(desk.preview.part(at: .zero, on: size) == nil, "nothing shows yet")
        desk.preview.stage = PixelSize(width: 1200, height: 1800)
        for _ in 0..<500 where desk.preview.scene == nil { try await Task.sleep(for: .milliseconds(10)) }
        // It is 4 to 3, so 300 points high with 150 above it.
        #expect(desk.preview.part(at: CGPoint(x: 100, y: 375), on: size) == CGPoint(x: 0.25, y: 0.75))
        #expect(desk.preview.part(at: CGPoint(x: 100, y: 149), on: size) == nil)
        #expect(desk.preview.part(at: CGPoint(x: 100, y: 451), on: size) == nil)
        let shown = CGRect(x: -400, y: -300, width: 1600, height: 1200)
        #expect(desk.preview.part(at: CGPoint(x: 400, y: 0), on: size, shown: shown) == CGPoint(x: 0.5, y: 0.25), "enlarged")
        desk.close()
    }

    @Test func `over the photo the tool that is on comes before the chosen number`() {
        desk.preview.stage = PixelSize(width: 0, height: 0)
        let touches = EditTouches(
            desk: desk,
            tools: tools,
            masking: nil,
            search: nil,
            grip: desk.grip(of: .contrast),
            zoom: StageZoom(desk),
            onTurn: { _ in },
            motion: nil
        )
        #expect((touches.stroke(at: .zero) as? ToldStroke)?.stroke is DialStroke)
        tools.turn(.white, isOn: true)
        #expect((touches.stroke(at: .zero) as? ToldStroke)?.stroke is DialStroke, "a swipe is no tap")
        tools.turn(.ranges, isOn: true)
        #expect(touches.stroke(at: .zero) == nil, "beside the photo there is nothing to change")
        #expect(!touches.tap(at: .zero), "nor to tap")
    }
}
