import SwiftUI

/// The places the floating bar leads to.
nonisolated enum AppTab: TabPlace, CaseIterable {
    case photos, albums, search, library

    var title: LocalizedStringResource {
        switch self {
        case .photos: .photos
        case .albums: .albums
        case .search: .search
        case .library: .library
        }
    }

    @MainActor var icon: ImageResource {
        switch self {
        case .photos: .lucideImages
        case .albums: .lucideSquareLibrary
        case .search: .lucideSearch
        case .library: .lucideLayers
        }
    }

    var shortcut: KeyboardShortcut? {
        switch self {
        case .photos: KeyboardShortcut("1")
        case .albums: KeyboardShortcut("2")
        case .search: KeyboardShortcut("3")
        case .library: KeyboardShortcut("4")
        }
    }
}
