import CoreGraphics
import Foundation
import Testing

@testable import Elea

@MainActor
struct StageFingersTests {
    private final class Log: StageTouches, Stroke {
        var told: [String] = []
        var hasStroke = true
        var takesTaps = false
        var takesAll = false

        func stroke(at point: CGPoint) -> Stroke? {
            told.append("stroke \(Int(point.x))")
            return hasStroke ? self : nil
        }
        func hold(_ isHeld: Bool) { told.append(isHeld ? "hold" : "lift") }
        func tap(at point: CGPoint) -> Bool {
            told.append("tap \(Int(point.x))")
            return takesTaps
        }
        func doubleTap(at point: CGPoint) { told.append("double tap \(Int(point.x))") }
        func pinch(_ pinch: Pinch) { told.append("pinch") }
        func begin(at point: CGPoint) { told.append("begin \(Int(point.x))") }
        func move(to point: CGPoint, isSure: Bool) { told.append("move \(Int(point.x))" + (isSure ? "" : "?")) }
        func end() { told.append("end") }
        func cancel() { told.append("cancel") }
    }

    private let log = Log()

    private func fingers() -> StageFingers { StageFingers(log, at: CGPoint(x: 100, y: 100), time: 10) }

    private func at(_ x: CGFloat) -> CGPoint { CGPoint(x: x, y: 100) }

    @Test func `a finger that goes on is a stroke from where it landed`() {
        let fingers = fingers()
        fingers.move(to: at(107), of: 1, at: 10.05)
        #expect(log.told.isEmpty)
        fingers.move(to: at(109), of: 1, at: 10.1)
        fingers.move(to: at(120), of: 1, at: 10.39)
        fingers.move(to: at(130), of: 1, at: 10.41)
        fingers.leave(isLost: false)
        #expect(log.told == ["stroke 100", "begin 109", "move 109?", "move 120?", "move 130", "end"])
        #expect(fingers.patience(at: 10.5) == nil, "it does not hold the photo any more")
    }

    @Test func `a finger holds the photo once it has lain still, not while it still creeps`() throws {
        let fingers = fingers()
        #expect(try #require(fingers.patience(at: 10.1)) > 0.14)
        fingers.move(to: at(101.5), of: 1, at: 10.2)
        #expect(fingers.patience(at: 10.25) == 0, "that is still lying still")
        fingers.move(to: at(104), of: 1, at: 10.24)
        #expect(try #require(fingers.patience(at: 10.25)) > 0.23)
        fingers.lieStill()
        fingers.move(to: at(300), of: 1, at: 11)
        fingers.leave(isLost: false)
        #expect(log.told == ["hold", "lift"], "then it is no stroke, however far it goes")
    }

    @Test func `a finger that does something wherever it is need not lie still, and may`() {
        log.takesAll = true
        let fingers = fingers()
        #expect(fingers.patience(at: 10) == nil && fingers.patience(at: 20) == nil)
        fingers.move(to: at(140), of: 1, at: 20)
        fingers.leave(isLost: false)
        #expect(log.told == ["stroke 100", "begin 140", "move 140?", "end"])
    }

    @Test func `a finger that only touches taps, unless another one comes or it is lost`() {
        let once = fingers()
        once.move(to: at(104), of: 1, at: 10.1)
        once.leave(isLost: false)
        #expect(log.told == ["tap 100"])
        fingers().leave(isLost: true)
        let two = fingers()
        two.move(to: at(100), of: 2, at: 10.1)
        two.leave(isLost: false)
        #expect(log.told == ["tap 100"])
    }

    @Test func `a second finger takes a stroke back that has just begun, and only ends a longer one`() {
        for (time, end) in [(10.2, "cancel"), (10.6, "end")] {
            log.told = []
            let fingers = fingers()
            fingers.move(to: at(120), of: 1, at: 10.1)
            fingers.move(to: at(121), of: 2, at: time)
            fingers.move(to: at(160), of: 2, at: time + 0.1)
            fingers.move(to: at(180), of: 1, at: time + 0.2)
            fingers.leave(isLost: false)
            #expect(log.told == ["stroke 100", "begin 120", "move 120?", end], "and the rest is none")
        }
    }

    @Test func `two fingers from the start and a second one on a held photo turn nothing`() {
        let both = fingers()
        both.move(to: at(100), of: 2, at: 10.01)
        both.move(to: at(150), of: 2, at: 10.2)
        #expect(log.told.isEmpty && both.patience(at: 10.3) == nil)
        let held = fingers()
        held.lieStill()
        held.move(to: at(100), of: 2, at: 11)
        #expect(log.told == ["hold", "lift"])
    }

    @Test func `what the system takes away is lost`() {
        let fingers = fingers()
        fingers.move(to: at(120), of: 1, at: 10.1)
        fingers.leave(isLost: true)
        fingers.leave(isLost: true)
        #expect(log.told.last == "cancel" && log.told.count { $0 == "cancel" } == 1)
    }

    @Test func `where there is nothing to turn a finger still does not hold the photo`() {
        log.hasStroke = false
        let fingers = fingers()
        fingers.move(to: at(150), of: 1, at: 10.1)
        #expect(log.told == ["stroke 100"] && fingers.patience(at: 10.2) == nil)
    }

    /// Two taps, the second one so much later and further to the right. What came of them both, and of the last one.
    private func taps(after pause: TimeInterval, by way: CGFloat) -> ([String], StageFingers.Tap?) {
        log.told = []
        let first = fingers().leave(isLost: false)
        let second = StageFingers(log, at: at(100 + way), time: 10 + pause, after: first).leave(isLost: false)
        return (log.told, second)
    }

    @Test func `two taps close together are a double tap, which is not the first of another`() {
        let (told, left) = taps(after: 0.3, by: 20)
        #expect(told == ["tap 100", "tap 120", "double tap 120"] && left == nil)
        for (pause, way) in [(0.6, 20.0), (0.3, 60.0)] {
            let (told, left) = taps(after: pause, by: way)
            #expect(told.count == 2 && left?.point == at(100 + way), "it may be the first of two itself")
        }
    }

    @Test func `a tap that did something is not the first of two`() {
        log.takesTaps = true
        let (told, left) = taps(after: 0.3, by: 0)
        #expect(told == ["tap 100", "tap 100"] && left == nil)
    }

    @Test func `a swipe, a held finger and one that is lost are not the first of two`() {
        let swipe = fingers()
        swipe.move(to: at(120), of: 1, at: 10.1)
        #expect(swipe.leave(isLost: false) == nil)
        let held = fingers()
        held.lieStill()
        #expect(held.leave(isLost: false) == nil)
        #expect(fingers().leave(isLost: true) == nil)
    }
}
