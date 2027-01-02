import CoreGraphics
import EleaEngine
import Testing

@testable import Elea

@MainActor
struct CropFingersTests {
    private final class Hands: CropHands {
        var grip: CropGrip?
        var done: [String] = []

        func grip(at point: CGPoint) -> CropGrip? { grip }
        func begin() { done.append("begin") }
        func grab() { done.append("grab") }
        func drag(_ grip: CropGrip, by distance: CGSize) { done.append("drag \(Int(distance.width)) \(Int(distance.height))") }
        func takeBack() { done.append("back") }
        func letGo() { done.append("let go") }
        func pinch(at point: CGPoint, by distance: CGSize, factor: Double) {
            done.append("pinch \(Int(point.x)) \(Int(point.y)) by \(Int(distance.width)) \(Int(distance.height)) x\(factor)")
        }
        func end() { done.append("end") }
    }

    private let hands = Hands()

    @Test func `one finger drags a side by all of its way, once it is no tap any more`() {
        hands.grip = CropGrip(across: 1, down: 0)
        let fingers = CropFingers(hands, 1, at: CGPoint(x: 100, y: 50))
        fingers.move(to: [1: CGPoint(x: 105, y: 50)], at: 0)
        #expect(hands.done == ["begin"])
        fingers.move(to: [1: CGPoint(x: 90, y: 50)], at: 0)
        fingers.move(to: [1: CGPoint(x: 99, y: 52)], at: 0)
        fingers.end()
        #expect(hands.done == ["begin", "grab", "drag -10 0", "drag -1 2", "end"])
    }

    @Test func `elsewhere it moves the photo step by step`() {
        let fingers = CropFingers(hands, 1, at: .zero)
        fingers.move(to: [1: CGPoint(x: 20, y: 0)], at: 0)
        fingers.move(to: [1: CGPoint(x: 25, y: 5)], at: 0)
        fingers.end()
        #expect(hands.done == ["begin", "pinch 20 0 by 20 0 x1.0", "pinch 25 5 by 5 5 x1.0", "end"])
    }

    @Test func `two fingers enlarge the photo around their middle and move it`() {
        let fingers = CropFingers(hands, 1, at: CGPoint(x: 100, y: 100))
        // One that lands changes nothing yet.
        fingers.move(to: [1: CGPoint(x: 100, y: 100), 2: CGPoint(x: 200, y: 100)], at: 0)
        fingers.move(to: [1: CGPoint(x: 60, y: 110), 2: CGPoint(x: 260, y: 110)], at: 0)
        #expect(hands.done == ["begin", "pinch 150 100 by 10 10 x2.0"])
        // The one that stays does nothing any more, as it lifts a moment later.
        fingers.move(to: [1: CGPoint(x: 60, y: 110)], at: 0)
        fingers.move(to: [1: CGPoint(x: 90, y: 110)], at: 0)
        fingers.end()
        #expect(hands.done.count == 3 && hands.done.last == "end")
    }

    /// A side is dragged from 0.1 s on, and a second finger lands.
    private func dragged(until landing: Double) -> CropFingers<Int> {
        hands.grip = CropGrip(across: -1, down: -1)
        let fingers = CropFingers(hands, 1, at: .zero)
        fingers.move(to: [1: CGPoint(x: 20, y: 0)], at: 0.1)
        fingers.move(to: [1: CGPoint(x: 20, y: 0), 2: CGPoint(x: 120, y: 0)], at: landing)
        fingers.move(to: [1: CGPoint(x: 20, y: 0), 2: CGPoint(x: 220, y: 0)], at: landing + 5)
        return fingers
    }

    @Test func `what the first of two fingers that land together did at a side is taken back`() {
        dragged(until: 0.39).end()
        #expect(hands.done == ["begin", "grab", "drag 20 0", "back", "pinch 70 0 by 50 0 x2.0", "end"])
    }

    @Test func `what a finger dragged for longer stays when another one lands`() {
        let fingers = dragged(until: 0.41)
        #expect(hands.done == ["begin", "grab", "drag 20 0", "let go", "pinch 70 0 by 50 0 x2.0"])
        fingers.move(to: [1: CGPoint(x: 90, y: 0)], at: 6)
        #expect(hands.done.count == 5, "the side is not dragged on")
    }

    @Test func `fingers in the same place do not enlarge without end`() {
        let fingers = CropFingers(hands, 1, at: .zero)
        fingers.move(to: [1: .zero, 2: .zero], at: 0)
        fingers.move(to: [1: .zero, 2: CGPoint(x: 10, y: 0)], at: 0)
        fingers.move(to: [1: .zero, 2: .zero], at: 0)
        #expect(hands.done == ["begin", "pinch 0 0 by 5 0 x1.0", "pinch 5 0 by -5 0 x1.0"])
    }

    @Test func `a finger finds sides and corners from outside and inside, and leaves the middle of a narrow crop`() {
        let box = CGRect(x: 100, y: 100, width: 200, height: 60)
        func grip(_ x: CGFloat, _ y: CGFloat) -> [Int8]? {
            CropGrip.at(CGPoint(x: x, y: y), of: box, reach: 28).map { [$0.across, $0.down] }
        }
        #expect(grip(75, 130) == [-1, 0] && grip(125, 130) == [-1, 0] && grip(325, 75) == [1, -1] && grip(200, 185) == [0, 1])
        #expect(grip(200, 130) == nil && grip(200, 121) == nil && grip(200, 119) == [0, -1], "a third of 60 is 20")
        #expect(grip(71, 130) == nil && grip(200, 189) == nil && grip(0, 0) == nil)
    }
}
