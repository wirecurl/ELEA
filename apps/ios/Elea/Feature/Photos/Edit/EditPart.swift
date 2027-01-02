import EleaEngine
import SwiftUI

/// What can be changed of a photo, each with its own controls.
nonisolated enum EditPart: TabPlace, CaseIterable {
    case looks, crop, light, colour

    var title: LocalizedStringResource {
        switch self {
        case .looks: .looks
        case .crop: .editCrop
        case .light: .editLight
        case .colour: .editColour
        }
    }

    @MainActor var icon: ImageResource {
        switch self {
        case .looks: .lucideSwatchBook
        case .crop: .lucideCrop
        case .light: .lucideSun
        case .colour: .lucidePalette
        }
    }

    var shortcut: KeyboardShortcut? { nil }

    /// The numbers it sets, in the order they are usually set.
    var amounts: [Amount] {
        switch self {
        case .looks: []
        case .crop: [.straighten, .vertical, .horizontal]
        case .light: [.exposure, .contrast, .highlights, .shadows, .whites, .blacks, .evenLight]
        case .colour: [.temperature, .tint, .vibrance, .saturation]
        }
    }

    /// What it sets in another way.
    var sections: [EditSection] {
        switch self {
        case .looks, .crop, .colour: []
        case .light: [.curves]
        }
    }

    /// What is chosen before anybody chose.
    var first: EditChoice? { amounts.first.map(EditChoice.amount) }
}

/// One thing among the controls of a part.
nonisolated enum EditChoice: Hashable {
    case amount(Amount)
    case section(EditSection)
}

extension EditSection {
    var name: LocalizedStringResource {
        switch self {
        case .curves: .editCurve
        case .ranges: .editRanges
        case .grading: .editGrading
        }
    }
}
