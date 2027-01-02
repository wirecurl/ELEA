import EleaEngine
import Testing
import UIKit

@testable import Elea

@MainActor
struct FullScreenTests {
    private let phone = CGSize(width: 750, height: 402)

    private func side(_ ratio: CGFloat, isWide: Bool = false, textScale: CGFloat = 1) -> CGFloat {
        FullScreenSide.width(beside: ratio, in: phone, isWide: isWide, textScale: textScale)
    }

    @Test func `the photo gets the height of the screen, and the controls what that leaves`() {
        #expect(side(1.1) == 750 - 66 - 402 * 1.1)
        #expect(side(1.5) == 196, "names and values need as much")
        #expect(side(0.5) == 375, "no more than half of the page")
        #expect(side(1.1, isWide: true) == 264)
    }

    @Test func `large text has more room, within limits`() {
        #expect(side(1.5, textScale: 1.2) == 196 * 1.2)
        #expect(side(1.5, textScale: 3) == 196 * 1.4)
        #expect(side(1.5, textScale: 0.8) == 196)
    }

    @Test func `a phone is turned back once it was held across`() {
        var held = HeldPhone()
        // Upright all along, across, half the way back, flat, upside down and upright.
        let ways = [(0, -1), (-0.98, -0.1), (-0.7, -0.7), (0.05, -0.1), (0, 1), (0.1, -0.95)]
        #expect(ways.map { held.isBack(x: $0.0, y: $0.1) } == [false, false, false, false, false, true])
    }

    @Test func `it goes back to how the phone is held, or else to how it was`() {
        #expect(ScreenTurn.way(of: .landscapeLeft, before: .portrait) == .landscape)
        #expect(ScreenTurn.way(of: .portrait, before: .landscapeLeft) == .portrait)
        for untold in [UIDeviceOrientation.faceUp, .unknown, .portraitUpsideDown] {
            #expect(ScreenTurn.way(of: untold, before: .portrait) == .portrait)
            #expect(ScreenTurn.way(of: untold, before: .landscapeRight) == .landscape)
        }
    }

    @Test func `a finger tells when it begins to turn something, and whether it changed that`() {
        final class Still: Stroke {
            func begin(at point: CGPoint) {}
            func move(to point: CGPoint, isSure: Bool) {}
            func end() {}
            func cancel() {}
        }
        var (value, told) = (1.0, [Turning]())
        func stroke() -> ToldStroke { ToldStroke(Still(), value: { value }, onTurn: { told.append($0) }) }
        let first = stroke()
        first.begin(at: .zero)
        #expect(told == [.begun])
        value = 2
        first.end()
        let second = stroke()
        second.begin(at: .zero)
        second.end()
        let third = stroke()
        third.begin(at: .zero)
        value = 3
        third.cancel()
        #expect(told == [.begun, .done(isChanged: true), .begun, .done(isChanged: false), .begun, .done(isChanged: false)])
    }
}
