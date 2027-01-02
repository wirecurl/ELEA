import EleaEngine
import SwiftUI

/// Where the controls of an editor are.
nonisolated enum ControlPlace {
    case below
    /// Below the photo with as little height as possible.
    case low
    case beside
    /// Beside it with as little width as possible.
    case narrow

    var isBeside: Bool { self == .beside || self == .narrow }
}

/// What is beside a photo that has the screen for itself.
nonisolated enum FullScreenSide {
    /// The least for the names of the controls and their values, and for what is more than a list of numbers.
    private static let least: CGFloat = 196
    private static let wide: CGFloat = 264
    /// By how much they grow with large text.
    private static let largest: CGFloat = 1.4
    static let rail: CGFloat = 66

    /// The width that a photo of this ratio leaves which fills the height of the page, but enough for `wide` controls.
    static func width(beside ratio: CGFloat, in page: CGSize, isWide: Bool, textScale: CGFloat) -> CGFloat {
        let larger = min(max(textScale, 1), largest)
        if isWide { return wide * larger }
        let least = least * larger
        return min(max(page.width - rail - page.height * ratio, least), max(page.width / 2, least))
    }
}

/// Gives its content another width step by step, so that the photo beside it glides to its new size. The content has its own
/// at once.
struct GlidingWidth: ViewModifier, Animatable {
    let whole: CGFloat
    var shown: CGFloat

    init(_ width: CGFloat) { (whole, shown) = (width, width) }

    var animatableData: CGFloat {
        get { shown }
        set { shown = newValue }
    }

    func body(content: Content) -> some View {
        content.frame(width: whole).frame(width: shown, alignment: .leading).clipped()
    }
}

/// The name and value of what a finger on the photo turns, and where between its ends that is. The control tells the same.
struct TurnSign: View {
    let dial: Dial
    /// What it is about.
    let subject: String?

    var body: some View {
        VStack {
            Text(verbatim: [subject, String(localized: dial.name)].compactMap(\.self).joined(separator: ": ") + "  " + dial.told)
                .type(.labelLarge)
                .monospacedDigit()
                .lineLimit(1)
                .foregroundStyle(Palette.mark)
                .padding(.horizontal, 20)
                .padding(.vertical, 8)
                .background(Palette.markEdge, in: .capsule)
            Spacer(minLength: 0)
            Canvas { context, size in
                let length = dial.range.upperBound - dial.range.lowerBound
                let place = { (value: Double) in (value - dial.range.lowerBound) / length * (size.width - 8) + 4 }
                for (colour, edge) in [(Palette.markEdge, 1.0), (Palette.mark, 0)] {
                    func line(_ x: Double, _ width: Double, _ height: Double) {
                        let bar = CGRect(x: x - width / 2, y: (size.height - height) / 2, width: width, height: height).insetBy(
                            dx: -edge,
                            dy: -edge
                        )
                        context.fill(Path(roundedRect: bar, cornerRadius: bar.width / 2), with: .color(colour))
                    }
                    let ground = CGRect(x: 0, y: size.height / 2 - 1, width: size.width, height: 2).insetBy(dx: 0, dy: -edge)
                    context.fill(Path(ground), with: .color(colour.opacity(edge > 0 ? 1 : 0.6)))
                    line(place(dial.neutral), 2, 8)
                    line(place(dial.value), 4, 16)
                }
            }
            .frame(maxWidth: 480)
            .frame(height: 20)
            .padding(.horizontal, 32)
        }
        .padding(.vertical, 20)
        .allowsHitTesting(false)
        .accessibilityHidden(true)
    }
}
