import CoreGraphics
import Testing

@testable import Elea

@MainActor
struct DialStrokeTests {
    private final class Edit {
        var value = 0.0
        var drags = 0
        var ticks: [Marks.Tick] = []
    }

    private let edit = Edit()

    /// From one end to the other by 400 points, so that two are one step.
    private func stroke() -> DialStroke {
        let edit = edit
        let grip = DialGrip(
            dial: Dial(name: .editContrast, value: edit.value, range: -100...100),
            value: { edit.value },
            onChange: { edit.value = $0 },
            onLetGo: { edit.drags += 1 },
            remember: {
                let before = edit.value
                return { edit.value = before }
            }
        )
        return DialStroke(grip, across: 400) { edit.ticks.append($0) }
    }

    @Test func `the way to the side turns it, not where the finger is`() {
        let stroke = stroke()
        stroke.begin(at: CGPoint(x: 150, y: 100))
        #expect(edit.value == 0)
        for x in 1...60 { stroke.move(to: CGPoint(x: 150 + x, y: 100), isSure: true) }
        #expect(edit.value == 30 && edit.drags == 0)
        stroke.end()
        #expect(edit.drags == 1)
    }

    @Test func `it goes on from where it was, and back from an end at once`() {
        edit.value = 90
        let stroke = stroke()
        stroke.begin(at: .zero)
        stroke.move(to: CGPoint(x: 500, y: 0), isSure: true)
        #expect(edit.value == 100)
        stroke.move(to: CGPoint(x: 480, y: 0), isSure: true)
        #expect(edit.value == 90)
    }

    @Test func `further up or down it goes in finer steps, without a jump`() {
        let stroke = stroke()
        stroke.begin(at: CGPoint(x: 0, y: 300))
        stroke.move(to: CGPoint(x: 80, y: 300), isSure: true)
        stroke.move(to: CGPoint(x: 80, y: 300 - 112), isSure: true)
        #expect(edit.value == 40)
        stroke.move(to: CGPoint(x: 120, y: 300 - 112), isSure: true)
        #expect(edit.value == 50)
        // Less than a step at a time adds up.
        for part in 1...8 { stroke.move(to: CGPoint(x: 120 + part, y: 300 - 112), isSure: true) }
        #expect(edit.value == 52)
    }

    @Test func `how fine it is grows with the distance, but not without end`() {
        #expect(DialStroke.fineness(at: 0) == 1 && DialStroke.fineness(at: 48) == 1, "a thumb goes in an arc")
        #expect(DialStroke.fineness(at: 112) == 0.5 && DialStroke.fineness(at: 240) == 0.25)
        #expect(DialStroke.fineness(at: 5000) == 0.125)
    }

    @Test func `a finger feels marks, the middle and the ends, once it is sure to be a stroke`() {
        let first = stroke()
        first.begin(at: .zero)
        for x in 1...200 { first.move(to: CGPoint(x: x, y: 0), isSure: true) }
        #expect(edit.ticks.count { $0 == .mark } == 19 && edit.ticks.last == .stop)
        edit.ticks = []
        for x in (0..<200).reversed() { first.move(to: CGPoint(x: x, y: 0), isSure: true) }
        #expect(edit.ticks.last == .stop && edit.value == 0)
        edit.ticks = []
        for x in 1...100 { first.move(to: CGPoint(x: x, y: 0), isSure: false) }
        #expect(edit.ticks.isEmpty && edit.value == 50)
    }

    @Test func `it turns nothing any more once that was undone, and one that was none leaves nothing`() {
        edit.value = 10
        let undone = stroke()
        undone.begin(at: .zero)
        undone.move(to: CGPoint(x: 60, y: 0), isSure: true)
        edit.value = 10
        undone.move(to: CGPoint(x: 120, y: 0), isSure: true)
        #expect(edit.value == 10)
        let none = stroke()
        none.begin(at: .zero)
        none.move(to: CGPoint(x: 60, y: 0), isSure: false)
        none.cancel()
        #expect(edit.value == 10 && edit.drags == 0)
    }

    @Test func `a dial is as far on a small stage as on a hand, and on a wide one no further than that`() {
        for (width, way) in [(100.0, 280.0), (400, 400), (1200, 640)] {
            edit.value = 0
            let grip = DialGrip(
                dial: Dial(name: .editContrast, value: 0, range: -100...100),
                value: { [edit] in edit.value },
                onChange: { [edit] in edit.value = $0 },
                onLetGo: {},
                remember: { {} }
            )
            let stroke = DialStroke(grip, across: width) { _ in }
            stroke.begin(at: .zero)
            stroke.move(to: CGPoint(x: way / 4, y: 0), isSure: true)
            #expect(edit.value == 50, "\(width)")
        }
    }
}
