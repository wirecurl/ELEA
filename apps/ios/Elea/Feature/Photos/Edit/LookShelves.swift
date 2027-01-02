import EleaEngine
import Foundation

/// Looks or presets that are shown together.
struct LookShelf: Identifiable, Equatable {
    enum ID: Hashable {
        case builtIn
        case group(String)
        /// Presets that are in no group.
        case ungrouped
    }

    let id: ID
    let offers: [LookOffer]

    var name: String {
        switch id {
        case .builtIn: String(localized: .looksBuiltIn)
        case .group(let name): name
        case .ungrouped: String(localized: .looksUngrouped)
        }
    }

    /// The looks of the app in their order, then each group of presets by name, and then those in none.
    static func shelves(of offers: [LookOffer]) -> [LookShelf] {
        var (looks, groups, ungrouped) = ([LookOffer](), [String: [LookOffer]](), [LookOffer]())
        for offer in offers {
            switch offer.kind {
            case .correction: break
            case .builtIn: looks.append(offer)
            case .preset(_, let group?, _): groups[group, default: []].append(offer)
            case .preset(_, nil, _): ungrouped.append(offer)
            }
        }
        let named = groups.keys.sorted { $0.isBefore($1) }.map { LookShelf(id: .group($0), offers: (groups[$0] ?? []).byName) }
        let rest = ungrouped.isEmpty ? [] : [LookShelf(id: .ungrouped, offers: ungrouped.byName)]
        return [LookShelf(id: .builtIn, offers: looks)] + named + rest
    }
}

private extension [LookOffer] {
    var byName: [LookOffer] { sorted { $0.title.isBefore($1.title) } }
}

private extension String {
    func isBefore(_ other: String) -> Bool { localizedStandardCompare(other) == .orderedAscending }
}

extension LookOffer {
    var title: String {
        switch kind {
        case .correction: String(localized: .lookAuto)
        case .builtIn(let key): Self.names[key].map { String(localized: $0) } ?? key
        case .preset(let name, _, _): name
        }
    }

    /// What a preset does not do as the file it was imported from says, in whole sentences.
    var remarks: [String] {
        guard case .preset(_, _, let notes) = kind else { return [] }
        // It is drawn, but only close to what the program the file is from would draw.
        let (close, left) = (notes.filter { $0.kind == .parametricCurve }, notes.filter { $0.kind != .parametricCurve })
        return [
            left.isEmpty ? nil : String(localized: .presetLeftOut(Product.name, left.list)),
            close.isEmpty ? nil : String(localized: .presetClose(close.list)),
        ].compactMap(\.self)
    }

    private static let names: [String: LocalizedStringResource] = [
        "clear": .lookClear, "portrait": .lookPortrait, "golden": .lookGolden, "soft": .lookSoft, "faded": .lookFaded,
        "deep": .lookDeep, "dusk": .lookDusk, "nordic": .lookNordic, "meadow": .lookMeadow, "slate": .lookSlate,
        "ember": .lookEmber, "silver": .lookSilver, "charcoal": .lookCharcoal, "mist": .lookMist, "umber": .lookUmber,
    ]
}

private extension [PresetNote] {
    var list: String { map { String(localized: $0.name) }.formatted(.list(type: .and)) }
}

private extension PresetNote {
    var name: LocalizedStringResource {
        switch kind {
        case .profile: detail.map { .presetNoteProfile($0) } ?? .presetNoteProfileUnnamed
        case .lookTable: .presetNoteLookTable
        case .oldProcess: .presetNoteOldProcess
        case .whiteBalance: .presetNoteWhiteBalance
        case .automatic: .presetNoteAutomatic
        case .masks: .presetNoteMasks
        case .pointColor: .presetNotePointColor
        case .calibration: .presetNoteCalibration
        case .texture: .presetNoteTexture
        case .clarity: .presetNoteClarity
        case .dehaze: .presetNoteDehaze
        case .sharpening: .presetNoteSharpening
        case .noiseReduction: .presetNoteNoiseReduction
        case .grain: .presetNoteGrain
        case .vignette: .presetNoteVignette
        case .lensCorrection: .presetNoteLensCorrection
        case .lensBlur: .presetNoteLensBlur
        case .transform: .presetNoteTransform
        case .crop: .presetNoteCrop
        case .hdr: .presetNoteHdr
        case .parametricCurve: .presetNoteParametricCurve
        case .other: .presetNoteOther(detail ?? "?")
        }
    }
}
