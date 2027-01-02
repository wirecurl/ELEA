import EleaEngine
import SwiftUI

nonisolated extension ColourRange {
    /// In the order of their hues.
    static let all: [Self] = [.red, .orange, .yellow, .green, .aqua, .blue, .purple, .magenta]

    var amounts: [Amount] { ColourPart.all.map { .range(range: self, part: $0) } }

    /// Where it lies on the colour wheel.
    fileprivate var degrees: Double {
        switch self {
        case .red: 0
        case .orange: 30
        case .yellow: 60
        case .green: 120
        case .aqua: 180
        case .blue: 240
        case .purple: 270
        case .magenta: 300
        }
    }

    var colour: Color { Palette.wheel(degrees) }

    /// The hues on both sides of it, and its own between them.
    fileprivate var around: [Color] {
        let index = Self.all.firstIndex(of: self) ?? 0
        return [index + Self.all.count - 1, index, index + 1].map { Self.all[$0 % Self.all.count].colour }
    }
}

nonisolated extension Tone {
    static let all: [Self] = [.shadows, .midtones, .highlights, .all]

    var amounts: [Amount] { ColourPart.all.map { .tone(tone: self, part: $0) } }
}

nonisolated extension ColourPart {
    static let all: [Self] = [.hue, .saturation, .luminance]
}

extension Amount {
    /// What the places along its dial stand for. What a tone is coloured with depends on its hue, in degrees.
    func track(hue: Double) -> [Color] {
        switch self {
        case .temperature: [Palette.cold, Palette.uncoloured, Palette.warm]
        case .tint: [Palette.green, Palette.uncoloured, Palette.magenta]
        case .range(let range, .hue): range.around
        case .range(let range, .saturation): [Palette.uncoloured, range.colour]
        case .range(let range, .luminance): [Palette.dark, range.colour, Palette.light]
        case .tone(_, .hue): stride(from: 0, through: 360, by: 60).map(Palette.wheel)
        case .tone(_, .saturation): [Palette.uncoloured, Palette.wheel(hue)]
        case .tone(_, .luminance): [Palette.dark, Palette.light]
        default: []
        }
    }
}

extension ColourRange {
    var name: LocalizedStringResource {
        switch self {
        case .red: .editRangeRed
        case .orange: .editRangeOrange
        case .yellow: .editRangeYellow
        case .green: .editRangeGreen
        case .aqua: .editRangeAqua
        case .blue: .editRangeBlue
        case .purple: .editRangePurple
        case .magenta: .editRangeMagenta
        }
    }
}

extension Tone {
    var name: LocalizedStringResource {
        switch self {
        case .shadows: .editToneShadows
        case .midtones: .editToneMidtones
        case .highlights: .editToneHighlights
        case .all: .editToneGlobal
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
