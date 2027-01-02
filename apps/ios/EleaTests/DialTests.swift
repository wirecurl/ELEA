import EleaEngine
import Foundation
import SwiftUI
import Testing

@testable import Elea

@MainActor
struct DialTests {
    private let percent = Marks(range: -100...100, every: 5, neutral: 0)

    @Test func `a mark is felt when it is reached or passed, from either side`() {
        for (from, to) in [(4.0, 5.0), (6, 5), (9, 11), (-9, -11)] { #expect(percent.tick(from: from, to: to) == .mark, "\(from) \(to)") }
        for (from, to) in [(5.0, 6.0), (-5, -4), (6, 9), (5, 5)] { #expect(percent.tick(from: from, to: to) == nil, "\(from) \(to)") }
    }

    @Test func `many marks at once are one, the stronger if that is among them`() {
        #expect(percent.tick(from: 3, to: 88) == .mark)
        for (from, to) in [(-60.0, 60.0), (1, 0), (-1, 1)] { #expect(percent.tick(from: from, to: to) == .stop, "\(from) \(to)") }
        #expect(percent.tick(from: 0, to: -4) == nil, "off again")
        #expect(percent.tick(from: 0, to: -7) == .mark, "only what lies on the way")
    }

    @Test func `an end is felt once, when it is reached`() {
        #expect(percent.tick(from: 97, to: 100) == .stop && percent.tick(from: -40, to: -100) == .stop)
        #expect(percent.tick(from: 100, to: 100) == nil && percent.tick(from: 100, to: 99) == nil)
    }

    @Test func `what is neutral may lie anywhere`() {
        let strength = Dial(name: .lookStrength, value: 0, range: 0...100, neutral: 100).marks
        #expect(strength.tick(from: 98, to: 100) == .stop && strength.tick(from: 100, to: 98) == nil)
        #expect(strength.tick(from: 3, to: 0) == .stop && strength.tick(from: 41, to: 40) == .mark)
        let between = Marks(range: 0...10, every: 5, neutral: 2)
        #expect(between.tick(from: 3, to: 1) == .stop && between.tick(from: 2, to: 3) == nil)
    }

    @Test func `steps that add up to a mark only by rounding are on it`() {
        let exposure = Amount.exposure.dial(at: 0)
        let places = (-100...100).map { exposure.step(at: Double($0) * 0.05) }
        let felt = zip(places, places.dropFirst()).map { exposure.marks.tick(from: $0, to: $1) }
        #expect(felt.count { $0 == .mark } == 38, "every quarter of a stop")
        #expect(felt.indices.filter { felt[$0] == .stop } == [99, 199], "the middle and the end")
        let sums = Marks(range: 0...10, every: 0.3, neutral: 0)
        #expect(sums.tick(from: 0.2, to: 0.1 + 0.2) == .mark)
        #expect(sums.tick(from: 0.1 + 0.2, to: 0.3) == nil && sums.tick(from: 0.3, to: 0.1 + 0.2) == nil)
    }

    @Test func `the marks are those of the core`() {
        let hue = Amount.tone(tone: .all, part: .hue).dial(at: 0).marks
        #expect(hue.tick(from: 14, to: 15) == .mark && hue.tick(from: 5, to: 14) == nil)
        let radius = Amount.sharpnessRadius.dial(at: 1).marks
        #expect(radius.tick(from: 1.4, to: 1.5) == .mark && radius.tick(from: 1.5, to: 1.9) == nil)
        #expect(radius.tick(from: 0.9, to: 1) == .stop, "where it changes nothing")
        let degrees = Amount.straighten.dial(at: 0).marks
        #expect(degrees.tick(from: 1.9, to: 2) == .mark && degrees.tick(from: 2, to: 2.9) == nil)
    }

    @Test func `a number is told in its steps and with its sign`() {
        func told(_ amount: Amount, _ place: Double) -> String { amount.dial(at: amount.dial(at: 0).step(at: place)).told }
        let point = Locale.current.decimalSeparator ?? "."
        #expect(told(.exposure, 0.333) == "+0\(point)35" && told(.exposure, -1) == "-1\(point)00" && told(.exposure, 0.01) == "0\(point)00")
        #expect(told(.contrast, 12.4) == "+12" && told(.contrast, -0.4) == "0" && told(.contrast, -3) == "-3")
        #expect(told(.evenLight, 40) == "40", "it does not go below 0")
        #expect(told(.sharpnessRadius, 1.23) == "1\(point)2", "in pixels")
    }

    @Test func `each number has a slider of its own that begins where it changes nothing`() {
        let all = EditPart.allAmounts
        #expect(Set(all).count == all.count && all.count == 22 + 8 * 3 + 4 * 3 + 2 + 7)
        let named = EditPart.allCases.flatMap(\.amounts)
        #expect(Set(named.map { String(localized: $0.dial(at: 0).name) }).count == named.count)
        for amount in all {
            let neutral = scaleOf(amount: amount).neutral
            let dial = amount.dial(at: neutral)
            #expect(dial.isNeutral && dial.range.contains(neutral), "\(amount)")
            #expect(dial.step(at: dial.range.upperBound) == dial.range.upperBound, "\(amount)")
        }
        #expect(Amount.exposure.dial(at: 0).range == -5...5 && Amount.evenLight.dial(at: 0).range == 0...100)
    }

    @Test func `a slider for a colour shows what it makes of it`() {
        #expect(Amount.contrast.track(hue: 0).isEmpty)
        let (red, orange, magenta) = (ColourRange.red.colour, ColourRange.orange.colour, ColourRange.magenta.colour)
        #expect(Amount.range(range: .red, part: .hue).track(hue: 0) == [magenta, red, orange], "the wheel has no end")
        #expect(Amount.range(range: .magenta, part: .hue).track(hue: 0) == [ColourRange.purple.colour, magenta, red])
        #expect(Amount.range(range: .red, part: .saturation).track(hue: 90) == [Palette.uncoloured, red])
        #expect(Amount.tone(tone: .all, part: .saturation).track(hue: 30) == [Palette.uncoloured, orange])
        #expect(Amount.tone(tone: .all, part: .hue).track(hue: 0).count == 7)
    }
}
