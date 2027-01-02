import EleaEngine
import SwiftUI

/// What can be changed of a photo, each with its own controls.
nonisolated enum EditPart: TabPlace, CaseIterable {
    case looks, light

    var title: LocalizedStringResource {
        switch self {
        case .looks: .looks
        case .light: .editLight
        }
    }

    @MainActor var icon: ImageResource {
        switch self {
        case .looks: .lucideSwatchBook
        case .light: .lucideSun
        }
    }

    var shortcut: KeyboardShortcut? { nil }

    /// The numbers it sets, in the order they are usually set.
    var amounts: [Amount] {
        switch self {
        case .looks: []
        case .light: [.exposure, .contrast, .highlights, .shadows, .whites, .blacks, .evenLight]
        }
    }
}
