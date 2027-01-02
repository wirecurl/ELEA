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

    /// From one mark to the next: a finger feels that it moves, and no humming.
    var stepsPerMark = 5.0

    var isNeutral: Bool { value == neutral }

    /// The value as the user reads it, with its sign where it can be below 0.
    var told: String {
        value.formatted(
            .number.precision(.fractionLength(step < 0.1 ? 2 : step < 1 ? 1 : 0))
                .sign(strategy: range.lowerBound < 0 ? .always(includingZero: false) : .automatic)
        )
    }

    /// The step at a place between two.
    func step(at place: Double) -> Double {
        // Adding 0 takes the sign off a 0 that was rounded from below.
        (place / step).rounded() * step + 0
    }

    var marks: Marks { Marks(range: range, every: step * stepsPerMark, neutral: neutral) }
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
    /// Exposure is in stops, straightening in degrees, the rest in percent.
    private var step: Double {
        switch self {
        case .exposure: 0.05
        case .straighten: 0.1
        default: 1
        }
    }

    private var track: [Color] {
        switch self {
        case .temperature: [Palette.cold, Palette.uncoloured, Palette.warm]
        case .tint: [Palette.green, Palette.uncoloured, Palette.magenta]
        default: []
        }
    }

    func dial(at value: Double) -> Dial {
        let scale = scaleOf(amount: self)
        let range = scale.least...scale.greatest
        var dial = Dial(name: name, value: value, range: range, step: step, neutral: scale.neutral, track: track)
        // One for each degree, as on the ruler.
        if self == .straighten { dial.stepsPerMark = 10 }
        return dial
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
        case .straighten: .editStraighten
        case .vertical: .editPerspectiveVertical
        case .horizontal: .editPerspectiveHorizontal
        }
    }
}

extension ColourPart {
    var name: LocalizedStringResource {
        switch self {
        case .hue: .editHue
        case .saturation: .editSaturation
        case .luminance: .editLuminance
        }
    }
}
