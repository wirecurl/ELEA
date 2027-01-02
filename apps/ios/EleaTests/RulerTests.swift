import CoreGraphics
import EleaEngine
import Testing

@testable import Elea

@MainActor
struct RulerTests {
    private let dial = Amount.straighten.dial(at: 0)

    @Test func `the ruler goes with the finger, nine points a degree`() {
        #expect(Ruler.value(from: 2, by: 9, along: dial) == 1 && Ruler.value(from: 2, by: -18, along: dial) == 4)
        #expect(abs(Ruler.value(from: 2, by: -1, along: dial) - 2.1) < 1e-9, "in tenths")
    }

    @Test func `almost level is level`() {
        #expect(Ruler.value(from: 1, by: 6, along: dial) == 0 && Ruler.value(from: -1, by: -6, along: dial) == 0)
        #expect(abs(Ruler.value(from: 1, by: 5, along: dial) - 0.4) < 1e-9)
    }

    @Test func `it ends where a photo is turned no further`() {
        #expect(Ruler.value(from: 40, by: -900, along: dial) == 45 && Ruler.value(from: 40, by: 9000, along: dial) == -45)
    }

    @Test func `a finger feels each degree and where it is level`() {
        #expect(dial.marks.tick(from: 1.9, to: 2) == .mark && dial.marks.tick(from: 2, to: 2.5) == nil)
        #expect(dial.marks.tick(from: 0.4, to: 0) == .stop && dial.marks.tick(from: 44.9, to: 45) == .stop)
        #expect(Amount.straighten.dial(at: -2.5).told.hasSuffix("5") && Amount.vertical.dial(at: 30).told == "+30")
    }
}
