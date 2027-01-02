import SwiftUI

/// The colours of the web app, as Android's `Theme.kt` has them: greys without a hue, so the ground never tints the
/// photos, and blue as the one accent. A colour is changed there first and here after.
nonisolated enum Palette {
    static let page = adaptive(0xF7F7F7, 0x0C0C0C)
    /// Cards and list segments on the page.
    static let card = adaptive(0xFFFFFF, 0x161616)

    static let text = adaptive(0x161616, 0xF2F2F2)
    /// What stands on `text` used as a ground: the open tab.
    static let inverseText = adaptive(0xF7F7F7, 0x161616)
    static let secondaryText = adaptive(0x5D5D5D, 0x9E9E9E)

    /// Links, and the one filled button of a page.
    static let accent = adaptive(0x1F6DB9, 0x6AA9ED)
    static let onAccent = adaptive(0xFCFCFC, 0x0D0D0D)
    /// In place of `accent` while the button cannot be used, under `secondaryText`.
    static let inactive = adaptive(0xE9E9E9, 0x262626)
    static let error = adaptive(0xD02C2A, 0xFA686A)

    /// What the ends of the sliders for the white of a photo stand for, and between them no colour.
    static let cold = Color(uiColor: UIColor(hex: 0x2A74DD))
    static let warm = Color(uiColor: UIColor(hex: 0xE8B51C))
    static let green = Color(uiColor: UIColor(hex: 0x38D138))
    static let magenta = Color(uiColor: UIColor(hex: 0xD138D1))
    static let uncoloured = Color(uiColor: UIColor(hex: 0x8C8C8C))
    static let dark = Color(uiColor: UIColor(hex: 0x141414))
    static let light = Color(uiColor: UIColor(hex: 0xF0F0F0))

    /// The colour at so many degrees on the wheel, as strong as a slider shows it.
    static func wheel(_ degrees: Double) -> Color {
        uncoloured.mix(with: Color(hue: degrees / 360, saturation: 1, brightness: 1), by: 0.85)
    }

    /// The tone curves of the single channels.
    static let redChannel = adaptive(0xCB3A36, 0xF75D59)
    static let greenChannel = adaptive(0x2B8038, 0x57C665)
    static let blueChannel = adaptive(0x1F6DB9, 0x539AF2)

    /// What is drawn on a photo, and its edge, so that it shows on any.
    static let mark = Color(uiColor: UIColor(hex: 0xFCFCFC))
    static let markEdge = Color.black.opacity(0.6)
    /// Over the photo where a mask is.
    static let masked = Color(uiColor: UIColor(hex: 0xEE0B2A)).opacity(0.55)

    private static func adaptive(_ light: UInt32, _ dark: UInt32) -> Color {
        Color(uiColor: UIColor { UIColor(hex: $0.userInterfaceStyle == .dark ? dark : light) })
    }
}

nonisolated extension UIColor {
    convenience init(hex: UInt32) {
        self.init(
            red: CGFloat(hex >> 16 & 0xFF) / 255,
            green: CGFloat(hex >> 8 & 0xFF) / 255,
            blue: CGFloat(hex & 0xFF) / 255,
            alpha: 1
        )
    }
}
