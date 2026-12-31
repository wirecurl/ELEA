import CoreGraphics

nonisolated enum Metrics {
    /// Distance of cards from the screen edge.
    static let pageMargin: CGFloat = 12
    /// Distance of titles from the screen edge.
    static let titleMargin: CGFloat = 20
    /// As wide as a page of cards gets on a wide window.
    static let readable: CGFloat = 720 + 2 * pageMargin
    static let segmentGap: CGFloat = 2
}
