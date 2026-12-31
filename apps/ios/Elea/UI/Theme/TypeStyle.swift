import SwiftUI

/// The type scale of Android's `Type.kt` in Fira Sans, the text a point larger: iOS sets its own larger than Android
/// does. Each grows with the system's text style that is closest to it.
nonisolated struct TypeStyle {
    enum Weight: Int, CaseIterable {
        case regular, medium, semibold, bold

        var fontName: String {
            switch self {
            case .regular: "FiraSans-Regular"
            case .medium: "FiraSans-Medium"
            case .semibold: "FiraSans-SemiBold"
            case .bold: "FiraSans-Bold"
            }
        }

        /// The system makes only its own font bolder for who asks for bold text.
        var bolder: Weight { Weight(rawValue: rawValue + 1) ?? .bold }
    }

    let size: CGFloat
    let line: CGFloat
    var weight = Weight.regular
    var tracking: CGFloat = 0
    let relativeTo: Font.TextStyle

    /// For UIKit, unscaled.
    func font(_ weight: Weight? = nil) -> UIFont {
        UIFont(name: (weight ?? self.weight).fontName, size: size) ?? .systemFont(ofSize: size)
    }

    static let headlineLarge = TypeStyle(size: 34, line: 40, weight: .bold, tracking: -0.7, relativeTo: .largeTitle)
    static let headlineMedium = TypeStyle(size: 28, line: 34, weight: .bold, tracking: -0.6, relativeTo: .title)
    static let titleLarge = TypeStyle(size: 21, line: 27, weight: .semibold, tracking: -0.3, relativeTo: .title3)
    static let titleMedium = TypeStyle(size: 17, line: 23, weight: .medium, relativeTo: .body)
    static let bodyLarge = TypeStyle(size: 17, line: 25, relativeTo: .body)
    static let bodyMedium = TypeStyle(size: 15, line: 21, relativeTo: .subheadline)
    static let bodySmall = TypeStyle(size: 13, line: 17, relativeTo: .footnote)
    static let labelLarge = TypeStyle(size: 15, line: 21, weight: .medium, relativeTo: .subheadline)
}

extension ScaledMetric where Value == CGFloat {
    /// As high as a line of `style`, for what stands beside one.
    init(lineOf style: TypeStyle) { self.init(wrappedValue: style.line, relativeTo: style.relativeTo) }
}

extension View {
    func type(_ style: TypeStyle, weight: TypeStyle.Weight? = nil) -> some View {
        modifier(TypeModifier(style: style, weight: weight ?? style.weight))
    }
}

private struct TypeModifier: ViewModifier {
    let style: TypeStyle
    let weight: TypeStyle.Weight
    @Environment(\.legibilityWeight) private var legibility

    func body(content: Content) -> some View {
        content
            .font(.custom((legibility == .bold ? weight.bolder : weight).fontName, size: style.size, relativeTo: style.relativeTo))
            // A factor of the size, so the lines grow with the text.
            .lineHeight(.multiple(factor: style.line / style.size))
            .tracking(style.tracking)
    }
}
