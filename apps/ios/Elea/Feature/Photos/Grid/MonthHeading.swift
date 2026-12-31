import SwiftUI
import UIKit

/// The name of a month above its photos.
final class MonthHeading: UICollectionReusableView {
    static let identifier = "month"
    /// How much larger than usual the text is, as the person set it.
    static func scale(for traits: UITraitCollection) -> CGFloat {
        metrics.scaledValue(for: 1, compatibleWith: traits)
    }

    private static let metrics = UIFontMetrics(forTextStyle: .body)
    private let label = UILabel()

    override init(frame: CGRect) {
        super.init(frame: frame)
        label.textColor = UIColor(Palette.text)
        label.adjustsFontForContentSizeCategory = true
        label.font = Self.metrics.scaledFont(for: TypeStyle.titleMedium.font(.semibold))
        label.translatesAutoresizingMaskIntoConstraints = false
        addSubview(label)
        NSLayoutConstraint.activate([
            label.leadingAnchor.constraint(equalTo: leadingAnchor, constant: Metrics.titleMargin),
            label.trailingAnchor.constraint(lessThanOrEqualTo: trailingAnchor, constant: -Metrics.titleMargin),
            label.bottomAnchor.constraint(equalTo: bottomAnchor, constant: -10),
        ])
        isAccessibilityElement = true
        accessibilityTraits = .header
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError("made in code only") }

    func show(_ month: String) {
        label.text = month
        accessibilityLabel = month
    }
}
