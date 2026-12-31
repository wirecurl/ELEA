import SwiftUI
import UIKit

/// A handle at the side of the photos that shows while they move. A finger on it goes through the months, whose name
/// stands beside it.
final class Scrubber: UIView {
    static let size = CGSize(width: 44, height: 60)

    /// From 0 at the top of the photos to 1 at their end.
    var onDrag: (CGFloat) -> Void = { _ in }
    var onRelease: () -> Void = {}
    /// The part of the window the handle goes along.
    var track: ClosedRange<CGFloat> = 0...0 { didSet { place() } }
    /// Where the photos are, from 0 to 1.
    var progress: CGFloat = 0 { didSet { place() } }

    private(set) var isDragging = false
    private var month: String?
    private let handle = UIVisualEffectView(effect: UIGlassEffect())
    private let bubble = UIVisualEffectView(effect: UIGlassEffect())
    private let label = UILabel()
    private let feedback = UISelectionFeedbackGenerator()
    private var fading: Task<Void, Never>?
    private var grip: CGFloat = 0

    init() {
        super.init(frame: CGRect(origin: .zero, size: Self.size))
        alpha = 0
        // VoiceOver goes through the photos themselves.
        isAccessibilityElement = false
        accessibilityElementsHidden = true

        handle.frame = CGRect(x: Self.size.width - 34, y: 6, width: 28, height: Self.size.height - 12)
        handle.cornerConfiguration = .capsule()
        let grips = UIImageView(image: UIImage(resource: .lucideChevronsUpDown))
        grips.tintColor = UIColor(Palette.secondaryText)
        grips.frame = CGRect(x: 5, y: (handle.frame.height - 18) / 2, width: 18, height: 18)
        handle.contentView.addSubview(grips)
        addSubview(handle)

        label.font = UIFontMetrics(forTextStyle: .body).scaledFont(for: TypeStyle.titleMedium.font(.semibold), maximumPointSize: 24)
        label.textColor = UIColor(Palette.text)
        bubble.cornerConfiguration = .capsule()
        bubble.contentView.addSubview(label)
        bubble.alpha = 0
        addSubview(bubble)

        let drag = UILongPressGestureRecognizer(target: self, action: #selector(dragged))
        drag.minimumPressDuration = 0
        addGestureRecognizer(drag)
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError("made in code only") }

    /// The photos moved and are now at `month`; nil where they are in another order.
    func follow(_ progress: CGFloat, month: String?) {
        self.progress = progress
        if month != self.month {
            self.month = month
            label.text = month
            bubble.isHidden = month == nil
            layoutBubble()
            if isDragging { feedback.selectionChanged() }
        }
        appear()
    }

    private func appear() {
        if alpha == 0 { UIView.animate(withDuration: 0.2) { self.alpha = 1 } }
        fading?.cancel()
        guard !isDragging else { return }
        fading = Task { [weak self] in
            try? await Task.sleep(for: .seconds(1.2))
            guard !Task.isCancelled else { return }
            UIView.animate(withDuration: 0.3) { self?.alpha = 0 }
        }
    }

    private func place() {
        center.y = track.lowerBound + (track.upperBound - track.lowerBound) * min(max(progress, 0), 1)
    }

    private func layoutBubble() {
        let size = label.sizeThatFits(CGSize(width: 260, height: CGFloat.greatestFiniteMagnitude))
        let height = size.height + 18
        bubble.frame = CGRect(
            x: handle.frame.minX - size.width - 32 - 12,
            y: (bounds.height - height) / 2,
            width: size.width + 32,
            height: height
        )
        label.frame = CGRect(x: 16, y: 9, width: size.width, height: size.height)
    }

    @objc private func dragged(_ gesture: UILongPressGestureRecognizer) {
        let y = gesture.location(in: superview).y
        switch gesture.state {
        case .began:
            isDragging = true
            grip = y - center.y
            feedback.prepare()
            appear()
            UIView.animate(withDuration: 0.2) { self.bubble.alpha = 1 }
        case .changed:
            let length = track.upperBound - track.lowerBound
            if length > 0 { onDrag(min(max((y - grip - track.lowerBound) / length, 0), 1)) }
        default:
            isDragging = false
            onRelease()
            appear()
            UIView.animate(withDuration: 0.3) { self.bubble.alpha = 0 }
        }
    }

    /// Only while it shows, or the photos below it could not be opened.
    override func point(inside point: CGPoint, with event: UIEvent?) -> Bool { alpha > 0.5 && bounds.contains(point) }
}
