import EleaEngine
import SwiftUI

/// A number of the edit that is set by going along a line.
struct Dial: Equatable {
    let name: LocalizedStringResource
    let value: Double
    let range: ClosedRange<Double>
    var step = 1.0
    /// Where it goes when it is set back.
    var neutral = 0.0
    /// What the places along it stand for; without any it shows how far it is from 0.
    var track: [Color] = []

    /// From one mark that a finger feels to the next.
    var mark = 5.0

    var isNeutral: Bool { value == neutral }

    /// The value as the user reads it, with its sign where it can be below 0.
    var told: String {
        value.formatted(
            .number.precision(.fractionLength(step < 0.1 ? 2 : step < 1 ? 1 : 0))
                .sign(strategy: range.lowerBound < 0 ? .always(includingZero: false) : .automatic)
        )
    }

    /// What a chip says that opens its slider. The value of the open one stands above, and here would move the others while
    /// it changes.
    func chip(isOpen: Bool) -> String { Self.chip(name, told, isPlain: isOpen || isNeutral) }

    static func chip(_ name: LocalizedStringResource, _ told: String, isPlain: Bool) -> String {
        let name = String(localized: name)
        return isPlain ? name : "\(name) \(told)"
    }

    /// The step at a place between two.
    func step(at place: Double) -> Double {
        // Adding 0 takes the sign off a 0 that was rounded from below.
        (place / step).rounded() * step + 0
    }

    var marks: Marks { Marks(range: range, every: mark, neutral: neutral) }
}

/// A dial with what it turns.
struct DialGrip {
    let dial: Dial
    /// What it is at by now.
    let value: () -> Double
    /// All until `onLetGo` is one step.
    let onChange: (Double) -> Void
    let onLetGo: () -> Void
    /// Gives what takes back all that was done since.
    let remember: () -> () -> Void

    func reset() {
        onChange(dial.neutral)
        onLetGo()
    }
}

/// What a finger feels along a line: a mark at every so many from 0 on, and stronger the neutral place and the ends.
struct Marks {
    enum Tick {
        case mark, stop
    }

    /// Numbers made of steps such as 0.05 miss their mark by less than this part of the way to the next.
    private static let hair = 1e-6

    private let every: Double
    private let (first, last, rest): (Double, Double, Double)

    init(range: ClosedRange<Double>, every: Double, neutral: Double) {
        self.every = every
        first = Self.place(of: range.lowerBound, every: every)
        last = Self.place(of: range.upperBound, every: every)
        rest = Self.place(of: neutral, every: every)
    }

    /// In marks, and exactly on one that it only misses by rounding.
    private static func place(of value: Double, every: Double) -> Double {
        let place = value / every
        return abs(place.rounded() - place) < hair ? place.rounded() : place
    }

    /// What the way from one number to another feels like: one thing, however many marks it passes.
    func tick(from old: Double, to new: Double) -> Tick? {
        let (before, now) = (Self.place(of: old, every: every), Self.place(of: new, every: every))
        if before == now { return nil }
        let passesRest = before != rest && (before < rest) != (now < rest)
        if now == rest || passesRest || now <= first || now >= last { return .stop }
        let reachesMark = now > before ? now.rounded(.down) > before.rounded(.down) : now.rounded(.up) < before.rounded(.up)
        return reachesMark ? .mark : nil
    }
}

extension Marks.Tick {
    var feedback: SensoryFeedback {
        switch self {
        case .mark: .selection
        case .stop: .impact(weight: .medium)
        }
    }
}

extension Amount {
    /// The dial at a value. What a tone is coloured with also depends on its hue, in degrees.
    func dial(at value: Double, hue: Double = 0) -> Dial {
        let scale = scaleOf(amount: self)
        return Dial(
            name: name,
            value: value,
            range: scale.least...scale.greatest,
            step: scale.step,
            neutral: scale.neutral,
            track: track(hue: hue),
            mark: scale.mark
        )
    }

    private var name: LocalizedStringResource {
        switch self {
        case .exposure: .editExposure
        case .contrast: .editContrast
        case .highlights: .editHighlights
        case .shadows: .editShadows
        case .whites: .editWhites
        case .blacks: .editBlacks
        case .evenLight: .editEvenLight
        case .temperature: .editTemperature
        case .tint: .editTint
        case .vibrance: .editVibrance
        case .saturation: .editSaturation
        case .range(_, let part), .tone(_, let part): part.name
        case .balance: .editBalance
        case .blending: .editBlending
        case .texture: .editTexture
        case .clarity: .editClarity
        case .dehaze: .editDehaze
        case .sharpness: .editSharpness
        case .sharpnessRadius: .editSharpnessRadius
        case .sharpnessProtection: .editSharpnessProtection
        case .noise: .editNoise
        case .colourNoise: .editNoiseColour
        case .vignette: .editVignette
        case .vignetteMidpoint: .editVignetteMidpoint
        case .vignetteFeather: .editVignetteFeather
        case .vignetteRoundness: .editVignetteRoundness
        case .grain: .editGrain
        case .grainSize: .editGrainSize
        case .grainRoughness: .editGrainRoughness
        case .straighten: .editStraighten
        case .vertical: .editPerspectiveVertical
        case .horizontal: .editPerspectiveHorizontal
        }
    }
}
