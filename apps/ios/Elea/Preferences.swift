import Foundation
import Observation
import UIKit

/// How the person wants the app on this device.
@Observable
final class Preferences {
    enum Theme: String, CaseIterable {
        case system, light, dark

        var style: UIUserInterfaceStyle {
            switch self {
            case .system: .unspecified
            case .light: .light
            case .dark: .dark
            }
        }

        var name: LocalizedStringResource {
            switch self {
            case .system: .themeSystem
            case .light: .themeLight
            case .dark: .themeDark
            }
        }
    }

    private static let themeKey = "theme"

    var theme: Theme { didSet { defaults.set(theme.rawValue, forKey: Self.themeKey) } }

    @ObservationIgnored private let defaults: UserDefaults

    init(defaults: UserDefaults = .standard) {
        self.defaults = defaults
        theme = defaults.string(forKey: Self.themeKey).flatMap(Theme.init) ?? .system
    }
}
