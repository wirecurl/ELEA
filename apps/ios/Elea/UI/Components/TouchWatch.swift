import SwiftUI

/// Tells whether fingers are on a view, whatever they do there, and keeps them from nothing.
struct TouchWatch: UIGestureRecognizerRepresentable {
    let onChange: (Bool) -> Void

    func makeUIGestureRecognizer(context: Context) -> TouchWatcher { TouchWatcher(onChange) }
    func updateUIGestureRecognizer(_ recognizer: TouchWatcher, context: Context) { recognizer.onChange = onChange }
}

/// Recognizes nothing, and so goes on to see the fingers that others follow.
final class TouchWatcher: UIGestureRecognizer {
    var onChange: (Bool) -> Void
    private var isTouched = false

    init(_ onChange: @escaping (Bool) -> Void) {
        self.onChange = onChange
        super.init(target: nil, action: nil)
        (cancelsTouchesInView, delaysTouchesEnded) = (false, false)
    }

    override func canPrevent(_ other: UIGestureRecognizer) -> Bool { false }
    override func canBePrevented(by other: UIGestureRecognizer) -> Bool { false }

    override func touchesBegan(_ touches: Set<UITouch>, with event: UIEvent) { tell(true) }
    override func touchesEnded(_ touches: Set<UITouch>, with event: UIEvent) { lift(from: event) }
    override func touchesCancelled(_ touches: Set<UITouch>, with event: UIEvent) { lift(from: event) }

    override func reset() {
        super.reset()
        tell(false)
    }

    private func lift(from event: UIEvent) {
        let isLast = (event.touches(for: self) ?? []).allSatisfy { $0.phase == .ended || $0.phase == .cancelled }
        if isLast { state = .failed }
    }

    private func tell(_ isTouched: Bool) {
        guard isTouched != self.isTouched else { return }
        self.isTouched = isTouched
        onChange(isTouched)
    }
}
