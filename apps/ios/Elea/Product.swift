import Foundation

nonisolated enum Product {
    /// Set once, as `ELEA_DISPLAY_NAME` in `Config/Shared.xcconfig`.
    static let name = fact("CFBundleDisplayName")
    static let version = fact("CFBundleShortVersionString")

    private static func fact(_ key: String) -> String { Bundle.main.object(forInfoDictionaryKey: key) as? String ?? "" }
}
