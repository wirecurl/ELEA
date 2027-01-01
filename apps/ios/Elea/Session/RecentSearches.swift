import EleaEngine
import Foundation
import Observation

/// What was searched for on this device, the latest first, until the person signs out.
@Observable
final class RecentSearches {
    private static let most = 20
    private static let textsKey = "recentSearches"
    private static let accountKey = "recentSearchesAccount"

    private(set) var texts: [String] { didSet { defaults.set(texts, forKey: Self.textsKey) } }

    @ObservationIgnored private let defaults: UserDefaults

    init(defaults: UserDefaults = .standard) {
        self.defaults = defaults
        texts = defaults.stringArray(forKey: Self.textsKey) ?? []
    }

    func remember(_ text: String) {
        texts = Array(([text] + texts.filter { $0 != text }).prefix(Self.most))
    }

    func forget(_ text: String) { texts.removeAll { $0 == text } }

    /// Forgets those of anybody but the one who is signed in now.
    func belong(to account: Account?) {
        let owner = account.map { [$0.server, $0.username] }
        guard owner != defaults.stringArray(forKey: Self.accountKey) else { return }
        defaults.set(owner, forKey: Self.accountKey)
        if !texts.isEmpty { texts = [] }
    }
}
