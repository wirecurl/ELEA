import SwiftUI
import Testing
import UIKit

@testable import Elea

struct ThemeTests {
    @Test(arguments: TypeStyle.Weight.allCases)
    func `the font is in the bundle`(weight: TypeStyle.Weight) {
        #expect(UIFont(name: weight.fontName, size: 16)?.fontName == weight.fontName)
    }

    /// By WCAG 2, for text of the size of the app's.
    @Test(arguments: [UIUserInterfaceStyle.light, .dark])
    func `text is readable on what it stands on`(style: UIUserInterfaceStyle) {
        let pairs = [
            (Palette.text, Palette.page), (Palette.text, Palette.card), (Palette.inverseText, Palette.text),
            (Palette.secondaryText, Palette.page), (Palette.secondaryText, Palette.card), (Palette.secondaryText, Palette.inactive),
            (Palette.accent, Palette.page), (Palette.onAccent, Palette.accent), (Palette.error, Palette.page),
            (Palette.error, Palette.card),
        ]
        for (index, (text, ground)) in pairs.enumerated() {
            let (one, other) = (luminance(text, style), luminance(ground, style))
            let contrast = (max(one, other) + 0.05) / (min(one, other) + 0.05)
            #expect(contrast >= 4.5, "pair \(index)")
        }
    }

    private func luminance(_ color: Color, _ style: UIUserInterfaceStyle) -> Double {
        var (red, green, blue) = (CGFloat.zero, CGFloat.zero, CGFloat.zero)
        UIColor(color).resolvedColor(with: UITraitCollection(userInterfaceStyle: style)).getRed(
            &red,
            green: &green,
            blue: &blue,
            alpha: nil
        )
        let linear = [red, green, blue].map { $0 <= 0.04045 ? $0 / 12.92 : pow(($0 + 0.055) / 1.055, 2.4) }
        return 0.2126 * linear[0] + 0.7152 * linear[1] + 0.0722 * linear[2]
    }
}
