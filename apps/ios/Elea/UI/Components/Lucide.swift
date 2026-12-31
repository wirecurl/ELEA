import SwiftUI

/// An icon in the colour of the text around it, growing with it.
struct Lucide: View {
    private let icon: ImageResource
    @ScaledMetric private var size: CGFloat

    init(_ icon: ImageResource, size: CGFloat = 22, relativeTo style: Font.TextStyle = .body) {
        self.icon = icon
        _size = ScaledMetric(wrappedValue: size, relativeTo: style)
    }

    var body: some View {
        Image(icon).resizable().scaledToFit().frame(width: size, height: size).accessibilityHidden(true)
    }
}
